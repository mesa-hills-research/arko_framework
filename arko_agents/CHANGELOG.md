# Changelog

## 0.14.0 (2026-12-18)

- OpenAI requests use the model's route or the client's default at the start of the request.
  Credential refresh, limits, keep-warm pings, and retries use that same route.
- Saved configurations keep their model's route when the registry updates the model.
- The public API now uses arko_ai 0.7.

## 0.13.0 (2026-12-15)

- `read_file` returns audio and video to models that accept them with tools. If it leaves out a
  recording, the result says why.
- Claude Code, Antigravity and fallback models get a notice in place of each recording
  they can't take. The conversation keeps the originals.
- `TaskContext::model` tells tools which model will receive their results.
- The public API now uses arko_ai 0.6.

## 0.12.1 (2026-12-11)

### Models

- Reasoning replays between GPT-6.3 Astra and the GPT-5.6, GPT-6 and GPT-6.2 models, which share
  Codex's compaction family.

### Dependencies

- Takes arko_ai 0.5.1.

## 0.12.0 (2026-12-04)

### Errors

- A provider's content refusal records a refusal, distinct from OpenAI's `cyber_policy` error.
- The error a recovery stops on says what failed first, then whether it was retried: "It wasn't
  retried, since a retry would fail the same way." or "Gave up after 10 attempts.". It read
  "Retrying won't fix this. The request, a credential or the configuration must change." before
  the error. A request that was never sent (`DaybreakUnavailable`) says so in its own words.
- `ArkoAgentsError::LLM` and `ArkoAgentsError::TaskExecution` read as their message, without
  "LLM Error:" or "Task Execution Error:" in front.

### Breaking changes

- arko_agents takes arko_ai 0.5, whose types its public API holds.

## 0.11.0 (2026-12-03)

### Calls made from inside a call

- A call made from inside a call (`NestedCalls`), such as from code, can be `ask_user` or
  `close_questions`. Only `complete_task` and `handover_report` stay out, since they end the
  agent's turn or task. The task numbers a nested ask's questions as it does the model's and
  records them as open, and a nested close settles them and emits `QuestionsClosed`. The host
  answers through `HandoverHook::ask_in_call`, which `takes_questions_in_calls` offers. A call
  that waits gets the answer itself as its result. A host without it refuses a nested ask.
- A nested ask stopped before the host took its questions asks nothing, and closes any it recorded.
- A call from inside a call sees the outer call's context signal, so a wait in it
  (`wait_for_agents`, `terminal_control`'s wait, a question) ends as the outer call would, with the
  tool's own result. It got a signal that never fired.
- `NestedCalls::tool_names` lists the tools a call from inside a call may reach.

### Stops

- Each call has a stop of its own, joined to the task's, which fires when the call reaches its
  time limit or is dropped before its tool returns, as when its task or the call that made it
  stops. Work a tool left on a thread of its own that watches `TaskContext::stop` now ends with
  the call. A call whose tool returned leaves it unfired.

### The command guard

- The home directory, a drive's root, the folders that hold volumes (`/mnt`, `/media`,
  `/Volumes`), a mounted volume, a temporary directory and the folders a host names in
  `CommandGuard::general_folders`, such as Desktop, are general folders, which hold many unrelated
  things. In one that is the working directory, commands may change what's inside its ordinary
  folders, but not the folder itself, anything directly in it, or, in the home directory and on a
  drive, the folders directly in those, since each may be a whole project. Its hidden files and
  folders stay refused (`~/.ssh`, `~/.bashrc`, `~/Library` on macOS and `AppData` on Windows).
  Started in the home directory, the guard used to refuse every delete, move and overwrite below
  it.
- Each refusal says why, and ends with `CommandGuard::outside_hint`, how the user allows it.
- `CommandGuard::check_write` judges a file tool's write as the guard judges a command that writes
  the same path, by its real path with links resolved, and `check_workspace` judges the folder a
  worker would start in as a write inside it. A path the guard can't follow to its end is refused.
- `mv` and cmd's `move` are checked for where they move things as well as what they move, so a move
  can't replace `~/.bashrc` or `/etc/passwd`.
- A pattern counts as naming a hidden entry when it starts with a dot or a value only known when
  the command runs, could match the home directory's folder of settings, or on Windows starts with
  `*` or `?`. At a root a pattern stays protected unless it names only hidden entries.
- Only a plain `mktemp` call names a temporary path. One with another command in it, a line break,
  or a template that climbs out with `..` is only known when it runs, and the rules check the
  commands in it.

### Retries and plan limits

- A failed request's retry reads plainly. Its `ErrorEncountered` says what failed, such as "The
  request failed. {error}", "Rate limited. {error}", "The provider is over capacity. {error}" or
  "The response couldn't be used. {note}" (it was "LLM error (attempt 1/10): {error}" and the
  like), and Claude Code's says "Claude Code's request failed (overloaded, status 529)." without
  "It retries (attempt 1 of 10)". `AgentEvent::RetryScheduled` carries the attempt as before and
  now `max_attempts`, the last one, when recovery counts them, so a host shows "attempt 1 of 10"
  once. The pause after the last attempt says "Gave up after 10 attempts." and one retrying can't
  fix "Retrying won't fix this. The request, a credential or the configuration must change."
- Rate limits without a delay that go on past `LLMRateLimitRetryConfig::max_wait_ms` end recovery
  with `ErrorRecoveryCause::RetriesExhausted`, so a workflow's automatic recovery goes on as after
  an outage. They were handled as a plan usage limit with no reset, which a workflow now returns
  to its caller. `UsageLimit` is for a limit a provider reported, or a rate limit asking for a
  longer wait, with its reset.
- An Antigravity turn that ends at a reached plan quota pauses as a plan limit Claude Code reports
  does, with `AgentEvent::UsageLimitReached` and `ErrorRecoveryCause::UsageLimit`, and the reset agy
  gives or, failing that, the one the plan's usage shows for the model's group, rounded up to the
  second so the turn never waits less than agy says. It was retried in a new session, then paused
  as `RetriesExhausted`, which automatic recovery sent again every 30 seconds to 15 minutes until
  the user stopped it. A quota reached after the turn's first model calls ran was taken for the
  agent's reply.

### Waits, handovers and skills

- `HandoverThreshold::with_each` sets a threshold per run from its configuration and task ID.
  It takes precedence over the shared and configured thresholds and still respects `with_most`.
- `terminal_control wait` without `revision` waits for the job's end or its request for input,
  through any output, and for a monitor's alert, which reaches the agent as context. With
  `revision` it returns at the job's next change, new output included, as before. Agents had to
  call it again at every line a build printed, and at every run of a check monitor, so they waited
  with other tools or with `sleep`.
- The `terminal_control` and `monitor_start` descriptions say how to wait for a job or a monitor,
  and no longer tell agents to wait only when they can't go on.
- `SkillsConfig::embedded_auto_load` names embedded skills that load automatically, as `auto_load:
  true` in their front matter would. A saved configuration keeps it, unlike `embedded`, so a run
  that goes on keeps the choice it started with. A host can choose per model and per run without
  changing the skill's text.

### Breaking changes

- `CommandGuard` has two new public fields, `general_folders` and `outside_hint`, and
  `SkillsConfig` has `embedded_auto_load`, so struct literals break.
- `AgentEvent::RetryScheduled` has a new field, `max_attempts`, so a pattern that names every
  field needs it.

## 0.10.0 (2026-11-25)

### Workspace paths

- The workspace check resolves symbolic links before it decides. Before, it compared the path's
  text only, so a link could take a read or write outside the workspace. The working directory
  and the path are compared in canonical form, so a link to the working directory, its canonical
  form and the spelling it was given in all get the same answer. For a path that doesn't exist
  yet, its deepest existing parent is resolved.
- A path that enters the workspace and leaves it through a link, such as `link/x` or `link/../x`
  where `link` points outside, is refused under every path policy, however it's spelled. So is a
  path through a link whose target doesn't exist, also when it ends in a separator (`link/`).
- The check judges each way a tool may read the path, trimmed or not, with `..` resolved by name
  from the working directory as given or from its canonical form, or by the operating system. A
  path that some readings find inside and others outside is refused. A path from `~` still counts
  as outside, and is refused when a link named `~` in the workspace leads outside.
- On Windows junctions are followed as links are. A `\\?\` path holding `/` and a name with `:`
  (a stream of a file) are refused, since tools read them differently.
- The check judges a path when the call is admitted, so a link created or changed before the tool
  opens the path isn't seen. It covers `is_path` parameters and the path inputs of Claude Code's
  file and search tools. Parameters not marked `is_path`, paths inside other arguments, a shell's
  working directory and what a program does with its paths are outside it.

### apply_diff

- `apply_diff` applies every block of a call or none. A block not found, found more than once
  or overlapping another, and a diff that doesn't parse, leave the file byte for byte as it was.
  The error names each failing block and why, with `edit_file`'s hints and the first line that
  differs. Before, it wrote the blocks that matched and left the file half changed.
- A block's search lines match whole lines exactly, anywhere in the file, as it was before the
  call. The fuzzy search near `:start_line:`, the stripping of copied line numbers and the
  re-indenting of replacement lines are gone. Blocks need no `:start_line:` and `-------` lines,
  and blocks that still have them parse.
- `replace_all` replaces every occurrence of each block's search lines.
- The edited text goes to a new file that takes the old one's place in one step, so an error or a
  crash leaves the old file whole. The new file has the old one's owner, group, permissions, ACL
  and other properties before any content is written. A symbolic link is followed and stays a
  link. A byte-order mark, CRLF line breaks and a missing last line break are kept.
- Its result shows each block's new lines, as `edit_file`'s does, and carries a
  `ToolReceipt::Edit` covering every block.
- Its description is a few sentences and one example.
- `write_file`'s description points to `apply_diff` when the agent is offered it
  (`write_file::APPLY_DIFF_HINT`).

### edit_file

- `edit_file` takes `edits`, a list of `{old_string, new_string, replace_all}`, and applies them
  in order, each to the text the ones before it left. Every edit applies or none does, and an
  error names the edit that failed ("Edit 2 failed"). One result and one `ToolReceipt::Edit`
  cover the call. An edit that changes nothing is skipped and counted in the result, unless every
  edit is one. `old_string` and `new_string` alone still make one edit, and a call that gives both
  forms is refused.
- Its description is shorter.

### Antigravity

- An agent on an arko_ai `Provider::Antigravity` model runs in the installed Antigravity CLI, in
  a private profile that gives it the agent's system prompt and tools. `AgentConfig::antigravity`
  (`AntigravitySettings`) sets the CLI's path, the host's helper command for the MCP relay and
  hooks, a profile root, extra environment variables and the thought level.
  `AgentConfig::runs_in_antigravity` and `runs_in_cli` say where an agent runs. The CLI calls the
  agent's tools through the relay, and each call gets the admission, approvals and events a
  Claude Code call gets. A call's result is recorded also when the CLI cancels its reply.
- With a profile root, a task keeps its profile, and its next run resumes the CLI's session
  (`Task::antigravity_session`, `AntigravitySession`), also in another process. A run starts a new
  session from the task's conversation when there is no root, when the system prompt changed,
  after a handover, a cut back, a branch or an interrupted turn, and when the CLI can't read the
  saved session. That start leaves out earlier images and shortens long tool outputs. A note is
  saved with the task before it's sent, so a turn interrupted after it keeps the note.
- A turn's usage holds the conversation's context size as the CLI reports it
  (`UsageInfo::context_tokens`), apart from its input, which adds up the turn's requests. The
  task's context size, the handover threshold and the latest request's input follow the context
  size (`UsageInfo::context_size`). Older saved usage without one uses the input.
- Prompt cache refresh isn't supported for these agents.

### Claude Code

- A cancel sent while a Claude Code run suspends cancels it, and a note sent then is kept. The run
  stopped reading commands once it began to suspend.

### Tools reached only from inside a call

- `AgentToolConfig::nested_only_tool_names` lists tools an agent reaches only through
  `NestedCalls`, such as code that calls them. They aren't offered to the model, in either
  runtime, and a direct call of one is answered as unavailable. The nested calls' gate allows
  them, and they are reset and bound with the task as offered tools are. `runnable_tool_names`
  gives both kinds, and `is_nested_only` tells them apart. `AgentConfig::validate` refuses a
  name listed in `available_tool_names` too, one of `NEVER_NESTED`, and any for a chat.
- `Tool::offered_definition(tool_config)` gives the definition an agent with that configuration
  is offered, by default `definition()`, so a tool that calls nested-only tools can describe
  them. `AgentToolConfig::offered_tool_definition` shows another tool's definition as such an
  agent would see it, with the built-in tools' changes.
- The gate's refusal of a call that would wait for approval tells the agent to call the tool
  directly only when it can.
- `write_file`'s hint names `apply_diff` or `edit_file` also when the agent reaches that tool
  only from inside a call.

### Waits end for notes

- A call's `context_arrived` also fires while the task's turn context source holds context for
  its next update that should end a wait, such as a workflow's note. Before,
  `terminal_control wait` ran its whole time while such a note waited.
- `TurnContextSource` gains `has_waking_update` and `update_changed`, both defaulted, and
  `ContextSignal` gains `with_updates` and `without_updates`.
- The signal holds the source weakly, so a call moved to the background doesn't keep the
  terminal manager alive through it.
- `AgentRuntime::with_context_source` shares a `ContextSource` with the task the runtime runs, so
  the host's own waits, such as a question or an approval, see what arrives for the task as its
  tool calls do (`ContextSource::call_signal`, now public).
- `TurnContextSource::has_waking_note`, defaulted, says a note for the task waits in the next
  update, which `ContextSignal::note_waits` reports.

### Terminal jobs

- `terminal_control wait` without `wait_ms` lasts up to the longest wait the prompt cache allows,
  or 30 seconds when the call has none. It lasted 1 second. Its description is shorter.
- A job's output that matches a prompt rule no longer changes its `revision`, so `terminal_input`
  with the revision the agent just read isn't refused as stale.
- On Linux a job's processes start with `oom_score_adj` 500 (`TerminalConfig::oom_score_adj`), so
  the kernel's out-of-memory killer ends a runaway command before the host.
- `TerminalConfig::memory_max_bytes` caps a job's memory, with no cap by default. On Linux the
  job runs in a `systemd-run --user --scope` with `MemoryMax` and no swap where user scopes work,
  and uncapped where they don't. On Windows its Job Object takes the limit, and on macOS there is
  none. `with_oom_score_adj` and `with_memory_max_bytes` set them.
- `kill_terminal_jobs()` kills the process group of every terminal job and monitor running in the
  process, for a host about to exit without running destructors. On Windows each job's Job Object
  already ends its processes, so it does nothing.

### Monitors

- `MonitorLifetime::Session` lasts the whole session, until it's stopped, its first alert with
  `once`, its command's exit or the manager's shutdown, with no expiry and no rearm warning.
  `monitor_start` offers it as `lasts: "session"` also where the agent has no workers.
- `MonitorLifetime::Standing` pauses while none of its owner's workers runs and resumes when one
  starts, with no expiry. A check runs once at the start for its baseline and keeps it across
  pauses. A line monitor stops its command while paused and starts it again with the next worker.
- `MonitorInfo::paused` and `monitor_control list` say a standing monitor is paused.
  `monitor_control rearm` says a session or standing monitor needs none.
- `monitor_start`'s and `monitor_control`'s descriptions are shorter.

### Tool parameters

- `ToolParameterDefinition::enum_values` limits a string parameter to a set of values
  (`with_enum`). The JSON schema lists them as `enum`, and `ToolDefinition::validate_params`
  refuses any other value and names the allowed ones. The closed sets of `terminal_control`,
  `monitor_start` and `monitor_control` have them.

### Command guard

- The guard reads an assignment after a shell keyword (`do`, `then`, `else`, `{` and the others)
  as it reads one at the start of a command, and keeps the known start of a value with a variable
  in it. In `for id in 1 2 3; do d="target/$id"; echo hi > "$d/out.json"; done` the write is now
  judged inside the working directory, where it counted as outside. With `d="/etc/$id"` it's
  refused as before.

### ask_user

- Its description says to repeat an unanswered question in the same words. It said to ask the
  question again, which read as a new `ask_user` call while the question was still open.
- Its descriptions are shorter, and its JSON schema's `questions` no longer repeats the fields of
  its items.

### Breaking changes

- An `apply_diff` call with a block that fails is an error and writes nothing.
- `apply_diff` refuses a file, and leaves it as it was, when the new file can't keep one of its
  properties or the file has one not known to be kept. Among them are a second hard link, the
  setuid or setgid bit, an owner other than the process's user, an ACL on macOS, and encryption,
  compression or named streams on Windows. On Unix systems other than Linux and macOS it refuses
  every file. The error says why and points to `write_file` or the shell. `edit_file` still
  writes these files in place.
- `apply_diff` refuses an empty file (`write_file` gives it content) and a file with a NUL byte.
  It refuses a pipe or a device without reading it.
- A line of the file that is itself a marker is written with a backslash before it
  (`\=======`). The `AD_ESC::` prefix is gone.
- `AgentToolConfig` has a new public field, `nested_only_tool_names`.
- `ToolParameterDefinition` has a new public field, `enum_values`, `TerminalConfig` has
  `oom_score_adj` and `memory_max_bytes`, `AgentConfig` has `antigravity`, and `Task` has
  `antigravity_session`, so struct literals break.
- On Linux every terminal job starts with `oom_score_adj` 500 unless the host sets
  `TerminalConfig::oom_score_adj` to `None`.
- `ToolError::ExecutionFailed` and `ToolError::Refused` read as their message alone. The loop
  already says the tool failed, so a failed call read "Tool 'read_file' execution failed:
  Execution failed: …" to the model, in the events and in saved conversations. It now reads
  "Tool 'read_file' execution failed: …".

### Dependencies

- Takes arko_ai 0.4, whose types its public API holds.

## 0.9.1 (2026-11-18)

### Waits inside the prompt cache

- `terminal_control wait` lasts `wait_ms` (1 second without it), up to the longest wait that ends
  before the agent's prompt cache lapses, counted from the request that made the call. It used to
  end after 30 seconds whatever `wait_ms` said. A longer request is cut to that, and a wait that
  then runs out has a `note` that says so, with the time the cache lapses when its lifetime is
  known. New output, the job's end or an input request, context that reaches the agent and a stop
  end a wait sooner.
- `TaskContext::prompt_cache` is the call's `PromptCacheWindow`, the task's cache lifetime and the
  anchor of the request that made the call, a moment no later than its use of the cache, on the
  monotonic clock. `PromptCacheWindow::deadline` is the same for every wait of a request, and
  `cap` shortens a wait to it. A known lifetime with no anchor, as for a task loaded from a save,
  leaves no wait. An unknown lifetime, or caching off, gives 4 min 30 s from the start of the
  wait.
- The window uses the conversation's switch for caching, so a conversation with caching off gets
  the fixed ceiling and not an hour. A call that follows a request to the refusal fallback's model
  gets that model's lifetime.
- In Claude Code the lifetime is the one the run asked the CLI for (`promptCacheTtl`), else the
  one the cache writes show, else 5 minutes. The anchor is the latest hand-off to the CLI that must
  come before its next main request, which is the turn's input or the hook, permission request or
  result of a call the main conversation announced. A slow or unstreamed reply no longer makes a
  request look newer than it is.
- `LatestRequest::sent_at` is that anchor, and the new `LatestRequest::sent_instant` is the same
  moment on the monotonic clock, set with `with_sent_instant`. It isn't saved.
- `TerminalManager::wait` no longer cuts its duration to 30 seconds, so the caller sets the bound.
  It returns when the job's revision or state changes or the duration ends, and an update that
  changes neither, such as part of an input declaration, doesn't end it.

### Dependencies

- Takes arko_ai 0.3.1.

## 0.9.0 (2026-11-18)

### Nested calls

- A tool can call the agent's other tools from inside its own call, through `TaskContext::nested`,
  in the native loop and in the Claude Code runtime. A call made through `NestedCalls` gets the
  checks a call of the model's gets. The task's configuration must offer the tool, its paths pass
  the path policy, and the execution middleware sees it before and after. A call that would wait
  for approval is refused at once, and `complete_task`, `ask_user`, `close_questions`,
  `handover_report` and the calling tool can't be called this way.
- Nested calls run one at a time, in the order made, under their tool's time limit and the outer
  call's stop signal. A stop or pause the middleware decides at a nested call is the outer call's.
- Each nested call emits `AgentEvent::NestedToolCallStarted` and `NestedToolCallFinished`, which
  name the outer call. The start holds the arguments cut at 4 KB each (names at 256 bytes, at most
  16 KB in all) with their whole size as JSON, and the end holds at most 4 KB of the result. Every
  start has its end, also when the call is stopped while the event channel is full.
- `NestedCalls::records` lists the calls whose tools started, each as far as it got, so a caller
  that was stopped or timed out can say what its calls may have changed.
- A check inside a tool that refuses a call, such as the command guard, can return
  `ToolError::Refused`. It reads as `ExecutionFailed` does.
- `AgentToolConfig::auto_approves` and `path_safety_policy` answer for a tool name, as the loop
  does.

### Models

- Reasoning replays between GPT-6.2 and the GPT-5.6 and GPT-6 models, which share Codex's
  compaction family.

### Breaking changes

- arko_agents takes arko_ai 0.3, whose types its public API holds.
- `AgentEvent` has the variants `NestedToolCallStarted` and `NestedToolCallFinished`, and
  `ToolError` has `Refused`, so an exhaustive `match` on either needs arms for them.
