use super::command::{ToolApprovalDecision, UserCommand};
use super::command_wait::CommandWait;
use super::event::{AgentEvent, ShortenReason};
use super::result_budget;
use super::tool_run::{self, Interception, RunEnvironment, RunOutcome, ToolRun};
use crate::agent_config::{
    LLMErrorPolicy, PlanUsageAction, ToolCallingMode, ToolErrorPolicy, UsageLimitPolicy,
};
use crate::error::ArkoAgentsError;
use crate::handover::{
    HANDOVER_REPORT_TOOL_NAME, HandoverHook, HandoverRecord, HandoverRequest, HandoverSeed,
};
use crate::parsing::{
    ParsedToolCall, PromptBuilder, RawParserEvent, ToolCallGroup, ToolCallParser,
    ToolParsingConfig, assemble_tool_calls,
};
use crate::skill::SkillPromptContext;
use crate::task::{
    ApprovalReason, CANCELLED_BY_USER, DeferredToolError, ErrorRecoveryCause, PendingToolCallInfo,
    PlanUsageWindowMark, RunningToolCall, Task, TaskState,
};
// Names the test modules (`use super::*`) rely on.
#[cfg(test)]
use crate::agent_config::{AgentConfig, PathSafetyPolicy};
#[cfg(test)]
use crate::tool::{
    InterceptedResult, TaskContext, ToolCallContext, ToolExecutionContext, ToolExecutionDecision,
    ToolExecutionOutcome, ToolOutput,
};
use crate::tool::{
    InterceptorConfig, Tool, ToolDefinition, ToolExecutionMiddleware, ToolImage, ToolRecovery,
    ToolRegistry,
    builtins::{ASK_USER_TOOL_NAME, COMPLETE_TASK_TOOL_NAME},
};
use arko_ai::{self as ai};
use futures::TryStreamExt;
use serde_json::Value;
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::time::Instant;
use tokio::sync::mpsc;
#[cfg(test)]
use tokio::time::timeout;
use tokio::time::{Duration, sleep as tokio_sleep};
use uuid::Uuid;

// The loop's parts.
mod texts;
use texts::*;
mod overflow;
use overflow::*;
mod handover;
mod monitors;
use monitors::*;
mod refusal;
use refusal::*;
mod recovery;
use recovery::*;
mod request;
#[cfg(test)]
use request::*;
mod stream;
use stream::*;
mod tools;
use tools::*;
mod native;
use native::*;
mod decisions;
mod resume;
mod text;
use decisions::*;
mod boundary;
mod keep_warm;
mod start;
mod wait;

/// Where the loop of [`AgentLoop::run`] goes after a phase of a pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Flow {
    /// On to the pass's next phase.
    Proceed,
    /// To the next pass (`continue`), which reports the task, then checks
    /// for a stop or an end.
    NextPass,
    /// Out of the loop, to its finish (`break`).
    Exit,
}

/// Applies a phase's [`Flow`] in the loop of [`AgentLoop::run`], at the top
/// level of the loop's body (where `continue` and `break` are the loop's).
macro_rules! step {
    ($flow:expr) => {
        match $flow {
            Flow::Proceed => {}
            Flow::NextPass => continue,
            Flow::Exit => break,
        }
    };
}

/// The main agent execution loop.
pub struct AgentLoop {
    task: Task,
    llm_client: Arc<ai::LLMClient>,
    /// The tools the task's configuration offers, the only ones the model
    /// can call.
    tool_registry: Arc<ToolRegistry>,
    /// Those and the tools reached only from inside a call
    /// ([`AgentToolConfig::runnable_tool_names`](crate::agent_config::AgentToolConfig::runnable_tool_names)),
    /// which the nested calls' gate allows and which are reset and bound
    /// with the task.
    runnable_tools: Arc<ToolRegistry>,
    /// Every tool the runtime was given, offered or not, for a handover that
    /// changes the configuration ([`HandoverHook::handover_config`]).
    all_tools: Arc<ToolRegistry>,
    /// The task's command channel, which the tools are bound to (see
    /// [`bind_tools`](Self::bind_tools)).
    command_sender: Option<mpsc::WeakSender<UserCommand>>,
    event_sender: mpsc::Sender<AgentEvent>,
    command_receiver: mpsc::Receiver<UserCommand>,
    parsing_config: ToolParsingConfig,
    event_throttle_duration: Duration,
    simplified_tool_events: bool,

    text_buffer: String,
    reasoning_buffer: String,
    last_text_emit_time: Instant,
    last_reasoning_emit_time: Instant,

    /// The recovery episode from failed model requests.
    recovery: RecoveryState,
    /// The request in flight (or last made) went to the fallback model
    /// ([`Task::fallback_for`]).
    current_request_is_fallback: bool,
    /// The routes of OpenAI requests whose model names none. See
    /// [`routed`](Self::routed).
    openai_routes: std::sync::Mutex<request::RequestRoutes>,
    /// The cache monitor's warning and pause. See [`CacheMonitorState`].
    cache_monitor: CacheMonitorState,
    stop_requested: bool,
    /// A batch of tool calls is running. See [`begin_tool_batch`](Self::begin_tool_batch).
    deferring_tool_errors: bool,
    /// The task failed on a tool error under `ToolErrorPolicy::FailTask`
    /// (not on a middleware's decision). See
    /// [`not_run_after_stop`](Self::not_run_after_stop).
    failed_on_tool_error: bool,
    /// `SuspendTask` stopped running tool calls. The loop reports the
    /// task's state as it stops.
    suspended_tools: bool,
    /// The index of the message that carried this turn's environment
    /// details and reminder, when the loop added it since the last request.
    /// See [`add_taken_context`](Self::add_taken_context).
    details_sent_with: Option<usize>,
    /// The state the last `TaskStateChanged` reported, so a state reported
    /// by one path isn't reported again by another.
    last_reported_state: std::sync::Mutex<Option<TaskState>>,
    /// The wait for a command the task is in, with its deadline. `None`
    /// between waits.
    command_wait: Option<CommandWait>,
    /// While set, the host decides every wait of the run and none is timed.
    pub(super) host_decisions: super::HostDecisions,
    #[cfg(test)]
    scripted_responses: std::sync::Mutex<VecDeque<ScriptedStreamResult>>,
    /// The model of every request made, in order.
    #[cfg(test)]
    requested_models: Arc<std::sync::Mutex<Vec<String>>>,
    /// The test's trace of the loop's events and snapshots. See
    /// [`loop_trace`].
    #[cfg(test)]
    trace: loop_trace::LoopTrace,

    skill_prompt_context: Option<SkillPromptContext>,

    interceptor_config: Option<InterceptorConfig>,
    execution_middleware: Option<Arc<dyn ToolExecutionMiddleware>>,
    /// Asked for context at each safe turn boundary.
    pub(super) turn_context: Option<Arc<dyn super::TurnContextSource>>,
    /// The identifiers of the turn context source's updates of images
    /// alone, not yet added. See [`add_taken_context`](Self::add_taken_context).
    pub(super) context_ids: Vec<String>,
    /// `ContextInjected` events for context updates added and not yet
    /// emitted (the update is added where no event can be sent).
    pub(super) context_receipts: Vec<AgentEvent>,
    /// Called when the conversation is handed over.
    pub(super) handover_hook: Option<Arc<dyn HandoverHook>>,
    /// The host's handover threshold, in place of the configuration's.
    pub(super) handover_threshold: crate::handover::HandoverThreshold,
    /// The step that took a request over the model's input limit was left
    /// out, and the next report request says so
    /// ([`hand_over_without_the_step`](Self::hand_over_without_the_step)).
    pub(super) step_left_out: bool,
    /// Receives the task at its safe points. See [`report_task`](Self::report_task).
    pub(super) snapshots: crate::snapshot::TaskSnapshots,
    /// The host's stop signal for the task's calls. See
    /// [`AgentRuntime::with_stop_signal`](super::AgentRuntime::with_stop_signal).
    pub(super) host_stop: crate::stop::StopSignal,
    /// Receives the images the task's calls return. See
    /// [`AgentRuntime::with_tool_image_sink`](super::AgentRuntime::with_tool_image_sink).
    pub(super) image_sink: Option<Arc<dyn crate::tool::ToolImageSink>>,
    /// Fired when `CancelTask` or `SuspendTask` arrives while calls run, so
    /// that a call the runtime waits for winds down. See
    /// [`TaskContext::stop`](crate::tool::TaskContext::stop).
    calls_stop: crate::stop::StopSource,
    /// Notified as context arrives, for the calls running. See
    /// [`TaskContext::context_arrived`](crate::tool::TaskContext::context_arrived).
    pub(super) context_arrivals: crate::tool::ContextSource,
    /// The terminal manager calls move to the background with. See
    /// [`AgentRuntime::with_background_jobs`](super::AgentRuntime::with_background_jobs).
    #[cfg(any(unix, windows))]
    pub(super) background_jobs: Option<Arc<crate::terminal::TerminalManager>>,
    /// The plan-usage SlowDown's delay was checked against the prompt-cache
    /// lifetime (once per run).
    slow_down_cache_checked: bool,
    /// A threshold handover was skipped and logged. See
    /// `start_handover_if_due`.
    handover_skip_warned: bool,
    tool_context_cursor: usize,
    file_tree_baseline: Option<crate::file_tree::FileTreeSnapshot>,
    file_tree_error: Option<String>,
    /// Bytes per token of this task's requests, calibrated from their
    /// reported usage. See [`result_budget`].
    bytes_per_token: f64,
    /// The request in flight, or last sent.
    sent_request: Option<RequestMark>,
    /// When the request in flight was sent, on the wall clock and the
    /// monotonic one, unless it went to the refusal fallback's model. Its
    /// answer records it as the task's latest request.
    request_sent_at: Option<(chrono::DateTime<chrono::Utc>, tokio::time::Instant)>,
    /// The latest request that was answered. The task's latest reported
    /// usage is its.
    answered_request: Option<RequestMark>,
    /// Requests sent again in this episode after shortening a tool result
    /// the provider found over the model's input limit.
    overflow_recoveries: u32,
}

impl AgentLoop {
    /// Creates a new AgentLoop.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        task: Task,
        llm_client: Arc<ai::LLMClient>,
        tool_registry: Arc<ToolRegistry>,
        event_sender: mpsc::Sender<AgentEvent>,
        command_receiver: mpsc::Receiver<UserCommand>,
        event_throttle_ms: Option<u64>,
        simplified_tool_events: bool,
        skill_prompt_context: Option<SkillPromptContext>,
        interceptor_config: Option<InterceptorConfig>,
        execution_middleware: Option<Arc<dyn ToolExecutionMiddleware>>,
    ) -> Self {
        let parsing_config = task.agent_config.get_tool_parsing_config();
        let throttle_ms = event_throttle_ms.unwrap_or(0);
        // The opt-in stream idle timeout applies to this agent's requests
        // only, and clones of a client share its credentials.
        let llm_client = match task.agent_config.llm_retry_config.stream_idle_timeout_ms {
            Some(timeout) if timeout > 0 => Arc::new(
                (*llm_client)
                    .clone()
                    .with_stream_idle_timeout(Duration::from_millis(timeout)),
            ),
            _ => llm_client,
        };
        let now = Instant::now();
        // The tools offered are the only tools the model can call, so a call
        // to any other one is answered as unavailable, in either tool calling
        // mode.
        let all_tools = tool_registry;
        let (tool_registry, runnable_tools) =
            super::registries(&all_tools, &task.agent_config.tool_config);
        for name in runnable_tools.list_tool_names() {
            if let Some(tool) = runnable_tools.get(&name) {
                tool.reset_context(task.id);
            }
        }

        Self {
            task,
            llm_client,
            tool_registry,
            runnable_tools,
            all_tools,
            command_sender: None,
            event_sender,
            command_receiver,
            parsing_config,
            event_throttle_duration: Duration::from_millis(throttle_ms),
            simplified_tool_events,
            text_buffer: String::new(),
            reasoning_buffer: String::new(),
            last_text_emit_time: now,
            last_reasoning_emit_time: now,
            recovery: RecoveryState::default(),
            current_request_is_fallback: false,
            openai_routes: std::sync::Mutex::default(),
            cache_monitor: CacheMonitorState::default(),
            stop_requested: false,
            deferring_tool_errors: false,
            failed_on_tool_error: false,
            suspended_tools: false,
            details_sent_with: None,
            last_reported_state: std::sync::Mutex::new(None),
            command_wait: None,
            host_decisions: super::HostDecisions::default(),
            #[cfg(test)]
            scripted_responses: std::sync::Mutex::new(VecDeque::new()),
            #[cfg(test)]
            requested_models: Arc::default(),
            #[cfg(test)]
            trace: loop_trace::LoopTrace::for_current_test(),
            skill_prompt_context,
            interceptor_config,
            execution_middleware,
            turn_context: None,
            context_ids: Vec::new(),
            context_receipts: Vec::new(),
            handover_hook: None,
            handover_threshold: Default::default(),
            step_left_out: false,
            snapshots: Default::default(),
            host_stop: crate::stop::StopSignal::never(),
            image_sink: None,
            calls_stop: crate::stop::StopSource::new(),
            context_arrivals: crate::tool::ContextSource::new(),
            #[cfg(any(unix, windows))]
            background_jobs: None,
            slow_down_cache_checked: false,
            handover_skip_warned: false,
            tool_context_cursor: 0,
            file_tree_baseline: None,
            file_tree_error: None,
            bytes_per_token: result_budget::DEFAULT_BYTES_PER_TOKEN,
            sent_request: None,
            request_sent_at: None,
            answered_request: None,
            overflow_recoveries: 0,
        }
    }

    /// Binds the task's tools to its command channel
    /// ([`Tool::bind_runtime`](crate::tool::Tool::bind_runtime)), and its
    /// background jobs, whose notes go there.
    pub(super) fn bind_tools(&mut self, sender: &mpsc::Sender<UserCommand>) {
        self.command_sender = Some(sender.downgrade());
        for name in self.runnable_tools.list_tool_names() {
            if let Some(tool) = self.runnable_tools.get(&name) {
                tool.bind_runtime(self.task.id, sender.downgrade());
            }
        }
        #[cfg(any(unix, windows))]
        if let Some(jobs) = &self.background_jobs {
            jobs.bind_runtime(self.task.id, sender.downgrade());
        }
    }

    /// Reports the task to the snapshot sink, if there is one, at a safe point
    /// (see [`TaskSnapshotSink`](crate::snapshot::TaskSnapshotSink)). With
    /// `durable`, returns once the sink has saved it.
    async fn report_task(&mut self, durable: bool) {
        #[cfg(test)]
        self.trace.snapshot(&self.task, durable);
        self.snapshots.report(&self.task, durable).await;
    }

    /// A prompt builder for the runtime's messages to the model (without
    /// the tool definitions, which only the system prompt lists).
    fn prompts(&self) -> PromptBuilder<'_> {
        PromptBuilder::new(&self.task.agent_config, vec![], &self.parsing_config, None)
    }

    fn is_native_mode(&self) -> bool {
        self.task.agent_config.tool_config.tool_calling_mode == ToolCallingMode::Native
    }

    /// The start of a pass, after its snapshot. A stop requested since the
    /// last pass, or a task that ended, leaves the loop.
    async fn pass_start(&mut self) -> Result<Flow, ArkoAgentsError> {
        if self.stop_requested {
            // Suspended while tool calls ran, in the state the turn left
            // it in, which is reported as a suspension always is, unless
            // a call already ended the task and that was reported.
            let ended_and_reported = self.task.current_state.is_terminal() && self.state_reported();
            if std::mem::take(&mut self.suspended_tools) && !ended_and_reported {
                self.emit_event(AgentEvent::TaskStateChanged(
                    self.task.current_state.clone(),
                ))
                .await?;
            }
            return Ok(Flow::Exit);
        }
        if self.task.current_state.is_terminal() {
            log::info!(
                "Task {} reached terminal state: {:?}",
                self.task.id,
                self.task.current_state
            );
            return Ok(Flow::Exit);
        }
        Ok(Flow::Proceed)
    }

    /// A pass that ends before its turn's calls (the turn was answered
    /// with a note, or no usable turn came). `Exit` for a task that ended,
    /// `NextPass` otherwise.
    fn end_of_pass(&self) -> Flow {
        if self.task.current_state.is_terminal() {
            Flow::Exit
        } else {
            Flow::NextPass
        }
    }

    /// Runs the agent loop to completion.
    pub async fn run(mut self) -> Result<Task, ArkoAgentsError> {
        self.check_config()?;
        self.start().await?;

        loop {
            // Every turn boundary, pause, and wait passes here.
            self.report_task(false).await;
            step!(self.pass_start().await?);

            if self.task.current_state.is_awaiting_approval() {
                step!(self.wait_for_command().await?);
            }
            step!(self.turn_boundary().await?);

            let turn = match self.model_turn().await? {
                ModelTurn::Streamed(turn) => {
                    self.request_answered();
                    turn
                }
                ModelTurn::Ended(Flow::Exit) => break,
                ModelTurn::Ended(_) => continue,
            };
            // The model's turn is in the conversation, and its calls haven't run.
            self.report_task(false).await;

            if self.is_native_mode() {
                step!(self.native_turn(turn).await?);
            } else {
                step!(self.text_turn(turn).await?);
            }

            if self.task.current_state.is_terminal() {
                break;
            }
        }

        self.finish().await
    }

    /// The end of the run, however the loop stopped. Context taken is
    /// kept, the task reported, and `TaskStreamEnd` sent.
    async fn finish(mut self) -> Result<Task, ArkoAgentsError> {
        self.take_last_context().await;
        // Whatever stopped the loop, context it took is not lost.
        self.keep_taken_context()?;
        // Reported if the host still listens.
        let _ = self.emit_context_receipts().await;
        self.report_task(false).await;
        self.flush_throttled_text().await?;
        self.flush_throttled_reasoning().await?;
        self.emit_event(AgentEvent::TaskStreamEnd)
            .await
            .map_err(|e| {
                log::error!(
                    "Task {}: Failed to send TaskStreamEnd event: {}",
                    self.task.id,
                    e
                );
                e
            })?;

        log::info!(
            "Agent loop finished for task ID: {}. Final state: {:?}",
            self.task.id,
            self.task.current_state
        );
        Ok(self.task)
    }

    /// Takes the context sent after the loop's last read of its channel
    /// (a moved call's result in a note, say), which dropping the channel
    /// would lose though its sender counts it delivered. The channel is
    /// closed first, so anything sent later fails to send, and the sender
    /// keeps it (a terminal note waits for the owner's next runtime).
    async fn take_last_context(&mut self) {
        self.command_receiver.close();
        // `None` once the channel is empty and no sender holds a permit.
        while let Some(command) = self.command_receiver.recv().await {
            match command {
                UserCommand::InjectContext { content } => self.queue_context_injection(content),
                other => log::debug!(
                    "Task {}: command {other:?} came after the run ended. Ignored.",
                    self.task.id
                ),
            }
        }
    }

    /// Whether the last `TaskStateChanged` reported the task's current
    /// state.
    fn state_reported(&self) -> bool {
        self.last_reported_state.lock().unwrap().as_ref() == Some(&self.task.current_state)
    }

    async fn emit_event(&self, event: AgentEvent) -> Result<(), ArkoAgentsError> {
        #[cfg(test)]
        self.trace.event(&event);
        if let AgentEvent::TaskStateChanged(state) = &event {
            *self.last_reported_state.lock().unwrap() = Some(state.clone());
        }
        // A failed send hands the event back, for the error.
        if let Err(error) = self.event_sender.send(event).await {
            let err_msg = format!("Failed to send AgentEvent: {:?}", error.0);
            log::error!("{}", err_msg);
            return Err(ArkoAgentsError::ChannelSend(err_msg));
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "loop_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "loop_trace.rs"]
mod loop_trace;

#[cfg(test)]
#[path = "golden_tests.rs"]
mod golden_tests;

#[cfg(test)]
#[path = "retry_tests.rs"]
mod retry_tests;

#[cfg(test)]
#[path = "recovery_tests.rs"]
mod recovery_tests;

#[cfg(test)]
#[path = "long_run_tests.rs"]
mod long_run_tests;

#[cfg(test)]
#[path = "refusal_tests.rs"]
mod refusal_tests;

#[cfg(test)]
#[path = "monitor_tests.rs"]
mod monitor_tests;

#[cfg(test)]
#[path = "image_tests.rs"]
mod image_tests;

#[cfg(test)]
#[path = "context_tests.rs"]
mod context_tests;

#[cfg(test)]
#[path = "tool_call_tests.rs"]
mod tool_call_tests;

#[cfg(test)]
#[path = "nested_tests.rs"]
mod nested_tests;

#[cfg(test)]
#[path = "injection_tests.rs"]
mod injection_tests;

#[cfg(test)]
#[path = "network_tests.rs"]
mod network_tests;

#[cfg(test)]
#[path = "parallel_tests.rs"]
mod parallel_tests;

#[cfg(test)]
#[path = "background_tests.rs"]
mod background_tests;

#[cfg(test)]
#[path = "command_wait_tests.rs"]
mod command_wait_tests;

#[cfg(test)]
#[path = "handover_tests.rs"]
mod handover_tests;

#[cfg(test)]
#[path = "snapshot_tests.rs"]
mod snapshot_tests;

#[cfg(test)]
#[path = "result_limit_tests.rs"]
mod result_limit_tests;

#[cfg(test)]
#[path = "message_user_tests.rs"]
mod message_user_tests;

#[cfg(test)]
#[path = "text_reply_tests.rs"]
mod text_reply_tests;

#[cfg(test)]
#[path = "tool_less_tests.rs"]
mod tool_less_tests;

#[cfg(test)]
#[path = "request_started_tests.rs"]
mod request_started_tests;

#[cfg(test)]
#[path = "latest_request_tests.rs"]
mod latest_request_tests;

#[cfg(test)]
#[path = "user_image_tests.rs"]
mod user_image_tests;

#[cfg(test)]
#[path = "reconfigure_tests.rs"]
mod reconfigure_tests;

#[cfg(test)]
#[path = "question_tests.rs"]
mod question_tests;
