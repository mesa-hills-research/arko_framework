pub mod cancel;
pub mod config;
pub mod engine;
pub mod event_stream;
pub(crate) mod options;
pub mod result;
pub mod stop;

pub use options::{ContinueOptions, RunOptions};

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use arko_agents::{AgentConfig, InterceptionFailurePolicy, ToolResultInterceptor};
use arko_ai::LLMClient;

use crate::budget::{AddCostResult, BudgetManager, CostLedger};
use crate::context::SharedContext;
use crate::distillation::DistillationConfig;
use crate::durable::{DurableStepContext, DurableStepSpec, InDoubtContext, ResolveInDoubt};
use crate::error::WorkflowError;
use crate::freshness::{ActorId, ResourceId};
use crate::freshness::{ContextFreshnessConfig, ResourceTracker};
use crate::hooks::{HookCallback, HookPoint, HookRegistry};
use crate::memory::MemoryConfig;
use crate::messaging::registry::{AgentRegistry, AgentStatus};
use crate::messaging::tools::{
    LIST_RECIPIENTS_TOOL_NAME, SEND_MESSAGE_TOOL_NAME, WAIT_FOR_MESSAGE_TOOL_NAME,
};
use crate::messaging::wait::{WaitForMessageTimeout, WaitTimeouts};
use crate::messaging::{MessageBus, MessagingPolicy};
use crate::persistence::{PersistenceConfig, PersistenceManager};
use crate::services::{RUN_WORKFLOW_AGENT_TOOL_NAME, WorkflowServices, WorkflowServicesConfig};
use crate::user_input::UserInputHandler;
use crate::verification::CompletionVerifierConfig;
use crate::voting::{BallotConfig, BallotResult, BallotStore, CAST_VOTE_TOOL_NAME};
use crate::workflow::cancel::{
    Cancellation, DEFAULT_CANCEL_GRACE_PERIOD, RunControl, WorkflowCancelHandle,
};
use crate::workflow::config::{WorkflowConfig, WorkflowMetadata};
use crate::workflow::engine::{StartedRun, WorkflowEngine, fire_hooks_on_context};
use crate::workflow::result::{AgentResult, AgentRunStatus, WorkflowEvent, WorkflowResult};
use crate::workflow::stop::{Restart, RunStopIntent, StopRecord, StopRequest, StoppedRun};

/// A configured multi-agent workflow.
///
/// Created via [`WorkflowBuilder`]. Provides methods to run agents sequentially,
/// in parallel, or via non-blocking spawn with manual driving.
///
/// Each `Workflow` handles one run. You can stop it with
/// [`cancel`](Self::cancel), [`stop`](Self::stop), or a
/// [`WorkflowCancelHandle`]. A hook can also return `Abort`. Run calls in
/// progress return the stop error once their agents stop. Later calls return
/// it immediately.
pub struct Workflow {
    #[allow(dead_code)]
    config: WorkflowConfig,
    engine: WorkflowEngine,
    context: Arc<SharedContext>,
    /// What tells the `background_jobs` manager whether the agents' workers
    /// run, which counts while the workflow lives.
    #[cfg(any(unix, windows))]
    _worker_runs: Option<Arc<crate::subagents::WorkerRuns>>,
}

/// Dropping the workflow aborts its background subagents' drivers (see
/// [`crate::subagents`]). Their runs stop where they are, as after a crash.
/// The monitors its workers kept see no workers from then on.
impl Drop for Workflow {
    fn drop(&mut self) {
        self.context.subagents.abort_all();
    }
}

impl Workflow {
    /// Creates a new workflow builder.
    pub fn builder() -> WorkflowBuilder {
        WorkflowBuilder::new()
    }

    /// Run a named agent with the given prompt. Blocks until the agent completes.
    ///
    /// This is the simplest way to execute an agent. The workflow engine handles
    /// all event processing (hooks, context freshness, budget) internally.
    pub async fn run_agent(
        &self,
        agent_name: &str,
        prompt: &str,
    ) -> Result<AgentResult, WorkflowError> {
        // Boxed because an `AgentResult` is large, and each layer holding one
        // grows the future a host awaits on its own stack.
        Box::pin(async move {
            self.ensure_admitting().await?;
            let result = self
                .engine
                .run_agent(agent_name, prompt, &self.context)
                .await;
            self.finish_call(result, |hook| {
                hook.agent_name = Some(agent_name.to_string());
            })
            .await
        })
        .await
    }

    /// [`run_agent`](Self::run_agent) with `options`, such as a working
    /// directory of the run's own ([`RunOptions::workspace`]) or a
    /// configuration other than the agent's registered one
    /// ([`RunOptions::config`]).
    pub async fn run_agent_with(
        &self,
        agent_name: &str,
        prompt: &str,
        options: RunOptions,
    ) -> Result<AgentResult, WorkflowError> {
        Box::pin(async move {
            self.ensure_admitting().await?;
            let result = self
                .engine
                .run_agent_with(agent_name, prompt, options, &self.context)
                .await;
            self.finish_call(result, |hook| {
                hook.agent_name = Some(agent_name.to_string());
            })
            .await
        })
        .await
    }

    /// Settles a finished run call. A failure fires `OnWorkflowFailed` once
    /// (whose abort replaces the error), and once the run is stopped the call
    /// returns the stop's error and the stop is checkpointed. A pause (an
    /// agent waiting for input, or paused for a decision) and a cancellation
    /// are not failures.
    async fn finish_call<T>(
        &self,
        result: Result<T, WorkflowError>,
        configure: impl FnOnce(&mut crate::hooks::context::HookContext),
    ) -> Result<T, WorkflowError> {
        let mut result = result;
        if let Err(error) = &result
            && !matches!(error, WorkflowError::Cancelled)
            && !engine::is_pause(error)
            && !engine::is_run_stop(error)
            && let Err(hook_error) =
                fire_hooks_on_context(&self.context, HookPoint::OnWorkflowFailed, |hook| {
                    configure(hook);
                    hook.error_message = Some(error.to_string());
                })
        {
            result = Err(hook_error);
        }
        self.apply_stop(result).await
    }

    /// `Err` with the stop's error once the run is stopped.
    async fn ensure_running(&self) -> Result<(), WorkflowError> {
        self.apply_stop(Ok(())).await
    }

    /// `Err` with the stop's error once the run is stopped, and with
    /// `Cancelled` during a graceful stop's wrap-up, so no agent run starts
    /// then.
    async fn ensure_admitting(&self) -> Result<(), WorkflowError> {
        self.ensure_running().await?;
        self.context.run_control.check_admission(false)
    }

    /// Once the run is stopped, replaces the call's outcome with the stop's
    /// error and saves the checkpoint recording the stop.
    async fn apply_stop<T>(&self, result: Result<T, WorkflowError>) -> Result<T, WorkflowError> {
        match self.context.run_control.error() {
            Some(stop) => {
                self.engine.save_stop_checkpoint(&self.context).await;
                Err(stop)
            }
            None => result,
        }
    }

    /// Continues a completed agent with the same conversation and run ID. For
    /// an agent waiting for input (`AgentRunStatus::WaitingForInput`),
    /// `prompt` supplies the answer.
    ///
    /// An agent paused for error recovery gets `prompt` as its next message.
    /// This works like passing a note to [`resume_agent`](Self::resume_agent)
    /// with
    /// [`AgentResume::ContinueAfterError`](crate::policy::AgentResume::ContinueAfterError).
    /// It applies to
    /// [`AgentPause::ErrorRecovery`](crate::policy::AgentPause::ErrorRecovery)
    /// (for example, a usage limit with no known reset) and
    /// [`WorkflowError::VerifierFailed`].
    pub async fn continue_agent(
        &self,
        previous: &AgentResult,
        prompt: &str,
    ) -> Result<AgentResult, WorkflowError> {
        self.continue_agent_with(previous, prompt, ContinueOptions::default())
            .await
    }

    /// Calls [`continue_agent`](Self::continue_agent) with `options`.
    /// [`ContinueOptions::images`] puts the images after the text of `prompt`
    /// in the same message. Returns `BuilderInvalid` if the model can't
    /// accept the images. A run paused at an error also rejects images, a new
    /// configuration, or a new workspace unless you cut back the conversation
    /// first.
    pub async fn continue_agent_with(
        &self,
        previous: &AgentResult,
        prompt: &str,
        options: ContinueOptions,
    ) -> Result<AgentResult, WorkflowError> {
        // Boxed because an `AgentResult` is large, and each layer holding one
        // grows the future a host awaits on its own stack.
        Box::pin(async move {
            self.ensure_admitting().await?;
            let result = self
                .engine
                .continue_agent_with(previous, prompt, options, &self.context)
                .await;
            self.finish_call(result, |hook| {
                hook.agent_name = Some(previous.agent_name.clone());
                hook.agent_run_id = Some(previous.agent_run_id);
            })
            .await
        })
        .await
    }

    /// Asks `previous` for a report without a handover. Use this before
    /// starting a new run on another model ([`RunOptions::config`]), for
    /// example. Both runtimes support reports, even when Claude Code handles
    /// compaction ([`arko_agents::Task::request_report`]).
    ///
    /// The agent writes the report in one more turn of the same conversation.
    /// It calls `handover_report` if available or replies in text otherwise.
    /// Until then, all other tool calls are rejected. Supply `request` to
    /// replace
    /// [`DEFAULT_REPORT_ONLY_REQUEST`](arko_agents::handover::DEFAULT_REPORT_ONLY_REQUEST)
    /// or
    /// [`DEFAULT_TEXT_REPORT_ONLY_REQUEST`](arko_agents::handover::DEFAULT_TEXT_REPORT_ONLY_REQUEST)
    /// for a text reply.
    ///
    /// You can request a report from a completed run, a run waiting for an
    /// answer (`WaitingForInput`), or a stopped run (`Cancelled`). Other
    /// states, superseded runs, and runs inside another run's tool call
    /// return
    /// `BuilderInvalid`. Until the workflow records the outcome and saves it
    /// if persistence is on, another report request or a continuation also
    /// returns `BuilderInvalid`.
    ///
    /// Returns the completed result with the report as its summary. The
    /// conversation retains the request and report. New notes, messages, and
    /// subagent news wait for the next turn.
    /// [`agent_status`](Self::agent_status) doesn't show the run as running
    /// while it writes the report.
    ///
    /// If the report fails, the call returns the error and restores the run
    /// without the request. The status and record of what the agent read
    /// (context freshness) stay unchanged. Model request errors return
    /// [`WorkflowError::AgentPaused`] with an error-recovery pause. The
    /// workflow doesn't wait out plan limits or try to recover rejected
    /// credentials automatically. A plan limit sets the cause to
    /// [`ErrorRecoveryCause::UsageLimit`](arko_agents::ErrorRecoveryCause::UsageLimit)
    /// with the reset time if known. A rejected credential sets `error_kind`
    /// to [`ErrorKind::Authentication`](arko_ai::ErrorKind::Authentication).
    /// To cancel the report, call [`stop_run`](Self::stop_run) or
    /// [`stop_agent`](Self::stop_agent). The report request then returns
    /// [`WorkflowError::AgentStopped`].
    ///
    /// Checkpoints keep the last saved run until the report arrives. They
    /// contain no report task, so earlier versions can read them. If the
    /// process ends during a report, there's no report to resume. Recovery
    /// rejects a task that still requests one (`BuilderInvalid`).
    ///
    /// Dropping the call before the report arrives restores the run as on
    /// error. The restored run retains model calls and context through the
    /// latest report turn. Checkpoints save those calls in the cost ledger
    /// and budgets. They count toward the run's own usage too, unless the
    /// process ends during the report.
    ///
    /// Once the report arrives, the workflow records it even if the caller
    /// drops the call during the save. If the recording task ends early (for
    /// example, at runtime shutdown), the report stays with the run in
    /// memory. The next checkpoint saves it and the call returns
    /// [`WorkflowError::Channel`] explaining what happened.
    ///
    /// Claude Code writes the report in a copy of the session and saves a
    /// separate transcript. If the report fails to arrive, the copy stays on
    /// disk until Claude Code cleans up transcripts after `cleanupPeriodDays`
    /// (30 days by default in the Claude Code 2.1 documentation). The
    /// runtime's sessions start with `--setting-sources=` and skip cleanup. A
    /// later Claude Code process that reads the user's settings handles it.
    pub async fn request_report(
        &self,
        previous: &AgentResult,
        request: Option<&str>,
    ) -> Result<AgentResult, WorkflowError> {
        // Boxed because an `AgentResult` is large, and each layer holding one
        // grows the future a host awaits on its own stack.
        Box::pin(async move {
            self.ensure_admitting().await?;
            let result = self
                .engine
                .request_report(previous, request, &self.context)
                .await;
            self.finish_call(result, |hook| {
                hook.agent_name = Some(previous.agent_name.clone());
                hook.agent_run_id = Some(previous.agent_run_id);
            })
            .await
        })
        .await
    }

    /// Continue an agent paused for a decision (`AgentRunStatus::Paused`,
    /// returned as [`WorkflowError::AgentPaused`]). Decide the tool calls it
    /// awaits approval for, or continue or fail it after an error-recovery
    /// pause. See [`AgentResume`](crate::policy::AgentResume).
    pub async fn resume_agent(
        &self,
        previous: &AgentResult,
        resume: crate::policy::AgentResume,
    ) -> Result<AgentResult, WorkflowError> {
        // Boxed because an `AgentResult` is large, and each layer holding one
        // grows the future a host awaits on its own stack.
        Box::pin(async move {
            self.ensure_admitting().await?;
            let result = self
                .engine
                .resume_agent(previous, resume, &self.context)
                .await;
            self.finish_call(result, |hook| {
                hook.agent_name = Some(previous.agent_name.clone());
                hook.agent_run_id = Some(previous.agent_run_id);
            })
            .await
        })
        .await
    }

    /// Lists interrupted runs that you can continue with
    /// [`recover_agent`](Self::recover_agent). Each `Interrupted` result
    /// carries the last saved task. With [`PersistenceConfig::task_journal`]
    /// enabled (the default), a run resumes at its last safe point.
    ///
    /// The list includes runs the checkpoint recorded as active when the
    /// workflow crashed or the process ended. A run can also be interrupted
    /// on its own, for example by a persistent connection failure. Runs
    /// already in recovery are omitted.
    ///
    /// - The host started each top-level run (`task.parent` is `None`).
    /// - An orphaned run (`task.parent` is set) started in another run's tool
    ///   call. The parent can no longer resume it directly because it ended
    ///   or stopped after answering that call. A failed call names the run in
    ///   its result. Only the host recovers an orphan unless an agent resumes
    ///   it first with `run_workflow_agent` and `resume_run`.
    ///
    /// A run inside a tool call that its parent still holds open is omitted.
    /// Recovering the parent recovers that run or supersedes it if the call
    /// can't resume or was a completion verifier's review. The list also
    /// omits a retired run ([`stop_run`](Self::stop_run) with
    /// [`RunStopIntent::Retire`]) if the process ended during wrap-up.
    /// `recover_agent` still accepts it.
    pub fn interrupted_runs(&self) -> Vec<AgentResult> {
        let interrupted = self
            .context
            .agent_results
            .read()
            .iter()
            .filter(|result| {
                result.status == AgentRunStatus::Interrupted
                    && !self.context.registry.is_running(result.agent_run_id)
                    && !result
                        .stopped_by
                        .as_ref()
                        .is_some_and(StopRecord::is_retired)
            })
            .cloned()
            .collect::<Vec<_>>();
        interrupted
            .into_iter()
            .filter(|result| {
                (result.info().parent.is_none() || engine::is_orphaned(&self.context, result))
                    && !self.context.subagents.is_subagent(result.agent_run_id)
            })
            .collect()
    }

    /// Continue an agent run that was running when the workflow stopped
    /// (one of [`interrupted_runs`](Self::interrupted_runs)) where its task
    /// was saved, with its run identity and without a new message. Tool
    /// calls it was running are settled by their tools'
    /// [`recovery_mode`](arko_agents::Tool::recovery_mode). By default the
    /// agent is told the call may have run and to check its effects.
    /// Read-only built-in tools run again. `run_workflow_agent` recovers the
    /// agent run it started (or returns its result if it had finished), and
    /// a `complete_task` call is reviewed again by its completion verifiers.
    /// A wait it was saved in (a tool approval, an error-recovery pause, a
    /// question) is answered again under the workflow's policies. Returns as
    /// [`run_agent`](Self::run_agent) does. The agent's configuration must
    /// be the one it was saved with (`build` checks it).
    ///
    /// An orphaned run (listed with `task.parent` set) is recovered as the
    /// host's own. Its parent link is released, so its result is returned
    /// here only. A run whose parent can still resume it is refused, and so
    /// is a run being recovered already ("is running already"). A run is
    /// never recovered twice. A run that was recovered (or resumed by an
    /// agent) since `previous` was listed returns the outcome it recorded,
    /// so recovering each run of an earlier `interrupted_runs` list is safe.
    pub async fn recover_agent(
        &self,
        previous: &AgentResult,
    ) -> Result<AgentResult, WorkflowError> {
        // Boxed because an `AgentResult` is large, and each layer holding one
        // grows the future a host awaits on its own stack.
        Box::pin(async move {
            self.ensure_admitting().await?;
            let result = self.engine.recover_agent(previous, &self.context).await;
            self.finish_call(result, |hook| {
                hook.agent_name = Some(previous.agent_name.clone());
                hook.agent_run_id = Some(previous.agent_run_id);
            })
            .await
        })
        .await
    }

    /// Returns the recorded result for `agent_run_id` if available. This is
    /// the task ID in [`WorkflowError::UserInputRequired`] and
    /// [`WorkflowError::AgentPaused`].
    pub fn agent_result(&self, agent_run_id: uuid::Uuid) -> Option<AgentResult> {
        self.context
            .agent_results
            .read()
            .iter()
            .find(|result| result.agent_run_id == agent_run_id)
            .cloned()
    }

    /// Refreshes the prompt cache for a run that's paused or waiting for the
    /// user's next message. Sends the next request with a short ping so the
    /// provider reads the cached conversation and restarts its cache
    /// lifetime. Caps the output where supported and discards the reply. A
    /// run paused with outstanding calls (for example, for tool approval)
    /// resends its last request unchanged instead.
    ///
    /// Claude Code uses an unsaved fork of the session. A subagent gets the
    /// tools for its depth just as it would on continuation. The refresh
    /// leaves the task and event log unchanged.
    ///
    /// Returns what was sent and the usage. Cache reads show what the
    /// provider kept. The call counts against the agent's budget like any
    /// model call, including `OnBudgetWarning` and `OnBudgetExceeded`. With
    /// the task journal on, the live checkpoint records the cost immediately.
    /// Otherwise an automatic checkpoint records it.
    ///
    /// - For supported routes see
    ///   [`AgentRuntime::refresh_prompt_cache`](arko_agents::AgentRuntime::refresh_prompt_cache).
    ///   Others return
    ///   `WorkflowError::Agent(ArkoAgentsError::LLM(Error::UnsupportedFeature))`.
    /// - Active runs (including those waiting in a host handler) and runs
    ///   started inside another run's tool call return `BuilderInvalid`.
    /// - If the workflow, agent, or plan window has exceeded its budget,
    ///   sends nothing and returns `BudgetExceeded`, `AgentBudgetExceeded`,
    ///   or `PlanBudgetExceeded` respectively.
    pub async fn refresh_prompt_cache(
        &self,
        run: &AgentResult,
    ) -> Result<arko_agents::CacheRefresh, WorkflowError> {
        self.ensure_running().await?;
        self.engine.refresh_prompt_cache(run, &self.context).await
    }

    /// Adds `task` as a completed run of `agent_name`. You can continue it
    /// with [`continue_agent`](Self::continue_agent). For example,
    /// [`Task::branch`](arko_agents::Task::branch) copies a run from this or
    /// another workflow with a new run ID. For Claude Code it also forks the
    /// session.
    ///
    /// The run keeps the configuration saved in `task`. As for a new run, all
    /// notes posted so far count as delivered. Returns `AgentNotFound` for an
    /// unregistered agent or `BuilderInvalid` if the task isn't `Completed`
    /// or the workflow already has its ID.
    pub fn import_agent_run(
        &self,
        agent_name: &str,
        task: arko_agents::Task,
    ) -> Result<AgentResult, WorkflowError> {
        if !self.context.agent_configs.contains_key(agent_name) {
            return Err(WorkflowError::AgentNotFound(agent_name.to_string()));
        }
        let arko_agents::TaskState::Completed { .. } = &task.current_state else {
            return Err(WorkflowError::BuilderInvalid(format!(
                "only a completed task (such as a branch) can be imported, not one {:?}",
                task.current_state
            )));
        };
        if self.agent_result(task.id).is_some() || self.context.registry.is_running(task.id) {
            return Err(WorkflowError::BuilderInvalid(format!(
                "agent run {} is in the workflow already. Branch it (Task::branch) for a copy with its own ID",
                task.id
            )));
        }
        let result = AgentResult::of_task(agent_name.to_string(), task);
        self.context
            .notes
            .adopted(&self.context, result.agent_run_id);
        engine::record_result(&self.context, result.clone());
        Ok(result)
    }

    /// Run multiple agents in parallel.
    ///
    /// All agents run concurrently. Results are returned in the same order
    /// as the input once every agent has finished. An agent that pauses
    /// (waiting for input, or paused for a decision) is not a failure. Its
    /// result is returned with status `WaitingForInput` or `Paused`, to be
    /// continued with [`continue_agent`](Self::continue_agent) or
    /// [`resume_agent`](Self::resume_agent), while the others run on. If an
    /// agent fails, the first failure is returned (and `OnWorkflowFailed`
    /// fires once). The other results stay available through
    /// [`result`](Self::result).
    pub async fn run_agents_parallel(
        &self,
        agents: Vec<(&str, String)>,
    ) -> Result<Vec<AgentResult>, WorkflowError> {
        self.ensure_admitting().await?;
        let result = self.engine.run_agents_parallel(agents, &self.context).await;
        self.finish_call(result, |_| {}).await
    }

    /// Spawn an agent without blocking. Returns a handle for driving it.
    ///
    /// Use [`AgentHandle::wait`] to drive the event loop with the workflow's
    /// behavior (its approval and error recovery policies, hooks, context
    /// freshness, budget) and collect the result.
    ///
    /// Use [`AgentHandle::into_parts`] to get the raw channels for custom
    /// event processing.
    pub async fn spawn_agent(
        &self,
        agent_name: &str,
        prompt: &str,
    ) -> Result<AgentHandle, WorkflowError> {
        self.spawn_agent_with(agent_name, prompt, RunOptions::default())
            .await
    }

    /// [`spawn_agent`](Self::spawn_agent) with `options`, such as a working
    /// directory of the run's own ([`RunOptions::workspace`]) or a
    /// configuration other than the agent's registered one
    /// ([`RunOptions::config`]).
    pub async fn spawn_agent_with(
        &self,
        agent_name: &str,
        prompt: &str,
        options: RunOptions,
    ) -> Result<AgentHandle, WorkflowError> {
        self.ensure_admitting().await?;
        self.engine
            .spawn_agent_with(agent_name, prompt, options, &self.context)
            .await
    }

    /// Every background subagent of the run, in the order they were started
    /// (see [`crate::subagents`]).
    pub fn subagents(&self) -> Vec<crate::subagents::SubagentRecord> {
        self.context.subagents.records()
    }

    /// The background subagents running, or queued to run.
    pub fn active_subagents(&self) -> Vec<crate::subagents::SubagentRecord> {
        self.context.subagents.active()
    }

    /// Stops a queued or running background subagent and reports the stop
    /// to its lead. A queued run stops before it starts. A running run uses
    /// `request` with [`RunStopIntent::Relaunch`], so a later message from
    /// its lead can restart it. The subagents it started that still run or
    /// wait for a place are stopped with it, with the same kind and wrap-up,
    /// and theirs in turn. Returns whether this call changed its stop.
    pub fn stop_subagent(&self, run_id: uuid::Uuid, request: StopRequest) -> bool {
        self.context
            .subagents
            .stop_subagent(&self.context, run_id, request)
    }

    /// Sends the host's `text` (its user's, say) to background subagent
    /// `to` (its short id, such as `r1`, or its run id) as a message from
    /// its lead goes, under `heading`. A running subagent reads it at its
    /// next step, and one that ended goes on with it. Its lead gets a copy
    /// under `copy_heading` with its next mail, which doesn't start a turn
    /// of it, unless `copy_heading` is empty, which sends no copy (before 0.1.4
    /// an empty heading still sent one). Returns what became of the message,
    /// as `message_agent`'s result says it, or why it couldn't be sent.
    pub fn message_subagent(
        &self,
        to: &str,
        text: &str,
        heading: &str,
        copy_heading: &str,
    ) -> Result<String, String> {
        self.context
            .subagents
            .host_message(&self.context, to, text, heading, copy_heading)
    }

    /// Subscribes to background subagent events. They include starts,
    /// reports, failures, stops, messages, deliveries, and
    /// [`NewsWaiting`](crate::subagents::SubagentEventKind::NewsWaiting) when
    /// news arrives for an inactive run. The event log records these too.
    /// Their order relative to events from
    /// [`subscribe_events`](Self::subscribe_events) isn't guaranteed.
    pub fn subscribe_subagents(
        &self,
    ) -> tokio::sync::broadcast::Receiver<crate::subagents::SubagentEvent> {
        self.context.subagents.subscribe()
    }

    /// Returns undelivered mail for `agent_run_id` in order from oldest to
    /// newest. This includes subagents' reports, failures, stops, and
    /// messages. A continued run receives them at the first turn boundary.
    pub fn pending_news(&self, agent_run_id: uuid::Uuid) -> Vec<crate::subagents::MailItem> {
        self.context.subagents.pending(agent_run_id)
    }

    /// Takes the items [`pending_news`](Self::pending_news) lists out of the
    /// mailbox, for a host that puts them in its own message to the run
    /// ([`MailItem::text`](crate::subagents::MailItem::text) is each one
    /// whole).
    pub fn take_news(&self, agent_run_id: uuid::Uuid) -> Vec<crate::subagents::MailItem> {
        self.context.subagents.take(&self.context, agent_run_id)
    }

    /// Relaunches background subagents that were active or queued when the
    /// workflow stopped. Call this after resuming from a checkpoint. Returns
    /// the IDs (`r1`, ...) of the runs relaunched in the background. Their
    /// reports reach their leads as usual. If a lead hasn't yet received news
    /// that a relaunched run stopped with the workflow, that notice is
    /// withdrawn.
    ///
    /// A subagent that didn't relaunch waits for a message from its lead to
    /// restart it. If the lead is itself a subagent and neither active nor
    /// relaunched, the subagent would have nobody to report to. It stays
    /// stopped and its lead is notified.
    pub fn resume_subagents(&self) -> Vec<String> {
        self.context.subagents.resume_all(&self.context)
    }

    /// Agent run `from`'s background subagents become run `to`'s (a new
    /// conversation of the same lead, say), with the news for `from` it
    /// hasn't received. Returns how many.
    pub fn transfer_subagents(&self, from: uuid::Uuid, to: uuid::Uuid) -> usize {
        self.context.subagents.transfer(from, to)
    }

    /// Changes [`SubagentsConfig::max_failed_requests`](crate::subagents::SubagentsConfig::max_failed_requests)
    /// while the workflow runs (`None` sets no cap). A subagent that is
    /// running gets the new cap at its next failed request, counting the
    /// ones it has had in a row already. It does nothing in a workflow built
    /// without `subagents(...)`.
    pub fn set_max_failed_requests(&self, max: Option<u32>) {
        self.context.subagents.set_max_failed_requests(max);
    }

    /// The number of the newest note agent run `agent_run_id` has been
    /// given. See [`NotesHandle::given`](crate::notes::NotesHandle::given).
    pub fn notes_given(&self, agent_run_id: uuid::Uuid) -> u64 {
        self.context.notes.given(agent_run_id)
    }

    /// The one-time notes ([`NoteKind::Once`](crate::notes::NoteKind::Once))
    /// posted so far no longer reach agent run `agent_run_id`, which isn't
    /// running. They were for the runs running when they were posted, such
    /// as a user's lines typed during another conversation of the same
    /// agent, which the host continues the run in place of. Standing notes
    /// and the one-time notes posted from now on still reach it. Saved with
    /// the notes in checkpoints.
    pub fn skip_one_time_notes(&self, agent_run_id: uuid::Uuid) {
        self.context
            .notes
            .skip_one_time(&self.context, agent_run_id);
    }

    /// A handle that cancels or stops this run from any task or thread.
    pub fn cancel_handle(&self) -> WorkflowCancelHandle {
        WorkflowCancelHandle::new(&self.context)
    }

    /// Cancels the run. See [`WorkflowCancelHandle::cancel`]. Returns
    /// `false` when the run was already stopped.
    pub fn cancel(&self) -> bool {
        self.cancel_handle().cancel()
    }

    /// Stops the run for `request`'s [kind](crate::workflow::stop::StopKind)
    /// and reason. See the [`stop`] module.
    ///
    /// Without a wrap-up (the default), the run is cancelled at once, as
    /// [`cancel`](Self::cancel) does, with
    /// [`CancelCause::Stopped`](crate::CancelCause::Stopped).
    ///
    /// With a [wrap-up](StopRequest::wrap_up), the following happens first:
    /// - no new agent run starts, and run calls return `Cancelled` (only a
    ///   completion verifier's review may start, of a completion an agent
    ///   made before it was told).
    /// - the tools of running agents see their stop signal at once
    ///   ([`TaskContext::stop`](arko_agents::TaskContext::stop)). A
    ///   [`StopAwareCommand`](arko_agents::StopAwareCommand) creates its
    ///   stop file, and `wait_for_message` returns.
    /// - each running agent (other than a completion verifier's review) is
    ///   told at its next turn boundary to save its progress and call
    ///   `complete_task`
    ///   ([`wrap_up_notice`](crate::workflow::stop::wrap_up_notice), or the
    ///   request's message). Completion verifiers don't review a completion
    ///   made after the notice. It reports progress (the run is marked, and
    ///   is continued after a restart).
    ///
    /// The wrap-up ends when no agent of the run is running any more, or
    /// after its time. Then the run is cancelled with the stop's cause, its
    /// agents get the [grace period](WorkflowBuilder::cancel_grace_period),
    /// and the checkpoint records the stop. Run calls of agents that
    /// completed during the wrap-up return their results. Once the run is
    /// stopped, calls return `Cancelled`. Results the stop ended are marked
    /// ([`AgentResult::stopped_by`]).
    ///
    /// Returns `false`, changing nothing, when the run is stopped already,
    /// or when it is wrapping up and `request` has a wrap-up too. A request
    /// without a wrap-up during a wrap-up ends the wrap-up at once. The
    /// first stop's cause stands. `OnWorkflowCancelled` fires when the run
    /// is stopped, with `stop_kind` and `reason` metadata. Timing a wrap-up
    /// needs a Tokio runtime (the current one, or the one the handle was
    /// made in). Without one, the run is stopped at once.
    pub fn stop(&self, request: StopRequest) -> bool {
        self.cancel_handle().stop(request)
    }

    /// Stops `agent_run_id` for the kind and reason in `request`. Other
    /// workflow runs can continue or start as usual. The stop record saves
    /// the host's
    /// [`StopRecord::intent`](crate::workflow::stop::StopRecord::intent). Use
    /// [`RunStopIntent::Retire`] to remove or replace a run. With
    /// [`RunStopIntent::Relaunch`], [`stopped_runs`](Self::stopped_runs)
    /// lists it for [`restart`](Self::restart).
    ///
    /// With a [wrap-up](StopRequest::wrap_up), tools receive the stop signal
    /// immediately. At the next turn boundary the run gets
    /// [`run_wrap_up_notice`](crate::workflow::stop::run_wrap_up_notice) or
    /// the request's message asking it to save progress and call
    /// `complete_task`. A completion after that notice is a progress report.
    /// Completion verifiers skip it and the run call returns the result with
    /// [`AgentResult::stopped_by`] set.
    ///
    /// If the wrap-up expires first or the request omits it, the run is
    /// cancelled within the same
    /// [grace period](WorkflowBuilder::cancel_grace_period) as when a
    /// workflow stops. The run call returns [`WorkflowError::AgentStopped`].
    /// Its result is `Cancelled` with `stopped_by` set. Neither outcome is a
    /// failure. Neither triggers `OnWorkflowFailed` or `fail_fast`, and
    /// `run_agents_parallel` returns the result in its usual position.
    ///
    /// Runs delegated through `run_workflow_agent` get the same stop request
    /// and intent. They are cancelled when their parent is. The parent can't
    /// start new runs, but a run that starts from a call already in progress
    /// inherits the stop. A delegated run stopped on its own returns a
    /// progress report to its caller. A note after the report names the run
    /// and says whether the caller can resume it. Retired runs can't resume
    /// this way.
    ///
    /// Returns `false` without changing anything if any of these conditions
    /// holds:
    ///
    /// - The run isn't active or the workflow has stopped.
    /// - The run is a completion verifier's review. Stop the run under review
    ///   instead.
    /// - An individual stop is already in progress and `request` includes a
    ///   wrap-up.
    ///
    /// A request without a wrap-up cancels a run already wrapping up
    /// immediately. The first stop record stands. With persistence and the
    /// task journal enabled, the live checkpoint saves the stop immediately.
    /// A resume then keeps the host's intent even if the process ended during
    /// wrap-up.
    pub fn stop_run(
        &self,
        agent_run_id: uuid::Uuid,
        request: StopRequest,
        intent: RunStopIntent,
    ) -> bool {
        self.cancel_handle().stop_run(agent_run_id, request, intent)
    }

    /// Stops every running run of `agent_name` alone (one writing a report
    /// on request included), as [`stop_run`](Self::stop_run) does, and
    /// returns the runs whose stop began (none when none runs). An unknown
    /// agent returns `AgentNotFound`.
    pub fn stop_agent(
        &self,
        agent_name: &str,
        request: StopRequest,
        intent: RunStopIntent,
    ) -> Result<Vec<uuid::Uuid>, WorkflowError> {
        self.cancel_handle().stop_agent(agent_name, request, intent)
    }

    /// What tells a host's wait inside one of agent run `agent_run_id`'s tool
    /// calls (a hook asking its user, say) to end, because the run is being
    /// stopped or has ended. `None` when the run isn't running.
    pub fn run_stopping(
        &self,
        agent_run_id: uuid::Uuid,
    ) -> Option<crate::workflow::cancel::RunStopping> {
        self.context.run_control.run_stopping(agent_run_id)
    }

    /// Whether a graceful stop's wrap-up is under way. The run is stopping
    /// but not stopped yet ([`is_cancelled`](Self::is_cancelled) is still
    /// `false`).
    pub fn is_stopping(&self) -> bool {
        self.context.run_control.is_wrapping_up()
    }

    /// Lists runs to relaunch in the order they were recorded. Use this after
    /// resuming a stopped workflow with [`WorkflowBuilder::resume_from`] or
    /// after stopping individual runs with [`stop_run`](Self::stop_run) and
    /// [`RunStopIntent::Relaunch`]. Each entry specifies how
    /// [`restart`](Self::restart) will relaunch it:
    ///
    /// - [`Restart::Reopen`] for a run cancelled by a stop
    ///   ([`AgentResult::stopped_by`] set, status `Cancelled`).
    /// - [`Restart::Continue`] for a host-started run that finished during
    ///   wrap-up (`stopped_by` set, status `Completed`).
    /// - [`Restart::Recover`] for
    ///   [`interrupted_runs`](Self::interrupted_runs) if the process ended
    ///   while they ran, before or during a stop.
    ///
    /// Retired runs ([`RunStopIntent::Retire`]) are omitted even if a later
    /// workflow stop ended them during wrap-up. As for `interrupted_runs`,
    /// the list includes a run started inside a tool call only if the parent
    /// can no longer resume it and the parent isn't listed. Restarting a
    /// listed parent can resume its open call. If that call failed and named
    /// the run, the parent can use `run_workflow_agent` with `resume_run`.
    ///
    /// The list omits active runs, runs superseded after a restart, and runs
    /// paused for the caller (a stop doesn't end them). A new result replaces
    /// the old one, so a restarted run disappears until another stop ends it.
    /// Versions before graceful stops recorded no `stopped_by`, so only
    /// interrupted runs from those versions appear. Use
    /// [`reopen_agent`](Self::reopen_agent) for cancelled runs.
    pub fn stopped_runs(&self) -> Vec<StoppedRun> {
        let interrupted = self
            .interrupted_runs()
            .into_iter()
            .map(|result| result.agent_run_id)
            .collect::<HashSet<_>>();
        // Only the runs that may be listed are copied, namely interrupted ones, and
        // those a stop ended.
        let results = self
            .context
            .agent_results
            .read()
            .iter()
            .filter(|result| {
                result.stopped_by.is_some() || interrupted.contains(&result.agent_run_id)
            })
            .cloned()
            .collect::<Vec<_>>();
        let candidates = results
            .into_iter()
            .filter_map(|result| {
                let restart = if result
                    .stopped_by
                    .as_ref()
                    .is_some_and(StopRecord::is_retired)
                    || self.context.subagents.is_subagent(result.agent_run_id)
                {
                    return None;
                } else if interrupted.contains(&result.agent_run_id) {
                    Restart::Recover
                } else if result.stopped_by.is_none()
                    || self.context.registry.is_running(result.agent_run_id)
                    || engine::is_superseded(&result)
                {
                    return None;
                } else {
                    match result.status {
                        AgentRunStatus::Cancelled
                            if result.info().parent.is_none()
                                || engine::is_orphaned(&self.context, &result) =>
                        {
                            Restart::Reopen
                        }
                        AgentRunStatus::Completed if result.info().parent.is_none() => {
                            Restart::Continue
                        }
                        _ => return None,
                    }
                };
                Some(StoppedRun { result, restart })
            })
            .collect::<Vec<_>>();
        // A run started inside the tool call of a run listed too is left to
        // that run. Restarted, it resumes it (a call it was running), or was
        // told its ID (a call that failed with it) to resume it with
        // `run_workflow_agent`'s `resume_run`.
        let listed = candidates
            .iter()
            .map(|run| run.result.agent_run_id)
            .collect::<HashSet<_>>();
        candidates
            .into_iter()
            .filter(|run| {
                run.result
                    .info()
                    .parent
                    .is_none_or(|parent| !listed.contains(&parent.task_id))
            })
            .collect()
    }

    /// Relaunches a run from [`stopped_runs`](Self::stopped_runs) and returns
    /// the result of the method selected by [`Restart`]:
    ///
    /// - [`recover_agent`](Self::recover_agent) sends no message and ignores
    ///   `note`.
    /// - [`reopen_agent`](Self::reopen_agent) adds `note` after the reopening
    ///   notice.
    /// - [`continue_agent`](Self::continue_agent) sends a message saying the
    ///   workflow stopped and restarted (or the run did, for an individual
    ///   stop), followed by `note`.
    ///
    /// `note` may be empty. Retired runs ([`RunStopIntent::Retire`]) return
    /// `BuilderInvalid`.
    pub async fn restart(
        &self,
        run: &StoppedRun,
        note: &str,
    ) -> Result<AgentResult, WorkflowError> {
        self.restart_with(run, note, ContinueOptions::default())
            .await
    }

    /// Calls [`restart`](Self::restart) with `options`. Reopened and
    /// continued runs receive [`ContinueOptions::images`] with `note`.
    /// Recovery sends no message and rejects images (`BuilderInvalid`). Send
    /// them with the next message.
    ///
    /// Only a continued run accepts [`ContinueOptions::reconfigure`],
    /// [`ContinueOptions::cut_back_to`], or a new workspace here. To cut back
    /// a stopped run of any status, use `continue_agent_with` directly.
    pub async fn restart_with(
        &self,
        run: &StoppedRun,
        note: &str,
        options: ContinueOptions,
    ) -> Result<AgentResult, WorkflowError> {
        if run
            .result
            .stopped_by
            .as_ref()
            .is_some_and(StopRecord::is_retired)
        {
            return Err(WorkflowError::BuilderInvalid(format!(
                "agent run {} of agent '{}' was retired (Workflow::stop_run with RunStopIntent::Retire), so restart doesn't relaunch it",
                run.result.agent_run_id, run.result.agent_name
            )));
        }
        match run.restart {
            Restart::Recover
                if !options.images.is_empty()
                    || options.config.is_some()
                    || options.cut_back_to.is_some()
                    || options.workspace.is_some() =>
            {
                Err(WorkflowError::BuilderInvalid(format!(
                    "agent run {} is recovered, which takes no message. Send the images, or the new configuration, with the message after it",
                    run.result.agent_run_id
                )))
            }
            Restart::Recover => self.recover_agent(&run.result).await,
            Restart::Reopen => self.reopen_agent_with(&run.result, note, options).await,
            Restart::Continue => {
                let message = crate::workflow::stop::continued_message(&run.result, note);
                self.continue_agent_with(&run.result, &message, options)
                    .await
            }
        }
    }

    /// Whether the run is stopped, by cancellation, a stop, or a hook's
    /// abort.
    pub fn is_cancelled(&self) -> bool {
        self.context.run_control.is_stopped()
    }

    /// Why and when the run stopped, once it has.
    pub fn cancellation(&self) -> Option<Cancellation> {
        self.context.run_control.cancellation()
    }

    /// The status of a registered agent in this run, as `list_recipients`
    /// reports it. `None` for an unknown name.
    pub fn agent_status(&self, agent_name: &str) -> Option<AgentStatus> {
        self.context
            .agent_configs
            .contains_key(agent_name)
            .then(|| self.context.recipient_status(agent_name))
    }

    /// Replaces the skills configuration that registered agent `agent` starts
    /// runs with, its embedded skills included (`None` removes it). Returns
    /// `AgentNotFound` for an unregistered agent.
    ///
    /// The runs that start after the call have the new skills, such as a new
    /// conversation of the agent and the subagents it starts later. A
    /// subagent already queued keeps the skills it was prepared with. A run
    /// already going keeps its system prompt and skills, so its prompt cache
    /// holds, and so does a run continued in memory. A run loaded from a save
    /// (after `resume_from`) takes the new embedded skills, through
    /// `load_skill` and with its prompt as it was. The change isn't saved in
    /// checkpoints.
    pub fn set_agent_skills(
        &self,
        agent: &str,
        skills: Option<arko_agents::skill::SkillsConfig>,
    ) -> Result<(), WorkflowError> {
        if !self.context.agent_configs.contains_key(agent) {
            return Err(WorkflowError::AgentNotFound(agent.to_string()));
        }
        self.context
            .agent_skills
            .write()
            .insert(agent.to_string(), skills);
        Ok(())
    }

    /// Add a manual cost entry to the workflow budget.
    ///
    /// The cost is recorded in the cost ledger and counted toward the
    /// running total identically to agent LLM costs. Budget warning
    /// and exceeded hooks fire if their thresholds are crossed.
    ///
    /// Returns [`WorkflowError::BudgetExceeded`] if the addition pushes
    /// the total past the budget limit. The cost is still recorded in
    /// the ledger before the error is returned.
    ///
    /// The `metadata` field accepts a free-form string for accounting
    /// context — service name, URL, API call body/response, or any
    /// other information relevant for cost analysis.
    pub fn add_manual_cost(
        &self,
        amount: f64,
        description: &str,
        metadata: Option<String>,
    ) -> Result<AddCostResult, WorkflowError> {
        if !amount.is_finite() || amount < 0.0 {
            return Err(WorkflowError::InvalidCost(amount));
        }
        let cost_result = self
            .context
            .budget
            .add_manual_cost(amount, description, metadata);

        if cost_result.warning_triggered {
            fire_hooks_on_context(&self.context, HookPoint::OnBudgetWarning, |hctx| {
                hctx.budget_spent = cost_result.new_total;
            })?;
        }

        if cost_result.exceeded {
            if engine::reports_exceeded(&self.context, &cost_result) {
                fire_hooks_on_context(&self.context, HookPoint::OnBudgetExceeded, |hctx| {
                    hctx.budget_spent = cost_result.new_total;
                })?;
            }
            return Err(WorkflowError::BudgetExceeded {
                spent: cost_result.new_total,
                limit: self.context.budget.limit().unwrap_or(0.0),
            });
        }

        Ok(cost_result)
    }

    /// Changes the workflow's budget limit, in dollars (`None` means no limit),
    /// also while agents run. It applies from their next model requests.
    /// Under [`BudgetExceededPolicy::Pause`](crate::budget::BudgetExceededPolicy::Pause)
    /// (the default), raising it releases the agents held on it. Runs
    /// waiting for a raise continue at once, and a run returned as
    /// [`WorkflowError::AgentPaused`] continues with
    /// [`resume_agent`](Self::resume_agent). Lowering it holds agents at
    /// their next request once the spend is over it. The limit is saved
    /// with the next checkpoint, so a resume keeps it (see
    /// [`WorkflowBuilder::resume_from`]). `OnBudgetExceeded` fires again
    /// when the spend goes over the new limit.
    pub fn set_budget(&self, limit: Option<f64>) -> Result<(), WorkflowError> {
        if let Some(limit) = limit
            && (!limit.is_finite() || limit < 0.0)
        {
            return Err(WorkflowError::BuilderInvalid(
                "budget limit must be finite and non-negative".to_string(),
            ));
        }
        self.context.budget.set_limit(limit);
        self.budget_changed();
        Ok(())
    }

    /// Changes `agent`'s own budget limit, in dollars (`None` means none), also
    /// while it runs, as [`set_budget`](Self::set_budget) does for the
    /// workflow's.
    pub fn set_agent_budget(&self, agent: &str, limit: Option<f64>) -> Result<(), WorkflowError> {
        if !self.context.agent_configs.contains_key(agent) {
            return Err(WorkflowError::AgentNotFound(agent.to_string()));
        }
        match limit {
            Some(limit) if !limit.is_finite() || limit < 0.0 => {
                return Err(WorkflowError::BuilderInvalid(format!(
                    "budget for agent '{agent}' must be finite and non-negative"
                )));
            }
            Some(limit) => self.context.budget.set_agent_limit(agent, limit),
            None => self.context.budget.clear_agent_limit(agent),
        }
        self.budget_changed();
        Ok(())
    }

    /// The workflow's budget limit in dollars, if it has one.
    pub fn budget(&self) -> Option<f64> {
        self.context.budget.limit()
    }

    /// Changes the plan budget's limits (see
    /// [`WorkflowBuilder::plan_budget`]), also while agents run, as
    /// [`set_budget`](Self::set_budget) does for the dollar budget. Raising
    /// a limit releases the agents held on it, and the limits are saved
    /// with the next checkpoint.
    pub fn set_plan_budget(&self, budget: crate::budget::PlanBudget) -> Result<(), WorkflowError> {
        budget.validate().map_err(WorkflowError::BuilderInvalid)?;
        self.context.budget.set_plan_limits(budget);
        self.budget_changed();
        Ok(())
    }

    /// The plan budget's limits.
    pub fn plan_budget(&self) -> crate::budget::PlanBudget {
        self.context.budget.plan_limits()
    }

    /// Returns the percentage points used in each plan window since the first
    /// reported levels (see [`WorkflowBuilder::plan_budget`]). With several
    /// plans, returns the most any plan used in each window (see
    /// [`plan_usage_spent_of`](Self::plan_usage_spent_of)). A window with no
    /// report yet has value `None`.
    pub fn plan_usage_spent(&self) -> crate::budget::PlanUsageSpent {
        self.context.budget.plan_spent()
    }

    /// The points of each of `plan`'s windows the run has used so far, as
    /// [`plan_usage_spent`](Self::plan_usage_spent) counts them. `None` for
    /// a window no report of the plan has shown yet.
    pub fn plan_usage_spent_of(
        &self,
        plan: arko_ai::SubscriptionPlan,
    ) -> crate::budget::PlanUsageSpent {
        self.context.budget.plan_spent_of(plan)
    }

    /// With the task journal saving running agents, a live checkpoint
    /// records the changed limits (it would otherwise wait for the next
    /// safe point of an agent, which a held agent doesn't reach).
    fn budget_changed(&self) {
        let Some(persistence) = self.engine.persistence().cloned() else {
            return;
        };
        if !persistence.has_live_runs() {
            return;
        }
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let context = self.context.clone();
        runtime.spawn(async move {
            if let Err(error) = persistence.write_live_checkpoint(&context, false).await {
                log::warn!(
                    "Workflow '{}': could not save the changed budget: {error}",
                    context.workflow_name
                );
            }
        });
    }

    /// Whether the budget holds up the whole run. Agents are held until
    /// the budget is raised, and no running agent can go on without them
    /// (each is held, waits for a run it delegated to, or waits for a
    /// message). A host that can't raise the budget while the run is live
    /// can stop here. The running agents were saved (with the task journal,
    /// the default under persistence), and after a resume with a higher
    /// budget, [`recover_agent`](Self::recover_agent) and
    /// [`resume_agent`](Self::resume_agent) continue them.
    pub fn is_budget_blocked(&self) -> bool {
        self.context.budget.exceeded_policy() == crate::budget::BudgetExceededPolicy::Pause
            && self.context.registry.blocked_on_budget()
    }

    /// Waits until [`is_budget_blocked`](Self::is_budget_blocked) holds.
    /// Never returns while agents make progress or none is running.
    pub async fn budget_blocked(&self) {
        let mut versions = self.context.registry.subscribe();
        while !self.is_budget_blocked() {
            if versions.changed().await.is_err() {
                std::future::pending::<()>().await;
            }
        }
    }

    /// Continue an agent run that was cancelled (`AgentRunStatus::Cancelled`),
    /// such as one the budget stopped under
    /// [`BudgetExceededPolicy::Cancel`](crate::budget::BudgetExceededPolicy::Cancel)
    /// or one stopped with the workflow, from where its task stopped, with
    /// its run identity. It is told it was reopened and that calls reported
    /// cancelled did not finish, followed by `prompt` (may be empty). Tool
    /// calls it was running without results are settled as for
    /// [`recover_agent`](Self::recover_agent). Runs recorded by earlier
    /// versions can be reopened too. A run started inside another run's
    /// tool call becomes the host's (its parent link is released), if it
    /// is orphaned as for [`recover_agent`](Self::recover_agent). A run
    /// whose parent is running, or whose parent's recovery settles it, is
    /// refused. So is a run recorded superseded (another run replaced it
    /// after a restart, such as a completion verifier's review). Under
    /// `Cancel`, raise the budget first ([`set_budget`](Self::set_budget)),
    /// or it is refused again. Returns as [`run_agent`](Self::run_agent)
    /// does.
    pub async fn reopen_agent(
        &self,
        previous: &AgentResult,
        prompt: &str,
    ) -> Result<AgentResult, WorkflowError> {
        self.reopen_agent_with(previous, prompt, ContinueOptions::default())
            .await
    }

    /// [`reopen_agent`](Self::reopen_agent) with `options`. Images go with
    /// `prompt` ([`ContinueOptions::images`]), in the context update that
    /// gives it to the run.
    pub async fn reopen_agent_with(
        &self,
        previous: &AgentResult,
        prompt: &str,
        options: ContinueOptions,
    ) -> Result<AgentResult, WorkflowError> {
        // Boxed because an `AgentResult` is large, and each layer holding one
        // grows the future a host awaits on its own stack.
        Box::pin(async move {
            self.ensure_admitting().await?;
            let result = self
                .engine
                .reopen_agent_with(previous, prompt, options, &self.context)
                .await;
            self.finish_call(result, |hook| {
                hook.agent_name = Some(previous.agent_name.clone());
                hook.agent_run_id = Some(previous.agent_run_id);
            })
            .await
        })
        .await
    }

    /// Returns a snapshot of the cost ledger for analysis.
    ///
    /// The ledger contains all cost entries — both automatic agent
    /// costs and manual additions — in chronological order.
    pub fn cost_ledger(&self) -> CostLedger {
        self.context.budget.snapshot_ledger()
    }

    /// Each agent's running cost totals (billed, at list prices, tokens, and
    /// calls), without copying the ledger. See
    /// [`BudgetManager::totals_by_agent`](crate::budget::BudgetManager::totals_by_agent).
    pub fn cost_totals_by_agent(
        &self,
    ) -> std::collections::BTreeMap<String, crate::budget::CostTotals> {
        self.context.budget.totals_by_agent()
    }

    /// Access the shared context (memory, messages, budget, etc.)
    pub fn context(&self) -> &Arc<SharedContext> {
        &self.context
    }

    /// Get accumulated workflow result.
    pub fn result(&self) -> WorkflowResult {
        let results = self.context.agent_results.read().clone();
        let total_cost = self.context.budget.total_spent();
        let cost_ledger = self.context.budget.snapshot_ledger();
        WorkflowResult {
            workflow_run_id: self.context.workflow_run_id,
            workflow_name: self.context.workflow_name.clone(),
            metadata: self.context.workflow_metadata.clone(),
            total_cost,
            cost_ledger,
            agent_results: results,
            cancellation: self.context.run_control.cancellation(),
        }
    }

    /// Save a checkpoint of the current workflow state.
    pub async fn checkpoint(&self) -> Result<(), WorkflowError> {
        self.engine.checkpoint(&self.context).await
    }

    /// Every agent event of the workflow from now on, through a broadcast
    /// channel of 8,192 events. A receiver that lags behind it misses the
    /// oldest ones (`RecvError::Lagged`). A host that shows streamed text,
    /// or needs every lifecycle event, uses
    /// [`subscribe_events_lossless`](Self::subscribe_events_lossless).
    pub fn subscribe_events(&self) -> tokio::sync::broadcast::Receiver<WorkflowEvent> {
        self.context.event_tx.subscribe()
    }

    /// Every agent event of the workflow from now on, in order, none lost
    /// however far the receiver lags. While it lags, the streamed chunks of
    /// one run's text (or reasoning) wait joined into one event, so the text
    /// arrives whole in fewer pieces and the queue holds little more than
    /// the lifecycle events. See [`event_stream::EventReceiver`].
    pub fn subscribe_events_lossless(&self) -> event_stream::EventReceiver {
        self.context.event_hub.subscribe()
    }

    /// Posts a note to the agents, with guidance that refines their task while
    /// the workflow runs, without changing their configuration (so a resume
    /// still accepts their saved tasks). A running agent of the audience gets
    /// it at its next safe turn boundary, in its `# Workflow context
    /// update`. A standing note (the default) is also in the initial prompt
    /// of every later run of the audience, and in the fresh conversation
    /// after a handover. See [`notes`](crate::notes).
    ///
    /// The text is trimmed. An empty one, one over
    /// [`MAX_NOTE_BYTES`](crate::notes::MAX_NOTE_BYTES), or one no agent
    /// receives returns `BuilderInvalid`, and an audience naming an
    /// unregistered agent returns `AgentNotFound`. The note is logged once
    /// (and recorded in the event log with persistence), and saved with
    /// the next checkpoint, or at once while agents run with the task journal.
    pub fn post_note(
        &self,
        note: crate::notes::Note,
    ) -> Result<crate::notes::PostedNote, WorkflowError> {
        self.notes_handle().post(note)
    }

    /// Posts `note` as [`post_note`](Self::post_note) does, using the host's
    /// `id` as the key. Reusing an ID returns the existing note, even after
    /// resuming from a checkpoint. The host can retry if it doesn't know
    /// whether the last post was saved.
    pub fn post_note_once(
        &self,
        id: uuid::Uuid,
        note: crate::notes::Note,
    ) -> Result<crate::notes::PostedNote, WorkflowError> {
        self.notes_handle().post_once(id, note)
    }

    /// Every note posted to this run, oldest first, including those restored
    /// from the checkpoint and those read from the control folder.
    pub fn notes(&self) -> Vec<crate::notes::PostedNote> {
        self.context.notes.notes(&self.context)
    }

    /// An image of a posted note ([`PostedNote::images`](crate::notes::PostedNote::images)),
    /// read from the run's image files or, in a run that isn't persisted,
    /// from memory.
    pub fn note_image(
        &self,
        image: &crate::notes::NoteImage,
    ) -> Result<arko_ai::Image, WorkflowError> {
        self.notes_handle().image(image)
    }

    /// A handle that posts notes from any task while the workflow runs.
    pub fn notes_handle(&self) -> crate::notes::NotesHandle {
        crate::notes::NotesHandle::new(&self.context)
    }

    /// Record that workflow code or a custom tool observed a resource.
    pub fn register_resource_read(
        &self,
        actor: ActorId,
        resource: ResourceId,
    ) -> Result<(), WorkflowError> {
        let tracker = self.context.resource_tracker.as_ref().ok_or_else(|| {
            WorkflowError::BuilderInvalid("context freshness is not enabled".to_string())
        })?;
        tracker.record_read(&actor, resource);
        Ok(())
    }

    /// Mark an arbitrary resource dirty and proactively notify active readers.
    pub async fn mark_resource_dirty(
        &self,
        actor: ActorId,
        resource: ResourceId,
    ) -> Result<Vec<ActorId>, WorkflowError> {
        let tracker = self.context.resource_tracker.as_ref().ok_or_else(|| {
            WorkflowError::BuilderInvalid("context freshness is not enabled".to_string())
        })?;
        let stale = tracker.record_write(&actor, resource.clone());
        for reader in &stale {
            self.context
                .messages
                .inject_task(
                    reader.task_id,
                    format!(
                        "Context freshness notice: {resource:?} changed after you observed it. Refresh that context before using it."
                    ),
                )
                .await;
            fire_hooks_on_context(&self.context, HookPoint::OnFreshnessConflict, |hook| {
                hook.agent_name = Some(reader.agent_name.clone());
                hook.agent_run_id = Some(reader.task_id);
                hook.metadata.insert(
                    "resource".to_string(),
                    serde_json::json!(format!("{resource:?}")),
                );
                hook.metadata
                    .insert("writer".to_string(), serde_json::json!(actor.agent_name));
            })?;
        }
        Ok(stale)
    }

    /// Mark the workflow run complete, fire its final lifecycle hook, persist
    /// the final snapshot, and return the accumulated result.
    ///
    /// A stopped run is not complete. The snapshot, which records the stop,
    /// is persisted, `PostWorkflow` doesn't fire, and the stop's error is
    /// returned ([`result`](Self::result) still returns the results). During
    /// a graceful stop's wrap-up, it first waits for the run to stop.
    pub async fn finish(&self) -> Result<WorkflowResult, WorkflowError> {
        if self.context.run_control.is_wrapping_up() {
            self.context.run_control.stopped().await;
        }
        if let Some(stop) = self.context.run_control.error() {
            self.checkpoint().await?;
            return Err(stop);
        }
        fire_hooks_on_context(&self.context, HookPoint::PostWorkflow, |_| {})?;
        self.checkpoint().await?;
        Ok(self.result())
    }

    pub fn pause(&self) -> Result<(), WorkflowError> {
        if !self
            .context
            .paused
            .swap(true, std::sync::atomic::Ordering::AcqRel)
        {
            fire_hooks_on_context(&self.context, HookPoint::OnWorkflowPause, |_| {})?;
        }
        Ok(())
    }

    pub fn resume(&self) -> Result<(), WorkflowError> {
        if self
            .context
            .paused
            .swap(false, std::sync::atomic::Ordering::AcqRel)
        {
            fire_hooks_on_context(&self.context, HookPoint::OnWorkflowResume, |_| {})?;
            self.context.resume_notify.notify_waiters();
        }
        Ok(())
    }

    pub fn is_paused(&self) -> bool {
        self.context
            .paused
            .load(std::sync::atomic::Ordering::Acquire)
    }

    /// Open a ballot. Its eligible voters must be among the workflow's
    /// voters ([`WorkflowBuilder::enable_voting`]), the agents offered
    /// `cast_vote`. With none named, every workflow voter is eligible.
    pub fn begin_ballot(&self, mut config: BallotConfig) -> Result<uuid::Uuid, WorkflowError> {
        let ballots = self.context.ballots.as_ref().ok_or_else(|| {
            WorkflowError::BuilderInvalid("structured voting is not enabled".to_string())
        })?;
        let mut eligible = config.eligible_voters.iter().collect::<Vec<_>>();
        eligible.sort();
        if let Some(voter) = eligible
            .into_iter()
            .find(|voter| !self.context.voters.contains(*voter))
        {
            return Err(WorkflowError::Deliberation(format!(
                "eligible voter '{voter}' is not offered cast_vote. Name it in WorkflowBuilder::enable_voting"
            )));
        }
        if config.eligible_voters.is_empty() {
            config.eligible_voters = self.context.voters.clone();
        }
        ballots.begin(config).map_err(WorkflowError::Deliberation)
    }

    pub fn finish_ballot(&self, ballot_id: uuid::Uuid) -> Result<BallotResult, WorkflowError> {
        self.context
            .ballots
            .as_ref()
            .ok_or_else(|| {
                WorkflowError::BuilderInvalid("structured voting is not enabled".to_string())
            })?
            .finish(ballot_id)
            .map_err(WorkflowError::Deliberation)
    }

    /// Execute an explicitly keyed replay-safe workflow step.
    ///
    /// A previously completed step returns its persisted output. An unresolved
    /// prior attempt returns [`WorkflowError::DurableInDoubt`] unless the step
    /// was explicitly declared retry-safe.
    pub async fn durable_step<I, O, F, Fut>(
        &self,
        spec: DurableStepSpec,
        input: &I,
        execute: F,
    ) -> Result<O, WorkflowError>
    where
        I: serde::Serialize,
        O: serde::Serialize + serde::de::DeserializeOwned,
        F: FnOnce(DurableStepContext) -> Fut,
        Fut: std::future::Future<Output = Result<O, WorkflowError>>,
    {
        self.ensure_running().await?;
        let store = self
            .context
            .durable_store
            .as_ref()
            .ok_or(WorkflowError::DurableUnavailable)?;
        let result = store.execute(&spec, input, execute).await;
        self.apply_stop(result).await
    }

    /// Execute a durable step with developer-supplied reconciliation for an
    /// uncertain prior outcome.
    pub async fn durable_step_with_resolver<I, O, F, Fut, R>(
        &self,
        spec: DurableStepSpec,
        input: &I,
        execute: F,
        resolver: &R,
    ) -> Result<O, WorkflowError>
    where
        I: serde::Serialize + Sync,
        O: serde::Serialize + serde::de::DeserializeOwned,
        F: FnOnce(DurableStepContext) -> Fut,
        Fut: std::future::Future<Output = Result<O, WorkflowError>>,
        R: ResolveInDoubt<I, O>,
    {
        self.ensure_running().await?;
        let store = self
            .context
            .durable_store
            .as_ref()
            .ok_or(WorkflowError::DurableUnavailable)?;
        let result = store
            .execute_with_resolver(&spec, input, execute, resolver)
            .await;
        self.apply_stop(result).await
    }

    /// List steps whose side-effect outcome is not known.
    pub async fn in_doubt_steps(&self) -> Result<Vec<InDoubtContext>, WorkflowError> {
        let store = self
            .context
            .durable_store
            .as_ref()
            .ok_or(WorkflowError::DurableUnavailable)?;
        store.list_in_doubt().await
    }

    pub async fn resolve_in_doubt_completed<I, O>(
        &self,
        spec: &DurableStepSpec,
        input: &I,
        output: &O,
        actor: &str,
        reason: &str,
    ) -> Result<(), WorkflowError>
    where
        I: serde::Serialize,
        O: serde::Serialize,
    {
        let store = self
            .context
            .durable_store
            .as_ref()
            .ok_or(WorkflowError::DurableUnavailable)?;
        store
            .operator_complete(spec, input, output, actor, reason)
            .await
    }

    pub async fn resolve_in_doubt_failed<I: serde::Serialize>(
        &self,
        spec: &DurableStepSpec,
        input: &I,
        actor: &str,
        reason: &str,
    ) -> Result<(), WorkflowError> {
        let store = self
            .context
            .durable_store
            .as_ref()
            .ok_or(WorkflowError::DurableUnavailable)?;
        store
            .operator_permanently_fail(spec, input, actor, reason)
            .await
    }

    pub async fn authorize_in_doubt_retry<I: serde::Serialize>(
        &self,
        spec: &DurableStepSpec,
        input: &I,
        actor: &str,
        reason: &str,
    ) -> Result<(), WorkflowError> {
        let store = self
            .context
            .durable_store
            .as_ref()
            .ok_or(WorkflowError::DurableUnavailable)?;
        store
            .operator_authorize_retry(spec, input, actor, reason)
            .await
    }
}

/// A handle to a running agent, enabling non-blocking spawn-then-wait patterns.
///
/// Obtained via [`Workflow::spawn_agent`]. You can drive it in two ways:
///
/// 1. For **default driving**, call [`wait`](AgentHandle::wait) to let the workflow
///    engine handle all events (hooks, context freshness, budget) and return the result.
///
/// 2. For **custom driving**, call [`into_parts`](AgentHandle::into_parts) to get
///    the raw event receiver, command sender, and join handle for manual event
///    processing.
///
/// Dropping the handle without calling either stops the agent. Its runtime
/// task is aborted and no result is recorded.
pub struct AgentHandle {
    /// Taken by `wait` or `into_parts`.
    run: Option<StartedRun>,
    context: Arc<SharedContext>,
    persistence: Option<Arc<PersistenceManager>>,
}

impl AgentHandle {
    pub(crate) fn new(
        run: StartedRun,
        context: Arc<SharedContext>,
        persistence: Option<Arc<PersistenceManager>>,
    ) -> Self {
        Self {
            run: Some(run),
            context,
            persistence,
        }
    }

    fn run(&self) -> &StartedRun {
        self.run
            .as_ref()
            .expect("the run is taken only by consuming the handle")
    }

    fn take_run(&mut self) -> StartedRun {
        self.run
            .take()
            .expect("the run is taken only by consuming the handle")
    }

    /// Returns the name of the agent this handle controls.
    pub fn agent_name(&self) -> &str {
        &self.run().agent_name
    }

    /// Drive the event loop with default workflow behavior and wait for completion.
    ///
    /// Applies the workflow's approval and error recovery policies, hooks,
    /// context freshness, and budget tracking. Returns the agent result on
    /// completion, and otherwise the same errors as [`Workflow::run_agent`].
    pub async fn wait(mut self) -> Result<AgentResult, WorkflowError> {
        let run = self.take_run();
        let result = engine::drive_to_result(run, &self.context, self.persistence.as_ref()).await;
        if self.context.run_control.is_stopped() {
            engine::save_stop_checkpoint(&self.context, self.persistence.as_ref()).await;
        }
        result
    }

    /// Decompose the handle into raw parts for custom event processing.
    ///
    /// Returns `(event_receiver, command_sender, join_handle, agent_name)`.
    ///
    /// When using this, the caller is responsible for processing
    /// [`AgentEvent`](arko_agents::runtime::event::AgentEvent)s and sending
    /// appropriate [`UserCommand`](arko_agents::runtime::command::UserCommand)s.
    /// Hooks and budget tracking are **not** applied automatically. Cancelling
    /// the run still sends the agent `CancelTask`, and the tool middleware
    /// still cancels it at its next tool call. The workflow can't observe
    /// the agent's end. Other agents see it as running for the rest of the
    /// run, and the task journal doesn't save it
    /// ([`PersistenceConfig::task_journal`]).
    #[allow(clippy::type_complexity)]
    pub fn into_parts(
        mut self,
    ) -> (
        tokio::sync::mpsc::Receiver<arko_agents::runtime::event::AgentEvent>,
        tokio::sync::mpsc::Sender<arko_agents::runtime::command::UserCommand>,
        tokio::task::JoinHandle<Result<arko_agents::Task, arko_agents::ArkoAgentsError>>,
        String,
    ) {
        let run = self.take_run();
        if let Some(journal) = &run.journal {
            journal.end_live_run(run.agent_run_id);
        }
        (
            run.event_rx,
            run.cmd_tx,
            run.join_handle.into_inner(),
            run.agent_name,
        )
    }
}

impl Drop for AgentHandle {
    fn drop(&mut self) {
        // Dropped unused, so the runtime task is aborted with the run.
        if let Some(run) = self.run.take() {
            engine::abandon_run(&run, &self.context);
        }
    }
}

/// Builder for constructing [`Workflow`] instances.
pub struct WorkflowBuilder {
    name: Option<String>,
    metadata: WorkflowMetadata,
    workspace: Option<PathBuf>,
    llm_client: Option<Arc<LLMClient>>,
    agents: Vec<(String, AgentConfig)>,
    memory_config: Option<MemoryConfig>,
    /// Checkpoint memory tier name -> configured tier name, applied on resume.
    memory_renames: HashMap<String, String>,
    /// Checkpoint memory tiers to discard on resume.
    dropped_memory_tiers: HashSet<String>,
    budget_limit: Option<f64>,
    budget_warning: Option<f64>,
    agent_budgets: HashMap<String, f64>,
    plan_budget: crate::budget::PlanBudget,
    budget_exceeded_policy: crate::budget::BudgetExceededPolicy,
    wait_for_budget_raise: bool,
    hooks: Vec<(HookPoint, HookCallback)>,
    persistence_config: Option<PersistenceConfig>,
    resume_from: Option<PathBuf>,
    freshness_config: Option<ContextFreshnessConfig>,
    global_tools: Vec<Arc<dyn arko_agents::tool::Tool>>,
    agent_tools: HashMap<String, Vec<Arc<dyn arko_agents::tool::Tool>>>,
    /// The (agent, tool name) pairs of `agent_tools` registered for saved
    /// runs only ([`resume_only_agent_tool`](Self::resume_only_agent_tool)).
    resume_only_tools: HashSet<(String, String)>,
    global_interceptors: Vec<Arc<dyn ToolResultInterceptor>>,
    agent_interceptors: HashMap<String, Vec<Arc<dyn ToolResultInterceptor>>>,
    handover_thresholds: HashMap<String, arko_agents::HandoverThreshold>,
    tool_image_sink: Option<Arc<dyn arko_agents::ToolImageSink>>,
    #[cfg(any(unix, windows))]
    background_jobs: Option<Arc<arko_agents::terminal::TerminalManager>>,
    completion_verifiers: Vec<CompletionVerifierConfig>,
    distillation_configs: Vec<DistillationConfig>,
    services_config: Option<WorkflowServicesConfig>,
    subagents: Option<crate::subagents::SubagentsConfig>,
    messaging: Option<MessagingPolicy>,
    wait_timeouts: WaitTimeouts,
    user_input_handler: Option<Arc<dyn UserInputHandler>>,
    approval_policy: crate::policy::ApprovalPolicy,
    error_recovery_policy: crate::policy::ErrorRecoveryPolicy,
    recovery_waits: crate::policy::RecoveryWaits,
    parallel: crate::context::ParallelSettings,
    /// `Some(voters)` once voting is enabled.
    voters: Option<HashSet<String>>,
    interception_failure_policy: Option<InterceptionFailurePolicy>,
    cancel_grace_period: std::time::Duration,
    /// Agents that get a note only when it names them.
    notes_by_name_only: std::collections::BTreeSet<String>,
    notes_reply_hints: std::collections::BTreeMap<String, String>,
    /// Agents whose saved runs keep their own configuration on resume.
    keep_saved_configs: std::collections::BTreeSet<String>,
    /// Read notes from the run directory's control folder.
    control_folder: bool,
}

impl WorkflowBuilder {
    pub fn new() -> Self {
        Self {
            name: None,
            metadata: WorkflowMetadata::default(),
            workspace: None,
            llm_client: None,
            agents: Vec::new(),
            memory_config: None,
            memory_renames: HashMap::new(),
            dropped_memory_tiers: HashSet::new(),
            budget_limit: None,
            budget_warning: None,
            agent_budgets: HashMap::new(),
            plan_budget: crate::budget::PlanBudget::default(),
            budget_exceeded_policy: crate::budget::BudgetExceededPolicy::default(),
            wait_for_budget_raise: false,
            hooks: Vec::new(),
            persistence_config: None,
            resume_from: None,
            freshness_config: None,
            global_tools: Vec::new(),
            agent_tools: HashMap::new(),
            resume_only_tools: HashSet::new(),
            global_interceptors: Vec::new(),
            agent_interceptors: HashMap::new(),
            handover_thresholds: HashMap::new(),
            tool_image_sink: None,
            #[cfg(any(unix, windows))]
            background_jobs: None,
            completion_verifiers: Vec::new(),
            distillation_configs: Vec::new(),
            services_config: None,
            subagents: None,
            messaging: Some(MessagingPolicy::default()),
            wait_timeouts: WaitTimeouts::default(),
            user_input_handler: None,
            approval_policy: crate::policy::ApprovalPolicy::default(),
            error_recovery_policy: crate::policy::ErrorRecoveryPolicy::default(),
            recovery_waits: crate::policy::RecoveryWaits::default(),
            parallel: crate::context::ParallelSettings::default(),
            voters: None,
            interception_failure_policy: None,
            cancel_grace_period: DEFAULT_CANCEL_GRACE_PERIOD,
            notes_by_name_only: std::collections::BTreeSet::new(),
            notes_reply_hints: std::collections::BTreeMap::new(),
            keep_saved_configs: std::collections::BTreeSet::new(),
            control_folder: false,
        }
    }

    /// Set the workflow name.
    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }

    /// Set the workspace directory.
    pub fn workspace(mut self, path: impl Into<PathBuf>) -> Self {
        self.workspace = Some(path.into());
        self
    }

    /// Set the LLM client.
    pub fn llm_client(mut self, client: Arc<LLMClient>) -> Self {
        self.llm_client = Some(client);
        self
    }

    /// Register a named agent configuration.
    pub fn agent(mut self, name: impl Into<String>, config: AgentConfig) -> Self {
        self.agents.push((name.into(), config));
        self
    }

    /// Configure the memory system.
    pub fn memory(mut self, config: MemoryConfig) -> Self {
        self.memory_config = Some(config);
        self
    }

    /// Set the budget limit in dollars. What happens when it is exceeded is
    /// the [`budget_exceeded_policy`](Self::budget_exceeded_policy). By
    /// default the agents pause, to go on once it is raised
    /// ([`Workflow::set_budget`]). On resume, see
    /// [`resume_from`](Self::resume_from) for how it combines with the
    /// limit the checkpoint recorded.
    pub fn budget(mut self, limit: f64) -> Self {
        self.budget_limit = Some(limit);
        self
    }

    /// Limits the percentage points a run may use in each subscription plan's
    /// five-hour and seven-day windows. Set `five_hour` and `seven_day` for
    /// all plans. The `chatgpt` and `claude_code` limits override those
    /// values for the respective plans.
    ///
    /// Each plan counts separately from the levels in its first usage report
    /// (Claude Code's `rate_limit_event` or ChatGPT OAuth's usage headers).
    /// When a window resets, the total retains points already used and the
    /// new period starts at 0.
    ///
    /// Plan usage is account-wide. Every agent updates the same windows for
    /// its plan. Other use of that plan while the run is active counts too.
    /// Usage is known only after a request completes. As with a dollar
    /// budget, requests in flight when the run reaches its limit can take it
    /// over budget.
    ///
    /// Exceeding any plan's window's limit is handled as exceeding the
    /// dollar budget is (see [`budget_exceeded_policy`](Self::budget_exceeded_policy)), so
    /// by default agents are held until it is raised
    /// ([`Workflow::set_plan_budget`]). `OnBudgetExceeded` fires once per
    /// crossing, with `plan` (`chatgpt` or `claude_code`), `plan_window`
    /// (`five_hour` or `seven_day`), `plan_points_used`, and
    /// `plan_points_limit` in its metadata. Checkpoints record the limits
    /// and the counting, so a resumed run counts from where the run
    /// started. On resume, each limit combines with the recorded one as
    /// dollar limits do (see [`resume_from`](Self::resume_from)).
    pub fn plan_budget(mut self, budget: crate::budget::PlanBudget) -> Self {
        self.plan_budget = budget;
        self
    }

    /// What happens when the workflow's budget, or an agent's, is exceeded.
    /// [`BudgetExceededPolicy::Pause`](crate::budget::BudgetExceededPolicy::Pause)
    /// (the default) holds each agent over it before its next model
    /// request until the budget is raised.
    /// [`BudgetExceededPolicy::Cancel`](crate::budget::BudgetExceededPolicy::Cancel)
    /// cancels it.
    pub fn budget_exceeded_policy(mut self, policy: crate::budget::BudgetExceededPolicy) -> Self {
        self.budget_exceeded_policy = policy;
        self
    }

    /// Sets whether a host-started run (for example, `run_agent`) waits in
    /// the call for a budget increase under
    /// [`BudgetExceededPolicy::Pause`](crate::budget::BudgetExceededPolicy::Pause).
    /// Runs inside another agent's tool call always wait.
    ///
    /// By default the host's call returns [`WorkflowError::AgentPaused`] with
    /// cause `BudgetExceeded`. Raise the budget and call
    /// [`Workflow::resume_agent`] to continue. Enable waiting if another task
    /// or a UI can call [`Workflow::set_budget`] or
    /// [`Workflow::set_agent_budget`] during the run.
    pub fn wait_for_budget_raise(mut self, enabled: bool) -> Self {
        self.wait_for_budget_raise = enabled;
        self
    }

    /// Set the budget warning threshold in dollars.
    pub fn budget_warning(mut self, threshold: f64) -> Self {
        self.budget_warning = Some(threshold);
        self
    }

    /// Register a lifecycle hook.
    pub fn hook(mut self, point: HookPoint, callback: HookCallback) -> Self {
        self.hooks.push((point, callback));
        self
    }

    /// Configure persistence.
    pub fn persistence(mut self, config: PersistenceConfig) -> Self {
        self.persistence_config = Some(config);
        self
    }

    /// Set `agent`'s own budget limit in dollars. Its runs together may
    /// spend this much. Exceeding it is handled as exceeding the workflow's
    /// budget is (see [`budget_exceeded_policy`](Self::budget_exceeded_policy)),
    /// for that agent's runs only.
    pub fn agent_budget(mut self, agent: impl Into<String>, limit: f64) -> Self {
        self.agent_budgets.insert(agent.into(), limit);
        self
    }

    /// Explicitly disable run persistence and durable steps, and with them
    /// the [control folder](Self::control_folder), which is in the run
    /// directory.
    pub fn ephemeral(mut self) -> Self {
        self.persistence_config = None;
        self.resume_from = None;
        self.control_folder = false;
        self
    }

    pub fn metadata(mut self, metadata: WorkflowMetadata) -> Self {
        self.metadata = metadata;
        self
    }

    /// On resume, restore the checkpoint's memory tier `from` into the
    /// configured tier `to` (a tier renamed in code).
    pub fn rename_memory_tier_on_resume(
        mut self,
        from: impl Into<String>,
        to: impl Into<String>,
    ) -> Self {
        self.memory_renames.insert(from.into(), to.into());
        self
    }

    /// On resume, discard the checkpoint's memory tier `name` (one no longer
    /// configured), with its content and history. Without this, a
    /// checkpoint tier that matches no configured tier makes `build` fail.
    pub fn drop_memory_tier_on_resume(mut self, name: impl Into<String>) -> Self {
        self.dropped_memory_tiers.insert(name.into());
        self
    }

    /// On resume, the saved runs of these agents (registration names) keep
    /// the configuration saved in their tasks, while their new runs use the
    /// one registered now. A host may change an agent's instructions or
    /// tools between runs, such as a chat whose next conversation takes new
    /// instructions. A continued run is driven by its task's configuration
    /// anyway. Instead of an unchanged configuration, `build` then checks
    /// that every tool a saved run offers is still there (built in,
    /// registered, or added by the workflow), and names the first missing
    /// one. Adds to earlier calls. By default, every resumable run's
    /// agent must keep its configuration ([`resume_from`](Self::resume_from)).
    pub fn keep_saved_configs<I, S>(mut self, agents: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.keep_saved_configs
            .extend(agents.into_iter().map(Into::into));
        self
    }

    /// Restore workflow state from a checkpoint when building. Persistence
    /// must also be configured, and its run directory must match the
    /// checkpoint's workflow-run identity.
    ///
    /// Agent runs that were running when the checkpoint was written come
    /// back `Interrupted`, with their tasks. See
    /// [`Workflow::interrupted_runs`] and [`Workflow::recover_agent`]. The
    /// usage they reported that the checkpoint's cost ledger lacks is
    /// charged now.
    ///
    /// The checkpoint records the budget limits in effect at the time of the
    /// save, including changes from [`Workflow::set_budget`] and
    /// [`Workflow::set_agent_budget`]. The same rules apply to the workflow
    /// budget, each agent's budget, and every window and plan limit in
    /// [`plan_budget`](Self::plan_budget):
    ///
    /// - A limit omitted from the builder stays unset even if the checkpoint
    ///   recorded one.
    /// - If the checkpoint has no record of a limit, the builder's value
    ///   applies.
    /// - If both specify a limit, the higher one applies. Resuming with the
    ///   original budget keeps a raise made during the run but not a
    ///   reduction.
    ///
    /// Plan usage continues from the levels the run first saw, not the levels
    /// at resume. If the checkpoint predates separate counts for each plan,
    /// the first plan to report inherits the saved count.
    ///
    /// For memory, the current configuration decides each tier's readers,
    /// writers, limit, and write mode, and the checkpoint supplies content
    /// and history by tier name. A configured tier the checkpoint lacks
    /// starts as configured. A checkpoint tier matching no configured tier
    /// makes `build` fail, unless it is mapped to one with
    /// [`rename_memory_tier_on_resume`](Self::rename_memory_tier_on_resume)
    /// or discarded with
    /// [`drop_memory_tier_on_resume`](Self::drop_memory_tier_on_resume).
    pub fn resume_from(mut self, checkpoint: impl Into<PathBuf>) -> Self {
        self.resume_from = Some(checkpoint.into());
        self
    }

    /// Enable generalized context freshness for files, directory listings,
    /// memory tiers, and custom resources.
    pub fn context_freshness(mut self, config: ContextFreshnessConfig) -> Self {
        self.freshness_config = Some(config);
        self
    }

    /// Register a tool available to all agents.
    pub fn global_tool(mut self, tool: Arc<dyn arko_agents::tool::Tool>) -> Self {
        self.global_tools.push(tool);
        self
    }

    /// Register a tool available only to a specific agent.
    pub fn agent_tool(
        mut self,
        agent_name: impl Into<String>,
        tool: Arc<dyn arko_agents::tool::Tool>,
    ) -> Self {
        self.agent_tools
            .entry(agent_name.into())
            .or_default()
            .push(tool);
        self
    }

    /// Register a tool for an agent's saved runs only. A saved run that
    /// keeps its own configuration ([`keep_saved_configs`](Self::keep_saved_configs))
    /// and lists the tool is offered it and can call it, and a resume that
    /// needs it is accepted. A new run, or a run continued with a new
    /// configuration ([`ContinueOptions::reconfigure`]), is not offered it
    /// unless its configuration lists it. Use it for a tool a saved run may
    /// still list that the session no longer provides, such as a tool of a
    /// server that isn't running, to stand in for it. The tool's name must
    /// differ from the agent's other tools.
    pub fn resume_only_agent_tool(
        mut self,
        agent_name: impl Into<String>,
        tool: Arc<dyn arko_agents::tool::Tool>,
    ) -> Self {
        let agent_name = agent_name.into();
        self.resume_only_tools
            .insert((agent_name.clone(), tool.name()));
        self.agent_tool(agent_name, tool)
    }

    /// Register a tool result interceptor applied to all agents.
    ///
    /// Multiple global interceptors are chained in registration order.
    /// Global interceptors run before any agent-specific interceptors.
    pub fn tool_result_interceptor(mut self, interceptor: Arc<dyn ToolResultInterceptor>) -> Self {
        self.global_interceptors.push(interceptor);
        self
    }

    /// Register a tool result interceptor applied only to a specific agent.
    ///
    /// Multiple interceptors for the same agent are chained in registration order,
    /// and run after any global interceptors.
    pub fn agent_tool_result_interceptor(
        mut self,
        agent_name: impl Into<String>,
        interceptor: Arc<dyn ToolResultInterceptor>,
    ) -> Self {
        self.agent_interceptors
            .entry(agent_name.into())
            .or_default()
            .push(interceptor);
        self
    }

    /// Hands `agent_name`'s runs over at `threshold` in place of their
    /// configuration's threshold. The host keeps a clone and may change it
    /// at any time, also while the runs run. It isn't saved with the
    /// workflow. A host that resumes the workflow gives it again. See
    /// [`HandoverThreshold`](arko_agents::HandoverThreshold).
    pub fn agent_handover_threshold(
        mut self,
        agent_name: impl Into<String>,
        threshold: arko_agents::HandoverThreshold,
    ) -> Self {
        self.handover_thresholds
            .insert(agent_name.into(), threshold);
        self
    }

    /// Sends images from all agents' tool calls to `sink` for display.
    /// Sources include `read_file`, MCP tools, and Claude Code's `Read`.
    /// Events identify each image by run (`task_id`) and `tool_call_id` but
    /// carry no image bytes. See
    /// [`ToolImageSink`](arko_agents::ToolImageSink).
    pub fn tool_image_sink(mut self, sink: Arc<dyn arko_agents::ToolImageSink>) -> Self {
        self.tool_image_sink = Some(sink);
        self
    }

    /// Lets the host move long tool calls to the background with
    /// `TerminalManager::move_to_background`. The manager `jobs` lists
    /// eligible calls from all agents while they run. If the agents have
    /// terminal tools, pass the manager those tools use.
    ///
    /// When a background call finishes, the agent receives the result as a
    /// note. The exceptions are `wait_for_agents` and `wait_for_message`.
    /// Both waits end when moved. If a subagent finishes, fails, or stops,
    /// its background calls and monitors stop too because no one would
    /// receive their notes. Its commands keep running.
    ///
    /// With [`subagents`](Self::subagents), the workflow tells the manager
    /// whether each agent has workers running. This lets a monitor last as
    /// long as the workers do (`monitor_start`'s `lasts`, see
    /// `TerminalManager::add_worker_liveness`). Workflows that share a
    /// manager each report on their own workers for the lifetime of the
    /// workflow. See
    /// [`AgentRuntime::with_background_jobs`](arko_agents::AgentRuntime::with_background_jobs).
    #[cfg(any(unix, windows))]
    pub fn background_jobs(mut self, jobs: Arc<arko_agents::terminal::TerminalManager>) -> Self {
        self.background_jobs = Some(jobs);
        self
    }

    /// Set the failure policy for tool result interception.
    ///
    /// Defaults to `UseRawResult`. If interception fails, log a warning and
    /// continue without that interceptor's changes.
    ///
    /// The policy applies to each interceptor in order. Global interceptors
    /// run first, then the agent's interceptors, then its distillers. Only
    /// the failing interceptor retries, up to the policy's attempt limit. If
    /// it still fails, the chain skips it. The next interceptor and the agent
    /// get the last successful output, preserving earlier changes like
    /// redactions.
    ///
    /// `InformAgent` and `RetryThenInformAgent` append a note about the
    /// failure to the result. For `load_skill`, interception requires the
    /// agent to opt in through `SkillsConfig::load_skill_interception` and
    /// uses the policy set there.
    pub fn interception_failure_policy(mut self, policy: InterceptionFailurePolicy) -> Self {
        self.interception_failure_policy = Some(policy);
        self
    }

    pub fn completion_verifier(mut self, config: CompletionVerifierConfig) -> Self {
        self.completion_verifiers.push(config);
        self
    }

    pub fn distiller(mut self, config: DistillationConfig) -> Self {
        self.distillation_configs.push(config);
        self
    }

    pub fn workflow_services(mut self, config: WorkflowServicesConfig) -> Self {
        self.services_config = Some(config);
        self
    }

    /// Lets the workflow services' callers start background subagents of
    /// their targets, with runs that work while the caller goes on, with
    /// messages between them (see [`crate::subagents`]). Needs
    /// [`workflow_services`](Self::workflow_services).
    pub fn subagents(mut self, config: crate::subagents::SubagentsConfig) -> Self {
        self.subagents = Some(config);
        self
    }

    /// Set whom each agent may message with the `send_message` tool. By
    /// default every agent may message every other agent.
    pub fn messaging(mut self, policy: MessagingPolicy) -> Self {
        self.messaging = Some(policy);
        self
    }

    /// Offer no agent the `send_message` tool. The tool name is then free
    /// for a host tool.
    pub fn disable_messaging(mut self) -> Self {
        self.messaging = None;
        self
    }

    /// These agents (registration names) get a note ([`Workflow::post_note`])
    /// only when its audience names them, as completion verifiers do. Roles
    /// that must stay independent of the operator's steering, such as a
    /// checker. Adds to earlier calls. By default, none besides the verifiers'
    /// reviews.
    pub fn notes_by_name_only<I, S>(mut self, agents: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.notes_by_name_only
            .extend(agents.into_iter().map(Into::into));
        self
    }

    /// Ends the context updates that give `agent` (a registration name) a
    /// note with `hint`, as a paragraph of its own after the notes, when at
    /// least one note in the update is the operator's
    /// ([`NoteSource::Operator`](crate::notes::NoteSource::Operator)). The
    /// framework only places the text. A host words it, for instance to
    /// remind the agent to answer an operator's note in its reply, where the
    /// user reads it, and not in its thinking. An update that carries only
    /// notes from the host or from other agents, and every initial prompt and
    /// handover, has none. The hint is trimmed, and a blank one removes the
    /// agent's earlier hint. By default, no agent has one.
    pub fn notes_reply_hint(mut self, agent: impl Into<String>, hint: impl Into<String>) -> Self {
        let (agent, hint) = (agent.into(), hint.into());
        match hint.trim() {
            "" => self.notes_reply_hints.remove(&agent),
            hint => self.notes_reply_hints.insert(agent, hint.to_string()),
        };
        self
    }

    /// Opt in to reading notes from the run directory's control
    /// folder, `<run dir>/control/`, which another process writes with
    /// [`notes::control::post_note`](crate::notes::control::post_note) (a
    /// binary's `note` subcommand, or the `runctl` example) while the
    /// workflow runs or is stopped. `build` creates the folder. The
    /// workflow reads it at its agents' turn boundaries and when it starts
    /// an agent, and posts each note as [`Workflow::post_note`] does.
    /// While agents run, it also reads stop requests from the folder
    /// ([`notes::control::request_stop`](crate::notes::control::request_stop))
    /// every second and stops the runs they name, as
    /// [`Workflow::stop_run`] does. Requires
    /// [`persistence`](Self::persistence). Whoever can write the folder can
    /// post notes and stop runs. Keep the run directory out of the agents'
    /// reach.
    pub fn control_folder(mut self) -> Self {
        self.control_folder = true;
        self
    }

    /// Sets the maximum wait for `wait_for_message` unless the agent has its
    /// own
    /// [`agent_wait_for_message_timeout`](Self::agent_wait_for_message_timeout).
    /// The default [`WaitForMessageTimeout::Auto`] ends the wait just before
    /// the prompt cache expires so the next request can reuse it. The wait is
    /// 4 minutes 30 seconds, 27 minutes over ChatGPT OAuth, or 54 minutes
    /// with Anthropic's 1-hour TTL.
    ///
    /// A fixed `Duration` must be positive and at most 24 hours. The
    /// remaining cache lifetime limits every wait when known. An agent can
    /// call the tool again to wait longer.
    pub fn wait_for_message_timeout(mut self, timeout: impl Into<WaitForMessageTimeout>) -> Self {
        self.wait_timeouts.workflow = timeout.into();
        self
    }

    /// How long `wait_for_message` waits at most for `agent`, in place of the
    /// workflow's setting ([`wait_for_message_timeout`](Self::wait_for_message_timeout)).
    pub fn agent_wait_for_message_timeout(
        mut self,
        agent: impl Into<String>,
        timeout: impl Into<WaitForMessageTimeout>,
    ) -> Self {
        self.wait_timeouts
            .agents
            .insert(agent.into(), timeout.into());
        self
    }

    pub fn user_input_handler(mut self, handler: Arc<dyn UserInputHandler>) -> Self {
        self.user_input_handler = Some(handler);
        self
    }

    /// Sets how the workflow handles tool approval requests. **The default
    /// [`ApprovalPolicy::ApproveAll`](crate::policy::ApprovalPolicy::ApproveAll)
    /// approves every call** without human input. This includes calls marked
    /// for approval in the agent configuration and paths outside the
    /// workspace under `PathSafetyPolicy::RequireApproval`. The workflow logs
    /// a warning on each agent's first such call.
    ///
    /// `RespectAgentConfig` pauses the agent for the caller. `Handler`
    /// decides each call in-process.
    pub fn approval_policy(mut self, policy: crate::policy::ApprovalPolicy) -> Self {
        self.approval_policy = policy;
        self
    }

    /// Sets how to handle error-recovery pauses. **The default
    /// [`ErrorRecoveryPolicy::Automatic`](crate::policy::ErrorRecoveryPolicy::Automatic)
    /// has no attempt limit.** It waits out temporary failures (outages, rate
    /// limits, and plan usage limits) and fails the run with an error for
    /// permanent failures. `Limited { max }` caps automatic recoveries.
    /// `ReturnToCaller` pauses for the caller at every error-recovery
    /// decision.
    pub fn error_recovery_policy(mut self, policy: crate::policy::ErrorRecoveryPolicy) -> Self {
        self.error_recovery_policy = policy;
        self
    }

    /// Runs at most `max` agents of a `run_agents_parallel` call at once.
    /// The others start as places free up, in input order. By default, no cap,
    /// every agent starts at once. `build` rejects zero. Workflow services
    /// have their own limit (`WorkflowServicesConfig::max_active_calls`).
    pub fn max_parallel_agents(mut self, max: usize) -> Self {
        self.parallel.max_agents = Some(max);
        self
    }

    /// Stops `run_agents_parallel` at the first failure. Active agents are
    /// cancelled within the grace period, pending agents don't start, and the
    /// call returns the failure. Pauses don't count as failures, even when a
    /// verifier couldn't review a completion.
    ///
    /// Off by default. All agents then run to completion and the call returns
    /// the first failure in input order.
    pub fn fail_fast(mut self, enabled: bool) -> Self {
        self.parallel.fail_fast = enabled;
        self
    }

    /// Shortens automatic recovery's waits (tests only).
    #[cfg(test)]
    pub(crate) fn recovery_waits(mut self, waits: crate::policy::RecoveryWaits) -> Self {
        self.recovery_waits = waits;
        self
    }

    /// Enable structured ballots, with `voters` (registration names) offered
    /// the `cast_vote` tool. Other agents are not. A ballot's eligible
    /// voters must be among them.
    pub fn enable_voting<I, S>(mut self, voters: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.voters = Some(voters.into_iter().map(Into::into).collect());
        self
    }

    /// How long a stopped run waits for each running agent to stop before
    /// aborting it (default [`DEFAULT_CANCEL_GRACE_PERIOD`], 30 seconds). An
    /// agent stops at its next step. One running a long tool call stops once
    /// the call returns.
    pub fn cancel_grace_period(mut self, grace_period: std::time::Duration) -> Self {
        self.cancel_grace_period = grace_period;
        self
    }

    /// Build the workflow.
    pub fn build(self) -> Result<Workflow, WorkflowError> {
        for config in &self.distillation_configs {
            config.validate()?;
        }
        let name = self.name.ok_or(WorkflowError::BuilderMissing {
            field: "name".into(),
        })?;
        let workspace = self.workspace.ok_or(WorkflowError::BuilderMissing {
            field: "workspace".into(),
        })?;
        let llm_client = self.llm_client.ok_or(WorkflowError::BuilderMissing {
            field: "llm_client".into(),
        })?;

        if self.agents.is_empty() {
            return Err(WorkflowError::BuilderMissing {
                field: "agents (at least one required)".into(),
            });
        }

        if !self.metadata.supported_platforms.is_empty()
            && !self
                .metadata
                .supported_platforms
                .iter()
                .any(|platform| platform.matches_host())
        {
            return Err(WorkflowError::BuilderInvalid(format!(
                "workflow does not support host platform {}/{}",
                std::env::consts::OS,
                std::env::consts::ARCH
            )));
        }

        let workspace = normalize_workspace(&workspace)?;
        if self.parallel.max_agents == Some(0) {
            return Err(WorkflowError::BuilderInvalid(
                "max_parallel_agents must be at least 1".to_string(),
            ));
        }

        for (label, value) in [
            ("budget limit", self.budget_limit),
            ("budget warning", self.budget_warning),
        ] {
            if let Some(value) = value
                && (!value.is_finite() || value < 0.0)
            {
                return Err(WorkflowError::BuilderInvalid(format!(
                    "{label} must be finite and non-negative"
                )));
            }
        }
        self.plan_budget
            .validate()
            .map_err(WorkflowError::BuilderInvalid)?;

        let mut agent_names = HashSet::new();
        for (agent_name, _) in &self.agents {
            if !agent_names.insert(agent_name.clone()) {
                return Err(WorkflowError::BuilderInvalid(format!(
                    "duplicate agent name '{agent_name}'"
                )));
            }
        }

        for referenced_agent in self
            .agent_tools
            .keys()
            .chain(self.agent_interceptors.keys())
            .chain(self.handover_thresholds.keys())
        {
            if !agent_names.contains(referenced_agent) {
                return Err(WorkflowError::BuilderInvalid(format!(
                    "configuration references unknown agent '{referenced_agent}'"
                )));
            }
        }
        for (agent, limit) in &self.agent_budgets {
            if !agent_names.contains(agent) {
                return Err(WorkflowError::BuilderInvalid(format!(
                    "agent budget references unknown agent '{agent}'"
                )));
            }
            if !limit.is_finite() || *limit < 0.0 {
                return Err(WorkflowError::BuilderInvalid(format!(
                    "budget for agent '{agent}' must be finite and non-negative"
                )));
            }
        }

        for verifier in &self.completion_verifiers {
            if !agent_names.contains(&verifier.verifier_agent) {
                return Err(WorkflowError::BuilderInvalid(format!(
                    "completion verifier '{}' references unknown agent '{}'",
                    verifier.name, verifier.verifier_agent
                )));
            }
            if verifier.target_agents.is_empty() {
                return Err(WorkflowError::BuilderInvalid(format!(
                    "completion verifier '{}' has no target. Name the agents it verifies with target(..)",
                    verifier.name
                )));
            }
            for target in &verifier.target_agents {
                if !agent_names.contains(target) {
                    return Err(WorkflowError::BuilderInvalid(format!(
                        "completion verifier '{}' targets unknown agent '{}'",
                        verifier.name, target
                    )));
                }
            }
        }

        for (name, config) in &self.agents {
            crate::verification::refuse_text_endings(&self.completion_verifiers, name, config)
                .map_err(WorkflowError::BuilderInvalid)?;
        }

        for distiller in &self.distillation_configs {
            if let Some(target) = distiller
                .target_agents
                .iter()
                .find(|target| !agent_names.contains(*target))
            {
                return Err(WorkflowError::BuilderInvalid(format!(
                    "distiller '{}' targets unknown agent '{target}'",
                    distiller.name
                )));
            }
        }

        // Claude Code runs its built-in tools itself, so their output can't be
        // replaced.
        for distiller in &self.distillation_configs {
            let claude_code_target = self.agents.iter().any(|(name, config)| {
                distiller.target_agents.contains(name) && config.runs_in_claude_code()
            });
            if let Some(tool) = distiller
                .target_tools
                .iter()
                .find(|tool| arko_agents::claude_code::is_built_in_tool(tool))
                .filter(|_| claude_code_target)
            {
                return Err(WorkflowError::BuilderInvalid(format!(
                    "distiller '{}' targets Claude Code's '{tool}', whose output can't be distilled. Claude Code runs its built-in tools itself.",
                    distiller.name
                )));
            }
        }

        if let Some(config) = &self.memory_config {
            config.validate(&agent_names)?;
        }
        if let Some(config) = &self.persistence_config {
            config.validate()?;
        }
        if let Some(services) = &self.services_config {
            services.validate(&agent_names)?;
            if services.allowed_callers.is_empty() && !services.all_callers {
                log::warn!(
                    "Workflow '{name}': workflow services name no caller, so no agent is offered run_workflow_agent (WorkflowServicesConfig::allow_caller)"
                );
            }
        }
        if let Some(subagents) = &self.subagents {
            if self.services_config.is_none() {
                return Err(WorkflowError::BuilderInvalid(
                    "subagents need workflow_services naming who may start which agent".to_string(),
                ));
            }
            subagents.validate()?;
        }
        if let Some(voters) = &self.voters {
            let mut voters = voters.iter().collect::<Vec<_>>();
            voters.sort();
            if let Some(unknown) = voters
                .into_iter()
                .find(|voter| !agent_names.contains(*voter))
            {
                return Err(WorkflowError::BuilderInvalid(format!(
                    "voting names unknown agent '{unknown}'"
                )));
            }
        }
        if let Some(unknown) = self
            .notes_by_name_only
            .iter()
            .find(|agent| !agent_names.contains(*agent))
        {
            return Err(WorkflowError::BuilderInvalid(format!(
                "notes_by_name_only names unknown agent '{unknown}'"
            )));
        }
        if let Some(unknown) = self
            .notes_reply_hints
            .keys()
            .find(|agent| !agent_names.contains(*agent))
        {
            return Err(WorkflowError::BuilderInvalid(format!(
                "notes_reply_hint names unknown agent '{unknown}'"
            )));
        }
        if let Some(unknown) = self
            .keep_saved_configs
            .iter()
            .find(|agent| !agent_names.contains(*agent))
        {
            return Err(WorkflowError::BuilderInvalid(format!(
                "keep_saved_configs names unknown agent '{unknown}'"
            )));
        }
        if self.control_folder && self.persistence_config.is_none() {
            return Err(WorkflowError::BuilderInvalid(
                "control_folder requires persistence. The control folder is in the run directory"
                    .to_string(),
            ));
        }
        warn_unknown_tool_names(
            &name,
            &self.agents,
            &self.global_tools,
            &self.agent_tools,
            self.freshness_config.as_ref(),
            &self.distillation_configs,
        );

        // Agents offered the workflow's send_message tool, those with a
        // permitted recipient.
        let mut roster = agent_names.iter().cloned().collect::<Vec<_>>();
        roster.sort();
        let (messaging_agents, receiving_agents) = match &self.messaging {
            Some(policy) => {
                policy.validate(&agent_names)?;
                let sending = roster
                    .iter()
                    .filter(|agent| !policy.recipients_of(agent, &roster).is_empty())
                    .cloned()
                    .collect::<HashSet<_>>();
                // Offered `wait_for_message`, because another agent may message it.
                let receiving = roster
                    .iter()
                    .filter(|agent| roster.iter().any(|sender| policy.permits(sender, agent)))
                    .cloned()
                    .collect::<HashSet<_>>();
                (sending, receiving)
            }
            None => (HashSet::new(), HashSet::new()),
        };
        for (agent, timeout) in std::iter::once((None, &self.wait_timeouts.workflow)).chain(
            self.wait_timeouts
                .agents
                .iter()
                .map(|(agent, timeout)| (Some(agent), timeout)),
        ) {
            if let Some(agent) = agent
                && !agent_names.contains(agent)
            {
                return Err(WorkflowError::BuilderInvalid(format!(
                    "wait_for_message timeout references unknown agent '{agent}'"
                )));
            }
            timeout.validate().map_err(WorkflowError::BuilderInvalid)?;
        }

        let mut global_tool_names = HashSet::new();
        for tool in &self.global_tools {
            let tool_name = tool.name();
            if matches!(
                tool_name.as_str(),
                "complete_task"
                    | "ask_user"
                    | "read_memory"
                    | "write_memory"
                    | "list_memories"
                    | RUN_WORKFLOW_AGENT_TOOL_NAME
                    | CAST_VOTE_TOOL_NAME
            ) || (self.subagents.is_some()
                && crate::subagents::SUBAGENT_TOOL_NAMES.contains(&tool_name.as_str()))
                || (matches!(
                    tool_name.as_str(),
                    SEND_MESSAGE_TOOL_NAME | LIST_RECIPIENTS_TOOL_NAME
                ) && !messaging_agents.is_empty())
                || (tool_name == WAIT_FOR_MESSAGE_TOOL_NAME && !receiving_agents.is_empty())
            {
                return Err(WorkflowError::BuilderInvalid(format!(
                    "tool name '{tool_name}' is reserved"
                )));
            }
            if !global_tool_names.insert(tool_name.clone()) {
                return Err(WorkflowError::BuilderInvalid(format!(
                    "duplicate global tool name '{tool_name}'"
                )));
            }
        }

        for (agent_name, tools) in &self.agent_tools {
            let mut names = global_tool_names.clone();
            for tool in tools {
                let tool_name = tool.name();
                if matches!(
                    tool_name.as_str(),
                    SEND_MESSAGE_TOOL_NAME | LIST_RECIPIENTS_TOOL_NAME
                ) && messaging_agents.contains(agent_name)
                {
                    return Err(WorkflowError::BuilderInvalid(format!(
                        "tool name '{tool_name}' is reserved for agent '{agent_name}', which messaging permits to send"
                    )));
                }
                if tool_name == WAIT_FOR_MESSAGE_TOOL_NAME && receiving_agents.contains(agent_name)
                {
                    return Err(WorkflowError::BuilderInvalid(format!(
                        "tool name '{tool_name}' is reserved for agent '{agent_name}', which messaging permits to receive"
                    )));
                }
                if !names.insert(tool_name.clone()) {
                    return Err(WorkflowError::BuilderInvalid(format!(
                        "duplicate tool name '{tool_name}' for agent '{agent_name}'"
                    )));
                }
            }
        }

        let mut resume_state = match &self.resume_from {
            Some(path) => {
                let json = std::fs::read_to_string(path)?;
                let images = crate::persistence::images::ImageFiles::in_run_dir(
                    path.parent().unwrap_or(std::path::Path::new(".")),
                );
                let state: crate::persistence::state::WorkflowState =
                    images.with(|| serde_json::from_str(&json))?;
                if state.workflow_name != name {
                    return Err(WorkflowError::BuilderInvalid(format!(
                        "checkpoint is for workflow '{}', not '{}'",
                        state.workflow_name, name
                    )));
                }
                Some(state)
            }
            None => None,
        };
        // The checkpoint's results, their tasks read from the task files it
        // refers to (in the checkpoint's directory).
        let resumed_results = match (&resume_state, &self.resume_from) {
            (Some(state), Some(path)) => {
                let run_dir = path.parent().unwrap_or(std::path::Path::new("."));
                state.agent_results_in(run_dir)?
            }
            _ => Vec::new(),
        };
        // A subagent's saved configuration is its agent's as the host's hook
        // changes it.
        let restored_subagents = resume_state
            .as_mut()
            .and_then(|state| state.subagents.take());
        let mut prepared = HashMap::new();
        if let (Some(snapshot), Some(hook)) = (
            &restored_subagents,
            self.subagents
                .as_ref()
                .and_then(|config| config.hook.as_ref()),
        ) {
            for record in &snapshot.runs {
                let Some(mut config) = self
                    .agents
                    .iter()
                    .find(|(agent, _)| *agent == record.agent)
                    .map(|(_, config)| config.clone())
                else {
                    continue;
                };
                let request = crate::subagents::StartRequest {
                    workflow_run_id: resume_state
                        .as_ref()
                        .map_or_else(uuid::Uuid::nil, |state| state.workflow_run_id),
                    run_id: record.run_id,
                    handle: record.handle.clone(),
                    agent: record.agent.clone(),
                    caller_run_id: record.caller_run_id,
                    caller_agent: record.caller_agent.clone(),
                    task: record.task.clone(),
                    parameters: record.parameters.clone(),
                };
                if hook.prepare(&request, &mut config).is_ok() {
                    prepared.insert(record.run_id, config);
                }
            }
        }
        validate_resumed_agent_configs(
            &self.agents,
            &self.global_tools,
            &self.agent_tools,
            &resumed_results,
            &self
                .completion_verifiers
                .iter()
                .map(|verifier| verifier.verifier_agent.as_str())
                .collect(),
            &prepared,
            &self.keep_saved_configs,
        )?;
        if resume_state.is_some() && self.persistence_config.is_none() {
            return Err(WorkflowError::BuilderInvalid(
                "resume_from requires persistence configuration".to_string(),
            ));
        }

        let workflow_run_id = match &self.persistence_config {
            Some(config) => {
                let persisted = PersistenceManager::resolve_run_id(config)?;
                if let Some(state) = &resume_state
                    && state.workflow_run_id != uuid::Uuid::nil()
                    && state.workflow_run_id != persisted
                {
                    return Err(WorkflowError::BuilderInvalid(format!(
                        "checkpoint run {} does not match persistence run {}",
                        state.workflow_run_id, persisted
                    )));
                }
                persisted
            }
            None => uuid::Uuid::new_v4(),
        };
        let persistence = self
            .persistence_config
            .map(|config| PersistenceManager::new(config, workflow_run_id))
            .transpose()?;
        if let (Some(persistence), Some(state), Some(path)) =
            (&persistence, &resume_state, &self.resume_from)
        {
            // The tasks were loaded from these versions, which later
            // checkpoints refer to when they are in this run directory.
            let run_dir = path.parent().unwrap_or(std::path::Path::new("."));
            let same_dir = |a: &std::path::Path, b: &std::path::Path| {
                a.canonicalize()
                    .ok()
                    .is_some_and(|a| Some(a) == b.canonicalize().ok())
            };
            if same_dir(run_dir, &persistence.config().checkpoint_dir) {
                persistence.mark_tasks_saved(
                    state
                        .agent_runs
                        .iter()
                        .map(|run| (run.agent_run_id, run.task_file.clone())),
                );
            } else {
                // The next checkpoint writes every task into this other run
                // directory, so a task that can't be read fails the resume.
                for result in &resumed_results {
                    result.task()?;
                }
            }
        }
        let durable_store = persistence.as_ref().map(PersistenceManager::durable_store);
        let control_folder = match &persistence {
            Some(persistence) if self.control_folder => {
                let folder = crate::notes::control::folder(&persistence.config().checkpoint_dir);
                std::fs::create_dir_all(&folder)?;
                Some(folder)
            }
            _ => None,
        };

        // The limits are the builder's, or the checkpoint's where it recorded
        // a higher one (see `resume_from`).
        let recorded_limits = resume_state
            .as_ref()
            .and_then(|state| state.budget_limits.clone());
        let budget_limit = match &recorded_limits {
            Some(recorded) => resumed_limit(self.budget_limit, recorded.limit),
            None => self.budget_limit,
        };
        let mut agent_budgets = self.agent_budgets.clone();
        if let Some(recorded) = &recorded_limits {
            for (agent, limit) in &mut agent_budgets {
                if let Some(recorded) = recorded.agent_limits.get(agent) {
                    *limit = limit.max(*recorded);
                }
            }
        }
        let budget = if let Some(state) = &mut resume_state {
            let budget = BudgetManager::from_ledger(
                budget_limit,
                self.budget_warning,
                std::mem::take(&mut state.cost_ledger),
            );
            // A run that was running may have reported usage the ledger
            // didn't record yet.
            for record in &state.agent_runs {
                let Some(charged) = record.usage_charged else {
                    continue;
                };
                if let Some(result) = resumed_results
                    .iter()
                    .find(|result| result.agent_run_id == record.agent_run_id)
                {
                    for usage in result.task()?.usage_history.iter().skip(charged) {
                        budget.add_agent_cost(&record.agent_name, usage);
                    }
                }
            }
            budget
        } else {
            BudgetManager::new(budget_limit, self.budget_warning)
        };
        let budget =
            budget.with_exceeded_policy(self.budget_exceeded_policy, self.wait_for_budget_raise);
        for (agent, limit) in agent_budgets {
            budget.set_agent_limit(agent, limit);
        }
        let recorded_plan = resume_state
            .as_ref()
            .and_then(|state| state.plan_budget.clone());
        let mut plan_budget = self.plan_budget;
        if let Some(recorded) = &recorded_plan {
            for (plan, window) in crate::budget::PlanBudget::slots() {
                plan_budget.set(
                    plan,
                    window,
                    resumed_limit(
                        plan_budget.own(plan, window),
                        recorded.limits.own(plan, window),
                    ),
                );
            }
        }
        budget.set_plan_limits(plan_budget);
        if let Some(recorded) = recorded_plan {
            budget.restore_plan_usage(recorded);
        }
        // On resume the configuration decides access, limits and write
        // modes, and the checkpoint supplies content and history by tier name.
        let memory = match &resume_state {
            Some(state) => self.memory_config.unwrap_or_default().restore(
                state.memory_snapshot.clone(),
                &self.memory_renames,
                &self.dropped_memory_tiers,
            )?,
            None => self.memory_config.unwrap_or_default().build(),
        };
        let messages = if let Some(state) = &resume_state {
            let mut queues = state.message_queues.clone();
            crate::messaging::release_unheld(&mut queues, &resumed_results);
            MessageBus::from_snapshot(agent_names.iter().cloned(), queues)
        } else {
            MessageBus::new(agent_names.iter().cloned())
        };
        let resource_tracker = self.freshness_config.map(|config| {
            if let Some(snapshot) = resume_state
                .as_ref()
                .and_then(|state| state.freshness_snapshot.clone())
            {
                ResourceTracker::from_snapshot(workspace.clone(), config, snapshot)
            } else {
                ResourceTracker::new(workspace.clone(), config)
            }
        });

        let mut hook_registry = HookRegistry::new();
        for (point, callback) in self.hooks {
            hook_registry.register(point, callback);
        }

        let (event_tx, _) = tokio::sync::broadcast::channel(8_192);
        let context = Arc::new(SharedContext {
            workflow_run_id,
            workflow_name: name.clone(),
            workflow_metadata: self.metadata.clone(),
            workspace: workspace.clone(),
            budget,
            durable_store,
            memory,
            messages,
            messaging: self.messaging,
            wait_timeouts: self.wait_timeouts,
            resource_tracker,
            hooks: Arc::new(hook_registry),
            agent_configs: self.agents.iter().cloned().collect(),
            agent_skills: parking_lot::RwLock::new(HashMap::new()),
            run_llm_configs: parking_lot::RwLock::new(HashMap::new()),
            reports_in_flight: parking_lot::Mutex::new(HashMap::new()),
            global_tools: self.global_tools,
            agent_tools: self.agent_tools,
            resume_only_tools: self.resume_only_tools,
            global_interceptors: self.global_interceptors,
            agent_interceptors: self.agent_interceptors,
            handover_thresholds: self.handover_thresholds,
            tool_image_sink: self.tool_image_sink,
            #[cfg(any(unix, windows))]
            background_jobs: self.background_jobs,
            interception_failure_policy: self.interception_failure_policy.unwrap_or_default(),
            completion_verifiers: self.completion_verifiers,
            verification_attempts: parking_lot::Mutex::new(HashMap::new()),
            verification_baselines: parking_lot::Mutex::new(HashMap::new()),
            verification_failures: parking_lot::Mutex::new(HashMap::new()),
            verifier_failures: parking_lot::Mutex::new(HashMap::new()),
            verification_records: parking_lot::RwLock::new(
                resume_state
                    .as_ref()
                    .map(|state| state.verification_records.clone())
                    .unwrap_or_default(),
            ),
            distillation_configs: self.distillation_configs,
            distillation_records: parking_lot::RwLock::new(
                resume_state
                    .as_ref()
                    .map(|state| state.distillation_records.clone())
                    .unwrap_or_default(),
            ),
            workflow_services: std::sync::OnceLock::new(),
            paused: std::sync::atomic::AtomicBool::new(false),
            resume_notify: tokio::sync::Notify::new(),
            run_control: Arc::new(RunControl::new(self.cancel_grace_period)),
            persistence: persistence.clone(),
            control_stops: crate::notes::control::StopReader::new(control_folder.clone()),
            registry: {
                let registry = match &resume_state {
                    Some(state) => {
                        AgentRegistry::restore(state.agent_registry.clone(), &resumed_results)
                    }
                    None => AgentRegistry::default(),
                };
                // A subagent whose workspace was removed never runs again.
                for record in restored_subagents
                    .iter()
                    .flat_map(|snapshot| &snapshot.runs)
                {
                    if record.state == crate::subagents::SubagentState::Closed {
                        let _ = registry.close(record.run_id);
                    }
                }
                registry
            },
            notes: crate::notes::NoteBoard::new(
                resume_state.as_ref().and_then(|state| state.notes.clone()),
                self.notes_by_name_only,
                control_folder,
                persistence.clone(),
            )
            .with_reply_hints(self.notes_reply_hints),
            subagents: crate::subagents::Board::new(
                self.subagents,
                restored_subagents,
                &resumed_results,
                workflow_run_id,
                persistence.clone(),
            ),
            user_input_handler: self.user_input_handler,
            approval_policy: self.approval_policy,
            error_recovery_policy: self.error_recovery_policy,
            recovery_waits: self.recovery_waits,
            parallel: self.parallel,
            approval_reasons: parking_lot::Mutex::new(HashMap::new()),
            approval_warnings: parking_lot::Mutex::new(HashSet::new()),
            ballots: self
                .voters
                .is_some()
                .then(|| Arc::new(BallotStore::default())),
            voters: self.voters.clone().unwrap_or_default(),
            event_tx,
            event_hub: Default::default(),
            // Last because the registry and the subagents above read the results
            // first, and then they move in instead of being copied.
            agent_results: parking_lot::RwLock::new(resumed_results),
        });

        if let Some(services_config) = self.services_config {
            let services = WorkflowServices::new(
                Arc::downgrade(&context),
                llm_client.clone(),
                persistence.clone().map(Arc::new),
                services_config,
            );
            context.workflow_services.set(services).map_err(|_| {
                WorkflowError::BuilderInvalid("workflow services initialized twice".to_string())
            })?;
        }
        // The agents' monitors can last while their workers run.
        #[cfg(any(unix, windows))]
        let worker_runs = match &context.background_jobs {
            Some(jobs) if context.subagents.config().is_some() => {
                let runs = Arc::new(crate::subagents::WorkerRuns::of(&context));
                let weak: std::sync::Weak<crate::subagents::WorkerRuns> = Arc::downgrade(&runs);
                jobs.add_worker_liveness(weak);
                Some(runs)
            }
            _ => None,
        };

        let engine = WorkflowEngine::new(llm_client, persistence);
        fire_hooks_on_context(&context, HookPoint::PreWorkflow, |_| {})?;

        Ok(Workflow {
            config: WorkflowConfig {
                name,
                workspace,
                metadata: self.metadata,
            },
            engine,
            context,
            #[cfg(any(unix, windows))]
            _worker_runs: worker_runs,
        })
    }
}

impl Default for WorkflowBuilder {
    fn default() -> Self {
        Self::new()
    }
}

/// A limit on resume, the builder's (`configured`) unless the checkpoint
/// recorded a higher one. None when the builder sets none.
fn resumed_limit(configured: Option<f64>, recorded: Option<f64>) -> Option<f64> {
    match (configured, recorded) {
        (Some(configured), Some(recorded)) => Some(configured.max(recorded)),
        (configured, _) => configured,
    }
}

/// The workspace as an absolute path with `.` and `..` resolved lexically
/// (symbolic links are kept), so paths the agents and freshness tracking
/// derive from it compare equal. `std::fs::canonicalize` is not used because on
/// Windows it returns a verbatim `\\?\` path, which other tools and
/// comparisons treat as a different path. The directory must exist.
fn normalize_workspace(workspace: &std::path::Path) -> Result<PathBuf, WorkflowError> {
    let absolute = std::path::absolute(workspace).map_err(|error| {
        WorkflowError::BuilderInvalid(format!(
            "workspace '{}' can't be made absolute: {error}",
            workspace.display()
        ))
    })?;
    let normalized = arko_agents::utils::normalize_path(&absolute);
    if !normalized.is_dir() {
        return Err(WorkflowError::BuilderInvalid(format!(
            "workspace '{}' does not exist or is not a directory",
            workspace.display()
        )));
    }
    Ok(normalized)
}

/// A task that can be resumed (or restarted after a stop cancelled it) must
/// keep the settings that define the agent's behavior. The task stores the prepared configuration, so compare it with
/// the builder's user configuration after removing workflow-owned additions.
/// Model registry snapshots are deliberately ignored. The provider and model
/// id remain authoritative, while the registry may gain metadata between
/// checkpoints. An interrupted run no one can reach, because recovering the
/// run that started it supersedes it ([`superseded_on_recovery`]), is not
/// checked, since it never runs again.
fn validate_resumed_agent_configs(
    agents: &[(String, AgentConfig)],
    global_tools: &[Arc<dyn arko_agents::tool::Tool>],
    agent_tools: &HashMap<String, Vec<Arc<dyn arko_agents::tool::Tool>>>,
    resumed_results: &[AgentResult],
    verifier_agents: &HashSet<&str>,
    prepared: &HashMap<uuid::Uuid, AgentConfig>,
    keep_saved: &std::collections::BTreeSet<String>,
) -> Result<(), WorkflowError> {
    let by_id = resumed_results
        .iter()
        .map(|result| (result.agent_run_id, result))
        .collect::<HashMap<_, _>>();
    let configured = agents
        .iter()
        .map(|(name, config)| (name, config))
        .collect::<HashMap<_, _>>();
    let mut workflow_tools = [
        crate::memory::tools::READ_MEMORY_TOOL_NAME,
        crate::memory::tools::WRITE_MEMORY_TOOL_NAME,
        crate::memory::tools::LIST_MEMORIES_TOOL_NAME,
        SEND_MESSAGE_TOOL_NAME,
        LIST_RECIPIENTS_TOOL_NAME,
        WAIT_FOR_MESSAGE_TOOL_NAME,
        RUN_WORKFLOW_AGENT_TOOL_NAME,
        CAST_VOTE_TOOL_NAME,
        arko_agents::LOAD_SKILL_TOOL_NAME,
    ]
    .into_iter()
    .chain(crate::subagents::SUBAGENT_TOOL_NAMES.iter().copied())
    .map(str::to_string)
    .collect::<HashSet<_>>();
    // The tools the workflow adds itself, before the host's.
    let provided = workflow_tools.clone();
    workflow_tools.extend(global_tools.iter().map(|tool| tool.name()));
    workflow_tools.extend(agent_tools.values().flatten().map(|tool| tool.name()));

    for result in resumed_results {
        // Runs that can be continued, and runs a stop cancelled (restarted
        // after the resume, see `Workflow::stopped_runs`). Runs cancelled
        // otherwise, reopened only on request, keep the configuration saved
        // in their task.
        let continued = matches!(
            result.status,
            AgentRunStatus::Completed
                | AgentRunStatus::WaitingForInput
                | AgentRunStatus::Paused
                | AgentRunStatus::Interrupted
        );
        let stopped = result.status == AgentRunStatus::Cancelled
            && result.stopped_by.is_some()
            && !engine::is_superseded(result);
        // A run the host reconfigured keeps the configuration it gave it.
        if (!continued && !stopped) || result.info().reconfigured {
            continue;
        }
        let Some(current) = prepared
            .get(&result.agent_run_id)
            .or_else(|| configured.get(&result.agent_name).copied())
        else {
            continue;
        };
        if result.status == AgentRunStatus::Interrupted
            && superseded_on_recovery(result, &by_id, verifier_agents, 0)
        {
            continue;
        }
        if keep_saved.contains(&result.agent_name) {
            // Its own configuration drives it, so only its tools must be here.
            let saved = &result.info().agent_config;
            // A Claude Code agent's names of Claude Code's own tools are the
            // CLI's.
            let claude_code = saved.llm_config.model.provider == arko_ai::Provider::ClaudeCode;
            let built_in = arko_agents::ToolRegistry::new();
            let registered = |name: &String| {
                global_tools
                    .iter()
                    .chain(agent_tools.get(&result.agent_name).into_iter().flatten())
                    .any(|tool| tool.name() == *name)
            };
            let tools = &saved.tool_config;
            let missing = tools
                .available_tool_names
                .iter()
                .chain(&tools.nested_only_tool_names)
                .find(|name| {
                    !provided.contains(*name)
                        && built_in.get(name).is_none()
                        && !registered(name)
                        && !(claude_code
                            && arko_agents::claude_code::BUILT_IN_TOOLS.contains(&name.as_str()))
                });
            if let Some(missing) = missing {
                return Err(WorkflowError::BuilderInvalid(format!(
                    "agent '{}' run {} offers tool '{missing}', which isn't registered. Register it to resume the run",
                    result.agent_name, result.agent_run_id
                )));
            }
            continue;
        }
        let current = normalized_resume_agent_config(current, &workflow_tools)?;
        let saved = normalized_resume_agent_config(&result.info().agent_config, &workflow_tools)?;
        if current != saved {
            let mut changed = Vec::new();
            changed_fields(&saved, &current, "", &mut changed);
            return Err(WorkflowError::BuilderInvalid(format!(
                "agent '{}' configuration changed since its checkpoint ({} changed). Use the original configuration to resume it or register the changed configuration under another agent name",
                result.agent_name,
                describe_changed_fields(&changed)
            )));
        }
    }
    Ok(())
}

/// Checks whether recovering the parent supersedes interrupted run `result`
/// instead of rerunning it (see `WorkflowEngine::recover_at`). An interrupted
/// parent supersedes a child if it still has the call open but won't resume
/// it. Examples include a completion verifier's review and a call answered by
/// the host.
///
/// A child the parent would resume is superseded only if the parent is too.
/// An orphan (the parent ended or answered the call) isn't superseded.
fn superseded_on_recovery(
    result: &AgentResult,
    by_id: &HashMap<uuid::Uuid, &AgentResult>,
    verifier_agents: &HashSet<&str>,
    depth: usize,
) -> bool {
    let Some(link) = result.info().parent else {
        return false;
    };
    let Some(parent) = by_id.get(&link.task_id) else {
        return false;
    };
    if parent.status != AgentRunStatus::Interrupted {
        return false;
    }
    // Bounded, against a cycle of parent links in a damaged checkpoint.
    if depth < 64 && superseded_on_recovery(parent, by_id, verifier_agents, depth + 1) {
        return true;
    }
    let call = parent.task().ok().and_then(|task| {
        task.running_tool_calls
            .iter()
            .find(|call| call.tool_call_id == link.tool_call_id && call.output.is_none())
    });
    let resumed = call.is_some_and(|call| {
        call.tool_name == RUN_WORKFLOW_AGENT_TOOL_NAME && call.custom_output.is_none()
    });
    let settled = call.is_some() || verifier_agents.contains(result.agent_name.as_str());
    settled && !resumed
}

/// The paths of the fields that differ between two configurations as JSON
/// (`instructions`, `tool_config.available_tool_names`,
/// `llm_config.generation_config.max_tokens`), appended to `changed` in
/// key order. An object is compared field by field, anything else (an
/// array, a value) as a whole.
fn changed_fields(
    saved: &serde_json::Value,
    current: &serde_json::Value,
    path: &str,
    changed: &mut Vec<String>,
) {
    use serde_json::Value;
    match (saved, current) {
        (Value::Object(saved), Value::Object(current)) => {
            let keys: std::collections::BTreeSet<&String> =
                saved.keys().chain(current.keys()).collect();
            for key in keys {
                let field = if path.is_empty() {
                    key.clone()
                } else {
                    format!("{path}.{key}")
                };
                match (saved.get(key), current.get(key)) {
                    (Some(saved), Some(current)) => {
                        changed_fields(saved, current, &field, changed);
                    }
                    (saved, current) if saved != current => changed.push(field),
                    _ => {}
                }
            }
        }
        (saved, current) if saved != current => {
            changed.push(if path.is_empty() {
                "the configuration".to_string()
            } else {
                path.to_string()
            });
        }
        _ => {}
    }
}

/// The changed fields as one line, the first ten, then how many more.
fn describe_changed_fields(changed: &[String]) -> String {
    const SHOWN: usize = 10;
    let mut description = changed
        .iter()
        .take(SHOWN)
        .cloned()
        .collect::<Vec<_>>()
        .join(", ");
    if changed.len() > SHOWN {
        description.push_str(&format!(" and {} more", changed.len() - SHOWN));
    }
    description
}

/// A skills configuration with nothing in it, as JSON.
fn default_skills_config() -> serde_json::Map<String, serde_json::Value> {
    match serde_json::to_value(arko_agents::skill::SkillsConfig::default()) {
        Ok(serde_json::Value::Object(map)) => map,
        _ => serde_json::Map::new(),
    }
}

fn normalized_resume_agent_config(
    config: &AgentConfig,
    workflow_tools: &HashSet<String>,
) -> Result<serde_json::Value, WorkflowError> {
    let mut value = serde_json::to_value(config).map_err(|error| {
        WorkflowError::BuilderInvalid(format!(
            "could not compare agent configuration while resuming: {error}"
        ))
    })?;
    let object = value
        .as_object_mut()
        .expect("AgentConfig serializes as an object");
    if let Some(tool_config) = object
        .get_mut("tool_config")
        .and_then(|value| value.as_object_mut())
    {
        if let Some(names) = tool_config
            .get_mut("available_tool_names")
            .and_then(|value| value.as_array_mut())
        {
            names.retain(|name| {
                name.as_str()
                    .is_none_or(|name| !workflow_tools.contains(name))
            });
        }
        if let Some(overrides) = tool_config
            .get_mut("tool_specific_configs")
            .and_then(|value| value.as_object_mut())
        {
            overrides.retain(|name, _| !workflow_tools.contains(name));
        }
    }
    for key in ["llm_config", "refusal_fallback"] {
        if let Some(model_config) = object.get_mut(key).and_then(|value| value.as_object_mut()) {
            model_config.remove("model");
        }
    }
    // Embedded skills are program code, which a saved configuration doesn't
    // hold. A skills configuration with nothing else loads no skills, as
    // none does.
    if let Some(skills) = object
        .get_mut("skills_config")
        .and_then(|value| value.as_object_mut())
    {
        // Never written now, so this only guards a configuration saved
        // with the text by a version that wrote it.
        skills.remove("embedded");
        if *skills == default_skills_config() {
            object.remove("skills_config");
        }
    }
    Ok(value)
}

/// Logs a warning for each tool name the freshness mapping or a distiller
/// names that no agent is configured with, no workflow tool has, and no
/// built-in tool has. Only a warning, because MCP servers and skills add tools
/// whose names aren't known at build.
fn warn_unknown_tool_names(
    workflow: &str,
    agents: &[(String, AgentConfig)],
    global_tools: &[Arc<dyn arko_agents::tool::Tool>],
    agent_tools: &HashMap<String, Vec<Arc<dyn arko_agents::tool::Tool>>>,
    freshness: Option<&ContextFreshnessConfig>,
    distillers: &[DistillationConfig],
) {
    let mut known = arko_agents::ToolRegistry::new()
        .list_tool_names()
        .into_iter()
        .collect::<HashSet<_>>();
    known.extend(
        [
            crate::memory::tools::READ_MEMORY_TOOL_NAME,
            crate::memory::tools::WRITE_MEMORY_TOOL_NAME,
            crate::memory::tools::LIST_MEMORIES_TOOL_NAME,
            SEND_MESSAGE_TOOL_NAME,
            LIST_RECIPIENTS_TOOL_NAME,
            WAIT_FOR_MESSAGE_TOOL_NAME,
            RUN_WORKFLOW_AGENT_TOOL_NAME,
            CAST_VOTE_TOOL_NAME,
            arko_agents::LOAD_SKILL_TOOL_NAME,
        ]
        .map(str::to_string),
    );
    known.extend(
        crate::subagents::SUBAGENT_TOOL_NAMES
            .iter()
            .map(|name| name.to_string()),
    );
    known.extend(agents.iter().flat_map(|(_, config)| {
        let tools = &config.tool_config;
        tools
            .available_tool_names
            .iter()
            .chain(&tools.nested_only_tool_names)
            .cloned()
    }));
    // Claude Code's built-in tools, which the default freshness mapping
    // names for agents that run in Claude Code.
    known.extend(
        arko_agents::claude_code::BUILT_IN_TOOLS
            .iter()
            .map(|tool| tool.to_string()),
    );
    known.extend(global_tools.iter().map(|tool| tool.name()));
    known.extend(agent_tools.values().flatten().map(|tool| tool.name()));
    let mut named = Vec::new();
    if let Some(freshness) = freshness {
        named.extend(
            freshness
                .tool_effects
                .keys()
                .map(|tool| ("the context freshness configuration".to_string(), tool)),
        );
    }
    for distiller in distillers {
        named.extend(
            distiller
                .target_tools
                .iter()
                .map(|tool| (format!("distiller '{}'", distiller.name), tool)),
        );
    }
    named.sort();
    for (source, tool) in named {
        if !known.contains(tool) {
            log::warn!(
                "Workflow '{workflow}': {source} names tool '{tool}', which no agent is configured with and no workflow or built-in tool has. Check the name (an MCP or skill tool can't be checked before it runs)."
            );
        }
    }
}

#[cfg(test)]
#[path = "messaging_tests.rs"]
mod messaging_tests;

#[cfg(test)]
#[path = "wait_tests.rs"]
mod wait_tests;

#[cfg(test)]
#[path = "policy_tests.rs"]
mod policy_tests;

#[cfg(test)]
#[path = "build_tests.rs"]
mod build_tests;

#[cfg(test)]
#[path = "verification_tests.rs"]
mod verification_tests;

#[cfg(test)]
#[path = "persistence_tests.rs"]
mod persistence_tests;

#[cfg(test)]
#[path = "recovery_tests.rs"]
mod recovery_tests;

#[cfg(test)]
#[path = "budget_tests.rs"]
mod budget_tests;

#[cfg(test)]
#[path = "plan_budget_tests.rs"]
mod plan_budget_tests;

#[cfg(test)]
#[path = "stop_tests.rs"]
mod stop_tests;

#[cfg(test)]
#[path = "question_tests.rs"]
mod question_tests;

#[cfg(test)]
#[path = "run_stop_tests.rs"]
mod run_stop_tests;

#[cfg(test)]
#[path = "user_image_tests.rs"]
mod user_image_tests;

#[cfg(all(test, any(unix, windows)))]
#[path = "background_tests.rs"]
mod background_tests;

#[cfg(all(test, unix))]
#[path = "arrival_tests.rs"]
mod arrival_tests;

#[cfg(test)]
#[path = "reconfigure_tests.rs"]
mod reconfigure_tests;

#[cfg(test)]
#[path = "cut_back_tests.rs"]
mod cut_back_tests;

#[cfg(test)]
#[path = "reply_optional_tests.rs"]
mod reply_optional_tests;

#[cfg(test)]
#[path = "keep_warm_tests.rs"]
mod keep_warm_tests;

#[cfg(test)]
#[path = "report_tests.rs"]
mod report_tests;

#[cfg(test)]
mod event_stream_tests;
