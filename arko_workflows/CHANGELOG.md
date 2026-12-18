# Changelog

## 0.15.0 (2026-12-18)

- Distillers set output limits according to the OpenAI route of their own model, even when
  the client defaults to the other route.
- The public API now uses arko_ai 0.7 and arko_agents 0.14.

## 0.14.0 (2026-12-15)

- Saved tasks and notes keep audio and video files alongside images. If a recording is
  missing when a session resumes, a notice takes its place.

### Breaking changes

- Matches on `NoteImage` must handle `NoteImage::Recording`.
- The public API now uses arko_ai 0.6 and arko_agents 0.13.

## 0.13.0 (2026-12-04)

### Errors

- A run pauses with its error and conversation intact when retries won't help, such as after an
  expired login. A lead's message resumes a worker where it stopped. Content refusals still end
  the run with the refusal's reason.
- `WorkflowError::Agent` and `WorkflowError::Llm` read as the error they hold, without "Agent
  error:" or "LLM error:" in front.

### Breaking changes

- arko_workflows takes arko_ai 0.5 and arko_agents 0.12, whose types its public API holds.

## 0.12.0 (2026-12-03)

### A usage limit with no known reset returns to the caller

- Under `ErrorRecoveryPolicy::Automatic` and `Limited`, a pause at a plan usage limit whose
  provider didn't say when it resets (`ErrorRecoveryCause::UsageLimit { resets_at_unix_ms: None }`)
  pauses the agent for the caller, and the run call returns `AgentPaused`. It was sent again after
  a wait growing from 30 seconds to 15 minutes, which only hit the limit again, without end. A
  subagent fails, and a message continues it. A usage limit with a known reset still waits for it.
- `continue_agent` and `continue_agent_with` continue a run paused at any error-recovery decision
  (`AgentPause::ErrorRecovery`) with the prompt as its next message, in the same conversation, as
  a message to a paused subagent does. Only a completion a verifier couldn't review continued this
  way, and other paused runs were refused, so a host could only start a new conversation.

### Questions from inside a call

- A run's host takes questions its agent asks from inside a call, such as code that calls
  `ask_user`. A subagent whose questions go to its lead asks the lead, and any other run asks the
  user input handler through `UserInputHandler::respond_in_call`, whose answer is the call's
  result. Its default answers with `respond`. A call that doesn't wait leaves its questions with
  the handler as `ask_user` with `wait: false` does, and a stop of the workflow ends a wait.

### The wait tools say how long a wait lasts

- `wait_for_agents` says it ends when other context, such as a note, arrives, and that with
  nothing to report it returns shortly before the agent's prompt cache lapses, so the agent calls
  it again. It no longer says to use it only when the agent can't go on, which led agents to end
  their turn or poll with `sleep` while their workers ran and let the cache lapse.
- `timeout_seconds` on `wait_for_agents` and `wait_for_message` reads as a shorter limit for when
  the agent must act sooner. Agents had set short limits that ended most "Nothing new" waits.
- A worker's footer asks it to put long detail in a file inside its working directory. Workers
  wrote these reports beside it, where the host's guard on writes may refuse them.

### Breaking changes

- arko_workflows takes arko_agents 0.11, whose types its public API holds.

## 0.11.0 (2026-11-25)

### Waits end for notes and mail

- A note posted for a running agent, and mail that wakes it (a worker's report, a message from
  its lead), end the agent's running waits (`terminal_control wait`, `wait_for_message`), in the
  native loop and in Claude Code. Before, they waited for the next turn boundary, up to 270 s.
- `wait_for_agents` with `runs` still ignores mail from other runs.
- Every other wait of the run ends the same way. `UserInputRequest::context_arrived` and
  `ToolApprovalRequest::context_arrived` fire when context arrives while the handler waits, or at
  once for context that came before, so the handler can return and let the agent read it. A
  subagent's question to its lead ends its wait too, and the subagent reads what arrived.

### Starting subagents

- `SubagentHook::prepare_start`, async, is called for a live `start_agent` call with a `StartCall`
  (the call's IDs, its stop signal and its context signal), so a host can wait for the user's
  approval and stop waiting on a stop or a note. `StartOutcome::NotStarted(text)` gives the text as
  the call's result without starting the run or failing the call. The default calls `prepare`,
  which a resume and a handover still call. `start_agent` no longer ends at the host's tool
  timeout, since its hook may wait for a person.
- `start_agent` takes `workspace` together with `isolated: true`, and makes the isolated
  workspace from the given one after its checks. Both together were refused.
- `SubagentsConfig::message_parameters` (`message_parameter`) adds the host's own parameters to
  `message_agent`, as `start_parameters` does for `start_agent`.

### Terminal jobs

- On the third signal `stop_on_signals` also kills the process groups of the terminal jobs still
  running (`arko_agents::kill_terminal_jobs`), which outlived the exit before.

### Antigravity

- A `PlanBudget`'s limits leave out the Antigravity plan, whose model groups have windows of their
  own.

### Workspaces through links

- `start_agent`'s `workspace` is judged as arko_agents' workspace check judges a path, with
  symbolic links resolved. Before, it was compared by name only, so a link inside the caller's
  directory could start a run outside it with `workspaces_anywhere` off. Such a workspace is now
  refused with the reason.

### Tools reached only from inside a call

- An agent tool listed in the agent's `nested_only_tool_names` isn't offered to its runs. A saved
  run needs its nested-only tools registered to resume, as it does its offered ones, and the
  freshness configuration and distillers may name them.

### Breaking changes

- arko_workflows takes arko_agents 0.10, whose types its public API holds. Its agents get
  arko_agents 0.10's `apply_diff`, which applies every block of a call or none.
- `UserInputRequest` and `ToolApprovalRequest` have a new public field, `context_arrived`, and
  `SubagentsConfig` has `message_parameters`, so struct literals break.

### Dependencies

- Takes arko_ai 0.4, whose types its public API holds.

## 0.10.1 (2026-11-18)

### Waits inside the prompt cache

- `wait_for_message` and `wait_for_agents` take their deadline from the call's
  `TaskContext::prompt_cache`, as `terminal_control wait` does, so every wait of a request ends at
  the same moment. `wait_for_message` no longer dates the agent's requests itself.
- With a known cache lifetime a `WaitForMessageTimeout::Fixed` limit only shortens the wait, so no
  limit runs past the cache. An exhausted cache leaves no wait, with no one-second minimum, and a
  message still being forwarded at the deadline no longer extends it.
- `WaitForMessageTimeout::resolve` gives `Auto` a known lifetime's `longest_wait`, at most 24 hours,
  with no minimum.

### Dependencies

- Takes arko_ai 0.3.1 and arko_agents 0.9.1.

## 0.10.0 (2026-11-18)

### Breaking changes

- arko_workflows takes arko_ai 0.3 and arko_agents 0.9, whose types its public API holds.
