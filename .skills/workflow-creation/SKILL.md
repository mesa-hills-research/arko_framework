---
name: workflow-creation
description: Design or modify arko_workflows workflows when a task involves workflow topology, agent coordination, shared state, verification, persistence, or lifecycle behavior.
---

# Workflow creation

Use this skill when creating or changing a workflow in `arko_framework`.

Build each `arko_workflows` workflow as a binary. The library supports more complex, autonomous workflows than a wrapper around `arko_agents`. Write a wrapper (for example, an agent configuration run through `arko_agents_cli`) only if the user asks for one.

## Read the relevant guidance

The design guides offer ideas, not rules.

- Read the [general workflow design guide](../../docs/guides/workflow-design.md) before choosing the topology or shared-state design.
- Read the [general agent design guide](../../docs/guides/agent-design.md) when changing agent roles, prompts, tools, models, or reasoning effort.
- Consult the [`arko_workflows` API index](../../arko_workflows/INDEX.md) for exact signatures, defaults, and persistence behavior.
- The [complete workflow example](../../arko_workflows/examples/complete_workflow.rs) shows how to combine memory, messaging, verification, distillation, checkpoints, and resume.

## Design the workflow

Start with the simplest approach that could work. Keep control flow explicit and add complexity only when that approach falls short. Each extra agent, shared write permission, retry, or expensive model call should serve a specific purpose.

1. Define the deliverable, the source of truth, who reviews the result, and when the work is complete. Identify the decisions that need human input and the steps that are safe to retry.
2. Choose the smallest topology that fits. Run dependent stages in sequence and independent stages in parallel. Limit delegation to useful subtasks. Pause for human input when the workflow can't make a decision safely.
3. Give each agent one well-defined role. Specify its inputs, the outputs it owns, the tools and memory tiers it can use, and who it may contact.
4. Use memory for durable shared state, messages for handoffs and questions, and files for artifacts. Assign every shared resource an owner and an access policy.
5. Enable freshness tracking when agents can concurrently read and write the same files, memory tiers, or other resources. Decide whether to reread, merge, retry, or request a review on conflict.
6. Add completion verification when a successful `complete_task` call isn't enough evidence that the artifact is correct. Keep reviewers independent when that matters.
7. Configure stopping, budgets, and human input for the deployment. For unattended workflows, keep the defaults `ApprovalPolicy::ApproveAll` and `ErrorRecoveryPolicy::Automatic`. Only these settings let a run finish without a person.
8. Use persistence for runs that must survive interruption. Wrap external side effects in durable steps. Decide how to handle a step if you can't tell whether it completed. Preserve compatibility with earlier checkpoints and task files.

Mentioning a feature in a prompt or offering a tool or parameter encourages the agent to use it even when the task doesn't require it. Choose what each agent sees and make it clear what's optional. Follow the recommendations for models and reasoning in the model-choice section of the agent guide. Leave `model.max_output_tokens` at the model maximum unless you need a specific limit.

### Stops and restarts

In a long-running binary, install `stop_on_signals` with a `StopRequest`. Allow enough time for the agents to save their progress after Ctrl-C or `SIGTERM` and before cancellation. Have long-running tools watch `TaskContext::stop`. Use `StopAwareCommand` for subprocesses instead of a custom stop-file protocol.

If `AgentResult::stopped_by()` is set, count the result as neither a failure nor completed work. For failures, check `AgentResult::failure_kind()` rather than matching the error text. A lost login (`Some(ErrorKind::Authentication)`) will affect every agent using that credential. Stop the workflow with `Workflow::stop` and `StopRequest::failure`, save it, and ask the user to sign in again. `ContextOverflow` and `InvalidRequest` affect only the failed run.

On resume, use `stopped_runs()` and `restart` to relaunch stopped runs. For redeploys, keep each agent's configuration fixed across builds. Put guidance that changes between builds in per-task prompts, restart notes, or operator notes. See the drain-and-redeploy loop in the workflow design guide and [Plan for live updates](#plan-for-live-updates).

## Design patterns

Many workflows need none of these patterns. Use one only when it solves a coordination problem in your workflow.

### Orchestrator and delegated specialists

Give one lead agent responsibility for splitting up the work, delegating it, combining the results, and making the final decision. Let it spawn or call specialists for independent subtasks. Limit each assignment and require the specialist to return evidence, an artifact location, and any open questions.

Use `run_workflow_agent` for bounded delegation. Specify caller and target allowlists and a concurrency limit. If the host handles scheduling, use the workflow execution methods instead.

Start only as many specialists as can usefully work independently. A research workflow might let a lead start up to eight researchers on demand. A smaller task might need only two. Keep specialist inputs separate when independent discovery matters, and decide whether specialists may message the lead, one another, or both.

### Verifier-driven repair

If the agent's `complete_task` summary isn't enough evidence, have a verifier review the work before accepting it. The verifier can accept the work or report minor or major findings.

- For a minor finding, send specific feedback to the agent responsible. Continue the same task so the agent keeps its context and repair history.
- For a major finding, start a fresh task for that agent so it can reconsider a flawed approach. Give it the findings and required evidence in the new prompt or through memory.

Continue with the same verifier across reviews. Enable `reuse_conversation(true)` to retain its reasoning about the same target task. If a review needs a new verifier run, provide earlier findings or a summary of the changes since the last review. Conversation reuse depends on the target task ID. When a major repair starts a new target task, pass the earlier findings through persistent memory or the review prompt.

Set a cap on minor repairs, typically 10–15 across all targets and review passes. `CompletionVerifierConfig::minor_rejection_cap` applies separately to each target task and verifier. Enforce any workflow-wide cap in the host or orchestrator. At the limit, stop requesting repairs and either escalate or explicitly mark the result incomplete.

### Verifier feedback to the orchestrator

Send every finding to both the orchestrator and the agent responsible for the repair. Use recurring findings to update instructions, task assignments, or acceptance criteria for future specialists. Store findings that apply across sessions in a dedicated memory tier so later runs can avoid the same mistakes.

### Independent research and replication

Let the lead delegate independent questions to researchers. Keep each researcher's evidence separate until the lead combines the results. Researchers can message the lead and one another to compare or correct findings. Record agreed conclusions separately and retain the original evidence. Independent prompts and separate outputs make researchers more likely to rediscover counterexamples than to copy them from the first report.

### Handover reports for long runs

If an agent may approach its context or input-token limit, set `AgentConfig::handover` to a threshold that suits the model. For example, use `HandoverConfig::at_context_fraction(0.25)` or `at_input_tokens(200_000)` for a long research run.

At the threshold the runtime asks the agent to report the task, completed work and evidence, decisions, open questions, and next steps. The report also says what the agent is waiting for and from whom. The agent submits the report with `handover_report` when offered or as a text reply otherwise. During that turn the runtime rejects all other tool calls except `complete_task`.

The same task continues in a fresh conversation that starts with the task and the report. The workflow keeps the agent's identity, delivered messages, and budget but refreshes its recipient list. You don't need to checkpoint or restart anything by hand.

Set `report_request` to ask for workflow-specific content. The host can request a handover with `UserCommand::RequestHandover`. The report helps the agent continue its own task. Save durable results in memory or files as usual.

## Choose the autonomy level

Decide how much supervision the workflow needs before configuring policies and tools. Default to full autonomy. Choose supervision only when a person should take part in the run, not out of caution.

- For an autonomous workflow, keep `ApproveAll` and `Automatic`. Leave `llm_error_policy` at its default so agents pause on error and the workflow can recover instead of ending the run. Define budget limits, cancellation behavior, and the complete toolset in advance. Omit `ask_user` unless a handler can answer automatically. An unanswered question pauses the run.
- A supervised workflow can pause for approvals, error decisions, and questions. Give the host a clear way to continue. Make each question specific enough to answer without reconstructing the run.
- A remotely supervised workflow can run autonomously and send status updates, failures, or decision requests through an integration like a Telegram bot or another API service.

Use operator notes (`Workflow::post_note`) if a person or observer may need to guide a long run. Enable `WorkflowBuilder::control_folder()` so a `note` subcommand or another process can post notes during the run. Changing the agent configuration instead (for example, its instructions) prevents the workflow from resuming tasks saved with the old configuration.

Mark agents that should stay independent (checkers, independent replicators) with `notes_by_name_only`. Completion verifiers receive only notes that name them during reviews. Keep the run directory and any `note` command out of the agents' reach. See the operator-notes section of the workflow design guide.

Decide what the workflow may do on its own, what it must report, and when it must stop. Choose tools accordingly, including `ask_user`, approval requests, error-recovery pauses, and external notifications.

## Plan for live updates

Over several hours you may need to correct instructions, add agents after a usage reset or a credit purchase, or try another model on a stalled task. Without live controls, each change requires a full stop and restart. A graceful stop lets every agent save and commit its work first (about 10 minutes for 24 agents). Restarting also repeats interrupted host work.

Build subcommands into the workflow binary from the start. Have them act on the live run through its run directory.

- `<wf> agents RUN_DIR` lists each agent's status and current work. Use `Workflow::agent_status` or read the checkpoint as `runctl status` does.
- `<wf> note RUN_DIR "text" --to worker-3,worker-7` sends notes and messages. Use `--except` to exclude recipients or omit both flags to address everyone by default. Post a note through the control folder (`WorkflowBuilder::control_folder`, `notes::control::post_note`) with an `Only` or `Except` audience. Each recipient gets it at its next turn boundary. Use `--once` for a temporary instruction. Respect the restrictions on operator notes above.
- `<wf> agents add RUN_DIR 2 --model opus-5.5` starts the new agents immediately.
- `<wf> agents remove RUN_DIR worker-12` asks the agent to save and commit its work. It retires when its run ends.
- `<wf> agents set RUN_DIR worker-7 --model opus-5.5` replaces an agent rather than switching models in a live conversation. Let the old run save and commit its work and report its progress. Start a fresh conversation with that report and the new configuration in the same worktree or workspace. Immediate cancellation loses uncommitted work and leaves edits unfinished. Register the new configuration under its own agent name (`worker-7-opus`) because a saved run resumes only with its original configuration.

Have the host scheduler read requests to add, remove, or change agents at the start of each loop iteration. Apply them without interrupting the rest of the workflow and save them in the run state so the changes survive a restart.

To retire or replace one agent, stop just its run with `Workflow::stop_agent(name, StopRequest::operator(reason).wrap_up(within), RunStopIntent::Retire)` or `stop_run` with the run ID. The tools receive a stop signal and the agent gets a request to save its progress and call `complete_task`. Tell agents where to save progress, for example by committing in their worktree.

The run call returns a progress report with `stopped_by` set. Give this report to the replacement. The run is cancelled (`WorkflowError::AgentStopped`) only if the wrap-up period expires first. Other agents continue working. Even after a resume, `stopped_runs` and `restart` won't relaunch a retired run. Use `RunStopIntent::Relaunch` to keep it for a later `restart` instead.

Have a `stop` subcommand write the request to the control folder using `notes::control::request_stop` as `runctl stop` does. The running workflow applies it within a second. See [Stopping one agent run](../../arko_workflows/INDEX.md#stopping-one-agent-run) in the API index and [Capacity while running](../../docs/guides/workflow-design.md#capacity-while-running) in the workflow design guide for scheduling.

## Implement and verify

- Inspect existing workflow code and saved-data formats before changing them.
- Use the overflow guard (`ToolResultLimits`, on by default) for tool results too large for the model instead of adding a read cap in a hook. Give agents that work with large files a terminal and tell them to read in parts (`wc -l`, `grep -n`, `sed -n 'a,bp'`). For agents without a terminal, you can opt into line ranges for `read_file`. Set `max_result_tokens` only if a role or tool needs a tighter budget.
- Resume with the original build and agent configurations. If the workflow refuses to resume, it lists the changed configuration fields. Restore them or register the new configuration under another agent name.
- Use the framework's builder and execution APIs instead of adding a separate scheduler or graph layer.
- List required and optional external programs in `WorkflowMetadata` with installation instructions. Check them at startup with `missing_dependencies()`. If a required program is missing, stop before any model call. Warn about missing optional programs.
- Run `cargo fmt --all -- --check` and the repository's required locked checks after implementation.
- Try a dry run before provider calls if the workflow supports one.
- Workflow runs are expensive. Check the user's budget before iterating on tests or benchmarks and before live tests of pauses, errors, rejected completions, stops (including wrap-up), budgets, persistence, and resume. Extensive testing and refinement is fine when the user authorizes it. Start simple and change only what the results show is necessary.
- Report incomplete work, costs, and the evidence used to accept a result. Report pauses, stops, and their causes separately from failures.
