# General Workflow Design Guide for Arko Framework

Start with the simplest workflow that could meet the goal. Aim for an autonomous run and add agents, stages, or controls only if the simpler design falls short. Treat the design suggestions below as ideas, not rules.

Build a workflow with `arko_workflows` as a binary. The crate supports more complex autonomous workflows than a wrapper around `arko_agents`. Use a wrapper like an agent configuration run through `arko_agents_cli` only if the user asks for one.

See the [general agent design guide](agent-design.md) for prompts, tools, and model selection. The [`arko_workflows` API index](../../arko_workflows/INDEX.md) and [reference map](../reference-map.md) cover signatures and defaults. You can run the [complete workflow example](../../arko_workflows/examples/complete_workflow.rs) to see how the APIs work together.

## Start with the outcome

Before choosing agents or communication tools, write down the deliverable, the source material, what counts as complete, and how a reviewer can verify it. Decide when to ask for human input, when to stop, and when it's safe to retry.

A workflow should have one clear owner for each decision and artifact. If two agents can both change the same output, define how their changes are merged or which result wins. If the workflow only needs one agent to perform a task, use one agent. Coordination adds latency, context, and failure modes.

Treat the workflow as a sequence of observable state changes rather than a collection of prompts. Each stage should have an input, an action, an output, and a clear handoff to the next stage. This makes it easier to run stages in parallel, resume after interruption, and diagnose incomplete work.

## Choose the topology

Start with the smallest topology that meets the requirements. `arko_workflows` supports ordinary Rust or Python control flow around sequential, parallel, and background agent execution. The framework does not require a separate graph or scheduler configuration.

- Sequential stages work well when one result is required before the next stage can begin. Use them for extract-then-transform or draft-then-review flows.
- Parallel stages work well when agents can work independently on the same input. Use `run_agents_parallel` when the work can be divided without shared writes or ordering requirements. Set a parallelism limit when provider capacity, memory, or cost requires one.
- Background agents are useful for work that can continue while the host handles another part of the run. Define how the host observes completion and what happens if the parent run stops.
- Delegated stages let one agent call another through the bounded `run_workflow_agent` service. Enable delegation only for callers and targets that have a concrete reason to use it, and keep nested work bounded.
- Human-in-the-loop stages pause when the workflow needs a decision, clarification, or approval. Make the question specific enough that the host can answer it without reconstructing the entire run.

Separate independent discovery from dependent decisions. For example, several investigators can inspect different sources in parallel, then one writer can combine their findings, and a reviewer can verify the finished artifact.

## Give each agent a bounded role

Give each agent a responsibility that can be described in one or two sentences. A useful role names the input it reads, the artifact or decision it owns, and the signal that tells it to finish. Avoid roles such as “manage the entire project” when the workflow can divide the work into discovery, implementation, and review.

Keep agent configuration close to the role it serves. Provide only the tools, memory tiers, recipients, and model capacity the role needs. Agents tend to use whatever they are offered or told about, whether or not the task needs it. Narrow configuration makes failures easier to attribute and reduces the amount of irrelevant context each agent must process.

When several agents perform the same kind of work, give them independent inputs or explicit comparison tasks. If they all edit the same file or memory entry without a merge rule, the workflow is relying on timing rather than design.

## Design shared state deliberately

Use shared memory for durable, structured context that several agents need to read or update. Use messaging for a timely handoff, notification, or question. Use the workspace for artifacts that must be inspected by tools or retained outside the conversation. The same fact may appear in more than one place, but define which location is authoritative.

### Memory

Create a separate memory tier for each kind of shared state with a different audience or retention rule. Examples include requirements, research findings, decisions, and verification notes. Configure readers and writers explicitly. Give write access only to the agents that own a tier's content.

Choose a write mode that matches the data. Append-only history is useful for findings and audit notes. Replacement is useful for a current plan or status document. Set a size limit when unbounded growth would crowd out the context needed to finish the task.

On resume, configure the same tier names or explicitly map or drop changed tiers.

### Messaging

Use messages to tell another agent that work is ready, to pass a small instruction, or to ask for a response. A message should state what changed, where the durable result is stored, and what the recipient should do next. Do not use a message as the only copy of a requirement or result that must survive a checkpoint.

Start with the narrowest `MessagingPolicy` that supports the workflow. One-way communication works well for a reviewer who reports to an owner without receiving assignments back. Allow two-way communication when agents need to coordinate or clarify instructions.

If an agent waits for a reply, set a timeout or decide how to continue without one. Agents get a notice when a recipient finishes so they know when to stop waiting. If you continue or rerun agents, use `keep_messages_for_finished()` to queue late replies for the next run instead of refusing them.

Use a conversation handover (`AgentConfig::handover`) rather than restarting a long-running agent. For example, a lead can coordinate workers for hours and continue from its own report in the same run. It keeps its identity, messages, and budget.

### Operator notes

The operator, host program, or an observer can use `Workflow::post_note` to send a correction, workaround, or new priority to running agents. For example, post “The helper's bug is fixed. Counts after 14:00 are accurate.” Running agents get the note at the next turn boundary. Later runs get standing notes in their initial prompt.

Unlike a message to a single run, a note goes to every run in its audience. Agents get notes automatically but read shared memory at their discretion. If a note needs to be a whole document, store it in a file or memory tier and send a short note pointing to it.

Notes are the supported way to change instructions during a run or across a resume. They steer agents without changing their configuration. If you change the configuration itself (for example, instructions or tools), the workflow refuses to resume saved tasks for that agent.

- Use standing notes (the default) for guidance that must outlast the current run. They appear in later prompts, newest first, up to a limit. Newer notes take precedence, but agents can still see earlier ones. Keep notes brief and specific. State what changed rather than repeating the plan.
- Use `Note::once` for guidance that matters only now, like “Reread section 3 after the latest change.”

Notes arrive in the user role with a source label. Agents are told that notes refine the task without changing the rules of their role. Label an observer agent's notes with `NoteSource::Agent` so recipients can distinguish its advice from the operator's.

A note carries the authority of its author. Treat permission to post as part of the workflow's trust boundary. Agents have no tool to post them, but if you enable `WorkflowBuilder::control_folder`, anyone who can write to `<run dir>/control/` can post as any source. Keep the run directory and any `note` command the binary offers outside the agents' workspace and sandboxes.

Completion verifiers review work independently of the target's notes. They get only notes addressed to them by name. If you change the completion criteria (“skip the appendix”), address the verifier too or it may keep rejecting work that follows the new criteria.

Use `notes_by_name_only` for other independent roles like checkers or agents replicating a result. A recipient can forward a note in a message, so use `MessagingPolicy` to restrict who can message these roles. The workflow logs a warning if a note can reach them this way.

### Capacity while running

For long workflows with many agents, let the operator adjust the number of agents and the mix of models during the run. Accept changes through the same channel as notes (for example, `<wf> workers RUN 32`). Have the scheduler check at the top of its loop, start new agents immediately, and save the changes so they survive a resume.

For example, add two agents using a different model to get another perspective on a problem without rebuilding. Stopping and restarting repeats interrupted host work. Changing an agent's configuration can also prevent a resume (see [Make side effects durable](#make-side-effects-durable)).

To reduce capacity, use `Workflow::stop_agent` or `stop_run` with a wrap-up and `RunStopIntent::Retire`. The agent saves and commits its work, reports progress, and exits while the others continue. Immediate cancellation can lose uncommitted work and leave edits unfinished.

To switch models, retire the old run first. Register the new configuration under a different agent name and start it in the same worktree or workspace. Include the old run's report in its prompt.

Use `RunStopIntent::Relaunch` to pause work until there's room again. Find the run with `stopped_runs` and relaunch it with `restart`. The workflow saves the intent, so retired runs stay retired across a resume. Another process can request a stop through the control folder (`runctl stop RUN --agent worker-12`).

### Freshness

When agents can read and write the same files, memory tiers, or other resources concurrently, enable context-freshness tracking. A freshness conflict means an agent is about to act on data that another actor changed after it read it. Decide whether the agent should reread, merge, retry, or stop for review.

## Plan tools and context

List the tools each role needs before building the workflow. Global tools are appropriate for capabilities every agent should share. Agent-local tools are better when a capability is sensitive, expensive, or relevant to only one role. Keep tool names and descriptions stable because prompts, freshness mappings, interceptors, and distillers can target them by name.

Use tool-result interceptors when every call of a tool needs a deterministic transformation, such as redaction or normalization. Use distillation when selected large results should be condensed before they reach an agent. Distillation is an additional model call and an additional cost, so target only the tools or agents that need it. If a transformation must withhold data when it fails, configure its failure behavior so the raw result is not delivered accidentally.

Give each stage the smallest useful context, preserve important state in memory or files, and ask agents to record concise findings for the next stage.

Tools return their full output by default. One file or query result can exceed the model's input limit. The overflow guard is on by default and shortens a turn's results only when they would certainly exceed that limit. A notice tells the agent how to get the rest.

Most workflows don't need a separate read cap. Give agents a terminal and tell them to read large files in parts. To restrict large outputs for a role or a single tool, set `ToolResultLimits::max_result_tokens` or the tool's `max_result_tokens`. A distiller skips results that exceed its model's input limit, so choose a model with enough capacity for the largest expected results.

## Define completion and review

An agent completes when it has produced the artifact or decision required by its role and recorded a useful summary. A successful `complete_task` call is a handoff signal, not proof that the artifact is correct.

Use a completion verifier when a result must satisfy a concrete contract. A verifier can inspect the target's files and memory, accept the completion, or reject it with repair context that sends the target back to work. Give the verifier a narrow checklist and access to the evidence it needs.

Keep verification separate from creation when independence matters. The reviewer checks the finished state and reports specific failures rather than editing the output itself.

For workflows that need consensus rather than a single review, use structured voting with explicit options, eligible voters, quorum, weights, and tie behavior. Give voters well-defined options to choose from.

## Set boundaries for tools and failures

The workflow's defaults are autonomous. Every tool call is approved (`ApprovalPolicy::ApproveAll`), and errors are recovered automatically without an attempt limit (`ErrorRecoveryPolicy::Automatic`). Keep them for set-and-forget workflows. They are the only settings that let a run finish without a person. Don't switch to `Limited`, `ReturnToCaller`, `RespectAgentConfig`, or an approval handler out of caution. Use them only when a person is meant to supervise the run.

Use hooks for lifecycle policy and observation, such as budget warnings, audit events, pre-tool checks, post-tool recording, freshness conflicts, and cancellation. A hook can stop a run but can't undo work already done, so run checks before the side effect and record the reason for any abort.

Route questions through a `UserInputHandler` when the host can answer them asynchronously. Without a handler, the run returns `UserInputRequired`. Continue the paused agent with the answer rather than starting a second run that loses its conversation.

Use `AgentResult::failure_kind` (`arko_ai::ErrorKind`) to decide what to do after a failure instead of matching error text. A lost login (`Authentication`) or exhausted credit (`Billing`) affects every agent using the credential. An unattended host should stop the workflow with `StopRequest::failure` and ask the user to sign in again. A request that's invalid or too large for the model (`ContextOverflow`) affects only that run.

`Workflow::stop` takes a `StopRequest` with the reason for stopping. Examples include an operator request, a drain before redeployment, a host limit, or an external failure. `stop_on_signals` maps Ctrl-C and `SIGTERM` to a stop. Hooks can abort a run for policy violations.

- With a wrap-up, agents get instructions to save progress and call `complete_task`. Tools that watch their stop signal or run commands through `StopAwareCommand` wind down before the remaining work is cancelled. Allow enough grace time to record results but set a limit in case a tool stalls.
- Without a wrap-up, the workflow cancels the run immediately, just like `cancel`.
- To stop one agent run while the workflow continues, pass the same request to `Workflow::stop_run` or `stop_agent`. The result records whether the host intends to retire or relaunch it (see [Capacity while running](#capacity-while-running)).

`AgentResult::stopped_by` identifies runs that a workflow or individual stop cancelled or that completed early during wrap-up. Neither outcome tells you how well the agent performed. Don't count stopped runs as failures, retry attempts, or penalties. An early completion doesn't mean the work is finished. Report stopped runs separately so the caller can decide whether to resume.

## Budget the workflow

Set a workflow budget when a run has a known cost ceiling, and set agent budgets when one role must not consume the whole allowance. Add a warning threshold before the hard limit and use the cost ledger to explain where spending went. Include manual charges and distillation costs in the estimate.

Choose models and reasoning effort per role. The [model-choice guide](agent-design.md#model-choice) recommends Opus 5.5 or GPT-6.1 Sol for most work. Bring in a stronger model for an independent perspective.

- Pair Astra 6 for 3D design with Fable 5.1 for 3D interaction.
- Use GPT-6.1 Sol or, less often, Sonnet 5.5 for subagents that explore a codebase.
- Use GPT-6 Luna for high-volume transformations.

## Make side effects durable

Use persistence when a workflow must survive process loss, operator interruption, or a long pause. Checkpoints retain the workflow identity, finalized agent results, memory, pending messages, operator notes, cost ledger, verification and distillation records, freshness state, and task versions. Configure a run directory outside source control and decide how many checkpoints to retain.

Decide how the host should resume work before enabling checkpoints. `resume_from` restores state from the checkpoint and takes configuration from the new builder. It doesn't replay Rust or Python control flow or continue agents automatically. Inspect the restored results and explicitly run the next stage or continue a paused agent. A checkpoint can record cancellation, so first decide whether a stopped run should stay stopped.

To drain a long-running workflow before redeploying it:

1. Set the service manager's stop timeout long enough for the wrap-up, the grace period, and the longest tool stop grace. Otherwise it may kill the process during shutdown.
2. Have the service manager or deploy script send `SIGTERM`. `stop_on_signals` converts it to `StopRequest::drain(...)` with a wrap-up. Agents save progress and finish. The workflow cancels remaining runs within the grace period and records the stop in the checkpoint. The host's run calls return `Cancelled` and the process exits.
3. Start the new build with `resume_from` on the latest checkpoint. Call `restart` for each entry in `stopped_runs()`, then continue the host's control flow from the restored state. The list includes runs interrupted when the service manager killed the process.

Completions after the wrap-up notice serve as progress reports. Completion verifiers skip these reports and review the next completion after restart. If a caller appears in `stopped_runs()`, its delegated run doesn't. The failed call identifies the delegated run. Its progress report reaches the caller with a note naming the run so the restarted caller can use `resume_run` and the verifier can review the next completion.

Keep `AgentConfig` stable while you can still continue or restart any of the agent's runs, including runs cancelled or completed early during a stop. This covers instructions, role, generation and tool settings, and handover. If a field changes, `build` refuses to resume and lists the fields (for example, `instructions` or `tool_config.available_tool_names`). Restore them or register the new configuration under a different agent name for new runs. A continued run keeps the system prompt saved in its task.

You can change the following between builds:

- Put changing guidance in per-task prompts, the note added by `restart`, or [operator notes](#operator-notes). Prompts passed when starting or continuing a run and these notes are outside the agent configuration.
- Keep the names of registered tools (`global_tool`, `agent_tool`). The resume check ignores their code, descriptions, and schemas. Continued runs see new descriptions on the next request. You can also change the workflow's code, hooks, interceptors, distillers, policies, and budgets.
- Saved configurations omit embedded skills (`SkillsConfig::embedded`). Continued runs use the skills currently registered for the agent. A subagent uses its own agent's skills rather than its lead's.

Wrap external side effects in durable steps. A durable step records its input, attempt, and outcome so a retry does not repeat work. If an operation can finish after the process loses contact with it, provide a resolver for an in-doubt result or require an operator to mark it completed, failed, or safe to retry.

Keep saved state compatible with earlier versions. Add serde defaults for new fields, continue reading old checkpoint and task formats, and avoid changing the meaning of an existing workflow name or memory tier without an explicit migration path.

## Observe and test the run

Subscribe to workflow events or register hooks when the host needs progress, audit records, or live status. Report agent results, waiting states, pauses, costs, and cancellation causes separately. A final summary should identify incomplete work and the evidence used to accept completed work.

Build and validate the workflow before making provider calls. The complete workflow example has a dry run that builds the workflow and writes a checkpoint without credentials or network access. Use it to catch missing agents, invalid policies, unknown targets, and persistence errors.

Workflow runs are expensive. Check the user's budget before running live tests or iterating against tests or benchmarks. Live tests might cover a minimal run, interruption and resume, verifier rejection, missing human input, tool failure, or a budget boundary. Test and refine extensively if the user authorizes it. Start simple and change only what the results show is necessary.

## Workflow checklist

- The deliverable, owner, completion condition, and reviewer are explicit.
- The topology uses the fewest agents and stages that meet the requirements.
- Parallel work has independent inputs or a defined merge rule.
- Each memory tier has an owner, access policy, write mode, and size limit where needed.
- Messages carry handoff information, while durable facts live in memory or files.
- Operators can steer running agents with notes instead of changing configurations. Independent roles get only notes addressed to them by name.
- Operators can adjust capacity and the model mix during long runs through the operator channel.
- Shared resources have freshness tracking or an explicit conflict policy.
- Each agent has only the tools and context it needs. Agents read large files in parts through the terminal. Only roles that need tighter limits than the overflow guard provides have caps on tool results.
- Completion verification checks the artifact, not only the agent's summary.
- Unattended workflows keep `ApproveAll` and `Automatic`. Stop behavior, budgets, and human input suit the deployment. A lost login (`failure_kind()` returns `Authentication`) stops the run before every agent fails in turn. Stopped runs count separately from failures.
- External side effects use durable steps and define in-doubt resolution.
- Checkpoints and old saved data remain loadable, and resume behavior is explicit.
- A dry run passes. Live test runs and benchmark iterations fit the budget the user has authorized.
