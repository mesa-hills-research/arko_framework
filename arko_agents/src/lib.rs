//! Tool-using agents built on `arko_ai`.
//!
//! [`AgentConfig`] sets an agent's role, instructions, model, tools, and
//! approval and error policies. A [`Task`] holds the conversation and state
//! for one run. [`ToolRegistry`] provides the built-in and custom tools
//! available to agents.
//!
//! [`AgentRuntime`] runs a task and streams [`AgentEvent`]s. Send
//! [`UserCommand`]s to approve calls, answer questions, recover from errors,
//! update the context, or cancel or suspend the task.
//!
//! The crate's README has a first example, and `docs/arko_agents-guide.md` in the
//! repository covers tools, approvals, recovery, Claude Code models, and conversation
//! handover.

pub mod agent_config;
pub mod antigravity;
pub mod claude_code;
#[cfg(all(test, windows))]
mod console_probe;
pub mod error;
mod file_tree;
pub mod handover;
pub mod mcp;
pub mod parsing;
pub mod questions;
pub mod runtime;
pub mod skill;
pub mod snapshot;
pub mod stop;
pub mod task;
#[cfg(any(unix, windows))]
pub mod terminal;
#[cfg(test)]
mod test_log;
pub mod tool;
pub mod utils;

pub use agent_config::{
    AgentConfig, AgentConfigBuilder, AgentLLMConfig, AgentToolConfig, BuiltInEnvironmentDetail,
    CacheMonitorConfig, DEFAULT_TOOL_TIMEOUT_SECONDS, DeveloperDefinableEnvironmentDetail,
    DynamicContentProvider, EnvironmentDetailPlacement, EnvironmentDetailsConfig,
    ErrorRecoveryConfig, FileTreeMode, LLMCapacityRetryConfig, LLMErrorPolicy,
    LLMRateLimitRetryConfig, LLMRetryConfig, MonitoringConfig, PerToolConfigOverride,
    PlanUsageAction, PlanUsageThreshold, ReminderInjectionFrequency, ToolCallingMode,
    ToolErrorPolicy, ToolResultLimits, UsageLimitPolicy, UserReminder,
};
pub use antigravity::{AntigravitySession, AntigravitySettings};
pub use claude_code::{ClaudeCodeSettings, ClaudeCodeTools};
pub use error::ArkoAgentsError;
pub use handover::{
    HandoverConfig, HandoverHook, HandoverRecord, HandoverRequest, HandoverSeed, HandoverThreshold,
};
pub use mcp::{
    McpAccess, McpBridgeTool, McpChanges, McpConfig, McpHub, McpManager, McpServerConfig,
    kill_mcp_servers,
};
pub use parsing::{
    ParsedToolCall, RawParserEvent, ToolAssemblyError, ToolCallGroup, ToolCallParser,
    ToolParsingConfig, assemble_tool_calls, strip_output_based_only_blocks,
};
pub use runtime::{
    AgentRuntime, CacheRefresh, ContextImage, DEFAULT_BYTES_PER_TOKEN, HostDecisions, TurnContext,
    TurnContextSource, calibrated_bytes_per_token,
    command::{ToolApprovalDecision, UserCommand},
    event::{AgentEvent, NESTED_OUTPUT_BYTES, NestedCallOutcome, ShortenReason},
};
pub use skill::{
    AutoLoadedSkillContent, EmbeddedSkill, InvalidSkillPolicy, LOAD_SKILL_TOOL_NAME, LoadSkillTool,
    SkillManager, SkillPromptContext, SkillSource, SkillSummary, SkillsConfig,
};
pub use snapshot::TaskSnapshotSink;
pub use stop::{
    ChildStop, STOP_FILE_ENV, StopAwareCommand, StopAwareOutput, StopSignal, StopSource,
    kill_stop_aware_commands,
};
#[cfg(any(unix, windows))]
pub use terminal::kill_terminal_jobs;
#[cfg(not(any(unix, windows)))]
pub fn kill_terminal_jobs() {}
pub use task::{
    ApprovalReason, ContextRecord, DeferredToolError, ErrorRecoveryCause, Holding, LatestRequest,
    PendingContext, PendingKind, PendingToolCallInfo, PlanUsageWindowMark, RecordedPart,
    RefusalResolution, RefusedInput, RefusedMessage, RefusedToolResult, RequestRecord,
    RunningToolCall, Task, TaskParent, TaskState, UnidentifiedContext, UserTurn, UserTurnKind,
};
pub use tool::{
    ContextSignal, ContextSource, ImageRoom, InterceptedResult, InterceptionFailurePolicy,
    InterceptorConfig, MoveSignal, MoveSource, NestedCalls, NestedOutcome, NestedRecord,
    NestedState, PromptCacheWindow, TaskContext, Tool, ToolBackground, ToolCallContext,
    ToolDefinition, ToolError, ToolExecutionContext, ToolExecutionDecision,
    ToolExecutionMiddleware, ToolExecutionOutcome, ToolImage, ToolImageSink, ToolOutput,
    ToolParameterDefinition, ToolParameterType, ToolRecovery, ToolRegistry, ToolResultInterceptor,
    ToolTypeDetails, builtins,
};

pub use arko_ai::ModelCallUsage;
