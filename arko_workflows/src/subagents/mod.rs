//! Background subagents work while the agent that started them continues its
//! own work.
//!
//! Enable [`WorkflowBuilder::subagents`](crate::WorkflowBuilder::subagents)
//! to give callers in
//! [`WorkflowServicesConfig`](crate::services::WorkflowServicesConfig) tools
//! for working with their targets:
//!
//! - `start_agent` starts a background run and immediately returns an ID like
//!   `r1`.
//! - `message_agent` sends a message and `wait_for_agents` waits for reports
//!   and messages.
//! - `list_agents` lists runs and `stop_agent` stops one.
//!
//! A subagent gets `message_agent` and `wait_for_agents` to talk to the run
//! that started it (its lead). With the lead's permission it can also talk to
//! the lead's other runs (its peers).
//!
//! Each subagent shares the workflow's ledger, checkpoints, budget, policies,
//! hooks, and notes. It runs outside its lead's tool call, so it can keep
//! running after the lead finishes or stops. Stopping or cancelling the
//! workflow stops its subagents too.
//!
//! A subagent can start its own subagents up to
//! [`SubagentsConfig::max_depth`]. Stopping it with
//! [`Workflow::stop_subagent`](crate::Workflow::stop_subagent) or its lead's
//! `stop_agent` stops all active and queued descendants with the same
//! wrap-up. Any other end to a subagent run also stops its descendants
//! because they'd have nobody to report to. Each learns which run ended or
//! stopped.
//!
//! A subagent normally can't finish until its own subagents finish. While any
//! remain active or queued, `complete_task` lists them and tells the caller
//! what to do. A run being stopped can report immediately. After five
//! consecutive refusals the next call succeeds and any subagents still
//! working stop with the run.
//!
//! Each run has a mailbox for reports, failures, stops, and messages. The
//! first applicable delivery method wins:
//!
//! - A `wait_for_agents` call waiting for an item returns it in full if it
//!   fits the result limit.
//! - An active recipient gets the item at its next turn boundary in
//!   `# Workflow context update`. A long item arrives as an excerpt with the
//!   path to the full text.
//! - Otherwise the item stays in the mailbox. A finished subagent continues
//!   with it. For a host-driven run the workflow sends
//!   [`SubagentEventKind::NewsWaiting`]. The host can continue the run with
//!   [`Workflow::continue_agent`](crate::Workflow::continue_agent) to receive
//!   the news at the first turn boundary or collect it with
//!   [`Workflow::take_news`](crate::Workflow::take_news).
//!
//! Checkpoints save the runs, mailboxes, and workspaces. After a resume,
//! previously active runs are `interrupted`.
//! [`Workflow::resume_subagents`](crate::Workflow::resume_subagents)
//! relaunches them unless the lead is itself a subagent and neither active
//! nor relaunched. Runs without an active lead stop instead. A message can
//! restart them.

mod board;
pub(crate) use board::context_arrived_says;
#[cfg(any(unix, windows))]
mod liveness;
#[cfg(any(unix, windows))]
pub(crate) use liveness::WorkerRuns;
#[cfg(test)]
mod delivery_tests;
#[cfg(test)]
mod nesting_tests;
#[cfg(test)]
mod retry_cap_tests;
#[cfg(test)]
mod skills_tests;
#[cfg(test)]
mod tests;
mod tools;
pub mod workspace;

use std::collections::BTreeMap;
use std::num::NonZeroUsize;
use std::path::PathBuf;
use std::sync::Arc;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use arko_agents::{AgentConfig, ContextSignal, StopSignal, TaskContext, ToolParameterDefinition};

use crate::workflow::result::AgentResult;

pub(crate) use board::Board;
pub use tools::{
    LINK_AGENTS_TOOL_NAME, LIST_AGENTS_TOOL_NAME, MESSAGE_AGENT_TOOL_NAME, START_AGENT_TOOL_NAME,
    STOP_AGENT_TOOL_NAME, SUBAGENT_TOOL_NAMES, WAIT_FOR_AGENTS_TOOL_NAME,
};
pub(crate) use tools::{
    LinkAgentsTool, ListAgentsTool, MessageAgentTool, StartAgentTool, StopAgentTool,
    WaitForAgentsTool,
};
pub use workspace::{GitWorktreeProvider, IsolatedWorkspace, WorkspaceProvider, WorkspaceRequest};

/// The default [`SubagentsConfig::max_running`] of 4.
pub const DEFAULT_MAX_RUNNING: usize = 4;

/// The default [`SubagentsConfig::max_peer_messages`] of 20.
pub const DEFAULT_MAX_PEER_MESSAGES: u32 = 20;

/// The longest mailbox item a context update shows whole, 16 KiB in bytes.
/// A longer one is shown as an excerpt, with the file that holds all of it
/// (`wait_for_agents` returns it whole, up to the limit of its result for an
/// agent in Claude Code).
pub const MAX_MAIL_BYTES: usize = 16 * 1024;

/// About this many bytes of mail go into one context update. The rest come
/// at the next turn boundary. The first item always goes.
pub const UPDATE_MAX_MAIL_BYTES: usize = 48 * 1024;

/// How background subagents work in a workflow. See the [module](self).
///
/// Who may start which agent is
/// [`WorkflowServicesConfig`](crate::services::WorkflowServicesConfig)'s
/// callers and targets.
#[derive(Clone)]
pub struct SubagentsConfig {
    /// At most this many subagents run at once, workflow-wide. A start (or a
    /// restart) over it waits in a queue, first come first served. `None` allows
    /// any number. A subagent that waits in `wait_for_agents` for subagents of
    /// its own holds no place while it waits, or the runs it waits for could
    /// never start. The number running may pass the limit by the waiters that
    /// woke since. Default [`DEFAULT_MAX_RUNNING`].
    pub max_running: Option<NonZeroUsize>,
    /// How deep subagents may nest. A run may start subagents while its own
    /// depth is less than this (a run the host starts has depth 0, its
    /// subagents depth 1). With the default of 1, subagents start no subagents and are
    /// not offered `run_workflow_agent`.
    pub max_depth: u32,
    /// The lead may let its subagents message each other (`start_agent`'s
    /// `peers` and `link_agents`). Default on.
    pub peer_messages: bool,
    /// How many messages two subagents may send each other between two of
    /// their lead's messages to either of them. Default
    /// [`DEFAULT_MAX_PEER_MESSAGES`].
    pub max_peer_messages: u32,
    /// The lead gets a copy of every message its subagents send each other.
    /// A copy doesn't end its waits or start a turn of it. Default off.
    pub copy_peer_messages_to_lead: bool,
    /// `start_agent`'s `workspace` may name any directory. By default it must
    /// be inside the caller's own working directory, as
    /// [`arko_agents::utils::is_path_in_workspace`] judges it.
    pub workspaces_anywhere: bool,
    /// Callers are offered `run_workflow_agent` too (it runs an agent to
    /// completion inside the call). Default on.
    pub offer_blocking_tool: bool,
    /// A subagent's `ask_user` question goes to its lead as a message, and
    /// the lead's next message to it is the answer. On by default. When off, the
    /// question goes to the workflow's
    /// [`UserInputHandler`](crate::user_input::UserInputHandler), as other
    /// runs' questions do.
    pub questions_to_lead: bool,
    /// Creates and removes isolated workspaces (`start_agent`'s `isolated`).
    pub workspace_provider: Option<Arc<dyn WorkspaceProvider>>,
    /// Adjusts a subagent's configuration as it starts.
    pub hook: Option<Arc<dyn SubagentHook>>,
    /// Context for each run's first message, such as the project's
    /// instructions. See [`StartContext`].
    pub start_context: Option<StartContext>,
    /// The host's own `start_agent` parameters, whose values the
    /// [hook](Self::hook) receives.
    pub start_parameters: Vec<ToolParameterDefinition>,
    /// The host's own `message_agent` parameters, added to `message_agent`'s
    /// tool definition.
    pub message_parameters: Vec<ToolParameterDefinition>,
    /// A subagent fails as soon as this many of its model requests have
    /// failed in a row. The agent's own retries count, and so do its waits
    /// for rate limits and overloaded errors. A model response resets the
    /// count, and it starts again when the run is resumed or continued. The
    /// subagents of a failed subagent stop with it. It never applies to a
    /// run the host drives. `None` sets no cap, which is the default.
    /// [`Workflow::set_max_failed_requests`](crate::Workflow::set_max_failed_requests)
    /// changes it while the workflow runs.
    pub max_failed_requests: Option<u32>,
}

impl Default for SubagentsConfig {
    fn default() -> Self {
        Self {
            max_running: NonZeroUsize::new(DEFAULT_MAX_RUNNING),
            max_depth: 1,
            peer_messages: true,
            max_peer_messages: DEFAULT_MAX_PEER_MESSAGES,
            copy_peer_messages_to_lead: false,
            workspaces_anywhere: false,
            offer_blocking_tool: true,
            questions_to_lead: true,
            workspace_provider: None,
            hook: None,
            start_context: None,
            start_parameters: Vec::new(),
            message_parameters: Vec::new(),
            max_failed_requests: None,
        }
    }
}

impl std::fmt::Debug for SubagentsConfig {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SubagentsConfig")
            .field("max_running", &self.max_running)
            .field("max_depth", &self.max_depth)
            .field("peer_messages", &self.peer_messages)
            .field("max_peer_messages", &self.max_peer_messages)
            .field(
                "copy_peer_messages_to_lead",
                &self.copy_peer_messages_to_lead,
            )
            .field("workspaces_anywhere", &self.workspaces_anywhere)
            .field("offer_blocking_tool", &self.offer_blocking_tool)
            .field("questions_to_lead", &self.questions_to_lead)
            .field("workspace_provider", &self.workspace_provider.is_some())
            .field("hook", &self.hook.is_some())
            .field("start_context", &self.start_context.is_some())
            .field(
                "start_parameters",
                &self
                    .start_parameters
                    .iter()
                    .map(|parameter| &parameter.name)
                    .collect::<Vec<_>>(),
            )
            .field(
                "message_parameters",
                &self
                    .message_parameters
                    .iter()
                    .map(|parameter| &parameter.name)
                    .collect::<Vec<_>>(),
            )
            .field("max_failed_requests", &self.max_failed_requests)
            .finish()
    }
}

impl SubagentsConfig {
    /// At most `max` subagents run at once (at least 1). See
    /// [`max_running`](Self::max_running).
    pub fn max_running(mut self, max: usize) -> Self {
        self.max_running = NonZeroUsize::new(max.max(1));
        self
    }

    /// Any number of subagents may run at once.
    pub fn unlimited(mut self) -> Self {
        self.max_running = None;
        self
    }

    /// See [`max_depth`](Self::max_depth).
    pub fn max_depth(mut self, depth: u32) -> Self {
        self.max_depth = depth;
        self
    }

    /// See [`peer_messages`](Self::peer_messages).
    pub fn peer_messages(mut self, enabled: bool) -> Self {
        self.peer_messages = enabled;
        self
    }

    /// See [`max_peer_messages`](Self::max_peer_messages).
    pub fn max_peer_messages(mut self, max: u32) -> Self {
        self.max_peer_messages = max;
        self
    }

    /// See [`copy_peer_messages_to_lead`](Self::copy_peer_messages_to_lead).
    pub fn copy_peer_messages_to_lead(mut self, enabled: bool) -> Self {
        self.copy_peer_messages_to_lead = enabled;
        self
    }

    /// See [`workspaces_anywhere`](Self::workspaces_anywhere).
    pub fn workspaces_anywhere(mut self) -> Self {
        self.workspaces_anywhere = true;
        self
    }

    /// See [`offer_blocking_tool`](Self::offer_blocking_tool).
    pub fn offer_blocking_tool(mut self, enabled: bool) -> Self {
        self.offer_blocking_tool = enabled;
        self
    }

    /// See [`questions_to_lead`](Self::questions_to_lead).
    pub fn questions_to_lead(mut self, enabled: bool) -> Self {
        self.questions_to_lead = enabled;
        self
    }

    /// Offers `start_agent`'s `isolated`, backed by `provider`.
    pub fn workspace_provider(mut self, provider: Arc<dyn WorkspaceProvider>) -> Self {
        self.workspace_provider = Some(provider);
        self
    }

    /// Adjusts each subagent's configuration as it starts. See
    /// [`SubagentHook`].
    pub fn hook(mut self, hook: Arc<dyn SubagentHook>) -> Self {
        self.hook = Some(hook);
        self
    }

    /// Gives each run context in its first message. See [`StartContext`].
    pub fn start_context(mut self, context: StartContext) -> Self {
        self.start_context = Some(context);
        self
    }

    /// See [`max_failed_requests`](Self::max_failed_requests).
    pub fn max_failed_requests(mut self, max: u32) -> Self {
        self.max_failed_requests = Some(max);
        self
    }

    /// Adds a parameter of the host's own to `start_agent`. Its value, as
    /// the caller gave it, reaches the [hook](Self::hook) in
    /// [`StartRequest::parameters`].
    pub fn start_parameter(mut self, parameter: ToolParameterDefinition) -> Self {
        self.start_parameters.push(parameter);
        self
    }

    /// Adds a parameter of the host's own to `message_agent`.
    pub fn message_parameter(mut self, parameter: ToolParameterDefinition) -> Self {
        self.message_parameters.push(parameter);
        self
    }

    pub(crate) fn validate(&self) -> Result<(), crate::WorkflowError> {
        for (tool_name, reserved, extra) in [
            (
                "start_agent",
                tools::START_PARAMETERS,
                &self.start_parameters,
            ),
            (
                "message_agent",
                tools::MESSAGE_PARAMETERS,
                &self.message_parameters,
            ),
        ] {
            let mut seen = std::collections::HashSet::new();
            for parameter in extra {
                if reserved.contains(&parameter.name.as_str()) {
                    return Err(crate::WorkflowError::BuilderInvalid(format!(
                        "{tool_name} already has a parameter '{}'",
                        parameter.name
                    )));
                }
                if !seen.insert(parameter.name.as_str()) {
                    return Err(crate::WorkflowError::BuilderInvalid(format!(
                        "{tool_name} parameter '{}' is added twice",
                        parameter.name
                    )));
                }
            }
        }
        Ok(())
    }
}

/// What a subagent is started with, for [`SubagentHook::prepare`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StartRequest {
    pub workflow_run_id: Uuid,
    /// The subagent's run id (its task id).
    pub run_id: Uuid,
    /// Its short id, such as `r1`.
    pub handle: String,
    /// The agent it runs.
    pub agent: String,
    /// The run that started it, and its agent.
    pub caller_run_id: Uuid,
    pub caller_agent: String,
    /// The task as the caller gave it.
    pub task: String,
    /// The values the caller gave the host's own `start_agent` parameters
    /// ([`SubagentsConfig::start_parameter`]), by name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub parameters: BTreeMap<String, Value>,
}

/// The live `start_agent` call that starts a subagent, passed to
/// [`SubagentHook::prepare_start`].
#[derive(Debug, Clone, Default)]
#[non_exhaustive]
pub struct StartCall {
    /// The runtime's ID of the `start_agent` call, if known.
    pub tool_call_id: Option<Uuid>,
    /// The model's ID of the `start_agent` call, if it gave one
    /// ([`TaskContext::call_id`]).
    pub call_id: Option<String>,
    /// Fires when the caller's run is stopping ([`TaskContext::stop`]).
    pub stop: StopSignal,
    /// Fires when a note, waking mail, or other context arrives for the
    /// caller's run while the hook waits ([`TaskContext::context_arrived`]).
    pub context_arrived: ContextSignal,
}

impl StartCall {
    /// Builds the call context from `context`, the running `start_agent`
    /// call's [`TaskContext`].
    pub fn from_task_context(context: &TaskContext<'_>) -> Self {
        Self {
            tool_call_id: context.tool_call_id,
            call_id: context.call_id.clone(),
            stop: context.stop.clone(),
            context_arrived: context.context_arrived.clone(),
        }
    }
}

/// What [`SubagentHook::prepare_start`] decided for a live `start_agent`
/// call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartOutcome {
    /// Start the subagent with the prepared configuration.
    Start,
    /// Returns this text from `start_agent` without starting the subagent or
    /// raising a tool error. For example, if a note arrived while the hook
    /// waited for approval, the caller can read it without failing the call.
    NotStarted(String),
}

/// A hook for changing a subagent's initial configuration. For example, a
/// host parameter of `start_agent` can set the prompt cache. Register a hook
/// with [`SubagentsConfig::hook`]. A closure of type
/// `Fn(&StartRequest, &mut AgentConfig) -> Result<(), String>` also works.
#[async_trait]
pub trait SubagentHook: Send + Sync {
    /// Adjusts the registered `config` of `request.agent` for this run. An
    /// error prevents startup and tells the caller why.
    ///
    /// On checkpoint resume or handover preparation, the workflow calls
    /// `prepare` again for each saved subagent run. It compares the saved
    /// configuration with the registered one after applying the same changes.
    /// Make the same changes for the same request and don't wait for user
    /// input.
    fn prepare(&self, request: &StartRequest, config: &mut AgentConfig) -> Result<(), String>;

    /// Async counterpart to [`prepare`](Self::prepare), called only for a
    /// live `start_agent` call, with `call`'s stop and context-arrival
    /// signals so a host can wait on user approval asynchronously and wake
    /// on a stop or a note. Returning [`StartOutcome::NotStarted`] returns
    /// its text as the `start_agent` tool result without starting the
    /// subagent or failing the call, and returning `Err` refuses the start
    /// as a tool error. The default delegates to [`prepare`](Self::prepare).
    async fn prepare_start(
        &self,
        request: &StartRequest,
        config: &mut AgentConfig,
        call: &StartCall,
    ) -> Result<StartOutcome, String> {
        let _ = call;
        self.prepare(request, config).map(|()| StartOutcome::Start)
    }

    /// A few words about `record`'s run that its lead is told more of, such
    /// as the model it runs on and what it costs so far, or `None` (the
    /// default). `start_agent`'s result ends with it, and `list_agents` shows
    /// it under the run's task. It is called each time, without any lock of
    /// the workflow held, so it should be quick. A panic in it is logged
    /// and counts as no description.
    fn describe(&self, record: &SubagentRecord) -> Option<String> {
        let _ = record;
        None
    }

    /// Returns text to append to the lead's news about `record` or `None`
    /// (the default). For example, report the run's usage. The workflow trims
    /// the text and ignores blank replies. It adds the text after a blank
    /// line when a run finishes, fails, or stops and when a checkpoint
    /// restores a previously active run.
    ///
    /// `record` describes the run as it ended. `result` contains the recorded
    /// result if available. A run stopped before startup has none. Read usage
    /// from [`AgentResult::info`] rather than from the workflow. During
    /// restore, the workflow hasn't been built yet.
    ///
    /// The hook runs at the end of the run without holding workflow locks.
    /// Keep it quick. A panic is logged and adds no text.
    fn report_note(&self, record: &SubagentRecord, result: Option<&AgentResult>) -> Option<String> {
        let _ = (record, result);
        None
    }

    /// Returns whether to offer `start_agent`, `list_agents`, `stop_agent`,
    /// `link_agents`, and `run_workflow_agent`. The default `true` offers
    /// them to subagents of a caller agent below
    /// [`SubagentsConfig::max_depth`]. Returning `false` prevents the run
    /// from starting agents even if it tries. It keeps `message_agent` and
    /// `wait_for_agents` for talking to its lead and peers.
    ///
    /// Only subagent runs use this hook. The workflow checks it on startup,
    /// continuation, reconfiguration, recovery, and resume. Decide from
    /// `record` (for example, `parameters` and `depth`) and return the same
    /// answer each time for the same record. This hook can narrow the depth
    /// limit but can't extend it.
    fn offers_start_tools(&self, record: &SubagentRecord) -> bool {
        let _ = record;
        true
    }
}

impl<F> SubagentHook for F
where
    F: Fn(&StartRequest, &mut AgentConfig) -> Result<(), String> + Send + Sync,
{
    fn prepare(&self, request: &StartRequest, config: &mut AgentConfig) -> Result<(), String> {
        self(request, config)
    }
}

/// Gives a subagent run context in its first message as it starts, such as
/// the project's instructions. The message starts with the text it returns
/// (under the host's own headings), and the task follows under `# Your
/// task`. `None`, or blank text, leaves the message as it is without it.
/// Set with [`SubagentsConfig::start_context`].
///
/// It is called once per run, as the run starts (or, when it was stopped
/// before it started, as it starts later), so a change in the host's
/// context reaches the runs started after it. The text is part of the
/// run's task prompt. A handover restates it, and the run keeps it when it
/// is continued or resumed.
pub type StartContext = Arc<dyn Fn(&StartRequest) -> Option<String> + Send + Sync>;

/// Where a subagent is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubagentState {
    /// Waiting for a place under [`SubagentsConfig::max_running`].
    Queued,
    Running,
    /// It completed. Its report went to its lead. A message continues it.
    Finished,
    /// It ended without finishing (an error, or a pause no one can answer).
    /// A message continues it if its run can go on.
    Failed,
    /// The lead or host stopped the run, or the workflow stopped. A message
    /// restarts the run where it left off.
    Stopped,
    /// The workflow ended while it ran (it resumed from a checkpoint since).
    /// [`Workflow::resume_subagents`](crate::Workflow::resume_subagents) or a
    /// message restarts it.
    Interrupted,
    /// Its isolated workspace was removed, or is being removed. It can't run
    /// again.
    Closed,
}

impl SubagentState {
    /// Running or waiting to run.
    pub fn is_active(self) -> bool {
        matches!(self, Self::Queued | Self::Running)
    }

    pub(crate) fn describe(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Finished => "finished",
            Self::Failed => "failed",
            Self::Stopped => "stopped",
            Self::Interrupted => "interrupted (the workflow stopped while it ran)",
            Self::Closed => "closed (its workspace was removed)",
        }
    }
}

/// How a queued subagent starts once it has a place.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PendingLaunch {
    /// A new run, with this initial prompt.
    Start { prompt: String },
    /// Its run goes on (continued, restarted, or recovered), with this
    /// message (may be empty).
    Resume { message: String },
}

/// A background subagent, as the workflow records it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SubagentRecord {
    /// Its run id (task id).
    pub run_id: Uuid,
    /// Its short id, such as `r1`.
    pub handle: String,
    pub agent: String,
    /// The run that started it (its lead), and its agent.
    pub caller_run_id: Uuid,
    pub caller_agent: String,
    /// Its depth, one more than its lead's.
    pub depth: u32,
    /// The task as its lead gave it.
    pub task: String,
    /// Its working directory.
    pub workspace: PathBuf,
    /// Its isolated workspace, when it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub isolated: Option<IsolatedWorkspace>,
    /// The values of the host's own `start_agent` parameters.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub parameters: BTreeMap<String, Value>,
    /// The other runs of its lead it may message (and that may message it).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub peers: Vec<Uuid>,
    /// It may message every other run of its lead, and they it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub all_peers: bool,
    /// The group its lead started it in. The runs of a group may message
    /// each other, whichever started first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    pub state: SubagentState,
    pub created: DateTime<Utc>,
    /// When its state last changed.
    pub since: DateTime<Utc>,
    /// Its latest report (its `complete_task` summary).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub report: Option<String>,
    /// Why it failed or was stopped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// How it starts once it has a place (while queued).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending: Option<PendingLaunch>,
    /// Its lead stopped it, with this reason (until it runs again).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stopped_by_caller: Option<String>,
    /// A stop accepted for the current launch, kept until it ends so that
    /// a checkpoint taken during startup preserves the stop.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop_requested: Option<crate::StopRecord>,
    /// It waits for its lead's answer to a question.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub asking: bool,
    /// Its lead's conversation was cut back to before the call that started
    /// it (`ContinueOptions::cut_back_to`), so that conversation never
    /// started it, so its mail stays here, withheld from its lead
    /// ([`MailItem::withheld`]). If it still ran, it was stopped then, with
    /// its own subagents.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub detached: bool,
}

/// Who sent a mailbox item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MailSender {
    /// An agent run.
    Run(Uuid),
    /// The workflow, on behalf of its host.
    Host,
}

/// What a mailbox item is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MailKind {
    /// A subagent finished. The body is its report.
    Report,
    /// A subagent ended without finishing. The body says why.
    Failed,
    /// A subagent was stopped. The body says why, with its progress report.
    Stopped,
    /// A message.
    Message,
    /// A subagent's question for its lead, which waits for the answer.
    Question,
    /// A copy, for a lead, of a message between two of its subagents.
    Copy,
}

impl MailKind {
    /// Whether an item of this kind ends a wait and starts a turn of a
    /// recipient that isn't running, for every kind but a copy.
    pub fn wakes(self) -> bool {
        self != Self::Copy
    }
}

/// An item in a run's mailbox.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MailItem {
    /// Its number in the workflow, from 1.
    pub id: u64,
    /// The run it is for.
    pub to: Uuid,
    pub from: MailSender,
    pub kind: MailKind,
    /// What the item is, as its recipient is told, such as "r1 (agent `coder`)
    /// finished. Its report:".
    pub heading: String,
    /// The full report, message, or reason.
    pub body: String,
    pub at: DateTime<Utc>,
    /// When it reached its recipient in a context update, a wait's result
    /// or a continuation's prompt, or taken by the host.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delivered_at: Option<DateTime<Utc>>,
    /// The file holding the whole body, for a body longer than
    /// [`MAX_MAIL_BYTES`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<PathBuf>,
    /// It was given before, but its recipient's conversation didn't hold it
    /// when the run ended (a result the runtime shortened, say), so it goes
    /// out again.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub resent: bool,
    /// Not given to its recipient. It is from a subagent the recipient's
    /// conversation no longer started ([`SubagentRecord::detached`]). It
    /// stays in the records for the host to show, and `delivered_at` is when
    /// it was set aside.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub withheld: bool,
}

impl MailItem {
    /// The marker the item starts with, by which a conversation is searched
    /// for it.
    pub(crate) fn marker(&self) -> String {
        format!("[mail {}]", self.id)
    }

    /// The marker the item ends with. It doesn't start with `[mail `, which
    /// views of a conversation count the items by.
    pub(crate) fn end_marker(&self) -> String {
        format!("[end of mail {}]", self.id)
    }

    /// Checks for both the start and end markers in `text`. A truncated item
    /// doesn't count.
    pub(crate) fn held_in(&self, text: &str) -> bool {
        text.contains(&self.marker()) && text.contains(&self.end_marker())
    }

    /// Returns the start marker and heading on one line, the trimmed body,
    /// and the end marker.
    pub fn text(&self) -> String {
        format!(
            "{} {}\n\n{}\n\n{}",
            self.marker(),
            self.heading,
            self.body.trim(),
            self.end_marker()
        )
    }

    /// [`Self::text`] if it is at most `max` bytes. Otherwise its first
    /// part, cut at a line, with the file that holds all of it and the line
    /// to read on from.
    pub(crate) fn text_within(&self, max: usize) -> String {
        let text = self.text();
        if text.len() <= max {
            return text;
        }
        let body = self.body.trim();
        let head = format!("{} {}\n\n", self.marker(), self.heading);
        let room = match &self.file {
            Some(file) => 400 + file.as_os_str().len(),
            None => 400,
        };
        let mut end = max.saturating_sub(head.len() + room).min(body.len());
        while !body.is_char_boundary(end) {
            end -= 1;
        }
        // The file is the heading, a blank line, and the body.
        let mut line = self.heading.matches('\n').count() + 3;
        if let Some(newline) = body[..end].rfind('\n') {
            line += body[..newline].matches('\n').count() + 1;
            end = newline;
        }
        let rest = match &self.file {
            Some(file) => format!(
                "All of it is in {}. Read on from line {line} (read_file with start_line {line}).",
                file.display()
            ),
            None => "The rest couldn't be saved to a file.".to_string(),
        };
        format!(
            "{head}{}\n\n[... cut here. {rest} ...]\n\n{}",
            &body[..end],
            self.end_marker()
        )
    }

    /// The item as a context update shows it, whole, or for a long body an
    /// excerpt with the file holding all of it, then its end marker. Every
    /// line after the first indented.
    pub(crate) fn excerpt(&self) -> String {
        let body = self.body.trim();
        let body = if body.len() <= MAX_MAIL_BYTES {
            body.to_string()
        } else {
            let mut end = MAX_MAIL_BYTES - 1024;
            while !body.is_char_boundary(end) {
                end -= 1;
            }
            let rest = match &self.file {
                Some(file) => format!(
                    "the whole text is in {} (read it with read_file)",
                    file.display()
                ),
                None => "wait_for_agents returns the whole text".to_string(),
            };
            format!("{}\n\n[... cut here: {rest} ...]", &body[..end])
        };
        format!(
            "{} {}\n{}\n{}",
            self.marker(),
            self.heading,
            body,
            self.end_marker()
        )
        .replace('\n', "\n  ")
    }
}

/// The subagents as a checkpoint saves them in
/// [`WorkflowState::subagents`](crate::persistence::state::WorkflowState::subagents).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SubagentsSnapshot {
    #[serde(default)]
    pub runs: Vec<SubagentRecord>,
    /// Every item not delivered yet, and the delivered ones whose recipient
    /// may not hold them yet (its run hasn't ended since).
    #[serde(default)]
    pub mail: Vec<MailItem>,
    /// The number of the last run id handed out (`r<n>`).
    #[serde(default)]
    pub last_handle: u32,
    /// The number of the last mailbox item.
    #[serde(default)]
    pub last_mail: u64,
    /// Messages two subagents sent each other since their lead last
    /// messaged either, as `(run, run, count)`, the smaller id first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub peer_counts: Vec<(Uuid, Uuid, u32)>,
}

/// Something that happened to a background subagent, from
/// [`Workflow::subscribe_subagents`](crate::Workflow::subscribe_subagents).
/// The events are also recorded in the run's event log. Their order relative
/// to the [`WorkflowEvent`](crate::WorkflowEvent)s of the same runs is not
/// guaranteed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SubagentEvent {
    pub timestamp: DateTime<Utc>,
    pub workflow_run_id: Uuid,
    /// The subagent's run id and short id, and its agent.
    pub run_id: Uuid,
    pub handle: String,
    pub agent_name: String,
    /// The run that started it, and its agent.
    pub caller_run_id: Uuid,
    pub caller_agent: String,
    pub kind: SubagentEventKind,
}

/// What a [`SubagentEvent`] reports.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SubagentEventKind {
    /// It waits for a place under [`SubagentsConfig::max_running`].
    Queued,
    /// Its run started.
    Started,
    /// The run continued after a message, restart, or recovery.
    Resumed,
    /// It completed with this report.
    Finished { summary: String },
    /// It ended without finishing.
    Failed { error: String },
    /// It was stopped by its lead (`by_caller`), else by the host or with
    /// the workflow.
    Stopped { reason: String, by_caller: bool },
    /// A message went from run `from` to run `to` (mailbox item `mail_id`).
    Message { mail_id: u64, from: Uuid, to: Uuid },
    /// Mailbox items reached run `to`.
    Delivered { to: Uuid, mail_ids: Vec<u64> },
    /// The lead (`caller_run_id`) isn't running and has news waiting, and
    /// mailbox items `mail_ids` are for it. Start a turn of it (continue
    /// or restart its run), and the news arrives at its first turn
    /// boundary. It may come more than once for the same news, and an item
    /// that goes out again has [`MailItem::resent`]. Check
    /// [`Workflow::pending_news`](crate::Workflow::pending_news). News that
    /// no subagent sent (a late answer from the user input handler) is
    /// about the run itself, so `run_id` and `caller_run_id` are both that
    /// run's, and `handle` is empty.
    NewsWaiting { mail_ids: Vec<u64> },
    /// Its isolated workspace was removed.
    WorkspaceRemoved,
}
