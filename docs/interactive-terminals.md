# Interactive terminals

`arko_agents::terminal` provides opt-in terminal tools for Linux, macOS, and
Windows 10 1809 / Windows Server 2019 or later. Commands start in the background
and the tool call returns immediately. A job can accept input while it runs. The
host sends input requests and completion notices to the owning agent through the
runtime's context channel. A [monitor](#monitors) can alert the agent to
matching output or changes in a periodic check.

## Registering the tools

Share one `TerminalManager` across the terminal and monitor tools. The manager's
directory must belong to this host, because the manager takes an exclusive lock on
it and keeps each job's artifacts in a per-job subdirectory.

```rust,ignore
use arko_agents::terminal::{TerminalConfig, TerminalManager, TerminalTool};
use arko_agents::ToolRegistry;

let manager = TerminalManager::new(TerminalConfig::new(workspace.join(".terminal-jobs")))?;
let mut registry = ToolRegistry::new();
manager.register_tools(&mut registry);
// For a plain AgentRuntime, add TerminalTool::NAMES (and MonitorTool::NAMES for
// monitors) to the agent's available tools.
```

With `arko_workflows`, add the tools to the selected agent:

```rust,ignore
for tool in TerminalTool::all(manager.clone()) {
    builder = builder.agent_tool("builder", std::sync::Arc::new(tool));
}
```

`AgentRuntime::run_task` binds the tools the agent is offered to the task's
context channel through `Tool::bind_runtime`. Custom hosts call
`manager.bind_runtime(task_id, sender.downgrade())` themselves. Jobs belong to
the task that started them. Another task cannot inspect, answer, or cancel them
through these tools. Terminal tools follow the usual approval and middleware
rules but bypass result distillers so the agent gets the original output.

The host's general tool time limit doesn't apply. Each background job has its
own deadline, and a wait ends before the agent's prompt cache expires. You can
still set a time limit per tool.

| Tool | Behavior |
| --- | --- |
| `terminal_start` | Run `command` in the task's working directory and return a job ID immediately. `terminal` selects PTY or pipes. `detect_prompts` toggles inferred input notices. `timeout_ms` sets an execution deadline. |
| `terminal_status` | Read the job state and a bounded output window, optionally starting at `after_output`. |
| `terminal_input` | Deliver `text`, citing the latest `revision`. For an ordinary line prompt send `\n` on Unix and in pipe mode, or `\r` in a Windows PTY. For a raw key send the key alone. A program request receives a JSON reply carrying its request ID. |
| `terminal_control` | `list`, `wait`, `cancel`, or `forget`. A wait ends when the job finishes or requests input. New context (a monitor alert or message) or a stop ends the wait early. Pass the last `revision` to wake on new output too. Without `wait_ms`, the time limit below applies. Ending a wait doesn't stop the job. `forget` removes a finished job from the catalog but keeps its artifacts. |

Integer parameters are passed as strings in both native and text-based tool
calling, for example `{"job_id":"…","revision":"3","text":"Y\n"}`.

`PromptCacheLifetime::longest_wait` reserves 10% of the cache lifetime or 30
seconds, whichever is longer. A 5-minute cache allows a wait of up to 4 min 30
s. A 30-minute cache allows 27 min. The clock starts at the model request, so
time spent generating the response counts against the wait. All waits in that
request share a deadline, including `wait_for_message` and `wait_for_agents`.

`TaskContext::prompt_cache` holds the lifetime and a timestamp at or before the
request used the cache. Both the timestamp and the wait timer use the same
monotonic clock, so wall clock changes can't extend the wait. If the lifetime is
known but the timestamp is missing (for example, after loading a saved task),
the wait returns immediately.

For Claude Code, Arko uses the requested `promptCacheTtl`, then the lifetime
indicated by cache writes, then 5 minutes if neither is available. The timestamp
is the last time before observing the response that Arko gave the CLI input for
its next request. This could be the turn input, a hook, or the result of a call
from the main conversation.

If the lifetime is unknown or caching is off, the limit is 4 min 30 s from the
start of the wait. The runtime shortens longer waits to the limit. If a
shortened wait times out, the result includes a `note` explaining the limit and
giving the cache expiry time if known. An update that leaves the job unchanged
neither ends the wait nor counts as a timeout.

```text
"note": "The wait ended after 4 min 30 s, not the 25 min you asked for, because your prompt cache lapses at 14:35:12 UTC. Call terminal_control wait again to keep waiting."
```

Each update reaches the owner once. If the owner has no bound runtime, the
update waits for the next binding, usually on the next turn. Updates sent during
the final request of a turn wait in `Task::pending_context_injections` for the
next turn.

## Held jobs

A host can start a foreground command and hand it over to the agent while it
runs. For example, a shell tool can start a job with `StartOptions { held: true,
.. }`. The host can read it with `status` and `wait`, but the job sends no
updates and doesn't appear in `terminal_control list`. Use
`StartOptions::shell_args` to pass arguments before the command for a single
job, for example to select non-interactive mode.

`TerminalManager::release(owner, job_id)` moves a held job to the background.
The job appears in the list and the owner starts receiving updates, including
any pending event. If the job has already finished, the host has its result. The
job stays held and `release` returns `TerminalError::Finished`.

`TerminalManager::subscribe_finished()` reports the owner, ID, and state of each
finished background job so the host can start a turn for an idle owner.

Before exiting, use `TerminalManager::background_jobs()` to show the user which
jobs will stop. It lists running background jobs for all owners with their
commands and start times. Hosts that wrap commands can set `StartOptions::label`
to change the command shown.

Pass the jobs the user agreed to stop to `TerminalManager::close(known)`. If any
running background job is missing from `known`, the manager stays open and
returns the running jobs. Otherwise it closes and refuses new jobs and calls to
`release`. The manager checks and closes under the same lock. A concurrent move
to the background either appears in the list or fails, so `shutdown` can't stop
a background job the user hasn't seen.

`TerminalManager::jobs()` returns the same jobs as `JobInfo` records. Each
includes a kind (`JobKind::Command`, `JobKind::Call { tool_name }`, or
`JobKind::Monitor`) and the `tool_call_id` of the call that started the command
or moved to the background.

Use `has_news(owner)` to check for updates or monitor notices queued while no
runtime was bound. This includes updates that can wait for the next turn.
`has_alerts(owner)` counts only events that should wake an idle agent:

- Job updates unless the user stopped the job or the owner's run ended.
- Monitor alerts.
- Monitor warnings while the user is active.
- A monitor command exiting on its own.

`stop_for_user(owner, job_id)` stops a job for the host's user. Its update says
the user stopped it (`error` is `stopped by the user`), and `subscribe_finished`
doesn't report it, so it waits for the owner's next turn instead of waking an
idle agent. `cancel` is the owner's own stop.

## Moved tool calls

To register a foreground call that can move to the background, use
`hold_call(owner, tool_call_id, tool_name, label)`. A runtime configured with
`AgentRuntime::with_background_jobs` does this after execution middleware allows
a call if `Tool::background_mode` isn't `Never`.

- `foreground_calls()` lists eligible calls, oldest first. Use
  `watch_foreground_calls()` to update the list as it changes.
- `move_to_background(owner, Some(tool_call_id))` moves one call. Pass `None` to
  move all eligible calls for that owner. The method returns the number moved. A
  manager closed for host exit moves none.
- The `HeldCall` guard reports the move through `is_moved`, `moved().await`, or
  `signal()`. Dropping the guard removes the call from the list.
- `set_background_after(Some(after))` moves `Detach` calls automatically after
  the specified duration. Read the setting with `background_after()`. The
  default is `None` (no automatic move).

`adopt_call(owner, tool_call_id, tool_name, label, stop, call)` runs the rest of
the call as a background job. The future returns `CallOutput { text, is_error,
images }` (see `CallOutput::text`, `CallOutput::error`, `with_images`). Runtimes
use `adopt_call` for moved `Detach` calls and return the job ID to the agent.

The job appears in the background list. Use `terminal_status` or
`terminal_control wait` to read it. Calls take no input, so `terminal_input`
fails. On completion the owner gets a note instead of a terminal update:

```text
Job 4d2c1a9b-… ended. It ran your index_create call, which moved to the background 4 min ago. Its result follows.

Indexed 1,204 files in 3 indexes.
```

For errors, the note says `ended with an error` and `The error follows.` For
results over `CALL_NOTE_CHARS` (30,000 characters), the note shows the beginning
and end and reports how much was omitted. The full result stays in `output.log`.
The manager saves returned images in the job directory as `image-1.png` and so
on. The note gives their locations. The final job state is `succeeded` unless
the call returned an error or panicked (`failed`).

`terminal_control cancel`, `stop_for_user`, and `shutdown` trigger `stop`. The
runtime passes this signal to the call as `TaskContext::stop`. The call has 3
seconds to return before the manager drops its future. The job ends as
`cancelled`. The note identifies who stopped it and includes any result returned
during shutdown.

When an agent run ends, use `stop_owner_watchers(owner)` to stop moved calls
because no one will receive their notes. The owner's commands keep running. A
workflow configured with `WorkflowBuilder::background_jobs` does this for its
subagents. Neither this stop nor `stop_for_user` triggers `subscribe_finished`.

The saved job records the tool and call. A call still running at restart is
marked interrupted and isn't rerun. Use `interrupted_at_open()` to notify owners
about jobs running in the background when the previous process stopped. This
also lists jobs stopped by `shutdown` or by dropping the manager. Each job
appears on one open only. Held jobs are excluded.

## Monitors

A monitor watches a command and alerts its agent so the agent doesn't have to
poll. It appears in the manager's job list as `JobKind::Monitor(MonitorInfo {
trigger, expires_at, alerts, once, lifetime, paused })`. Use `terminal_status`
to read its output.

`MonitorOptions::lines(pattern)` runs the command in a PTY until the command
exits or the monitor ends. Each line that matches the regular expression
triggers an alert. With `None`, every line matches.

- Both `\n` and `\r` end a line, so each progress bar update counts separately.
  After 2 seconds of silence, a partial line counts too.
- The monitor strips escape sequences and truncates lines at 500 bytes for
  matching. Compiled patterns have a size limit. The `regex` crate matches in
  linear time.

`MonitorOptions::check(every_seconds, when)` runs a check every 10 to 600
seconds with pipes and closed input. Checks never overlap. At the next interval
or after 60 seconds, whichever comes first, the monitor stops the check and its
child processes. A timeout counts as a failure. Each run logs a line like
`[10:44:30 UTC] exit 0, 0.1 s` followed by the command output.

`CheckChange` selects which changes trigger an alert. Unchanged results don't
trigger alerts.

| Value | Alert when |
| --- | --- |
| `Success` | The check starts succeeding. |
| `Failure` | The check starts failing. |
| `Change` | Either transition occurs. |
| `Output` | The first 4 KB of output change. |

`start_monitor(context, command, options)` starts a monitor for the context's
task after the command guard checks the command. Use `with_label` to show a
label instead of the command in lists. `with_expiry` sets the duration of a
timed monitor. The default and maximum are both 30 minutes.

Use `once()` for a single event like a CI run finishing, a file appearing, or a
server responding. The first alert stops the command or checks and ends the job
as `succeeded`. If a `Success` or `Failure` check already meets the condition on
the first run, the monitor ends immediately. The start result reports this
unless the first check finished after the initial wait. In that case the result
arrives as an alert.

Use `with_lifetime` to change how long the monitor runs:

- `MonitorLifetime::WhileWorkersRun` suits a single batch of workers, for
  example to watch development server errors. The monitor expires normally if no
  workers are running. A worker that starts before expiry can keep it running
  without warning past that time. After expiry, the last worker to finish ends
  the job as `timed_out` with the error `ended after its agent's workers
  finished`.
- `MonitorLifetime::Standing` lasts the session without expiry or rearm
  warnings. It pauses when the owner has no running workers
  (`MonitorInfo::paused` is `true`) and resumes when a worker starts. Use it for
  inexpensive checks like free disk space or memory during builds. A standing
  check establishes a baseline at startup and retains it across pauses. A
  standing line monitor stops its child process cleanly on pause without sending
  an exit alert and restarts it when a worker starts.
- `MonitorLifetime::Session` runs until stopped, the command exits, the manager
  shuts down, or the first alert arrives with `once`. It has no expiry or rearm
  warnings and works even without `WorkerLiveness`.

Hosts report worker activity with `add_worker_liveness(weak)`. The
`WorkerLiveness` implementation answers `has_running_workers(owner)` and
provides a `watch` channel that changes when workers start or finish. The
manager keeps a weak reference, so the host must retain the implementation and
update or close the channel when it drops it. Monitors recheck on changes and
every minute (`WORKERS_RECHECK`).

Several hosts can share a manager. A worker counts if any host reports it
running for that owner. Each workflow configured with subagents and
`WorkflowBuilder::background_jobs` registers its own implementation for the
workflow's lifetime.

`start_monitor` returns `MonitorStarted { job_id, expires_at, summary }`. The
`monitor_start` tool returns `summary`. A line monitor waits one second to catch
immediate exits. A periodic monitor waits up to 10 seconds for the first check
to establish a baseline for detecting changes.

```text
Monitor 9a1b6c2e-… started. It runs `curl -sf localhost:3000/health` every 15 s and alerts you when it starts succeeding, until 11:42 UTC (30 min). Its first check failed with exit code 7 in 0.1 s, with no output.
```

### The outbox

All monitors for one owner share an outbox. After a quiet minute, the outbox
waits 2 seconds to collect more updates before sending a note. An owner gets at
most one note per minute. For each monitor the note includes up to 20 lines and
2,000 bytes. It reports how many lines were omitted and where to read them.

```text
Monitor alert. Job 7f3e9c1a-… (`npm run dev`, lines that match `error|warn`) printed 15 matching lines since 10:41:05 UTC.
  [ERROR] Failed to compile src/app.tsx
  [ERROR] Cannot find module './util'
  warn: 2 deprecations
12 more matching lines are in its output. terminal_status with after_output 18234 reads them.
It ends in 22 min.
```

If a check changes several times between alerts, one alert reports the number of
changes and the current result. After more than 200 matching lines in 5 minutes,
the monitor adds "A narrower pattern saves turns."

Monitor notes reach the bound runtime through `InjectContext` like other
terminal updates. `TaskContext::context_arrived` ends a pending
`terminal_control wait`, `wait_for_agents`, or `wait_for_message`. To wait for an
alert, call `terminal_control wait` on the monitor job without `revision`.
Otherwise every check's output counts as a change.

When an agent is idle with no bound runtime, notices wait for the next binding.
`has_news(owner)` reports pending notices. For notices that should wake the
agent, `has_alerts(owner)` returns true and `subscribe_alerts()` reports a
`JobAlert { owner, job_id, kind }` once. Each owner gets at most one alert per
minute. The host starts a new turn and the runtime gets the notices as soon as
it binds.

A note received during the last request of a turn waits in
`Task::pending_context_injections` without triggering an alert. Use
`terminal::note_wakes(note)` to decide whether to start a turn for an alert or
expiry warning.

| News | While the agent works | When it's idle |
| --- | --- | --- |
| Matching lines, a check's change | A note | `JobAlert` (`AlertKind::Lines`, `Check`) |
| The warning before the end | A note | `JobAlert` (`AlertKind::EndsSoon`), while the user counts as active |
| The command exited by itself | A note | `subscribe_finished`, as for other jobs |
| It expired, its workers finished, or its owner or the user stopped it | A note | With the next turn, no alert |
| It ended after its first alert (`once`) | With the alert | With the alert |

### Ending and rearming

A monitor ends when its command exits, on the first alert with `once`, or when
stopped by `cancel`, `stop_for_user`, `stop_owner_watchers`, or `shutdown`.
Expiry stops the command and sets the job state to `timed_out` with the error
`expired`. A `WhileWorkersRun` monitor expires only once its time is up and no
workers are running.

A monitor armed for at least 10 minutes warns its owner 5 minutes before expiry
unless workers keep it running then. `rearm(owner, job_id, lasts)` extends the
monitor for up to 30 minutes from now and resets the warning.

```text
Monitor 7f3e9c1a-… (`npm run dev`) ends in 5 min, at 11:42 UTC. monitor_control rearm keeps it going for up to 30 min from now. If you no longer need it, let it end.
```

The host can adjust warnings in two ways:

- `set_prompt_cache_expiry(owner, Some(at))` specifies the cache expiry time
  (last model request or refresh plus cache lifetime). For an idle agent, a
  warning due after expiry moves to one minute before expiry and reports the
  remaining time. This lets the new turn use the cached conversation. If a bound
  runtime is open, the agent sees the warning only after its call, so the usual
  schedule applies. Monitors recalculate the schedule when the host updates the
  expiry or a runtime binds.
- `set_user_active_at(at)` supplies the time of the user's last message. Until
  the first update the manager uses its creation time. After
  `set_warning_wakes_within` elapses, warnings wait for the next turn instead of
  waking an idle agent. The default is 2 hours (`DEFAULT_WARNINGS_WAKE_WITHIN`).
  Use `None` to always wake the agent.

`set_monitor_limits(MonitorLimits)` affects only monitors started after the
change.

| Limit (`MonitorLimits`) | Default |
| --- | --- |
| Running monitors per owner and in total (`per_owner`, `in_all`) | 5 and 20 |
| Maximum duration (`longest`) | 30 minutes |
| Warning (`warning_before`, for monitors armed for at least `warned_from`) | 5 minutes before the end, from 10 minutes |
| Early warning before the prompt cache expires (`cache_margin`) | 1 minute |
| Minimum interval between notes or alerts and delay to gather updates (`alert_interval`, `gather`) | 1 minute and 2 seconds |
| Lines and bytes per monitor per note (`lines_per_note`, `bytes_per_note`) | 20 and 2,000 |
| Line length limit and quiet period for partial lines (`line_bytes`, `partial_line_after`) | 500 bytes and 2 seconds |
| Initial wait for a line monitor's command to exit (`start_wait`) | 1 second |
| A check's interval, run limit, output size, and first wait (`shortest_check`, `longest_check`, `check_run_limit`, `check_output_bytes`, `first_check_wait`) | 10 to 600 seconds, 60 seconds, 4,096 bytes, 10 seconds |
| A pattern's length (`pattern_chars`) | 1,000 characters |
| Matching lines that make a pattern noisy (`noisy_lines`, `noisy_window`) | 200 in 5 minutes |

Saved monitor jobs record the trigger, expiry, alert count, `once` setting, and
lifetime. After a restart, `interrupted_at_open()` lists monitors that were
still running as interrupted. They don't restart automatically because commands
can start servers or have other side effects. `stop_owner_watchers(owner)` stops
monitors and moved calls for the owner. Windows requires single-line commands
because `cmd.exe` accepts one line.

### The monitor tools

`MonitorTool::all(manager)` returns `monitor_start` and `monitor_control`
(`MonitorTool::NAMES`). `register_tools` registers both alongside the terminal
tools. Agents get only the tools named in their allowlist.

`monitor_start` reports what the monitor watches and returns the output so far
or the first check result. Choose how to watch `command`:

- Supply `pattern` to watch matching lines. For periodic checks, set
  `every_seconds` and choose `success`, `failure`, `change`, or `output` for
  `alert_when`.
- `expires_minutes` sets a duration of 1 to 30 minutes. `once: true` stops the
  monitor on the first alert.
- `lasts` always accepts `"session"` for a monitor without expiry. With an
  active `WorkerLiveness`, `"while_workers_run"` extends the duration until the
  last worker finishes. `"standing"` never expires and pauses when there are no
  workers until another starts.

`monitor_control` supports three actions:

- `list` returns the agent's monitors with `job_id`, `command`, `watching`, and
  `alerts`. It includes `once` and `lasts` when set. Timed monitors include
  `ends_in_minutes`. Without a countdown, the result includes `ends` instead.
  Standing monitors also include `paused` and `status`.
- `rearm` sets a timed monitor's expiry to `minutes` from now (default 30).
  Session and standing monitors report that they don't need rearming.
- `stop` ends a monitor.

Claude Code agents use the same runtime manager as native agents. They receive
notes with the next tool result through `PostToolUse` or at the end of the turn.

## Configuration

`TerminalConfig::new(directory)` sets these defaults:

| Setting | Default |
| --- | --- |
| Buffered output per job (`output_buffer_bytes`) | 64 KiB |
| Log file size per job (`max_log_bytes`) | 4 MiB |
| Output window per status read or notice (`excerpt_bytes`) | 2,000 bytes |
| Output quiet period before prompt matching (`prompt_quiet_ms`) | 150 ms |
| Execution deadline (`default_timeout`) | None |
| Shell (`shell`, `shell_args`) | `/bin/sh -c` on Unix, `cmd.exe /D /S /C` on Windows |
| Prompt rules (`prompt_rules`) | Y/N, password/passphrase, and "press a key" prompts |
| Quiet environment for PTY jobs (`quiet_terminal_environment`) | On |
| Command guard (`command_guard`) | On, so drastic commands are refused (see [Command guard](#command-guard)) |
| Child OOM score adjustment (`oom_score_adj`) | `Some(500)` on Linux (clamped to `-1000..=1000`, ignored elsewhere) |
| Per-command memory cap (`memory_max_bytes`) | `None` (on Linux uses `systemd-run --user --scope` when available, on Windows uses Job Object memory limit, no-op on macOS) |

On all platforms, PTY jobs inherit the host environment with `TERM=dumb`,
`NO_COLOR=1`, `PAGER=cat`, and `GIT_PAGER=cat`. The manager also sets `LANG`,
`LC_CTYPE`, and `LC_ALL` to `C.UTF-8` (`en_US.UTF-8` on macOS because `C.UTF-8`
may be unavailable). See `QUIET_TERMINAL_ENVIRONMENT`.

This keeps terminal programs from filling the output window with colours,
progress redraws, and pagers. Full-screen programs like editors, `top`, and
`less` may refuse to run or work poorly under `TERM=dumb`. Set
`quiet_terminal_environment: false` to pass the host environment through
unchanged. Pipe jobs always inherit it unchanged.

Prompt rules are named regular expressions. The number of jobs is not limited,
running or finished. Jobs run with the host process's permissions. The terminal
tools do not provide a filesystem or network sandbox.

## Command guard

`TerminalConfig::command_guard` refuses commands that would delete, move,
overwrite, or reformat something by accident. It checks `terminal_start`
commands, and `terminal_input` text too, since that can be a command typed into
a shell. A refused command starts no job. The tool returns an error that names the
path and why, so the agent can correct the command.

| Target | Default | Setting that allows it |
| --- | --- | --- |
| An ordinary working directory and its contents, and the contents of temporary directories | Allowed | — |
| Other paths, including sibling repositories or `~/Documents` outside the workspace | Refused | Set `allow_outside_workspace: true` or include a path in `allowed_paths` to allow it and its contents. |
| Protected paths | Refused | `dangerously_allow_all_commands: true` disables the guard. An exact entry in `allowed_paths` can allow an otherwise protected top-level directory. |

Protected paths include filesystem, drive, and network-share roots, the home
directory and its parents, and other users' home directories. The guard also
protects top-level directories (`/usr`, `/opt`, `D:\data`), system directories
(`/etc`, `/var`, `/System`, `C:\Windows`, `C:\Program Files`), mounted volumes
(`/Volumes/*`, `/mnt/*`, `/media/*`), and devices.

A top-level working directory like `D:\Work` or `/data` allows changes to its
contents. A system directory like `C:\Windows` doesn't.

The home directory, drive roots, and mounted volumes are general folders. You can
register others with `general_folders`. If the working directory is a general
folder, the guard allows changes inside ordinary subdirectories but restricts
destructive changes to hidden entries and deletion or moves near the top. The
first level is restricted in registered folders and the first two levels in a
home directory or drive. `allow_outside_workspace` lifts these extra
restrictions but leaves protected paths intact.

The guard parses commands according to the configured `shell`.
`ShellDialect::from_shell` selects POSIX, `cmd.exe`, or PowerShell syntax. The
guard checks the paths a command affects rather than matching command names
alone:

- It checks `rm`, `rmdir`, `shred`, `find -delete`, and `-exec rm`, `git
  clean -f`, `rsync --delete`, `mv` sources, `truncate`, `dd of=`, `tee`,
  recursive `chmod`/`chown`, and `>` redirections. It also checks disk tools
  like `mkfs`, `wipefs`, `fdisk`, and `diskutil erase…`.
- Windows commands include `rd`, `del`, `move`, `format`, `diskpart`, `robocopy
  /MIR`, `icacls /t`, `Remove-Item` and its aliases, `Move-Item`, `Set-Content`,
  `Format-Volume`, `Clear-Disk`, and `[IO.Directory]::Delete`.
- POSIX redirects to standard pseudo-files like `/dev/null`, `/dev/stderr`, and
  `/dev/fd/N` don't write to disk. The guard also allows redirects to
  `/dev/tcp/HOST/PORT` and `/dev/udp/HOST/PORT` because Bash opens a network
  connection instead of writing to disk (`exec 3<>/dev/tcp/…`, `echo hi > /dev/tcp/…`,
  `&>`). Paths must match those forms exactly after resolving `..`. The guard
  refuses `/dev/tcp/../sda` because it resolves to `/dev/sda`. It also
  refuses `/dev/tcp/HOST` without a port or a host or port known only at
  runtime. The usual path rules apply in `cmd.exe` and PowerShell.
- The guard resolves `~`, `..`, wildcards, `cd`, `Set-Location`, and variables
  from the job environment or earlier assignments. An unset variable expands to
  nothing. For example, `cd $DIR` goes home if `DIR` is unset. With `OUT` unset,
  `rm -rf "$OUT"/*` would delete `/*`, so the guard refuses it. `${OUT:?}` stops
  the shell instead and is allowed.
- POSIX subshells confine `cd` and assignments to the subshell. This applies to
  `( … )`, background lists (`… &`), and nonfinal pipeline stages, including
  commands, subshells, `{ … }` groups, and loops. Bash runs the last stage in a
  subshell and zsh runs it in the shell itself. The guard therefore treats
  directory or variable changes in the last stage as unknown until runtime. A `{
  … }` group, loop, or `if` in the shell itself retains `cd` changes.
- The guard follows wrappers to the command they run. It handles `sudo` and
  `env` with `NAME=value` assignments, `nice`, `timeout`, `setsid`, `flock`,
  `taskset`, `unshare`, `strace`, `ltrace`, `chronic`, and `watch -x`. It uses
  the directory specified by `env -C`, `sudo -D`, or `unshare -w` for path
  checks.
- It follows `xargs` and pipelines like `find … | xargs rm` and
  `Get-ChildItem … | Remove-Item`, including listings in subshells or `{ … }` groups. It parses
  command text in `sh -c`, `bash -c`, `eval`, `watch`, `su -c`, `script -c`,
  `flock … -c`, `cmd /c`, and PowerShell `-Command` and `-EncodedCommand`.
- In PowerShell, a path on a drive that holds no files (`Env:`, `Variable:`,
  `Function:`, `Alias:`) isn't checked, so `Remove-Item Env:\GH_TOKEN` runs. The
  registry and the certificate store (`HKCU:`, `HKLM:`, `Registry::…`, `Cert:`) and
  drives a session defines count as outside the working directory. `Temp:` is the
  temporary directory, and a `FileSystem::` path is the path it names. After a
  `cd` into a drive that holds no files, relative paths count as outside.
- `$(pwd)` is the working directory and `$(mktemp)` a new temporary path. A path
  it can't know in advance (other `$(…)` output, or a variable a sourced script
  may set) counts as outside the working directory. If that value could be empty
  and the rest of the path starts at the root, the root path is checked as well.

It guards against accidents, not against a determined agent. A script, Makefile,
or test the command runs is not inspected, and neither is text a command decodes
and pipes to a shell. Harmless commands are not refused because of what they
print, so `echo "rm -rf /"` and a heredoc containing it run.

```rust,ignore
let mut config = TerminalConfig::new(workspace.join(".terminal-jobs"));
config.command_guard.allowed_paths.push(home.join(".cache/my-app"));
// For hosts that want no guard at all:
// config.command_guard.dangerously_allow_all_commands = true;
```

`TerminalManager::set_allow_outside_workspace(allow)` changes
`allow_outside_workspace` while the manager runs, for hosts that let the user
turn outside access on and off during a session. It applies from the next
`terminal_start` command or `terminal_input` text, and
`allows_outside_workspace()` reads the current value.

`CommandGuard::check(command, dialect, working_directory)` runs the same check
for other tools that run shell commands. The `deepcoder` example's `run_shell`
uses it, with a `--dangerously-allow-all-commands` flag.

### Command rules

`CommandGuard::rules` allows or refuses programs and their arguments. There are
none by default. Each `CommandRule` has an action (`RuleAction::Allow` or
`Deny`), a pattern, and optionally a directory it applies `within` and a
`reason` for the model:

```rust,ignore
use arko_agents::terminal::CommandRule;

config.command_guard.rules = vec![
    // git only reads...
    CommandRule::allow("git status *"),
    CommandRule::allow("git log *"),
    CommandRule::allow("git diff *"),
    CommandRule::deny("git * --output* *"),
    // ...except in the scratch folder.
    CommandRule::allow("git *").within("scratch"),
    CommandRule::deny("cargo * publish *").because("Publishing is the user's."),
];
```

A rule pattern consists of space-separated words. The first matches the
program's base name without regard to case or the `.exe` suffix. For example,
`/usr/bin/git` and `GIT.EXE` both match `git`.

- Each remaining word matches one argument in order. A standalone `*` matches
  zero or more arguments. Inside a word, `*` matches any text in that argument
  (`--output*` matches `--output=log.txt`). Other words match literally after
  shell quoting is removed.
- The pattern must match the whole command. `git log` allows no further
  arguments. `git * --output*` requires the last argument to start with
  `--output`.
- The guard expands variables it can resolve and splits unquoted values into
  words according to shell rules. Arguments known only at runtime (like `$(…)`
  output) match only `*`.
- For git, the guard skips global options `-C <dir>`, `--no-pager`, `-P`, and
  `--no-optional-locks` before matching. Other options like `-c`, `--git-dir`,
  and `--work-tree` remain. For example, `git log *` matches `git -C repo
  --no-pager log` but not `git -c core.pager=… log`.

A matching `Deny` rule always refuses the command. Otherwise, a program with
`Allow` rules must match at least one. Programs without `Allow` rules pass
unless denied. Path checks still apply.

A rule with `within` applies only in the specified directory or its descendants.
Relative paths start at the job's working directory. An `Allow` rule with
`within` still puts the program on an allowlist everywhere. In the example, git
has full access in `scratch` and read-only access elsewhere.

The guard checks one line at a time from the job's working directory. It follows
`cd` and git's `-C` on that line. Arko sets
`CLAUDE_BASH_MAINTAIN_PROJECT_WORKING_DIR=1` when starting Claude Code, so each
`Bash` call also starts there. A subshell's `cd` ends with the subshell. In `(cd
scratch && cargo test); git commit -m x`, the commit runs in the working
directory.

An unknown directory never matches `within`. This applies after a `cd` to a path
known only at runtime and with `env -C` or `unshare -w`. For git, the following
overrides also prevent a match regardless of later `-C` options because they can
redirect the repository, working tree, index, or object store:

- `--git-dir` or `--work-tree`.
- `GIT_DIR`, `GIT_WORK_TREE`, `GIT_INDEX_FILE`, `GIT_COMMON_DIR`,
  `GIT_OBJECT_DIRECTORY`, or `GIT_ALTERNATE_OBJECT_DIRECTORIES` in the
  environment or command line, including through `env`, `sudo`, or `strace -E`.

Rules apply to every command the guard finds:

- Each pipeline stage and list item, including commands behind `sudo`, `env`,
  `nice`, `timeout`, `nohup`, and the other wrappers above.
- Commands in `sh -c`, `bash -c`, `eval`, `watch`, `su -c`, `script -c`, `cmd
  /c`, and `powershell -Command`.
- Commands in `$(…)` and backticks (in PowerShell, `$(…)`, `@(…)`, and `(…)`),
  and commands run by `xargs` and `find -exec`.

Mentioning a program isn't the same as running it. A git allowlist doesn't
affect `ls /usr/share/doc/git`, `grep -rn git .`, `echo git push`, or a heredoc
containing `git push`. In PowerShell, a statement starting with a quoted or
computed word runs a command only after `&`. Otherwise it's an expression
(`$files | Measure-Object`).

When rules are configured, the guard refuses commands if the program (`$(which
git) push`, `& $tool push`) or shell text (`bash -c "$(cat script.sh)"`, `eval
"$(…)"`) is known only at runtime. Without rules, those commands can run.

A `Deny` rule matches only the words the guard can read. An argument known only
at runtime doesn't match a literal. For example, `cargo publish *` doesn't
refuse `cargo $(printf publish)` or `sh -c 'cargo "$1"' _ publish`. An allowlist
is stricter because these arguments match only `*`. Allowing only
`cargo build *` and `cargo test *` refuses both commands.

A refusal identifies the command and the matching rule or lists the allowed
patterns for that program. It includes the rule's `reason` if set or suggests
doing the work another way. The `target` is the command and `protected` is
false. `dangerously_allow_all_commands` disables these rules too.

Rules protect against accidents. They don't restrict what a script, Makefile, or
program can run internally. `ClaudeCodeSettings::command_rules` applies the same
rules to Claude Code's `Bash` and `PowerShell`.

## Input requests

A snapshot has an execution `state` and an optional `input` notice:

- `input: null` means no input request is known. Input can still be sent at any time.
- `input.source.kind: "program"` means the program explicitly declared a request
  (see [Program input requests](#program-input-requests)). The reply carries its
  `request_id`.
- `input.source.kind: "prompt_rule"` means a configured rule matched the terminal
  output. This means input is *possibly* needed. Rules can miss prompts and can
  match output that is not a question.

Every `terminal_input` call supplies the `revision` of the latest snapshot. Output,
new or withdrawn requests, and accepted input advance the revision, and the host
rejects stale or duplicate submissions. For ordinary terminal input, the program
can still change between the observation and the write, because revision checks don't
make a terminal interaction atomic. Programs using explicit requests must check
the request ID of each reply before applying it.

### Why prompt detection is advisory

Whether a process is waiting for terminal input cannot be determined reliably
from outside it. The standalone Linux probe
[`interactive_probe.py`](../arko_agents/tests/fixtures/interactive_probe.py)
(Python standard library, real child processes) runs 14 scenarios against a PTY:

- Prompt matching recognizes Y/N prompts without a newline, prompts on stderr,
  split writes, ANSI-colored prompts, raw-key reads, and prompts written to
  `/dev/tty`.
- It misses silent input reads and prompts left in an unflushed buffer.
- It matches log output that only resembles a question, including while another
  thread finishes the job.
- Silence, a process sleeping in a read, and PTY writability look the same for a
  real question, a background reader thread, and ordinary computation.

The terminal tools therefore report program declarations and inferred prompt
matches as distinct sources, and never treat silence, process sleep state, or
descriptor writability as evidence that a question needs an answer. The probe
runs independently of the Rust implementation:

```sh
python3 arko_agents/tests/fixtures/interactive_probe.py
```

## Reading output

Responses contain a bounded window of recent output with byte offsets. Pass the
previous `output.end` as `after_output` to read only new bytes. `available_end` is
the end of the buffered output, so more bytes remain when it is greater than
`end`. `gap` reports that part of the requested range has already left the
buffer. When the window contains invalid or split UTF-8, `raw_hex` holds the exact
bytes alongside the display text. `prompt_truncated` marks a shortened inferred
prompt.

Each job's `output.log` (at `log_path`) keeps the combined output in arrival order
up to `max_log_bytes`. `log_truncated` reports that the limit was reached. In PTY
mode stdout and stderr share one terminal, and Windows ConPTY emits a rendered
terminal stream. Use pipe mode when the original stdout and stderr bytes matter.
On Windows, ConPTY adds cursor moves, window titles, and colour resets
regardless of the program's output. PTY status and notices strip escape
sequences from the displayed text and replace forward cursor moves with spaces.
The byte offsets (`start`, `end`, `available_end`, `after_output`), `raw_hex`,
and `output.log` still refer to the raw output. The prompt matcher handles line
prompts and ANSI decoration but not full-screen terminal interfaces.

Use the terminal to read large files and outputs. Even if a command prints the
whole file, only one output window enters the conversation. The log retains the
output up to its size limit. Use `wc -l` to count lines, `grep -n` to locate
matches, `head` or `sed -n 'a,bp'` to select a range, or a short script to
extract relevant data.

When an agent has both `read_file` and terminal tools, the `read_file`
description recommends the terminal for large or generated files. If another
tool returns more than the model can accept, the arko_agents overflow guard
names these commands in its truncation notice (see [Large tool
results](context-efficiency.md#large-tool-results)).

## Program input requests

A program, or an adapter wrapping it, can declare an input request without
printing anything. The child process receives two file paths in its environment:

- `ARKO_INPUT_REQUEST_PATH` is where it appends newline-delimited UTF-8 JSON requests.
- `ARKO_INPUT_REPLY_PATH` is where it reads newline-delimited UTF-8 JSON replies.

Both terminal modes use this append-only file protocol. Each stream has a single
writer, which appends complete lines and flushes them. Readers keep partial lines
and treat end-of-file as "no new bytes yet". The host polls the request stream
every 20 ms, without a model call or a network listener. Keep the manager's
directory on a local filesystem.

The [`Replies` reader](../arko_agents/tests/fixtures/control_client.py) from the
test fixtures keeps partial lines while waiting for a reply:

```python
import json, os, uuid
from control_client import Replies

replies = Replies()
request_id = str(uuid.uuid4())
with open(os.environ["ARKO_INPUT_REQUEST_PATH"], "a", encoding="utf-8") as requests:
    requests.write(json.dumps({
        "type": "input_request", "request_id": request_id,
        "prompt": "Continue with the selected option?"
    }) + "\n")
    requests.flush()

while True:
    reply = json.loads(replies.readline())
    if reply["request_id"] == request_id:
        answer = reply["text"]
        break
```

Declare one outstanding request at a time and use a new ID for each question.
Repeated IDs are deduplicated for the lifetime of the job. To withdraw a question,
send `{"type":"input_cancelled","request_id":"…"}`. Check reply IDs even when
withdrawing requests, because a reply can cross a cancellation. Answers to
program requests go to the reply stream. Ordinary commands keep receiving input
through stdin or the PTY. JSON printed to stdout never creates a program request.

The limits are 8 KiB per request line, 128 bytes per request ID, 4 KiB per prompt, 1,024
distinct requests per job, and 8 MiB per control stream. The request and reply
files are kept with the output log. Never truncate or replace an active stream.
A malformed or conflicting declaration stops the job with a diagnostic. A failed
or partial input write also stops the job, because retrying it could deliver an
answer twice.

## Notifications and lifecycle

Input requests and job completion produce context messages for the owning task.
Each job has at most one pending delivery, which waits for channel capacity
without blocking the job. A newer question replaces an undelivered older one.
Unchanged prompts and routine output do not produce further notifications. Status
reads remain available while output grows. Rebinding an active manager to a
resumed runtime can replay the latest notices. Use the job ID and revision to
recognize updates. A notice doesn't start a model run by itself, and the host decides
whether an idle or completed agent continues.

`manager.shutdown().await` prevents new starts, cancels owned processes, and
waits up to 3 seconds for cleanup (4 seconds for a moved call). It then releases
the directory for immediate reuse. Jobs still shutting down can't save records
once a new manager opens the directory. After reopening, `interrupted_at_open()`
lists background jobs stopped by shutdown. Dropping the manager requests
cancellation but keeps the directory locked until the workers finish.

Wait timeouts are independent of job execution deadlines. PTY input handles
control characters according to the program's terminal settings. Terminal
resizing and closing stdin in pipe mode aren't supported.

After a host restart, saved running jobs are marked `interrupted` and pending
input is cleared. Saved process IDs are never used to reattach to, kill, or rerun
a command. Job records and logs persist. The live output buffer and notification
queue do not. A resumed host should list and reconcile jobs before relying on
them.

## Platform behavior

| Area | Linux / macOS | Windows |
| --- | --- | --- |
| Interactive transport | PTY | ConPTY |
| Default shell | `/bin/sh -c` | `cmd.exe /D /S /C` |
| Enter for ordinary terminal input | `\n` | `\r` |
| Cancellation | Owned process group | Job Object, assigned at process creation |
| Pipe mode | Piped stdin, stdout, and stderr | Piped stdin, stdout, and stderr, in a console with no window |
| Program input requests | Append-only local files | Same protocol |
| Directory ownership | Standard-library exclusive file lock | Same API |

The Windows backend follows Microsoft's
[ConPTY session lifecycle](https://learn.microsoft.com/en-us/windows/console/creating-a-pseudoconsole-session)
and uses the
[job-list process attribute](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-updateprocthreadattribute)
to place the child in its Job Object at creation, avoiding an assignment race.
Input writes and ConPTY shutdown run independently of output reads, so a full pipe
cannot block the async executor. The Unix backend uses nonblocking descriptors.

Commands use the configured shell's syntax. Workflows that offer shell tools
should include the host OS and shell in the agent's context and write commands
with portable programs or explicit platform branches.

## Prompting agents

Ask agents to read the actual question and retrieve any missing output before
deciding how to answer. An inferred prompt only suggests that input may be
needed. Agents should stay within their task's authorization and cite the
current revision when answering. For large files like data, logs, or generated
code, ask agents to inspect them in parts through the terminal (`wc -l`, `grep
-n`, `sed -n '100,200p'`).

## Testing

The integration tests run real shell and Python processes on both transports.
They cover prompt styles, request and reply IDs, repeated and withdrawn
questions, stale and duplicate input, and bounded and non-UTF-8 output.
Lifecycle tests cover ownership, backpressure, cancellation, deadlines,
process-group cleanup, restart records, and automatic runtime binding. Monitor
tests cover alerts, checks, warnings, and termination. CI runs the tests on
Linux, macOS, and Windows.

```sh
cargo test -p arko_agents --lib terminal:: --locked
cargo run -p arko_agents --example interactive_terminal --locked
```

The example answers a fixed Y/N fixture with a predetermined answer and needs no
model or credentials. The fixtures and the example require Python 3.
`ARKO_TEST_PYTHON` selects the interpreter. The library itself does not require
Python.
