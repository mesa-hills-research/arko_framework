//! Calls a tool makes from inside its own call, such as code that calls the
//! agent's tools. Each goes through the checks a call of the model's gets
//! (see [`NestedCalls`]), in both runtimes, since both run calls with
//! [`run_tool`](super::tool_run::run_tool).

use super::admission::{self, PathVerdict};
use super::event::{AgentEvent, NESTED_OUTPUT_BYTES, NestedCallOutcome};
use super::tool_run::{self, RunEnvironment, RunOutcome, ToolRun};
use crate::agent_config::AgentToolConfig;
use crate::handover::{HANDOVER_REPORT_TOOL_NAME, HandoverHook};
use crate::questions::{AskedQuestion, CallQuestions, Question};
use crate::stop::StopSignal;
use crate::task::Task;
use crate::tool::builtins::{
    ASK_USER_TOOL_NAME, CLOSE_QUESTIONS_TOOL_NAME, COMPLETE_TASK_TOOL_NAME,
};
use crate::tool::{ContextSignal, ToolBackground, ToolOutput, ToolRegistry};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use tokio::sync::{mpsc, oneshot};
use uuid::Uuid;

/// The tools no call made from inside a call may call, since they end the
/// agent's turn or task. The calling tool itself is refused too.
pub const NEVER_NESTED: [&str; 2] = [COMPLETE_TASK_TOOL_NAME, HANDOVER_REPORT_TOOL_NAME];

/// What the checks of a nested call need beside the run's environment.
pub(super) struct Gate {
    /// The tools the task can run, meaning those its configuration offers
    /// and those it reaches only from inside a call, the only ones that run.
    pub registry: Arc<ToolRegistry>,
    /// The agent's tool configuration, for its path and approval policies
    /// and its time limits.
    pub tool_config: AgentToolConfig,
    /// The task's event channel, for the nested calls' events.
    pub events: mpsc::Sender<AgentEvent>,
    /// Where `ask_user` and `close_questions` go, or `None` for a runtime
    /// whose loop takes no questions from inside a call.
    pub questions: Option<QuestionDesk>,
}

/// The task's loop, which keeps its questions, and the host, which answers
/// them, for questions asked from inside a call.
#[derive(Clone)]
pub(super) struct QuestionDesk {
    pub requests: mpsc::UnboundedSender<QuestionRequest>,
    pub hook: Option<Arc<dyn HandoverHook>>,
}

impl QuestionDesk {
    /// A desk whose requests go to the loop that holds the receiver.
    pub(super) fn new(
        hook: Option<Arc<dyn HandoverHook>>,
    ) -> (Self, mpsc::UnboundedReceiver<QuestionRequest>) {
        let (requests, receiver) = mpsc::unbounded_channel();
        (Self { requests, hook }, receiver)
    }

    fn answers(&self) -> bool {
        self.hook
            .as_ref()
            .is_some_and(|hook| hook.takes_questions_in_calls())
    }
}

/// What a nested `ask_user` or `close_questions` asks of the task's loop.
pub(super) enum QuestionRequest {
    /// Number `questions` and record them as open, and reply with them.
    /// `requests` takes their withdrawal if the call goes before the host
    /// took them.
    Ask {
        questions: Vec<Question>,
        wait: bool,
        reply: oneshot::Sender<PlannedAsk>,
        requests: mpsc::UnboundedSender<QuestionRequest>,
    },
    /// The answer to `ids` came. Those the host no longer has open are
    /// settled.
    Answered { ids: Vec<String> },
    /// Close `ids`, and reply with the call's result.
    Close {
        ids: Vec<String>,
        why: Option<String>,
        reply: oneshot::Sender<String>,
    },
    /// The call that asked `ids` was stopped after they were recorded and
    /// before the host took them, so no one will see them. They are closed.
    Withdraw { ids: Vec<String> },
}

/// Why questions the host never took were closed.
const WITHDRAWN: &str = "The call that asked them was stopped before they were asked.";

/// A nested `ask_user`'s questions as the loop numbered them, whether the
/// agent waits for the answer, and the call's result when it doesn't.
/// Until the call disarms it, dropping it (the call went, with the plan or
/// before the host took the questions) withdraws them.
pub(super) struct PlannedAsk {
    asked: Vec<AskedQuestion>,
    wait: bool,
    result: String,
    unpublished: Unpublished,
}

/// Takes `request` for the loop of `task`, whose host is `hook`, and which
/// holds `taken` question numbers for calls not recorded yet. Returns the
/// event to emit, if any.
pub(super) fn take_question(
    task: &mut Task,
    hook: Option<&dyn HandoverHook>,
    taken: u32,
    request: QuestionRequest,
) -> Option<AgentEvent> {
    match request {
        QuestionRequest::Ask {
            questions,
            wait,
            reply,
            requests,
        } => {
            // A call stopped before the loop took its request asked nothing.
            if reply.is_closed() {
                return None;
            }
            let last =
                crate::handover::last_question_number(hook, task, questions.len() as u32, taken);
            let (asked, wait, result) = crate::questions::plan_ask(
                last,
                questions,
                wait,
                task.agent_config.tool_config.async_questions,
            );
            // Open, though not waited for by the task, which goes on.
            task.questions.record(&asked, false);
            let ids: Vec<String> = asked.iter().map(|question| question.id.clone()).collect();
            let planned = PlannedAsk {
                asked: asked.clone(),
                wait,
                result,
                unpublished: Unpublished {
                    requests,
                    ids: Some(ids.clone()),
                },
            };
            if let Err(mut planned) = reply.send(planned) {
                // The call went meanwhile, and the host never heard of them.
                planned.unpublished.ids = None;
                task.questions.settle(&ids);
                return None;
            }
            if let Some(hook) = hook {
                hook.questions_asked(task, &asked, wait);
            }
            None
        }
        QuestionRequest::Answered { ids } => {
            let open = hook
                .and_then(|hook| hook.open_questions(task))
                .unwrap_or_default();
            let answered: Vec<String> = ids
                .into_iter()
                .filter(|id| !open.iter().any(|question| &question.id == id))
                .collect();
            task.questions.settle(&answered);
            None
        }
        QuestionRequest::Close { ids, why, reply } => {
            if reply.is_closed() {
                return None;
            }
            let (ids, result) = crate::questions::take_close(&mut task.questions, ids);
            let _ = reply.send(result);
            (!ids.is_empty()).then_some(AgentEvent::QuestionsClosed { ids, why })
        }
        QuestionRequest::Withdraw { ids } => {
            let (ids, _) = crate::questions::take_close(&mut task.questions, ids);
            (!ids.is_empty()).then(|| AgentEvent::QuestionsClosed {
                ids,
                why: Some(WITHDRAWN.into()),
            })
        }
    }
}

/// Withdraws a nested ask's questions if its call is dropped after the loop
/// recorded them and before the host took them.
pub(super) struct Unpublished {
    requests: mpsc::UnboundedSender<QuestionRequest>,
    ids: Option<Vec<String>>,
}

impl Drop for Unpublished {
    fn drop(&mut self) {
        if let Some(ids) = self.ids.take() {
            let _ = self.requests.send(QuestionRequest::Withdraw { ids });
        }
    }
}

/// How the task stops at the outer call once it returns, because the
/// middleware decided so at a call it made.
#[derive(Debug, Clone)]
pub(super) enum Halt {
    /// The task fails, or with `cancel` is cancelled.
    Stop { reason: String, cancel: bool },
    /// The task pauses for its host's decision, with the outer call's
    /// result kept.
    Pause { reason: String },
}

/// How a call made from inside a call ended.
#[derive(Debug)]
pub enum NestedOutcome {
    /// The tool ran and returned.
    Finished(ToolOutput),
    /// The tool ran and failed, with the error's text.
    Failed(String),
    /// A check refused the call, with why, and the tool didn't run. The
    /// checks are the agent's tools, the path and approval policies (a call
    /// that would wait for approval is refused), the execution middleware,
    /// and checks inside the tool ([`ToolError::Refused`](crate::tool::ToolError::Refused)).
    Refused(String),
    /// The middleware failed, cancelled or paused the task at the call, with
    /// its message. The task does the same at the outer call once that
    /// returns, so the outer call should return now. Later calls are
    /// answered this way too.
    Halted(String),
}

/// Calls the agent's tools from inside a call, as
/// [`TaskContext::nested`](crate::tool::TaskContext::nested) gives it to
/// the tool being run. Each call is checked as a call of the model's is,
/// and the checks are shared with the native loop's.
///
/// 1. The tool is one the task's configuration offers or lists as reached
///    only from inside a call
///    ([`nested_only_tool_names`](crate::agent_config::AgentToolConfig::nested_only_tool_names)),
///    and not one of [`NEVER_NESTED`] or the calling tool itself.
/// 2. Its paths pass the path policy, and it needs no approval. A call
///    that would wait for approval (the tool isn't auto-approved, or a path
///    outside the workspace asks for it) is refused at once, with a message
///    to call the tool directly, unless the tool is reached only from
///    inside a call.
/// 3. The execution middleware's `before` and `after` see it, so every hook
///    judges it. A decision that fails, cancels or pauses the task at it
///    does so at the outer call.
/// 4. It runs under its tool's own time limit, with a [`TaskContext`](crate::tool::TaskContext) of
///    its own, a new call ID and the outer call's stop signal. Its own
///    stop fires too when the call is dropped before its tool returns, so
///    work the tool left on a thread of its own ends with it. It doesn't
///    move to the background, and it gets no `nested` of its own. Its
///    `context_arrived` is the outer call's, so a call that waits ends as
///    the outer call would, with its usual result, and the outer call
///    decides when to return so the model reads what arrived.
/// 5. Calls run one at a time, in the order they were made.
/// 6. Each emits [`AgentEvent::NestedToolCallStarted`] and
///    [`AgentEvent::NestedToolCallFinished`], naming the outer call. A
///    nested call has no `ToolCallFormatted` or `ToolResult`, so nothing
///    that counts or shows the model's calls takes it for one, and its
///    failure doesn't count under the tool-error policy.
///
/// Dropping a call's future stops it, as dropping the outer call's does,
/// and fires the stop its tool sees.
#[derive(Clone)]
pub struct NestedCalls {
    environment: Arc<RunEnvironment>,
    gate: Arc<Gate>,
    outer_tool_call_id: Uuid,
    outer_tool_name: String,
    stop: StopSignal,
    /// The outer call's, which a call that waits ends at, as the outer call
    /// would.
    context_arrived: ContextSignal,
    /// Held while a call runs, so calls run one at a time in order.
    order: Arc<tokio::sync::Mutex<()>>,
    /// The first stop or pause a call met, for the outer call.
    halt: Arc<OnceLock<Halt>>,
    /// The calls whose tools started, in order.
    records: Arc<Mutex<Vec<NestedRecord>>>,
}

/// A call whose tool started, as [`NestedCalls::records`] keeps it. It is
/// there from the moment the middleware's `before` lets the tool run, so a
/// call dropped before its end (the outer call was stopped) is there too.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NestedRecord {
    pub tool_call_id: Uuid,
    pub tool_name: String,
    pub state: NestedState,
}

/// How far a call whose tool started got.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NestedState {
    /// It runs, or it was dropped before its end, so it may have done
    /// anything its tool does.
    Running,
    /// The tool returned, or with `failed` failed.
    Ran { failed: bool },
    /// A check inside the tool refused it
    /// ([`ToolError::Refused`](crate::tool::ToolError::Refused)), and it did
    /// nothing.
    Refused,
    /// The tool returned, and the middleware's `after` failed, which pauses
    /// the task.
    Halted,
}

impl std::fmt::Debug for NestedCalls {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NestedCalls")
            .field("outer_tool_call_id", &self.outer_tool_call_id)
            .field("outer_tool_name", &self.outer_tool_name)
            .finish_non_exhaustive()
    }
}

impl NestedCalls {
    /// The calls of the outer call `outer_tool_call_id` of `outer_tool_name`,
    /// which stop with `stop` and see the outer call's `context_arrived`.
    pub(super) fn new(
        environment: Arc<RunEnvironment>,
        gate: Arc<Gate>,
        outer_tool_call_id: Uuid,
        outer_tool_name: &str,
        stop: StopSignal,
        context_arrived: ContextSignal,
    ) -> Self {
        Self {
            environment,
            gate,
            outer_tool_call_id,
            outer_tool_name: outer_tool_name.to_string(),
            stop,
            context_arrived,
            order: Arc::default(),
            halt: Arc::default(),
            records: Arc::default(),
        }
    }

    /// The calls whose tools started so far, in the order made, each as far
    /// as it got. A caller whose own run ends early (stopped, timed out)
    /// reads what its calls may have done here.
    pub fn records(&self) -> Vec<NestedRecord> {
        self.records
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    fn records_mut(&self) -> std::sync::MutexGuard<'_, Vec<NestedRecord>> {
        self.records
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Call `tool_call_id`'s tool starts.
    fn started(&self, tool_call_id: Uuid, tool_name: &str) {
        self.records_mut().push(NestedRecord {
            tool_call_id,
            tool_name: tool_name.to_string(),
            state: NestedState::Running,
        });
    }

    /// Call `tool_call_id`, whose tool started, got as far as `state`.
    fn got_to(&self, tool_call_id: Uuid, state: NestedState) {
        if let Some(record) = self
            .records_mut()
            .iter_mut()
            .find(|record| record.tool_call_id == tool_call_id)
        {
            record.state = state;
        }
    }

    /// Where the outer call finds a stop or pause its calls met.
    pub(super) fn halt(&self) -> Arc<OnceLock<Halt>> {
        self.halt.clone()
    }

    /// The ID of the call these calls are made from.
    pub fn outer_tool_call_id(&self) -> Uuid {
        self.outer_tool_call_id
    }

    /// Whether `tool_name` is a tool these calls may reach, meaning one the
    /// task can run (offered, or reached only from inside a call), not one
    /// of [`NEVER_NESTED`] and not the calling tool. It says nothing of a call's paths, approval or hooks.
    pub fn may_call(&self, tool_name: &str) -> bool {
        self.refusal(tool_name).is_none()
    }

    /// The tools these calls may reach ([`may_call`](Self::may_call)), by
    /// name, in order.
    pub fn tool_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .gate
            .registry
            .list_tool_names()
            .into_iter()
            .filter(|name| self.may_call(name))
            .collect();
        names.sort();
        names
    }

    /// Calls `tool_name` with `params`, after the calls made before it end.
    pub async fn call(&self, tool_name: &str, params: HashMap<String, Value>) -> NestedOutcome {
        let _turn = self.order.lock().await;
        let tool_call_id = Uuid::new_v4();
        let (parameters, parameters_bytes) = bounded(&params);
        let started = AgentEvent::NestedToolCallStarted {
            outer_tool_call_id: self.outer_tool_call_id,
            tool_call_id,
            tool_name: tool_name.to_string(),
            parameters,
            parameters_bytes,
        };
        // Once the start is queued, an end is owed, a stop's until the
        // call's own is known.
        let mut end = Owed::start(
            &self.gate.events,
            started,
            finished(
                self.outer_tool_call_id,
                tool_call_id,
                tool_name,
                NestedCallOutcome::Stopped,
                "The call was stopped before it ended.",
            ),
        )
        .await;
        let outcome = self.run(tool_call_id, tool_name, params).await;
        let (kind, text) = match &outcome {
            NestedOutcome::Finished(output) => (NestedCallOutcome::Finished, output.text.as_str()),
            NestedOutcome::Failed(text) => (NestedCallOutcome::Failed, text.as_str()),
            NestedOutcome::Refused(text) => (NestedCallOutcome::Refused, text.as_str()),
            NestedOutcome::Halted(text) => (NestedCallOutcome::Halted, text.as_str()),
        };
        if let Some(end) = &mut end {
            end.owe(finished(
                self.outer_tool_call_id,
                tool_call_id,
                tool_name,
                kind,
                text,
            ));
            end.deliver().await;
        }
        outcome
    }

    /// Why the gate refuses any call of `tool_name`, whatever its arguments.
    fn refusal(&self, tool_name: &str) -> Option<String> {
        if NEVER_NESTED.contains(&tool_name) || tool_name == self.outer_tool_name {
            return Some(format!(
                "{tool_name} can't be called from inside a call of {}.",
                self.outer_tool_name
            ));
        }
        if self.gate.registry.get(tool_name).is_none() {
            return Some(format!("Tool '{tool_name}' is not available."));
        }
        let desk = self.gate.questions.as_ref();
        let takes = match tool_name {
            ASK_USER_TOOL_NAME => desk.is_some_and(QuestionDesk::answers),
            CLOSE_QUESTIONS_TOOL_NAME => desk.is_some(),
            _ => true,
        };
        if !takes {
            return Some(format!(
                "{tool_name} can't be called from inside a call of {} here.",
                self.outer_tool_name
            ));
        }
        None
    }

    /// The outcome of a question call whose tool returned `raw`, once the
    /// task's loop has taken it and, for `ask_user`, the host has. A call
    /// that waits for the answer returns the answer itself.
    async fn question_call(&self, tool_name: &str, raw: String) -> NestedOutcome {
        let Some(desk) = &self.gate.questions else {
            return NestedOutcome::Finished(ToolOutput::text(raw));
        };
        let lost = || NestedOutcome::Failed("The task's questions couldn't be reached.".into());
        if tool_name == CLOSE_QUESTIONS_TOOL_NAME {
            let Some((ids, why)) = crate::tool::builtins::close_questions::read_call(&raw) else {
                // The tool's own words say what was wrong.
                return NestedOutcome::Finished(ToolOutput::text(raw));
            };
            let (reply, result) = oneshot::channel();
            if desk
                .requests
                .send(QuestionRequest::Close { ids, why, reply })
                .is_err()
            {
                return lost();
            }
            return match result.await {
                Ok(result) => NestedOutcome::Finished(ToolOutput::text(result)),
                Err(_) => lost(),
            };
        }
        let (questions, wait) = crate::tool::builtins::ask_user::read_call(&raw);
        let (reply, planned) = oneshot::channel();
        let request = QuestionRequest::Ask {
            questions,
            wait,
            reply,
            requests: desk.requests.clone(),
        };
        if desk.requests.send(request).is_err() {
            return lost();
        }
        // Until the host has taken them, a stop withdraws them.
        let Ok(PlannedAsk {
            asked,
            wait,
            result,
            mut unpublished,
        }) = planned.await
        else {
            return lost();
        };
        let ids: Vec<String> = asked.iter().map(|question| question.id.clone()).collect();
        let Some(hook) = &desk.hook else {
            return lost();
        };
        let mut asking = hook.ask_in_call(CallQuestions {
            task_id: self.environment.task_id,
            agent_name: self.environment.agent_name.clone(),
            questions: crate::questions::questions_text(&asked),
            asked,
            wait,
            context_arrived: self.context_arrived.clone(),
        });
        // The host takes them as the ask is first polled.
        let first = futures::poll!(&mut asking);
        unpublished.ids = None;
        let answered = match first {
            std::task::Poll::Ready(answered) => answered,
            std::task::Poll::Pending => asking.await,
        };
        match answered {
            Ok(_) if !wait => NestedOutcome::Finished(ToolOutput::text(result)),
            Ok(answer) => {
                let _ = desk.requests.send(QuestionRequest::Answered { ids });
                NestedOutcome::Finished(ToolOutput::text(answer))
            }
            Err(error) => NestedOutcome::Failed(error),
        }
    }

    async fn run(
        &self,
        tool_call_id: Uuid,
        tool_name: &str,
        mut params: HashMap<String, Value>,
    ) -> NestedOutcome {
        if let Some(halt) = self.halt.get() {
            return NestedOutcome::Halted(halt.reason().to_string());
        }
        if let Some(refusal) = self.refusal(tool_name) {
            return NestedOutcome::Refused(refusal);
        }
        let Some(tool) = self.gate.registry.get(tool_name) else {
            return NestedOutcome::Refused(format!("Tool '{tool_name}' is not available."));
        };
        let config = &self.gate.tool_config;
        let definition = tool.definition();
        let needs_approval = match admission::path_verdict(
            config,
            tool_name,
            &definition,
            &params,
            &self.environment.working_directory,
        ) {
            PathVerdict::Allowed => !config.auto_approves(tool_name),
            PathVerdict::NeedsApproval(_) => true,
            PathVerdict::Outside(param_name) => {
                return NestedOutcome::Refused(format!(
                    "Path for parameter '{param_name}' is outside the workspace."
                ));
            }
            PathVerdict::Invalid(reason) => return NestedOutcome::Refused(reason),
        };
        if needs_approval {
            // (A tool reached only from inside a call can't be called directly.)
            let instead = if config.is_nested_only(tool_name) {
                String::new()
            } else {
                format!(" Call {tool_name} directly instead.")
            };
            return NestedOutcome::Refused(format!(
                "This call of {tool_name} needs the user's approval, which a call from inside {} can't wait for.{instead}",
                self.outer_tool_name
            ));
        }
        crate::tool::builtins::read_file::ignore_line_ranges(tool.as_ref(), config, &mut params);
        let run = ToolRun {
            tool_call_id,
            tool_name: tool_name.to_string(),
            timeout: config.tool_timeout(tool_name, tool.uses_host_timeout()),
            custom_output: None,
            interception: None,
            parallel_safe: false,
            interruptible: true,
            background: ToolBackground::Never,
            tool,
            params,
            call_id: None,
            message_to_agent: None,
            recovering: false,
        };
        let outcome = tool_run::run_nested(
            self.environment.clone(),
            run,
            self.stop.clone(),
            self.context_arrived.clone(),
            || self.started(tool_call_id, tool_name),
        )
        .await;
        let (state, ended) = match outcome {
            RunOutcome::Finished { output, .. } => (
                NestedState::Ran { failed: false },
                Ok(NestedOutcome::Finished(output)),
            ),
            // (A nested call never moves to the background.)
            RunOutcome::Moved { text } => (
                NestedState::Ran { failed: false },
                Ok(NestedOutcome::Finished(ToolOutput::text(text))),
            ),
            RunOutcome::Failed(crate::tool::ToolError::Refused(message)) => {
                (NestedState::Refused, Ok(NestedOutcome::Refused(message)))
            }
            RunOutcome::Failed(error) => (
                NestedState::Ran { failed: true },
                Ok(NestedOutcome::Failed(error.to_string())),
            ),
            // The middleware's `before` refused, stopped or paused it, so
            // its tool didn't start and it has no record.
            RunOutcome::Rejected(message) => {
                (NestedState::Refused, Ok(NestedOutcome::Refused(message)))
            }
            RunOutcome::Stop { reason, cancel } => (
                NestedState::Halted,
                Err((
                    Halt::Stop {
                        reason: reason.clone(),
                        cancel,
                    },
                    reason,
                )),
            ),
            RunOutcome::Pause { message, reason } => {
                (NestedState::Halted, Err((Halt::Pause { reason }, message)))
            }
            RunOutcome::MiddlewareErrorBefore { reason } => (
                NestedState::Halted,
                Err((
                    Halt::Pause {
                        reason: reason.clone(),
                    },
                    reason,
                )),
            ),
            // The tool ran, and the hook after it failed.
            RunOutcome::MiddlewareErrorAfter { reason, .. } => (
                NestedState::Halted,
                Err((
                    Halt::Pause {
                        reason: reason.clone(),
                    },
                    reason,
                )),
            ),
        };
        self.got_to(tool_call_id, state);
        match ended {
            Ok(NestedOutcome::Finished(output))
                if tool_name == ASK_USER_TOOL_NAME || tool_name == CLOSE_QUESTIONS_TOOL_NAME =>
            {
                self.question_call(tool_name, output.text).await
            }
            Ok(outcome) => outcome,
            Err((halt, text)) => {
                let _ = self.halt.set(halt);
                NestedOutcome::Halted(text)
            }
        }
    }
}

impl Halt {
    fn reason(&self) -> &str {
        match self {
            Halt::Stop { reason, .. } | Halt::Pause { reason } => reason,
        }
    }
}

/// `text` cut at [`NESTED_OUTPUT_BYTES`] on a character boundary.
fn cut(text: &str) -> &str {
    let mut end = text.len().min(NESTED_OUTPUT_BYTES);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// The longest argument name a start event holds whole, in bytes.
const NESTED_NAME_BYTES: usize = 256;

/// A call's arguments as its start event holds them, and the size of them
/// all as JSON. Each value is cut at [`NESTED_OUTPUT_BYTES`] and each name
/// at 256 bytes (a value longer than that, or one that isn't text whose
/// JSON is, becomes text that ends saying how many bytes were left out, and
/// so does a name). In the order of their names, once they hold four times
/// [`NESTED_OUTPUT_BYTES`], the rest are left out, with an argument
/// `(left out)` saying how many.
fn bounded(params: &HashMap<String, Value>) -> (HashMap<String, Value>, usize) {
    let marked = |text: &str, most: usize| {
        let mut end = text.len().min(most);
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        format!("{}[{} more bytes left out]", &text[..end], text.len() - end)
    };
    let mut names: Vec<&String> = params.keys().collect();
    names.sort();
    let mut held = 0;
    let mut left_out = 0;
    let mut kept = HashMap::new();
    for name in names {
        if held >= 4 * NESTED_OUTPUT_BYTES {
            left_out += 1;
            continue;
        }
        let value = &params[name];
        let value = match value {
            Value::String(text) if text.len() > NESTED_OUTPUT_BYTES => {
                Value::String(marked(text, NESTED_OUTPUT_BYTES))
            }
            Value::String(_) => value.clone(),
            other => {
                let text = other.to_string();
                if text.len() > NESTED_OUTPUT_BYTES {
                    Value::String(marked(&text, NESTED_OUTPUT_BYTES))
                } else {
                    other.clone()
                }
            }
        };
        let name = if name.len() > NESTED_NAME_BYTES {
            marked(name, NESTED_NAME_BYTES)
        } else {
            name.clone()
        };
        held += name.len() + json_bytes(&value);
        kept.insert(name, value);
    }
    if left_out > 0 {
        kept.insert(
            "(left out)".into(),
            Value::String(format!("{left_out} more arguments")),
        );
    }
    (kept, json_bytes(params))
}

/// The size of `value` as JSON, counted without writing it out.
pub(super) fn json_bytes(value: &impl serde::Serialize) -> usize {
    struct Count(usize);
    impl std::io::Write for Count {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0 += bytes.len();
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut count = Count(0);
    let _ = serde_json::to_writer(&mut count, value);
    count.0
}

/// The end event of a nested call, with at most [`NESTED_OUTPUT_BYTES`] of
/// its result.
fn finished(
    outer_tool_call_id: Uuid,
    tool_call_id: Uuid,
    tool_name: &str,
    outcome: NestedCallOutcome,
    text: &str,
) -> AgentEvent {
    AgentEvent::NestedToolCallFinished {
        outer_tool_call_id,
        tool_call_id,
        tool_name: tool_name.to_string(),
        outcome,
        output: cut(text).to_string(),
        output_bytes: text.len(),
    }
}

/// The end event a started call owes. Delivered, it waits for room in the
/// channel. Dropped first (the outer call was stopped), it goes on a task of
/// its own, which waits for room, so every start has its end.
struct Owed {
    events: mpsc::Sender<AgentEvent>,
    end: Option<AgentEvent>,
}

impl Owed {
    /// Sends `started`, and owes `end` from then on. `None` when the
    /// task's events have no reader, as once it has ended.
    async fn start(
        events: &mpsc::Sender<AgentEvent>,
        started: AgentEvent,
        end: AgentEvent,
    ) -> Option<Self> {
        let permit = events.reserve().await.ok()?;
        permit.send(started);
        Some(Self {
            events: events.clone(),
            end: Some(end),
        })
    }

    /// Owes `end` in place of the end owed until now.
    fn owe(&mut self, end: AgentEvent) {
        self.end = Some(end);
    }

    /// Sends the end owed, once the channel has room.
    async fn deliver(&mut self) {
        if let Ok(permit) = self.events.reserve().await
            && let Some(end) = self.end.take()
        {
            permit.send(end);
        }
    }
}

impl Drop for Owed {
    fn drop(&mut self) {
        let Some(end) = self.end.take() else {
            return;
        };
        match self.events.try_send(end) {
            Ok(()) | Err(mpsc::error::TrySendError::Closed(_)) => {}
            Err(mpsc::error::TrySendError::Full(end)) => {
                if let Ok(runtime) = tokio::runtime::Handle::try_current() {
                    let events = self.events.clone();
                    runtime.spawn(async move {
                        let _ = events.send(end).await;
                    });
                }
            }
        }
    }
}
