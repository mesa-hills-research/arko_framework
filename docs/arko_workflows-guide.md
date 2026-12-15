# arko_workflows guide

A workflow is ordinary Rust code. You decide which agents run and in what order. You
don't need to define a graph or pipeline. The library runs the agents and provides
shared memory, messaging, budgets, hooks, context freshness tracking, completion
verification, durable steps, and persistence.

Start with the [README](../arko_workflows/README.md) to add the crate and run your
first workflow. The [API index](../arko_workflows/INDEX.md) lists the public types,
signatures, defaults, and agent tool contracts. The
[reference map](reference-map.md#arko_workflows) summarizes the defaults for all
four crates.

`LLMClient::from_env()` reads the variables listed in the arko_ai guide's
[Providers and credentials](arko_ai-guide.md#providers-and-credentials) and ignores blank
values. Build the client yourself to use another credential source such as a Codex
`auth.json` (`arko_ai::CodexAuthFile`).

- The [DeepCoder example](../arko_workflows/examples/deepcoder/README.md) runs a
  complete workflow with an orchestrator, a coder, and a verifier.
- Describe a use case to the [forge](../arko_workflows/examples/forge/README.md). An
  architect agent works with explorer agents to design and write an `arko_workflows`
  crate. The forge checks that the crate builds and passes its tests.
- [`complete_workflow.rs`](../arko_workflows/examples/complete_workflow.rs) shows
  how to combine workflow primitives, resume from a checkpoint, and call
  `continue_agent` and `resume_agent`. Use `--dry-run` to try it without
  credentials.

## Running agents

To run agents in sequence, pass each result to the next agent:

```rust
let a = workflow.run_agent("architect", prompt).await?;
let c = workflow.run_agent("coder", &a.summary).await?;
let v = workflow.run_agent("verifier", &c.summary).await?;
```

Run them in parallel, including several runs of one configured agent:

```rust
let results = workflow.run_agents_parallel(vec![
    ("coder", "Implement auth module".into()),
    ("coder", "Implement database module".into()),
]).await?;
```

Run them in the background:

```rust
let handle = workflow.spawn_agent("researcher", "Find relevant files").await?;
// ... do other work ...
let result = handle.wait().await?;
```

You can also decide what to run on each iteration of a loop:

```rust
loop {
    let next = my_planning_function(&workflow.context())?;
    match next {
        Action::RunAgent { name, prompt } => {
            workflow.run_agent(&name, &prompt).await?;
        }
        Action::Done => break,
    }
}
```

The workflow manages `run_agent`, `continue_agent`, `resume_agent`,
`run_agents_parallel`, and `AgentHandle::wait`. It records costs and results and
applies budgets, hooks, verification, and persistence. It handles tool approvals and
error recovery according to the workflow's
[policies](#approvals-and-error-recovery). By default it approves every call and
recovers from errors automatically.

`run_agents_parallel` returns paused agents' results alongside the others. A pause
for input, a decision, or a completion that a verifier couldn't review isn't a
failure. You can continue the agent later. Use `max_parallel_agents(n)` to limit how
many agents in a parallel call run at once. The default is unlimited. Set
`fail_fast(true)` to stop the others on the first failure. It's off by default.

To handle events yourself, split the handle returned by `spawn_agent` into its
channels. You're then responsible for approvals, usage accounting, and recording
results:

```rust
use arko_agents::{AgentEvent, UserCommand};

let handle = workflow.spawn_agent("agent", "task").await?;
let (mut events, commands, join, _name) = handle.into_parts();

while let Some(event) = events.recv().await {
    match event {
        AgentEvent::ToolCallAwaitingApproval { tool_call_id, .. } => {
            commands.send(UserCommand::ApproveToolUse {
                tool_call_id,
                custom_tool_output: None,
                message_to_agent: None,
            }).await.ok();
        }
        AgentEvent::TaskStreamEnd => break,
        _ => {}
    }
}
let _task = join.await.expect("agent task panicked")?;
```

To let an agent decide which other agents run, enable
[workflow services](#workflow-services-and-voting).

## Stopping a run

A `Workflow` represents one run. Call `cancel()` on the workflow to stop it. To
cancel from another task or thread, use the `WorkflowCancelHandle` returned by
`cancel_handle()`. You can clone the handle:

```rust
let cancel = workflow.cancel_handle();
tokio::spawn(async move {
    if tokio::signal::ctrl_c().await.is_ok() {
        cancel.cancel();
    }
});

match workflow.run_agent("coder", "Implement the parser").await {
    Ok(result) => println!("{}", result.summary),
    Err(WorkflowError::Cancelled) => {
        // The agents have stopped, and their results are recorded.
        for agent in workflow.result().agent_results {
            println!("{}: {:?}", agent.agent_name, agent.status);
        }
    }
    Err(error) => return Err(error),
}
```

Cancellation tells all running agents to stop, including those started with
`spawn_agent`. Each pending call waits for its agents to finish, records their
results, and returns `WorkflowError::Cancelled`. A stopped agent has status
`AgentRunStatus::Cancelled`. Later calls return the same error immediately without
starting any agents.

An agent stops at its next step or when its current tool call returns.
`wait_for_message` returns immediately. The workflow aborts any agent still running
at the end of the grace period. Use `cancel_grace_period` to change the default of
30 seconds from the stop request. An agent running inside another agent's tool call
gets half its parent's time. This includes completion verifiers.

`cancel()` returns `false` if the run had already stopped. The `OnWorkflowCancelled`
hook fires once and `PostAgentCancellation` fires for each cancelled agent.

A hook that returns `Abort(reason)` stops the run the same way, and the calls
return `WorkflowError::AbortedByHook` instead. Whichever stop comes first stands.

With persistence, the checkpoints written after the stop record it in
`cancellation`, and `finish()` saves one and returns the stop's error. Resuming
from such a checkpoint starts the run again. To keep a cancelled run stopped,
check the checkpoint's `cancellation` before calling `resume_from`. From Python,
`workflow.cancel()` stops the run, and pending `run_agent` and
`run_agents_parallel` calls raise `arko_workflows.WorkflowCancelled`. See
[stopping a run](../arko_workflows/INDEX.md#stopping-a-run) for the details, including durable steps.

### Graceful stop

Use `stop(StopRequest)` to give a reason for stopping the run. Choose
`StopKind::Operator`, `Drain` (before a redeploy), `Limit`, or `Failure`. By default
the workflow cancels immediately, as with `cancel()`. To let running agents finish
their work, set a wrap-up period. During wrap-up:

- No new agent runs start.
- Tools receive a stop signal. A `StopAwareCommand` child finds its `ARKO_STOP_FILE`
  and `wait_for_message` returns.
- At the next turn boundary, the workflow tells each agent to save its progress and
  call `complete_task`. Completion verifiers skip this call because it reports
  progress.

When the last agent finishes or the time runs out, the workflow cancels the run as
above with `CancelCause::Stopped` and saves a checkpoint. Use `stop_on_signals` to
request a stop on Ctrl-C and `SIGTERM`:

```rust
use arko_workflows::{StopRequest, stop_on_signals};

let _signals = stop_on_signals(
    workflow.cancel_handle(),
    StopRequest::drain("stopped by a signal").wrap_up(Duration::from_secs(90)),
)?;
```

A second signal ends the wrap-up at once, and a third kills the children of
running `StopAwareCommand`s (on Unix) and exits the process. Under
systemd, give the unit `KillMode=mixed` and a `TimeoutStopSec` longer than the
wrap-up, the grace period, and the longest tool stop grace together.

Use `AgentResult::stopped_by()` to avoid counting stopped runs as failures. It
identifies both cancelled runs and runs that completed during wrap-up. After you
resume from the checkpoint, `stopped_runs()` lists these runs and any interrupted
ones. Call `restart(&run, note)` for each. If an agent delegated the run, the
workflow gives that agent the run ID so it can resume the run itself:

```rust
let resumed = builder.resume_from(&checkpoint).build()?;
for run in resumed.stopped_runs() {
    resumed.restart(&run, "").await?;
}
```

See [graceful stop](../arko_workflows/INDEX.md#graceful-stop) for the wrap-up notice
and rules. The
[workflow design guide](guides/workflow-design.md#make-side-effects-durable)
explains what you can change when resuming after a redeploy.

Use `stop_run` to stop one run or `stop_agent` to stop all runs of one agent. The
same stop rules apply while the rest of the workflow continues. For example, you can
let an agent save its work and report progress before retiring it or switching
models. The workflow saves the host's choice. `RunStopIntent::Retire` permanently
excludes the run from `stopped_runs()`. `Relaunch` includes it for a later
`restart`:

```rust
use arko_workflows::{RunStopIntent, StopRequest};

let request = StopRequest::operator("moving it to Opus 5.5").wrap_up(Duration::from_secs(600));
workflow.stop_agent("worker-7", request, RunStopIntent::Retire)?;
```

See [stopping one agent run](../arko_workflows/INDEX.md#stopping-one-agent-run).

## Shared memory

Memory tiers are named, access-controlled text stores shared by the agents:

```rust
let workflow = Workflow::builder()
    .memory(
        MemoryConfig::new()
            .global_tier("decisions")
            .broadcast_tier("architecture", ["architect"])
            .tier(MemoryTier {
                name: "coder-notes".into(),
                content: String::new(),
                readers: AccessScope::Only(["coder", "verifier"].iter().map(|s| s.to_string()).collect()),
                writers: AccessScope::Only(["coder"].iter().map(|s| s.to_string()).collect()),
                write_mode: WriteMode::AppendOnly,
                entries: Vec::new(),
                max_bytes: Some(256 * 1024),
            })
    )
    .build()?;
```

`build` rejects an access set that names an unregistered agent. The workflow gives
each agent tools according to its permissions:

- `read_memory` if it can read at least one tier
- `write_memory` if it can write to at least one tier
- `list_memories` if it has either permission. The list includes only tiers the
  agent can access.

Each write stores the text once and records the author, task, timestamp, and entry
ID. You can set a byte limit per tier. By default there's no limit. A read can
request just the end of a tier. After the first full read, `read_memory` returns
exact versioned changes. See
[context management](context-efficiency.md#memory-reads).

On `resume_from`, the memory configuration in your code sets access and limits. The
checkpoint supplies content by tier name. If a checkpoint tier isn't configured, the
build fails unless you rename it with `rename_memory_tier_on_resume` or drop it with
`drop_memory_tier_on_resume`.

## Hooks

Use synchronous hooks to log, monitor, or control the workflow:

```rust
use arko_workflows::prelude::*;

let workflow = Workflow::builder()
    .hook(HookPoint::PostAgentCompletion, Arc::new(|ctx| {
        println!(
            "Agent '{}' done. Spent ${:.4}",
            ctx.agent_name.as_deref().unwrap_or("?"),
            ctx.budget_spent
        );
        HookResult::Continue
    }))
    .hook(HookPoint::PreToolExecution, Arc::new(|ctx| {
        if ctx.tool_name.as_deref() == Some("dangerous_tool") {
            return HookResult::Skip;
        }
        HookResult::Continue
    }))
    .hook(HookPoint::OnBudgetWarning, Arc::new(|ctx| {
        eprintln!("WARNING: Budget at ${:.4}", ctx.budget_spent);
        HookResult::Continue
    }))
    .build()?;
```

Register hooks at these points:

- `PreWorkflow`, `PostWorkflow`
- `PreAgentSpawn`, `PostAgentCompletion`, `PostAgentFailure`,
  `PostAgentCancellation`, `PostAgentInterruption`
- `PreToolExecution`, `PostToolExecution`, `PostToolResultInterception`
- `OnUserInputRequired`, `OnAgentPaused`
- `OnBudgetWarning`, `OnBudgetExceeded`
- `OnWorkflowFailed` (once per failed run call, and not for a pause or a cancellation),
  `OnWorkflowCancelled`, `OnWorkflowPause`, `OnWorkflowResume`
- `OnAgentMessage`, `OnFreshnessConflict`

A hook returns `Continue`, `Skip`, `Reject(message)`, or `Abort(reason)`. Only
`PreToolExecution` can reject a tool call with `Skip` or `Reject`. Use `Reject`
to tell the agent why. At any point, `Abort`
[stops the whole run](#stopping-a-run), cancels running agents, and makes the run
calls return `WorkflowError::AbortedByHook`. Aborting at `PreToolExecution` prevents
the call. At `PostToolExecution` the result stands.

Hooks can't change tool output. To change a result before it enters the agent's
conversation, use a `ToolResultInterceptor`. See
[hooks and human input](../arko_workflows/INDEX.md#hooks-and-human-input) for when
each hook fires and what its context contains.

## Context freshness

Freshness tracking records versioned reads and writes of files, directory trees,
memory tiers, and resources you define. After a successful write, active agents that
read the resource earlier get a notice at their next turn boundary. The notice
doesn't interrupt a wait. You can also block writes by agents with stale reads until
they reread the resource:

```rust
let workflow = Workflow::builder()
    .context_freshness(ContextFreshnessConfig {
        block_on_conflict: false,
        ..ContextFreshnessConfig::default()
    })
    .build()?;
```

`ContextFreshnessConfig::default()` blocks stale writes. It tracks reads through
`read_file` and `list_files` and writes through `write_file`, `edit_file`, and
`apply_diff`. You can change how tool names map to resources.

Notices identify the resource but don't include the change. A write also fires
`OnFreshnessConflict` once for each other active reader whose copy is now stale. A
finished task gets neither a notice nor a hook call. The workflow keeps its reads as
long as the task can continue. On `continue_agent` or `resume_agent`, the agent gets
one message listing the resources that have changed since it read them. The message
advises it to reread them before editing. See
[context freshness](../arko_workflows/INDEX.md#context-freshness).

## Budgets

Track cost across all agents, with optional limits and a warning threshold:

```rust
let workflow = Workflow::builder()
    .budget(10.0)
    .budget_warning(8.0)
    .build()?;

let result = workflow.result();
println!("Total spent: ${:.6}", result.total_cost);
```

Budgets count what the account is billed (`UsageInfo::billed()`). Calls billed to a
subscription, such as ChatGPT OAuth, add zero to the budget. Their per-token
estimate remains in the ledger entry's `UsageInfo`. `agent_budget` sets a
cumulative limit for one agent, and `add_manual_cost` records charges from outside
the model calls.

By default, `BudgetExceededPolicy::Pause` lets each agent over budget finish its
tool calls and holds it before its next model request. It doesn't cancel any agents.
Use `set_budget` or `set_agent_budget` to raise a limit while the workflow runs.

- A run inside another agent's tool call waits for the increase.
- A run started by the host returns `AgentPaused` with cause `BudgetExceeded`. Call
  `resume_agent` after raising the budget, or set `wait_for_budget_raise(true)` to
  make these runs wait too.

If the host can't raise the budget during the run, stop and save a checkpoint when
`budget_blocked()` resolves or a call returns paused. Resume with a higher
`.budget(...)` and use `recover_agent` and `resume_agent` to pick up where the
agents paused. Checkpoints preserve any increase made during the run. On resume the
higher of the saved and builder limits applies.

A plan budget limits subscription usage in percentage points. The workflow tracks
ChatGPT OAuth and Claude Code separately. For each plan it measures the change in
reported usage since the run started for both the five-hour and seven-day windows.
Usage is account-wide, so other activity on the same plan counts too. The workflow
learns how many points a request used only after it completes.

`five_hour` and `seven_day` set limits for both plans. A plan-specific limit
overrides the corresponding default. Exceeding a window's limit holds agents just
like exceeding a dollar budget. Raise the limit with `set_plan_budget`. Checkpoints
preserve usage so a resumed run still counts from its original start. Subscription
calls count as $0 against the dollar budget:

```rust
let workflow = Workflow::builder()
    .budget(35.0)
    .plan_budget(
        PlanBudget::none()
            .five_hour(25.0)
            .chatgpt(PlanLimits::none().seven_day(25.0))
            .claude_code(PlanLimits::none().five_hour(85.0)),
    )
    .build()?;
println!("{:?}", workflow.plan_usage_spent_of(arko_ai::SubscriptionPlan::ClaudeCode));
```

```rust
let workflow = Workflow::builder()
    .budget(10.0)
    .wait_for_budget_raise(true)
    .build()?;
// Later, from another task: the held agents continue.
workflow.set_budget(Some(20.0))?;
```

`budget_exceeded_policy(BudgetExceededPolicy::Cancel)` cancels agents over the
budget instead. `reopen_agent` continues a cancelled run from where it stopped. See
[budget holds](../arko_workflows/INDEX.md#budget-holds) and
[budget and cost accounting](../arko_workflows/INDEX.md#budget-and-cost-accounting).

## Messaging

Agents use `send_message` to reach running or waiting agents, including agents
waiting for approval or a rate limit to reset. The recipient gets the message at its
next turn boundary. By default the tool rejects messages to agents that haven't
started or have finished and returns their status. Use
`MessagingPolicy::keep_messages_for_finished()` to queue messages for a finished
agent's next run, whether a continuation or a new run.

An accepted message stays in the queue until a run that received it finishes
successfully. Otherwise the next run receives it again. Checkpoints preserve message
IDs, sender task IDs, typed attachments, and timestamps. Message IDs are stable
across deliveries.

Agents can check whom they can reach in three places:

- Each new run's initial prompt lists permitted recipients with their roles and
  statuses.
- When a recipient starts or finishes, a running agent gets a "Workflow context
  update" saying whether the recipient still reads messages.
- `list_recipients` returns current statuses.

Recipient information stays out of tool definitions and system prompts. Both remain
fixed during a task. Delegation is separate. For an agent that can delegate through
workflow services, the `run_workflow_agent` tool definition lists the agents it can
run and their roles. The configuration fixes this list.

Use `workflow.agent_status(name)` to get the same status in your code (not started,
running, waiting with the reason, or finished with the outcome). Agents started
together with `run_agents_parallel` see each other as running from the start.

A `MessagingPolicy` sets whom each agent may message. By default every agent may
message every other registered agent. An agent is offered `send_message` and
`list_recipients` only when it has at least one permitted recipient, so a
single-agent workflow has neither tool. A message to anyone else is rejected
without naming other agents. Restrict an agent with `can_message`, or turn
messaging off with `disable_messaging`:

```rust
use arko_workflows::messaging::MessagingPolicy;

let workflow = Workflow::builder()
    // ...
    .agent("lead", lead_config)
    .agent("worker_a", worker_config.clone())
    .agent("worker_b", worker_config)
    // Workers report to the lead, and the lead may message both workers.
    .messaging(
        MessagingPolicy::all()
            .can_message("worker_a", ["lead"])
            .can_message("worker_b", ["lead"]),
    )
    .build()?;
```

Names in the policy are registration names. An unknown one fails the build. The
policy applies to every run of an agent, including runs started through workflow
services. With messaging disabled, or for agents that are not offered the tools,
the names `send_message`, `list_recipients`, and `wait_for_message` are free for
tools of your own. See [messaging](../arko_workflows/INDEX.md#messaging) for the statuses, notices,
and tool results.

### Long-running agents

For long-running agents such as a lead coordinating workers, set
`AgentConfig::handover`. When the agent's context reaches a threshold, it writes a
report and continues from that report in a fresh conversation. The run, agent name,
task ID, and status stay the same, so messages and replies still reach it.

Messages read in the old conversation stay acknowledged. Freshness tracking starts
over. The new conversation includes the task and a current list of permitted
recipients. See
[Conversation handover](../arko_workflows/INDEX.md#conversation-handover).

```rust
let mut lead = lead_config;
lead.handover = Some(arko_agents::HandoverConfig::at_context_fraction(0.4));
```

### Claude Code agents

`Model::claude_code(...)` runs the agent in the user's installed Claude Code CLI
under the user's login. The workflow supports the same messaging, approvals, error
recovery, context freshness, and handovers as for other agents. List Claude Code
tools such as `Read`, `Edit`, and `Bash` in `available_tool_names` to offer them to
the agent. The workflow's approval policy and hooks apply to these tools too. See
[Claude Code agents](../arko_workflows/INDEX.md#claude-code-agents) and
`examples/claude_code_team.rs` for two such agents working together.

### Waiting for a message

In native tool mode an agent must call a tool every turn. Agents that can receive
messages get `wait_for_message` so they can wait for replies. While waiting, the
agent's status is `waiting (awaiting_message)`. The model can use `timeout_seconds`
to shorten the wait but can't extend it past the limit.

The wait ends when a message arrives, an agent it works with starts or finishes, or
time runs out. The tool returns a short result such as
``Message from `lead` waiting.`` or `No messages after 270 s.` The message itself
arrives once on the next turn.

Cancelling the workflow, stopping the agent, or moving the wait to the background
ends the wait immediately. A note or terminal update also ends the wait and arrives
with the result. A freshness notice waits until the next turn boundary without
interrupting the wait.

A long wait consists of several shorter waits. Each wake-up is an inexpensive turn
that keeps the provider's prompt cache warm. A single wait lasts up to about 4.5 minutes
by default. For longer cache lifetimes the default increases:

- About 27 minutes for a 30-minute cache (OpenAI GPT-5.6 and later, and OpenAI over
  ChatGPT OAuth)
- About 54 minutes for Anthropic's 1-hour cache (`anthropic_cache_ttl` set to
  `AnthropicCacheTtl::OneHour`, or `long_prompt_cache`)
- About 10.8 hours for OpenAI's 12-hour cache

You can set a longer wait for all agents or just one:

```rust
use std::time::Duration;

let workflow = Workflow::builder()
    // ...
    .wait_for_message_timeout(Duration::from_secs(10 * 60))
    .agent_wait_for_message_timeout("lead", WaitForMessageTimeout::Auto)
    .build()?;
```

Provider caches often last longer than Arko reports. OpenAI models before GPT-5.6
typically cache prompts for about 30 minutes. A test over ChatGPT OAuth still hit
the cache after 40 minutes. Those lifetimes aren't guaranteed. On a miss the
provider rereads the whole context at full price.

The optional `attachments_json` parameter is a JSON array of typed references.
They are described to the recipient. Files, memory, and transcripts are not loaded
or shared automatically:

```json
[
  {"type":"file","path":"src/lib.rs"},
  {"type":"memory_tier","tier":"architecture"},
  {"type":"transcript","task_id":"550e8400-e29b-41d4-a716-446655440000"},
  {"type":"text","name":"constraint","content":"Keep the API compatible."}
]
```

## Operator notes

Use notes to change instructions in a running or resumed workflow. For example, you
can correct an error, share a workaround, or change priorities. Agents are told that
a note refines the task without changing the rules of their role. Notes leave
`AgentConfig` unchanged so the workflow can still resume saved tasks.

A running agent gets the note at its next turn boundary in a context update labelled
with the source. By default, later runs of the same recipients get the note in their
initial prompt. The prompt includes a limited number of notes, newest first.

A note can interrupt a wait immediately. All of the following receive the same
`ContextSignal`:

- `terminal_control wait`, `wait_for_message`, `wait_for_agents`, and custom async
  tools
- `SubagentHook::prepare_start`, `UserInputHandler::respond`, and
  `ToolApprovalHandler::decide`
- A subagent waiting for its lead to answer `ask_user`

```rust
use arko_workflows::notes::{Note, NoteSource};

// To every agent, standing, so every later run sees it too.
workflow.post_note(Note::new("The helper's RNG bug is fixed, so counts after 14:00 are real."))?;
// To two agents, once, so only the runs that have started get it.
workflow.post_note(Note::new("Re-read the spec. Section 3 changed.").to(["searcher", "lead"]).once())?;
// From an observer agent instead of the operator.
workflow.post_note(Note::new("The last three runs repeated the same search.")
    .source(NoteSource::Agent("observer".into())))?;

// From another task while agents run.
let notes = workflow.notes_handle();
tokio::spawn(async move { notes.post(Note::new("Wrap up by 18:00.")) });
```

Completion verifiers receive notes during reviews only if you name them as
recipients. A verifier doesn't see the target's notes. If a note changes the
completion criteria, address it to the verifier too. Use
`WorkflowBuilder::notes_by_name_only([...])` to require explicit addressing for
other agents that need to work independently. Restrict whom they can hear from too,
since another agent can forward a note in a message.

The workflow logs each note once and saves it in checkpoints. Notes carry over to a
new conversation after a handover. Claude Code agents receive them again after
Claude Code compacts the conversation.

An agent may answer an operator's note in its thinking rather than in the reply the
user sees. Use `WorkflowBuilder::notes_reply_hint(agent, hint)` to remind it to
answer in its reply. The workflow appends your line once after the notes in a
context update if at least one note came from the operator. Prompts, handovers, and
updates with only host or agent notes omit the hint.

To post from another process such as a bot, observer, or `note` subcommand, enable
persistence and `WorkflowBuilder::control_folder()`. Call
`arko_workflows::notes::control::post_note` to append notes to
`<run dir>/control/notes.jsonl` under the folder's own lock. You can post whether
the workflow is running or stopped. Agents pick up the notes at their next turn
boundaries. The `runctl` example works with any workflow:

```bash
cargo run -p arko_workflows --example runctl -- note /path/to/run "d = 4 is settled, so skip it." --to searcher
cargo run -p arko_workflows --example runctl -- status /path/to/run
```

Whoever can write the control folder can post notes, so keep the run directory out of
the agents' reach. See [Operator notes](../arko_workflows/INDEX.md#operator-notes).

## Human input

Register a `UserInputHandler` to route an agent's `ask_user` questions to an
application, chat service, or UI. Without a handler, the run is suspended.
`run_agent` returns `WorkflowError::UserInputRequired { agent, task_id, questions }`
and records an `AgentRunStatus::WaitingForInput` result in
`workflow.result().agent_results`. With persistence configured, the suspended task
is also saved. To resume, pass that result and the answer to
`continue_agent(&waiting_result, answer)`.

Suspension stops the live runtime without marking the task failed or cancelled.
`OnUserInputRequired` fires instead of `OnWorkflowFailed`.

With `AgentToolConfig::async_questions`, an agent can pass `wait: false` to keep
working after it asks a question. See [Questions](arko_agents-guide.md#questions).
Without a handler the agent learns that no one can answer. Otherwise the workflow
calls `asked` in the background. By default `asked` calls `respond`. An answer goes
to the agent's mailbox like a subagent report and wakes a run that ended
(`SubagentEventKind::NewsWaiting`).

If your host collects answers over time, return `Ok(None)` from `asked` and deliver
each answer as a note. Return unanswered questions from
`UserInputHandler::open_questions` so a handover can repeat them. If you display
questions from several runs, use `question_numbers` to assign unique IDs one request
at a time, even for concurrent runs. The runtime calls `questions_recorded` as it
records each request, before a handover can occur.

## Approvals and error recovery

### By default a workflow runs without human input

Two builder settings control how the workflow handles tool approvals and errors.

`approval_policy` applies to calls the agent's configuration doesn't auto-approve
and to paths outside the workspace under `PathSafetyPolicy::RequireApproval`. In
arko_agents, `default_auto_approve_tool_use` is off by default. Tool hooks receive
the reason for approval in `HookContext::approval_reason`.

- **`ApprovalPolicy::ApproveAll` approves every such call by default.** The first
  call per agent logs a warning naming the tool and explaining that later calls will
  be approved without further warnings.
- `RespectAgentConfig` pauses the agent for the caller to decide.
- `Handler` sends each request to your `ToolApprovalHandler` to approve, reject, or
  pause.

`error_recovery_policy` applies after the agent runtime exhausts its own retries and
pauses. The runtime retries failed model requests with backoff and waits for the
provider's delay after a rate limit. It doesn't cut off a request in flight.

**`ErrorRecoveryPolicy::Automatic` recovers by default without an attempt limit.**
The action depends on the error:

- After an outage the workflow waits 30 seconds and resends the request unchanged.
  Repeated failures increase the wait to as much as 15 minutes.
- At a plan usage limit it waits for the reset. If the provider didn't give a reset
  time, the agent pauses for the caller.
- After tool errors the agent continues.
- A content refusal that persists after the agent's refusal fallback fails the run.
- Other errors that retries can't fix leave the agent paused with the error and
  conversation intact. Examples include a lost login, missing permissions, OpenAI's
  `cyber_policy` error, bad settings, an oversized request, and unusable responses.

`Limited { max }` caps automatic recoveries per run call. `ReturnToCaller` returns
at every error-recovery pause. All policies return a `Middleware` pause to the
caller, including an execution-middleware hook error. The workflow never tells the
model a user approved anything.

`AgentPause::ErrorRecovery` gives the model request's `arko_ai::ErrorKind` when it
was classified. Use it instead of matching error text. A lost login affects every
agent on that credential, while a request that is too large affects one run.
A failure at an error-recovery pause also keeps the kind in `AgentResult::failure_kind()`
and the `PostAgentFailure` hook's `error_kind` metadata.

When an agent pauses, the workflow records `AgentRunStatus::Paused` and fires
`OnAgentPaused`. The call returns
`WorkflowError::AgentPaused { agent, task_id, pause }`. Pass your decision to
`resume_agent`:

```rust
use arko_agents::runtime::command::ToolApprovalDecision;
use arko_workflows::prelude::*;

match workflow.run_agent("coder", "Deploy the fix").await {
    Err(WorkflowError::AgentPaused { task_id, pause, .. }) => {
        let paused = workflow.agent_result(task_id).unwrap();
        let resume = match pause {
            AgentPause::ToolApproval { calls } => AgentResume::ToolApprovals(
                calls.iter().map(|call| (call.tool_call_id, ToolApprovalDecision::Approve {
                    custom_tool_output: None,
                    message_to_agent: None,
                })).collect(),
            ),
            AgentPause::ErrorRecovery { .. } => AgentResume::ContinueAfterError { note: None },
        };
        workflow.resume_agent(&paused, resume).await?;
    }
    other => { other?; }
}
```

Checkpoints save paused tasks so you can resume them after a restart. Pauses from an
opt-in agent monitor always return to the caller. This applies to the plan usage
threshold's `Pause` action and the cache monitor's `pause_below`.

A completion verifier or delegated run inside another agent's tool call can pause
for a `Middleware` cause, including an execution-middleware hook error. Other pauses
stop the nested run because its parent needs a result within a bounded time. Under
`RespectAgentConfig` the workflow approves `complete_task` so the parent can get its
result. Other calls that need approval stop the nested run with a reason. For a
verifier this means the review fails. Configure these agents to auto-approve the
other tools they use or use a `Handler`. See
[Approvals and error recovery](../arko_workflows/INDEX.md#approvals-and-error-recovery)
for all causes and options.

## Durable steps

Wrap side effects outside the workflow in a durable step with a stable key, input
hash, version, and operation ID:

```rust
let receipt: Receipt = workflow
    .durable_step(DurableStepSpec::new("pay-bill"), &bill, |step| {
        let bill = &bill;
        async move { provider.pay(bill, step.operation_id()).await }
    })
    .await?;
```

The journal syncs a `Started` record to disk before running the effect and a
`Completed` record after serializing its output. A completed step replays its
output without running again. If the process stops between the two records, the
step is `InDoubt` on replay and is not retried blindly. A `ResolveInDoubt`
implementation can check an idempotency key, provider receipt, database, or other
evidence and report the step as completed, definitely not completed, still in
doubt, or permanently failed. Operator resolutions are appended to the journal
with the actor and reason.

Durable steps make replay safe. They are not an exactly-once guarantee. Automatic
resolution needs an external system that supports idempotency or can be queried
for the outcome. Durable steps require persistence. See
[durable steps](../arko_workflows/INDEX.md#durable-steps).

## Completion verification

Use `target(..)` to name the agents whose `complete_task` calls a verifier reviews.
The build fails if a verifier has no target. A correctness verifier approves,
requests a minor repair, or rejects the work with a major finding. You can set
repair limits. An efficiency verifier only advises. A major rejection counts as a
minor repair request, so efficiency alone can't fail a task.

On a second review the verifier can continue its previous conversation. With context
freshness enabled, it can also get a bounded summary of tracked file and memory
changes since its last verdict. That lets it check a local repair without repeating
the full inspection. If you start a fresh conversation, the verifier receives the
prior verdict and findings unless you set `include_prior_findings(false)`.

The review fails if the verifier encounters an error or still can't produce a usable
verdict after `format_retries`. This doesn't fail the target. The workflow asks the
agent to call `complete_task` again up to `review_retries` times. If the review
still fails, the run call returns `WorkflowError::VerifierFailed`. The task stays
paused without a verdict. Get its result with `Workflow::agent_result(task_id)` and
pass it to `continue_agent`. See
[completion verification](../arko_workflows/INDEX.md#completion-verification).

## Tool-result distillation

A distiller is an optional interceptor that replaces large tool outputs with model
summaries. For each distiller, set the size threshold, model, and reasoning. Name at
least one agent by its registration name and at least one tool. You can include
`read_file`. The build fails if a distiller has no targets. The workflow records
distiller calls and counts them against the budget.

Only a finished summary replaces the output. If the model refuses or hits its output
limit before finishing, the agent gets the raw output. The workflow skips
distillation if the output won't fit the distiller's model. If it won't fit the
agent's model either, the agent's overflow guard shortens it. See
[tool result size](arko_agents-guide.md#tool-result-size).

The workflow never distills `complete_task` or `ask_user` results. For `load_skill`,
the agent must opt in through `SkillsConfig::load_skill_interception`. See
[context management](context-efficiency.md#tool-result-distillation) for an example.

## Workflow services and voting

Use workflow services to let agents run other configured agents with
`run_workflow_agent`. Name callers with `allow_caller` and targets with
`allow_target`. By default no agent gets the tool. `allow_all_callers` and
`allow_all_targets` include every agent except completion verifiers.
`allow_all_targets` also excludes the caller from the targets.

`max_active_calls` limits concurrency to 4 calls by default. Excess calls fail
unless you set `queue_active_calls()` to wait for a slot. `unlimited_active_calls()`
removes the limit. If the caller learns of an unfinished run, it can use
`resume_run` to continue that run instead of starting another. Delegated runs share
the workflow's memory, budget, hooks, verification, and persistence. See
[workflow services](../arko_workflows/INDEX.md#workflow-services-and-custom-tools).

`enable_voting(voters)` offers `cast_vote` only to the listed agents. For each named
ballot you can configure eligibility, quorum, consensus thresholds, weights, and tie
handling. See [structured voting](../arko_workflows/INDEX.md#structured-voting).

## Background subagents

`run_workflow_agent` blocks the caller until the delegated run finishes. Enable
`subagents` to let callers start runs in the background and keep working.
`start_agent` returns a run ID such as `r1` immediately. The caller gets the run's
report at its next turn boundary, just like a note.

```rust
use arko_workflows::services::WorkflowServicesConfig;
use arko_workflows::subagents::{GitWorktreeProvider, SubagentsConfig};

let workflow = Workflow::builder()
    // ...
    .agent("lead", lead_config)
    .agent("worker", worker_config)
    .workflow_services(
        WorkflowServicesConfig::default()
            .allow_caller("lead")
            .allow_target("worker"),
    )
    .subagents(
        SubagentsConfig::default()
            .max_running(4)
            .workspace_provider(Arc::new(GitWorktreeProvider::new("/tmp/worktrees"))),
    )
    .build()?;
```

The lead gets `start_agent`, `message_agent`, `wait_for_agents`, `list_agents`, and
`stop_agent`. A subagent gets `message_agent` and `wait_for_agents` to communicate
with its lead and peers. The lead can name peers explicitly or start runs in the
same `group`. Group membership links the runs regardless of which starts first.

`wait_for_agents` returns the reports and messages themselves. For Claude Code
agents the result stays under about 40,000 bytes. The rest arrives in the next
update. Other incoming context or a host moving the wait to the background ends the
wait as with `wait_for_message`. The result includes what the wait collected so far.

A report, failure, stop, or message reaches a running agent at its next turn
boundary. It ends a wait for that mail, including `terminal_control wait`. A
`wait_for_agents` call restricted to specific `runs` keeps waiting if the mail
concerns other runs. A copy sent to a lead doesn't end a wait. For an idle run
driven by the host, `subscribe_subagents()` sends `NewsWaiting` so the host can
start the next turn.

A message to a finished subagent continues its run in the same conversation. After
an error that needs a fix, a message from the lead resumes the worker's
conversation. If the error persists, the worker pauses again. A content refusal ends
the run. A retired worker or one whose workspace was removed can't resume.

The following settings control how subagents work together:

- `max_running` limits concurrent runs. Additional starts queue unless you remove
  the cap with `unlimited()`.
- `max_depth` controls whether subagents can start subagents of their own. Below
  that depth, every subagent of a caller agent gets the tools to start runs. If
  `SubagentHook::offers_start_tools` returns `false` for a run, the run keeps
  `message_agent` and `wait_for_agents` but can't start runs regardless of the tool
  list the hook sets.
- `max_peer_messages` limits how many messages two peers can exchange between
  messages from their lead.
- `workspace` on `start_agent` sets the working directory like
  `RunOptions::workspace` on `run_agent_with`. With a `WorkspaceProvider` such as
  `GitWorktreeProvider` or your own implementation, `isolated: true` gives a run a
  separate workspace. It keeps that workspace for later messages and restarts.

When a subagent ends or you stop it with `stop_subagent` or the lead's `stop_agent`,
all its running descendants stop too. A subagent that tries to report while its own
subagents are running gets a refusal and instructions to wait for them or stop them
first. After five refusals the workflow accepts the report and stops those
subagents.

The workflow records subagent costs in its ledger. Checkpoints save the runs,
mailboxes, and workspaces. Call `resume_subagents()` to relaunch runs interrupted by
a stop or crash. Mail already in a run's task leaves the mailbox when the run ends.
If saving the task fails and the process exits before a later save, a resume
restores the older task without that mail. The workflow won't deliver the mail
again.

With `WorkflowBuilder::background_jobs(manager)`, the host can use an arko_agents
terminal manager to move any agent's long tool calls to the background as jobs. See
[Moving calls to the background](arko_agents-guide.md#moving-calls-to-the-background).
When a subagent's run ends, its backgrounded calls and monitors stop because no one
would get their notes. Commands it started keep running.

For the lifetime of a workflow with subagents, the manager tracks whether each agent
has running workers. Set `lasts: "while_workers_run"` on `monitor_start` to end a
monitor when the last worker finishes. Workflows sharing a manager report their own
workers separately. See [Monitors](interactive-terminals.md#monitors).

A subagent's `ask_user` sends its lead a message with each question's ID, suggested
answers, and default. The subagent always waits for the lead's reply and uses it as
the answer. See
[background subagents](../arko_workflows/INDEX.md#background-subagents) for the
tools, settings, events, and delivery rules.

## Persistence

Enable persistence to checkpoint the workflow at agent boundaries and save running
agents as they work:

```rust
use arko_workflows::persistence::PersistenceConfig;

let workflow = Workflow::builder()
    .persistence(PersistenceConfig::new("./checkpoints"))
    .build()?;

workflow.checkpoint().await?;
```

The run directory contains checkpoints, task versions, the event log
(`events.jsonl`), the durable-step journal, and images from conversations and notes.
Each image is stored once in `images/<SHA-256>.<type>`. Files that use it refer to
it by name.

Each checkpoint records the workflow and run identity, metadata, memory, pending
messages, cost ledger, and freshness versions. It also includes agent results,
verification and distillation records, operator notes, and any cancellation after a
stop. Each result refers to the task version at the time of the checkpoint.

A task version contains the full conversation in
`agents/<task id>/<content hash>.json`. The workflow writes a new version only when
the task changes. Checkpoints can share the same file, and an older checkpoint still
restores the task as it was then. Checkpoints and task versions use pretty-printed
JSON.

Except for append-only logs and the run identity, the workflow writes each file to a
temporary file, syncs it, and renames it into place. It also syncs the directory on
Unix and retries the rename on Windows while another program holds the file. After a
crash you get either the old or the new content.

The task journal is on by default. Use `task_journal(false)` to turn it off. The
journal saves running tasks in `agents/<task id>/live.json` and the workflow state
in `live-checkpoint.json`. It uses compact JSON unless you set `pretty_json(true)`.

The journal saves at each pause, after each model turn before tool calls run, and
after the results arrive. Both files must be on disk before a call with side effects
starts. Read-only calls needn't wait because recovery runs them again. The live
checkpoint changes only when there's new state to restore.

`latest-checkpoint` identifies the newest checkpoint, live or versioned. All
checkpoints record active runs as `Interrupted`. After a crash or reboot, rebuild
the workflow with `resume_from` and the latest checkpoint. Then continue the
interrupted runs:

```rust
for run in workflow.interrupted_runs() {
    workflow.recover_agent(&run).await?;
}
```

Recovery continues a run from the last save without adding a message. For a tool
call in progress the agent learns that the call may have run and should check its
effects. If the tool declares it safe to repeat the call in `Tool::recovery_mode`,
recovery runs it again instead. Read-only built-ins do this. The workflow charges
usage reported before the crash only once.

`run_workflow_agent` recovers the delegated run along with its caller. If recovery
fails, for example because of a budget limit, the tool result identifies the run.
The caller can use `resume_run` and a message explaining what happened to resume it.
If the caller has ended, `interrupted_runs` also lists the delegated run with
`info().parent` set. The host can use `recover_agent` to recover it.

By default the workflow saves a checkpoint after each finalized agent run and keeps
all checkpoints and task versions. Set `keep_last_checkpoints(n)` to retain only the
newest `n` checkpoints and the task versions they reference. Zero fails the build.

A failed save doesn't fail an agent's run. The workflow logs a warning and retries
the task or checkpoint write at the next checkpoint. Any checkpoint saved in the
meantime refers to the last saved task version and lists the run in
`missing_task_states`. Resuming restores that version and warns that the latest
state is missing.

If a checkpoint contains a resumable task, including an interrupted one, `build`
rejects changes to the agent configuration. The error lists the changed fields
(`agent 'coder' configuration changed since its checkpoint (instructions, tool_config.available_tool_names changed); ...`).
Provider, model ID, generation settings, and other user configuration must remain
compatible. The comparison skips workflow-injected tools, prepared prompt state,
saved model registry details, and `SkillsConfig::embedded`.

Use `keep_saved_configs(agents)` to change the configuration for new runs of those
agents while keeping the configuration in each saved task. All tools offered by a
saved task must still be registered. If the host no longer provides a tool, use
`resume_only_agent_tool` to register a stand-in that reports it's unavailable.
Only saved runs that list the tool get it. New runs and runs continued with a new
configuration don't.

Saved tasks omit `SkillsConfig::embedded`. When you continue, resume, recover, or
keep a run warm with `refresh_prompt_cache`, a task without embedded skills gets the
ones currently registered for its agent. A task in memory keeps any skills it
already has. The following rules apply when restoring skills:

- Configuration changes made by a subagent hook don't affect which embedded skills
  the workflow restores. A subagent uses its own agent's configuration rather than
  its lead's.
- A run reconfigured by the host gets embedded skills only if it has a skills
  configuration.
- A saved `SkillsConfig::only` list still restricts which skills the run can use.
  Restoring embedded skills can't expand that list.
- The run keeps its original system prompt, including auto-loaded skills and the
  list of on-demand skills. `load_skill` returns the current text.

Use `Workflow::set_agent_skills(agent, skills)` to replace an agent's registered
skills while the workflow runs. Pass `None` to remove the configuration. New runs
get the new skills, including new conversations and subagents started later. A
queued subagent keeps the skills it was prepared with. Active runs and runs
continued in memory keep their prompts and skills so their prompt caches stay valid.

A run loaded from a save after `resume_from` gets the new embedded skills as
described above. The workflow doesn't save changes made by `set_agent_skills`. On
resume the builder supplies the registered skills.

The event log records every event, including each streamed text and reasoning
fragment. `event_log(EventLog::LifecycleOnly)` leaves the fragments out (the
finished responses stay in the task files). Events are buffered and written at least
once a second (`event_flush_interval`), and at once for state changes, run ends, and
error reports. A failed event-log write is logged as a warning and retried. It never
stops an agent. `WorkflowBuilder::resume_from(path)` restores this state into a new
workflow. See [persistence](../arko_workflows/INDEX.md#persistence-and-checkpoint-state) for what is
restored and what must be configured again.

When you resume in the checkpoint's run directory, the workflow loads completed
tasks on demand. A long session opens quickly without loading unused conversations
into memory. `AgentResult::info` includes the configuration, first prompt, times,
parent, and usage totals for lists and notices. The first call to
`AgentResult::task()` or a continuation loads the task once. If the task file is
unreadable, that operation returns `WorkflowError::Persistence` rather than failing
the resume.

Loading on demand requires `AgentRunRecord::info` for each task. With an older
checkpoint the workflow loads every task on resume until you save a new checkpoint.
Resuming into another directory also loads every task immediately. The workflow
always loads failed, paused, cancelled, and interrupted runs on resume, as well as
runs completed during wrap-up.

## Custom tools

Register tools for every agent or for one agent:

```rust
use arko_agents::tool::*;
use async_trait::async_trait;

#[derive(Debug)]
struct MyTool;

#[async_trait]
impl Tool for MyTool {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "my_tool".to_string(),
            description: "Does something useful".to_string(),
            output_based_example: None,
            parameters: vec![],
            parallel_safe: false,
            read_only: false,
            tool_type_details: ToolTypeDetails::DeveloperDefined,
            raw_json_schema_override: None,
        }
    }

    async fn execute(
        &self,
        _ctx: &TaskContext<'_>,
        _params: std::collections::HashMap<String, serde_json::Value>,
    ) -> Result<String, ToolError> {
        Ok("result".to_string())
    }
}

let workflow = Workflow::builder()
    .global_tool(Arc::new(MyTool))
    .agent_tool("special-agent", Arc::new(MyTool))
    .build()?;
```

For interactive shell work, register the arko_agents terminal tools with
`WorkflowBuilder::agent_tool`. See [interactive terminals](interactive-terminals.md).

A long-running tool can watch `TaskContext::stop`. When the workflow starts a
graceful stop or the agent is cancelled, the tool can save its state and return
early. Use `arko_agents::StopAwareCommand` for a child process. See
[stopping tool calls](arko_agents-guide.md#stopping-tool-calls).

## Python bindings

The optional `python` feature compiles PyO3 bindings
(`cargo check -p arko_workflows --features python`). The crate isn't packaged as a Python
extension module yet. It builds only a Rust library (no `cdylib` crate type) and has no
`pyproject.toml`, so tools such as `maturin develop` need both added first. With those in
place, a workflow looks like this:

```python
import asyncio
import arko_workflows as aw

async def main():
    builder = aw.PyWorkflowBuilder()
    builder.name("my-workflow")
    builder.workspace("./project")
    builder.agent("planner", "configs/planner.json")
    builder.agent("coder", "configs/coder.json")
    builder.budget(5.0)
    workflow = builder.build()

    plan = await workflow.run_agent("planner", "Create an implementation plan")
    print(f"Plan cost: ${plan.total_cost:.4f}")

    code = await workflow.run_agent("coder", f"Implement:\n{plan.summary}")
    print(f"Total cost: ${plan.total_cost + code.total_cost:.4f}")

asyncio.run(main())
```

The Python builder calls `LLMClient::from_env()` during `build`, so it reads the
same environment variables. The Python API covers a subset of the Rust API. See
[Python bindings](../arko_workflows/INDEX.md#python-bindings).

## Architecture

```text
┌───────────────────────────────────────────────────────┐
│ Application code (Rust binary or Python script)       │
├───────────────────────────────────────────────────────┤
│ arko_workflows                                        │
│   workflow builder and engine · memory store, tools   │
│   freshness tracker · hooks · message bus · budgets   │
│   verification · distillation · persistence           │
│   background subagents and their mailboxes            │
├───────────────────────────────────────────────────────┤
│ arko_agents                                           │
│   AgentRuntime · agent loop (event stream)            │
│   tool registry (built-in and custom tools)           │
├───────────────────────────────────────────────────────┤
│ arko_ai                                               │
│   LLMClient: OpenAI, Anthropic, Google Gemini,        │
│   OpenRouter                                          │
└───────────────────────────────────────────────────────┘
```
