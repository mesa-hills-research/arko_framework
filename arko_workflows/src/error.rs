use thiserror::Error;

/// Errors that can occur during workflow construction or execution.
#[derive(Error, Debug)]
pub enum WorkflowError {
    /// The agent's error, which reads as it is.
    #[error(transparent)]
    Agent(#[from] arko_agents::ArkoAgentsError),

    /// The model client's error, which reads as it is.
    #[error(transparent)]
    Llm(#[from] arko_ai::Error),

    #[error("Builder is missing required field '{field}'")]
    BuilderMissing { field: String },

    #[error("Builder validation error: {0}")]
    BuilderInvalid(String),

    #[error("Agent '{0}' not found in workflow")]
    AgentNotFound(String),

    #[error("Agent '{agent}' was interrupted: {reason}")]
    AgentInterrupted { agent: String, reason: String },

    /// The agent's task was cancelled while the workflow run was not (for
    /// example by a custom tool or middleware).
    #[error("Agent '{agent}' was cancelled: {reason}")]
    AgentCancelled { agent: String, reason: String },

    /// The host stopped the run alone
    /// ([`Workflow::stop_run`](crate::Workflow::stop_run)), and it was
    /// cancelled because its wrap-up's time was up, or the stop had none. Its
    /// result ([`Workflow::agent_result`](crate::Workflow::agent_result)`(task_id)`)
    /// is `Cancelled`, with `stopped_by` set. This isn't a failure, so the rest of
    /// the workflow runs on.
    #[error("Agent '{agent}' was stopped: {reason}")]
    AgentStopped {
        agent: String,
        task_id: uuid::Uuid,
        reason: String,
    },

    /// The agent asked the user a question and no user input handler is
    /// set. It is suspended, recorded with status `WaitingForInput`. Answer
    /// with `Workflow::continue_agent`. A pause, not a failure.
    #[error("Agent '{agent}' requires user input: {questions}")]
    UserInputRequired {
        agent: String,
        task_id: uuid::Uuid,
        questions: String,
    },

    /// The agent paused for a decision the workflow's approval or error
    /// recovery policy leaves to the caller. It is suspended, recorded with
    /// status `Paused`. Continue it with `Workflow::resume_agent`. A pause,
    /// not a failure.
    #[error("Agent '{agent}' paused, {pause}")]
    AgentPaused {
        agent: String,
        task_id: uuid::Uuid,
        pause: crate::policy::AgentPause,
    },

    /// A completion verifier couldn't review the agent's completion (its run
    /// failed, or its verdict stayed unusable) more times than its
    /// `max_review_retries` allow. The completion was neither accepted nor
    /// rejected. The agent's task is paused (status `Paused`, an
    /// error-recovery pause with the cause `Middleware`). Continue it with
    /// [`Workflow::continue_agent`](crate::Workflow::continue_agent) on
    /// [`Workflow::agent_result`](crate::Workflow::agent_result)`(task_id)`, where
    /// the prompt is its next message, and its next `complete_task` is
    /// reviewed again. [`Workflow::resume_agent`](crate::Workflow::resume_agent)
    /// can also continue or fail it.
    #[error("Completion verifier '{verifier}' could not review agent '{agent}': {reason}")]
    VerifierFailed {
        verifier: String,
        agent: String,
        task_id: uuid::Uuid,
        reason: String,
    },

    #[error("Memory tier '{0}' not found")]
    MemoryTierNotFound(String),

    #[error("Memory access denied because agent '{agent}' cannot {action} tier '{tier}'")]
    MemoryAccessDenied {
        agent: String,
        tier: String,
        action: String,
    },

    #[error("Budget exceeded after spending ${spent:.6}, with a limit of ${limit:.6}")]
    BudgetExceeded { spent: f64, limit: f64 },

    #[error(
        "Agent '{agent}' exceeded its budget after spending ${spent:.6}, with a limit of ${limit:.6}"
    )]
    AgentBudgetExceeded {
        agent: String,
        spent: f64,
        limit: f64,
    },

    /// Under `BudgetExceededPolicy::Cancel`, the plan budget is exceeded
    /// (`plan` is `ChatGPT` or `Claude Code`, `None` for tracking without a
    /// plan, and `window` is `five-hour` or `seven-day`, points of the window).
    #[error(
        "Plan budget exceeded: {}{window} window used {used:.1} of {limit} points",
        plan.as_ref().map_or(String::new(), |plan| format!("{plan} "))
    )]
    PlanBudgetExceeded {
        plan: Option<String>,
        window: String,
        used: f64,
        limit: f64,
    },

    #[error("Invalid cost amount {0}. Costs must be finite and non-negative")]
    InvalidCost(f64),

    /// A hook returned `HookResult::Abort`. The run is stopped.
    #[error("Workflow aborted by hook at {hook_point}: {reason}")]
    AbortedByHook { hook_point: String, reason: String },

    #[error("Persistence error: {0}")]
    Persistence(String),

    #[error("Durable steps require workflow persistence to be configured")]
    DurableUnavailable,

    #[error("Durable step definition changed for '{step}': {details}")]
    DurableDefinitionMismatch { step: String, details: String },

    #[error("Durable step '{step}' is in doubt (operation id: {operation_id})")]
    DurableInDoubt { step: String, operation_id: String },

    #[error(
        "Memory tier '{tier}' would grow to {attempted} bytes, exceeding its {limit}-byte limit"
    )]
    MemoryLimitExceeded {
        tier: String,
        attempted: usize,
        limit: usize,
    },

    #[error("Durable step '{step}' permanently failed: {reason}")]
    DurablePermanentlyFailed { step: String, reason: String },

    #[error("Durable step '{step}' exhausted its retry limit")]
    DurableAttemptsExhausted { step: String },

    /// A `WorkflowCancelHandle` cancelled the run.
    #[error("Workflow cancelled")]
    Cancelled,

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("Channel error: {0}")]
    Channel(String),

    #[error("Tool error: {0}")]
    Tool(#[from] arko_agents::ToolError),

    #[error("Deliberation error: {0}")]
    Deliberation(String),
}
