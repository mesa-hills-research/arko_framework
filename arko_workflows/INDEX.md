# Arko Workflows API index

This index covers the Rust and optional Python APIs for `arko_workflows` 0.13. It describes the tools a workflow gives its agents, configuration defaults, result contracts, and execution behavior. You control the workflow in Rust or Python.

Signatures include the receiver but omit the implementation. Builder setters consume and return `Self` unless shown otherwise. The index lists derived standard traits only when they matter to callers. Unqualified names use these imports:

| Module | Types |
| --- | --- |
| `std::sync` | `Arc`, `Weak`, `OnceLock` |
| `std::collections` | `HashMap`, `HashSet` |
| `std::path` | `Path`, `PathBuf` |
| `uuid` | `Uuid` |
| `serde_json` | `Value` |
| `parking_lot` | `Mutex`, `RwLock` |
| `arko_agents` | `AgentConfig`, `Task`, `Tool`, `ToolError`, `ToolResultInterceptor`, `InterceptionFailurePolicy` |
| `arko_ai` | `LLMClient`, `Model`, `UsageInfo` |

- [Imports and feature map](#imports-and-feature-map)
- [Workflow construction](#workflow-construction)
- [Workflow execution and lifecycle](#workflow-execution-and-lifecycle)
- [Result and event types](#result-and-event-types)
- [Hooks and human input](#hooks-and-human-input)
- [Workflow services and custom tools](#workflow-services-and-custom-tools)
- [Background subagents](#background-subagents)
- [Shared context](#shared-context)
- [Memory](#memory)
- [Messaging](#messaging)
- [Operator notes](#operator-notes)
- [Context freshness](#context-freshness)
- [Completion verification](#completion-verification)
- [Tool-result distillation](#tool-result-distillation)
- [Budget and cost accounting](#budget-and-cost-accounting)
- [Durable steps](#durable-steps)
- [Persistence and checkpoint state](#persistence-and-checkpoint-state)
- [Structured voting](#structured-voting)
- [Python bindings](#python-bindings)
- [Workflow errors](#workflow-errors)
- [Minimal composition and examples](#minimal-composition-and-examples)

## Imports and feature map

Defined in [Cargo.toml](Cargo.toml), [crate exports](src/lib.rs).

No Cargo features are enabled by default. The `python` feature enables the PyO3 bindings and their Tokio bridge. See [Python bindings](#python-bindings).

The crate root re-exports the following items:

| Module | Root exports |
| --- | --- |
| `workflow` | `Workflow`, `WorkflowBuilder`, `AgentHandle`, `RunOptions`, `ContinueOptions` |
| `error` | `WorkflowError` |
| `workflow::cancel` | `WorkflowCancelHandle`, `CancelCause`, `Cancellation`, `RunStopping` |
| `workflow::config` | `SupportedPlatform`, `WorkflowDependency`, `WorkflowMetadata` |
| `workflow::event_stream` | `EventReceiver` |
| `workflow::result` | `AgentResult`, `AgentRunStatus`, `TaskInfo`, `WorkflowEvent`, `WorkflowResult` |
| `workflow::stop` | `StopKind`, `StopRequest`, `WrapUp`, `StopRecord`, `StoppedRun`, `RunStopIntent`, `Restart`, `stop_on_signals` |

`use arko_workflows::prelude::*;` re-exports the groups below. Other public types are reached through their module paths.

| Module | Prelude exports |
| --- | --- |
| `workflow`, `workflow::cancel`, `workflow::config`, `workflow::event_stream`, `workflow::result`, `workflow::stop`, `error` | All root re-exports above **except `AgentHandle`** |
| `budget` | `AddCostResult`, `BudgetExceededPolicy`, `BudgetManager`, `CostEntry`, `CostLedger`, `CostSource`, `CostTotals`, `PlanBudget`, `PlanLimits`, `PlanUsageSpent`, `PlanWindow` |
| `distillation` | `DistillationConfig`, `DistillationRecord` |
| `durable` | `DurableRetryPolicy`, `DurableStepContext`, `DurableStepSpec`, `DurableStepStatus`, `InDoubtContext`, `InDoubtResolution`, `ResolveInDoubt` |
| `freshness` | `ActorId`, `ContextFreshnessConfig`, `FreshnessConflict`, `ResourceId`, `ResourceTracker`, `ToolResourceEffect` |
| `hooks` | `HookCallback`, `HookPoint`, `HookResult` |
| `memory` | `AccessScope`, `MemoryConfig`, `MemoryEntry`, `MemoryTier`, `MemoryWrite`, `WriteMode` |
| `messaging`, `messaging::registry`, `messaging::wait` | `AgentMessage`, `MessageAttachment`, `MessagingPolicy`, `AgentStatus`, `WaitReason`, `WaitForMessageTimeout` |
| `notes` | `Note`, `NoteAudience`, `NoteImage`, `NoteKind`, `NoteSource`, `NotesHandle`, `PostedNote` |
| `persistence` | `CheckpointRetention`, `EventLog`, `PersistenceConfig` |
| `policy` | `AgentPause`, `AgentResume`, `ApprovalPolicy`, `ErrorRecoveryPolicy`, `ToolApprovalHandler`, `ToolApprovalOutcome`, `ToolApprovalRequest` |
| `services` | `WorkflowServices`, `WorkflowServicesConfig` |
| `subagents` | `GitWorktreeProvider`, `IsolatedWorkspace`, `MailItem`, `MailKind`, `MailSender`, `StartCall`, `StartOutcome`, `StartRequest`, `SubagentEvent`, `SubagentEventKind`, `SubagentHook`, `SubagentRecord`, `SubagentState`, `SubagentsConfig`, `WorkspaceProvider`, `WorkspaceRequest` |
| `user_input` | `UserInputHandler`, `UserInputRequest` |
| `verification` | `CompletionVerifierConfig`, `RepairContextConfig`, `VERIFIER_OUTPUT_CONTRACT`, `VerificationDecision`, `VerificationKind`, `VerificationRecord` |
| `voting` | `BallotConfig`, `BallotResult`, `CastVote`, `TieBreak`, `VoteOption` |

The other public modules are `context`, `hooks::context`, `memory::tools`, `messaging::tools`, `messaging::wait`, `notes::control`, `persistence::state`, and `python` (with the `python` feature). `workflow::engine` is public but exports no items. Execution goes through `Workflow` and `AgentHandle`.

| Need | Entry point |
| --- | --- |
| Build and configure a workflow | `Workflow::builder()` / `WorkflowBuilder` |
| Sequential, parallel, or background agent execution | `run_agent`, `continue_agent`, `run_agents_parallel`, `spawn_agent` |
| Monitor progress or control the lifecycle | `subscribe_events`, `subscribe_events_lossless`, hooks, `pause`, `resume`, `finish` |
| Stop a run from any task or from a hook | `cancel_handle` / `WorkflowCancelHandle`, `HookResult::Abort` |
| Stop gracefully on Ctrl-C, `SIGTERM`, or a redeploy and restart stopped runs | `stop`, `StopRequest`, `stop_on_signals`, `stopped_runs`, `restart` ([Graceful stop](#graceful-stop)) |
| Retire an agent or switch models without stopping the rest of the workflow | `stop_run`, `stop_agent`, `RunStopIntent` ([Stopping one agent run](#stopping-one-agent-run)) |
| Share structured text and deliver messages | `MemoryConfig`, `MemoryStore`, `MessagingPolicy`, `MessageBus` |
| See which agents are running, waiting, or finished | `agent_status`, `AgentStatus` |
| Steer running agents without changing their configuration | `post_note`, `notes_handle`, `control_folder` ([Operator notes](#operator-notes)) |
| Track stale files, directories, memory, or custom resources | `ContextFreshnessConfig`, `ResourceTracker` |
| Gate completion and retain repair context | `CompletionVerifierConfig` |
| Condense selected tool outputs | `DistillationConfig`, custom tool result interceptors |
| Enforce and audit spending | Workflow and agent budgets, manual costs, `CostLedger` |
| Checkpoint, restore, or reconcile uncertain side effects | `PersistenceConfig`, durable steps |
| Continue agents that were running when the workflow crashed | `resume_from`, `interrupted_runs`, `recover_agent` ([Task journal and recovery](#task-journal-and-recovery)) |
| Let agents delegate or vote | `WorkflowServicesConfig`, `enable_voting` |
| Let agents start runs in the background and message them | `subagents`, `SubagentsConfig` ([Background subagents](#background-subagents)) |
| Run an agent in its own directory or with a different configuration | `run_agent_with`, `spawn_agent_with`, `RunOptions` |
| Route human input | `UserInputHandler`, or handle `UserInputRequired` and continue |
| Keep long-running agents' context small | `AgentConfig::handover` (arko_agents). See [Conversation handover](#conversation-handover) |
| Decide tool approvals and error recovery | `approval_policy`, `error_recovery_policy`, `ToolApprovalHandler`, or handle `AgentPaused` and `resume_agent` |
| Add domain tools | `global_tool`, `agent_tool` |

## Workflow construction

Defined in [workflow/mod.rs](src/workflow/mod.rs). `Workflow` and `WorkflowBuilder` are defined in `workflow` and re-exported at the root.

### Builder signatures and defaults

`Workflow::builder() -> WorkflowBuilder`, `WorkflowBuilder::new() -> Self`, and `WorkflowBuilder::default() -> Self` return an empty builder. Supply a workflow name, an existing workspace directory, an `Arc<LLMClient>`, and at least one uniquely named agent.

Metadata defaults to empty. Memory tiers, spending limits, hooks, persistence, freshness tracking, custom tools, interceptors, verifiers, distillers, workflow services, an input handler, and voting are optional. By default the workflow approves every tool call and recovers from transient errors without an attempt limit. See [Approvals and error recovery](#approvals-and-error-recovery).

| Signature | Parameters, purpose, and default |
| --- | --- |
| `name(self, name: impl Into<String>) -> Self` | Workflow identity used in results, hooks, and checkpoint name checks. Required. |
| `workspace(self, path: impl Into<PathBuf>) -> Self` | Required working directory for all agents. It must already exist. `build` uses `std::path::absolute` and then `arko_agents::utils::normalize_path` to resolve `.` and `..` lexically. It preserves symbolic links and avoids the Windows verbatim `\\?\` form that `std::fs::canonicalize` can produce. |
| `llm_client(self, client: Arc<LLMClient>) -> Self` | Model client shared by agents, verifiers, and distillers. Required. The builder reads no credentials itself. `LLMClient::from_env()` configures every provider found in the environment. |
| `agent(self, name: impl Into<String>, config: AgentConfig) -> Self` | Register an agent under a unique workflow registration name. At least one is required. |
| `metadata(self, metadata: WorkflowMetadata) -> Self` | Replace discovery metadata, including supported-host restrictions. |
| `memory(self, config: MemoryConfig) -> Self` | Shared memory tiers and access policies. None by default. |
| `budget(self, limit: f64) -> Self` | Workflow cost limit in dollars. Finite and nonnegative. Unlimited by default. |
| `budget_warning(self, threshold: f64) -> Self` | One-time warning threshold in dollars. Finite and nonnegative. None by default. |
| `agent_budget(self, agent: impl Into<String>, limit: f64) -> Self` | Limit on the named agent's cumulative LLM spend across all its runs. Finite and nonnegative. Unlimited by default. |
| `plan_budget(self, budget: PlanBudget) -> Self` | Limit subscription usage in percentage points since the run started. In `PlanBudget { five_hour, seven_day, chatgpt, claude_code }`, the first two fields set limits for both plans. Each plan can override them with `PlanLimits { five_hour, seven_day }`. Each limit is an `Option<f64>` and must be finite and nonnegative if set. None by default. See [Plan budgets](#plan-budgets). |
| `budget_exceeded_policy(self, policy: BudgetExceededPolicy) -> Self` | Set what happens when an agent exceeds its own or the workflow's budget. By default `Pause` holds the agent before its next model request until the budget increases. `Cancel` cancels the agent instead. See [Budget holds](#budget-holds). |
| `wait_for_budget_raise(self, enabled: bool) -> Self` | Under `Pause`, make a run started by the host wait for a budget increase instead of returning `AgentPaused`. Off by default. Runs inside another agent's tool call always wait under `Pause`. |
| `hook(self, point: HookPoint, callback: HookCallback) -> Self` | Append a synchronous callback at a lifecycle point. Callbacks run in registration order. |
| `persistence(self, config: PersistenceConfig) -> Self` | Enable checkpoints, event and task files, a persistent run identity, and durable steps. |
| `resume_from(self, checkpoint: impl Into<PathBuf>) -> Self` | Restore state during `build` from a checkpoint JSON file, not a directory. Requires `persistence`. The checkpoint's `workflow_run_id` must match the run directory's ID or be nil. The builder sets memory access and limits. For configuration checks see [Build validation and tool composition](#build-validation-and-tool-composition). Active runs return as `Interrupted` with their saved tasks. See [Task journal and recovery](#task-journal-and-recovery) and [Persistence and checkpoint state](#persistence-and-checkpoint-state). |
| `rename_memory_tier_on_resume(self, from: impl Into<String>, to: impl Into<String>) -> Self` | Restore checkpoint tier `from` into configured tier `to`. A missing `from` tier logs a warning. |
| `keep_saved_configs<I, S>(self, agents: I) -> Self` (`I: IntoIterator<Item = S>`, `S: Into<String>`) | Keep each saved task's configuration for these agents. New runs use the registered configuration so the host can change instructions or tools between runs. Repeated calls add agents. See [Build validation and tool composition](#build-validation-and-tool-composition). |
| `drop_memory_tier_on_resume(self, name: impl Into<String>) -> Self` | On resume, discard the checkpoint's memory tier `name` instead of failing because it isn't configured. |
| `ephemeral(self) -> Self` | Clear the persistence and resume settings made so far. Later setters can enable them again. |
| `context_freshness(self, config: ContextFreshnessConfig) -> Self` | Enable versioned resource tracking. `ContextFreshnessConfig::default()` maps the built-in file tools `read_file`, `list_files`, `write_file`, `edit_file`, and `apply_diff`, and Claude Code's `Read`, `Write`, `Edit`, `MultiEdit`, and `NotebookEdit`. See [Context freshness](#context-freshness). |
| `global_tool(self, tool: Arc<dyn arko_agents::tool::Tool>) -> Self` | Register a tool for every agent and add its name to each agent's available tools. |
| `agent_tool(self, agent_name: impl Into<String>, tool: Arc<dyn arko_agents::tool::Tool>) -> Self` | Register a tool for one agent and add its name to that agent's available tools. |
| `resume_only_agent_tool(self, agent_name: impl Into<String>, tool: Arc<dyn arko_agents::tool::Tool>) -> Self` | Register a tool for an agent's saved runs. `build` counts it as registered. A run using `keep_saved_configs` can call it if its saved configuration lists it. New runs and runs using `ContinueOptions::reconfigure` get it only if their configuration lists it. For a discontinued tool, register a stand-in that reports it's unavailable. A name conflict with another tool for the agent fails the build. |
| `tool_result_interceptor(self, interceptor: Arc<dyn ToolResultInterceptor>) -> Self` | Append an interceptor for every agent's tool results. |
| `agent_tool_result_interceptor(self, agent_name: impl Into<String>, interceptor: Arc<dyn ToolResultInterceptor>) -> Self` | Append an interceptor for one agent. It runs after the global interceptors. |
| `interception_failure_policy(self, policy: InterceptionFailurePolicy) -> Self` | Set how the runtime handles interceptor and distiller failures. `InterceptionFailurePolicy::UseRawResult` is the default. See [Build validation and tool composition](#build-validation-and-tool-composition). |
| `tool_image_sink(self, sink: Arc<dyn arko_agents::ToolImageSink>) -> Self` | Receive images once per tool call for every agent, before filtering out images the model can't accept. Sources include `read_file`, MCP tools, host tools, and Claude Code's `Read`. The keys match the event's `task_id` and `tool_call_id`. Override `tool_images_with_call_id` to get the provider's call ID too. Events omit image bytes. No sink by default. |
| `background_jobs(self, jobs: Arc<arko_agents::terminal::TerminalManager>) -> Self` | On Unix and Windows, `jobs` lists long calls for every agent unless the tool sets `background_mode` to `Never`. The host can call `move_to_background` to send a call to the background. Its result reaches the agent as a note. Moving `wait_for_agents` or `wait_for_message` ends the wait. When a subagent ends, its moved calls and monitors stop but its commands keep running. With `subagents`, `jobs` also tracks each agent's active workers so monitors can last until the workers finish. Off by default. See [Moving calls to the background](../docs/arko_agents-guide.md#moving-calls-to-the-background). |
| `completion_verifier(self, config: CompletionVerifierConfig) -> Self` | Append a gate on matching agents' `complete_task` calls. See [Completion verification](#completion-verification). |
| `distiller(self, config: DistillationConfig) -> Self` | Append an LLM distiller. Distillers run after all custom interceptors. See [Tool-result distillation](#tool-result-distillation). |
| `workflow_services(self, config: WorkflowServicesConfig) -> Self` | Enable bounded agent-to-agent delegation through the `run_workflow_agent` tool. |
| `subagents(self, config: SubagentsConfig) -> Self` | Let the workflow services' callers start runs of their targets in the background, with messages between them. Requires `workflow_services`. Off by default. See [Background subagents](#background-subagents). |
| `messaging(self, policy: MessagingPolicy) -> Self` | Set whom each agent may message with `send_message`. The default, `MessagingPolicy::all()`, lets every agent message every other agent. See [Messaging policy](#messaging-policy). |
| `disable_messaging(self) -> Self` | Offer no agent `send_message`, `list_recipients`, or `wait_for_message`. |
| `notes_by_name_only<I, S>(self, agents: I) -> Self` (`I: IntoIterator<Item = S>`, `S: Into<String>`) | Require notes to name these agents explicitly to preserve their independence. Use registration names. Repeated calls add agents. By default this applies only to completion verifiers. See [Operator notes](#operator-notes). |
| `notes_reply_hint(self, agent: impl Into<String>, hint: impl Into<String>) -> Self` | Set the reminder shown after [operator notes](#operator-notes) for this registration name. For example, ask the agent to answer in its reply rather than its thinking. The hint appears once in a separate paragraph after all notes in a context update if any came from `NoteSource::Operator`. It doesn't appear in initial prompts or handovers. Claude Code gets it with the operator's notes in a user message at the next tool result. The workflow trims whitespace. A blank hint clears the previous one. None by default. `build` rejects an unknown agent. |
| `control_folder(self) -> Self` | Opt-in, off by default. Reads notes that another process writes to `<run dir>/control/` (see [The control folder](#the-control-folder)). `build` creates the folder. Requires `persistence`. `ephemeral` clears it. |
| `wait_for_message_timeout(self, timeout: impl Into<WaitForMessageTimeout>) -> Self` | How long `wait_for_message` waits at most, for agents without their own setting. Default `WaitForMessageTimeout::Auto`, just inside each agent's prompt-cache lifetime (4 min 30 s, or 54 min with Anthropic's 1-hour TTL). A `std::time::Duration` converts to a fixed limit, more than zero and at most 24 hours. See [Waiting for a message](#waiting-for-a-message). |
| `agent_wait_for_message_timeout(self, agent: impl Into<String>, timeout: impl Into<WaitForMessageTimeout>) -> Self` | The same for one agent, in place of the workflow's setting. |
| `user_input_handler(self, handler: Arc<dyn UserInputHandler>) -> Self` | Answer agents' `ask_user` questions asynchronously. Without a handler, the run suspends and returns `UserInputRequired`. |
| `approval_policy(self, policy: ApprovalPolicy) -> Self` | How tool-approval requests are answered. **The default, `ApprovalPolicy::ApproveAll`, approves every call**, including calls an agent's configuration marks for approval. See [Approvals and error recovery](#approvals-and-error-recovery). |
| `error_recovery_policy(self, policy: ErrorRecoveryPolicy) -> Self` | Set how the workflow handles error-recovery pauses. `ErrorRecoveryPolicy::Automatic` retries transient errors without an attempt limit. For other outcomes see [Error recovery](#error-recovery). |
| `enable_voting<I, S>(self, voters: I) -> Self` (`I: IntoIterator<Item = S>`, `S: Into<String>`) | Create an in-memory ballot store and offer the `cast_vote` tool to `voters` (registration names) only. |
| `max_parallel_agents(self, max: usize) -> Self` | Run at most `max` agents of a `run_agents_parallel` call at once. The others start in input order as places free up. No cap by default. `build` rejects zero. Workflow services have their own limit (`max_active_calls`). |
| `fail_fast(self, enabled: bool) -> Self` | Off by default. Stop the other agents in `run_agents_parallel` on the first failure. A pause doesn't count as a failure, even when a verifier couldn't review the completion. |
| `cancel_grace_period(self, grace_period: std::time::Duration) -> Self` | How long a stopped run waits for each running agent to stop before aborting it. Default `workflow::cancel::DEFAULT_CANCEL_GRACE_PERIOD`, 30 seconds. See [Stopping a run](#stopping-a-run). |
| `build(self) -> Result<Workflow, WorkflowError>` | Validate, initialize or restore state, and fire `PreWorkflow`. May create persistence files. Runs no agent. |

### Build validation and tool composition

`build` returns `BuilderMissing` if you omit the name, workspace, client, or agents. It returns `BuilderInvalid` in the following cases:

- a workspace that does not exist or is not a directory.
- a host outside a nonempty `metadata.supported_platforms` list.
- duplicate agent names.
- a negative or non-finite workflow budget, warning threshold, or agent budget.
- an unknown agent in any setting listed below.
- a completion verifier without a target (`completion verifier '<name>' has no target`), or a distiller without a target agent or a target tool.
- `control_folder` without `persistence` (`control_folder requires persistence: ...`).
- two memory tiers with the same name.
- a fixed `wait_for_message` limit of zero or more than 24 hours, for the workflow or an agent.
- `max_parallel_agents(0)`.
- a distiller whose `max_output_tokens` is zero or whose `reasoning` configuration is for a different provider than its model.
- a distiller targeting an agent's built-in Claude Code tool. Claude Code produces the output itself (`distiller '<name>' targets Claude Code's '<tool>', whose output can't be distilled`).
- `resume_from` without `persistence`, a different workflow name in the checkpoint, a mismatched run ID, or an incompatible agent configuration as described below.

These settings require registered agent names:

| Setting | Example error where applicable |
| --- | --- |
| `agent_tool`, `agent_tool_result_interceptor`, `agent_budget`, and the verifier agent and its targets | Unknown agent |
| Distiller targets | `distiller '<name>' targets unknown agent '<target>'` |
| Messaging policy | `messaging policy references unknown agent '<name>'` |
| `agent_wait_for_message_timeout` | `wait_for_message timeout references unknown agent '<name>'` |
| Memory tier `AccessScope::Only` readers or writers | `memory tier '<tier>' readers name unknown agent '<name>'` |
| Workflow services callers or targets | `workflow services caller '<name>' is not a registered agent` |
| Voters | `voting names unknown agent '<name>'` |
| `notes_by_name_only` | `notes_by_name_only names unknown agent '<name>'` |
| `notes_reply_hint` | `notes_reply_hint names unknown agent '<name>'` |
| `keep_saved_configs` | `keep_saved_configs names unknown agent 'x'` |

On resume, `build` checks the user configuration for completed, waiting, paused, and interrupted tasks. It also checks tasks marked `stopped_by` after `cancel` or a [graceful stop](#graceful-stop). The comparison ignores tool descriptions, workflow-injected tools, saved model registry snapshots, and `SkillsConfig::embedded`. It compares objects field by field and lists as a whole. The error includes up to ten changed JSON paths, for example `agent 'coder' configuration changed since its checkpoint (instructions, tool_config.available_tool_names changed); use the original configuration to resume it or register the changed configuration under another agent name`.

A task reconfigured by the host (`Task::reconfigured`) keeps its configuration without comparison. For `keep_saved_configs`, `build` only checks that the saved run can still use every tool it offers. Tools can be built in, added by the workflow, or registered globally, for the agent, or with `resume_only_agent_tool`. Claude Code supplies the tools in `arko_agents::claude_code::BUILT_IN_TOOLS`. A missing tool returns `BuilderInvalid`, for example `agent 'main' run <id> offers tool 'probe', which isn't registered: register it to resume the run`.

A saved task lacks embedded skills. When you continue, resume, recover, or keep the run warm with `refresh_prompt_cache`, the task gets the embedded skills currently registered for its agent. Configuration changes made by a subagent hook don't affect which embedded skills the workflow restores. A subagent uses its own agent's skills rather than the lead's. A run reconfigured by the host gets embedded skills only if its own skills configuration is set.

Checkpoint read and parse failures return `Io` or `Json`. A warning threshold can exceed the budget limit. The builder neither installs nor checks metadata dependencies. Call `WorkflowMetadata::missing_dependencies` at startup to decide how to handle missing dependencies.

Unknown tool names in freshness mappings and distiller targets generate warnings because MCP servers and skills may add tools later. A name is unknown if no agent lists it in `available_tool_names` and it matches no workflow, custom, arko_agents, or Claude Code tool. Workflow services without a caller also generate a warning because no agent gets `run_workflow_agent`.

Global tool names must be unique. Within each agent, local tool names must be unique and distinct from all global names. The builder rejects these custom global tool names:

| Names unavailable for custom global tools | When |
| --- | --- |
| `complete_task`, `ask_user`, `read_memory`, `write_memory`, `list_memories`, `run_workflow_agent`, `cast_vote` | Always |
| [Subagent tool names](#background-subagents) | When `subagents` is set |
| `send_message`, `list_recipients` | When any agent gets these tools |
| `wait_for_message` | When any agent gets this tool |

For agent-local tools the builder reserves only the messaging names offered to that agent. Custom tools register after workflow tools. They replace workflow tools and arko_agents built-ins of the same name (for example `read_file`) for agents that receive them. arko_agents never lets a custom tool replace `complete_task`.

The workflow adds tools automatically:

| Tool | Eligible agents |
| --- | --- |
| `send_message`, `list_recipients` | At least one permitted recipient |
| `wait_for_message` | Another agent can message them |
| `read_memory` | Read access to at least one tier |
| `write_memory` | Write access to at least one tier |
| `list_memories` | Either permission |
| `run_workflow_agent` | Permitted callers when services are enabled |
| `cast_vote` | Voters named in `enable_voting` |

A chat (`arko_agents::AgentToolConfig::chat`) gets none of these tools, no global or agent-local tools, and no recipient list. Otherwise the workflow adds a [recipient list](#what-agents-are-told-about-their-recipients) to each new run's initial prompt. New runs and continuations get pending messages under `# Messages from other agents:`. Agent skills initialize against the workspace. You don't configure a separate graph or scheduler.

The workflow runs global interceptors first, then the agent's own interceptors, then distillers targeting the agent. Within a group they run in registration order. Each stage receives the previous stage's result. For `load_skill`, interception requires `SkillsConfig::load_skill_interception` and uses its policy.

The failure policy applies separately to each stage. If a stage exhausts its retries, the next stage or the agent receives the last successful output. Earlier stages don't run or incur charges again. With a single interceptor, failure passes through the original tool output. `InformAgent` and `RetryThenInformAgent` append a failure notice to the result.

A later failure can't undo an earlier redaction, but a failed interceptor passes its own input through unchanged. If an interceptor must withhold content such as secrets, run it before any interceptor that might fail. When it can't process the input, return a placeholder instead of an error.

Execution middleware applies to all agents' tool calls, including automatically approved and batched calls. It enforces stops and runs tool hooks, freshness checks, and completion verification. An error in an external `before` or `after` hook pauses the agent with cause `Middleware`. A `before` error prevents execution. After an `after` error the tool result stands and continuing won't repeat the call.

### Workflow metadata

Defined in [workflow/config.rs](src/workflow/config.rs). All four types implement Serde `Serialize` and `Deserialize`. Only `WorkflowMetadata` implements `Default`. `WorkflowConfig` is not re-exported.

| Type | Public fields and meaning |
| --- | --- |
| `SupportedPlatform` | `os: String`, a Rust host OS name (`std::env::consts::OS`). `arch: Option<String>`, an optional architecture restriction (`None` when omitted in JSON). |
| `WorkflowDependency` | `name: String` and `description: String` are required. `executable`, `install_hint`, `os`, and `arch` are `Option<String>` and default to `None` in JSON. `optional: bool` defaults to `false` (required). The workflow can run without optional dependencies. |
| `WorkflowMetadata` | `description: String` and `version: String`, default `""`. `supported_platforms: Vec<SupportedPlatform>`, `required_dependencies: Vec<WorkflowDependency>` (required and optional ones, despite the name), and `tags: Vec<String>`, default empty. Every field may be omitted in JSON. An empty platform list means any host. |
| `WorkflowConfig` | `name: String`, `workspace: PathBuf`, `metadata: WorkflowMetadata` (default when omitted in JSON). A serializable descriptor. Workflows are constructed with the builder. Unknown JSON fields are ignored. |

`SupportedPlatform` has these methods:

```rust
fn new(os: impl Into<String>) -> Self;
fn arch(self, arch: impl Into<String>) -> Self;
fn matches_host(&self) -> bool;
```

`new` sets no architecture restriction. `matches_host` compares the OS and, when set, the architecture case-insensitively with `std::env::consts::{OS, ARCH}`. Multiple supported platforms are alternatives.

`WorkflowDependency` and `WorkflowMetadata` have these methods:

```rust
// WorkflowDependency: a required dependency on any host, then optional settings.
fn new(name: impl Into<String>, description: impl Into<String>) -> Self;
fn executable(self, executable: impl Into<String>) -> Self;
fn install_hint(self, hint: impl Into<String>) -> Self;
fn os(self, os: impl Into<String>) -> Self;
fn arch(self, arch: impl Into<String>) -> Self;
fn optional(self) -> Self;
// WorkflowMetadata
fn missing_dependencies(&self) -> Vec<&WorkflowDependency>;
```

`missing_dependencies` returns missing required and optional dependencies in declaration order. Filter by `optional` to distinguish the two. It considers only dependencies with an `executable` that apply to this host. Each of `os` and `arch` must be unset or match `std::env::consts::{OS, ARCH}` case-insensitively. Dependencies without an `executable`, such as logins or services, never appear in the results.

If `executable` contains `/` or `\`, the method checks that file directly. Otherwise it searches each `PATH` directory. Windows also tries each `PATHEXT` extension (`.COM;.EXE;.BAT;.CMD` if unset). Unix requires an execute bit.

The method prints and installs nothing. Your workflow can warn about missing optional dependencies and stop before any model call to show the description and `install_hint` for each missing requirement.

```rust,ignore
let metadata = WorkflowMetadata {
    required_dependencies: vec![
        WorkflowDependency::new("cargo", "Builds the crate").executable("cargo"),
        WorkflowDependency::new("ripgrep", "Fast code search")
            .executable("rg")
            .install_hint("apt install ripgrep")
            .optional(),
    ],
    ..WorkflowMetadata::default()
};
let (optional, required): (Vec<_>, Vec<_>) = metadata
    .missing_dependencies()
    .into_iter()
    .partition(|dependency| dependency.optional);
```

## Workflow execution and lifecycle

Defined in [workflow/mod.rs](src/workflow/mod.rs), [engine](src/workflow/engine.rs). All methods below are on `Workflow`.

### Run, continue, and spawn

| Signature | Parameters, result, and behavior |
| --- | --- |
| `async run_agent(&self, agent_name: &str, prompt: &str) -> Result<AgentResult, WorkflowError>` | Start a new invocation of a registered agent and await it. Adds pending messages and the list of agents it may message to the prompt, runs the managed driver, and records costs and the result. An unknown name returns `AgentNotFound`. |
| `async continue_agent(&self, previous: &AgentResult, prompt: &str) -> Result<AgentResult, WorkflowError>` | Continue a `Completed` or `WaitingForInput` task with a follow-up prompt or the user's answer. Keeps the task, conversation, and run ID. Also accepts `Paused` after `VerifierFailed`. See [Continuations](#continuations). |
| `async resume_agent(&self, previous: &AgentResult, resume: AgentResume) -> Result<AgentResult, WorkflowError>` | Resume a `Paused` agent with an approval or recovery decision. See [Decisions](#decisions). |
| `agent_result(&self, agent_run_id: Uuid) -> Option<AgentResult>` | The recorded result of a run, such as the one `UserInputRequired`, `AgentPaused`, or `VerifierFailed` names by `task_id`. |
| `interrupted_runs(&self) -> Vec<AgentResult>` | Return `Interrupted` results that still need host recovery. Excludes runs already being recovered and nested runs whose parents can still resume them. See [Task journal and recovery](#task-journal-and-recovery). |
| `async reopen_agent(&self, previous: &AgentResult, prompt: &str) -> Result<AgentResult, WorkflowError>` | Reopen a `Cancelled` run from where it stopped. Keeps the run ID and returns the same outcomes as `run_agent`. See [Recovery and reopening](#recovery-and-reopening). |
| `async recover_agent(&self, previous: &AgentResult) -> Result<AgentResult, WorkflowError>` | Recover an `Interrupted` run from its last save without adding a message. Keeps the run ID, fires `PreAgentSpawn`, and returns the same outcomes as `run_agent`. See [Recovery and reopening](#recovery-and-reopening). |
| `async run_agents_parallel(&self, agents: Vec<(&str, String)>) -> Result<Vec<AgentResult>, WorkflowError>` | Run agent name and prompt pairs concurrently. You can name an agent more than once. See [Parallel runs](#parallel-runs). |
| `async spawn_agent(&self, agent_name: &str, prompt: &str) -> Result<AgentHandle, WorkflowError>` | Set up and start the agent and return its handle. Nothing drives its events until `wait` is called or the raw channels are used. |
| `async run_agent_with(&self, agent_name: &str, prompt: &str, options: RunOptions) -> Result<AgentResult, WorkflowError>`, `async spawn_agent_with(&self, agent_name: &str, prompt: &str, options: RunOptions) -> Result<AgentHandle, WorkflowError>` | Start or spawn a run with [RunOptions](#runoptions). |
| `async continue_agent_with(&self, previous: &AgentResult, prompt: &str, options: ContinueOptions) -> Result<AgentResult, WorkflowError>`, `async reopen_agent_with(..., options: ContinueOptions)` | Continue or reopen a run with [ContinueOptions](#continueoptions). |
| `async request_report(&self, previous: &AgentResult, request: Option<&str>) -> Result<AgentResult, WorkflowError>` | Ask a run for a [report](#requesting-a-report) without a handover. |
| `import_agent_run(&self, agent_name: &str, task: arko_agents::Task) -> Result<AgentResult, WorkflowError>` | Import a completed task under `agent_name` to continue it like any completed run. For example, use `Task::branch(index)` to copy a run from this or another workflow with a new run ID and a fork of the original Claude Code session. The task keeps its saved configuration. All notes posted so far count as delivered. Returns `AgentNotFound` for an unregistered agent or `BuilderInvalid` for a duplicate ID or a task that isn't `Completed`. The next checkpoint includes the result. |
| `async refresh_prompt_cache(&self, run: &AgentResult) -> Result<arko_agents::CacheRefresh, WorkflowError>` | Keep a paused or idle run's [prompt cache](#refreshing-the-prompt-cache) warm. |

#### Continuations

`continue_agent` replaces the recorded result for that run ID. Token and cost totals are cumulative. The continuation message follows the agent's `EachUserMessage` environment and reminder rules. The workflow appends [queued messages](#message-bus) that aren't in the task yet, without a recipient list. At the first turn boundary it adds any `Task::pending_context_injections` once. This is context the task read from its command channel but hadn't added when it stopped.

After `VerifierFailed`, `continue_agent` has the same effect as `resume_agent` with `AgentResume::ContinueAfterError { note: Some(prompt) }`. An unsupported status or a mismatch between task state and status returns `BuilderInvalid`.

#### Decisions

`resume_agent` fires `PreAgentSpawn` and runs the managed driver like a continuation. It delivers messages queued during the pause before applying the decision, skipping those the task already has.

- For tool approvals, use `ToolApprovals`.
- For error recovery, use `ContinueAfterError`, `FailAfterError`, or `ResolveRefusal`.

`BuilderInvalid` means the result isn't paused, the decision doesn't match the pause, or a named call isn't awaiting approval. `ResolveRefusal` also requires a change, a model other than Claude Code, and cause `Refusal` or `Unknown`. The runtime checks `Unknown` pauses saved before causes were recorded.

If the runtime can't apply a change, for instance because a message falls outside the refused input, the recovery policy handles the new error at the same pause. `ReturnToCaller` or an `Unknown` cause returns `AgentPaused` again. Under `Automatic` or `Limited` the new error fails the run after a refusal.

#### Recovery and reopening

After `resume_from`, `interrupted_runs` lists top-level runs (`task.parent` is `None`) and orphaned nested runs (`task.parent` is set). A nested run becomes orphaned when its parent ends or answers the tool call that started it. Results include tasks active at the checkpoint as last saved and runs interrupted by a persistent connection failure.

`recover_agent` and `reopen_agent` settle unfinished tool calls according to `recovery_mode`. By default the tool result warns that the call may have run. Read-only built-ins run again and `run_workflow_agent` recovers the delegated run. The host takes over orphaned nested runs and clears `task.parent`. If the parent can still resume the call, recover the parent instead or let it resume the call itself.

- `recover_agent` handles saved approval requests, error-recovery pauses, and questions under the workflow's policies and handlers. A status other than `Interrupted`, a recoverable parent call, or recovery already in progress returns `BuilderInvalid`. If `previous` was `Interrupted` but recovery or an agent's resume has since finished, the call returns the recorded outcome without running again.
- `reopen_agent` accepts cancellations from a budget under `BudgetExceededPolicy::Cancel`, a workflow stop, or an abort after the grace period. It accepts cancellations recorded by earlier versions too. A status other than `Cancelled` returns `BuilderInvalid`. It rejects runs still driven by a parent or settled during the parent's recovery, and runs marked superseded after a restart. Under `Cancel`, an exceeded budget still blocks reopening (`BudgetExceeded` or `AgentBudgetExceeded`). The agent gets `REOPENED_NOTE` explaining that the run reopened and calls reported cancelled or stopped didn't finish. A nonempty `prompt` follows.

#### Parallel runs

By default all agents appear as running before any receives a prompt so each recipient list shows the others as running. `max_parallel_agents` limits concurrency. With a limit, queued agents stay `not_started` until they start. `PreAgentSpawn` admits them at the start of the batch. Before each starts, the workflow checks again for a stop or an exceeded workflow budget. If either blocks the start, the error takes that agent's place.

Normally the call waits for every invocation and returns results or the first failure in input order. With `fail_fast`, the first failure stops the others and the call returns that failure. The workflow cancels running agents and records each as `Cancelled` with the failed agent's name in the reason. At the end of the grace period it aborts any still running along with nested agents such as verifiers. Queued agents don't start and have no result.

A pause for input, a decision, or a completion the verifier couldn't review returns `WaitingForInput` or `Paused` in that agent's place. A run stopped individually (`AgentStopped`) returns `Cancelled` there. Neither triggers `fail_fast`. Other agents continue and the workflow always records finalized outcomes.

#### RunOptions

`RunOptions` is `#[non_exhaustive]` and implements `Debug`, `Clone`, `Default`, `PartialEq`, and `Eq`. Equality compares all fields and uses the saved representation for configurations.

| Field | Example |
| --- | --- |
| `workspace: Option<PathBuf>` | `RunOptions::new().workspace(path)` |
| `images: Vec<arko_ai::Image>` | `RunOptions::new().images(images)` |
| `config: Option<AgentConfig>` | `RunOptions::new().config(config)` |
| `reply_optional: bool` | `RunOptions::new().reply_optional(true)` |

`workspace` replaces the workflow's workspace for this run. The task saves it as `current_working_directory` across continuations, resumes, and recovery. Shell, terminal, and file tools work there. Path checks allow it and skills load from it. Relative paths resolve against the workflow workspace to an absolute path with `.` and `..` resolved lexically. A nonexistent directory returns `BuilderInvalid` (`... does not exist`).

The first message includes `images` after the prompt, including after a handover. The task moves `Task::initial_task_images` into that message when writing it. Use `Task::initial_images` to retrieve them. `arko_ai::Model::sendable_image` shrinks oversized images. Before the run starts, unreadable, unsupported, or still oversized images return `BuilderInvalid` with the reason, for example `agent 'x' can't be sent image 2: model 'claude-opus-5-5' takes images as data, not by URL`.

`config` replaces the registered configuration for this run without rebuilding the workflow. For example, switch models, providers, or runtimes (an API model, a ChatGPT sign-in, or Claude Code). An unregistered name still returns `AgentNotFound`. The workflow checks the configuration as it would for a subagent and adds its tools as for a registered configuration. `Task::reconfigured` preserves the configuration across continuations, handovers, and resumes. `resume_from` skips comparison with the registered configuration.

The run's model determines image support and the automatic `wait_for_message` limit. The workflow checks images in `Note::for_run` against that model at posting time. For an agent-wide note it rejects images only if neither the registered model nor any run's model accepts them.

`reply_optional` defaults to `false`. Enable it for a run started to handle news rather than a person's message. The host must tell the agent when it may omit a reply because this setting doesn't change the prompt. The task preserves `arko_agents::Task::reply_optional` after a pause or crash.

For agents that end tasks with text, an optional reply lets a finished response without text or tool calls complete the task with an empty summary. Claude Code uses the last response of a turn. Normally the agent would get a note asking for a reply. The note still appears after a limit cuts a response short, a `pause_turn` pause, or a stream without a response. Other agents can call `complete_task` with an empty summary.

#### ContinueOptions

`ContinueOptions` is `#[non_exhaustive]` and implements `Debug`, `Clone`, and `Default`. It doesn't implement `PartialEq` because it can contain an `AgentConfig`.

`restart_with` forwards the same options to `continue_agent_with` or `reopen_agent_with` for the corresponding restart. Recovery takes no images, reconfiguration, cut, or workspace change. It keeps the saved reply setting.

| Field | Example | Direct calls |
| --- | --- | --- |
| `images: Vec<arko_ai::Image>` | `ContinueOptions::new().images(images)` | `continue_agent_with`, `reopen_agent_with` |
| `config: Option<AgentConfig>` | `ContinueOptions::new().reconfigure(config)` | `continue_agent_with` |
| `cut_back_to: Option<usize>` | `ContinueOptions::new().cut_back_to(index)` | `continue_agent_with` |
| `workspace: Option<PathBuf>` | `ContinueOptions::new().workspace(dir)` | `continue_agent_with` |
| `reply_optional: bool` | `ContinueOptions::new().reply_optional(true)` | `continue_agent_with`, `reopen_agent_with` |

Images follow the prompt in the same message. Reopened runs get them in the prompt's context update after `Image N:` labels. The workflow shrinks oversized images and returns `BuilderInvalid` before running if the model can't take an image or the request would exceed the image count or data limit. For example, `... its conversation holds 100 images, and model 'claude-opus-5-5' takes at most 100 in a request (cut the conversation back or hand it over to make room)`. A continuation after `VerifierFailed` also rejects images.

Use `reconfigure` to switch between a chat and an agent or change other settings. `arko_agents::Task::reconfigure` keeps the run ID, conversation, and prompt cache key. It replaces the system prompt and tools. The workflow adds tools as for a new run and adds none for a chat. The next request rewrites the provider's prompt cache. Claude Code resumes with new flags and `--system-prompt-snapshot off`. The run publishes `Reconfigured { chat, tools }` and keeps the configuration across `resume_from`.

The model must stay the same (`BuilderInvalid` with `a reconfigured task keeps its model ...`). Startup checks still apply. For example, a completion verifier's target can't end its task with text. Reopened runs, recovered runs, and continuations after `VerifierFailed` reject reconfiguration.

To edit a message or regenerate a reply, use `cut_back_to` with an index from `Task::user_turns()`. This replaces that message with the supplied prompt and discards later messages (`arko_agents::Task::cut_back`). Any inactive run qualifies, whether completed, waiting for input, paused, cancelled, failed, or interrupted. The run ID stays the same. An index other than a user turn returns `BuilderInvalid`.

- Index `0` starts over with standing notes and a recipient list like a new run. Claude Code resumes at the reply before the cut. The run publishes `ConversationCutBack { message_index, removed_messages }`.
- Notes in removed messages arrive again at the next turn boundary except for one-time notes such as user input sent during the run. Other agents' messages aren't delivered again. Freshness tracking forgets reads from removed messages as after a handover.
- Subagents started in removed messages become detached (`SubagentRecord::detached`). The workflow stops running and queued descendants. It withholds all past, pending, and future mail from detached subagents (`MailItem::withheld`) but keeps it in the records for the host. Mail in removed messages from subagents that remain attached arrives again.

`workspace` uses the same path resolution and checks as `RunOptions::workspace`. Tools and skills move to that directory and the workflow regenerates the system prompt because it may include the path. Claude Code's arko tools and path checks move too. The CLI finds and resumes its session in the original directory with `--add-dir` for the new directory and the updated prompt (`arko_agents::Task::move_to`, `Task::claude_code_directory`). The runtime adjusts each Claude Code tool call to start in the new directory.

`reply_optional` works like `RunOptions::reply_optional`. Each continuation sets it anew, so omitting it requires a reply again. Recovery keeps the saved value.

#### Requesting a report

Use `request_report` before switching to a new run on a different model (`RunOptions::config`), for example. You can ask a completed, waiting (`WaitingForInput`), or cancelled run for a report. A cancelled run settles its open turn first. Runs inside another run's tool call and unsupported statuses return `BuilderInvalid`.

The agent writes the report in one more turn of the same conversation with the same run ID and prompt cache key. Claude Code forks the session and continues in the fork. The agent must call `handover_report` if available or reply directly otherwise. Until then `arko_agents::Task::request_report` rejects all other calls, including `complete_task`. The optional `request` overrides `arko_agents::handover::DEFAULT_REPORT_ONLY_REQUEST` or `DEFAULT_TEXT_REPORT_ONLY_REQUEST` for a reply. An empty request returns `BuilderInvalid`. `compact_in_claude_code` doesn't apply.

On success the run returns `Completed` with the report as its summary. The conversation keeps both request and report. New context waits for the next turn. Stopped calls don't run again for the report and any runs they started stay stopped. While the report is pending, the run doesn't appear as running on the roster. Another report or continuation returns `BuilderInvalid` until the workflow records and saves the outcome.

Error-recovery pauses return to the caller immediately under all recovery policies and every `LLMErrorPolicy`, including policies that inform the agent. Even `UsageLimitPolicy::WaitUntilReset` doesn't wait. A plan limit returns `AgentPaused` with an `ErrorRecovery` pause and cause `UsageLimit`. Rejected credentials give `error_kind` `Authentication`. Other failures retain their own errors. `stop_run` and `stop_agent` cancel the report and return `AgentStopped` from the report call.

If the report fails, the workflow restores the prior status, `stopped_by`, roster entry, and freshness reads. The original Claude Code session stays intact. Messages, notes, and news received during the request arrive once at the next turn. Dropping the call also restores the run and preserves context received through the report's latest turn.

The workflow records report calls in the ledger and budgets. It counts them in the restored run's usage and saves and checkpoints that usage. A process exit during a report loses the charges from the run's own usage. Checkpoints keep the last saved run until the report arrives. They contain no report task, so older versions can read them and a stop leaves no report to resume. Recovery rejects any task still requesting a report.

Dropping the call during a save doesn't discard a completed report. If the recording task ends early, for example during runtime shutdown, the workflow records the report in memory for the next checkpoint and returns `Channel` explaining what happened.

An unsuccessful Claude Code request leaves a transcript of the session fork. A Claude Code process that reads the user's settings removes it during normal cleanup after `cleanupPeriodDays` (30 days by default).

#### Refreshing the prompt cache

`refresh_prompt_cache` calls `arko_agents::AgentRuntime::refresh_prompt_cache` for a paused run or one waiting for the user's next message. It appends a short ping to the next request and discards the reply. Claude Code pings an unsaved session fork. With pending results such as a tool call awaiting approval, the workflow instead repeats the last request unchanged. Subagents get the tools for their depth. The ping adds nothing to the task or event log.

The workflow charges the agent as for any model call, including `OnBudgetWarning` and `OnBudgetExceeded`. It saves the cost immediately in the live checkpoint if journaling is enabled or in an automatic checkpoint otherwise. `CacheRefresh` reports usage, the output limit sent, whether the last request was repeated, and why a smaller limit was refused.

- An exceeded budget prevents the request and returns `BudgetExceeded`, `AgentBudgetExceeded`, or `PlanBudgetExceeded`.
- Active runs (including waits in host handlers) and runs inside another run's tool call return `BuilderInvalid`.
- An unsupported route returns `Agent(LLM(UnsupportedFeature))`.

#### Managed calls

Under `BudgetExceededPolicy::Pause` (the default), a run can start or continue over budget but waits at the next model request. See [Budget holds](#budget-holds). Under `Cancel`, exceeding the workflow budget, agent's cumulative budget, or a [plan budget](#plan-budgets) window prevents the start or continuation and returns `BudgetExceeded`, `AgentBudgetExceeded`, or `PlanBudgetExceeded`, respectively.

After a stop, calls immediately return `Cancelled` or `AbortedByHook` without firing `PreAgentSpawn` or starting an agent. During wrap-up they return `Cancelled`. See [Stopping a run](#stopping-a-run) and [Graceful stop](#graceful-stop).

`run_agent`, `continue_agent`, `resume_agent`, `recover_agent`, `run_agents_parallel`, and `AgentHandle::wait` use the managed driver. It handles `ApprovalPolicy`, `ErrorRecoveryPolicy`, and [budget holds](#budget-holds). See [Approvals and error recovery](#approvals-and-error-recovery).

The driver cancels an interrupted task. Under `BudgetExceededPolicy::Cancel` it also cancels tasks over a workflow, agent, or plan window limit. The task ends `Cancelled` and the call returns `AgentInterrupted`, `BudgetExceeded`, `AgentBudgetExceeded`, or `PlanBudgetExceeded`. The driver waits at most the [grace period](#stopping-a-run) for a stopped agent.

A managed call returns the driver's error or the outcome for the final status. A workflow stop overrides any outcome with the stop error. An error can follow a recorded result. Use `result().agent_results` and `agent_result` to inspect finalized failures, cancellations, and pauses.

| Status | Outcome |
| --- | --- |
| `Completed` | `AgentResult` |
| `WaitingForInput` | `UserInputRequired` |
| `Paused` | `AgentPaused`, or `VerifierFailed` if the verifier couldn't review the completion |
| `Interrupted` | `AgentInterrupted` |
| `Cancelled` | `AgentCancelled`, or `AgentStopped` after a [stop for that run](#stopping-one-agent-run) |
| `Failed` | `Agent(ArkoAgentsError::TaskExecution)` with the failure reason |

`run_agent`, `continue_agent`, `resume_agent`, and `run_agents_parallel` fire `OnWorkflowFailed` once before returning a failure. This includes `AbortedByHook` but excludes `Cancelled`, `AgentStopped`, `UserInputRequired`, `AgentPaused`, and `VerifierFailed`. A pause isn't a failure.

If this hook returns `Abort`, the run stops and the call returns the stop error. The first stop cause takes precedence. Calls refused after a stop don't fire the hook. Neither do `spawn_agent` and `AgentHandle::wait`.

### Approvals and error recovery

Defined in [policy.rs](src/policy.rs), [engine](src/workflow/engine.rs). The types are in the prelude.

#### Tool approvals

Agents request approval for calls their configuration doesn't auto-approve. Both `default_auto_approve_tool_use` and per-tool `auto_approve_tool_use` default to asking. `PathSafetyPolicy::RequireApproval` also requires approval for paths outside the workspace. Each request includes an `arko_agents::ApprovalReason` to distinguish the two cases.

| `ApprovalPolicy` | Behavior |
| --- | --- |
| `ApproveAll` (**default**) | Approve every call without human input. A warning for the first request per agent names the tool, gives the reason, and explains that the workflow will approve later requests without further warnings. |
| `RespectAgentConfig` | A call the agent's configuration marks for approval pauses the agent (it is suspended and recorded `Paused`). The call returns `AgentPaused` with `AgentPause::ToolApproval { calls }`, and `OnAgentPaused` fires. Decide with `resume_agent(&result, AgentResume::ToolApprovals(decisions))`. A call without a decision is rejected. |
| `Handler(Arc<dyn ToolApprovalHandler>)` | The handler decides each such call as it is asked, with `ToolApprovalOutcome::Approve`, `Reject { reason }` (the agent is told), or `Pause` (as under `RespectAgentConfig`). It may wait on a person. A stopped run doesn't wait for it. |

```rust
#[async_trait::async_trait]
pub trait ToolApprovalHandler: Send + Sync {
    async fn decide(&self, request: ToolApprovalRequest) -> ToolApprovalOutcome;
}
// ToolApprovalRequest: workflow_run_id, agent_run_id, agent_name (registration name),
// tool_call_id, tool_name, parameters, tool_description, reason: ApprovalReason,
// context_arrived: ContextSignal.
```

The tool hooks receive the reason. `HookContext::approval_reason` is set at `PreToolExecution` and `PostToolExecution` for a call that awaited approval.

#### Error recovery

The agent runtime first applies `llm_error_policy` and `llm_retry_config`. By default it retries failed requests with backoff and waits for the provider's delay after a rate limit. It stops retrying after 10 attempts or 5 minutes without interrupting a request in flight.

Policies that pause (the default) then ask for a recovery decision with an `arko_agents::ErrorRecoveryCause`. The workflow applies its own policy at that point. The driver doesn't send model requests itself, so it can't duplicate retries.

| `ErrorRecoveryPolicy` | Behavior |
| --- | --- |
| `Automatic` (**default**) | Apply the rules below without limiting the number of automatic recoveries. |
| `Limited { max }` | Apply `Automatic` for at most `max` recoveries per run, continuation, or resume call. The next such pause fails the task and reports the limit. `max: 0` disables automatic recovery. |
| `ReturnToCaller` | Return `AgentPaused` at each error-recovery pause with `AgentPause::ErrorRecovery { error, cause, error_kind }`. If classified, `error_kind` is the model request's `arko_ai::ErrorKind`. Use `resume_agent` with `AgentResume::ContinueAfterError { note }`, `FailAfterError { reason }`, or `ResolveRefusal(changes)` for a refusal. A retry sends the request unchanged unless you provide a note for the model first. |

Automatic recovery depends on the cause:

- `RetriesExhausted` covers outages and repeated rate limits. The agent resends the failed request unchanged after a wait. That starts a new round of runtime retries. The wait grows from 30 seconds to 15 minutes if pauses repeat without a model response in between. It is always at least the provider's `retry_after_ms`.
- `UsageLimit` waits until 5 seconds after the reported reset before resending. If the provider reports the limit again right after a reset, the growing delay also applies. This avoids rapid retries when the reset time is already past. With no reset time the agent pauses for the caller.
- `ToolError` resumes immediately after `ToolErrorPolicy::PauseAndAwaitApproval` (opt-in). Tool results include the errors.
- `NonRetryable` and `UnusableResponses` pause the task with the error and conversation intact. Message a background worker to resume it or use `resume_agent` for a run you drive.
- A `Refusal` that persists after the optional `refusal_fallback` fails the run. If the fallback fails for another reason, it keeps that cause. The pause or failure preserves any classified error kind.
- `Monitor` (an optional plan usage or cache efficiency monitor), `Middleware` (a verifier unable to review a completion or an external execution hook error), and unrecorded causes pause the agent for the caller.
- [Budget holds](#budget-holds) handle `BudgetExceeded` independently.

To stagger retries across agents sharing a plan, the workflow adds a random delay of up to a quarter of each wait, capped at 30 seconds. Waiting agents have status `waiting (retrying until …)` or `waiting (usage_limit until …)`. Automatic recovery uses `UserCommand::ContinueAfterError` without a note. It adds nothing to the conversation and doesn't tell the model a user approved.

An agent using `RetryThenInformAgent` or `InformAgentAndContinue` for `llm_error_policy` doesn't pause. When its recovery ends, the agent is interrupted and the call returns `AgentInterrupted`.

#### Pauses in nested runs

A parent waits for its tool call to finish. A completion verifier or an agent started by `run_workflow_agent` therefore can't usually pause for the caller. Under `RespectAgentConfig` the workflow approves `complete_task` even when the configuration requires approval (the default). With a `Handler`, the handler decides every request including `complete_task`. Configure these agents to auto-approve the tools they use or supply a handler.

The workflow cancels the nested run if another tool requires approval under `RespectAgentConfig`, a handler returns `Pause`, recovery needs a caller decision, or `ask_user` has no handler. The run ends `Cancelled` with a reason. A verifier's review [fails](#completion-verification). A delegating agent gets a tool error from `run_workflow_agent`.

A `Middleware` pause is an exception. For example, if a verifier can't review a delegated agent's completion, the workflow leaves that agent paused and immediately returns `VerifierFailed` to its caller.

#### The agent's command timeout

The workflow runs managed agents with `arko_agents::HostDecisions`. Their optional `user_command_timeout_seconds` doesn't limit decisions by the workflow or its handlers. A handler can wait for a person, automatic recovery can wait hours for a usage reset, and a paused workflow can resume before the driver sees the wait.

This applies from the start of `run_agent`, parallel runs, continuations, resumes, and nested runs. For `spawn_agent` it starts at `wait`. The workflow doesn't save `HostDecisions`. The task keeps its timeout outside the workflow. With `into_parts`, the caller handles waits under the configured timeout and can send `UserCommand::HostDeciding` for decisions that need longer.

#### Pauses

A paused task keeps its `TaskState::AwaitingToolApproval`, `AwaitingBatchToolApproval`, or `AwaitingErrorRecoveryApproval` state. The workflow records `AgentRunStatus::Paused` with a description in `error`. Checkpoints save the task for resumption after a restart. `OnAgentPaused` fires once per pause and `OnWorkflowFailed` doesn't fire. The same rules apply to `VerifierFailed`. Use `AgentPause::of(&task.current_state)` to inspect the pause.

### Conversation handover

Set [AgentConfig::handover](../docs/arko_agents-guide.md#conversation-handover) per agent. When context reaches the threshold, the agent writes a report and continues from it in a fresh conversation. The task ID, run, name, status, budget, and messages stay the same. Other agents see no stop. You don't need a workflow setting:

```rust
let mut lead = lead_config();
lead.handover = Some(arko_agents::HandoverConfig::at_context_fraction(0.4));
let workflow = Workflow::builder().agent("lead", lead) /* ... */ .build()?;
```

The engine gives every run a `HandoverHook`. At handover it updates message delivery, freshness tracking, the prompt, and the configuration:

- `MessageBus::hand_over` marks queued messages from the old conversation as read (`AgentMessage::read_by`). They aren't delivered again. Completion acknowledges them as if the conversation still contained them. The agent should report those messages, any unanswered ones and intended replies, and anything it's waiting for. Messages arriving after the report request go directly to the fresh conversation in full.
- With context freshness on, the tracker discards the run's reads because the new conversation lacks their content. It tracks any new reads.
- The fresh conversation starts with the run's prompt minus delivered messages and the old recipient list. The report follows, then an updated `# Agents you can message` if the original had one. This is the list used for start and finish notices. `# Your workers` lists active and queued [subagents](#background-subagents) by ID, agent, state, and task in case the report omitted them. Claude Code restores the worker list and standing notes after its own compaction. A chat (`AgentToolConfig::chat`) starts instead with the user messages and images since the last model reply (`HandoverSeed::for_chat`) and answers those messages.
- For runs using a different saved configuration (`keep_saved_configs`), `HandoverHook::handover_config` selects the configuration a new run would get now. This is the registered configuration with workflow tools or the one the subagent hook prepares. Its tools, skills (including embedded skills), `load_skill` failure policy, and model settings now apply, including the automatic `wait_for_message` limit. Runs configured with `RunOptions::config` or `ContinueOptions::reconfigure` keep their configuration. So do reviews by completion verifiers and runs whose agent now has a different registered model.

`Task::initial_task_prompt` stays intact for completion verification. The workflow immediately writes `ConversationHandedOver` to the event journal. For a run driven through `AgentHandle::into_parts`, send `arko_agents::UserCommand::RequestHandover` on the command channel to request a handover.

`WorkflowBuilder::agent_handover_threshold(agent, threshold)` overrides the configured threshold for that agent's runs with an `arko_agents::HandoverThreshold`. Keep a clone to raise or lower the threshold even during a run. Supply it again on resume because checkpoints omit it.

### Claude Code agents

`Model::claude_code(...)` runs the agent in the installed Claude Code CLI under its login. See [Claude Code models](../docs/arko_agents-guide.md#claude-code-models). The workflow serves `send_message`, `list_recipients`, `wait_for_message`, the memory tools, `run_workflow_agent`, and `cast_vote` alongside the agent's other Arko tools. Normal approvals, error recovery, middleware, context updates, start and finish notices, messages, budgets, and handovers apply.

Claude Code built-ins listed in `available_tool_names` pass through the workflow's approval policy and execution middleware, including `PreToolExecution`, `PostToolExecution`, and freshness tracking. Their results can't be distilled. Subscription calls contribute to token totals but add nothing to dollar spend.

The usual recovery rules apply. Under `ErrorRecoveryPolicy::Automatic`:

- `ErrorRecoveryCause::UsageLimit` waits for the reported Claude plan reset.
- A missing CLI, lost login, billing error, permission error, or persistently oversized input pauses the run. After the fix the agent can continue in the same Claude Code session if saved.
- A persistent refusal fails the run. `ResolveRefusal` can't change Claude Code's refused input.
- `RetriesExhausted` resumes the session after the policy's wait. A tool error under `PauseAndAwaitApproval` continues immediately.
- A verifier unable to review a completion returns `VerifierFailed`.

`examples/claude_code_team.rs` runs a lead and a worker in Claude Code. They exchange messages while the lead hands over its conversation.

### AgentHandle

`AgentHandle` has no public constructor or fields. `spawn_agent` returns it.

```rust
fn agent_name(&self) -> &str;
async fn wait(self) -> Result<AgentResult, WorkflowError>;
fn into_parts(self) -> (
    tokio::sync::mpsc::Receiver<arko_agents::runtime::event::AgentEvent>,
    tokio::sync::mpsc::Sender<arko_agents::runtime::command::UserCommand>,
    tokio::task::JoinHandle<Result<arko_agents::Task, arko_agents::ArkoAgentsError>>,
    String,
);
```

`agent_name` returns the registration name. Both `wait` and `into_parts` consume the handle.

- `wait` runs the managed driver, finalizes and persists the task, and returns the same result or errors as `run_agent`. Completion acknowledges messages delivered in the prompt. The driver unregisters the agent from the message bus regardless of the outcome.
- `into_parts` returns the event receiver, command sender, task join handle, and agent name. You handle events, approvals, usage accounting, event broadcasting and persistence, and result recording. Use `context().messages` to acknowledge messages and unregister the agent.

Even with raw channels, tool hooks, freshness checks, verification, and interception run because the workflow installs middleware and interceptors at spawn. `wait_for_message` ends on a message, start or finish notice, timeout, workflow stop, or task abort. A caller's `CancelTask` won't interrupt that wait because the runtime reads commands only after the call returns.

A workflow stop still sends `CancelTask` and middleware cancels the agent at its next tool call. Keep receiving events until the agent ends. The workflow can't observe when an agent driven through `into_parts` ends, so it counts as running for the rest of the workflow.

Dropping a handle without calling `wait` or `into_parts` aborts the agent's runtime task, unregisters it, and marks it finished (cancelled). No result is recorded.

### Results, state, costs, events, and pause

| Signature | Purpose and behavior |
| --- | --- |
| `context(&self) -> &Arc<SharedContext>` | Shared stores, recorded results, and extension state. See [Shared context](#shared-context). |
| `result(&self) -> WorkflowResult` | Snapshot of recorded results, metadata, the cost ledger, and the run's `cancellation`. Does not finish or checkpoint. Also available once the run is stopped. |
| `agent_status(&self, agent_name: &str) -> Option<AgentStatus>` | A registered agent's status in this run, as `list_recipients` reports it. `None` for an unknown name. See [Agent statuses](#agent-statuses). |
| `cost_ledger(&self) -> CostLedger` | Clone of the chronological ledger of automatic and manual costs. |
| `cost_totals_by_agent(&self) -> BTreeMap<String, CostTotals>` | Return `CostTotals { billed, list_price, input_tokens, output_tokens, calls }` per agent without copying the ledger. The workflow updates totals as it records costs and rebuilds them from the ledger on resume. `list_price` combines the billed amount for metered calls with estimated list prices for plan calls. Manual costs have no agent. |
| `set_budget(&self, limit: Option<f64>) -> Result<(), WorkflowError>` | Change the workflow's limit (`None` for none) while agents run. It applies from their next model requests. Raising it releases the agents held on it. Waiting runs continue at once, and a run returned as `AgentPaused` continues with `resume_agent`. Lowering it holds agents once spend is over it. A non-finite or negative limit returns `BuilderInvalid`. The limit is saved with the next checkpoint (with the task journal, a live checkpoint is written at once while agents run). See [Budget holds](#budget-holds) for resuming. `OnBudgetExceeded` fires again when spend goes over the new limit. |
| `set_agent_budget(&self, agent: &str, limit: Option<f64>) -> Result<(), WorkflowError>` | The same for an agent's own limit. An unknown agent returns `AgentNotFound`. |
| `set_agent_skills(&self, agent: &str, skills: Option<SkillsConfig>) -> Result<(), WorkflowError>` | Replace a registered agent's skills, including embedded skills. `None` removes the configuration. New runs and later subagents use the new skills. Queued subagents keep their prepared skills. Active runs and continuations in memory keep their prompts and skills. After `resume_from`, a saved run keeps its prompt but `load_skill` uses the new embedded skills. Checkpoints don't save this setting. Unknown agents return `AgentNotFound`. |
| `budget(&self) -> Option<f64>` | The workflow's current limit. |
| `set_plan_budget(&self, budget: PlanBudget) -> Result<(), WorkflowError>` | Change the plan budget's limits while agents run, as `set_budget` does for the dollar limit. Raising a window's limit releases the agents held on it, and the limits are saved with the next checkpoint. A non-finite or negative limit returns `BuilderInvalid`. See [Plan budgets](#plan-budgets). |
| `plan_budget(&self) -> PlanBudget` | The plan budget's current limits. |
| `plan_usage_spent(&self) -> PlanUsageSpent` | The points of each window used so far (`five_hour`, `seven_day`, and `None` for a window no report has shown). With several plans it is the most any plan has used of the window. |
| `plan_usage_spent_of(&self, plan: arko_ai::SubscriptionPlan) -> PlanUsageSpent` | The points of each of `plan`'s windows used so far. `None` for a window no report of the plan has shown. |
| `is_budget_blocked(&self) -> bool` | Under `Pause`, return true when at least one run needs a budget increase and every other active run waits for an increase, a delegated run, or a message. No run can progress without a budget increase. |
| `async budget_blocked(&self)` | Waits until `is_budget_blocked` holds (never, while agents make progress). A host that can't raise the budget live stops there (see [Budget holds](#budget-holds)). |
| `add_manual_cost(&self, amount: f64, description: &str, metadata: Option<String>) -> Result<AddCostResult, WorkflowError>` | Record a finite, nonnegative dollar cost with a description and optional free-form metadata. Fires `OnBudgetWarning` and `OnBudgetExceeded` as applicable. A hook `Abort` stops the run and returns the stop's error. Returns `BudgetExceeded` when spending exceeds the limit. The cost stays recorded. An invalid amount returns `InvalidCost` and records nothing. |
| `subscribe_events(&self) -> tokio::sync::broadcast::Receiver<WorkflowEvent>` | Receive events that managed drivers emit after subscription, without replay. The buffer holds 8,192 events, and a receiver that lags behind it misses the oldest (`RecvError::Lagged`). |
| `subscribe_events_lossless(&self) -> EventReceiver` | Receive all events in order from subscription onward. Each receiver has its own queue. When it falls behind, successive text or reasoning chunks for a run merge into one event without losing text. `EventReceiver::recv().await` returns `None` after the workflow is dropped and the queue empties. `try_recv`, `len`, and `is_empty` don't wait. Use this for streamed text or to keep every lifecycle event. |
| `post_note(&self, note: Note) -> Result<PostedNote, WorkflowError>`, `notes(&self) -> Vec<PostedNote>`, `note_image(&self, image: &NoteImage) -> Result<arko_ai::Image, WorkflowError>`, `notes_handle(&self) -> NotesHandle` | Post a note to the agents while the workflow runs, list the notes posted, read a posted note's image, or get a handle that posts from any task. See [Operator notes](#operator-notes). |
| `async checkpoint(&self) -> Result<(), WorkflowError>` | Save a checkpoint. Succeeds without writing when persistence is not configured. |
| `async finish(&self) -> Result<WorkflowResult, WorkflowError>` | Fire `PostWorkflow`, save a checkpoint, and return the result snapshot. Does not wait for outstanding agents or prevent later runs. Each call repeats the hook and checkpoint. On a stopped run, saves a checkpoint without firing `PostWorkflow` and returns the stop's error. |
| `pause(&self) -> Result<(), WorkflowError>` | Set the pause flag, firing `OnWorkflowPause` only when the flag changes. Managed drivers stop before processing their next event. Model and tool work already in progress continues. A pause does not delay stopping the run. |
| `resume(&self) -> Result<(), WorkflowError>` | Clear the flag, fire `OnWorkflowResume` when it changes, and wake paused drivers. |
| `is_paused(&self) -> bool` | Current pause flag. `false` after `build`, including after restoring a checkpoint. |

### Workflow-facing resource and ballot operations

```rust
fn register_resource_read(&self, actor: ActorId, resource: ResourceId)
    -> Result<(), WorkflowError>;
async fn mark_resource_dirty(&self, actor: ActorId, resource: ResourceId)
    -> Result<Vec<ActorId>, WorkflowError>;
fn begin_ballot(&self, config: BallotConfig) -> Result<Uuid, WorkflowError>;
fn finish_ballot(&self, ballot_id: Uuid) -> Result<BallotResult, WorkflowError>;
```

The resource methods require freshness tracking and return `BuilderInvalid` otherwise. `actor` is the observing or writing actor. `resource` identifies the context. `register_resource_read` records the actor's observation of the current version. `mark_resource_dirty` increments the version, returns the actors whose reads became stale, queues a notice for each active stale reader, and fires `OnFreshnessConflict` once per stale reader. A hook `Abort` stops the run and returns the stop's error. The version change is recorded before any notification or hook error is returned. See [Resource tracker](#resource-tracker) for identity and overlap rules.

The ballot methods require `enable_voting` and return `BuilderInvalid` otherwise. `begin_ballot` validates and stores the configuration and returns the new ballot's UUID. Its eligible voters must be among the workflow's voters (`Deliberation` otherwise), and an empty set becomes all of them. `finish_ballot` tallies the current votes without closing the ballot. Validation and tally errors are returned as `WorkflowError::Deliberation`.

### Workflow-facing durable operations

These methods require configured persistence and return `DurableUnavailable` otherwise. See [Durable steps](#durable-steps) for identity, retry, replay, and resolution contracts.

```rust
async fn durable_step<I, O, F, Fut>(
    &self, spec: DurableStepSpec, input: &I, execute: F,
) -> Result<O, WorkflowError>
where
    I: serde::Serialize,
    O: serde::Serialize + serde::de::DeserializeOwned,
    F: FnOnce(DurableStepContext) -> Fut,
    Fut: std::future::Future<Output = Result<O, WorkflowError>>;

async fn durable_step_with_resolver<I, O, F, Fut, R>(
    &self, spec: DurableStepSpec, input: &I, execute: F, resolver: &R,
) -> Result<O, WorkflowError>
where
    I: serde::Serialize + Sync,
    O: serde::Serialize + serde::de::DeserializeOwned,
    F: FnOnce(DurableStepContext) -> Fut,
    Fut: std::future::Future<Output = Result<O, WorkflowError>>,
    R: ResolveInDoubt<I, O>;

async fn in_doubt_steps(&self) -> Result<Vec<InDoubtContext>, WorkflowError>;

async fn resolve_in_doubt_completed<I, O>(
    &self, spec: &DurableStepSpec, input: &I, output: &O,
    actor: &str, reason: &str,
) -> Result<(), WorkflowError>
where I: serde::Serialize, O: serde::Serialize;

async fn resolve_in_doubt_failed<I: serde::Serialize>(
    &self, spec: &DurableStepSpec, input: &I, actor: &str, reason: &str,
) -> Result<(), WorkflowError>;

async fn authorize_in_doubt_retry<I: serde::Serialize>(
    &self, spec: &DurableStepSpec, input: &I, actor: &str, reason: &str,
) -> Result<(), WorkflowError>;
```

`spec` names and versions the operation, `input` establishes its persisted input identity, and `execute` performs one attempt with the supplied context. A completed step returns its recorded `O` without executing again. `resolver` reconciles an uncertain earlier outcome where the retry policy requires it. `in_doubt_steps` lists uncertain attempts. `resolve_in_doubt_completed`, `resolve_in_doubt_failed`, and `authorize_in_doubt_retry` record an externally established output, a permanent failure, or permission for the next call to retry. `actor` and `reason` are audit strings, not authorization checks.

After a stop, `durable_step` and `durable_step_with_resolver` return the stop error without adding journal records. A step already running still records its outcome. If the closure fails because of the stop (for example, `run_agent` returns `Cancelled`), the journal marks the attempt in doubt with the closure's error. A successful closure records `Completed`. Either way the caller gets the stop error rather than `DurableInDoubt` or the output.

After `resume_from`, the retry policy governs replay. `RetrySafe` repeats an uncertain step. Otherwise use a resolver or the operator methods above. Those methods remain available on a stopped run.

### Stopping a run

Defined in [workflow/cancel.rs](src/workflow/cancel.rs). A `Workflow` represents one run. A `WorkflowCancelHandle` can cancel the run or request a [graceful stop](#graceful-stop) with optional wrap-up. Any hook can stop the run with [HookResult::Abort](#hook-registration-and-results).

The first cause stands. A stopped run stays stopped. An `Abort` after a stop returns the first stop error. During wrap-up, `cancel` or `Abort` ends the wrap-up immediately without changing the cause.

```rust
// Workflow
fn cancel_handle(&self) -> WorkflowCancelHandle;
fn cancel(&self) -> bool; // cancel_handle().cancel()
fn stop(&self, request: StopRequest) -> bool; // cancel_handle().stop(request)
fn is_stopping(&self) -> bool; // a wrap-up is under way
fn is_cancelled(&self) -> bool;
fn cancellation(&self) -> Option<Cancellation>;

// WorkflowCancelHandle: Clone, Debug, Send, Sync
fn cancel(&self) -> bool;
fn stop(&self, request: StopRequest) -> bool;
fn is_stopping(&self) -> bool;
fn is_cancelled(&self) -> bool;
fn cancellation(&self) -> Option<Cancellation>;
async fn cancelled(&self);

// workflow::cancel
pub const DEFAULT_CANCEL_GRACE_PERIOD: std::time::Duration; // 30 seconds
```

`cancel` stops the run with `CancelCause::Requested`. It fires `OnWorkflowCancelled` once from the calling task and ignores the result. If the run has already stopped, including after a hook abort, `cancel` returns `false` without changing anything.

After any stop, `is_cancelled` returns `true`, `cancellation` gives the cause and time, and `cancelled` resolves. A handle holds only a weak reference to the shared context. You can clone it and control the same run from any task or thread.

| Type | Fields or variants and methods |
| --- | --- |
| `CancelCause` | `Requested` (a handle cancelled the run), `AbortedByHook { hook_point: String, reason: String }`, where `hook_point` is the `HookPoint` variant name, or `Stopped { kind: StopKind, reason: String }` (a [graceful stop](#graceful-stop)). `fn to_error(&self) -> WorkflowError` returns `Cancelled` (for `Requested` and `Stopped`) or `AbortedByHook` with the same fields. `fn agent_reason(&self) -> String` returns `Workflow cancelled.`, `Workflow aborted by {hook_point} hook: {reason}`, or `Workflow stopped ({kind}): {reason}.` (`Workflow stopped ({kind}).` with an empty reason). Implements `Clone`, `PartialEq`, `Eq`, and Serde. |
| `Cancellation` | `cause: CancelCause` and `timestamp: chrono::DateTime<chrono::Utc>`, the time the run stopped. Implements `Clone`, `PartialEq`, and Serde. Recorded in `WorkflowResult::cancellation` and `WorkflowState::cancellation`. A `Stopped` cause is serialized as `"cause": "Requested"` with `"stop": {"kind", "reason"}` beside it, which versions from before graceful stops ignore (they read a plain cancellation). This version reads it back as `Stopped`. |

Stopping the run has these effects:

- The workflow immediately queues `CancelTask` before each active agent's next step. This includes agents started with `spawn_agent` and driven through `wait` or `into_parts` (see [AgentHandle](#agenthandle)).
- Pending calls (`run_agent`, `continue_agent`, `run_agents_parallel`, and `AgentHandle::wait`) wait for their agents to end. They journal and broadcast remaining events and charge remaining usage. The calls return `Cancelled` or `AbortedByHook` even if an agent completed during shutdown. Its `Completed` result still stands. A pending `durable_step` or `durable_step_with_resolver` returns the stop error when its closure returns. Later calls immediately return that error without starting work, firing `PreAgentSpawn`, or writing a journal entry.
- Agents stop at their next step. Model streams and waits stop immediately, including `wait_for_message`. Other long tool calls can finish before the agent stops. The grace period starts at the stop. If the driver stops an agent independently (for example after a budget overrun or interruption), the same grace period starts then. A hook abort also uses this limit. A period too long to represent gives the longest possible wait.
- After the grace period, the workflow aborts any remaining agent. It drops the Tokio task and any pending tool call and kills the child process of an `arko_agents` command-template tool. It records `Cancelled` with the last task saved by the [task journal](#task-journal-and-recovery). Without that journal the record holds the starting task. The event journal still contains the invocation's conversation. `reopen_agent` can continue the task. The workflow appends `The agent did not stop within <grace period> and was aborted.` to the stop reason below, using `Duration` debug format (for example `30s`).
- At each nesting level, agents running inside a tool call get half their parent's grace period. This lets the workflow stop and record completion verifiers and `run_workflow_agent` delegates before aborting the parent. If only the parent stops (for example over budget) and exceeds its grace period, the workflow aborts both and doesn't record the nested agent.
- Dropping a driver such as a `run_agent` or `run_agents_parallel` future aborts the agent task. The agent counts as finished (cancelled) but the workflow records no result.
- A paused workflow does not delay the stop, and a `UserInputHandler` still waiting for an answer is abandoned.
- Once the run is stopped, the execution middleware answers every tool call with `ToolExecutionDecision::CancelTask`. The call doesn't run (a `cast_vote` is not recorded, for example), and the agent ends `Cancelled` with the cause's agent reason. A completion verifier stopped with the run decides nothing, so its target agent is cancelled, not failed. Distillers make no further requests and leave tool output unchanged.
- For agents stopped by the managed driver, `TaskState::Cancelled` and `AgentResult::error` replace the runtime's `Task cancelled by user.` (`arko_agents::task::CANCELLED_BY_USER`) with the cause's agent reason. If the workflow itself didn't stop, the reason is `Stopped by the workflow: <error>` (for example `BudgetExceeded`). The journaled and broadcast `TaskStateChanged` event carries the same reason. Agents ended by the stop get `AgentRunStatus::Cancelled` and fire `PostAgentCancellation`.
- Budgets and limits are unchanged. Usage reported while agents wind down is charged.
- Votes cast before the stop stand, and `finish_ballot` works as usual, although the quorum may be unmet.
- `finish` saves a checkpoint and returns the stop's error without firing `PostWorkflow`. `result` still returns the recorded results, with `cancellation` set. `OnWorkflowFailed` does not fire for `Cancelled`.

With persistence, every checkpoint written after the stop records it in `WorkflowState::cancellation`. With `auto_checkpoint`, one is saved as each stopped agent's result is finalized and once more when the first run call returns the stop's error. `checkpoint` and `finish` save one regardless of `auto_checkpoint`. The pause flag is not persisted. A stopped run's checkpoint is recognized by its `cancellation` field and the `Cancelled` status of its stopped agents.

Resuming with `resume_from` from a checkpoint that records a cancellation starts the run again. The new workflow isn't stopped, and its checkpoints do not carry the earlier record. To keep a cancelled run stopped, check `WorkflowState::cancellation`, for example with `PersistenceManager::load_checkpoint`, before resuming. Durable steps left in doubt by the stop are handled as described under [Workflow-facing durable operations](#workflow-facing-durable-operations).

### Graceful stop

Defined in [workflow/stop.rs](src/workflow/stop.rs). `stop` stops the run for a stated reason and, optionally, lets running agents finish first. It is built on the cancellation above. After the optional wrap-up, the run is cancelled with `CancelCause::Stopped`, its agents get the grace period, and the checkpoint records the stop.

```rust
// workflow::stop (re-exported at the root and in the prelude)
#[non_exhaustive] enum StopKind { Operator, Drain, Limit, Failure } // Serde: "operator", "drain", ...
struct StopRequest { pub kind: StopKind, pub reason: String, pub wrap_up: Option<WrapUp> }
struct WrapUp { pub within: Duration, pub message: Option<String> }
struct StopRecord { pub kind: StopKind, pub reason: String, pub timestamp: DateTime<Utc>,
                   pub intent: Option<RunStopIntent> } // Serde. intent: see Stopping one agent run
struct StoppedRun { pub result: AgentResult, pub restart: Restart }
enum Restart { Recover, Reopen, Continue }

impl StopRequest {
    fn new(kind: StopKind, reason: impl Into<String>) -> Self; // no wrap-up
    fn operator(reason) -> Self; fn drain(reason) -> Self; fn limit(reason) -> Self; fn failure(reason) -> Self;
    fn wrap_up(self, within: Duration) -> Self;
    fn wrap_up_message(self, message: impl Into<String>) -> Self; // after wrap_up; replaces the notice
}
fn wrap_up_notice(reason: &str, within: Duration) -> String; // the default notice
fn stop_on_signals(handle: WorkflowCancelHandle, request: StopRequest)
    -> std::io::Result<tokio::task::JoinHandle<()>>;

// Workflow
fn stopped_runs(&self) -> Vec<StoppedRun>;
async fn restart(&self, run: &StoppedRun, note: &str) -> Result<AgentResult, WorkflowError>;
async fn restart_with(&self, run: &StoppedRun, note: &str, options: ContinueOptions) -> Result<AgentResult, WorkflowError>;
```

`StopKind` tells the host why the workflow stopped. All kinds stop the run the same way.

| Kind | Example |
| --- | --- |
| `Operator` | Ctrl-C, `SIGTERM`, or a person stopping the run |
| `Drain` | A process exiting before a redeploy and resume |
| `Limit` | A deadline, budget, or count enforced by the host |
| `Failure` | An external problem such as a lost login |

Without a wrap-up (the default, `StopRequest::new` and its shorthands), `stop` cancels the run at once, as `cancel` does, with `CancelCause::Stopped`. With `wrap_up(within)`:

1. The workflow blocks new runs. `run_agent`, `continue_agent`, `resume_agent`, `recover_agent`, `reopen_agent`, `run_agents_parallel` (including queued agents), `spawn_agent`, and `restart` immediately return `Cancelled`. `run_workflow_agent` fails with `Workflow cancelled` even for an agent registered as a verifier. Only a review of a completion submitted before the wrap-up notice can still start (step 3). Durable steps can still run.
2. The stop signal of every running agent's tool calls fires at once (`arko_agents::TaskContext::stop`, through `AgentRuntime::with_stop_signal`), with the reason `Workflow stopped ({kind}): {reason}.`. A tool that watches it saves its work and returns, an `arko_agents::StopAwareCommand` creates its stop file, and `wait_for_message` returns `Workflow stopping.`. A tool call started later in the wrap-up sees the signal already fired.
3. Each running agent gets the notice once in a workflow context update at its next turn boundary (before its next model request). A completion verifier reviewing a submission doesn't get the notice. Any [operator notes](#operator-notes) due at that boundary follow the notice in the same update. The instructions tell the agent that a note doesn't override a request to stop. For `StopRequest::drain("deploying a fix").wrap_up(Duration::from_secs(90))`, the default notice (`wrap_up_notice`) is:

   > The workflow is stopping: deploying a fix. You have about 90 seconds before you are stopped. Save your progress where your instructions say to keep it, and don't start new long work. Then call complete_task with a summary of where you stopped and what is left, so the work can be picked up from there.

   An agent in a tool call sees the notice after the call returns. One waiting for a model response sees it with the next request. A completion submitted before the notice gets a normal review during wrap-up even if the model responded after the stop began.

   After the notice, `complete_task` reports progress. Verifiers skip that completion to avoid judging partial work against the whole task. The workflow sets `stopped_by` and reviews the continuation normally after restart. A delegated run returns the progress report to its caller followed by `Agent run <id> of agent '<agent>' stopped with the workflow before it finished: ...`. The restarted caller can use `resume_run`. `stopped_runs` leaves this run to the caller.
4. Wrap-up ends when the last agent finishes or time runs out. The last agent's call returns `Cancelled`. `cancel`, a stop without wrap-up, or a hook's `Abort` ends wrap-up immediately. The first stop cause stands. The workflow cancels remaining agents within the grace period (`Workflow stopped (drain): deploying a fix.`) and saves a checkpoint. With `AgentHandle::into_parts` the workflow can't observe completion, so wrap-up normally lasts the full period.

During wrap-up `is_stopping` is `true` and `is_cancelled` is `false`. Agents that finish before the last agent return their results. `finish` waits for the stop and returns `Cancelled`. A second stop with wrap-up during wrap-up or any stop after the run has stopped returns `false` without changing anything.

`OnWorkflowCancelled` fires once at the stop from the task that stopped the run (the timer or the last agent's driver). Its metadata includes `stop_kind` (`operator`, `drain`, `limit`, or `failure`) and `reason`. The timer needs the current Tokio runtime or the runtime that created the handle. Without either, the run stops immediately.

#### Blameless results

Use `AgentResult::stopped_by()` to distinguish stopped runs from successes and failures. It returns a `StopRecord` in two cases:

- `stop` or `cancel` cancelled the run, including an abort after the grace period (`Cancelled`). `cancel` records `StopKind::Operator` with `Workflow cancelled.`
- The agent completed after receiving the wrap-up notice (`Completed`, unreviewed).

Other outcomes, hook aborts, and results from versions before graceful stops return `None`.

#### Restarting after a resume

After `resume_from`, `stopped_runs` lists runs to relaunch in recorded order. `restart(run, note)` chooses the method by outcome:

- `Restart::Recover` calls `recover_agent` for interrupted runs, for example after a service manager killed the process during a stop. Recovery sends no message and ignores `note`.
- `Restart::Reopen` calls `reopen_agent(result, note)` for runs cancelled by the stop.
- `Restart::Continue` calls `continue_agent` for host runs completed during wrap-up. The agent gets this message followed by `note`:

> The workflow was stopped (deploying a fix) while you worked, so you finished early, and it has now restarted. Continue your task from where you stopped, and call complete_task when it is done.

Active runs, superseded runs, and runs paused for the caller (`WaitingForInput` or `Paused`) don't appear. A stop leaves pauses intact. Continue them normally. A retired run never appears, even when the workflow stops during that run's wrap-up (see [Stopping one agent run](#stopping-one-agent-run)). A successful restart replaces the old result and clears `stopped_by`, removing the run from the list.

Nested runs appear only when orphaned and their caller isn't listed. A restarted caller recovers a nested run inside an open call. If a stop caused the call to fail, the result names the run (`Agent run <id> of agent '<agent>' was stopped with the workflow and did not finish. You can resume it instead of starting over: ...`). The caller can use `run_workflow_agent` with `resume_run` rather than starting over.

`restart_with` accepts the [options](#continueoptions) for the corresponding continuation or reopening. Images accompany the note. Recovery keeps the saved reply setting and rejects images, reconfiguration, a cut, or a workspace change with `BuilderInvalid`. Send images in the next message instead.

[Configuration checks](#build-validation-and-tool-composition) apply to runs eligible for restart and nested runs cancelled by a stop. A cancelled run without `stopped_by` skips those checks and reopens with the saved configuration. Results from versions before graceful stops lack `stopped_by`. Use `reopen_agent` for those cancelled runs. See the [workflow design guide](../docs/guides/workflow-design.md#make-side-effects-durable) for changes allowed across a redeploy.

#### Signals

Call `stop_on_signals(workflow.cancel_handle(), request)` within a Tokio runtime. It installs handlers for Ctrl-C and `SIGTERM` (Ctrl-C and Ctrl-Break on Windows) before returning. The spawned task handles successive signals as follows:

1. Stop the workflow with `request`.
2. End wrap-up immediately with a stop without wrap-up.
3. On Unix, kill children of running `arko_agents::StopAwareCommand`s, MCP servers, and active `TerminalManager` jobs. Exit the process with status 128 plus the signal number.

Process exit doesn't run destructors. On Unix these children, servers, and jobs have their own process groups beyond the terminal's reach. The handlers use `arko_agents::kill_stop_aware_commands`, `arko_agents::kill_mcp_servers`, and `arko_agents::kill_terminal_jobs`.

Signal handlers replace the default action for the life of the process. Aborting the returned task leaves those signals ignored. Under systemd set `KillMode=mixed` and make `TimeoutStopSec` longer than the sum of the wrap-up, grace period, and longest tool stop grace.

```rust
let workflow = Arc::new(builder.build()?);
let _signals = stop_on_signals(
    workflow.cancel_handle(),
    StopRequest::drain("stopped by a signal").wrap_up(Duration::from_secs(90)),
)?;
match workflow.run_agent("worker", "Process the next batch.").await {
    Ok(result) => { /* done */ }
    Err(WorkflowError::Cancelled) => {
        // Stopped: the runs the stop ended are marked, and are not failures.
        let stopped = workflow.result().agent_results.into_iter()
            .filter(|result| result.stopped_by().is_some());
        /* report them, exit, and resume later */
    }
    Err(error) => return Err(error),
}

// The next process, after the redeploy:
let resumed = builder.resume_from(&checkpoint).build()?;
for run in resumed.stopped_runs() {
    resumed.restart(&run, "").await?;
}
```

With one agent the call returns `Cancelled` because finishing that agent ends wrap-up. With multiple agents, check `stopped_by()` even on `Ok` results. An agent that finishes early while others still run returns its result.

### Stopping one agent run

Defined in [workflow/cancel.rs](src/workflow/cancel.rs). `stop_run` applies the graceful stop rules to one agent run. Other runs can continue or start as usual. To retire an agent or switch models, let the old run save its work and report progress before the host starts a replacement.

```rust
// Workflow, and WorkflowCancelHandle
fn stop_run(&self, agent_run_id: Uuid, request: StopRequest, intent: RunStopIntent) -> bool;
fn stop_agent(&self, agent_name: &str, request: StopRequest, intent: RunStopIntent)
    -> Result<Vec<Uuid>, WorkflowError>; // the runs whose stop began

// workflow::stop (re-exported at the root and in the prelude)
enum RunStopIntent { Retire, Relaunch } // Serde: "retire", "relaunch". as_str, Display
impl StopRecord { fn is_retired(&self) -> bool; } // intent == Some(Retire)
fn run_wrap_up_notice(reason: &str, within: Duration) -> String; // the default notice

// WorkflowError
AgentStopped { agent: String, task_id: Uuid, reason: String }
```

`request` is a `StopRequest`, as for `stop`. Its kind and reason are recorded, and its optional wrap-up gives the run time to finish.

1. With `wrap_up(within)`, the stop signal of the run's tool calls fires at once, with the reason `Run stopped ({kind}): {reason}.`. A `StopAwareCommand` creates its stop file, and `wait_for_message` returns `Run stopping.`. At its next turn boundary the run gets the notice (`run_wrap_up_notice`, or the request's `wrap_up_message`), here for `StopRequest::operator("moving it to Opus 5.5").wrap_up(Duration::from_secs(600))`:

   > Your run is being stopped: moving it to Opus 5.5. You have about 600 seconds before you are stopped. Save your progress where your instructions say to keep it, and don't start new long work. Then call complete_task with a summary of where you stopped and what is left, so the work can be picked up from there.

   A `complete_task` call made after the notice reports progress. Completion verifiers don't review it, and the run call returns the result, with `stopped_by` set. Its summary is the report a replacement starts from.
2. If time runs out or you omit wrap-up, the workflow cancels the run within the grace period. The call returns `AgentStopped`. `agent_result(task_id)` has status `Cancelled`, reason `Run stopped ({kind}): {reason}.`, and `stopped_by` set. There's no report. A replacement starts from saved work and the host can inspect `result.task()` for the conversation. A run that finishes just as cancellation arrives returns its result instead. A recovered run still in its saved pause stops immediately.
3. Neither outcome is a failure. `OnWorkflowFailed` doesn't fire, `fail_fast` doesn't stop the other agents, and `run_agents_parallel` returns the stopped run's result in its place. `PostAgentCompletion` or `PostAgentCancellation` fires as usual.

The same stop request and intent apply to delegated runs at every depth. While stopping, the run can't call `run_workflow_agent`. A call already in progress may still start a run. That run inherits the stop. Cancelling the parent cancels them all. To stop a completion review, stop the run under review.

`stop_run` returns `false` without changing anything if the run isn't active, is a review, or the workflow has stopped. It also rejects a second request with wrap-up during an existing wrap-up. A request without wrap-up cancels the run immediately and preserves the first stop record. If the workflow stops during the run's wrap-up, the run gets both notices and keeps its own stop record.

`stop_agent` applies the same rules to all active runs of one agent. An unknown name returns `AgentNotFound`.

A host that waits inside a run's tool call, such as a start hook asking its user, should end its wait when the run is being stopped. `Workflow::run_stopping` says when.

```rust
// Workflow. None when the run isn't running
fn run_stopping(&self, agent_run_id: Uuid) -> Option<RunStopping>;

// workflow::cancel (re-exported at the root and in the prelude)
impl RunStopping {
    fn is_stopping(&self) -> bool;
    async fn stopped(&mut self); // resolves once is_stopping holds
}
```

`is_stopping` becomes true when a run starts stopping, the workflow starts wrap-up, or the workflow stops the run for any reason (including a budget overrun or `fail_fast`). It's also true after the run ends. A run restarted under the same ID has its own stop state.

#### Retire or relaunch

`intent` is saved on the run's `StopRecord` and says what the host means to do with the run:

- `Retire` removes a run from `stopped_runs` and `interrupted_runs`. `restart` returns `BuilderInvalid` and a delegating agent can't use `resume_run`. The host can still call `continue_agent`, `reopen_agent`, or `recover_agent` if it changes its mind.
- `Relaunch` lists the run in `stopped_runs` once its result is recorded. This applies during the workflow and after resume. `restart` can reopen or continue the run even while the previous driver finishes. The agent gets `Your run was stopped (<reason>) while you worked, so you finished early, and it has now been restarted.`, instructions to continue, and the restart note.

With persistence and the task journal enabled, the live checkpoint records the stop immediately in `AgentRunRecord::stopped_by`. A run interrupted during wrap-up has status `Interrupted` with `stopped_by` set, even if the process exits. `stopped_runs` lists it for `Restart::Recover` under `Relaunch` and omits it under `Retire`.

#### Delegated runs

A delegated run belongs to its caller. Stopped alone, it returns its progress report to its caller, followed by a note naming it, and the caller runs on:

> Agent run <id> of agent 'coder' was stopped by the workflow's host (pausing the coder) before it finished: its summary is a progress report that no completion verifier reviewed. You can resume it instead of starting over: call run_workflow_agent with agent "coder", resume_run "<id>" and a prompt telling it what happened and what to do next. It continues its own task.

A delegated run cancelled by its stop fails the caller's call with the `AgentStopped` message and a note that it `was stopped by the workflow's host (<reason>) and did not finish`. For a retired run the note ends `The host retired it, so it can't be resumed.` A retired run the process ended in its wrap-up stays stopped when its caller is recovered, and the call it ran in fails with the same note. `stopped_runs` leaves a delegated run to its caller while the caller can resume it, as after a workflow stop.

#### Replacing an agent

Register the replacement configuration under a new name so the saved run can resume with its original configuration. Stop the old run with wrap-up and `Retire`, then start the new run from the progress report:

```rust
// `worker` is the task running `workflow.run_agent("worker-7", &task)`.
let request = StopRequest::operator("moving it to Opus 5.5").wrap_up(Duration::from_secs(600));
workflow.stop_agent("worker-7", request, RunStopIntent::Retire)?;
let report = match worker.await.expect("the worker's task") {
    Ok(result) => result.summary, // stopped_by() is set when the stop ended it
    Err(WorkflowError::AgentStopped { .. }) => String::new(), // cancelled before it reported
    Err(error) => return Err(error),
};
let prompt = format!("{task}\n\nThe previous worker stopped here:\n{report}");
workflow.run_agent("worker-7-opus", &prompt).await?;
```

Another process stops runs through the [control folder](#the-control-folder) (`runctl stop`).

## Result and event types

Defined in [workflow/result.rs](src/workflow/result.rs). These types are re-exported at the root and in the prelude, and implement Serde `Serialize` and `Deserialize`.

| Type | Public fields or variants |
| --- | --- |
| `AgentRunStatus` | `Completed`, `Failed`, `Interrupted`, `Cancelled`, `WaitingForInput`, `Paused`. `is_paused()` returns true for the last two. `Paused` means the caller must decide on tool approval or error recovery. `Cancelled` follows `arko_agents::TaskState::Cancelled` regardless of the failure text. This covers a workflow stop, driver cancellation after a budget overrun or interruption, and any other `CancelTask` command or middleware decision. |
| `AgentResult` | `agent_run_id: Uuid` identifies the task and `agent_name: String` is the registration name. `status: AgentRunStatus` determines whether `summary: String` holds a completion summary (`Completed`) or is empty. `error: Option<String>` holds a failure, interruption, or cancellation reason, unanswered questions, or a pause description. `stopped_by: Option<StopRecord>` identifies the stop. Both it and `StopRecord::intent` default to `None` when absent and serialize only when set. Struct literals for `StopRecord` must include `intent`. The private `arko_agents::Task` serializes as `task`. Use `AgentResult::of_task(agent_name, task)` to construct a result and then set its public fields. |
| `TaskInfo` | Task metadata without the conversation (`Debug`, `Clone`, Serde, `#[non_exhaustive]`). Fields are `agent_config: AgentConfig`, `initial_task_prompt: String`, `start_time`, `end_time: Option<_>` (`chrono::DateTime<Utc>`, saved to the second), `parent: Option<arko_agents::TaskParent>`, `reconfigured: bool`, `usage: arko_ai::UsageInfo`, `model_calls: usize`, and `latest_request: arko_agents::RequestRecord`. `usage` sums `model_calls` calls via `Task::total_usage`, including cached tokens, costs, and billing kind. `Task::latest_request` identifies the latest completed request in this conversation for prompt cache timing (`Unrecorded` in older checkpoints). |
| `WorkflowResult` | `workflow_run_id: Uuid`, `workflow_name: String`, `metadata: WorkflowMetadata`, `total_cost: f64` (running workflow total in dollars), `cost_ledger: CostLedger`, `agent_results: Vec<AgentResult>` (finalized outcomes, where a continuation replaces the entry with its run ID), `cancellation: Option<Cancellation>` (set once the run is stopped, omitted from JSON when `None` and `None` when absent). |
| `WorkflowEvent` | `timestamp: chrono::DateTime<chrono::Utc>`, `workflow_run_id: Uuid`, `agent_name: String`, `agent_run_id: Uuid`, `event: arko_agents::runtime::event::AgentEvent`. Wraps each broadcast and persisted runtime event. |

`AgentResult` has these methods:

```rust
fn of_task(agent_name: String, task: arko_agents::Task) -> AgentResult;
fn task(&self) -> Result<&arko_agents::Task, WorkflowError>;
fn info(&self) -> &TaskInfo;
fn total_cost(&self) -> f64;
fn total_input_tokens(&self) -> usize;
fn total_output_tokens(&self) -> usize;
fn failure_cause(&self) -> Option<&arko_agents::ErrorRecoveryCause>;
fn failure_kind(&self) -> Option<arko_ai::ErrorKind>;
fn stopped_by(&self) -> Option<&StopRecord>;
```

`of_task` takes the status, summary, and error from the task state and sets `stopped_by` to `None`.

`task` returns the conversation, usage, and runtime state. A failure at a rejected error-recovery pause records the cause in `TaskState::Failed { cause }`. `info` provides task metadata and totals without reading the task. `failure_cause` and `failure_kind` read the task. Failed runs load their tasks with the checkpoint.

When a restored run completed outside wrap-up, the first call to `task` from any thread or clone loads its task file on demand. Clones share the loaded task. An unreadable file returns the same `WorkflowError::Persistence` naming the file on every call. Continuing, reopening, refreshing, or serializing the result also loads the task.

`stopped_by` is the stop that ended the run, when a stop the host asked for did (see [Graceful stop](#graceful-stop) and [Stopping one agent run](#stopping-one-agent-run)). A run stopped alone carries it also when it was interrupted in its wrap-up.

`failure_cause` reports why a `Failed` run paused for error recovery before the policy or caller (`AgentResume::FailAfterError`) rejected recovery. `NonRetryable` means the model request needs new credentials (for example after login expiry or revocation) or a configuration change. The host can restart the agent once or stop and ask the user to sign in without parsing the reason or event log. The method returns `None` for other failures, runs that didn't fail, and older saved runs.

`failure_kind` returns `TaskState::Failed { error_kind }` for classified errors at those pauses. Examples include `Authentication` for a lost login, `Billing` for exhausted credit, `ContextOverflow` for an oversized request, and `InvalidRequest`. See [Error kinds](../docs/arko_ai-guide.md#error-kinds). Use the kind instead of matching text. A lost login affects every run on the credential but a large request affects only one run. Unclassified errors and runs without a recorded failure cause return `None`.

These return task-wide totals, including earlier conversation segments after a continuation. `total_cost` is the billed amount (`UsageInfo::billed()`), which is zero for subscription calls such as ChatGPT OAuth. The workflow total also includes manual and distillation charges, so the sum of task costs need not match the workflow ledger.

## Hooks and human input

Defined in [hooks/mod.rs](src/hooks/mod.rs), [hooks/context.rs](src/hooks/context.rs), [user_input.rs](src/user_input.rs), [runtime integration](src/workflow/engine.rs).

### Hook registration and results

```rust
type HookCallback = Arc<
    dyn Fn(&hooks::context::HookContext) -> HookResult + Send + Sync + 'static
>;
enum HookResult { Continue, Abort(String), Skip, Reject(String) }

// hooks::HookRegistry (also Default)
fn new() -> Self;
fn register(&mut self, point: HookPoint, callback: HookCallback);
fn get(&self, point: &HookPoint) -> Option<&Vec<HookCallback>>;
fn has_hooks(&self, point: &HookPoint) -> bool;
```

Callbacks are synchronous and receive an immutable context. Capture shared state to act on it. `register` appends to a hook point's ordered list. `get` borrows that list and `has_hooks` reports whether it's nonempty.

`Continue` runs the next callback. The first `Skip`, `Reject`, or `Abort` ends the chain at this point. At `PreToolExecution` only, `Skip` and `Reject` also reject the call. `Skip` tells the agent `Skipped by PreToolExecution hook`. Use `Reject(message)` to explain why and what to do instead. To replace tool output, use a tool result interceptor rather than a hook.

`Abort(reason)` at any point stops the whole run with `CancelCause::AbortedByHook { hook_point, reason }`, where `hook_point` is the point's variant name. Running agents are cancelled, and run calls in progress or made later return `AbortedByHook`. On a run that is already stopped, the first cause stands, and its error is returned wherever the abort surfaces. See [Stopping a run](#stopping-a-run). Where the abort surfaces depends on the point:

- At lifecycle points (`PreAgentSpawn`, the `PostAgent*` points, `OnWorkflowPause`, `OnWorkflowResume`, `PostWorkflow`, `OnBudgetWarning` and `OnBudgetExceeded` from `add_manual_cost`, and others), the operation that fired the hook also returns the stop's error. The managed driver ignores the return value of budget hooks fired for automatic usage reports, including usage reported while agents wind down, but an `Abort` from them still stops the run. Budget hooks fired by a distillation charge also turn an `Abort` into an interceptor error.
- At `PreToolExecution`, the call does not run, and the agent ends `Cancelled` with the reason `Workflow aborted by PreToolExecution hook: <reason>`. The run call driving the agent returns `AbortedByHook` with `hook_point` `"PreToolExecution"`. `Skip` still rejects only that call.
- At `PostToolExecution`, and at `OnFreshnessConflict` fired from the execution middleware, the call has run and its result stands. The agent is sent `CancelTask` and ends before its next model request, and the run call returns `AbortedByHook`. The middleware never returns an error for a hook result.
- Hooks fired inside workflow tools (`OnAgentMessage` from `send_message`, `OnFreshnessConflict` from `write_memory`) return a tool error to the agent after the message or write has been made, and the run stops.

The result of `OnWorkflowCancelled` is ignored. Hooks do not roll back work already performed.

### HookPoint variants

| Variant | Trigger and populated context |
| --- | --- |
| `PreWorkflow` | End of a successful `build`, before the workflow is returned. |
| `PostWorkflow` | `finish`, before its checkpoint. |
| `PreAgentSpawn` | Before a run, spawn, or continuation is set up. Not fired once the run is stopped. `agent_name`. For a continuation, also the prior `agent_run_id`. |
| `PostAgentCompletion` | A task finalized as completed. Agent name and run ID. `agent_summary` when nonempty. |
| `PostAgentFailure` | A task finalized as failed. Agent name, run ID, and `error_message`. For a failure at a rejected error-recovery pause, its cause in `metadata["cause"]` (`non_retryable`, `refusal`, `unusable_responses`, …, as `OnAgentPaused` names a pause's cause), and its error kind, when classified, in `metadata["error_kind"]` (`authentication`, `context_overflow`, `billing`, …). |
| `PostAgentCancellation` | A task finalized as cancelled, stopped with the workflow run, stopped by the managed driver (over budget or after an interruption), or cancelled by any other `CancelTask` command or middleware decision. Agent name, run ID, and the task's reason in `error_message`. Cancelled tasks do not fire `PostAgentFailure`. |
| `PostAgentInterruption` | A task finalized as interrupted or in a nonterminal state. Agent name, run ID, and the reason in `error_message`. |
| `OnUserInputRequired` | A task finalized while awaiting user input. Agent name, run ID, and the questions in `error_message`. Not fired when a `UserInputHandler` answers the question. |
| `OnAgentPaused` | Fires once when an approval or recovery decision passes to the caller (`AgentRunStatus::Paused`). Includes agent name, run ID, `error_message`, and `metadata["pause"]` (`"tool_approval"` or `"error_recovery"`). Recovery includes `metadata["cause"]` (for example `"retries_exhausted"` or `"monitor"`) and `metadata["error_kind"]` if classified. Approvals include `metadata["tools"]` with each call's `tool_call_id`, `tool_name`, and `reason`. |
| `PreToolExecution` | Before a tool call executes. Agent name and run ID, `tool_name`, `tool_call_id`, and `tool_params`. `approval_reason` for a call that awaited approval. `Skip` or `Reject(message)` rejects the call. |
| `PostToolExecution` | After a tool call, before result interception. The same fields, plus `tool_result` and `original_tool_result`, both holding the raw output or error text. |
| `PostToolResultInterception` | The managed driver receives an intercepted result. Agent name and run ID, tool name and call ID, the raw output in `original_tool_result`, and the delivered output in `effective_tool_result` and `tool_result`. |
| `OnWorkflowPause` | The pause flag changes from false to true. |
| `OnWorkflowResume` | The pause flag changes from true to false, before paused drivers are woken. |
| `OnWorkflowFailed` | Fires before `run_agent`, `continue_agent`, `resume_agent`, or `run_agents_parallel` returns a failure. Includes `AbortedByHook` but excludes `Cancelled`, `AgentStopped`, `UserInputRequired`, `AgentPaused`, and `VerifierFailed`. Fires at most once per call even for multiple parallel failures. Calls refused after a stop don't fire it. Includes `error_message`, the agent name if available, and the run ID if available for a continuation or resume. |
| `OnWorkflowCancelled` | A `WorkflowCancelHandle` (or `Workflow::cancel` or `Workflow::stop`) cancelled or stopped the run. Fires once, when the run is stopped (after a graceful stop's wrap-up), from the task that stopped it. Its result is ignored. For a graceful stop its metadata has `stop_kind` and `reason`. A hook's abort does not fire it, unless it ends a graceful stop's wrap-up. |
| `OnBudgetExceeded` | Under `Pause` (default), fires when an automatic, manual, or distillation cost pushes workflow spending strictly over the limit. It fires again if a raise restores compliance and spending exceeds the new limit. Under `Cancel`, fires for every such cost while over the limit. `budget_spent` gives the new total. Under either policy a [plan budget](#plan-budgets) report fires it once per crossing strictly above a window limit. Includes `agent_name`, `agent_run_id`, and metadata fields `plan` (`"chatgpt"`, `"claude_code"`, or `null` without a plan), `plan_window` (`"five_hour"` or `"seven_day"`), `plan_points_used`, and `plan_points_limit`. |
| `OnBudgetWarning` | The first recorded cost that brings spending to or above the warning threshold. `budget_spent` is the new total. |
| `OnAgentMessage` | The `send_message` tool queued a message. Sender name and run ID. `metadata["message_id"]`, `metadata["recipient"]`, and `metadata["content"]`. Direct `MessageBus::send` calls do not fire it. |
| `OnFreshnessConflict` | A successful tracked write (a mapped file tool, `write_memory`, or `mark_resource_dirty`) made another actor's read stale. Fires once per stale reader. The reader's `agent_name` and `agent_run_id`, `metadata["resource"]` (the `ResourceId` in debug form, or `memory:<tier>`), and `metadata["writer"]` (the writer's agent name). A blocked write does not fire it. Its former name, `"OnMesiConflict"`, still deserializes to this variant. |

### HookContext fields

`hooks::context::HookContext` has these public fields. Optional fields are set only at the points listed above.

| Field | Type | Meaning |
| --- | --- | --- |
| `timestamp` | `chrono::DateTime<chrono::Utc>` | Hook invocation time. |
| `hook_point` | `HookPoint` | Current lifecycle point. |
| `workflow_run_id` | `Uuid` | Workflow run identity. |
| `workflow_name` | `String` | Configured name. |
| `agent_run_id` | `Option<Uuid>` | Task identity, when available. |
| `agent_name` | `Option<String>` | Agent registration name, when available. |
| `tool_name` | `Option<String>` | Tool being observed. |
| `tool_call_id` | `Option<Uuid>` | Specific tool invocation. |
| `tool_params` | `Option<HashMap<String, Value>>` | Tool input parameters. |
| `tool_result` | `Option<String>` | Tool output relevant to this point. |
| `original_tool_result` | `Option<String>` | Raw output before interception. |
| `effective_tool_result` | `Option<String>` | Output after interception. |
| `agent_summary` | `Option<String>` | Nonempty completion summary. |
| `approval_reason` | `Option<arko_agents::ApprovalReason>` | Why the call awaited approval, for a call that did, at `PreToolExecution` and `PostToolExecution`. |
| `error_message` | `Option<String>` | Error, reason, or questions. |
| `budget_spent` | `f64` | Workflow dollars spent. |
| `budget_limit` | `Option<f64>` | Configured workflow limit. |
| `metadata` | `HashMap<String, Value>` | Point-specific data, such as `resource` and `writer` for `OnFreshnessConflict`. `message_id`, `recipient`, and `content` for `OnAgentMessage`. `pause` and `cause` or `tools` for `OnAgentPaused`. |

### UserInputHandler and UserInputRequest

```rust
pub trait UserInputHandler: Send + Sync {
    async fn respond(&self, request: UserInputRequest) -> Result<String, String>;
    async fn asked(&self, request: UserInputRequest) -> Result<Option<String>, String>; // default: respond
    fn open_questions(&self, agent_run_id: Uuid) -> Option<Vec<AskedQuestion>>;       // default: None
    fn question_numbers(&self, agent_run_id: Uuid, agent_name: &str, count: u32) -> Option<u32>; // default: None
    fn questions_recorded(&self, agent_run_id: Uuid, agent_name: &str, asked: &[AskedQuestion], wait: bool); // default: nothing
}
```

Pass an `Arc<dyn UserInputHandler>` to `user_input_handler`. If the agent waits for an answer, `respond` supplies the user's response. An `Err` string ends the invocation with `WorkflowError::Channel`.

`UserInputRequest` contains `workflow_run_id: Uuid`, `agent_run_id: Uuid`, `agent_name: String`, `questions: String` (text with IDs, choices, and defaults), `asked: Vec<AskedQuestion>` (numbered questions), `wait: bool`, and `context_arrived: ContextSignal`. The signal fires when a note, waking mail, or other context arrives during `respond`. It never fires when `wait` is false.

With `async_questions` and `wait: false`, the agent continues while the workflow calls `asked` in the background. `Ok(Some(answer))` delivers the answer to the mailbox under "About your questions q1 and q2:". Without a handler, the mailbox receives a note that no one can answer. A late answer wakes an idle run like a report (`NewsWaiting`). Both `run_id` and `caller_run_id` identify that run and `handle` is empty.

A host that collects answers itself returns `Ok(None)`, delivers answers as notes formatted with `arko_agents::questions`, and lists unanswered questions in `open_questions`. Handovers and Claude Code compaction repeat those questions. Even after a synchronous answer, questions in that list stay open. Claude Code waits only at the end of the turn that asked and skips questions no longer listed by then.

`question_numbers` assigns the first question number for each request in sequence to keep IDs unique across concurrent runs. `questions_recorded` notifies the handler as the runtime records each request, before the agent continues. This keeps `open_questions` current even for an immediate handover. A subagent asking its lead always waits and uses neither callback.

For a synchronous question without a handler, the managed driver suspends the task on `ask_user` and returns `WorkflowError::UserInputRequired { agent, task_id, questions }`. To answer, take the matching `WaitingForInput` result from `workflow.result().agent_results` and pass it with the answer to `continue_agent`. With persistence, checkpoints include the suspended result and its task, so it can also be continued after `resume_from`.

## Workflow services and custom tools

Defined in [services/mod.rs](src/services/mod.rs), [builder integration](src/workflow/mod.rs).

`WorkflowServicesConfig` (`Debug`, `Clone`, `Default`) configures agent-callable delegation. Build it with `Default` and the setters below (its public fields can be read and assigned afterwards). It has a private field, so a struct literal, `..Default::default()` included, doesn't compile outside the crate:

| Field | Type | Default and meaning |
| --- | --- | --- |
| `allowed_callers` | `HashSet<String>` | The agents offered `run_workflow_agent`. Empty by default, which means none unless `all_callers` is set. |
| `allowed_targets` | `HashSet<String>` | The agents a caller may run, independent of the caller list. Empty by default, which means none unless `all_targets` is set. |
| `all_callers` | `bool` | Opt-in, `false` by default. Every agent is a caller, except completion-verifier agents. |
| `all_targets` | `bool` | Opt-in, `false` by default. A caller may run every agent, except itself and completion-verifier agents. |
| `max_active_calls` | `NonZeroU32` | `DEFAULT_MAX_ACTIVE_CALLS`, 4. Limit on simultaneous service calls, including nested delegation. |
| `unlimited_active_calls` | `bool` | Opt-in, `false` by default. No limit on simultaneous calls (`max_active_calls` is ignored). |
| `queue_active_calls` | `bool` | Opt-in, `false` by default. A call over `max_active_calls` waits until a call ends, instead of failing. |

```rust
// WorkflowServicesConfig
fn allow_caller(self, agent: impl Into<String>) -> Self;
fn allow_target(self, agent: impl Into<String>) -> Self;
fn allow_all_callers(self) -> Self;
fn allow_all_targets(self) -> Self;
fn max_active_calls(self, max: u32) -> Self;
fn unlimited_active_calls(self) -> Self;
fn queue_active_calls(self) -> Self;

// WorkflowServices: Clone
fn is_allowed(&self, caller: &str) -> bool;
fn is_target_allowed(&self, caller: &str, target: &str) -> bool;
async fn run_agent(&self, caller: &str, agent_name: &str, prompt: &str)
    -> Result<AgentResult, WorkflowError>;
```

Use `allow_caller` and `allow_target` for explicit permissions. The opt-ins exclude completion verifiers and prevent a caller from targeting itself. Explicit permissions still apply. For example, a named caller also listed as a target may run itself. The `agent` parameter lists each permitted target and its role.

`build` rejects unregistered callers or targets. `max_active_calls(0)` fails the build with `max_active_calls needs at least 1. The default is 4`. The field itself can't hold zero.

`WorkflowServices` has no public constructor. After enabling services, call `workflow.context().workflow_services.get()`. It holds a weak reference to the context and returns `Channel` after the workflow is dropped.

`run_agent` checks the caller and target policies, then runs the target with the workflow's shared memory, budget, hooks, persistence, and completion verifiers. Once the run is stopped, it returns the stop's error. A disallowed caller or target returns `BuilderInvalid`. Reaching the active-call limit returns `Channel` immediately, or with `queue_active_calls` waits until a call ends (waiting calls go on in no set order). `caller` is a host-supplied identity, not authentication. Apart from the active-call limit, there is no call-depth or cycle limit.

`Task::parent` records the caller's task ID and `tool_call_id`. The tool uses `recovery_mode` `Resume`. When a caller recovers after a crash, each open call looks for the run it started:

- A completed run returns its summary without running again.
- An interrupted run recovers its own open calls recursively. The caller waits for the result. If another recovery is already in progress, the caller waits for the recorded outcome instead of running it twice.
- A run that ended otherwise returns its error.
- If no run was saved, the target runs now. The workflow saves a run before its first tool call, so an unsaved run can't have executed one.

Recovery checks caller and target permissions again. The call counts toward `max_active_calls` but can't be refused for exceeding it because it was admitted before the crash.

### Unfinished runs are named, and can be resumed

When `run_workflow_agent` fails with a run unfinished, the error identifies the run and explains how to resume it. This applies after an interruption, an error pause, a wait for an answer, or cancellation by a [graceful stop](#graceful-stop) or `cancel`. For example, a budget can block recovery. A Claude Code caller receives the same message in the opening note of its resumed session. Without permission to run the agent, the caller learns that the host must recover it.

An example error is `Agent run <id> of agent '<agent>' was interrupted and did not finish. You can resume it instead of starting over: call run_workflow_agent with agent "<agent>", resume_run "<id>" and a prompt telling it what happened and what to do next; it continues its own task.`

Set `resume_run` to a run ID and `prompt` to the message for the resumed run. The caller must have started the run of `agent` unless it's orphaned. Once the parent ends or answers the call, any caller allowed to run that agent can resume it. The new parent link points to the resuming call for recovery after a crash.

| Status | Delivery |
| --- | --- |
| `Interrupted` | Recover from the last save, settle open calls, and add the message as a `# Workflow context update` user message after the results. |
| `Completed` or `WaitingForInput` | Continue with the prompt as the next user message. |
| `Paused` after an error | Continue with the prompt as the note. |
| `Cancelled` (for example under `BudgetExceededPolicy::Cancel`) | Reopen as with `Workflow::reopen_agent` and deliver the message after the reopening note. |

The tool explains its refusal for unknown IDs, mismatched agents, host-started runs, or runs another caller can still resume. It also refuses active runs, tool approval pauses, failures, and runs superseded after a restart. `resume_run` counts toward `max_active_calls` and is subject to the same limit as new calls.

The tool and parameter constants are `services::RUN_WORKFLOW_AGENT_TOOL_NAME: &str = "run_workflow_agent"` and `services::RESUME_RUN_PARAMETER: &str = "resume_run"`.

| Tool | JSON parameters | Output |
| --- | --- | --- |
| `run_workflow_agent` | Required `agent: string` (an allowed target) and `prompt: string` (a bounded task, or with `resume_run` the message to the resumed run). Optional `resume_run: string` (`RESUME_RUN_PARAMETER`), the ID of an unfinished run of `agent` to resume instead of starting one (see above). The `agent` parameter's description names the allowed targets with their role descriptions (every registered agent when no target is restricted). It depends only on the configuration. | The target's completion summary, after any configured verification. For a run that completed after a [graceful stop](#graceful-stop)'s wrap-up notice (unreviewed), the summary followed by the note naming the run. A missing string parameter is a `MissingParameter` error, a `resume_run` that is not a UUID a `ParameterValidation` error. Workflow failures become `ExecutionFailed`, followed by the note naming the run the call ran when it did not finish. Not batch-safe. |

Custom domain tools implement `arko_agents::tool::Tool` and are registered with `global_tool` or `agent_tool`, which also add their names to the receiving agents' available tools. Use a `ToolResultInterceptor` to transform output and the freshness APIs to record custom resource effects. These traits are defined and documented in `arko_agents`.

## Background subagents

Defined in [subagents/mod.rs](src/subagents/mod.rs), [board](src/subagents/board.rs), [tools](src/subagents/tools.rs), [workspaces](src/subagents/workspace.rs).

Enable `WorkflowBuilder::subagents(SubagentsConfig)` to let workflow services callers start their targets in the background. `start_agent` immediately returns a short run ID (`r1`, `r2`, ...). The caller (the lead) keeps working and gets the report at its next turn boundary. `WorkflowServicesConfig` determines callers and targets. The build fails if you set `subagents` without `workflow_services`.

Each subagent has its own `SubagentRecord::run_id`. Its costs enter the workflow ledger and its task and result are saved normally. Subagents follow the workflow's budget, approval, and recovery policies. The same hooks, notes, and verifiers apply. Because it runs outside the lead's tool calls, it can keep working after a host-driven lead stops or finishes. Use `resume_subagents` to relaunch subagents. `interrupted_runs()` and `stopped_runs()` omit them.

### `SubagentsConfig`

`SubagentsConfig` (`Clone`, `Default`) is built with `Default` and the setters below. Its fields are public.

| Field | Type | Default and meaning |
| --- | --- | --- |
| `max_running` | `Option<NonZeroUsize>` | `DEFAULT_MAX_RUNNING`, 4. Workflow-wide limit. Excess starts and restarts queue in arrival order until a run ends. `None` (`unlimited()`) removes the cap. A subagent waiting for its own subagents in `wait_for_agents` releases its slot so they can start. When waiters wake, the total can exceed the cap by the number that woke. |
| `max_depth` | `u32` | 1. A run may start subagents while its depth is below this. A host's run has depth 0 and its subagents depth 1, so by default subagents start none and aren't offered `run_workflow_agent`. |
| `peer_messages` | `bool` | `true`. The lead may let its subagents message each other (`start_agent`'s `peers` and `group`, `link_agents`). |
| `max_peer_messages` | `u32` | `DEFAULT_MAX_PEER_MESSAGES`, 20. Messages two subagents may send each other between two of their lead's messages to either of them. Over it, `message_agent` is refused and says to ask the lead. |
| `copy_peer_messages_to_lead` | `bool` | `false`. The lead gets a copy of each message its subagents send each other. A copy ends no wait and wakes no one. |
| `workspaces_anywhere` | `bool` | `false`. By default `workspace` on `start_agent` must lie within the caller's working directory after arko_agents resolves symbolic links. Set this to `true` to allow any directory. |
| `offer_blocking_tool` | `bool` | `true`. Callers are offered `run_workflow_agent` too. |
| `questions_to_lead` | `bool` | `true`. Route `ask_user` to the lead as `MailKind::Question`. Its next message answers the question. A note, host or peer message, or other waking context can also end the wait so the subagent reads it at the next step. The subagent waits regardless of `async_questions`. Set to `false` to use the workflow's `UserInputHandler` instead. |
| `workspace_provider` | `Option<Arc<dyn WorkspaceProvider>>` | None. Creates and removes isolated workspaces. With one, `start_agent` offers `isolated` and `stop_agent` offers `remove_workspace`. |
| `hook` | `Option<Arc<dyn SubagentHook>>` | None. Adjusts a subagent's `AgentConfig` as it starts. |
| `start_parameters` | `Vec<arko_agents::ToolParameterDefinition>` | Empty. The host's own `start_agent` parameters, whose values reach the hook. |
| `max_failed_requests` | `Option<u32>` | `None`, no cap. A subagent fails as soon as this many of its model requests have failed in a row. The agent's own retries count, and so do its waits for rate limits and overloaded errors. A model response resets the count, and it starts again when the run is resumed or continued. The subagents of a failed subagent stop with it. It never applies to a run the host drives. |

```rust
// SubagentsConfig
fn max_running(self, max: usize) -> Self;          // at least 1
fn unlimited(self) -> Self;
fn max_depth(self, depth: u32) -> Self;
fn peer_messages(self, enabled: bool) -> Self;
fn max_peer_messages(self, max: u32) -> Self;
fn copy_peer_messages_to_lead(self, enabled: bool) -> Self;
fn workspaces_anywhere(self) -> Self;
fn offer_blocking_tool(self, enabled: bool) -> Self;
fn questions_to_lead(self, enabled: bool) -> Self;
fn max_failed_requests(self, max: u32) -> Self;
fn workspace_provider(self, provider: Arc<dyn WorkspaceProvider>) -> Self;
fn hook(self, hook: Arc<dyn SubagentHook>) -> Self;
fn start_parameter(self, parameter: ToolParameterDefinition) -> Self;

// The hook, also implemented by closures of the same signature
#[async_trait]
trait SubagentHook: Send + Sync {
    fn prepare(&self, request: &StartRequest, config: &mut AgentConfig) -> Result<(), String>;
    async fn prepare_start(&self, request: &StartRequest, config: &mut AgentConfig, call: &StartCall) -> Result<StartOutcome, String> { ... } // defaulted to prepare
    fn describe(&self, record: &SubagentRecord) -> Option<String> { None }   // defaulted
    fn report_note(&self, record: &SubagentRecord, result: Option<&AgentResult>) -> Option<String> { None } // defaulted
    fn offers_start_tools(&self, record: &SubagentRecord) -> bool { true }    // defaulted
}
```

`build` rejects duplicate start parameters and the built-in names `agent`, `task`, `workspace`, `isolated`, `peers`, and `group`.

- `StartRequest` (`Debug`, `Clone`, `PartialEq`, Serde) has `workflow_run_id`, `run_id`, `handle`, `agent`, `caller_run_id`, `caller_agent`, `task`, and `parameters: BTreeMap<String, Value>`. The map holds the host parameters supplied by the call.
- `StartCall` (`Debug`, `Clone`, `Default`, `#[non_exhaustive]`) carries the live call's `tool_call_id`, `call_id`, `stop` (`StopSignal`), and `context_arrived` (`ContextSignal`). Use `StartCall::from_task_context` to build it.

For live `start_agent` calls the workflow calls `prepare_start` before creating a workspace. It defaults to `prepare`. The host can await approval and wake on `call.stop` or `call.context_arrived`. `start_agent` bypasses the default host tool timeout (`uses_host_timeout` is false).

- `Ok(StartOutcome::NotStarted(text))` releases the claimed handle and returns `text` without starting the subagent or failing the call.
- `Err` rejects the start with a tool error.
- During resume and handover the workflow calls synchronous `prepare` for each saved subagent. It can then compare the saved and prepared configurations without waiting for a person.

`offers_start_tools` controls access to `start_agent`, `list_agents`, `stop_agent`, `link_agents`, and `run_workflow_agent`. By default each subagent of a caller gets those tools below `max_depth`. With `false`, it keeps `message_agent` and `wait_for_agents` with instructions for a run with a lead but no subagents. An attempted start returns `You can't start agent runs. Do the work yourself, or tell your lead what you need with message_agent.`

The workflow checks only subagent runs, not host-driven ones. Decide from the record's `parameters` and `depth`. The answer must stay the same whenever the workflow sets up tools for that record (start, continuation, reconfiguration, recovery, or resume).

Both of these hooks are optional. The workflow holds no lock while calling them and adds no text if they panic.

- `describe` can report the model and its cost. Its text appears at the end of the `start_agent` result and under the task in `list_agents`. The workflow calls it each time.
- `report_note` can report usage. Its text follows a blank line at the end of a finish, failure, or stop notification, including for an active run restored from a checkpoint. The workflow trims the text and ignores blank output. The hook runs at the end of a run. `record` describes the final state and `result` gives the recorded result if available. Use `AgentResult::info().usage` without loading the task. The hook can't rely on the workflow during restore because it's still being built.

### Tools

The tool name constants are `subagents::START_AGENT_TOOL_NAME` and the like, all in `SUBAGENT_TOOL_NAMES`. While `subagents` is set, global tools may not use these names.

| Tool | Offered to | JSON parameters | Output |
| --- | --- | --- | --- |
| `start_agent` | Callers below the depth limit | Required `agent` (a target) and `task` (the whole task). Optional `workspace` relative to the caller's directory, `isolated: bool` with a provider, `peers` and `group` with peer messages enabled, and host start parameters. | ``Started r1 (agent `worker`).`` or `Queued r2 ...` above the cap. Includes workspace, contact instructions, and current group members. See below for validation. |
| `message_agent` | Callers and subagents | Required `to` (`lead`, a short ID such as `r1`, or a run UUID) and `message`. | Reports who will read the message at their next step or which run it continued or restarted. Only the sender's lead, subagents, and linked peers can receive messages. The tool refuses messages over the peer cap or to a run that can't continue (closed, retired by the host, or failed with an error a message can't resolve). |
| `wait_for_agents` | Callers and subagents | Optional `runs` (comma-separated IDs of the caller's runs or linked peers, default all the caller's runs), `all: bool`, and `timeout_seconds`. Other IDs fail immediately. | Reports and messages in arrival order after a status line listing active runs. See limits and wake conditions below. Recovery repeats the call. |
| `list_agents` | Callers | None. | Each run's ID, agent, state, time in that state, workspace and branch, task, report or error once finished, peers, unread messages, and cost so far. Includes queue position or the subagents a run is waiting for (`running (waiting for r5, r6)`). Recovery repeats the call. |
| `stop_agent` | Callers | Required `run`. Optional `reason` and `remove_workspace: bool` (with a provider). | Stop a queued run before it starts or give a running subagent two minutes to save progress and report (`StopRequest::operator`, `Relaunch`). The lead gets the report as stop news. Active descendants stop too and the result names them. See below for workspace removal. |
| `link_agents` | Callers, with peer messages on | Required `runs`, two or more ids. | The runs may now message each other. |

The `start_agent` description lists the caller's targets and their roles. Set `peers` to comma-separated run IDs or `all`. IDs outside the caller's runs are rejected with a suggestion to use `link_agents` or `group`. Runs started in the same named `group` can message one another regardless of start order. Active and queued members learn the ID of each new member.

`start_agent` explains its refusal for unknown or disallowed agents, empty tasks, a stopping caller or workflow, and provider or hook errors. It also rejects nonexistent or disallowed workspaces and combining `workspace` with `isolated`.

The initial prompt starts with the task. It identifies the run (`rN`) and its lead, explains how to message and wait for the lead, and gives the working directory with any isolated workspace `description`. It asks for a report under about 16 KB with longer details in a file.

`wait_for_agents` returns when a selected run ends (all selected runs with `all`), a message or question arrives, the run or workflow stops, or the timeout expires (`Nothing new in N s.`). The agent's `wait_for_message` timeout is the upper bound. The model can shorten it. Notes and other incoming context except `workflow-context` notices also end the wait (`An update for you arrived while you waited. It follows. Wait again if you still need to.`). Moving the wait to the background returns `The user ended this wait so you can go on with other work. Reports and messages from your agent runs reach you as notes as they come.`

Claude Code previews results over 50,000 characters. To avoid that preview, the workflow limits Claude Code results to about 40,000 bytes. A full result ends the wait and names the senders of any remaining mail. That mail stays queued for the next context update or wait. For a single oversized report the result includes the beginning, file, and line to continue reading. Other agents get each item whole.

With `remove_workspace`, `stop_agent` waits for the run to end, saves it as `Closed`, and asks the provider to remove the workspace. A failed removal leaves the run unchanged. If saving fails or the caller drops the call before the save, the run stays unchanged and the provider isn't asked. Closed runs reject messages, host continuations, resumes, and recovery (`BuilderInvalid` for host calls) even after workflow resume. You can still request a report because that run can call only the report tool.

A subagent can't normally report with active or queued subagents. `complete_task` tells it which runs remain and how to proceed, for example `Your agent runs r2 (running) and r3 (queued) haven't finished. Wait for them with wait_for_agents, or stop the ones you don't need with stop_agent, then report again.`

From the third refusal the message includes the remaining count. After five consecutive refusals, the next `complete_task` succeeds. An intervening tool call resets the count. The workflow stops remaining subagents and appends a notice to the report for the lead (`It finished while r2 was still working, so r2 was stopped.`). During a stop or workflow wrap-up the run can report immediately. A host-driven run can end its turn with subagents still active.

### Mail and delivery

Each run has a mailbox. `MailItem` contains `id: u64`, `to` (run ID), `from: MailSender` (`Run(Uuid)` or `Host`), `kind: MailKind` (`Report`, `Failed`, `Stopped`, `Message`, `Question`, or `Copy`), `heading`, `body`, `at`, `delivered_at`, `file`, `resent`, and `withheld`. `text()` returns `[mail N] heading`, a blank line, the body, a blank line, and `[end of mail N]`.

`Task::holding` checks for `mail:N` in conversation or pending records. A tool result with both markers also counts. For older tasks without IDs the workflow looks for both markers in one message. A truncated item can therefore arrive again. `resent` marks mail sent again because the task didn't hold it at the end of the run. `withheld` marks mail from a detached subagent kept only for the host.

The first applicable delivery method wins:

1. A `wait_for_agents` call waiting for it returns it whole (as far as the result has room, for an agent in Claude Code).
2. A running recipient gets mail at its next turn boundary in `# Workflow context update`. Each update includes up to about `UPDATE_MAX_MAIL_BYTES` (48 KiB), oldest first. The rest waits for the next boundary. An item over `MAX_MAIL_BYTES` (16 KiB) appears as an excerpt with the path to the full text (`<checkpoint_dir>/subagents/mail-N.md` with persistence, otherwise in the temporary directory). Claude Code hooks take up to 9,500 bytes at a time. Longer items span multiple hooks. See the [arko_agents guide](../docs/arko_agents-guide.md).
3. Otherwise mail waits. A finished subagent continues its conversation and gets the item at the first turn boundary. Only the lead's mail restarts a stopped, failed, or interrupted subagent. For a host-driven run the workflow sends `SubagentEventKind::NewsWaiting`. The host can continue the run (for example with `continue_agent`) to receive the news at the first turn boundary or collect it with `take_news`.

If a run ends before its task holds delivered mail, the workflow delivers that mail again on the next turn or to the host. Mail arriving as a subagent completes continues the run and produces another report. A retired run (`RunStopIntent::Retire`) can't restart.

A stop notification identifies the run and explains why it stopped:

- `you stopped it: <reason>` for the lead's `stop_agent`
- `the workflow's host stopped it (<reason>)` for `Workflow::stop_run`
- `it was stopped with the workflow (<reason>)` for a workflow stop
- `its lead r1 was stopped`, `its lead r1 ended`, `its lead's conversation was cut back to before it started`, or `its lead r1 isn't running` after a resume without the lead

Stop news doesn't start a turn for an idle lead. Stop and failure notifications name subagents stopped at the same time (`Its workers r2 and r3 stopped with it.`).

### Workspaces and isolation

Set `workspace` on `start_agent` to choose a working directory, as you would with `RunOptions::workspace` for a host run (see [Run, continue, and spawn](#run-continue-and-spawn)). Tools run there, path checks allow the directory, and the task records it. With `isolated: true`, the `WorkspaceProvider` creates a workspace for the run. `SubagentRecord::isolated` saves it for later messages, restarts, and resumes.

```rust
#[async_trait]
trait WorkspaceProvider: Send + Sync {
    async fn create(&self, request: &WorkspaceRequest) -> Result<IsolatedWorkspace, String>;
    async fn remove(&self, workspace: &IsolatedWorkspace) -> Result<(), String>;
}

// GitWorktreeProvider: a worktree per subagent, at <folder>/<id> on branch <prefix><id>
fn new(folder: impl Into<PathBuf>) -> Self;          // branch prefix "arko/"
fn branch_prefix(self, prefix: impl Into<String>) -> Self;
```

`WorkspaceRequest` (`Debug`, `Clone`, `PartialEq`, `Eq`) has `workflow_run_id`, `run_id`, `handle`, `agent`, `caller_run_id`, and `base` (the caller's working directory).

Use `IsolatedWorkspace::at(path)` to construct an `IsolatedWorkspace` (`Debug`, `Clone`, `PartialEq`, `Eq`, Serde). `path` must be an existing working directory. The optional fields are `root` (the workspace root if `path` lies below it), `repository`, `branch`, `base_commit`, and `description` (what the subagent learns about its workspace).

`GitWorktreeProvider` creates worktrees one at a time. It checks out the caller's `HEAD` on a new branch and puts the subagent in the same relative subdirectory. If the caller is in a worktree, the new worktree starts from that checkout. Both record the main repository in `repository` so the child worktree can outlive its parent.

For a separate git directory (a submodule or `--separate-git-dir`), the provider records the working tree for callers in it and the git directory for callers in linked worktrees. If an older record names a removed worktree, removal uses the repository the worktree points to.

`<id>` is the short run ID. If an earlier workflow left the folder or branch, the provider adds a suffix such as `r1-2`. Removing a worktree preserves its branch. Git refuses removal with uncommitted changes.

Provider commands clear `GIT_NAMESPACE` and every variable listed by `git rev-parse --local-env-vars`, including `GIT_DIR`, `GIT_INDEX_FILE`, `GIT_WORK_TREE`, `GIT_COMMON_DIR`, and `GIT_CONFIG_PARAMETERS`. This keeps commands in the requested directories even if a Git hook or `git rebase -x` started the host from another repository.

### Records, events, and host methods

`SubagentRecord` (`Debug`, `Clone`, Serde) groups these fields:

- Identity and caller: `run_id`, `handle`, `agent`, `caller_run_id`, `caller_agent`, and `depth`.
- Task and workspace: `task`, `workspace`, `isolated`, and `parameters`.
- Messaging: `peers`, `all_peers`, `group: Option<String>` (assigned by the lead), and `asking` (waiting for the lead to answer).
- Lifecycle: `state: SubagentState`, `created`, `since` (when the current state began), `report`, and `error`.
- `pending: Option<PendingLaunch>` records how a queued run starts (`Start { prompt }` or `Resume { message }`).
- `stopped_by_caller` and `stop_requested: Option<StopRecord>` track stops. An accepted request stays until the launch ends, including during startup. `detached` marks a run removed from the lead's conversation by a cut.

`SubagentState` is `Queued`, `Running`, `Finished`, `Failed`, `Stopped`, `Interrupted` (workflow stopped during execution), or `Closed` (workspace removed). `is_active()` returns true for `Queued` and `Running`.

`SubagentEvent` (`Debug`, `Clone`, Serde) has `timestamp`, `workflow_run_id`, `run_id`, `handle`, `agent_name`, `caller_run_id`, `caller_agent`, and `kind: SubagentEventKind`. Event kinds are `Queued`, `Started`, `Resumed`, `Finished { summary }`, `Failed { error }`, `Stopped { reason, by_caller }`, `Message { mail_id, from, to }`, `Delivered { to, mail_ids }`, `NewsWaiting { mail_ids }` (for inactive runs), and `WorkspaceRemoved`.

Event log records include `"subagent": true` and the event fields. Ordering relative to `WorkflowEvent` isn't guaranteed. The same items can trigger `NewsWaiting` more than once. Check `MailItem::resent` in `pending_news` for earlier delivery.

| `Workflow` method | Purpose |
| --- | --- |
| `subagents(&self) -> Vec<SubagentRecord>` | Every subagent of the run, in start order. |
| `active_subagents(&self) -> Vec<SubagentRecord>` | The subagents running or queued. A host that runs to the end (a one-shot command) waits until this is empty and no news is pending. |
| `stop_subagent(&self, run_id: Uuid, request: StopRequest) -> bool` | Stops a queued or running subagent and sends its lead stop news. Queued runs stop before they start. Running runs use the request with intent `Relaunch`, and a later message from the lead can restart either. The subagent's own active subagents, and theirs in turn, are stopped with it, with the same kind and wrap-up. Returns whether the stop changed. |
| `subscribe_subagents(&self) -> broadcast::Receiver<SubagentEvent>` | The events above. |
| `pending_news(&self, agent_run_id: Uuid) -> Vec<MailItem>` | The mail for a run it hasn't received, oldest first. |
| `take_news(&self, agent_run_id: Uuid) -> Vec<MailItem>` | Takes that mail out of the mailbox, for a host that puts it in its own message to the run. |
| `resume_subagents(&self) -> Vec<String>` | After `resume_from`, relaunch subagents active or queued when the workflow stopped and return their IDs. A subagent that doesn't restart can wait for a message from its lead. If the lead is itself a subagent and neither active nor relaunched, the workflow stops the child instead and notifies the lead (`its lead r1 isn't running`). |
| `transfer_subagents(&self, from: Uuid, to: Uuid) -> usize` | Run `from`'s subagents, and its pending mail, become run `to`'s (a new conversation of the same lead). Returns how many. |
| `set_max_failed_requests(&self, max: Option<u32>)` | Changes `max_failed_requests` while the workflow runs. A running subagent gets the new cap at its next failed request, counting the ones it has had in a row already. Needs `subagents(...)` on the builder. |
| `notes_given(&self, agent_run_id: Uuid) -> u64` | The number of the newest [note](#operator-notes) the run has been given (`NotesHandle::given` too). |

To stop a lead the host drives while its subagents go on, stop its run (`stop_run`). A subagent that ends in any way but with the workflow stops its own active subagents, with a two-minute wrap-up, since they would report to a run that is gone. `Workflow::stop` and `cancel` stop the subagents too. Dropping the `Workflow` aborts their drivers.

### Read receipts

Each context update a run receives is reported with `AgentEvent::ContextInjected { ids, bytes }` (arko_agents), through `subscribe_events`. The ids name what it held, `note:N` for an operator note, `mail:N` for a mailbox item, and `message:<uuid>` for a bus message.

### Persistence

`WorkflowState::subagents` holds a `SubagentsSnapshot` with `runs`, `mail`, `last_handle`, `last_mail`, and `peer_counts`. Missing fields take their defaults. Both regular and live checkpoints save these records. On resume, the saved result determines whether an active run becomes `Finished`, `Stopped`, `Failed`, or `Interrupted`. If a finished run's report is missing, the workflow posts it.

A lead's saved task includes mail delivered before the save. Later mail arrives again on resume. At the end of a run, mail already in its task leaves the mailbox. If saving that task fails and the process exits before a later save, the restored task lacks the mail and it isn't delivered again. This applies to every run, including a requested report.

## Shared context

Defined in [context/mod.rs](src/context/mod.rs). `context::SharedContext`, returned by `Workflow::context`, exposes the public fields below and the messaging methods listed with the `messaging` field. It has no public constructor. The lock-protected fields expose live workflow state. Prefer the `Workflow` methods where they add hooks, notifications, or accounting.

| Field | Type | Purpose |
| --- | --- | --- |
| `workflow_run_id` | `Uuid` | Persistent or ephemeral run identity. |
| `workflow_name` | `String` | Workflow name. |
| `workflow_metadata` | `WorkflowMetadata` | Discovery metadata. |
| `workspace` | `PathBuf` | Shared working directory. |
| `budget` | `BudgetManager` | Ledger and limits. |
| `durable_store` | `Option<Arc<durable::DurableStore>>` | Present when persistence is configured. |
| `memory` | `memory::MemoryStore` | Shared tier store. |
| `messages` | `messaging::MessageBus` | Queued and live messaging. |
| `messaging` | `Option<messaging::MessagingPolicy>` | Whom each agent may message with `send_message`. `None` when messaging is disabled. `fn message_recipients(&self, agent_name: &str) -> Vec<String>` returns an agent's permitted recipients, sorted by name (empty when disabled). `fn recipient_statuses(&self, agent_name: &str) -> Vec<(String, AgentStatus)>` pairs them with their current statuses, and `fn recipient_status(&self, agent: &str) -> AgentStatus` returns one agent's status (`NotStarted` for an unknown name). `fn message_senders(&self, agent_name: &str) -> Vec<String>` returns the agents that may message it, sorted by name (empty when disabled). An agent with any is offered `wait_for_message`. |
| `resource_tracker` | `Option<freshness::ResourceTracker>` | Context freshness tracker. |
| `hooks` | `Arc<hooks::HookRegistry>` | Registered callbacks. |
| `agent_configs` | `HashMap<String, AgentConfig>` | Agent configurations keyed by registration name, as registered. `Workflow::set_agent_skills` changes an agent's skills after that, and this map doesn't show it. |
| `global_tools` | `Vec<Arc<dyn arko_agents::tool::Tool>>` | Tools for every agent. |
| `agent_tools` | `HashMap<String, Vec<Arc<dyn arko_agents::tool::Tool>>>` | Agent-specific tools. |
| `agent_results` | `RwLock<Vec<AgentResult>>` | Finalized results, including suspended and failed runs. |
| `global_interceptors` | `Vec<Arc<dyn ToolResultInterceptor>>` | Global interceptor chain. |
| `agent_interceptors` | `HashMap<String, Vec<Arc<dyn ToolResultInterceptor>>>` | Per-agent chains. |
| `interception_failure_policy` | `InterceptionFailurePolicy` | Interceptor error handling. |
| `completion_verifiers` | `Vec<verification::CompletionVerifierConfig>` | Completion gates in order. |
| `verification_attempts` | `Mutex<HashMap<(Uuid, String), (u32, u32)>>` | `(minor, major)` rejection counts per target task and verifier name. |
| `verification_records` | `RwLock<Vec<verification::VerificationRecord>>` | Verification audit history. |
| `distillation_configs` | `Vec<distillation::DistillationConfig>` | Distillers in order. |
| `distillation_records` | `RwLock<Vec<distillation::DistillationRecord>>` | Distillation audit history. |
| `workflow_services` | `OnceLock<services::WorkflowServices>` | Set only when services are enabled. |
| `paused` | `std::sync::atomic::AtomicBool` | Driver pause flag. |
| `resume_notify` | `tokio::sync::Notify` | Wakes paused drivers. |
| `user_input_handler` | `Option<Arc<dyn user_input::UserInputHandler>>` | Human response routing. |
| `ballots` | `Option<Arc<voting::BallotStore>>` | In-memory structured votes. |
| `event_tx` | `tokio::sync::broadcast::Sender<WorkflowEvent>` | Live managed event stream. |

## Memory

Module `arko_workflows::memory`, defined in [store and configuration](src/memory/mod.rs), [agent tools](src/memory/tools.rs), [read responses](src/memory/reads.rs).

Each named memory tier has separate read and write permissions, append or replace writes, and a write history. By default there's no size limit. Set one per tier with `max_bytes`, `global_tier_with_limit`, or `broadcast_tier_with_limit`. `MemoryStore` and `MemoryConfig` default to empty. Here `DateTime<Utc>` means `chrono::DateTime<chrono::Utc>`.

| Public type | Fields or variants. Purpose and defaults |
| --- | --- |
| `AccessScope` | `All`, `Only(HashSet<String>)`, `None`. Grants access by exact agent registration name. `fn allows(&self, agent_name: &str) -> bool` checks it. |
| `WriteMode` | `AppendOnly` (the Rust default) or `FullEdit`. An append adds a newline first when the content is nonempty. A full edit replaces the content. Both add a history entry. |
| `MemoryEntry` | `id: Uuid`, `author: String`, `task_id: Option<Uuid>`, `timestamp: DateTime<Utc>`, `content: String`. One write with its text, as `MemoryStore::entries` and `MemoryTier::history` return it. `task_id` defaults to `None` when omitted in JSON. |
| `MemoryWrite` | `id: Uuid`, `author: String`, `task_id: Option<Uuid>`, `timestamp: DateTime<Utc>`, `content: Option<String>`, `range: Option<(usize, usize)>`. Each successful write gets a new UUID and the current UTC time. The tier stores the text once. Appends and the latest full edit use a byte range in the tier's `content`. Earlier full edits use the write's own `content`. JSON omits `content` and `range` when `None`. |
| `MemoryTier` | `name: String`, `content: String`, `readers: AccessScope`, `writers: AccessScope`, `write_mode: WriteMode`, `entries: Vec<MemoryWrite>`, `max_bytes: Option<usize>`. When omitted in JSON, `entries` defaults to `[]` and `max_bytes` to `None` (no limit). No `Default` implementation. `fn text_of(&self, write: &MemoryWrite) -> &str` and `fn history(&self) -> Vec<MemoryEntry>` read the texts. When loading older tiers with duplicate text, the workflow matches appends backward from the end of the content or matches the latest full edit against the content. This preserves the history. |

These five types implement `Debug`, `Clone`, `Serialize`, and `Deserialize`. Enums serialize with their Rust variant names, for example `"AppendOnly"`, `"All"`, or `{"Only":["writer"]}`. `MemoryTier.write_mode` is required in JSON even though `WriteMode` has a Rust default.

### Memory configuration

Methods on `MemoryConfig`. Setters consume and return the configuration.

| Signature | Purpose and parameters |
| --- | --- |
| `fn new() -> Self` | Empty configuration. |
| `fn tier(self, tier: MemoryTier) -> Self` | Add a fully specified tier, including initial content, policies, history, and byte limit. |
| `fn global_tier(self, name: impl Into<String>) -> Self` | Add an empty append-only tier that every agent can read and write. No limit. |
| `fn broadcast_tier(self, name: impl Into<String>, writers: impl IntoIterator<Item = impl Into<String>>) -> Self` | Add an empty append-only tier that every agent can read and only the named agents can write. No limit. |
| `fn global_tier_with_limit(self, name: impl Into<String>, max_bytes: usize) -> Self` | As `global_tier`, with a limit on the resulting UTF-8 content size in bytes. |
| `fn broadcast_tier_with_limit(self, name: impl Into<String>, writers: impl IntoIterator<Item = impl Into<String>>, max_bytes: usize) -> Self` | As `broadcast_tier`, with a byte limit. |
| `fn tiers(&self) -> &[MemoryTier]` | The configured tiers. |
| `fn build(self) -> MemoryStore` | Construct the store. `WorkflowBuilder::build` rejects duplicate tier names and access sets naming unregistered agents. |

### Memory store

Methods on `MemoryStore`. Read and write methods check the named agent's access to the tier.

| Signature | Purpose, result, and constraints |
| --- | --- |
| `fn new(tiers: Vec<MemoryTier>) -> Self` | Create a store from tier definitions. With duplicate names, the last wins. Initial content and history are kept as supplied, with each write's text stored once. |
| `fn is_empty(&self) -> bool` | Whether the store has no tiers. |
| `fn read(&self, agent_name: &str, tier_name: &str) -> Result<String, WorkflowError>` | Clone of the full current content. |
| `fn read_versioned(&self, agent_name: &str, tier_name: &str) -> Result<(usize, String), WorkflowError>` | Atomically read `(version, content)`. The version is the tier's history-entry count. |
| `fn read_window(&self, agent_name: &str, tier_name: &str, max_chars: Option<usize>) -> Result<String, WorkflowError>` | The full content, or, when longer than `max_chars` Unicode scalar values, its final `max_chars` characters prefixed with `[showing final {max_chars} of {count} characters]\n`. Accepts zero. |
| `fn entries(&self, agent_name: &str, tier_name: &str) -> Result<Vec<MemoryEntry>, WorkflowError>` | Clone of the write history (requires read access). Full-edit writes keep earlier history. |
| `fn write(&self, agent_name: &str, tier_name: &str, content: &str) -> Result<(), WorkflowError>` | Apply the tier's write mode and add a history entry without a task ID. |
| `fn write_with_context(&self, agent_name: &str, task_id: Option<Uuid>, tier_name: &str, content: &str) -> Result<(), WorkflowError>` | As `write`, recording the task ID in history. |
| `fn list_accessible(&self, agent_name: &str) -> Vec<(String, bool, bool)>` | `(tier_name, can_read, can_write)` for each tier the agent can read or write, sorted by name. Tiers it can't access are left out. |
| `fn access_of(&self, agent_name: &str) -> (bool, bool)` | Whether the agent can read any tier, and whether it can write any, which decides the memory tools it is offered. |
| `fn snapshot(&self) -> Vec<MemoryTier>` | Clone of all tiers, policies, content, and history, without access checks. Order is unspecified. |

An unknown tier returns `MemoryTierNotFound`. A denied operation returns `MemoryAccessDenied`. A write whose resulting content would exceed the tier's byte limit returns `MemoryLimitExceeded` and changes nothing. The newline added by an append counts toward the limit. History size is not limited. Direct store calls perform no freshness checks and send no notifications. The memory tools provide that integration.

### Memory tools and read JSON contract

`memory::tools` defines `ReadMemoryTool`, `WriteMemoryTool`, and `ListMemoriesTool`. Each has `fn new(context: Arc<crate::context::SharedContext>, agent_name: String) -> Self` and implements `Debug` and `arko_agents::tool::Tool`, including:

```rust
fn definition(&self) -> arko_agents::tool::ToolDefinition;
async fn execute(
    &self,
    task_context: &arko_agents::tool::TaskContext<'_>,
    params: HashMap<String, serde_json::Value>,
) -> Result<String, arko_agents::tool::ToolError>;
```

| Constant (`pub const …: &str`) and tool name | Input parameters | Output and behavior |
| --- | --- | --- |
| `READ_MEMORY_TOOL_NAME = "read_memory"` | Required `tier: string`. Optional `full: boolean` (default `false`, and the strings `"true"` and `"false"` are also accepted). Optional `max_chars: string` holding a positive integer. | Versioned JSON, described below. Batch-safe. Requires read access. When freshness tracking is enabled, a complete read records a read of the tier. |
| `WRITE_MEMORY_TOOL_NAME = "write_memory"` | Required `tier: string` and `content: string`. | `Successfully wrote to memory tier '{tier}'.` Applies the tier's policy and records the current task ID. With freshness tracking, a write based on a stale read is rejected when `block_on_conflict` is set and allowed otherwise. After a successful write, each stale reader whose task is still running gets a notice and fires `OnFreshnessConflict`. A reader whose task has finished is told what changed when it is continued (see Finished readers). Not batch-safe. |
| `LIST_MEMORIES_TOOL_NAME = "list_memories"` | None. | `Available memory tiers:` followed by each tier the agent can access, sorted by name, with `read/write`, `read-only`, or `write-only`. Tiers it can't access are left out. `No memory tiers are available to you.` when there are none. Batch-safe. |

Every successful `read_memory` response is a JSON object with `tier: string`, `version: integer`, and `kind`. The other fields depend on `kind`:

| `kind` | Additional fields | How to consume it |
| --- | --- | --- |
| `"full"` | `content: string` | Replace the local view with this complete snapshot. |
| `"append"` | `base_version: integer`, `content: string` | Append `content` exactly to the snapshot at `base_version`. It includes any required newline. |
| `"replace"` | `base_version: integer`, `start_line: integer`, `delete_lines: integer`, `content: string` | In the snapshot at `base_version`, replace `delete_lines` lines starting at zero-based `start_line` with `content`. Lines keep their newline terminators, as with Rust `split_inclusive('\n')`, so concatenating the lines yields the exact current content. |
| `"unchanged"` | None. | Keep the prior content and adopt the returned version, which can advance even when the text did not change. |
| `"partial"` | `total_chars: integer`, `content: string` | The trailing `max_chars` Unicode scalar values of a longer snapshot. An incomplete view, not a delta. |

The first complete read of a tier in a task is `"full"`. Later reads compare against the latest complete response confirmed as delivered into that task's context. A change is expressed as one exact append or line replacement. A `"full"` response is returned instead when the encoded delta would be at least as large. An unchanged tier always yields `"unchanged"`. `full=true` requests a complete snapshot, but a truncating `max_chars` still takes precedence and yields `"partial"`. Partial responses neither advance the baseline nor count as a complete read for freshness. Responses that are prepared but not yet delivered do not advance the baseline.

`ReadMemoryTool` also implements these `Tool` methods:

```rust
fn allow_result_interception(&self) -> bool; // false: interceptors never alter read results
fn reset_context(&self, task_id: uuid::Uuid); // discard this task's read baselines and pending reads
fn observe_context(&self, task_id: uuid::Uuid, message: &arko_ai::Message);
```

`observe_context` confirms delivery when a user-role message carries a successful matching `read_memory` tool result or text containing a pending response. When driving these tools outside the workflow engine, forward context observations and resets to keep deltas correct. Parameter errors are `MissingParameter` or `ParameterValidation`. Store and freshness failures are `ExecutionFailed`. A hook's `Abort` after a write is returned as an `ExecutionFailed` error even though memory has already changed, and it stops the run.

## Messaging

Module `arko_workflows::messaging`, defined in [message bus, data, and policy](src/messaging/mod.rs), [agent statuses](src/messaging/registry.rs), [agent tools and start and finish notices](src/messaging/tools.rs).

Address messages by agent name in a fixed roster. They stay queued until drained or acknowledged. Each active task receives them at the next safe turn boundary in a `# Workflow context update` user message. A new run gets queued messages in its prompt. Messages queued during startup arrive through the live channel. Each run gets the message once. Continuing or resuming doesn't deliver a message the run already holds.

Here `UserCommand` means `arko_agents::runtime::command::UserCommand`.

| Public type | Fields or variants |
| --- | --- |
| `AgentMessage` | `id: Uuid`, `from: String`, `from_task_id: Option<Uuid>`, `to: String`, `content: String`, `attachments: Vec<MessageAttachment>`, `timestamp: chrono::DateTime<chrono::Utc>`, `to_task_id: Option<Uuid>`, `held_by: Vec<Uuid>`, and `read_by: Vec<Uuid>`. New messages get a fresh UUID and the current UTC time. `to_task_id` targets one run for a context notice. `held_by` lists runs that held the message when they stopped (see [Message bus](#message-bus)). `read_by` lists runs that read it before a [handover](#conversation-handover). `is_held_by(task_id)` tests membership. `is_for(task_id)` excludes messages already held and other runs' notices. JSON defaults to the nil UUID for `id`, `None` for both task IDs, and `[]` for the vectors. It omits empty `to_task_id`, `held_by`, and `read_by` fields. |
| `MessageAttachment` | `File { path: String }`, `MemoryTier { tier: String }`, `Transcript { task_id: Uuid }`, `Text { name: String, content: String }`. Typed references or inline text. The bus does not read the referenced files, tiers, or transcripts. |

Both types implement `Debug`, `Clone`, `Serialize`, and `Deserialize`. Attachments serialize with an internal `type` tag in snake case:

```json
[
  {"type":"file","path":"src/lib.rs"},
  {"type":"memory_tier","tier":"notes"},
  {"type":"transcript","task_id":"00000000-0000-0000-0000-000000000001"},
  {"type":"text","name":"summary","content":"Review the parser."}
]
```

### Message bus

Methods on `MessageBus`. `Default` is an empty roster with no queues or active recipients.

| Signature | Purpose and behavior |
| --- | --- |
| `fn new(roster: impl IntoIterator<Item = String>) -> Self` | Bus with the given recipient names and empty queues. |
| `fn from_snapshot(roster: impl IntoIterator<Item = String>, queues: HashMap<String, Vec<AgentMessage>>) -> Self` | Restore pending queues. Active registrations are not restored. |
| `fn roster(&self) -> Vec<String>` | Recipient names, sorted. |
| `fn register_active(&self, agent_name: &str, task_id: Uuid, sender: tokio::sync::mpsc::Sender<UserCommand>)` | Register a task's command channel and start its delivery worker. Registering the same task again replaces the registration and stops the old worker. Can be called outside a Tokio runtime. Delivery then starts at the next `send` or `inject_task` inside one. |
| `fn unregister_active(&self, agent_name: &str, task_id: Uuid)` | Remove the registration and stop forwarding. Unacknowledged messages stay queued. |
| `async fn inject_task(&self, task_id: Uuid, content: String) -> bool` | Queue a context notice for one active task without waiting for channel capacity. Creates an `AgentMessage` from `workflow-context` (`messaging::WORKFLOW_CONTEXT_SENDER`) that checkpoints persist like any message. It doesn't end a `wait_for_message` or a `wait_for_agents`. The run reads it at its next turn boundary. `true` means queued (not yet consumed or saved). An unknown or inactive task returns `false`. |
| `async fn send(&self, from: &str, from_task_id: Option<Uuid>, to: &str, content: String, attachments: Vec<MessageAttachment>) -> Result<AgentMessage, String>` | Validate the recipient, queue the message, and return it. Active delivery workers forward it without blocking the sender on a busy recipient. A message to the sender itself returns `'<to>' is not a permitted recipient`. An unknown recipient's error lists the valid names. The messaging policy and recipient statuses are not checked. A closed channel unregisters that task. Its unacknowledged messages stay queued. The sender name is not validated. |
| `fn drain(&self, agent_name: &str) -> Vec<AgentMessage>` | Remove and return the agent's whole queue. `[]` for an unknown or empty name. |
| `fn pending(&self, agent_name: &str) -> Vec<AgentMessage>` | Clone of the whole queue without removing messages. |
| `fn pending_for(&self, agent_name: &str, task_id: Uuid) -> Vec<AgentMessage>` | The queued messages for run `task_id` (`AgentMessage::is_for`), those it doesn't hold, other than another run's context notices. What its prompt presents. |
| `fn acknowledge(&self, agent_name: &str, message_ids: &[Uuid])` | Remove the given IDs from the agent's queue. |
| `fn hand_over(&self, agent_name: &str, task: &arko_agents::Task, prompt_ids: &[Uuid])` | At every handover, mark queued messages held by `task.id` in `read_by` and `held_by`. This includes messages in `prompt_ids` or the conversation (`Task::holding`). They won't appear again but still count as read when the task stops. Drop context notices already in the conversation. |
| `fn snapshot(&self) -> HashMap<String, Vec<AgentMessage>>` | Clone of the pending queues, for persistence. |

Queueing, channel acceptance, and acknowledgment are separate steps. Before checkpointing a stopped run, the engine records which queued messages the task holds. That includes messages in the conversation and any received but not yet added (`Task::pending_context_injections`). The engine uses `Task::holding` with `message:<uuid>`. Older tasks without IDs must contain the message in a prompt or a complete `# Workflow context update`. An assistant echo, tool result, or quoted ID doesn't count.

`AgentMessage::held_by` lists those runs so a continuation or resume doesn't deliver the message again. The task adds pending context once. If the checkpoint holds an older task without a message (for example after a failed save), resume removes the run from `held_by` and delivers the message again.

`read_by` counts a read before handover only if the saved task has a handover after the send time. Timestamps can't identify which handover followed the read. A saved handover after the send still counts if the read actually happened before a later unsaved handover.

A completed run acknowledges messages in its conversation and those read before handover. Acknowledgment removes them from the queue. Messages only received through the channel stay queued. Until acknowledgment, other runs of the same agent still receive the message. Context notices (`to_task_id` set) go only to the named run and expire when it stops regardless of outcome.

Only a checkpoint saves messages to disk. Neither `send` nor `inject_task` commits them. After an unrecorded interruption, the same run may receive a message twice. Use its stable ID for deduplication. `MessageBus::send` fires no hooks. The `send_message` tool does.

### Messaging policy

`MessagingPolicy` sets whom each agent may message with the `send_message` tool. It implements `Debug`, `Clone`, and `Default`.

| Item | Behavior |
| --- | --- |
| `recipients: HashMap<String, HashSet<String>>` | For each agent listed, the only agents it may message (none when the set is empty). An agent without an entry may message every other registered agent. |
| `fn all() -> Self` | No restrictions. The same as `default()` and the builder's default. |
| `fn can_message<I, S>(self, agent: impl Into<String>, recipients: I) -> Self` (`I: IntoIterator<Item = S>`, `S: Into<String>`) | Restrict `agent` to `recipients`. An empty list means no one. Replaces an earlier setting for the agent. |
| `fn cannot_message(self, agent: impl Into<String>) -> Self` | `agent` may message no one. |
| `fn permits(&self, sender: &str, recipient: &str) -> bool` | Whether the policy lets `sender` message `recipient`. Never itself. Does not check that either name is registered. |
| `fn recipients_of(&self, sender: &str, roster: &[String]) -> Vec<String>` | The roster agents `sender` may message, in roster order, never `sender` itself. |
| `keep_for_finished: bool`, `fn keep_messages_for_finished(self) -> Self` | Queue messages for a finished agent's next run, whether a continuation or a new run. They arrive in its prompt. Useful when a worker may reply after its lead finishes. Off by default, so the sender learns immediately that a finished agent won't read the message. Check with `SharedContext::keeps_messages_for_finished`. |

An agent gets `send_message` and `list_recipients` only if the policy permits at least one recipient. Recipient status doesn't affect availability. A single-agent workflow, an agent with no permitted recipients, and a workflow with `disable_messaging` get neither tool. `build` rejects names that aren't registered.

The workflow checks policy at the start of each run, including delegated and resumed runs. It governs new `send_message` calls only. `MessageBus::send` bypasses it and restored queues are delivered regardless of policy.

```rust
use arko_workflows::messaging::MessagingPolicy;

// `worker_a` may message only `lead`; `auditor` may message no one; every
// other agent may message every other agent.
let policy = MessagingPolicy::all()
    .can_message("worker_a", ["lead"])
    .cannot_message("auditor");
```

### Agent statuses

One registry per workflow run records each agent's status, under one lock, with a version that every status change increases. `AgentStatus` and `WaitReason` are defined in `messaging::registry` and re-exported in the prelude. Both implement `Debug`, `Clone`, `PartialEq`, `Eq`, and Serde, with variant names in snake case.

| Type | Variants and meaning |
| --- | --- |
| `AgentStatus` | `NotStarted` when no run of the agent has started. `Running` when a run of the agent is running. `Waiting(WaitReason)` when every running run of the agent is waiting. `Finished(AgentRunStatus)` when no run is running, and the latest ended with this outcome. |
| `WaitReason` | `RateLimited { until: Option<chrono::DateTime<chrono::Utc>> }` while waiting out a provider rate limit. `Retrying { until }` while waiting to retry another failed model request. `UsageLimit { until }` while waiting for a plan usage limit to reset. `AwaitingApproval` while a tool call or error recovery awaits approval. `AwaitingInput` while questions await an answer. `AwaitingMessage` while waiting in `wait_for_message`. `Paused` while the workflow is paused. `BudgetExceeded` while held before a model request until the budget is raised (described as `waiting (budget_exceeded)`). |

`AgentStatus` has these methods:

```rust
fn is_reachable(&self) -> bool; // Running or Waiting: messages are delivered
fn describe(&self) -> String;
```

`describe` returns `not_started`, `running`, `waiting (<reason>)`, `waiting (<reason> until <time>)`, or `finished (<outcome>)`. Times use RFC 3339 UTC to the second, for example `waiting (rate_limited until 2026-09-27T12:00:00Z)`.

- Reasons: `rate_limited`, `retrying`, `usage_limit`, `awaiting_approval`, `awaiting_input`, `awaiting_message`, `budget_exceeded`, and `paused`.
- Outcomes: `completed`, `failed`, `interrupted`, `cancelled`, `waiting_for_input`, and `paused`.

Statuses follow the managed driver's events:

- `RetryScheduled` starts a `RateLimited` wait when its `rate_limit` flag is set and a `Retrying` wait otherwise, until the current time plus its delay.
- `UsageLimitReached` starts a `UsageLimit` wait until its `waiting_until_unix_ms`, when known.
- A task state awaiting tool, batch, or error-recovery approval starts `AwaitingApproval`. `AwaitingUserResponse` and `UserQuestionsAsked` start `AwaitingInput`.
- Error reports, task logs, plan-usage and cache-efficiency reports, and the stream end leave a wait in place. Any other event ends it.
- `wait_for_message` marks its run `AwaitingMessage` for as long as it waits, whatever events arrive meanwhile, and running again when it returns or its task is aborted.

Once `until` passes the agent is `Running` during the retry. A workflow pause sets every active agent to `Waiting(Paused)`. Otherwise an agent is `Running` if any active run isn't waiting. If all active runs are waiting, the status shows one of their reasons. Starting another run of an active agent doesn't count as a new start.

`Workflow::agent_status`, `SharedContext::recipient_statuses`, and `list_recipients` read the registry. An agent driven through `AgentHandle::into_parts` counts as running for the rest of the run, and one whose `AgentHandle` is dropped unused, or whose run call is dropped before it ends, counts as finished (cancelled). Checkpoints save the registry. See [Checkpoint payloads](#checkpoint-payloads).

### What agents are told about their recipients

An agent learns about the agents it may message in exactly four places. The workflow adds nothing about them to its system prompt or tool definitions, so both stay the same during a task and remain cacheable.

1. A new run with permitted recipients gets `# Agents you can message` at the end of its initial prompt after pending messages. A sentence explains how to reach them. Each line gives a role and initial status, for example `` - `lead` (Coordinates the work): running ``. Continuations (including `ask_user` answers, re-reviews, and format retries) don't add a list. A verifier's prompt has no list and omits the list from the quoted target prompt.
2. The engine's `TurnContextSource` adds start and finish notices to `# Workflow context update` at safe turn boundaries before a model request. Each recipient gets one line, for example `` Agent `worker` (role: <role description>) is now running. You can message it with send_message. `` or `` Agent `worker` (role: <role description>) is finished (completed). It no longer receives messages, so don't wait for a reply from it. `` With `keep_messages_for_finished` the latter ends `` Messages you send it are kept until it is continued or runs again. ``

   The registry records the version each run last saw in its list or notices. The next update includes permitted recipients that started since that version and still run. It also includes recipients that finished since then (`AgentRecord::last_finish` records the end of the last active run) and remain inactive. A recipient that both started and finished appears as finished. Advancing to the current version prevents lost or repeated notices regardless of event order.

   A continuation reports recipients that started since the previous run. A checkpoint without a saved registry produces one notice for every running recipient and none for finishes. By default `run_agents_parallel` marks all agents running before prompting any of them. They see each other as running and get no start notices.
3. `list_recipients` reports current statuses on request.
4. `wait_for_message` results name an agent whose start or finish ended the wait. See [Waiting for a message](#waiting-for-a-message). The start or finish notice still follows at the next turn boundary.

A run that hands its conversation over gets a fresh list in its new first message. See [Conversation handover](#conversation-handover).

### Messaging tools

`messaging::tools` defines `SEND_MESSAGE_TOOL_NAME: &str = "send_message"` and `LIST_RECIPIENTS_TOOL_NAME: &str = "list_recipients"`, and re-exports `WAIT_FOR_MESSAGE_TOOL_NAME: &str = "wait_for_message"` and `WaitForMessageTool` from `messaging::wait`. `SendMessageTool`, `ListRecipientsTool`, and `WaitForMessageTool` implement `Debug` and `arko_agents::tool::Tool`. `WaitForMessageTool::new` also takes the `Arc<arko_ai::LLMClient>` whose `prompt_cache_lifetime` sets the automatic limit:

```rust
fn new(context: Arc<crate::context::SharedContext>, agent_name: String) -> Self;
fn definition(&self) -> arko_agents::tool::ToolDefinition;
async fn execute(
    &self,
    task_context: &arko_agents::tool::TaskContext<'_>,
    params: HashMap<String, serde_json::Value>,
) -> Result<String, arko_agents::tool::ToolError>;
```

Their definitions name no agent, so they are the same for every agent and never change during a task.

| Tool | Parameters | Output and behavior |
| --- | --- | --- |
| `send_message` | Required `to: string` and `content: string`. Optional `attachments_json: string`, a JSON array in the attachment format above (no attachments by default). | Delivers a message to a permitted recipient that is running or waiting. Not batch-safe. |
| `list_recipients` | None. | One line per permitted recipient, never the agent itself, in the initial prompt's format with current statuses. `There are no agents you can message.` when there are none. Batch-safe. |
| `wait_for_message` | Optional `timeout_seconds: string`, a positive number of seconds (a JSON number is accepted too). | Waits for a message. See [Waiting for a message](#waiting-for-a-message). Offered to each agent that another agent may message, whether or not it may send. Not batch-safe. |

`send_message` validates the parameters before checking status. A missing `to` or `content` returns `MissingParameter`. Invalid JSON in `attachments_json` returns `ParameterValidation`. A non-string value is ignored.

An unknown name, the sender's own name, or another disallowed recipient returns `ParameterValidation` listing only permitted agents (`'<to>' is not an agent you can message. The agents you can message: <recipients>.`). For a permitted recipient the result depends on status:

- `not_started` gets an `ExecutionFailed` error, `Agent '<to>' has not started, so it can't receive messages. A workflow context update will tell you when it starts.` Nothing is queued for later.
- `finished (<outcome>)` gets an `ExecutionFailed` error, `Agent '<to>' is finished (<outcome>); it no longer receives messages.` With `keep_messages_for_finished`, the message is queued instead, and the tool returns `Message <id> queued for agent '<to>', which is finished (<outcome>); it receives the message if it is continued or runs again.` (its description then says so too).
- For `running`, the message is queued and delivered at the recipient's next safe turn boundary. The tool returns `Message <id> sent to agent '<to>'.`
- For `waiting (<reason>)`, the message is queued and delivered likewise, and the result says so, for example `Message <id> sent to agent 'lead', which is waiting (usage_limit); it receives the message when it continues.` A recipient `waiting (awaiting_message)` stops waiting at once, and the result is the plain `Message <id> sent to agent '<to>'.`

On success the tool records the current task as the sender's task and fires `OnAgentMessage`. A hook's `Abort` is returned as an `ExecutionFailed` error even though the message has already been queued, and it stops the run.

### Waiting for a message

Defined in [messaging/wait.rs](src/messaging/wait.rs). In native tool mode an agent must call a tool every turn. `wait_for_message` lets it wait for a reply without polling. To wait longer, call again. Repeated waits add to the context so the description and results are short. The definition names no agent or timeout and stays fixed throughout the task. Agents with a nonempty `SharedContext::message_senders` get this tool even if they can't send messages.

A wait returns on the first of these, checked when it is called and whenever something changes:

- A message sent to the run after it started and not yet delivered through a context update. Initial prompt messages, delivered messages still awaiting acknowledgment, and `workflow-context` notices don't count. The result names the senders (``Message from `lead` waiting.`` or ``Messages from `lead` and `worker_b` waiting.``) followed by any start or finish below. The message itself arrives once through the usual update and follows the same acknowledgment rules. The tool waits up to a second for the delivery worker to put it in the command channel. This normally takes microseconds. At the turn boundary the runtime drains queued commands so the next request includes the message.
- A start or finish of an agent the run may message or that may message it, as `` `worker` started.`` or `` `worker` finished (completed).`` Other status changes, such as another agent's rate-limit wait, don't end a wait. The start or finish notice (see [What agents are told about their recipients](#what-agents-are-told-about-their-recipients)) still comes at the next turn boundary.
- New context such as a note or terminal update fires `TaskContext::context_arrived`. The update accompanies `An update for you arrived while you waited. It follows. Wait again if you still need to.` An unread user note (`ContextSignal::note_waits`) immediately returns `A note for you arrived while you waited. It follows. Wait again if you still need to.` Claude Code may read it only after the response. Messages still name their senders. A `workflow-context` notice such as a freshness update waits for the next turn boundary without interrupting the wait.
- A move to the background by the host (`TaskContext::moved`, since the tool's `background_mode` is `Own`), with `The user ended this wait so you can go on with other work. Messages from other agents reach you as notes as they come.`
- The time limit, with `No messages after 270 s.`, stating the wait used (the limit, or the shorter `timeout_seconds`). Durations read like `270 s`, `54 min`, or `0.5 s`.
- A workflow cancellation, hook abort, or start of graceful wrap-up returns `Workflow stopping.` A managed driver stopping one run after a budget overrun or interruption returns `Run stopping.` The wait watches the stop signal and ends immediately because the runtime reads `CancelTask` only after tool calls return. The agent stops at the turn boundary.

While it waits, the agent's status is `waiting (awaiting_message)`, which `list_recipients`, rosters, and `Workflow::agent_status` show. A `send_message` to it ends the wait. The status returns to running when the wait ends, also when the agent's task is aborted mid-wait. A `timeout_seconds` that is not a positive number is a `ParameterValidation` error. Nothing is persisted, and the waiting status isn't part of a checkpoint.

The time limit is set with these:

```rust
// messaging::wait, with WaitForMessageTimeout also in the prelude.
pub enum WaitForMessageTimeout {
    Auto,                      // the default
    Fixed(std::time::Duration), // also From<Duration>
}
fn resolve(self, lifetime: arko_ai::PromptCacheLifetime) -> std::time::Duration;
pub const DEFAULT_WAIT_FOR_MESSAGE_TIMEOUT: std::time::Duration; // 270 seconds
pub const MAX_WAIT_FOR_MESSAGE_TIMEOUT: std::time::Duration; // 24 hours
```

`WaitForMessageTimeout` implements `Debug`, `Clone`, `Copy`, `PartialEq`, `Eq`, and `Default`.

`Auto` uses `LLMClient::prompt_cache_lifetime` and reserves a margin of 10% or 30 seconds, whichever is larger. Time starts at the model request that made the call and last used the cache. The runtime supplies `TaskContext::prompt_cache` to each call. `wait_for_agents` and `terminal_control wait` use the same deadline. Each wake-up costs one inexpensive turn to keep the cache warm.

| Cache configuration | Lifetime | Approximate maximum wait |
| --- | --- | --- |
| Anthropic default or OpenAI before GPT-5.6 with an API key (conservative estimate) | 5 minutes | 4.5 minutes |
| OpenAI GPT-5.6 and later or OpenAI over ChatGPT OAuth | 30 minutes | 27 minutes |
| `GenerationConfig::anthropic_cache_ttl` set to `AnthropicCacheTtl::OneHour` or `long_prompt_cache`, including Claude on OpenRouter | 1 hour | 54 minutes |
| `long_prompt_cache` on OpenAI GPT-5.6 and later with an API key | 12 hours | 10.8 hours |

`TaskContext::new` gives an unknown lifetime. With an unknown lifetime or caching disabled, `Auto` uses `DEFAULT_WAIT_FOR_MESSAGE_TIMEOUT`. To override the lifetime for all limits, set `GenerationConfig::prompt_cache_lifetime_seconds`.

Set `Fixed(duration)` for one agent or the whole workflow. The duration must be positive and at most 24 hours. With a known cache lifetime, even a fixed wait ends before the cache expires. The workflow subtracts elapsed time since the last model request and the margin. If no time remains, the tool returns immediately. With an unknown lifetime or caching disabled, a fixed duration starts when the wait begins. The model can shorten a wait with `timeout_seconds` but can't extend it.

Provider caches can outlast the reported lifetime. OpenAI models before GPT-5.6 typically cache prompts for about 30 minutes. A test over ChatGPT OAuth still hit the cache after 40 minutes. Neither is guaranteed and a miss rereads the full context at full price.

## Operator notes

Module `arko_workflows::notes`, defined in [notes](src/notes/mod.rs), [control folder](src/notes/control.rs), [delivery](src/workflow/engine.rs).

Use notes to correct instructions, share a workaround, or change priorities during a running or resumed workflow. Running agents get notes at their next turn boundary. Later runs get standing notes in their initial prompt. Notes preserve `AgentConfig` so `resume_from` can still accept saved tasks. Changing the configuration's instructions can prevent that.

Only the host API and the optional [control folder](#the-control-folder) can post notes. Agents have no tool for posting them.

```rust
// Workflow
fn post_note(&self, note: Note) -> Result<PostedNote, WorkflowError>;
fn notes(&self) -> Vec<PostedNote>; // every note, oldest first
fn note_image(&self, image: &NoteImage) -> Result<arko_ai::Image, WorkflowError>;
fn notes_handle(&self) -> NotesHandle;
fn notes_given(&self, agent_run_id: Uuid) -> u64; // the newest note's seq the run was given, 0 for none
fn skip_one_time_notes(&self, agent_run_id: Uuid); // the one-time notes posted so far don't reach the run

// NotesHandle: Clone, Debug, Send, Sync
fn post(&self, note: Note) -> Result<PostedNote, WorkflowError>;
fn notes(&self) -> Vec<PostedNote>;
fn image(&self, image: &NoteImage) -> Result<arko_ai::Image, WorkflowError>;
fn given(&self, agent_run_id: Uuid) -> u64;

// Note: a standing note from the operator to every agent, then setters.
fn new(text: impl Into<String>) -> Self;
fn to<I, S>(self, agents: I) -> Self;     // NoteAudience::Only
fn except<I, S>(self, agents: I) -> Self; // NoteAudience::Except
fn once(self) -> Self;                     // NoteKind::Once
fn source(self, source: NoteSource) -> Self;
fn images(self, images: impl IntoIterator<Item = arko_ai::Image>) -> Self; // a one-time note's only

// notes
pub const MAX_NOTE_BYTES: usize;   // 16 KiB
pub const PROMPT_MAX_NOTES: usize; // 20, per prompt or context update
pub const PROMPT_MAX_BYTES: usize; // 16 KiB, likewise
```

| Public type | Fields or variants |
| --- | --- |
| `Note` | `text: String`, `audience: NoteAudience`, `kind: NoteKind`, `source: NoteSource`, `images: Vec<arko_ai::Image>`, and `run: Option<Uuid>`. Only `text` is required in JSON. Other fields take defaults. Empty `images` and `run` are omitted. `Note::for_run(run)` delivers a one-time note only to that run at its next turn boundary or continuation. `skip_one_time_notes` doesn't block it. `notes_given(run) >= seq` indicates delivery. |
| `NoteAudience` | `All` (the default) selects every agent. `Only(BTreeSet<String>)` selects the named agents. `Except(BTreeSet<String>)` selects all others. JSON uses snake case (`"all"`, `{"only": ["a"]}`, or `{"except": ["b"]}`). |
| `NoteKind` | `Standing` (the default) reaches active runs in the audience and appears in the initial prompt of each later run in that audience. `Once` reaches each run in the audience once if it had already started when the note was posted. JSON uses `"standing"` and `"once"`. |
| `NoteSource` | Tells agents who wrote the note. `Operator` (the default) appears as "the operator (the person running this workflow)", `Host` as "the workflow (the program running the agents)", and `Agent(String)` as "agent `name`". The author can be an observer rather than a registered agent. JSON uses `"operator"`, `"host"`, or `{"agent": "observer"}`. |
| `PostedNote` | `id: Uuid` (new, or the control folder entry's), `seq: u64` (the note's number in the run, from 1, in posting order), `posted_at: chrono::DateTime<chrono::Utc>` (when posted, or written to the control folder), `note: Note` (without its images, so `note.images` is empty), `images: Vec<NoteImage>` (omitted from JSON when empty). |
| `NoteImage` | `Url(String)` or `Stored { name, mime_type }`. A stored image uses `<SHA-256 of its bytes>.<type>` (`png`, `jpg`, ...). With persistence, posting writes it to `images/<name>` in the run directory. A write failure returns `Persistence` from `post_note`. Without persistence the workflow keeps the image in memory. Read it with `Workflow::note_image` or `NotesHandle::image`. Notes, checkpoints, and the event log store names only so later steps and checkpoints don't copy images. |
| `NotesHandle` | From `notes_handle`. Clones post to the same run from any task or thread. It holds a weak reference, so once the workflow is dropped, `post` returns `BuilderInvalid` and `notes` returns none. |

All implement `Debug` and `Clone`. All but `NotesHandle` implement `PartialEq`, `Eq`, and Serde, and `Note`, `NoteAudience`, `NoteKind`, and `NoteSource` implement `Default`.

### Posting

`post_note` trims the text and converts CR LF, lone CR, NEL, U+2028, and U+2029 to LF. An unregistered agent in the audience returns `AgentNotFound`. The following return `BuilderInvalid`:

- Empty text without images or text over `MAX_NOTE_BYTES`. Put longer documents in a file or memory tier.
- An empty `Only` audience or a note with no recipients.
- An `Agent` source with a blank name, line break, or control character.
- A standing note with images.
- Images a recipient can't accept. `arko_ai::Model::sendable_image` reports the reason. Examples include a model without image input, a URL for Anthropic, Gemini, or Claude Code, a GIF for Gemini, or an oversized image that can't be read or shrunk enough. The workflow shrinks images at delivery when possible.

The workflow logs each posted note once with `log::info!` (number, source, recipients, and first line). With persistence it also writes `{"timestamp", "workflow_run_id", "note": <PostedNote>}` to the event log. This entry has no `agent_name` or `event`. It is written immediately inside a Tokio runtime or at the next event log write otherwise. Restoring a note doesn't log it again.

The next checkpoint saves the note. With the task journal enabled and agents running, the workflow saves the live checkpoint immediately as for a budget change. A stopped workflow accepts notes for the next resume.

### Audience

Use registration names as in [MessagingPolicy](#messaging-policy). An agent never receives a note from itself. Completion reviews and agents listed in `WorkflowBuilder::notes_by_name_only` receive only notes that explicitly name them in `Only`. Neither `All` nor `Except` includes them. A verifier running outside a review for the host or as a delegation target follows the ordinary rules.

Recipients can forward notes in messages. If a recipient may message an excluded independent agent, the workflow warns once per agent. Restrict who can message independent agents if needed. For a verifier outside `notes_by_name_only`, the log level is debug unless `keep_messages_for_finished` is enabled. A verifier normally gets messages only during reviews.

A verifier doesn't see the target's notes. If a note changes the completion criteria, include the verifier with `Note::to([.., verifier])`. Otherwise it may keep rejecting completions that follow the new instructions.

### Delivery

The workflow tracks delivery separately for each run.

#### Active runs

At the next safe turn boundary, the workflow adds undelivered standing and one-time notes to `# Workflow context update`. They follow messages, start and finish notices, and any [wrap-up notice](#graceful-stop). A long tool call delays delivery until it returns.

The update starts the notes with `A new note on your task.` or `New notes on your task, oldest first.` The first group includes this rule once:

`A note refines your task; it doesn't change your role's rules (what you may read, write or run, and whom you may message) or override the workflow's own notices, such as a request to stop. Where notes differ, the newer one takes precedence.`

Each update shows up to `PROMPT_MAX_NOTES` (20) and about `PROMPT_MAX_BYTES` (16 KiB), oldest first. It always includes the first note in full. Only displayed notes count as delivered. If any remain, `(N more notes follow at your next turn.)` appears and later turns deliver the rest. Operator notes follow host notes, agent notes, and subagent mail. When an operator note appears, the optional `notes_reply_hint` ends the update in its own paragraph.

Images on one-time notes follow the text in the same message. Each has a label such as `The image of note 4:` or `Image 1 of note 4:`. The note says `(With an image, shown after this update.)` or `(With N images, ...)`. If an image can't be read or sent at delivery, the workflow omits it. The note says `(Its image can't be shown.)` or gives the count of unavailable images instead.

During a Claude Code turn the operator's notes arrive as a user message at the next tool result. Other notes arrive in a text-only hook. If the CLI cancels delivery before the next model request, the note follows with the next input. Images wait until the end of the turn. The text arrives immediately with `(The image of this update can't come during a turn. It comes with your next input.)`.

#### New runs

A new run gets standing notes in `# Notes on your task` between delivered messages and the recipient list. The initial prompt includes up to `PROMPT_MAX_NOTES` (20) and about `PROMPT_MAX_BYTES` (16 KiB), newest first. The newest note always appears in full. `(N earlier notes are not shown.)` indicates omissions. A new run never gets one-time notes posted before it started.

#### Continuations and handovers

A continued, resumed, or recovered run gets new notes, including one-time notes, at the first turn boundary and later boundaries if needed. To switch to an earlier conversation without delivering lines typed during another run, call `skip_one_time_notes(run)` while the run is inactive. Standing notes and later one-time notes still arrive.

Recovery from the last saved task (`recover_agent` or `reopen_agent`, including after a crash or grace-period abort) repeats any applicable note missing from the saved task. A note received during an interrupted turn can therefore appear twice.

After a [handover](#conversation-handover) the new conversation repeats standing notes the task records as fully delivered. They appear after the report and before the recipient list with the same limits and ordering as in an initial prompt. Pending notes, even partially read ones, arrive with the next input. Notes not yet delivered (for example while the agent wrote its report) arrive in the update before the first request.

The report covers delivered one-time notes instead of repeating them. The new conversation records both the repeated notes and those covered by the report so a later cut or recovery won't repeat them.

Each note starts with `- Note <seq> from <source>, <YYYY-MM-DD HH:MM> UTC:`. Every line of the note is indented two spaces so it can't look like a prompt heading. Claude Code agents get the same format.

### Persistence

Checkpoints save the notes in `WorkflowState::notes` (a `NotesSnapshot`, see [Checkpoint payloads](#checkpoint-payloads)), with every note, what each run has been given, the runs the one-time notes were skipped for, and how much of the control folder has been read. `resume_from` restores them, so later runs and continued runs get them as before the resume. A checkpoint written before notes existed loads with none.

### The control folder

With persistence enabled, use `WorkflowBuilder::control_folder()` to let another process post notes to a running or stopped workflow. While the workflow runs, the process can also stop agent runs. Examples include a `note` subcommand, bot, observer, or the [`runctl` example](#minimal-composition-and-examples). `build` creates `<run dir>/control/`.

```rust
// notes::control
pub const FOLDER: &str = "control";
pub const NOTES_FILE: &str = "notes.jsonl";
pub const LOCK_FILE: &str = "notes.lock";
fn folder(run_dir: &Path) -> PathBuf;
fn post_note(run_dir: &Path, note: &Note) -> std::io::Result<ControlNote>;
fn read_notes(run_dir: &Path) -> std::io::Result<Vec<ControlNote>>;
// ControlNote: Debug, Clone, PartialEq, Eq, Serde
pub struct ControlNote { pub id: Option<Uuid>, pub at: Option<chrono::DateTime<chrono::Utc>>, pub note: Note }
```

`NOTES_FILE` stores one `ControlNote` per line. Each line contains the note's JSON fields plus `id` and `at`. You can omit both when writing a line by hand. `post_note` takes an exclusive `std::fs::File::lock` on `LOCK_FILE` rather than locking the run. It terminates any unfinished last line from a crashed writer, appends the note with a new ID and current time, and syncs the file.

Posting returns `NotFound` without a control folder and `InvalidInput` for empty notes or text over `MAX_NOTE_BYTES`. The workflow checks the audience. Status tools can use `read_notes` to list every valid note in the file. Check `NotesSnapshot::notes` by ID to see which ones the workflow posted.

The workflow reads new lines at turn boundaries, at agent startup and handover, and in `notes()`. It tries a shared lock without waiting. If a writer holds it, the workflow tries again next time. Each line follows the `post_note` rules. Invalid or undeliverable notes (for example an unknown recipient) generate a warning. The workflow skips duplicate IDs and waits for a writer to finish an incomplete last line.

Checkpoints save the file position with the notes. On resume the workflow picks up notes posted while stopped without repeating saved ones. After a crash it rereads notes received since the last checkpoint. A note with an `id` retains it and is logged again.

#### Stop requests

While agents run, the workflow also reads the folder's stops file every second and stops the runs each request names, as [`stop_run` and `stop_agent`](#stopping-one-agent-run) do:

```rust
// notes::control
pub const STOPS_FILE: &str = "stops.jsonl";
pub const STOPS_POLL_INTERVAL: std::time::Duration; // 1 second
fn request_stop(run_dir: &Path, stop: &ControlStop) -> std::io::Result<ControlStop>;
fn read_stops(run_dir: &Path) -> std::io::Result<Vec<ControlStop>>;
// ControlStop: Debug, Clone, PartialEq, Eq, Serde
pub struct ControlStop {
    pub id: Option<Uuid>, pub at: Option<chrono::DateTime<chrono::Utc>>,
    pub run: Option<Uuid>,         // one run, or
    pub agent: Option<String>,     // every running run of an agent
    pub kind: StopKind,            // default Operator
    pub reason: String,            // default empty
    pub wrap_up_secs: Option<u64>, // none: cancelled at once
    pub intent: RunStopIntent,     // default Retire
}
// ControlStop::run(id, reason), ControlStop::agent(name, reason), then wrap_up(Duration),
// intent(RunStopIntent). request() is the StopRequest it asks for.
```

`request_stop` takes the same lock, appends a line with a new ID and current time, and syncs it. It returns `NotFound` without a control folder. Specify exactly one of `run` and `agent` or the call returns `InvalidInput`. JSON needs only that field. For example, `{"agent": "worker-12"}` immediately retires all active runs of `worker-12`.

The workflow reads only lines written after `build`. It starts reading when the first agent starts and stops with the workflow. It skips requests for unknown agents or runs that aren't active and logs a warning. A request posted while the workflow is stopped never takes effect. The workflow doesn't save the file position. `read_stops` lists all requests for status tools.

Anyone with write access to the control folder can post notes as any source and stop runs. Keep the run directory outside the agents' workspace or protect it with a path policy.

## Context freshness

Module `arko_workflows::freshness`, defined in [freshness tracking](src/freshness/mod.rs).

Version-based tracking detects stale reads of files, directory trees, memory tiers, and workflow-defined resources. Actors include the task ID, so concurrent runs of the same agent are tracked separately. The tracker records explicit observations and mutations. It does not watch the filesystem for outside changes.

| Public type | Fields or variants. Purpose |
| --- | --- |
| `ResourceId` | `File(PathBuf)`, `DirectoryTree(PathBuf)`, `MemoryTier(String)`, `Custom { namespace: String, key: String }`. Resource identity. |
| `ActorId` | `task_id: Uuid`, `agent_name: String`, built with `fn new(task_id: Uuid, agent_name: impl Into<String>) -> Self`. |
| `ToolResourceEffect` | `ReadFile { parameter: String }`, `ReadDirectoryTree { parameter: String }`, `WriteFile { parameter: String }`. `parameter` names the tool argument that holds the path string. |
| `ContextFreshnessConfig` | `block_on_conflict: bool`, `tool_effects: HashMap<String, ToolResourceEffect>`. The default blocks conflicts and uses the mappings below. |
| `FreshnessConflict` | `resource: ResourceId`, `observed_version: u64`, `current_version: u64`, `last_writer: Option<ActorId>`. A read that has become stale. |
| `FreshnessSnapshot` | Opaque tracking state (private fields). `Default` is empty. `ResourceTracker::snapshot` and `from_snapshot` round-trip it, including reads and writes. |

All six types implement `Debug`, `Clone`, `Serialize`, and `Deserialize`. `ResourceId` and `ActorId` also implement `PartialEq`, `Eq`, and `Hash`, and `ContextFreshnessConfig` and `FreshnessSnapshot` implement `Default`. Enums serialize with their Rust variant names, for example `{"MemoryTier":"notes"}` and `{"ReadFile":{"parameter":"path"}}`.

| Default tool mapping | Effect and argument |
| --- | --- |
| `read_file` | `ReadFile { parameter: "path" }` |
| `list_files` | `ReadDirectoryTree { parameter: "directory" }` |
| `write_file`, `edit_file`, `apply_diff` | `WriteFile { parameter: "path" }` |
| `Read` (Claude Code) | `ReadFile { parameter: "file_path" }` |
| `Write`, `Edit`, `MultiEdit` (Claude Code) | `WriteFile { parameter: "file_path" }` |
| `NotebookEdit` (Claude Code) | `WriteFile { parameter: "notebook_path" }` |

A Claude Code agent's built-in calls pass the workflow's execution middleware, so the Claude Code mappings track them as the arko file tools are tracked. Claude Code's `Bash` is not tracked, like a shell command run through arko's terminal tools.

`ContextFreshnessConfig::tool_effect(self, tool_name: impl Into<String>, effect: ToolResourceEffect) -> Self` adds or replaces a mapping. Assign `tool_effects` to replace them all. Fields omitted in JSON take the `Default` values. A given `tool_effects` replaces the default mappings whole.

With a tracker configured, the workflow checks each mapped write before the tool runs. When it overlaps context the agent read that another actor has since changed, the call is rejected with feedback to re-read if `block_on_conflict` is set, and allowed otherwise. After a successful mapped tool call, the read or write is recorded. For a write, every active stale reader receives a notice at its next turn boundary (a wait it is in goes on), and `OnFreshnessConflict` fires once per stale reader. An `Abort` from that hook stops the run. The write's own result stands.

### Finished readers

A completed task or one waiting for input or a decision keeps its reads. It stops receiving notices and triggering `OnFreshnessConflict`. The workflow drops unread queued notices and forgets reads for tasks that can't continue. After checkpoint restore all recorded readers count as finished until continued.

On `continue_agent` or `resume_agent`, one message lists resources other actors changed since the task read them. It advises rereading before editing or relying on them. The message ends the continuation prompt or appears as a context update before the resumed turn. With `block_on_conflict`, stale reads still block writes until the agent rereads the resource.

### Resource tracker

Methods on `ResourceTracker`.

| Signature | Purpose and behavior |
| --- | --- |
| `fn new(workspace: PathBuf, config: ContextFreshnessConfig) -> Self` | Empty tracker rooted at the workspace. |
| `fn from_snapshot(workspace: PathBuf, config: ContextFreshnessConfig, snapshot: FreshnessSnapshot) -> Self` | Restore tracking state with the given workspace and configuration. Every recorded reader counts as finished. |
| `fn snapshot(&self) -> FreshnessSnapshot` | Clone of all tracking state. |
| `fn config(&self) -> &ContextFreshnessConfig` | The configuration. |
| `fn resource_for_tool(&self, tool_name: &str, parameters: &HashMap<String, Value>) -> Option<(ResourceId, bool)>` | Resolve a mapped tool's path argument. The boolean is `true` for a write. `None` for an unmapped tool, a missing or non-string argument, or a path no tool can open (one with a NUL byte). Paths resolve as the built-in file tools open them, with `arko_agents::utils::resolve_path`. Surrounding whitespace is trimmed, `~` and `$VAR` are not expanded, a relative path is joined to the workspace, and `.` and `..` are resolved lexically. Symlinks are not resolved, so two spellings of one file through a link are two resources. |
| `fn record_read(&self, actor: &ActorId, resource: ResourceId)` | Record the resource's current version as the actor's observation, replacing an earlier one. A new resource starts at version zero. |
| `fn check_write(&self, actor: &ActorId, resource: &ResourceId) -> Vec<FreshnessConflict>` | The actor's overlapping observations whose resource has since reached a newer version last written by another actor. No prior read means no conflict. Reports only. It does not block anything. |
| `fn record_write(&self, actor: &ActorId, resource: ResourceId) -> Vec<ActorId>` | Record a successful mutation, incrementing the affected versions, setting the last writer, and returning the other actors with affected reads, except finished ones (see `finish_actor`). A file write also increments already tracked directory trees that contain it. |
| `fn clear_actor(&self, actor: &ActorId)` | Remove the actor's observations. Its writes and the resource versions remain. |
| `fn finish_actor(&self, actor: &ActorId, continued: bool)` | The actor's task stopped. With `continued`, keep its reads but leave it out of `record_write`'s result (no notices). Otherwise `clear_actor`. The engine calls this when it records a task. |
| `fn resume_actor(&self, actor: &ActorId) -> Vec<ResourceId>` | The actor's task runs again. It is included in `record_write` again, and the resources it read that another actor changed since are returned, sorted (files, directory trees, memory tiers, custom). |

Resources overlap when they are identical, or when a directory tree that was read contains a written file. Memory and custom resources overlap only by exact identity. `record_read` and `record_write` use their arguments as supplied, so resources constructed manually need consistently normalized paths.

## Completion verification

Defined in [verification/mod.rs](src/verification/mod.rs), and run by the [engine](src/workflow/engine.rs). All public types and the protocol constant are in the prelude.

Register a `CompletionVerifierConfig` with `WorkflowBuilder::completion_verifier` to have another registered agent review `complete_task` calls. Reviews run in registration order. A rejection sends feedback to the target for repair. Too many correctness rejections fail the task.

Name targets by registration name. `build` requires at least one target, so a verifier applies only to agents you name. It never reviews itself, even if listed. Use distinct configuration names. The target task ID and configuration name identify the repair counts and conversation to reuse.

A stop interrupts a review without a decision and cancels the target instead of failing it. A completion after the [graceful stop](#graceful-stop) notice reports progress and skips review. The continuation after restart gets a normal review.

Both the target and the verifier must call `complete_task`. Text replies bypass review, so `build` rejects `AgentToolConfig::text_reply_ends_task` for either role. The same check applies when starting a run with its own configuration, including a subagent.

### `CompletionVerifierConfig`, `VerificationKind`, and `RepairContextConfig`

`CompletionVerifierConfig` implements `Debug`, `Clone`, `Serialize`, and `Deserialize`. Its public fields are these:

| Field | Type | Purpose and constructor default |
| --- | --- | --- |
| `name` | `String` | Configuration name. Appears in records and feedback. |
| `verifier_agent` | `String` | Registered agent that reviews the completion. |
| `target_agents` | `HashSet<String>` | Target registration names. Empty from the constructors, and at least one is required by `build`. |
| `kind` | `VerificationKind` | `Correctness`, or advisory `Efficiency`. Set by the constructor. |
| `instructions` | `String` | Reviewer instructions. Defaults below. |
| `max_minor_rejections` | `u32` | `3` for correctness, `2` for efficiency. |
| `max_major_rejections` | `u32` | `0` for both kinds. |
| `reuse_conversation` | `bool` | `false`. Also `false` when omitted in JSON. |
| `repair_context` | `Option<RepairContextConfig>` | `None`. Also `None` when omitted in JSON. |
| `include_prior_findings` | `bool` | `true` (also when omitted in JSON). A new review of a task after an earlier verdict (without conversation reuse) is given that verdict and its findings. |
| `max_format_retries` | `u32` | `1` (also when omitted in JSON). How many times an unparseable verdict is asked for again before the review counts as failed. |
| `max_review_retries` | `u32` | `1` (also when omitted in JSON). How many failed reviews of one task are retried before the task pauses and the run call returns `VerifierFailed`. |

`VerificationKind` has the variants `Correctness` and `Efficiency` and implements `Copy`, `Clone`, `PartialEq`, `Eq`, and Serde. `RepairContextConfig` implements `Clone`, `PartialEq`, `Eq`, and Serde and has one public field, `max_bytes: usize`, the byte budget for repair-delta text. Neither configuration implements `Default`.

| Signature on `CompletionVerifierConfig` | Parameters and result |
| --- | --- |
| `pub fn correctness(name: impl Into<String>, verifier_agent: impl Into<String>) -> Self` | Correctness gate. The default instructions are "Check correctness, completeness, and maintainability. Inspect the actual workspace rather than trusting the candidate summary." |
| `pub fn efficiency(name: impl Into<String>, verifier_agent: impl Into<String>) -> Self` | Advisory efficiency gate. The default instructions are "Look for avoidable repeated work, poor asymptotic behavior, unnecessary I/O or API calls, and needless resource use. Do not demand speculative optimization." |
| `pub fn target(mut self, agent: impl Into<String>) -> Self` | Add a target registration name. Duplicates collapse. |
| `pub fn instructions(mut self, instructions: impl Into<String>) -> Self` | Replace the reviewer instructions. |
| `pub fn minor_rejection_cap(mut self, cap: u32) -> Self` | Number of minor rejections allowed. |
| `pub fn major_rejection_cap(mut self, cap: u32) -> Self` | Number of major rejections allowed (correctness only). |
| `pub fn reuse_conversation(mut self, enabled: bool) -> Self` | Continue the earlier verifier conversation when the same target task is reviewed again and that verifier result is available. Otherwise start a new review. |
| `pub fn repair_context(mut self, max_bytes: usize) -> Self` | Enable repair-delta injection with `max_bytes.max(1_024)`. Does not enable conversation reuse, which repair deltas require. |
| `pub fn include_prior_findings(mut self, enabled: bool) -> Self` | Opt out (`false`) of giving a new review the prior findings. |
| `pub fn format_retries(mut self, retries: u32) -> Self` | Set `max_format_retries`. |
| `pub fn review_retries(mut self, retries: u32) -> Self` | Set `max_review_retries`. |

Correctness checks count minor and major rejections separately. The first rejection beyond the corresponding limit fails the task. A major limit of zero means the first major rejection fails it. Efficiency checks count major rejections as minor and ignore the major limit. They stop at the minor limit, so zero disables them.

**A failed review doesn't fail the target.** A review fails if the verifier returns an error, pauses, or still gives an unusable verdict after `max_format_retries` requests to correct the format.

- For the first `max_review_retries` failures, the workflow rejects the completion with a message explaining that the review failed without a decision. The agent calls `complete_task` again for another review.
- On the next failure, the workflow neither accepts nor rejects the completion. It tells the agent no decision was made and pauses the task for the caller. The run call returns `WorkflowError::VerifierFailed { verifier, agent, task_id, reason }`. Even inside another agent's call, the task gets status `Paused`, fires `OnAgentPaused`, and pauses for error recovery with cause `Middleware`.

Pass `Workflow::agent_result(task_id)` to `continue_agent`. The prompt becomes the agent's next message and the next `complete_task` gets a new review. `resume_agent` with `AgentResume::ContinueAfterError` does the same. `AgentResume::FailAfterError` fails the task.

The workflow tracks failed reviews per target task and verifier. Completion or a pause of this kind clears the count. Rejection counts and repair baselines persist across continuations.

The first review covers the whole task. With conversation reuse, the continued review gets the previous verdict, new completion summary, and focused instructions. Without reuse, a new review gets the prior verdict and findings from the same configuration and checks each finding unless `include_prior_findings` is off.

A repair delta also requires context freshness tracking. It covers tracked files in the workspace and new memory entries the verifier can read. It may include truncated text or content hashes when full text is unavailable. It excludes directory trees and custom resources. Inspect affected artifacts too. `repair_context` clamps the byte budget. Direct field assignment and deserialization don't.

### Verdict protocol and records

`pub const VERIFIER_OUTPUT_CONTRACT: &str` holds the plain-text response instructions included in verifier prompts. The first non-empty line of the verifier's completion summary must be `ACCEPTED`, `REJECTED_MINOR`, or `REJECTED_MAJOR`. Rejections require non-empty feedback on the following lines. Acceptance may omit it. Leading blank lines, whitespace around the decision, and CRLF line endings are accepted. JSON, Markdown wrappers, and feedback on the decision line are not. Everything after the decision line is opaque feedback. A malformed response gets `max_format_retries` continuations (one by default) asking for a corrected format. If it is still unusable, the review has failed (see above).

`VerificationDecision` implements `Clone`, `PartialEq`, `Eq`, and Serde:

| Rust variant | Serde value | Meaning |
| --- | --- | --- |
| `Approved` | `"approved"` | Protocol `ACCEPTED`. The gate passes. |
| `RejectedMinor` | `"rejected_minor"` | Bounded corrections requested. |
| `RejectedMajor` | `"rejected_major"` | Major correctness issue. Efficiency gates record it as `RejectedMinor`. |

`VerificationRecord` implements `Clone` and Serde. Its public fields are these:

```rust
pub timestamp: chrono::DateTime<chrono::Utc>;
pub target_task_id: uuid::Uuid;
pub target_agent: String;
pub verifier_name: String;
pub verifier_agent: String;
pub verifier_task_id: uuid::Uuid;
pub decision: VerificationDecision;
pub feedback: String;
```

A record identifies the reviewed task and agent, the configuration, the reviewing agent and its run, the time, the effective decision (after the efficiency conversion), and the trimmed feedback. Records are available in `SharedContext::verification_records` and in checkpoints. Repair counts and delta baselines for a task are cleared when it completes successfully.

## Tool-result distillation

Defined in [distillation/mod.rs](src/distillation/mod.rs), with registration and order in the [engine](src/workflow/engine.rs). Both public types implement `Clone` and Serde and are in the prelude.

Use `WorkflowBuilder::distiller` to register a `DistillationConfig` that replaces large tool outputs with model summaries. Name at least one agent and one tool. All filters must match. You can include `read_file`, for example to extract details from a large file. Tools such as `read_memory` that opt out via `Tool::allow_result_interception` can't be distilled.

Distillers run in registration order after global and per-agent interceptors. Each receives the previous stage's output. After a stop they make no requests and return the output unchanged.

Each request starts a fresh conversation through the workflow's LLM client with the configured model, reasoning, and output limit. It includes the initial task prompt, tool name and parameters, and current output. The distiller disables prompt caching where possible because no later request reuses the output. ChatGPT OAuth caches implicitly and receives no cache setting.

The distiller estimates input at 3 bytes per token. If that estimate plus the output limit exceeds `LLMClient::max_input_tokens` for its model, it skips the request. The output stays unchanged, no charge applies, and the record's `rejection` starts with `skipped:`. After distillation the agent's overflow guard still shortens outputs too large for its own model (see arko_agents' *Tool result size*).

### `DistillationConfig`

| Public field | Type | Purpose and default from `new` |
| --- | --- | --- |
| `name` | `String` | Configuration name used in records, errors, and cost descriptions. |
| `model` | `arko_ai::Model` | Distillation model supplied by the caller. |
| `target_agents` | `HashSet<String>` | Registration names to match, as given to `WorkflowBuilder::agent` (not `AgentConfig::name`). Required, so `build` rejects an empty set. |
| `target_tools` | `HashSet<String>` | Tool names to match. Required, so `build` rejects an empty set. |
| `min_chars` | `usize` | Minimum input size in Unicode scalar values, inclusive. Default `8_000`. |
| `max_output_tokens` | `Option<usize>` | Generation limit including reasoning tokens. `None` (default) uses `default_max_output_tokens()` (16,000 or the model's `Model::max_output_tokens` if known and smaller). An explicit value, including a number in JSON, must be positive and applies to every request. ChatGPT OAuth rejects limits, so arko_ai omits them and warns once if you set one. |
| `instructions` | `String` | Content-preservation instructions. Default below. |
| `reasoning` | `Option<arko_ai::ReasoningConfig>` | Default `None`. Omitted from JSON when `None` and `None` when omitted. |

| Signature on `DistillationConfig` | Parameters and result |
| --- | --- |
| `pub fn new(name: impl Into<String>, model: arko_ai::Model) -> Self` | Configuration with the defaults above. The default instructions are "Preserve every fact relevant to the task, exact errors, paths, identifiers, constraints, and actionable details. Remove repetition and irrelevant bulk. Never invent facts." |
| `pub fn target_agent(mut self, agent: impl Into<String>) -> Self` | Add an agent registration-name filter. Duplicates collapse. |
| `pub fn target_tool(mut self, tool: impl Into<String>) -> Self` | Add a tool-name filter. Duplicates collapse. |
| `pub fn min_chars(mut self, chars: usize) -> Self` | Inclusive size threshold. `0` also admits empty output. |
| `pub fn max_output_tokens(mut self, tokens: usize) -> Self` | Set the token limit. `build` rejects zero. |
| `pub fn default_max_output_tokens(&self) -> usize` | The limit sent when none is set. |
| `pub fn instructions(mut self, instructions: impl Into<String>) -> Self` | Replace the instructions. |
| `pub fn reasoning(mut self, reasoning: arko_ai::ReasoningConfig) -> Self` | Set reasoning. `build` rejects a reasoning configuration for a different provider than the model's. |

`DistillationConfig` has no `Default` implementation. `build` validates the token limit, the reasoning provider, and the targets (at least one agent and one tool, and each agent must be registered). A target tool no agent is configured with is logged as a warning. A summary replaces the tool result only when the response has no refusal, stops with `StopReason::EndTurn` or `StopReason::StopSequence`, and contains non-empty text. Otherwise the raw result is kept:

- A refusal or truncation logs a warning and returns `InterceptedResult::Unchanged` without retry. Refusals include `GenerationResponse::refusal` even with text and `arko_ai::Error::Refusal` such as an OpenRouter moderation 403. `StopReason::is_truncated` covers `MaxTokens` at the output limit and `ContextWindowExceeded`.
- Model errors, empty text, and other stop reasons are interceptor errors. The policy may retry before keeping the raw result. This includes `StopReason::Other("unknown")` when no stop reason confirms completion (OpenRouter `finish_reason: null` or Anthropic `stop_reason: null`).

A finished, non-empty summary replaces the result even when it is longer than the input. `max_output_tokens` caps generation and does not guarantee compression. With an OpenAI API key and with Anthropic, reasoning (thinking) tokens count against `max_output_tokens`, and on Anthropic a manual thinking budget must stay below it unless interleaved thinking is enabled. A limit too small for the model's reasoning yields truncated summaries, which are charged but not used. ChatGPT OAuth requests send no output limit.

Each distillation charges its billed amount, `response.usage.billed()` (zero for subscription calls such as ChatGPT OAuth), as a **manual workflow cost** with the description `distillation: <name>` and agent, task, and tool metadata. The charge counts toward the workflow budget but not toward the agent's own LLM spend. Warning and exceeded hooks fire as applicable, and the managed driver enforces an exceeded workflow budget. Every response the model returns is charged and recorded, including refused, truncated, and empty ones, since they are billed too. Each retry of an interceptor error is another billed call. The distillation record is added after the budget hooks succeed.

### `DistillationRecord`

```rust
pub timestamp: chrono::DateTime<chrono::Utc>;
pub task_id: uuid::Uuid;
pub agent_name: String;
pub tool_name: String;
pub config_name: String;
pub input_chars: usize;
pub output_chars: usize;
pub cost: f64;
pub rejection: Option<String>;
```

Each record identifies the task, agent registration name, tool, and configuration. It includes the UTC time, input and output sizes in Unicode scalar values, and billed dollar cost. `output_chars` counts generated text with newlines between text parts. This includes any `Refusal::partial_output` removed from the message by a safety classifier or content filter but excludes the refusal explanation.

`rejection` is `None` when the summary replaced the output. Otherwise it reports a refusal, stop reason, missing text, or skipped request. A request skipped for exceeding the distiller's input limit has zero `output_chars` and `cost`. JSON omits `rejection` when `None` and defaults to `None` when absent. See `SharedContext::distillation_records` and checkpoints for the records.

## Budget and cost accounting

Defined in [budget/mod.rs](src/budget/mod.rs). See [Imports and feature map](#imports-and-feature-map) for prelude exports. Monetary amounts, limits, thresholds, and totals are in dollars. The workflow truncates running workflow and per-agent totals to whole micro-dollars. The ledger keeps the original `f64` amounts, so the sum can differ slightly from the running total.

### `BudgetManager`

Thread-safe workflow spend, per-agent LLM spend and limits, and a detailed ledger. Fields are private, and there is no `Default` implementation. The manager records costs and reports thresholds. It neither cancels agents nor fires hooks. The managed workflow driver does both.

| Signature | Parameters, return, and behavior |
| --- | --- |
| `pub fn new(limit: Option<f64>, warning: Option<f64>) -> Self` | Zero spend, an empty ledger, and no agent limits. `None` disables the corresponding workflow threshold. |
| `pub fn from_ledger(limit: Option<f64>, warning: Option<f64>, ledger: CostLedger) -> Self` | Restore totals from ledger entries, rebuilding per-agent spend from `CostSource::Agent` entries. A warning threshold already reached counts as fired. Agent limits start empty. |
| `pub fn add_agent_cost(&self, agent_name: &str, usage: &arko_ai::UsageInfo) -> AddCostResult` | Add an agent entry for `usage.billed()` (zero for subscription calls such as ChatGPT OAuth, whose estimated cost stays in the stored usage), with a copy of the usage, the current time, and no metadata. Update workflow and agent spend. |
| `pub fn with_exceeded_policy(self, policy: BudgetExceededPolicy, wait_for_raise: bool) -> Self`, `exceeded_policy(&self)`, `waits_for_raise(&self)` | The policy over the limits (default `Pause`, no waiting for a raise in runs the host started). The builder sets it. |
| `pub fn set_limit(&self, limit: Option<f64>)` | Change the workflow limit while agents run (see `Workflow::set_budget`). A limit that brings spend within it lets the next crossing be reported. Wakes the runs waiting for a raise. |
| `pub fn set_agent_limit(&self, agent_name: impl Into<String>, limit: f64)`, `clear_agent_limit(&self, agent_name: &str)` | Set, replace, or remove the agent's limit. Wakes the runs waiting for a raise. |
| `pub fn agent_limits(&self) -> HashMap<String, f64>` | The agents' limits. |
| `pub fn hold_reason(&self, agent_name: &str) -> Option<String>` | Under `Pause`, why a run of the agent is held (the workflow's or its own limit is exceeded, or a plan budget window). `None` under `Cancel` or within budget. |
| `pub fn record_plan_usage(&self, usage: &arko_ai::PlanUsage) -> Vec<PlanBudgetCrossing>`, `set_plan_limits(&self, limits: PlanBudget)`, `plan_limits(&self)`, `plan_spent(&self) -> PlanUsageSpent`, `plan_spent_of(&self, plan: arko_ai::SubscriptionPlan) -> PlanUsageSpent`, `plan_exceeded(&self) -> Option<PlanBudgetCrossing>`, `plan_state(&self) -> PlanBudgetState` | Track [plan budgets](#plan-budgets). Each report updates the named plan and returns newly exceeded windows once per crossing. Changing limits wakes waiting runs. Inspect current limits, points used for one plan or the maximum per window, and checkpoint state. An exceeded window exposes `plan`, `window`, `used`, and `limit`. For example, `describe()` returns `Claude Code five-hour window 25.4 of 25 points`. |
| `pub fn agent_limit(&self, agent_name: &str) -> Option<f64>` | The agent's limit, if set. |
| `pub fn agent_spent(&self, agent_name: &str) -> f64` | Recorded agent LLM spend. Zero for an unknown name. |
| `pub fn is_agent_exceeded(&self, agent_name: &str) -> bool` | Whether agent spend is strictly greater than its limit. |
| `pub fn add_manual_cost(&self, amount: f64, description: &str, metadata: Option<String>) -> AddCostResult` | Add a manual entry with the current time and optional free-form metadata. Update workflow spend only. |
| `pub fn total_spent(&self) -> f64` | Running workflow spend. |
| `pub fn is_exceeded(&self) -> bool` | Whether workflow spend is strictly greater than the limit. `false` without a limit. |
| `pub fn check_warning(&self) -> bool` | `true` once, the first time spend is at or above the warning threshold. The call consumes the notification. |
| `pub fn remaining(&self) -> Option<f64>` | `limit - spent`, floored at zero. `None` without a limit. |
| `pub fn limit(&self) -> Option<f64>` | The workflow limit, as it is now. |
| `pub fn snapshot_ledger(&self) -> CostLedger` | Clone of the ledger. |
| `pub fn ledger_len(&self) -> usize` | The number of ledger entries, one more per cost added (agent or manual), never fewer while the workflow runs. A host that derives figures from the ledger recomputes them when it changes instead of cloning the ledger on every read. |
| `pub fn totals_by_agent(&self) -> BTreeMap<String, CostTotals>` | Each agent's running totals (billed, at list prices, tokens, calls), kept as costs are added. |

The recording methods keep a cost even when it exceeds the budget, and their result consumes a newly reached warning. The manager does not validate its inputs. Supply finite, nonnegative values. `WorkflowBuilder` validates configured limits and thresholds, and `Workflow::add_manual_cost` validates the amount, fires the budget hooks, and returns `WorkflowError::BudgetExceeded`.

### Cost data types

`CostSource` implements `Debug`, `Clone`, and Serde:

```rust
pub enum CostSource {
    Agent { agent_name: String, usage: Box<arko_ai::UsageInfo> },
    Manual { description: String },
}
```

`Agent` keeps the agent's registration name and full usage breakdown, including the estimated cost of subscription calls whose billed `amount` is zero. `Manual` keeps a free-form description. Distillation charges are manual entries.

`CostEntry` implements `Debug`, `Clone`, and Serde. Its public fields are these:

```rust
pub amount: f64;
pub source: CostSource;
pub timestamp: chrono::DateTime<chrono::Utc>;
pub metadata: Option<String>;
```

`amount` is the dollar charge as recorded. `timestamp` is when it was recorded. `metadata` is free-form accounting context with no prescribed schema.

`CostLedger` implements `Debug`, `Clone`, `Default` (empty), and Serde. Its one public field, `entries: Vec<CostEntry>`, is in insertion order. `pub fn total(&self) -> f64` sums the entry amounts.

`AddCostResult` implements `Debug` and `Clone`. Its public fields are these:

| Field | Type | Meaning |
| --- | --- | --- |
| `new_total` | `f64` | Running workflow total after the addition. |
| `warning_triggered` | `bool` | This addition reached the warning threshold for the first time. |
| `exceeded` | `bool` | The workflow limit is exceeded after this addition (not only on the first crossing). |
| `exceeded_crossed` | `bool` | This addition exceeded the limit, the first over it since spend was last within it (a raise can bring it back within). |

### Budget holds

Budgets are soft limits. Spending is only known after a model request completes, so the request that crosses a limit is always paid for, and a run can end slightly above its budget. The limit stops the requests after it.

`BudgetExceededPolicy` (`Debug`, `Clone`, `Copy`, `PartialEq`, `Eq`, `Default`, Serde in snake case) has two variants, set with `WorkflowBuilder::budget_exceeded_policy`:

- `Pause` (default) lets tool calls finish and holds each agent over its own or the workflow's budget before its next model request. New runs start but wait at their first request. No agents are cancelled. The task pauses with `arko_agents::ErrorRecoveryCause::BudgetExceeded` regardless of `llm_error_policy` (see `TurnContextSource::hold_request`). The error recovery policy doesn't decide these pauses and `Limited` doesn't count them.

  A delegated agent or completion verifier inside a tool call waits with status `waiting (budget_exceeded)`. Host runs also wait with `wait_for_budget_raise(true)`. A stop ends the wait. Otherwise the host gets `WorkflowError::AgentPaused` with `AgentPause::ErrorRecovery { cause: BudgetExceeded, .. }`. The workflow records `Paused` and fires `OnAgentPaused`.

  Raising the limit with `set_budget` or `set_agent_budget` releases waiting runs immediately without a note to the model. Continue a paused run with `resume_agent(.., AgentResume::ContinueAfterError { note: None })`. If still over budget, it pauses again immediately.

  `OnBudgetExceeded` fires once per crossing of the workflow limit. Charges arrive as agents report them. Outstanding requests (at most about one per running agent) can take spending over the limit. Claude Code checks before each turn and at each message during a turn. A hold interrupts the turn and release resumes the session.

- Under `Cancel`, exceeding the workflow budget cancels each driven agent at its next event. Its call returns `BudgetExceeded`. An agent that exceeds its own budget is cancelled at its usage report and returns `AgentBudgetExceeded`. The workflow refuses later run calls while the applicable budget is exceeded. `OnBudgetExceeded` fires for every charge over the limit. `Workflow::reopen_agent` continues a cancelled run once the budget is raised.

If the host can raise the limit during the run, call `set_budget` from another task or a UI. Otherwise use the approach in the forge example:

1. Wait for `budget_blocked()` alongside the run call or handle `AgentPaused` with cause `BudgetExceeded`.
2. Save a checkpoint with `Workflow::checkpoint` and exit. Keep any pending run call alive until the save finishes so the checkpoint captures its agents' state.
3. Resume with a higher budget. Call `recover_agent` for previously active runs and `resume_agent` for paused ones. A delegated run waiting for a budget increase replays its pause and continues.

#### Limits on resume

Checkpoints save current limits, including live changes, in `WorkflowState::budget_limits`. On `resume_from`, compare each workflow and agent limit separately. If the builder sets no limit, none applies. Otherwise use the builder's limit unless the checkpoint recorded a higher one. Older checkpoints without `budget_limits` use the builder's settings.

You can therefore raise a limit on resume. Reusing the original builder preserves a live increase but not a decrease.

### Plan budgets

Plan budgets measure subscription usage in percentage points. For example, `WorkflowBuilder::plan_budget(PlanBudget::none().five_hour(25.0).seven_day(5.0))` allows 25 points in the five-hour window and 5 in the seven-day window. Agents emit `AgentEvent::PlanUsageReported` from Claude Code's `rate_limit_event` and ChatGPT OAuth's `x-codex-*` headers.

- The reported duration identifies the window. The workflow counts 300 minutes as five hours and 10,080 minutes as seven days. It ignores other lengths. Without a reported duration, the primary window counts as five hours and the secondary as seven days.
- Each window starts at its first reported level. Usage equals the latest level minus that baseline plus usage from earlier periods.
- A reset time more than a minute later starts a new period. Without reset times a drop in usage signals a reset. The workflow keeps points from the previous period and starts the new one at zero. It ignores a lower level with the same reset time as a late report.

The workflow tracks each plan from its own first report. `PlanUsage::plan` identifies `SubscriptionPlan::ChatGpt` for ChatGPT OAuth and `SubscriptionPlan::ClaudeCode` for Claude Code. `five_hour` and `seven_day` apply to both plans. `PlanBudget::chatgpt` and `PlanBudget::claude_code` accept `PlanLimits { five_hour, seven_day }` to override the limits for one plan:

```rust
// ChatGPT: 25 points of its seven-day window; Claude Code: 85 points of its
// five-hour window. The dollar budget counts only what is billed:
// subscription calls (ChatGPT OAuth, Claude Code without metered billing)
// count as $0.
let workflow = Workflow::builder()
    .budget(35.0)
    .plan_budget(
        PlanBudget::none()
            .chatgpt(PlanLimits::none().seven_day(25.0))
            .claude_code(PlanLimits::none().five_hour(85.0)),
    )
    .build()?;
```

`PlanBudget::limit_for(plan, window)` gives the limit that applies to a plan's window. `Workflow::plan_usage_spent_of(plan)` gives one plan's points, and `plan_usage_spent()` the most any plan has used of each window, which for a run on one plan is that plan's.

Plan usage is account-wide. The latest report from any agent on the plan updates the shared windows. Other activity on the plan during the run counts too, including other runs and interactive sessions. Like dollar budgets, plan budgets are soft limits. Usage is known only after a request completes, so requests in flight can take the run over budget.

Exceeding any plan window affects all agents regardless of plan. `OnBudgetExceeded` fires once per crossing with the plan and window in its [metadata](#hookpoint-variants). The dollar budget's `BudgetExceededPolicy` applies:

- `Pause` holds agents before their next request. The error names the plan and window, for example `Claude Code five-hour window 85.4 of 85 points`. Nested runs wait and `budget_blocked()` includes these holds. Raise the limit with `set_plan_budget` to release waiting runs.
- `Cancel` cancels agents and refuses later runs with `WorkflowError::PlanBudgetExceeded`.

`WorkflowState::plan_budget` saves the limits and usage for each plan. A resumed run counts from the original baseline, not the resume time. Each general or plan-specific window limit follows the dollar rule above. If the builder sets a limit, a higher saved limit takes precedence. Otherwise there's no limit.

A checkpoint without `plan_budget` uses the builder's settings and starts counting from scratch. Older checkpoints with usage but no plan keep that usage under the general limits until the first plan to report takes it over. Resume those runs with agents on the original plan.

## Durable steps

Defined in [durable/mod.rs](src/durable/mod.rs). Module `arko_workflows::durable`. The prelude re-exports every public type except `DurableStore`. Durable steps replay recorded outputs of explicitly identified operations and hold uncertain outcomes for reconciliation. The `Workflow` methods require configured persistence. `DurableStore` can also be constructed directly.

In the signatures below, `Serialize` is `serde::Serialize`, `DeserializeOwned` is `serde::de::DeserializeOwned`, and `Future` is `std::future::Future`.

### Step specifications, execution context, and reconciliation

| Type | Public fields or variants | Purpose and defaults |
|---|---|---|
| `DurableStepSpec` | `key: String`, `instance: Option<String>`, `version: String`, `retry_policy: DurableRetryPolicy` | Stable operation definition. `new(key)` sets `instance = None`, `version = "v1"`, and `retry_policy = Never`. Key plus instance identify the step. The version and the hash of the serialized input must match the recorded definition. |
| `DurableRetryPolicy` | `Never`. `WhenDefinitelyNotCompleted { max_attempts: u32 }`. `RetrySafe { max_attempts: u32 }` | Default `Never`. `WhenDefinitelyNotCompleted` retries after a resolver confirms the operation did not complete. `RetrySafe` retries an uncertain operation without reconciliation. `max_attempts` includes the first attempt and is treated as at least one. |
| `DurableStepStatus` | `Started`, `Completed`, `InDoubt`, `PermanentlyFailed` | Journal states. A `Started` step without a later record is treated as in doubt on replay. |
| `DurableStepContext` | `workflow_run_id: Uuid`, `step_id: Uuid`, `operation_id: String`, `attempt: u32` | Closure input. The IDs are stable across retries. `attempt` starts at 1. Use `operation_id` as an idempotency or receipt-lookup key with external services. |
| `InDoubtContext` | `workflow_run_id: Uuid`, `step_id: Uuid`, `operation_id: String`, `attempt: u32`, `reason: Option<String>` | Details of an uncertain attempt for resolvers and operators. |
| `InDoubtResolution<O>` | `Completed(O)`. `DefinitelyNotCompleted`. `StillInDoubt { reason: String }`. `PermanentlyFailed { reason: String }` | They record the recovered output, allow a retry the policy permits, keep the step in doubt with a reason, and record a permanent failure, in that order. |

`DurableStepSpec`, `DurableRetryPolicy`, and `DurableStepStatus` implement `Clone` and Serde. The retry policy and status implement `PartialEq` and `Eq`, and the status also implements `Copy`. Both context types implement `Clone`.

```rust
impl DurableStepSpec {
    pub fn new(key: impl Into<String>) -> Self;
    pub fn instance(mut self, instance: impl Into<String>) -> Self;
    pub fn version(mut self, version: impl Into<String>) -> Self;
    pub fn retry_policy(mut self, policy: DurableRetryPolicy) -> Self;
    pub fn display_key(&self) -> String;
}
impl DurableStepContext {
    pub fn operation_id(&self) -> &str;
}
#[async_trait::async_trait]
pub trait ResolveInDoubt<I, O>: Send + Sync {
    async fn resolve(
        &self, context: &InDoubtContext, input: &I,
    ) -> Result<InDoubtResolution<O>, WorkflowError>;
}
```

`instance`, `version`, and `retry_policy` set the matching field. `display_key` returns `key` or `key[instance]`. `operation_id()` borrows the operation ID. Implement `ResolveInDoubt` to check an external system using the attempt context and the original input. Resolver errors propagate.

A spec is validated whenever a step executes or an operator resolution is applied. The key and version must contain non-whitespace characters, and the key and instance must not contain newline, carriage return, or NUL. An invalid spec returns `BuilderInvalid`. `None` and `Some("")` instances are the same identity. Reusing an identity with a different input or version returns `DurableDefinitionMismatch`. Give a separate operation its own key or instance.

### DurableStore

`DurableStore` has no public fields. It keeps one run's append-only JSONL journal at `<run_dir>/durable/journal.jsonl`.

```rust
impl DurableStore {
    pub fn new(workflow_run_id: Uuid, run_dir: PathBuf) -> Self;
    pub fn journal_path(&self) -> &std::path::Path;
    pub fn workflow_run_id(&self) -> Uuid;
    pub async fn execute<I, O, F, Fut>(
        &self, spec: &DurableStepSpec, input: &I, execute: F,
    ) -> Result<O, WorkflowError>
    where
        I: Serialize,
        O: Serialize + DeserializeOwned,
        F: FnOnce(DurableStepContext) -> Fut,
        Fut: Future<Output = Result<O, WorkflowError>>;
    pub async fn execute_with_resolver<I, O, F, Fut, R>(
        &self, spec: &DurableStepSpec, input: &I, execute: F, resolver: &R,
    ) -> Result<O, WorkflowError>
    where
        I: Serialize + Sync,
        O: Serialize + DeserializeOwned,
        F: FnOnce(DurableStepContext) -> Fut,
        Fut: Future<Output = Result<O, WorkflowError>>,
        R: ResolveInDoubt<I, O>;
    pub async fn list_in_doubt(&self) -> Result<Vec<InDoubtContext>, WorkflowError>;
    pub async fn operator_complete<I, O>(
        &self, spec: &DurableStepSpec, input: &I, output: &O,
        actor: &str, reason: &str,
    ) -> Result<(), WorkflowError>
    where I: Serialize, O: Serialize;
    pub async fn operator_permanently_fail<I: Serialize>(
        &self, spec: &DurableStepSpec, input: &I, actor: &str, reason: &str,
    ) -> Result<(), WorkflowError>;
    pub async fn operator_authorize_retry<I: Serialize>(
        &self, spec: &DurableStepSpec, input: &I, actor: &str, reason: &str,
    ) -> Result<(), WorkflowError>;
}
```

| Method | Parameters and behavior |
|---|---|
| `new` | Associate a run UUID and directory. Creates no files and does not check an existing journal's run identity. |
| `journal_path`, `workflow_run_id` | The journal path and run ID. |
| `execute` | Hash the serialized `input`, validate `spec`, and either return the recorded output of a completed step or run `execute(context)` once and journal the outcome. When the closure returns an error or its output cannot be serialized, the attempt is recorded as in doubt with that error as the reason, and `DurableInDoubt` is returned. |
| `execute_with_resolver` | As `execute`, but when an uncertain earlier attempt may not already retry, `resolver` is consulted. `RetrySafe` steps and operator-authorized retries run without consulting it. |
| `list_in_doubt` | Latest `Started` and `InDoubt` attempts, including steps still executing. Order is unspecified. |
| `operator_complete` | Record `output` as the result of the matching unresolved step. It must deserialize as the output type later callers expect. |
| `operator_permanently_fail` | Record a permanent failure. Later execution returns `DurablePermanentlyFailed`. |
| `operator_authorize_retry` | Allow the next execution call to retry, even with `Never`. A configured attempt limit still applies. Does not run the closure. |

The operator methods require an unresolved attempt with a matching version and input, and return `DurableDefinitionMismatch` otherwise. They append records carrying `actor` and `reason` and never rewrite earlier records. They take no execution lease, so resolve steps only after execution has stopped.

A retry happens on a later call. Each call runs the closure at most once. When the configured attempts are exhausted, execution returns `DurableAttemptsExhausted`. Persistence and serialization errors propagate. A completed step replays without running its closure, but external side effects still need idempotency or reconciliation. Executing an identity that is already running on the same store returns `DurableInDoubt`. Locking and active-step protection are per store instance. There is no cross-process lock. Reading the journal tolerates an invalid final record but rejects an invalid earlier one.

## Persistence and checkpoint state

Defined in [persistence/mod.rs](src/persistence/mod.rs), [persistence/state.rs](src/persistence/state.rs). The configuration and manager are in `arko_workflows::persistence`, and the state types in `arko_workflows::persistence::state`. The prelude re-exports `PersistenceConfig`, `CheckpointRetention`, and `EventLog`.

### PersistenceConfig and PersistenceManager

`PersistenceConfig` implements `Debug` and `Clone`. It has no `Default` implementation. `new` sets the defaults below. Build it with `new` and the setters (its public fields can be read and assigned afterwards). It has a private field, so a struct literal doesn't compile outside the crate. `PersistenceManager` implements `Clone` and has private fields. Clones share the durable store, write lock, event log, and task journal.

| Public field | Type | Meaning and default from `new` |
|---|---|---|
| `checkpoint_dir` | `std::path::PathBuf` | The run directory. |
| `auto_checkpoint` | `bool` | Save a checkpoint after each finalized agent result, and once when a run call first returns a stopped run's error. Default `true`. |
| `retain_checkpoints` | `CheckpointRetention` | `KeepAll` (default) keeps every checkpoint and task version. Use `keep_last_checkpoints` to set `KeepLast(n)` (`n: NonZeroUsize`). After each save the workflow keeps the newest `n` checkpoints. It deletes older checkpoints from earlier processes first by modification time. Then it deletes task versions no retained checkpoint or recorded result needs. If any retained checkpoint is unreadable it skips task deletion. Files it can't delete stay in place with a log entry. |
| `event_log` | `EventLog` | `Full` (the default) logs every agent event, including each streamed fragment. `LifecycleOnly` logs every event except `AssistantResponseChunk`, `ReasoningChunk`, `ToolParamName`, `ToolParamValueChunk`, and `ToolParamEnd`. The finished responses are in the task files, but streamed reasoning a provider doesn't return with the response is only in a `Full` log. |
| `event_flush_interval` | `std::time::Duration` | Buffered events are written at least this often. `TaskStateChanged`, `TaskStreamEnd`, `ErrorEncountered`, `RetryScheduled`, `UsageLimitReached`, `RefusalReceived`, `OutputTokenLimitReached`, and `ConversationHandedOver` are written at once, and the buffer before each checkpoint. Default `DEFAULT_EVENT_FLUSH_INTERVAL`, one second. |
| `task_journal` | `bool` | Save running tasks at safe points in `agents/<task id>/live.json` and workflow state in `live-checkpoint.json` for crash recovery. Default `true`. See [Task journal and recovery](#task-journal-and-recovery). |
| `pretty_json` | `bool` | Pretty-print the task journal's files (`live.json`, `live-checkpoint.json`). Compact JSON (`false`) by default. Checkpoints and task versions are always pretty-printed. |

```rust
impl PersistenceConfig {
    pub fn new(checkpoint_dir: impl Into<std::path::PathBuf>) -> Self;
    pub fn auto_checkpoint(self, enabled: bool) -> Self;
    pub fn keep_last_checkpoints(self, count: usize) -> Self; // 0 fails `WorkflowBuilder::build`
    pub fn event_log(self, event_log: EventLog) -> Self;
    pub fn event_flush_interval(self, interval: std::time::Duration) -> Self;
    pub fn task_journal(self, enabled: bool) -> Self; // default true
    pub fn pretty_json(self, enabled: bool) -> Self; // default false
    pub fn user_data(workflow_name: &str) -> Result<Self, WorkflowError>;
}
pub const LIVE_CHECKPOINT_FILE: &str = "live-checkpoint.json";
impl PersistenceManager {
    pub fn resolve_run_id(config: &PersistenceConfig) -> Result<uuid::Uuid, WorkflowError>;
    pub fn new(config: PersistenceConfig, workflow_run_id: uuid::Uuid)
        -> Result<Self, WorkflowError>; // BuilderInvalid for keep_last_checkpoints(0)
    pub fn config(&self) -> &PersistenceConfig;
    pub fn durable_store(&self) -> std::sync::Arc<crate::durable::DurableStore>;
    pub async fn save_checkpoint(
        &self, ctx: &crate::context::SharedContext,
    ) -> Result<std::path::PathBuf, WorkflowError>;
    pub async fn append_event(
        &self, agent_name: &str, agent_run_id: uuid::Uuid,
        event: &arko_agents::runtime::event::AgentEvent,
    );
    pub async fn flush_events(&self);
    pub async fn save_agent_task(
        &self, task: &arko_agents::Task,
    ) -> Result<std::path::PathBuf, WorkflowError>;
    pub async fn auto_checkpoint(
        &self, ctx: &crate::context::SharedContext,
    ) -> Result<(), WorkflowError>;
    pub async fn load_checkpoint(
        path: &std::path::Path,
    ) -> Result<state::WorkflowState, WorkflowError>;
}
```

| Method | Purpose, parameters, and result |
|---|---|
| `PersistenceConfig::new` | Use the given run directory. |
| `PersistenceConfig::user_data` | A new run directory `<user-data>/arko/workflows/<workflow_name>/<new UUID>`, not yet created. The user-data base is `LOCALAPPDATA` on Windows, `$HOME/Library/Application Support` on macOS, and `XDG_DATA_HOME` or `$HOME/.local/share` elsewhere. Returns `Persistence` when no base can be determined. |
| `PersistenceManager::resolve_run_id` | Create the run directory if needed and return the UUID in its `workflow-run-id` file, creating and syncing a new one when the file is absent. A malformed UUID returns `Persistence`. |
| `PersistenceManager::new` | Associate a configuration with a run identity. When reopening a run, pass the identity from `resolve_run_id`. Returns `BuilderInvalid`, as `WorkflowBuilder::build` does, for a configuration that asked to keep the last zero checkpoints. |
| `config` | The configuration it persists with. |
| `durable_store` | Shared handle to the run's durable-step store. |
| `save_checkpoint` | Flush events, snapshot `ctx` in a new pretty-printed `checkpoint-<UUID>.json`, update `latest-checkpoint`, apply `retain_checkpoints`, and return the path. Save missing [task versions](#task-versions) first, including after failed writes or restore from a checkpoint with inline tasks. With journaling, active runs get `Interrupted` records pointing to versions of their latest snapshots. A failed task write logs a warning, adds the run to `missing_task_states`, and uses the last saved version or omits a never-saved run. The next checkpoint retries. Only failure to write the checkpoint itself returns an error. |
| `append_event` | Buffer selected `event_log` events for `events.jsonl` with the current UTC time, workflow run UUID, `agent_name`, and `agent_run_id`. Keep the file open and flush according to `event_flush_interval`. Failed writes leave the events buffered and log one warning until writing succeeds. Above 64 MiB the buffer drops the oldest events with a warning. Failures never stop an agent. Dropping the last manager flushes pending events. |
| `flush_events` | Write the buffered events now. |
| `save_agent_task` | Save `task` as a version, `agents/<task.id>/<content hash>.json`, unless that version exists already, and return its path. It doesn't change which versions checkpoints refer to. |
| `auto_checkpoint` | Save a checkpoint only when `config.auto_checkpoint` is `true`. Otherwise succeed without writing. |
| `load_checkpoint` | Read and deserialize the given checkpoint file. Does not follow `latest-checkpoint` or restore a workflow. Use `WorkflowBuilder::resume_from` for that. `WorkflowState::agent_results_in(run_dir)` returns its agent results, which read their tasks from the task files (see `AgentRunRecord`). |

Filesystem and serialization failures return `WorkflowError`. A failed task save at finalization, subsequent automatic checkpoint, or task journal save doesn't fail the run. The workflow logs a warning and retries at the next save.

The run directory holds checkpoints, task versions, task journal files, the event log, the durable journal, and the optional [control folder](#the-control-folder). The event log includes a separate line for each [operator note](#operator-notes). Running futures and ballots aren't saved.

The workflow replaces files atomically except for append-only logs (`events.jsonl` and the durable journal) and `workflow-run-id` (created once with exclusive access). It writes a temporary file in the same directory (`<name>.<process id>-<n>.tmp`), syncs it, and renames it into place. A crash leaves either the old or new content.

- Unix also syncs the directory after renaming except for [background journal saves](#task-journal-and-recovery). A newly created directory is synced into its parent.
- Windows retries temporary file creation or rename a few times on access denial or a sharing violation. For example, an antivirus scanner or indexer may have the file open.

A failed write removes its temporary file. Opening the directory with a manager removes temporary files left by earlier processes.

### Task versions

Each finalized task is saved in `agents/<task id>/<content hash>.json`. A checkpoint references that version instead of storing the task inline. Unchanged tasks share a file across checkpoints. A continuation or resume that changes the task writes a new version so older checkpoints still restore the previous one.

`CheckpointRetention::KeepAll` (default) stores one full task per version. `KeepLast` removes a version once no retained checkpoint or recorded result needs it. Older `agents/<task id>.json` files written beside checkpoints with inline tasks aren't referenced or deleted.

#### Images

The workflow saves each image once in `images/` across conversations, live files, notes, checkpoints, and events. The name is `<SHA-256 of the image's bytes>.<type>`. A `.b64` file preserves the original text for nonstandard base64. The JSON stores `{"Base64": {"stored": "<name>", "mime_type": ...}}` instead of the data (see `arko_ai::image_store`). This avoids rewriting screenshots on every save.

The store writes each image atomically and flushes it before the JSON that names it. Files stay for the life of the run directory because earlier checkpoints, task versions, and event logs can refer to them. To avoid hashing recent images again, the store retains up to 256 MiB in memory. It compares the entire image before reusing a name and checks content against the name on read.

Use `persistence::images::ImageFiles::in_run_dir(dir)` to open the process-wide store for that run directory. If your host reads task files directly, wrap those reads in `ImageFiles::with(f)` to run `f` with that store. `PersistenceManager::load_checkpoint`, `WorkflowState::agent_results_in`, and `resume_from` already do this.

A missing or damaged image doesn't prevent loading a task. `arko_agents::Task::settle_unavailable_images` substitutes `(image no longer available: REASON)`. Resume logs a warning and the run emits `AgentEvent::ImagesUnavailable` when it continues. Older versions without image-file support reject these JSON references with `missing field data`. To resume a session saved with images, use a build that supports image files.

#### Restoring workflow state

`resume_from` restores memory, pending messages, the cost ledger, finalized and interrupted agent results, verification and distillation records, the agent registry, and [operator notes](#operator-notes). It doesn't run agents or replay workflow control flow. Use `recover_agent` to continue interrupted runs.

The checkpoint supplies memory content and history by tier name. The builder's `MemoryConfig` sets readers, writers, limits, and write modes.

- A configured tier missing from the checkpoint starts as configured. An unconfigured checkpoint tier returns `BuilderInvalid` naming it unless you map it with `rename_memory_tier_on_resume(from, to)` or discard it with `drop_memory_tier_on_resume(name)`. Two checkpoint tiers can't map to the same tier.
- Content over the new limit stays in place with a warning. Writes that increase it fail until it shrinks. If the write mode changed, each entry stores its own text.

The new builder supplies agents, client, tools, hooks, policies, metadata, and budget limits. Higher saved limits can override builder limits (see [Budget holds](#budget-holds)). Accounting uses `cost_ledger`, not `budget_spent` or `completed_agents`. Freshness state returns only if tracking is enabled again.

The pause flag starts clear. Message channels, ballots, verification repair counts, and baselines start empty. A recorded `cancellation` doesn't carry over. See [Stopping a run](#stopping-a-run).

No agents run immediately after resume. `agent_registry` marks previously active agents as finished (interrupted). Each continuable run keeps the registry version it last saw so it gets notices only about recipients that started since then. Without `agent_registry`, each agent takes its latest recorded outcome or counts as not started if it has none.

### Task journal and recovery

With persistence enabled, `task_journal` defaults to on. The workflow uses the agent runtime's `TaskSnapshotSink` (see the arko_agents guide) to save each task at safe points. These include every model turn, the boundaries before and after a group of tool calls, pauses, handovers, and the end of the run.

The journal first rewrites the full task in `agents/<task id>/live.json`. It then updates `live-checkpoint.json` with shared state (memory, messages, cost ledger, results, and registry). Each active run appears as `Interrupted` with a reference to its live file. Both files use compact JSON unless `pretty_json` is set.

- Before a group of tool calls with side effects starts, both files and their directory entries must be on disk. This preserves the record of each call in `Task::running_tool_calls`.
- A group can start without waiting if every tool uses `ToolRecovery::Rerun`. Examples include `read_file`, `list_files`, and Claude Code's `Read`, `Glob`, and `Grep` (`claude_code::READ_ONLY_BUILT_IN_TOOLS`). A crash before the save can cause another request or execution.
- Other saves run in the background. A newer pending snapshot replaces an unwritten one. The workflow flushes files but not their directory, so a machine crash can leave the previous complete file.

One writer at a time saves the live checkpoint using state at the start of the write. A change to task progress or reported usage alone updates only the live file. Resume charges usage missing from the ledger. The live checkpoint changes only when there's new shared state to restore, such as memory, messages, results, records, or other costs.

`latest-checkpoint` names the newest checkpoint. While agents run this is `live-checkpoint.json`. At finalization `auto_checkpoint` writes a versioned checkpoint. If none follows, the live checkpoint records the end. Versioned checkpoints reference task versions even for active runs, using each run's latest snapshot.

A finished run's live file is deleted when the live checkpoint no longer needs it. The next checkpoint saves a version of any task restored from a live file. Until the save succeeds, checkpoints keep referencing the live file and the workflow retains it. On opening the directory the manager removes abandoned temporary files and live files no checkpoint references. Retention excludes live files and `live-checkpoint.json` from both counting and deletion. It preserves task versions the live checkpoint references.

Saving stops for runs driven through `AgentHandle::into_parts` or dropped without a result. With `task_journal(false)` the workflow doesn't journal active tasks. After a crash, an active agent counts as interrupted but loses its work and must start over.

Before calls with side effects, allow for a synced write of the task and directory in addition to model latency. Shared changes also require a live checkpoint write. The workflow serializes the full cost ledger off the async threads because it grows with each model call. A failed save logs a warning and lists the run in `missing_task_states`. The checkpoint references the last saved snapshot and the run continues.

After a crash, rebuild the workflow with the same configuration and persistence settings. Pass `resume_from(<run dir>/<latest-checkpoint>)` to the builder. Use `recover_agent` to continue each run in `interrupted_runs()`:

```rust
let workflow = builder.persistence(config).resume_from(latest).build()?;
for run in workflow.interrupted_runs() {
    let result = workflow.recover_agent(&run).await?;
}
```

A recovered run keeps its identity, conversation, and costs. It receives no new message. `Tool::recovery_mode` determines how to settle calls in progress:

- `InDoubt` (default) tells the agent the task restarted during the call. Check its effects because it may have run partly or fully.
- `Rerun` repeats the call. This covers read-only built-ins such as `read_file`, `list_files`, and `load_skill`, as well as `complete_task`. Completion verifiers review the new completion.
- `Resume` repeats the call in recovery mode. For example, `run_workflow_agent` recovers the delegated run (see [Workflow services](#workflow-services-and-custom-tools)).

An interrupted streaming request is sent again. For a saved tool approval, error-recovery pause, or question, the workflow applies its policies and handlers again.

The parent recovers nested runs in open tool calls. `interrupted_runs` omits them and `recover_agent` rejects them. If recovery replaces a nested run, the workflow records it and any interrupted descendants as `Cancelled` (`Superseded: ...`). For example, a fresh review replaces an interrupted completion verifier. A `run_workflow_agent` call can also be settled in doubt because the tool is unavailable or the host supplied its own output. `build` skips configuration checks for superseded runs because they can't run again.

If a `run_workflow_agent` call fails during recovery (for instance over budget), its result names the nested run. The parent can use `resume_run` to resume it. It stays `Interrupted` even if the parent recovers again. Once the parent ends or answers the call and stops, the run becomes orphaned. `interrupted_runs` then lists it with `task.parent` set. `recover_agent` transfers it to the host and clears the parent link.

If recovery is already in progress, a host request fails (`is running already`) and a parent call waits. Neither starts a second run. At build time the workflow uses `AgentRunRecord::usage_charged` to charge reported usage missing from the checkpoint ledger. Each model call counts once. State outside checkpoints starts empty, including approval reasons, repair counts and baselines, ballots, and the pause flag.

After a graceful stop, `stopped_runs()` lists the interrupted runs together with the runs the stop ended, and `restart` relaunches each. See [Graceful stop](#graceful-stop).

### Checkpoint payloads

`WorkflowState` implements Serde and exposes every field below. It has no `Default` implementation. The last column gives the value used when a field is missing from the checkpoint JSON.

| Field | Type | Purpose. Value when missing |
|---|---|---|
| `workflow_run_id` | `uuid::Uuid` | Run identity. Nil UUID. |
| `workflow_name` | `String` | Workflow name. Required. |
| `workflow_metadata` | `crate::workflow::config::WorkflowMetadata` | Description, platform, and dependency metadata. `WorkflowMetadata::default()`. |
| `checkpoint_id` | `uuid::Uuid` | Snapshot ID. Required. |
| `timestamp` | `chrono::DateTime<chrono::Utc>` | Snapshot time. Required. |
| `memory_snapshot` | `Vec<crate::memory::MemoryTier>` | Memory tiers and entries. Required. |
| `message_queues` | `std::collections::HashMap<String, Vec<crate::messaging::AgentMessage>>` | Pending messages per agent. Required. |
| `budget_spent` | `f64` | Workflow spend at checkpoint time. Required. |
| `cost_ledger` | `crate::budget::CostLedger` | Complete accounting history. Empty ledger. |
| `freshness_snapshot` | `Option<crate::freshness::FreshnessSnapshot>` | Freshness tracking state. `None`. |
| `agent_results` | `Vec<crate::workflow::result::AgentResult>` | Finalized results with their tasks, as checkpoints written before `agent_runs` held them. Omitted from JSON when empty (always, in new checkpoints). Empty. |
| `agent_runs` | `Vec<AgentRunRecord>` | Finalized results, including failures and pauses, each referring to its task version, and, with the task journal, the runs running when it was written (`Interrupted`). Omitted from JSON when empty. Empty. |
| `missing_task_states` | `Vec<MissingTaskState>` | The runs whose latest task state couldn't be saved. Their records refer to the last saved version, and a run never saved is not in `agent_runs`. Omitted from JSON when empty. Empty. |
| `verification_records` | `Vec<crate::verification::VerificationRecord>` | Completion-verification history. Empty. |
| `distillation_records` | `Vec<crate::distillation::DistillationRecord>` | Distillation history. Empty. |
| `completed_agents` | `Vec<SerializableAgentResult>` | Name and summary of each recorded result. Empty. |
| `cancellation` | `Option<crate::workflow::cancel::Cancellation>` | The run's stop, in checkpoints written after it (omitted from JSON when `None`). `None`. |
| `agent_registry` | `Option<crate::messaging::registry::RegistrySnapshot>` | Agent statuses and what each agent run has seen of them (omitted from JSON when `None`). `None`. |
| `notes` | `Option<crate::notes::NotesSnapshot>` | The [operator notes](#operator-notes) posted, what each run has been given, the runs the one-time notes were skipped for, and how much of the control folder has been read. Written once the run has any of these, omitted from JSON when `None`. `None` (no notes). |
| `plan_budget` | `Option<PlanBudgetState>` | The plan budget's `limits: PlanBudget`, each plan's counting in `plans: BTreeMap<SubscriptionPlan, PlanUsageTracking>` (keys `chatgpt` and `claude_code`, omitted when empty), and `usage: PlanUsageTracking`, the counting without a plan (an earlier version's, until a plan takes it over). A `PlanUsageTracking` has per window `five_hour`/`seven_day` a `PlanWindowUsage { baseline, latest, accumulated, resets_at }`. Written once the run has a plan budget or has seen plan usage. Omitted from JSON when `None`. `None`. See [Plan budgets](#plan-budgets). |
| `subagents` | `Option<crate::subagents::SubagentsSnapshot>` | The [background subagents](#background-subagents), with their records, the mailbox, and the peer message counts, omitted from JSON when `None`. `None` when missing. |
| `budget_limits` | `Option<BudgetLimits>` | The limits in force, `limit: Option<f64>` (no limit when `None`, and omitted then) and `agent_limits: BTreeMap<String, f64>` (omitted when empty). Omitted from JSON when `None`. `None`. See [Budget holds](#budget-holds). |

`RegistrySnapshot` and `AgentRecord` implement `Debug`, `Clone`, `Default`, `PartialEq`, `Eq`, and Serde. All missing fields take their defaults.

| Public field | Meaning |
| --- | --- |
| `RegistrySnapshot::version: u64` | Increases with each status change. |
| `agents: std::collections::BTreeMap<String, AgentRecord>` | Records by registration name. |
| `seen: HashMap<Uuid, u64>` | Last registry version shown to each task ID. The workflow drops this entry when a run ends in any status other than `Completed` or `WaitingForInput`. |
| `AgentRecord::last_start: u64` | Latest start version or zero before the first start. |
| `finished: Option<AgentRunStatus>` | Latest outcome when no run is active. Omitted from JSON when `None`. |
| `last_finish: u64` | Version when the last active run ended. Zero before the first finish or for records predating finish notices. |

`notes::NotesSnapshot` implements `Debug`, `Clone`, `Default`, `PartialEq`, `Eq`, and Serde. All missing fields take their defaults. JSON omits empty maps and a zero `control_offset`.

| Public field | Meaning |
| --- | --- |
| `notes: Vec<PostedNote>` | All posted notes, oldest first. |
| `seen: BTreeMap<Uuid, u64>` | Latest delivered note number per task ID. No entry before the first delivery. |
| `started: BTreeMap<Uuid, u64>` | Latest note number when the run started if notes existed then. Recovery reads subsequent notes from the task. |
| `skipped: BTreeMap<Uuid, u64>` | Latest note number at `Workflow::skip_one_time_notes` per run. One-time notes through this number are skipped. |
| `control_offset: u64` | Bytes read from the control folder's notes file. |

Unknown fields are ignored on load, so checkpoints written by earlier versions with fields since removed, such as `oauth_exempt_agents`, still load. Their ledger entries keep their recorded amounts. A task state saved as `Failed` with exactly the reason `Task cancelled by user.` deserializes as `TaskState::Cancelled`, in checkpoints, task files, and event-log records alike. Budget accounting records `UsageInfo::billed()`, which is zero for subscription calls such as ChatGPT OAuth.

`SerializableAgentResult` has public fields `agent_name: String` and `summary: String` and implements Serde, `Clone`, and `Default` (both strings empty).

`AgentRunRecord` (`Debug`, `Clone`, Serde) exposes `agent_run_id: Uuid`, `agent_name: String`, `status: AgentRunStatus`, `summary: String`, and these fields. JSON omits optional fields when `None`.

| Public field | Meaning |
| --- | --- |
| `error: Option<String>` | Error recorded for the run. |
| `task_file: String` | Path relative to the run directory. Usually `agents/<agent_run_id>/<content hash>.json`. The live checkpoint uses `agents/<agent_run_id>/live.json` for active runs. |
| `usage_charged: Option<usize>` | For interrupted runs, number of `usage_history` entries already charged to the checkpoint ledger. `None` for other runs and older checkpoints. |
| `stopped_by: Option<StopRecord>` | The stop that ended the run (`AgentResult::stopped_by`). For active runs in the live checkpoint this can be an individual `Workflow::stop_run` in progress. Older versions ignore it and older checkpoints omit it. |
| `info: Option<TaskInfo>` | Task metadata without the conversation (`AgentResult::info`). `None` for active runs and older checkpoints. Older versions ignore it. |

An active run loads as `Interrupted` regardless of its saved task state. Its error is `The workflow stopped while this agent run was running; Workflow::recover_agent continues it.`

`MissingTaskState` (`Debug`, `Clone`, Serde) exposes `agent_run_id: Uuid`, `agent_name: String`, `status: AgentRunStatus` (the missing state), `last_saved: Option<String>` (the fallback version, omitted from JSON when `None`), and `reason: String` (why the save failed).

`WorkflowState::agent_results_in(&self, run_dir: &Path) -> Result<Vec<AgentResult>, WorkflowError>` returns `agent_results` first, then `agent_runs` with tasks from `run_dir`. For a completed run with `info` outside wrap-up, the first call to `AgentResult::task` reads the file and can fail there. Other tasks load immediately. Read or parse failures return `Persistence` naming the file.

For runs in `missing_task_states`, the last saved task supplies the status, summary, and error. A never-saved run is omitted. Both cases log a warning that the latest state is missing.

`resume_from` reads task files from the checkpoint directory. Resuming into another directory loads every task so the next checkpoint can write them there. Older checkpoints with inline tasks still load. The next checkpoint writes separate task versions and references them.

## Structured voting

Defined in [voting/mod.rs](src/voting/mod.rs). The prelude re-exports `VoteOption`, `TieBreak`, `BallotConfig`, `CastVote`, and `BallotResult` from `arko_workflows::voting`. Pass the participating agents to `WorkflowBuilder::enable_voting`. Begin a ballot, give voters its UUID and options, and finish the ballot after they vote.

| Type | Public fields or variants | Purpose and constraints |
|---|---|---|
| `VoteOption` | `id: String`, `description: String` | Machine-readable option ID and a description for agents. IDs must be nonblank and unique within a ballot. |
| `TieBreak` | `RejectTie`, `Lexicographic` | Reject a tie for the top total, or choose the lexicographically first tied option ID. |
| `BallotConfig` | `question: String`, `options: Vec<VoteOption>`, `eligible_voters: std::collections::HashSet<String>`, `quorum: usize`, `consensus_threshold: f64`, `weights: std::collections::HashMap<String, f64>`, `tie_break: TieBreak` | At least two options, a positive quorum, and a finite threshold in `[0, 1]`. An empty eligibility set admits every workflow voter. The standalone store treats it as unrestricted. A voter without a weight counts `1.0`. Weights of actual voters must be finite and positive. No `Default` implementation. |
| `CastVote` | `voter: String`, `task_id: uuid::Uuid`, `option: String`, `reasoning: String`, `timestamp: chrono::DateTime<chrono::Utc>` | A recorded vote. The tool sets the voter, task, and time. The option and reasoning come from its arguments. |
| `BallotResult` | `ballot_id: uuid::Uuid`, `winner: String`, `consensus: f64`, `votes: Vec<CastVote>` | Winning option, its weight divided by the total cast weight, and the recorded votes (unspecified order). |

These types implement `Clone` and Serde. `TieBreak` also implements `Copy`, `PartialEq`, and `Eq`. `BallotStore` has private fields. `Default` creates an empty in-memory store.

```rust
pub const CAST_VOTE_TOOL_NAME: &str = "cast_vote";
impl BallotStore {
    pub fn begin(&self, config: BallotConfig) -> Result<uuid::Uuid, String>;
    pub fn finish(&self, ballot_id: uuid::Uuid) -> Result<BallotResult, String>;
}
```

`begin` validates the options, quorum, and threshold, stores an empty ballot, and returns its UUID. `finish` requires an existing ballot, checks the number of distinct voters against the quorum, validates the weights of cast votes, totals the weighted votes, applies the tie-break, and checks consensus. Its errors name the cause, such as an unknown ballot, quorum not reached, invalid weight, tie, or insufficient consensus. Finishing computes a result without closing or removing the ballot, so eligible agents can still vote. Ballots live in memory and are not checkpointed. The `Workflow` ballot methods return store errors as `WorkflowError::Deliberation`.

### The cast_vote agent tool

`cast_vote(ballot_id: string, option: string, reasoning: string) -> string` requires all three arguments and isn't batch-safe. Pass the workflow's ballot UUID, the exact configured option ID, and the voter's rationale. The tool sets `voter` to the agent's registration name, `task_id` to its task, and the timestamp to the current UTC time.

`enable_voting` offers the crate-private tool only to named voters. Votes must go through this tool. Each eligible agent name can vote once per ballot. Success returns `Vote recorded for option '<option>'.` Errors include missing or non-string arguments, malformed UUIDs, unknown ballots or options, ineligible voters, and repeat votes.

## Python bindings

Enable the `python` feature for the bindings defined in [python/mod.rs](src/python/mod.rs). The Python module `arko_workflows` exports three classes (`PyWorkflowBuilder`, `PyWorkflow`, and `PyAgentResult`) and four `Exception` subclasses (`WorkflowCancelled`, `UserInputRequired`, `AgentPaused`, and `VerifierFailed`). The last three exceptions carry `(message, agent_run_id)`.

The Rust wrappers are public types in `arko_workflows::python`. Their Python methods aren't public Rust methods. `PyAgentResult` implements `From<arko_workflows::AgentResult>`.

The tables use Python-facing signatures, where `self` and PyO3 interpreter arguments are omitted, and awaitable methods are written as `async def`. Builder setters mutate the builder and return `None`, so they cannot be chained like the Rust builder. Numbers map to the underlying Rust `f64` and `usize` types. Graceful stops (`stop`, `stop_run`, `stop_agent`, `stopped_runs`, `restart`, `stop_on_signals`, and `PyAgentResult` stop marks) and operator notes (`post_note`, `notes`, `notes_by_name_only`, `control_folder`) are not exposed. `cancel` is.

### PyWorkflowBuilder

| Python signature | Parameters and behavior |
| --- | --- |
| `PyWorkflowBuilder()` | Empty builder. Name, workspace, and agents are required as in Rust. The builder creates its own LLM client at build time. |
| `name(name: str) -> None` | Set the workflow name. |
| `workspace(path: str) -> None` | Set the existing workspace directory. |
| `agent(name: str, config_path: str) -> None` | Add an agent whose configuration file is loaded during `build`. |
| `budget(limit: float) -> None` | Set the workflow budget in dollars. Validated at build. |
| `budget_exceeded_policy(policy: str, wait_for_raise: bool = False) -> None` | `"pause"` (the default) or `"cancel"`, as `WorkflowBuilder::budget_exceeded_policy`. `wait_for_raise` as `wait_for_budget_raise`. Other values raise `ValueError`. |
| `persistence(checkpoint_dir: str, auto_checkpoint: bool = True, retain_checkpoints: int \| None = None, event_log: str = "full", task_journal: bool = True, pretty_json: bool = False) -> None` | Enable persistence in `checkpoint_dir` with Rust defaults. Save a checkpoint after each finalized run, keep all checkpoints, log every event, and save active tasks in compact JSON. `retain_checkpoints` keeps the newest specified number. `0` raises `ValueError`. `event_log` accepts `"full"` or `"lifecycle_only"` (omit streamed fragments). Other values raise `ValueError`. |
| `rename_memory_tier_on_resume(old: str, new: str) -> None` | As `WorkflowBuilder::rename_memory_tier_on_resume`. |
| `drop_memory_tier_on_resume(name: str) -> None` | As `WorkflowBuilder::drop_memory_tier_on_resume`. |
| `approval_policy(policy: str) -> None` | `"approve_all"` (the default) or `"respect_agent_config"`. Other values raise `ValueError`. A handler is Rust-only. |
| `error_recovery_policy(policy: str, max: int \| None = None) -> None` | `"automatic"` (the default), `"limited"` with `max`, or `"return_to_caller"`. Other combinations raise `ValueError`. |
| `max_parallel_agents(max: int) -> None` | As `WorkflowBuilder::max_parallel_agents`. `build()` raises `ValueError` for zero. |
| `fail_fast(enabled: bool) -> None` | As `WorkflowBuilder::fail_fast` (default off). |
| `resume_from(checkpoint: str) -> None` | Restore a checkpoint JSON file at build. Requires `persistence`. |
| `global_memory_tier(name: str, max_bytes: int \| None = None) -> None` | Add an append-only tier every agent can read and write, with an optional byte limit. |
| `cancel_grace_period(seconds: float) -> None` | Seconds a stopped run waits for each running agent to stop before aborting it. Default 30. A negative or non-finite value raises `ValueError`, and so does `build()` for a value too large for a duration. |
| `wait_for_message_timeout(seconds: float \| None = None) -> None` | The longest `wait_for_message` wait in seconds, as `WorkflowBuilder::wait_for_message_timeout`. `None` selects the automatic limit (the default). A non-positive or non-finite value raises `ValueError`. `build()` raises it for more than 24 hours. |
| `agent_wait_for_message_timeout(agent: str, seconds: float \| None = None) -> None` | The same for one agent, in place of the workflow's setting. `None` selects the automatic limit for it. `build()` raises `ValueError` for an unknown agent. |
| `build() -> PyWorkflow` | Create the LLM client, load the agent files, and build the workflow. Load and build failures raise `ValueError`. The builder is not consumed and can be reused. |

`build` calls `LLMClient::from_env()` to configure all providers with credentials in the process environment. It ignores blank values.

| Provider | Variables |
| --- | --- |
| ChatGPT OAuth | `OPENAI_OAUTH_ACCESS_TOKEN` and `OPENAI_OAUTH_ACCOUNT_ID`, plus optional `OPENAI_OAUTH_REFRESH_TOKEN`. Incomplete credentials fail the build. |
| OpenAI API | `OPENAI_API_KEY` when no OAuth variables are set |
| Anthropic | `ANTHROPIC_API_KEY` |
| Google Gemini | `GOOGLE_API_KEY` or, if absent, `GEMINI_API_KEY` |
| OpenRouter | `OPENROUTER_API_KEY` |

If `OPENAI_OAUTH_REFRESH_TOKEN` matches the refresh token in Codex's `auth.json` (`$CODEX_HOME/auth.json`, otherwise `~/.codex/auth.json`), refreshed tokens go back to that file. Otherwise the client keeps them in memory and warns on the first refresh.

Use Rust for a custom client, custom tools, hooks, approval handlers, verifiers, distillers, or service settings.

### PyWorkflow

Obtained from `PyWorkflowBuilder.build()`. There is no Python constructor.

| Python signature | Parameters, result, and behavior |
| --- | --- |
| `async def run_agent(agent_name: str, prompt: str) -> PyAgentResult` | Run a registered agent with the managed driver. |
| `async def run_agents_parallel(agents: list[tuple[str, str]]) -> list[PyAgentResult]` | Run `(name, prompt)` pairs concurrently. Results in input order when none fails (an agent that paused is in the list, with its status). |
| `async def continue_agent(previous: PyAgentResult, prompt: str) -> PyAgentResult` | As `Workflow::continue_agent`, a follow-up for a completed run, the answer for one waiting for input, or the next message for one whose completion a verifier could not review. |
| `async def resume_agent(previous: PyAgentResult, decision: str, note: str \| None = None) -> PyAgentResult` | As `Workflow::resume_agent` for a paused run, with `"approve"` or `"reject"` every call awaiting approval (`note` is the message or reason), or `"continue"` (`note` is added for the model) or `"fail"` (`note` is the reason) after an error-recovery pause. Other values raise `ValueError`. |
| `agent_result(agent_run_id: str) -> PyAgentResult \| None` | The recorded result of a run, as `UserInputRequired`, `AgentPaused`, and `VerifierFailed` give its ID. A malformed ID raises `ValueError`. |
| `interrupted_runs() -> list[PyAgentResult]` | As `Workflow::interrupted_runs`. After `resume_from`, the runs that were running when the workflow stopped, and orphaned nested runs. |
| `async def recover_agent(previous: PyAgentResult) -> PyAgentResult` | As `Workflow::recover_agent`, continues an interrupted run where it was saved. |
| `async def reopen_agent(previous: PyAgentResult, prompt: str = "") -> PyAgentResult` | As `Workflow::reopen_agent`, continues a cancelled run. |
| `set_budget(limit: float \| None = None) -> None`, `set_agent_budget(agent: str, limit: float \| None = None) -> None` | As `Workflow::set_budget` and `set_agent_budget`. Invalid values raise `ValueError`. |
| `is_budget_blocked() -> bool` | As `Workflow::is_budget_blocked`. |
| `async def finish() -> list[PyAgentResult]` | As `Workflow::finish`, fires `PostWorkflow`, saves a checkpoint, and returns the recorded agent results. |
| `cancel() -> bool` | Cancel the run, as `Workflow::cancel`. Running agents stop, and pending and later runs raise `WorkflowCancelled`. Returns `False` when the run was already stopped. |
| `is_cancelled() -> bool` | Whether the run is stopped. |
| `add_manual_cost(amount: float, description: str, metadata: str \| None = None) -> float` | Record a dollar cost and return the new workflow total. A budget error still leaves the charge recorded. |
| `cost_ledger_json() -> str` | The current `CostLedger` as JSON. |
| `async def checkpoint() -> None` | Save a checkpoint. Does nothing without persistence. |
| `read_memory(agent_name: str, tier: str, max_chars: int \| None = None) -> str` | Access-checked plain-text read of a tier, or of its trailing `max_chars` characters (`MemoryStore::read_window`). Not the agent tool's versioned JSON. |
| `write_memory(agent_name: str, tier: str, content: str) -> None` | Checks access and writes directly to the store in the tier's mode. The write has no task ID, freshness notifications, or hooks. |

Run methods raise `arko_workflows.WorkflowCancelled` after cancellation, `UserInputRequired` for a question, or `AgentPaused` for a pause. `VerifierFailed` means a verifier couldn't review the completion. The task stays paused. Pass `agent_result(agent_run_id)` to `continue_agent`. Other run errors raise `RuntimeError` with `Workflow error: <error>`. Accounting, checkpoint, and memory errors also raise `RuntimeError`.

Python doesn't expose raw handles, cancel handles, event subscriptions, workflow pause and resume, the aggregate `WorkflowResult`, durable steps, or ballots.

### PyAgentResult

`PyAgentResult` has no Python constructor. These eight read-only properties correspond to public fields on the Rust wrapper:

| Property | Meaning |
| --- | --- |
| `agent_name: str` | Registration name |
| `summary: str` | Completion summary |
| `total_cost: float` | Billed amount, zero for ChatGPT OAuth calls |
| `status: str` | Rust variant name (`Completed`, `Failed`, `Interrupted`, `Cancelled`, `WaitingForInput`, or `Paused`) |
| `agent_run_id: str` | UUID string |
| `error: str \| None` | Failure or cancellation reason, questions, or pause |
| `failure_cause: str \| None` | Cause of a rejected recovery pause for a `Failed` run, for example `"non_retryable"`. See `AgentResult::failure_cause`. |
| `failure_kind: str \| None` | Error kind for that failure, for example `"authentication"` or `"context_overflow"`. See `AgentResult::failure_kind`. |

The wrapper keeps the full `AgentResult` private for `continue_agent` and `resume_agent`. Python doesn't expose the task or token totals.

## Workflow errors

Defined in [error.rs](src/error.rs). `WorkflowError` is re-exported at the root and in the prelude and implements `std::error::Error` and `Display` (through `thiserror`). Match on variants for programmatic handling.

| Variant and payload | Meaning |
| --- | --- |
| `Agent(arko_agents::ArkoAgentsError)` | Agent setup, runtime, or task error, including a managed task that ended failed (`TaskExecution` with the failure reason). Automatic `From`. |
| `Llm(arko_ai::Error)` | Model client error. Automatic `From`. |
| `BuilderMissing { field: String }` | A required builder setting is missing. |
| `BuilderInvalid(String)` | Invalid configuration, checkpoint identity, or durable step spec. Also returned for using disabled freshness or voting through `Workflow`, continuing an ineligible result, resuming an unpaused result, giving a mismatched decision, or choosing a disallowed workflow services caller or target. |
| `AgentNotFound(String)` | No agent is registered under the name. |
| `AgentInterrupted { agent: String, reason: String }` | A managed invocation was interrupted. |
| `AgentCancelled { agent: String, reason: String }` | A managed invocation's task ended `Cancelled` while the workflow run was not stopped. `reason` is the task's reason. |
| `AgentStopped { agent: String, task_id: Uuid, reason: String }` | The host stopped the run alone (`Workflow::stop_run`), and it was cancelled when its wrap-up was over, or at once without one. Its result (`agent_result(task_id)`) is `Cancelled`, with `stopped_by` set, and `reason` is its cancellation reason (`Run stopped (operator): ...`). Not a failure (see [Stopping one agent run](#stopping-one-agent-run)). |
| `VerifierFailed { verifier: String, agent: String, task_id: Uuid, reason: String }` | A completion verifier could not review the agent's completion more often than its `max_review_retries` allow. The completion was neither accepted nor rejected. The task is paused (`Paused`), to be continued with `continue_agent` on `Workflow::agent_result(task_id)`. |
| `UserInputRequired { agent: String, task_id: Uuid, questions: String }` | The run is suspended until an answer is supplied with `continue_agent`. A pause, not a failure. |
| `AgentPaused { agent: String, task_id: Uuid, pause: AgentPause }` | The agent is suspended for a tool approval or error-recovery decision the workflow's policies leave to the caller. Continue it with `resume_agent` (its result is `agent_result(task_id)`). A pause, not a failure. |
| `MemoryTierNotFound(String)` | Unknown memory tier. |
| `MemoryAccessDenied { agent: String, tier: String, action: String }` | The tier's reader or writer policy denies the agent. |
| `MemoryLimitExceeded { tier: String, attempted: usize, limit: usize }` | The write would exceed the tier's byte limit. |
| `BudgetExceeded { spent: f64, limit: f64 }` | Workflow spending strictly exceeds the dollar limit. |
| `AgentBudgetExceeded { agent: String, spent: f64, limit: f64 }` | The agent's cumulative LLM spending strictly exceeds its limit. |
| `PlanBudgetExceeded { plan: Option<String>, window: String, used: f64, limit: f64 }` | Under `BudgetExceededPolicy::Cancel`, a plan budget window (`plan` is `ChatGPT`, `Claude Code`, or `None` for counting without a plan, and `window` is `five-hour` or `seven-day`) is strictly over its limit, in points. |
| `InvalidCost(f64)` | A manual cost is negative or non-finite. |
| `AbortedByHook { hook_point: String, reason: String }` | A hook returned `Abort`, which stopped the run. Returned by the operation that fired a lifecycle hook and by every run call in progress or made later. `hook_point` is the `HookPoint` variant name. A later hook `Abort` on the stopped run returns this first cause's error, not a new `AbortedByHook`. |
| `Persistence(String)` | Run identity, journal, or other persisted-state failure. |
| `DurableUnavailable` | A durable operation was requested without persistence. |
| `DurableDefinitionMismatch { step: String, details: String }` | The recorded step definition or input differs from the request, or an operator resolution found no unresolved attempt. |
| `DurableInDoubt { step: String, operation_id: String }` | The outcome of an earlier attempt is unresolved, or the step is already running on this store. |
| `DurablePermanentlyFailed { step: String, reason: String }` | The step is recorded as permanently failed. |
| `DurableAttemptsExhausted { step: String }` | The retry policy's attempt limit is reached. |
| `Cancelled` | The run was cancelled through `WorkflowCancelHandle::cancel` or `Workflow::cancel`, or stopped through `stop` (`CancelCause::Stopped`). Returned by every run call and durable step in progress or started later, and by `finish`. During a graceful stop's wrap-up, run calls that would start an agent return it too. |
| `Io(std::io::Error)` | I/O failure. Automatic `From`. |
| `Json(serde_json::Error)` | JSON encoding or decoding failure. Automatic `From`. |
| `Channel(String)` | Task join or channel failure, a `UserInputHandler` error, a workflow-services active-call limit, or services used after the workflow was dropped. |
| `Tool(arko_agents::ToolError)` | Tool-layer error. Automatic `From`. |
| `Deliberation(String)` | Ballot configuration or tally failure. |

## Minimal composition and examples

This function takes configured agents and an LLM client and shows the required builder inputs, a shared memory tier, a sequential handoff, and an explicit finish:

```rust
use std::{path::PathBuf, sync::Arc};
use arko_agents::AgentConfig;
use arko_ai::LLMClient;
use arko_workflows::prelude::*;

async fn run_workflow(
    workspace: PathBuf,
    client: Arc<LLMClient>,
    planner: AgentConfig,
    worker: AgentConfig,
) -> Result<WorkflowResult, WorkflowError> {
    let workflow = Workflow::builder()
        .name("generated-workflow")
        .workspace(workspace)
        .llm_client(client)
        .agent("planner", planner)
        .agent("worker", worker)
        .memory(MemoryConfig::new().global_tier("decisions"))
        .budget(5.0)
        .build()?;

    let plan = workflow.run_agent("planner", "Plan the requested work").await?;
    workflow.run_agent("worker", &plan.summary).await?;
    workflow.finish().await
}
```

| Example | Demonstrates |
| --- | --- |
| [basic_workflow.rs](examples/basic_workflow.rs) | Sequential architect-to-coder handoff, a client from `LLMClient::from_env()`, a shared memory tier, a budget limit and warning, and a completion hook. Uses the fixed paths `./my-project` and `configs/*.json` set in `main`. |
| [DeepCoder guide](examples/deepcoder/README.md), [deepcoder.rs](examples/deepcoder.rs) | Agent-driven delegation, correctness, efficiency, and final verification gates, conversation reuse with repair deltas, context freshness, per-role memory policies, a custom shell tool, checkpoint and resume, and workflow metadata. The CLI and shell policies are specific to the example. |
| [complete_workflow.rs](examples/complete_workflow.rs) | Explicit agent settings, built-in tools, shared memory, messaging, completion verification, tool-result distillation, persistence, dry-run validation, checkpoint resume, `continue_agent`, and `resume_agent`. |
| [runctl.rs](examples/runctl.rs) | `runctl note RUN_DIR "text" [--file PATH] [--to a,b \| --except c] [--once] [--from-agent NAME \| --from-host]` posts a note to any workflow built with `control_folder()`, live or stopped, through `notes::control::post_note`. `runctl stop RUN_DIR (--agent NAME \| --run ID) [--wrap-up SECS \| --now] [--reason TEXT] [--relaunch]` stops runs of the live workflow alone through `notes::control::request_stop` (a 600-second wrap-up unless `--wrap-up` or `--now`, retired unless `--relaunch`). `runctl status RUN_DIR` prints the latest checkpoint's runs (with the intent of those stopped alone), spend, newest notes, and the control-folder notes not yet posted. Makes no model requests. See [Operator notes](#operator-notes) and [Stopping one agent run](#stopping-one-agent-run). |
