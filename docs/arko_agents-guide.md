# arko_agents guide

An `AgentConfig` defines the agent's role, instructions, model, tools, and approval and
error policies. A `Task` holds the conversation and state for one run. `AgentRuntime`
runs it as a Tokio task and streams `AgentEvent`s. Send `UserCommand`s to approve calls,
answer questions, recover from errors, update the context, or cancel or suspend a task.

The [README](../arko_agents/README.md) shows how to add the crate and run your first
task. The [reference map](reference-map.md#arko_agents) lists the default for each
setting. Use [arko_workflows](arko_workflows-guide.md) to coordinate several agents.

## Events and commands

`run_task` returns the event receiver, the command sender, and a join handle that
resolves to the task in its final state. Keep receiving events until `TaskStreamEnd`,
the last event of the run. The channel holds 100 events. The runtime waits while it's
full. If you drop the receiver, the run ends with `ArkoAgentsError::ChannelSend`
instead of returning the task.

Keep the command sender alive too. Tools hold only weak senders, so the runtime returns
the task as `Interrupted` once you drop the last sender.

The task's working directory is the agent's workspace. File tools resolve relative paths
against it, and paths outside it are rejected by default (see
[Approvals and workspace paths](#approvals-and-workspace-paths)). A relative working
directory is resolved against the process's current directory.

The `arko_agents_cli` example runs one agent from a JSON configuration. You can approve
calls, answer questions, and handle errors interactively. See the README for how to run
it. The example loads a `.env` file and uses `LLMClient::from_env()` to read credentials
from the environment. Its options include:

| Option | Effect |
| --- | --- |
| `--tool-calling-mode native\|output_based` | Selects the tool calling mode. |
| `--simplified-tool-events false` | Reports output-based calls parameter by parameter too. Defaults to `true`. |
| `--mcp-config PATH` | Sets the path to the MCP configuration. |
| `--openai-auth-json PATH` | Reads ChatGPT OAuth credentials from a Codex `auth.json` instead of the `OPENAI_OAUTH_*` variables. Other credentials still come from the environment. |
| `--save-task-state PATH` | Saves the final task as JSON. |
| `--user-command-timeout SECONDS` | Returns the task as `Interrupted` if a command doesn't arrive in time. By default the task waits indefinitely. |

## Agent configuration

`AgentConfig` is built with `AgentConfig::builder(id, name, llm_config)` or loaded from
JSON with `AgentConfig::load_from_path`. The builder requires a role description and
instructions and validates the retry, monitoring, and refusal-fallback settings. The
runtime validates them again when a task starts. The README example's agent looks like this
as JSON:

```json
{
  "id": "writer",
  "name": "Writer",
  "role_description": "You are a careful software engineer.",
  "instructions": "Make the requested change, then call complete_task with a summary.",
  "llm_config": { "provider": "Anthropic", "model_id": "claude-opus-5-5" },
  "tool_config": {
    "available_tool_names": ["list_files", "read_file", "write_file", "complete_task"],
    "tool_calling_mode": "Native"
  }
}
```

| Field | Default | Purpose |
| --- | --- | --- |
| `id`, `name` | Required | Identifier and display name. The name heads the system prompt and is the `agent_name` tools receive. |
| `role_description`, `instructions` | Required | The system prompt's role and instructions sections. |
| `llm_config` | Required | Model and `GenerationConfig`. See [Saved tasks and configurations](#saved-tasks-and-configurations). |
| `tool_config` | `complete_task` only, native tool calling, 20-minute tool time limit | Available tools, tool calling mode, approvals, parallel calls, tool time limits, and workspace path policy. |
| `environment_details_config` | Nothing included | Where to include the working directory, file tree, date and time, and operating system. Choose the system prompt, task prompt, or every user message for each detail. |
| `error_recovery_config` | `InformAgentAndContinue` | How to handle failed tool calls. |
| `llm_error_policy`, `llm_retry_config` | 10 attempts over up to 5 minutes, then pause | How to handle failed model requests. See [Model-call recovery](#model-call-recovery). |
| `user_command_timeout_seconds` | None (waits indefinitely) | How long to wait for a decision before returning the task as `Interrupted`. The minimum is 1 second. The timer starts when the wait begins. Neither `InjectContext` nor ignored commands restart it. There's no timeout while the host decides (`HostDeciding`) or for any wait in a run with `HostDecisions` set, as in a workflow. |
| `user_reminder` | None | Text appended as `# Reminder` to the task prompt, every user message, or every Nth message (N at least 1). |
| `skills_config` | None | Skill sources. See [Skills](#skills). |
| `monitoring` | Nothing monitored | Plan-usage and prompt-cache monitors. See [Monitoring](#monitoring). |
| `refusal_fallback` | None | A model that answers a refused turn once. See [Refusals](#refusals). |
| `handover` | None | Context size at which the agent writes a report and continues from it in a fresh conversation. With native tool calling the agent uses `handover_report`. See [Conversation handover](#conversation-handover). |
| `claude_code` | None (the defaults) | How to run the CLI for a Claude Code model. See [Claude Code models](#claude-code-models). |
| `complete_task_summary_prompt_override` | None | Replaces the description of `complete_task`'s `summary` parameter. |
| `parsing_config_override` | Default tags | Tag syntax for output-based tool calls. |

To include tool-call examples only in output-based mode, put them between
`{{#output_based_only}}` and `{{/output_based_only}}` in `role_description` or
`instructions`. Output-based mode strips the markers. Native mode removes the text too.

Tool results count as user messages for `EachUserMessage` details and reminders sent
with every user message or every Nth message (`EveryNUserMessages`). In native mode the
runtime appends the details and reminders as text after the turn's results in the same
user message. All providers accept this format. If a context update follows another
user message in the same turn, it omits any environment details already in that message.

The system prompt is written once, when a task starts, so a date and time placed there
is labelled `Task Start Datetime (UTC)`. Placed in a user message it is labelled
`Current Datetime (UTC)`.

Pass custom environment details to `Task::new`. Each detail has static content or a
`Fn(&Task)` provider. Providers aren't serialized, so set them again after loading a
task from JSON.

At startup the runtime checks every `EachUserMessage` detail. If the system prompt
hasn't been written yet, it checks the other details too. Missing content causes an
immediate `ArkoAgentsError::Configuration` that names the detail and provider.

By default the first file tree is a full snapshot. Subsequent model calls include
only changes. See
[context management](context-efficiency.md#file-tree-context).

## Tools

`ToolRegistry::new()` registers the built-in tools `complete_task`, `read_file`,
`write_file`, `edit_file`, `apply_diff`, `list_files`, `ask_user`, `close_questions`, and
`message_user`.

By default the agent can call the registered tools in `tool_config.available_tool_names`
and `complete_task`. The latter ends the task as `Completed { summary }`. By default
`ask_user` puts the task in `AwaitingUserResponse` until the host answers with
`UserCommand::SubmitUserResponse`.

Use `edit_file` to replace one exact match in a file. Unless you pass `replace_all`
to replace every occurrence, the text must occur exactly once or the file stays
unchanged. The `ToolResult` event includes a `ToolReceipt::Edit` with whole-line diff
hunks from the text the tool read and wrote. The host can display the diff without
reading the file.

Use `apply_diff` for several changes to one file in a single call. Each SEARCH/REPLACE
block must match whole lines exactly once (at least once with `replace_all`). Blocks
can't overlap. The tool applies all the blocks or none and reports the reason for each
failed block. Its receipt covers all the blocks.

`apply_diff` replaces the file atomically with a rename (`ReplaceFileW` on Windows),
so an error or crash leaves the original intact. It preserves the owner, group,
permissions, ACL, and other properties. If the tool can't guarantee that it will preserve
a property, it refuses the edit and leaves the file unchanged.

### Questions

`ask_user` takes `questions`, a list of `{question, choices?, multiple?, default?}`.
`choices` lists up to six suggested answers. Set `multiple` to let the user pick several.
`default` is the answer the agent assumes if the user doesn't respond. Older configurations
and models can still pass a plain string for one question.

Each task numbers its questions (`q1`, `q2`, ...). `Task::questions` stores the count and
open questions in a `QuestionLog` so they survive checkpoints. The host receives
`UserQuestionsAsked { questions, asked, wait }` with the questions as text
(`questions_text`), the numbered questions, and whether the task waits.

By default `ask_user` waits and returns the questions as text to the model. Enable
`AgentToolConfig::async_questions` to offer a `wait` parameter. It defaults to `true`.
The tool description tells the agent to pass `wait: false` only if it can do work that
no answer could change, such as reading. The call then returns immediately ("Asked q3 and
q4. Their answers reach you as a note. Until then, do only work that no answer could
change."). The host delivers answers as context. Use the helpers in `arko_agents::questions`
to format a note like this:

```text
The user answered q3 and q4.
q3 Tabs or spaces? Spaces
q4 Push now? You decide (you said you'd assume: not yet), plus “after the review”
Still open: q5.
```

`answer_note` includes each question's ID, an excerpt (`excerpt`, at most
`EXCERPT_CHARS` characters), and the full answer. Use `dismissed_note` when the user
dismisses questions. `message_answers` labels a message that answers questions
("(This message answers q3 and q4.)"). `still_open` lists the open questions at the
end of a message. If an agent with `async_questions` waits for an answer, it receives
`SubmitUserResponse` unchanged. The host should format it as a note too.

Use `close_questions { ids, why? }` when questions no longer need answers. Like
`ask_user`, it runs without approval by default. The runtime closes the questions in
the log and emits `QuestionsClosed { ids, why }`. A fresh conversation after handover
lists the open questions under `# Your open questions`. Claude Code also receives them
as context after compaction.

`HandoverHook::open_questions` returns the questions still open on the host. By default
it returns `None` to use the task's log. The log tracks answers received while the
agent waited and questions the agent closed. When the host answers a waiting agent,
the runtime closes only the questions the host no longer lists as open. This lets the
host answer part of a batch and keep the rest open.

Claude Code waits only at the end of the turn that asked. It skips questions already
answered or closed during the turn and any that `open_questions` omits. A host that
displays questions from several tasks assigns numbers with `HandoverHook::question_numbers`
for each `ask_user` call. The runtime notifies the host through `questions_asked` as it
records the questions, before the agent continues.

Use `message_user` to report progress or answer a new question without waiting for a
reply. The runtime sends the `message` parameter to the host as
`MessageToUser { message, tool_call_id }` between `ToolCallFormatted` and `ToolResult`.
The task stays in the same state and the model gets confirmation that the message was
sent. The tool follows `default_auto_approve_tool_use`.

You can replace any built-in except `complete_task` by registering a host tool under
the same name. If you replace `message_user`, the runtime runs your implementation
without emitting `MessageToUser`.

With `tool_config.text_reply_as_message` on (off by default), a native response with text
and no tool call is a message too. The runtime sends the text as `MessageToUser` without a
`tool_call_id`. It adds a note that the user received the message and the task is still
open, then asks the model again without entering error recovery. Only the first such
reply after a tool call or new message counts as a message. Consecutive text replies
get the usual note (see [Model-call recovery](#model-call-recovery)) and still count
toward the attempt limit. The system prompt tells the model that a plain-text reply
reaches the user. Output-based mode ignores the setting.

With `tool_config.text_reply_ends_task` on (off by default), a native response with text and
no tool call is the final reply. The task completes with that text as its summary, just
as if the model had passed it to `complete_task`. The system prompt explains this and
the agent isn't offered `complete_task`. Text alongside tool calls still reports progress.
A response with neither text nor a tool call gets the note and counts as a recovery
attempt. A pending handover report takes precedence.

The final reply bypasses approvals and execution middleware. For that reason
arko_workflows rejects this setting for agents under review by a completion verifier
and agents that run the verifier. You can't combine it with `text_reply_as_message`.
Output-based mode ignores it.

For runs triggered by news rather than a user message, the host can set
`Task::reply_optional` to let such an agent finish without replying. If the model
finishes a response without text or tool calls, the task completes with an empty
summary. There's no note or recovery attempt. On Claude Code this applies to the last
response of the turn. A response cut short at a limit, a paused response (Anthropic's
`pause_turn`), or a stream that ends without a response still gets the note.

`reply_optional` defaults to `false`. Set it per run with `RunOptions::reply_optional`
or `ContinueOptions::reply_optional` in arko_workflows. The task saves the setting and
keeps it on resume after a pause or crash. The system prompt doesn't change, so say in
your own prompt when a reply is optional. An agent that uses `complete_task` can finish
without a reply by passing an empty summary.

The runtime runs only the tools the agent is offered, in either tool calling mode. In
native mode, a call to any other tool, registered or not, gets an error result and emits
`UnavailableToolAttempted`. Output-based parsing recognizes only the offered tools' tags,
so other markup stays response text. `run_task` binds the offered tools to the task with
`Tool::bind_runtime`. A saved task is offered the tools its own configuration names.

### Tool calling modes

`tool_config.tool_calling_mode` selects how calls are exchanged with the model:

- `Native` (the default) sends tools through the provider's tool-calling API. A
  response can call several different tools. See
  [Several calls in one response](#several-calls-in-one-response).
- `OutputBased` (legacy) describes each tool in the system prompt with an XML-like example,
  and the runtime parses calls from the response text. A response holds one call or one
  batch of calls to the same parallel-safe tool. Batched calls run in order. Parameter
  values start as JSON strings. For `Bool` parameters, the runtime converts `true` and
  `false` in any case to booleans. For `Integer` parameters it converts whole numbers
  that fit in `i64`. Both conversions ignore surrounding whitespace.

New configurations default to `Native`. A saved task records the mode it used. Older
tasks saved without a mode used output-based calls and still load in that mode.

In native mode the agent's tools come from the registry. If the model's
`GenerationConfig` has a `tool_config`, the runtime sends its `tool_choice` and
`parallel_tool_calls` with those tools and ignores its tool definitions. Otherwise it
omits the tool choice. The provider defaults to `auto`, so a plain answer is valid.

By default the system prompt tells the model to call `complete_task` to finish. A
response without a call gets a note asking the model to continue with its tools or call
`complete_task` (see [Model-call recovery](#model-call-recovery)). Use
`ToolChoice::Required` to force a call. Validation fails at build time and at task
startup if the configured model or refusal fallback doesn't support the forced choice
(`Model::supports_forced_tool_choice`).

With an empty `available_tool_names` and `text_reply_ends_task` enabled, the agent has
no tools, not even `complete_task`. Requests omit the tool configuration and the system
prompt omits the tools section. Claude Code's built-in tools are disabled too. Requests
without tools send earlier calls and results as text
(`arko_ai::Conversation::tool_history_as_text`) so the conversation can continue.

Use `AgentToolConfig::chat()` to set the `chat` field (off by default). A chat has no
tools and ends its task with a text reply. The host doesn't add tools either. For
example, a workflow omits messaging, memory, subagent, and registered tools and the list
of agents to message. At [handover](#conversation-handover) the agent writes a summary
in plain text and uses it to answer the user's latest message. An empty tool list alone
doesn't make an agent a chat. It still gets the tools its host provides.

### Several calls in one response

The runtime accepts multiple calls in a response and returns exactly one result per
call. It schedules them in order under the same rules as a fair read/write lock, as
Codex does. A parallel-safe call waits only for earlier calls that aren't parallel-safe.
Other calls wait for all earlier calls. For example, `[read, read]` runs both reads
together but `[read, write, read]` runs all three in sequence.

The tool definition sets `parallel_safe`. To decide per call, implement
`Tool::parallel_safe_for` and return `Some(bool)` based on the arguments. The default
`None` uses the definition. A `parallel_safe` override in `tool_specific_configs` takes
precedence over both.

The built-in `read_file`, `list_files`, `message_user`, and `load_skill` are parallel-safe.
`write_file`, `edit_file`, `apply_diff`, `ask_user`, and `complete_task` are not. An MCP
tool is parallel-safe only if its server sets `readOnlyHint: true`.

`complete_task`, `ask_user`, a tool error under `FailTask`, or a middleware decision can
end the turn. Later calls don't run and their results say so. Parallel-safe calls
already running finish. A call awaiting approval counts as unfinished. See
[Approvals and workspace paths](#approvals-and-workspace-paths).

If an earlier call in the turn failed or was rejected, `complete_task` doesn't complete
the task. The model chose to finish before seeing those results. The tool result says
the task is still open and asks the model to review the results and call `complete_task`
again if it's done.

This also applies when `complete_task` requires approval. If the failure is already known,
the runtime skips the approval request. Prior approval doesn't override a later failure.
`complete_task` always runs alone after all earlier calls, regardless of per-tool
settings. Output-based responses allow only one call or a batch of calls to the same
tool, so `complete_task` can't follow another tool in the same response.

Set `tool_config.one_tool_call_per_turn: true` (off by default) to request one call per
response. Native mode adds this instruction to the system prompt and disables parallel
calls where possible. OpenAI and OpenRouter use `parallel_tool_calls: false` and
Anthropic uses `disable_parallel_tool_use`. Gemini can't disable parallel calls. If a
response still contains several calls, the runtime runs them one at a time in order.
`parallel_tool_calls: Some(false)` in the model's `tool_config` has the same effect.
In output-based mode the switch disables batching.

Older configurations with batching settings still load. Those settings allowed several
calls in one response but ran them in sequence. None enables parallel execution.

- The runtime ignores `allow_batched_tool_calls` and warns once if it's `false`.
- A per-tool `allow_batched_calls: false` loads as `parallel_safe: Some(false)`. The
  runtime ignores `true`.
- The runtime ignores `supports_batched_calls` in saved tool definitions. The tool
  loads as unsafe for parallel calls. Output-based mode can't batch it until the
  definition or a per-tool setting marks it parallel-safe.

### Tool time limit

The host limits each tool call to 20 minutes by default
(`tool_config.tool_timeout_seconds`, `DEFAULT_TOOL_TIMEOUT_SECONDS`). The model doesn't
see the limit or set it as a tool parameter. When the time runs out, the host stops the
call and kills any end-user command it started. The result tells the model why the call
stopped. The usual tool-error policy applies. The default `InformAgentAndContinue` tells
the model and continues the task.

Set `tool_timeout_seconds: None` (JSON `null`) to disable the limit. To override it for
one tool, set `tool_timeout_seconds` in `tool_specific_configs` to `Some(Some(seconds))`
(a JSON number) or `Some(None)` (JSON `null`) for no limit.

Tools that manage their own jobs or waits return `false` from `Tool::uses_host_timeout`.
Only per-tool limits apply to them:

- Terminal tools run background jobs with their own deadlines.
- A workflow's `run_workflow_agent` runs another agent to completion.
- `wait_for_message` has its own time limit.

Supplying output with an approval skips execution, so there's no time limit.

Response text is streamed as it arrives in native mode. In output-based mode, a turn's
text and tool events are emitted once the response has been parsed.

### Tool result size

Tools return their full output. For `read_file` that's the whole file by default, for
`list_files` the whole tree, and for command and MCP tools everything they print. An
8 MB file can take about two million tokens. That exceeds every model's input limit,
so the request would fail.

The **overflow guard** (`tool_config.result_limits.overflow_guard`, on by default)
checks the next request once per turn. It runs after interceptors and distillers as
the results enter the conversation, including results of parallel calls. The limit is
`LLMClient::max_input_tokens` (the model's ChatGPT window when it goes by the ChatGPT
login).

The guard estimates a lower bound without a tokenizer. It starts with the input count
reported for the last request and adds one token per 10 bytes of new content (the reply
and tool results). This allows more bytes per token than any content packs into a token.
Code takes about 3.6 to 4.8 bytes per token and padded tables 8.6. If the request might
fit, the runtime sends it unchanged and handles any overflow the provider reports.

When the request is certain to exceed the limit, the guard shortens the largest results
first. It keeps the start and end of each in a preview of about 2% of the limit (4,000
to 16,000 tokens). It stops as soon as the request might fit and leaves other results
unchanged.

If even the previews are sure to overflow, the guard estimates the remaining space from
the bytes per token in this task's requests. It subtracts `margin_tokens` (by default
2% of the limit and at least 4,000 tokens) and divides the space among results over
about 500 tokens. It leaves smaller results intact and never replaces a result with a
larger notice.

A preview includes the first and last lines, a marker for omitted content, and a
notice. The notice is the only indication the model gets of how the guard works:

  ```text
  [Shortened: this result is about 2,100,000 tokens (8.2 MB, 81,431 lines), too large for
  your context. Showing the first 410 and the last 80 lines. Look at the parts you need with
  the terminal, for example: wc -l data/big.csv; grep -n 'pattern' data/big.csv; head -n
  100 data/big.csv; sed -n '5000,5400p' data/big.csv; or a short script.]
  ```

With terminal tools available, the notice suggests commands. For `read_file` it uses
the file's path. Without terminal tools it suggests line ranges for `read_file` if
`read_file_line_ranges` is enabled. Otherwise it asks for less output.

If the provider still returns `ErrorKind::ContextOverflow`, the runtime shortens the
largest result added since the last answered request and retries at most twice. A result
larger than a preview becomes a preview. For a smaller or previously shortened result,
the runtime keeps only the notice.

After both retries, or immediately if the largest result is under about 500 tokens and
stays intact, an agent with `handover` or a host's `HandoverThreshold` hands over. It
starts from the last answered request that fit and omits the next step (the model's
reply and tool results). The report request starts with `STEP_LEFT_OUT`. It asks the
agent to explain the purpose of the omitted step so the fresh conversation can do
it in smaller parts. The runtime keeps subsequent context updates and any answer
recorded alongside the omitted results. Without handover, recovery ends with a
nonretryable `ContextOverflow` error.

For each shortened result, `ToolResultShortened` gives the estimated size and reason.
The earlier `ToolResult` event contains the full output.

Tighter limits are opt-in. `result_limits.max_result_tokens` caps every result, and a tool's
`tool_specific_configs` entry sets its own (`max_result_tokens: Some(Some(tokens))`, or
`Some(None)` for none). A result over its cap keeps its head and tail up to the cap, with
the same notice. Turn the guard off with
`ToolResultLimits::default().without_overflow_guard()`. Results then go in whole.

```rust
use arko_agents::{PerToolConfigOverride, ToolResultLimits};

tool_config.result_limits = ToolResultLimits::default().max_result_tokens(20_000);
// Use a lower cap for large JSON results from this MCP tool.
tool_config.tool_specific_configs.insert(
    "mcp__db__query".into(),
    PerToolConfigOverride { max_result_tokens: Some(Some(8_000)), ..Default::default() },
);
```

The runtime adds hints to tool descriptions based on the tools available to the agent:

- With terminal tools, `read_file` suggests using the terminal for large or generated
  files (`read_file::TERMINAL_HINT`).
- With `apply_diff`, `write_file` recommends it for partial edits
  (`write_file::APPLY_DIFF_HINT`). With `edit_file` instead, it recommends `edit_file`
  (`write_file::EDIT_FILE_HINT`).

The hints belong to the tool definitions rather than the agent's instructions. The same
configuration gives the same definitions. Workflow resume checks compare configurations,
so the hints don't affect them. Output-based mode stores the definitions in the system
prompt at startup, so a saved task keeps its original definitions.

Enable `tool_config.read_file_line_ranges` (off by default) to add optional `start_line`
and `end_line` parameters to `read_file`. Line numbers start at 1 and include both ends
of the range. When disabled, the schema and description omit the parameters and calls
that pass them still read the whole file. Agents with ranges tend to read in small
pieces, so prefer the terminal when it's available.

The guard covers only native tool calling in arko's own runtime. It doesn't apply to
legacy output-based calls or Claude Code agents. Claude Code manages its own context
and limits output from `Read` and `Bash`.

### Approvals and workspace paths

Tool calls wait for approval unless `default_auto_approve_tool_use` or a per-tool
`auto_approve_tool_use` override allows them. By default `ask_user` skips approval
because the question itself waits for an answer. Set its `auto_approve_tool_use` to
`Some(false)` to require approval.

For a single call that needs approval, the runtime emits `ToolCallAwaitingApproval`.
For a response with several calls, `BatchToolCallAwaitingApproval` lists those that
need approval. Each call includes an `approval_reason` (`ApprovalReason`), also saved
in the awaiting state. It records whether the agent's configuration requires approval
(`tool_not_auto_approved`) and which path parameter falls outside the workspace under
`RequireApproval` (`path_outside_workspace`). `describe()` returns a description.

Answer with `ApproveToolUse`, `RejectToolUse`, or `SubmitBatchToolApprovals`. The last
rejects any call with no decision. An approval can include `custom_tool_output` in place
of running the tool and a `message_to_agent`.

Approvals preserve call order. Pending calls and those waiting behind them count as
unfinished. In `[apply_diff awaiting approval, read_file]`, the read waits for the diff
to run or be rejected. The runtime saves held calls with the task. After the decisions,
they run in order with the approved calls. Rejecting one call doesn't stop later calls.
Only a call that fails, cancels, or completes the task stops the remaining calls.

If the command timeout expires or the channel closes before a decision, each held call
gets a result saying an earlier call still needed approval. Every call gets exactly one
result. Results for calls that waited appear last in the message.

Output-based mode follows the same rules. If a call ends the task, makes it wait, or
stops because of a suspension, each skipped call in the batch gets `ToolRejected` and
a line in the turn's message explaining why.

Parameters marked `is_path` are checked against the task's working directory. A path
outside it is handled by `default_out_of_workspace_path_policy` or a per-tool override.
`AutoReject` (the default) rejects the call, `RequireApproval` asks for approval even for
auto-approved tools, and `AutoApprove` allows it. A native call is rejected with an error
result and `ToolRejected`. An output-based call is rejected as a tool error, under
`on_tool_execution_error`. All policies reject unresolvable paths this way. A path
containing a NUL byte is one example.

Built-in file tools use `arko_agents::utils::resolve_path`. It trims surrounding
whitespace without expanding `~` or `$VAR`, so `~/notes` refers to a directory named
`~`. It joins relative paths to the working directory, makes the path absolute, and
resolves `.` and `..` by name. For example, `link/..` resolves to the working directory.

On Windows, Win32 rules apply. Both `\` and `/` separate components. A drive-relative
path like `C:dir` uses that drive's current directory. Trailing dots and spaces are
removed, but verbatim `\\?\` paths stay as written.

For an `is_path` parameter, custom tools should open the path returned by `resolve_path`.
End-user command tools receive that path. The runtime rejects non-string values.

A path that starts with `~` (`~` alone, `~/...`, and `~\...` on Windows) counts as outside,
because Claude Code's search tools and programs a tool starts may expand it to the home
directory. A link named `~` in the workspace that leads outside is still refused, as below.

The check resolves symbolic links in both the working directory and the path. On
Windows it also resolves junctions, case, and short 8.3 names. It compares canonical
paths component by component, so a link to the working directory, its canonical path,
and its original spelling all give the same result. For example, on macOS `/var`
links to `/private/var`, the location of temporary directories.

For a path that doesn't exist yet, the check resolves the deepest existing parent and
appends the missing names. A trailing separator or final `.` makes no difference.
For example, `link/` and `link` are equivalent.

Tools can interpret the same path differently. `resolve_path` trims the path and
resolves `..` by name from the working directory as given. A program behind a Claude
Code tool might keep whitespace or resolve `..` by name from the canonical current
directory reported by the operating system. If the program leaves `..` to the operating
system, the system follows links before moving up a directory.

A path counts as inside the workspace only if every interpretation puts it inside.
All policies reject unresolvable paths and the following cases:

- A path enters the workspace and leaves through a symbolic link. Examples include
  `link/x` and `link/../x` when `link` points outside. The spelling of the path and
  working directory makes no difference.
- A link in the path has a missing target.
- Some interpretations put the path inside and others outside. For example, ` ../x`
  names a directory ` ..` if the leading space is kept.
- On Windows the check rejects a `\\?\` path that contains `/`. Win32 treats `/` as
  part of a name but other tools treat it as a separator. The check also rejects names
  containing `:` (a file stream). It rejects names Win32 disallows unless they contain
  a control character such as a line break. No file can have a name with a control
  character, so the check uses the containing directory instead.

The check isn't a sandbox. It runs when the runtime admits a call, before the tool opens
the path. It misses links created or changed in between. Waiting for approval can make
that interval long.

The check covers `is_path` parameters and path inputs to Claude Code's file and search
tools. It doesn't cover paths in other arguments, a command's working directory, or how
a program uses the paths it receives. It also excludes files below a search directory
and direct `Tool::execute` calls. The check can't distinguish hard links and bind mounts
from ordinary files and directories.

### Tool errors

`error_recovery_config.on_tool_execution_error` handles a tool that returns an error:

- `InformAgentAndContinue` (the default) reports the error as the call's result and
  emits `ErrorEncountered`. The result is a native error or text in output-based mode.
  Other calls in the response run as usual.
- `PauseAndAwaitApproval` (opt-in) also reports each error as the call's result. It lets
  all other calls finish, including those waiting for approval. The task then pauses
  once for `ApproveErrorRecovery` or `RejectErrorRecovery` regardless of how many calls
  failed. `ErrorEncountered` lists all failures and names the call if only one failed.
  Rejecting recovery fails the task and preserves the turn's results.
- `FailTask` (opt-in) fails the task on the first error. Every skipped call in the
  response still gets a result ("The task failed on an earlier tool error, so this
  call was not run.").

### Custom tools

Implement `Tool` (with the `async-trait` and `serde_json` crates) and register it:

```rust
use arko_agents::{
    TaskContext, Tool, ToolDefinition, ToolError, ToolParameterDefinition, ToolParameterType,
    ToolRegistry, ToolTypeDetails,
};
use async_trait::async_trait;
use serde_json::Value;
use std::{collections::HashMap, sync::Arc};

#[derive(Debug)]
struct WordCount;

#[async_trait]
impl Tool for WordCount {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "word_count".into(),
            description: "Counts the words in a text.".into(),
            output_based_example: None,
            parameters: vec![ToolParameterDefinition {
                name: "text".into(),
                description: "The text to count.".into(),
                param_type: ToolParameterType::String,
                required: true,
                is_path: false,
                flag: None,
                default_value: None,
            }],
            parallel_safe: true,
            read_only: true,
            tool_type_details: ToolTypeDetails::DeveloperDefined,
            raw_json_schema_override: None,
        }
    }

    async fn execute(
        &self,
        _context: &TaskContext<'_>,
        params: HashMap<String, Value>,
    ) -> Result<String, ToolError> {
        let text = params.get("text").and_then(Value::as_str).unwrap_or_default();
        Ok(text.split_whitespace().count().to_string())
    }
}

let mut registry = ToolRegistry::new();
registry.register(Arc::new(WordCount));
// Then add "word_count" to the agent's available_tool_names.
```

The runtime doesn't check arguments against the definition before calling `execute`.
Use `ToolDefinition::validate_params` if the tool needs that check.

- Set `parallel_safe` only if calls can't affect one another, as with reads (see
  [Several calls in one response](#several-calls-in-one-response)). Set `read_only`
  only if the tool changes nothing regardless of its arguments. Claude Code runs
  read-only calls in the same response together (see [Claude Code models](#claude-code-models)).
- Use `uses_host_timeout` to opt out of the agent's time limit. If the tool handles
  its own shutdown, use `interruptible` to prevent `CancelTask` or `SuspendTask` from
  dropping a call in progress (see [Stopping tool calls](#stopping-tool-calls)).
- Use `allow_result_interception` to opt out of interception. Track what reaches the
  conversation with `reset_context` and `observe_context`.
- `bind_runtime` gives a background tool a weak command sender for sending
  `UserCommand::InjectContext` to the task.

`TaskContext::tool_call_id` identifies the call in runtime events and execution
middleware. If a task stopped during a call, `recovery_mode` determines whether the
call can run again. The runtime sets `recovering` when it does (see
[Task snapshots and recovery](#task-snapshots-and-recovery)).

Use `execute_with_output` to return images with a `description` for each. In native
mode the images follow the text inside the call's result. Each description precedes
its image. If the model doesn't accept images in results, arko_ai sends them after all
the turn's results. Each image follows "Image from tool NAME, call ID: DESCRIPTION".
Output-based mode uses the same format after the results' text.

Images bypass interceptors and events. To display them, install a `ToolImageSink` with
`AgentRuntime::with_tool_image_sink`. The sink receives images keyed by the call ID in
the events. `read_file` and MCP tools return PNG, JPEG, GIF, and WebP images this way too.
See [tool images](reference-map.md#tool-images-arko_agents) for size limits, embedded
resources, and Claude Code forwarding.

End-user tools wrap a command without Rust code. Set `tool_type_details` to
`EndUserDefined { command_template }` in a `ToolDefinition` and load it with
`ToolRegistry::load_end_user_tool`. The runtime expands `~` and environment variables
in the template and splits it on whitespace without interpreting quotes.

String parameters without a `flag` follow as positional arguments in order. Next come
flagged strings as `flag value` and true boolean parameters as flags. A boolean accepts
a JSON boolean or the text `true` or `false` in either tool calling mode.

For `is_path` the runtime passes the path checked against the workspace. It resolves
`..` so a symbolic link can't redirect the path. Paths inside the working directory are
relative (`./src/main.rs`, never a verbatim `\\?\` path on Windows). Paths outside are
absolute. This prevents the program from treating the path as an option.

The command runs in the task's working directory without a shell and with empty standard
input. Standard output is the result. A nonzero exit status is a tool error. Dropping
the call kills the process, for example if the runtime aborts during the call.

To call a tool directly from a host or test, build its context with
`TaskContext::new(task_id, agent_name, initial_task_prompt, working_directory)`.
This leaves the call fields unset and supplies a stop signal that never fires. Set
the public fields afterwards or use `with_stop` to set the signal. `TaskContext` is
`#[non_exhaustive]` so the crate can add fields without breaking callers. Outside the
crate you must use `new` rather than a struct literal.

`TaskContext::prompt_cache` gives the cache lifetime and the time of the last request
that used it. A tool can use this to end a wait before the cache expires, as
`terminal_control wait` does.

### Stopping tool calls

Long-running tools can use `TaskContext::stop` to finish work before the task stops.
This `StopSignal` (`arko_agents::stop`) provides `is_stopping()`, `reason()`, and
`stopping().await`. The last resolves when the signal fires:

- The runtime receives `CancelTask` or `SuspendTask` during the call. The reason is
  `Task cancelled.` or `Task suspended.`. By default calls are interruptible and the
  runtime drops them immediately. It waits for non-interruptible calls to finish.
- The host fires the signal it passed to `AgentRuntime::with_stop_signal`. Use
  `StopSource::new()`, `.signal()`, and `.stop(reason)`. An arko_workflows graceful
  stop fires the signal at the start of wrap-up while agents are still running.
  The signal alone doesn't stop the task. It continues until cancelled or suspended.

The signal imposes no time limit. The host and tool can each set a grace period.
A workflow aborts any agent still running after its grace period. Make stops safe to
repeat because recovery handles a partially stopped call like any other (see
[Task snapshots and recovery](#task-snapshots-and-recovery)).

`StopAwareCommand` lets a child process stop cooperatively. The child gets the path to
a file in `ARKO_STOP_FILE`. A script can check for the file between units of work,
save its state, and exit when the file appears.

The timer starts only when the stop signal fires. The runtime creates the file and
gives the child `grace` (10 seconds by default) to exit. On Unix the process group
then receives `SIGTERM` and gets another `terminate_grace` (5 seconds). After that
the runtime kills the process group. Without a stop the child can run indefinitely.

```rust
use arko_agents::{StopAwareCommand, TaskContext, ToolError};
use std::time::Duration;

async fn search(context: &TaskContext<'_>) -> Result<String, ToolError> {
    let mut command = tokio::process::Command::new("python3");
    command.arg("search.py").current_dir(context.current_working_directory);
    let output = StopAwareCommand::new(command)
        .grace(Duration::from_secs(20))
        .output(&context.stop)
        .await
        .map_err(|error| ToolError::ExecutionFailed(error.to_string()))?;
    let stopped = match output.stopped {
        Some(how) => format!(" (stopped: {how:?})"),
        None => String::new(),
    };
    Ok(format!("{}{stopped}", String::from_utf8_lossy(&output.stdout)))
}
```

```python
import os
while work_left():
    do_one_unit()
    if os.path.exists(os.environ["ARKO_STOP_FILE"]):
        save_state()
        break
```

`output` captures stdout and stderr with a null stdin. `status` keeps the command's own
standard streams. `StopAwareOutput::stopped` records how the child exited during a stop:

- `ChildStop::Exited` within the grace period
- `Terminated` by `SIGTERM`
- `Killed` if the runtime had to kill the child

The field is `None` if the child exited without a stop. Use `stop_file(path)` to choose
a path the child can access, for example in a sandbox. By default the runtime uses a
fresh path in the system temporary directory and removes the file afterwards.

On Unix the child leads a new process group. Signals reach descendants unless they
leave the group with `setsid`. During a stop the runtime kills the group once the child
exits. Other platforms skip `SIGTERM` and terminate only the child, so descendants may
outlive it.

Dropping a call kills the child immediately and, on Unix, its process group. This
happens on timeout or cancellation of an interruptible call. To give the child time
to exit even on outright task cancellation, return `false` from `interruptible`.

On Unix the child is outside the terminal's foreground group. The host can still stop
it but Ctrl-C won't reach it. Reading the terminal stops the child with `SIGTTIN` and
the call waits until a stop kills it. When using `status` with a child that might read
stdin, pass a file or use `command_mut().stdin(Stdio::null())`. `output` always uses
null stdin.

Before exiting without unwinding, call `kill_stop_aware_commands()` to kill the process
groups of all `StopAwareCommand` children in this process. `std::process::exit` skips
destructors, so dropping calls won't kill their children in this case. In arko_workflows,
`stop_on_signals` calls this function on the third signal.

### Context that arrives while a call runs

The runtime delivers `UserCommand::InjectContext` updates to the model at the next turn
boundary, after the turn's calls finish. A long wait for agents, messages, or jobs could
delay a note or terminal update. Use `TaskContext::context_arrived` to return early so
the model gets the update with the result.

This `ContextSignal` provides `has_arrived()` and `arrived().await`. It fires for context
received during a call. If context arrived after the model request but before the call
started, the signal fires immediately. Context already in the request doesn't count.
Both runtimes fire the signal, including for arko tools called through Claude Code.
Context reserved for the turn boundary doesn't trigger it (`TurnContextSource::wakes_calls`).

A host can hold updates until the runtime requests them, as workflows do with notes
and agent mail. Implement these `TurnContextSource` methods to notify waiting calls:

- `has_waking_update(task_id)` checks whether the next update should end a wait.
- `has_waking_note(task_id)` checks for a pending note so `ContextSignal::note_waits()`
  can report it. Neither check should consume the update.
- `update_changed(task_id)` returns a future that resolves when the answer may have
  changed. Subscribe to changes before returning the future.

Every call's signal stays set while the source reports a pending update. The runtime
still delivers the context at the turn boundary or, in Claude Code, at the next call's
hook.

Share a `ContextSource` through `AgentRuntime::with_context_source` to use the same
signal for host waits, including questions and tool approvals. Get the signal from
`ContextSource::call_signal` and add turn updates with `ContextSignal::with_updates`.
The signal holds a weak reference to the source. Use `without_updates()` if the call
consumes the context itself, as `wait_for_agents` does with mail. A nested call
(`NestedCalls`) gets a signal that never fires. The outer call decides when to return.

Claude Code receives a note typed by the user as a user message only after all calls
in the current response finish. A later call in the same response sees the signal
immediately if the note is pending. Use `note_waits()` to tell the model when a user
note ended a wait.

When calling a tool directly from a host or test, create a `ContextSource` with
`ContextSource::new()` and assign its `signal()` to `context_arrived`. Call `notify()`
to fire the signal. For a user note, call `set_note_waits(true)` first. The default
signal from `TaskContext::new` never fires.

### Moving calls to the background

Move a long call to the background to let the agent keep working. Implement
`Tool::background_mode` to choose how a tool handles the move.

| `ToolBackground` | What happens | When to use it |
|---|---|---|
| `Never` (the default) | The call stays in the foreground. | Quick calls and calls that must return in the same turn. |
| `Detach` | The runtime moves the call's future to a background job and returns the job ID. It sends the result as a note when the job ends. | Calls that only await a result. `McpTool` and command-template tools use `Detach`. |
| `Own` | `TaskContext::moved` fires. The tool returns shortly afterwards with a description of what happened. | A tool that moves its own work, for example a command running as a terminal job, or a wait that can end immediately. |

A terminal manager runs background jobs and delivers their notes (see
[interactive terminals](interactive-terminals.md#moved-tool-calls)). Pass one to
`AgentRuntime::with_background_jobs(manager)` or, in arko_workflows, to
`WorkflowBuilder::background_jobs(manager)`.

`foreground_calls` lists calls that can move once the execution middleware lets them
run. Calls awaiting approval or a middleware decision aren't listed. Use
`move_to_background(task_id, Some(tool_call_id))` to move one call or pass `None` to
move all eligible calls in a task. To move `Detach` calls automatically after a given
duration, set `set_background_after(Some(after))`. The default `None` disables automatic
moves.

For a `Detach` call the runtime records a result like this:

```text
in the background as job 4d2c1a9b-…, 95.3 s
The user moved this call to the background. It goes on running until it ends or reaches its time limit, 20 minutes from its start. Its result reaches you as a note when it ends. terminal_status shows whether it still runs, and terminal_control waits for it or stops it.
```

The last sentence appears only if the agent has `terminal_status` and `terminal_control`.
For an automatic move, the message explains why ("It ran longer than 10 minutes, so it
moved to the background.") instead of attributing it to the user. A host can match
`terminal::IN_THE_BACKGROUND` at the start of the first line. The middleware's `after`
hook and the result interceptor process the actual result in the background. The note
contains their output.

The host time limit still counts from the start of the call. Until the move,
`TaskContext::stop` follows the turn's stop signal. Afterwards it follows the job's,
so cancelling or suspending the task no longer stops the call. Stop the job with
`terminal_control cancel` or the manager's `stop_for_user` or `shutdown`. The call has
3 seconds to return before the runtime drops its future.

A call that finishes during a move keeps its result. If the turn is already stopping,
the call stays in the foreground.

Only `Own` tools receive the `TaskContext::moved` signal. This `MoveSignal` provides
`is_moved()` and `moved().await`. A wait can end immediately. A tool running a command
as a held terminal job releases it with `TerminalManager::release` and returns the job
ID. The runtime never moves `Own` calls automatically.

Both runtimes handle moves the same way. For arko tools, Claude Code gets the move
result immediately. The agent gets the note with the next call's result or at the end
of the turn. Claude Code's own tools (`Bash`, `Read`) can't move.

When calling a tool directly from a host or test, create a `MoveSource` with
`MoveSource::new()`. Set `TaskContext::moved` to its `signal()` and call `fire()` to
signal a move. The default signal from `TaskContext::new` never fires.

### Result interception and execution middleware

The last two arguments to `run_task` configure result interception and execution
middleware.

`InterceptorConfig` pairs a `ToolResultInterceptor` with an `InterceptionFailurePolicy`.
The interceptor can replace a result before it enters the conversation, for example
with a summary. If interception fails, the policy determines what the agent receives:

- `UseRawResult` (the default) and `RetryThenUseRawResult { max_attempts }` fall back
  to the original result.
- `InformAgent` and `RetryThenInformAgent { max_attempts }` include the original result
  and a note about the failure.

`ToolResult` contains the original output. `ToolResultIntercepted` follows with the
replacement. The audit stream includes both events even if the approval supplies a
message to the agent. The runtime skips interception for `complete_task` and `ask_user`.
For `load_skill`, enable `SkillsConfig::load_skill_interception` to opt in (see
[Skills](#skills)).

`ToolExecutionMiddleware` runs `before` and `after` every execution in both tool calling
modes, including auto-approved calls. The `before` hook can return:

| Decision | Effect |
| --- | --- |
| `Continue` | Runs the tool. |
| `Reject { message_to_agent }` | Rejects the call. |
| `FailTask { reason }` | Rejects the call and fails the task. |
| `CancelTask { reason }` | Rejects the call and ends the task as `Cancelled { reason }`. arko_workflows uses this when a run is cancelled. |
| `PauseTask { message_to_agent, reason }` | Skips the call, returns `message_to_agent` as the result, and leaves the decision to the host. |

When a decision stops the task, the rejected call gets `reason` as its result. Skipped
calls get a result explaining why ("This call was not run: Workflow cancelled.").

With `PauseTask`, the other calls in the batch run first. The task then waits for
error-recovery approval with `Middleware` as the cause and `reason` as the error.
arko_workflows uses this decision when a verifier can't review a completion.

An approval with `custom_tool_output` skips `before` and passes `CallerProvided` to
`after`. If either hook returns an error, the runtime pauses for a host decision after
the other calls in the batch finish. A `before` error skips the call and reports the
hook error. An `after` error preserves the recorded result, so continuing won't run the
tool twice.

### MCP servers

`McpManager::from_config` starts each server in an `McpConfig` as a child process and
discovers its tools, named `mcp__<server>__<tool>`:

```json
{
  "mcpServers": [
    {
      "name": "filesystem",
      "command": "npx",
      "args": ["-y", "@modelcontextprotocol/server-filesystem", "/path/to/files"],
      "env": {}
    }
  ]
}
```

The [hub](#the-mcp-hub-and-the-mcp-tool) also uses `workers` (`true` by default),
`shared` (`false` by default), and `description` (the server's purpose). Set `workers` to
`false` to deny workers access. `McpServerConfig` is `#[non_exhaustive]`, so outside
the crate use `McpServerConfig::new(name, command)`, `with_args`, and `with_env`.

Use `register_tools` to add MCP tools to the registry and `tool_names` to get the names
for `available_tool_names`. MCP tools require native tool calling. The workspace path
policy doesn't apply to them.

Calls run one at a time unless the server marks the tool `readOnlyHint: true`. If a call
stops, times out, or is cancelled with its task before the server answers, the runtime
sends MCP's `notifications/cancelled` so the server can stop working on the request.

`shutdown` closes each connection and gives the server three seconds to exit before
killing it. Dropping the manager kills the servers. Each server runs in its own process
group (a job object on Windows), outside the terminal's foreground group. Ctrl-C in the
terminal doesn't reach it. When the server stops or exits on its own, its descendants
exit too. This includes background programs and servers started through `npx`, `uvx`, or
`sh -c`.

Killing the host outright or calling `std::process::exit` skips destructors. On Windows
the job object still ends the servers. On Unix a server that ignores the closed input
stream can keep running. Before calling `std::process::exit`, call `kill_mcp_servers()`
to kill every server process group in the host process, just as
`kill_stop_aware_commands()` does for commands. This also stops servers still starting
and prevents further starts.

The `log` crate records each line of server stderr at info level with the server name
(`MCP server 'filesystem' stderr: ...`). It doesn't forward that output to the host's
stderr. If a server exits while still in use, the manager logs one warning with the exit
status and last lines of stderr. Subsequent calls to its tools fail under the usual
tool-error policy.

Servers may print their arguments and environment. The log substitutes `${NAME}` for
values of at least 4 characters from these sources:

- The server's `env` and `McpServerConfig::expanded` (the host's `${VAR}` expansions in
  the command, arguments, and environment).
- Inherited variables with names containing `TOKEN`, `KEY`, `SECRET`, `PASSWORD`,
  `CREDENTIAL`, or `AUTH`, or ending in `PASS`. Matching ignores case. For a shared
  server the environment at startup applies.

Agent errors and failure reasons use fixed messages like "it exited with code 1" or
"its program wasn't found". They omit the command and server output.

### The MCP hub and the mcp tool

Use `McpHub` to manage a session's servers while agents run. Agents reach every server
through `McpBridgeTool`, registered as `mcp` (`MCP_TOOL_NAME`). The conversation keeps
the same tool list as servers start, stop, join, or leave. Requests don't need to include
large schemas for every server.

```rust
use arko_agents::mcp::{AllServers, DEFAULT_START_TIMEOUT};
use arko_agents::{McpBridgeTool, McpHub};

let hub = McpHub::new(configs); // a Vec<McpServerConfig>
hub.start_all(DEFAULT_START_TIMEOUT).await;
// The main agent can use every action. Pass your McpChanges as `changes`.
registry.register(Arc::new(McpBridgeTool::lead(hub.clone(), Arc::new(AllServers), changes)));
// Workers can use servers, tools, call, and start on servers allowed by `access`.
let worker_mcp = McpBridgeTool::worker(hub.clone(), access);
// Shut down the servers when the session ends.
hub.shutdown().await;
```

Like any tool, `mcp` must be in the agent's `available_tool_names`.

| Action | What it does |
| --- | --- |
| `servers` | Lists each server's state, tool count, and purpose on one line. The purpose comes from `description` or the first sentence of the server's instructions. |
| `tools` | Lists up to 60 tools, one per line. Use `filter` to narrow the list and `schema` to request full input schemas by name. |
| `call` | Starts the server if needed and runs a tool with `arguments`. Returns the same results as `McpTool`. |
| `start`, `stop` | Starts or stops a server for this hub. |
| `add`, `remove` | Passes the request to the host's `McpChanges` to ask the user, update the entry, and call `McpHub::add` or `remove`. |

`tools` queries the server each time, so the server doesn't need to announce changes.
`call` checks required arguments first. A missing argument or an "invalid params" error
(`-32602`) from the server includes the tool's schema.

`McpAccess::servers_for` limits the servers a run can use (`None` allows all). Workers
can't access servers with `workers: false`. Use `with_note` to add a fixed sentence to
the description, for example to explain where the host saves new entries.

The main agent's `add` passes an `AddServer` to `McpChanges::add` with `command`,
`args`, `env`, `scope` (`project` or `user`), `workers`, `shared`, and `why`. Pass only
variable names in `env`, not values. The host checks the request, asks the user, writes
and records the entry, then calls `McpHub::add`. The agent receives the host's reply.

`remove` takes the server name and `why`. The host decides which servers can be removed.
Even a name unknown to the hub (for example, a server that never started) goes to the
host unless `McpAccess` excludes it for this run.

`servers`, `tools`, and `call` for a tool marked read-only can run alongside other calls
and run again after a crash (`Tool::parallel_safe_for`, `Tool::recovery_mode_for`).
Other calls run alone and their outcome after a crash is in doubt.

For saved conversations that used separate tools, `direct_tools(access)` returns one
per server tool (`mcp__<server>__<tool>`, see `direct_tool_name`). Calls go through the
hub and check `access.servers_for` first, just like `mcp`. `worker_direct_tools(access)`
returns the same definitions but also checks `workers: false` at call time.

With `shared: true`, hubs in one process share a server on a separate runtime if the
command, arguments, and environment match. The match includes the host's environment
and working directory and the program found on `PATH`. The server uses the exact
environment and working directory the host had when it first started the server. If
the host's environment has changed since then, it gets a separate server process.

`stop` and `start` affect only the calling hub. The server and its descendants stop
when the last hub releases it. Cancelling a start before the server answers stops the
process that start created.

A stateful server can mix up sessions. The `shared` parameter of `add` asks the agent
to explain its checks in `why` and enable sharing only after confirming that the server:

- Keeps no state per client or session and holds no browser or open files.
- Uses no per-project paths, environment, or credentials.
- Behaves the same in every session.

### Skills

`SkillManager::load(&skills_config, workspace_root)` reads the `workspace_source`
(relative to `workspace_root`) and any `global_sources` in the agent's `SkillsConfig`.
Each source can set `include` and `exclude` name lists. Set `optional` for a directory
that might not exist yet.

A skill can be any of the following:

- A directory with a `SKILL.md`. Other Markdown files outside `scripts/` are available
  as resources.
- A `.skill` zip bundle with the same layout.
- A single Markdown file other than `README.md`.

YAML front matter sets `name`, `description`, and `auto_load`. It can also set `models`
and `workers` (see [Skills for some models](#skills-for-some-models-and-for-the-main-agent)).
The manager loads identical skills once and adds a numeric suffix to other duplicate
names. It warns and skips invalid skills unless `on_invalid_skill` is `Error`.

To supply skills in memory without writing files, add `EmbeddedSkill::new(name, content)`
entries to `SkillsConfig::embedded`. Include the full `SKILL.md` text with front matter.

```rust
let skills = SkillsConfig {
    embedded: vec![EmbeddedSkill::new(
        "commit-style",
        include_str!("skills/commit-style/SKILL.md"),
    )],
    ..Default::default()
};
```

The manager parses, checks, lists, and loads embedded skills just like folder skills.
`on_invalid_skill` sets the policy for invalid skills. Embedded skills have no resource
files. If you request one, `load_skill` says the skill has none.

Embedded skills load last and have the lowest priority. A folder skill with the same
name replaces a built-in instead of getting a new name, unless the source's `include`
or `exclude` list filters it out. `skill::scan` lists embedded skills last, sets
`SkillScan::embedded`, leaves `path` empty, and names any folder skill that took precedence.

Embedded skills are program code. Saved configurations and tasks omit them, so supply
them again before calling `SkillManager::load` on a saved task. A workflow does this
automatically. Continued, resumed, and recovered runs use the agent's currently registered
embedded skills. For a run reconfigured by the host, this applies only if the skills
configuration is set. `resume_from` ignores embedded skills so changes to built-ins
between versions don't prevent a resume.

Subagents use their own agent configuration rather than the lead's. A workflow enables
`SkillsConfig::subagent` for every new subagent run, even if the host left it off. The
prompt neither lists nor includes skills with `workers: false`. A subagent continued or
recovered from a configuration saved with the flag off keeps its prompt and tool list.
Only the `load_skill` copy of the configuration enables the flag, so the subagent still
can't load those skills.

Call `SkillManager::setup` with the tool registry and `AgentConfig` before `Task::new`
copies the configuration. If there are on-demand skills, setup registers `load_skill`
and adds it to the agent's tools with auto-approval. Pass the returned `SkillPromptContext`
to `run_task`. The system prompt includes auto-loaded skills in full and lists the others
by name and description.

`load_skill` rereads sources on every call so additions, edits, and removals take effect
immediately. The system prompt keeps its original list. A conversation that starts with
no skills gains `load_skill` when a skill appears later, causing a prompt cache miss.
Set `SkillsConfig::offer_when_empty` to register the tool from the start. A missing
`SkillSource` with `optional: true` counts as empty without a warning or error, even
under `InvalidSkillPolicy::Error`.

#### Skills for some models and for the main agent

A skill's front matter can set `models`, one pattern or a list, and `workers: false`.

```yaml
---
name: haiku-tips
description: Reminders for small models.
models: [haiku, "gpt-6*"]
workers: false
---
```

The host lists the model's names in `SkillsConfig::model_names`. Only skills whose
`models` match a name appear in the system prompt or qualify for `auto_load`. Other
skills still load by exact name with `load_skill`, but a "not found" response lists
only matching skills. Omitting `models` or leaving `model_names` empty matches everything.

Patterns match the whole name and ignore case. `*` matches any sequence of characters
and `?` matches one character. A pattern matches only names of its own kind.

| Pattern starts with | Matches names of |
|---|---|
| `cc:` or `claude-code:` | A Claude Code model (`cc:haiku`) |
| `openrouter:` | An OpenRouter slug (`openrouter:anthropic/claude-haiku-5.5`) |
| Anything else | A plain name (model ID or short name) |

For example, `*haiku*` won't match an OpenRouter slug. The host supplies the names in
`model_names` with `cc:` and `openrouter:` prefixes where appropriate. The matcher is
`skill::models_match(patterns, names)`. In YAML, quote patterns that start with `*`.

Set `SkillsConfig::subagent` to exclude skills with `workers: false`. Use `only` to
allow just the listed names. Both filters apply after deduplication, including to
embedded skills, so workers use the same names as the main agent. `only` applies at
load time even when a resumed run gets its embedded skills back. `skill::scan` reports
`models`, `workers`, and `listed` and explains any exclusions.

Use `skill::read_candidate(path)` to check a skill before saving it. It reads a folder,
a `.md` file, or a `.skill` or `.zip` bundle just as the loader does. For a bundle in
memory use `skill::read_bundle(bytes)`. Both return a `LoadedSkill`.

The reader rejects bundles with any of the following:

- An absolute path, `..` path component, or link.
- A `.md` file that isn't UTF-8 text.
- More than 16 MB unpacked, more than 1,000 files, or a bundle larger than 17 MB.
- Local headers that don't match the central directory.

`skill::unpack_bundle(bytes, dest)` runs the same checks and writes every file without
the executable bit. It writes to a hidden folder beside `dest` and renames it to create
`dest`, so failure leaves nothing there. The loader skips a `.skill` bundle in a source
folder as invalid if the headers disagree, a name appears twice, or the bundle exceeds
any of the same size or file-count limits.

By default `load_skill` bypasses result interceptors (including workflow distillers) so
the agent receives the exact instructions. To allow replacements, set
`SkillsConfig::load_skill_interception: Some(policy)`. The `InterceptionFailurePolicy`
controls retries and whether to return the full result alone or with a failure note.
When arko_workflows chains interceptors it applies the policy to each one. The chain
itself reports no failures.

### Interactive terminals

The optional `terminal` module runs background commands in a PTY or with pipes. It
notifies agents of input requests and completed jobs. Monitors can also alert agents
when output matches a pattern or a check's result changes. See
[interactive terminals](interactive-terminals.md).

## Running tasks

A task starts in `TaskState::Pending`. While running, it can be `InProgress`,
`AwaitingToolApproval`, `AwaitingBatchToolApproval`, `AwaitingUserResponse`, or
`AwaitingErrorRecoveryApproval`. An `Interrupted` task can resume. `Completed`, `Failed`,
and `Cancelled { reason }` are terminal states.

`AwaitingErrorRecoveryApproval { error_message, cause, error_kind }` records why the
task paused:

| `ErrorRecoveryCause` | Reason |
| --- | --- |
| `RetriesExhausted { retry_after_ms }` | A retryable request kept failing until recovery ended. When known, `retry_after_ms` gives the delay requested by the provider or scheduled by the runtime. |
| `NonRetryable` | The request, a credential, or the configuration must change. |
| `UnusableResponses` | The runtime reached the attempt limit without a usable response. |
| `UsageLimit { resets_at_unix_ms }` | A usage limit was reached. |
| `Refusal` | The turn was refused. If a refusal fallback was configured, it refused too. |
| `ToolError` | A tool failed under `PauseAndAwaitApproval`. |
| `Monitor` | An opt-in monitor paused the task. |
| `Middleware` | The execution middleware returned `PauseTask` or a hook failed. |
| `BudgetExceeded` | The host held the next model request (see `TurnContextSource::hold_request` below). |
| `Unknown` | The task was saved before causes were recorded. |

Both runtimes emit `TaskStateChanged` with the cause followed by `ErrorEncountered`
with `requires_approval_to_retry`. If the runtime can't apply a command, it emits
another `ErrorEncountered` requiring a decision. The task stays paused. Examples include
`ResolveRefusal` with invalid changes and any `ResolveRefusal` for a Claude Code agent.

If the host sends `RejectErrorRecovery`, `Failed { reason, cause, error_kind }` keeps
the cause of the pause. A workflow's error recovery policy does this for `NonRetryable`,
`Refusal`, and `UnusableResponses`. The host can distinguish a `NonRetryable` failure
without parsing `reason`. For example, restarting after an expired login or bad key
helps only after you fix the credential or configuration. For other failures and older
saved tasks, `cause` is `None` and omitted when saving.

If a classified model-request error ended recovery, `error_kind` records its
`arko_ai::ErrorKind`. Examples include `Authentication` for a lost login, `Billing` for
insufficient credit, and `ContextOverflow` for a request over the model's input limit
(see [Error kinds](arko_ai-guide.md#error-kinds)). `ErrorEncountered` includes the same
field. Rejecting recovery preserves it in the failure. For other pauses and errors,
unclassified errors, and older saved tasks, the value is `None` and omitted when saving.

| Events | Meaning |
| --- | --- |
| `TaskStateChanged` | The task's state changed. |
| `AssistantResponseChunk`, `ReasoningChunk` | Response text and reasoning. `event_throttle_ms` coalesces chunks. |
| `ToolCallInitiated`, `ToolCallFormatted` | A tool call was announced, then parsed. Output-based mode with `simplified_tool_events` off also emits `ToolParamName`, `ToolParamValueChunk`, and `ToolParamEnd`. |
| `ToolCallAwaitingApproval`, `BatchToolCallAwaitingApproval` | The task waits for a command. |
| `UserQuestionsAsked` | When `wait` is true the task waits for `SubmitUserResponse`. Otherwise the agent continues. See [Questions](#questions). |
| `QuestionsClosed` | The agent closed questions with `close_questions`. |
| `MessageToUser` | The agent sent a message and continued working. `tool_call_id` identifies the `message_user` call. With `text_reply_as_message` a plain-text reply has `tool_call_id: None` and has already streamed as `AssistantResponseChunk`. See [Tools](#tools). |
| `ToolResultShortened` | The runtime shortened a result before adding it to the conversation. `reason` identifies the overflow guard, a cap, or overflow recovery. See [Tool result size](#tool-result-size). |
| `ToolResult`, `ToolResultIntercepted`, `ToolRejected`, `UnavailableToolAttempted` | Tool outcomes. `ToolRejected` also covers stopped, held, and unreached calls and those that timed out waiting for approval. Claude Code may withdraw a call or end the session with calls pending. Other cases include calls announced in an output-based turn that can't run them and `complete_task` after a failed or rejected call in the same turn. |
| `ErrorEncountered`, `RetryScheduled`, `UsageLimitReached` | `requires_approval_to_retry` marks a pause. For classified model-request errors, `error_kind` gives the `arko_ai::ErrorKind`. `RetryScheduled` reports the attempt, delay, and elapsed milliseconds. `rate_limit` indicates a wait for a provider rate limit. If recovery counts attempts, `max_attempts` gives the last attempt. The preceding `ErrorEncountered` explains the failure ("The request failed. …", "Rate limited. …", "The provider is over capacity. …", "The response couldn't be used. …"). With the default limit the pause starts with "Gave up after 10 attempts." |
| `ServiceWarning { text }` | Claude Code reported a failed model request ("API Error: Connection lost mid-response."). Display `text` once as a warning separate from the reply. The conversation doesn't keep it. The turn ends with an error containing the same text, followed by `ErrorEncountered` and a retry or pause. Show these as state changes without repeating the warning for that turn. |
| `OutputTokenLimitReached` | The response reached the output-token limit. Text may be incomplete and any unfinished call was dropped. The runtime handles the response as usual. The host can tell the user so they can ask the agent to continue. |
| `RefusalReceived`, `RefusedInput`, `RefusalFallback` | Refusals. |
| `ModelRequestStarted { model, subagent, sizes, bytes_per_token, sent_at }` | Emitted just before each request after any credential refresh, including retries and refusal fallbacks. Claude Code emits it when the response starts. The task records `sent_at` in its latest request on completion. Older saved events have `None`. Use the latest time to track the prompt cache lifetime. `sizes` contains `arko_ai::RequestSizes` or `None` for a Claude Code subagent identified by `subagent`. Use `bytes_per_token` to convert the sizes to tokens. `calibrated_bytes_per_token` uses earlier requests in the conversation or `DEFAULT_BYTES_PER_TOKEN` (3) before the first answer. |
| `StreamedOutputDiscarded { text_bytes, reasoning_bytes }` | Discard the `AssistantResponseChunk` and `ReasoningChunk` text shown since the conversation's own latest `ModelRequestStarted`. The byte counts give the amounts to discard. A failed stream emits this before `ErrorEncountered` and `RetryScheduled`. A retry starts streaming after its own `ModelRequestStarted`. Claude Code also emits this if streaming stops before the response finishes. It may retry without streaming and deliver the full text without another `ModelRequestStarted`. A complete stream ends with `UsageReported` instead. |
| `ImagesUnavailable { reasons }` | At startup, `Task::settle_unavailable_images` replaced images lost to deleted or damaged files with one line each (`(image no longer available: REASON)`). |
| `UsageReported`, `ModelCallUsageReported`, `PlanUsageReported`, `ModelRerouted` | Usage after each model call. A Claude Code subagent's calls carry `ModelCallUsage::subagent`. |
| `CacheEfficiencyReported`, `CacheEfficiencyLow`, `PlanUsageThresholdReached` | Opt-in monitors. |
| `HandoverRequested`, `ConversationHandedOver` | A handover started (the agent was asked for its report), then the conversation was replaced. See [Conversation handover](#conversation-handover). |
| `ConversationCompacted { input_tokens, compacted_tokens }` | Claude Code compacted a Claude Code agent's conversation, with its size before and after. See [Claude Code models](#claude-code-models). |
| `ConversationCutBack { message_index, removed_messages }`, `Reconfigured { chat, tools }` | The host cut the conversation back (`Task::cut_back`) or continued the task under another configuration (`Task::reconfigure`). The runtime doesn't emit them. A host that changes a task this way reports them, as a workflow does before the run's own events. |
| `ContextInjected { ids, bytes }` | A `# Workflow context update` went into the conversation. `bytes` is its size, and `ids` names what it held, as the turn-context source identifies it (below). |
| `TaskStreamEnd` | The run ended. |

In addition to answering a waiting task, you can send these commands while it runs:

| Command | Effect |
| --- | --- |
| `InjectContext { content }` | Queues a context update without changing a stream in progress. |
| `HostDeciding` | Disables `user_command_timeout_seconds` for the current wait while the host decides. Ignored outside a wait. |
| `RequestHandover` | Requests a [handover](#conversation-handover) at the next turn boundary that accepts a user message, even without `AgentConfig::handover`. It doesn't end a wait or affect a handover in progress. An agent configured to compact in Claude Code compacts instead. |
| `CancelTask` | Ends the task as `Cancelled { reason }` with `CANCELLED_BY_USER` ("Task cancelled by user."). Tasks saved as `Failed { reason: "Task cancelled by user." }` by older versions load as `Cancelled`. |
| `SuspendTask` | Stops the runtime and returns the task in its current state so you can save it. |

#### Context updates

At each turn boundary the runtime combines queued injections into a single user message
headed `# Workflow context update`. It preserves send order and includes injections
received during tool calls, approved or not. Before each model request it also asks the
`TurnContextSource` passed to `AgentRuntime::with_turn_context` for context and appends
the answer to that message.

`TurnContextSource::hold_request` can block the request. By default it never does.
If it does, the runtime sends nothing and pauses in `AwaitingErrorRecoveryApproval`
with `cause: BudgetExceeded` regardless of `llm_error_policy`. `ContinueAfterError`
checks again. Approval adds no error note. A workflow uses this to pause agents over
budget. For Claude Code the check runs before each turn and at each message in a turn.
A hold interrupts the turn.

The source's `context_update` returns a
`TurnContext { content, user_content, ids, user_ids, images, marks }`. By default it
uses `turn_context` without IDs. `ids` identifies the items in `content` and `user_ids`
those in `user_content`. The source can also implement `identify` to assign an ID to
each queued `InjectContext` (none by default).

`ContextInjected` reports the IDs for each update added to the conversation. Workflows
use `note:N` for notes, `mail:N` for subagent mail, and `message:<uuid>` for bus messages.
The host can use these IDs to track what each run has read. By default queued injections
trigger `TaskContext::context_arrived` for running calls. Use `wakes_calls` to control
this. Workflow context notices wait until the turn boundary without waking calls.

`TurnContext::marks` gives a high-water mark per name for the items in the update.
As soon as the update enters the task's pending context, `Task::context_marks` records
the highest value for each name. The task saves these values and keeps them through
handovers and compactions. Cutting back clears them. A host can tell what the task
received even after it disappears from the conversation. A workflow uses `notes` to
record the newest note and recover a run's notes.

#### Pending context

Each update stays in `Task::pending_context_injections` from receipt until the
conversation records the last part. Items keep their positions. Each `PendingContext`
stores its number, `PendingKind`, text, host IDs, and how much of the text is already
in the conversation. `Task::context_records` tracks the contents of each context
message by number and ID. Records follow their messages through cuts, refusal fixes,
and omitted steps.

`Task::holding(id)` returns `Recorded`, `Pending`, `NotHeld`, or `Unknown`. For tasks
saved before IDs were recorded (`Task::unidentified_context`), only the text can identify
the context. Use `Task::initial_prompt_ids`, `Task::record_held_ids`, `HandoverSeed::ids`,
and the `ids` of `SubmitUserResponse` to record items in the host's own prompts. After
handover the first message records the seed IDs and the IDs of all items recorded in
full in the old conversation (`Task::recorded_ids`). The report covers those items.

#### Context during a Claude Code turn

`TurnContext::user_content` contains text the user typed, including a workflow's
operator notes. Normally it follows `content` in the same message. During a Claude Code
turn it arrives as a user message through `ClaudeSession::send_human` at the next tool
boundary. Earlier context may still be waiting for later hooks, for example the rest
of a split update. Give `user_content` its own introduction.

User notes retain their order even if a message can't be sent and a note goes through
hooks instead. A note stays pending and blocks later notes until the hook is acknowledged
and the CLI confirms it took the message into the turn. The CLI reports `started` at the
next tool boundary and `completed` only at the end of the turn. If `started` never
arrives, `completed` counts as confirmation. If the CLI cancels the message before
accepting it because the turn stopped before the next model request, the note waits
again in the same position.

Claude Code delivers pending context during a turn through `PostToolUse` hooks. It
replaces hook text over 10,000 characters with a preview and file name. The runtime
therefore limits all text sent through hooks to 9,500 bytes, including report requests
and other denials, regardless of the source or host input.

Each hook takes pending items in order:

- If the item fits, the hook includes it whole. If it would fit in an empty hook but
  not in this one, it waits intact for the next hook.
- Larger items split near a line break at the end of each part when possible. Parts end
  with `(This update goes on in the next one.)` and resume with
  `(Continued from the previous update.)`.
- Items saved as bare text need their full text for identification. They wait intact
  for the next input along with everything behind them.

Hook content stays pending until the CLI reports the call's result. The runtime appends
the hook text and its record after that result and removes the pending items or advances
them to the next part in a single step. A stop or crash before then leaves the items
pending. The next input picks up where the last one left off.

A denial too long for its answer also splits. The runtime saves the remainder and any
approval message with the task before sending the answer. Once the CLI reports the
result, the remainder goes to the front of the pending context.

`TurnContext::images` normally follows the update's text in the same message. Each
`ContextImage { label, image }` places the label before the image. If the update has
to wait, `Task::pending_context_images` holds its images. During a Claude Code turn,
hooks accept only text. The hook delivers the text immediately with a line promising
the images in the next input. At the end of the turn that input includes the images
after `The images an earlier update said would follow.`

#### Waiting, cancelling, and suspending

Use `HostDeciding` while an approval handler runs or the host waits to continue after a
usage limit. The next wait uses the timeout again. To handle every wait yourself, pass
`HostDecisions` set to `true` to `AgentRuntime::with_host_decisions`. This disables
all wait timeouts for the run. A workflow sets it for runs it drives. The task doesn't
save this run-level setting.

`CancelTask` stops running tool calls. Calls still waiting or not yet started get a
result saying they didn't run. `SuspendTask` preserves any awaiting state, pending
calls, and results. When the task resumes it waits for the same command. If the task
was in progress, suspension stops running calls. Results for those calls and unstarted
calls explain what happened ("Call it again if it is still needed."). The task makes
its next request when it resumes.

Dropping a stopped call kills any end-user command it started. If `Tool::interruptible`
returns `false`, cancellation or suspension waits for the call to finish. The runtime
fires `TaskContext::stop` so the tool can shut down (see
[Stopping tool calls](#stopping-tool-calls)).

Even when queued behind context, `CancelTask` and `SuspendTask` stop the task without
another model request. Whenever a task stops, the runtime adds all context received
from the channel to the conversation before returning the task, with these exceptions:

- While waiting for a command, the conversation may need a native call's result
  immediately after that call.
- With an unresolved refusal, a pending fallback must see exactly the refused input.
  `Task::resolve_refusal` also needs that input to be last.
- On completion the model hasn't read the context received during the last turn.

In these cases `Task::pending_context_injections` saves the context with the task. When
the task continues, it receives the saved context before later updates at the first
turn boundary that accepts a user message.

`prepare_for_resumption_from_completed` applies the same `EachUserMessage` environment
details and reminder schedule as an ordinary user message. Pending context is delivered
once at the next safe turn boundary, including file-tree changes, without duplication.

### User images

Both runtimes send a user's images after the text in the same message. Claude Code
receives them as input image blocks.

- For the initial prompt, set `Task::initial_task_images` before the first run. The
  runtime moves them into the first message. `Task::initial_images` returns them
  before or after the move.
- For follow-ups and answers, use `prepare_for_resumption_from_completed_with_images`
  and `prepare_for_resumption_with_user_response_and_images` respectively.
- For context updates, use `TurnContext::images`.

Before sending a user image, call `arko_ai::Model::sendable_image`. It shrinks images
over the provider's limits and explains why an image can't be sent. Workflows do this
automatically. For tool images the runtime uses `ToolOutput::admit_images` and omits
images beyond the request limit with a line explaining why (see
[Tool images and Gemini 3.x](reference-map.md#tool-images-and-gemini-3x-arko_ai)).

### A new configuration

Use `Task::reconfigure(config)` between turns to change the configuration but keep the
model. The task must be pending, completed, or awaiting the user's answer. You can
switch a chat to an agent or back this way.

The next run uses the new tools and replaces the system message. The conversation,
prompt cache key, and usage stay the same. The prefix changes, so the next request
writes the prompt cache again. The task records the change in `Task::reconfigured`.

Claude Code normally sends the prompt it saved on the session's first request. After
reconfiguration the session resumes with the new flags and keeps
`--system-prompt-snapshot off` (`Task::claude_code_prompt_changed`). A new session
after handover records the new prompt.

### Cutting back and branching

`Task::user_turns()` lists messages the host sent in the current conversation. Each
`UserTurn { index, kind, text, images }` has kind `Prompt`, `Message`, or `ContextUpdate`.
The list excludes runtime messages and tool results. `text` omits environment details
and reminders added by the runtime.

To edit or resend a message, call `Task::cut_back(index)`. The task keeps its usage but
discards the selected message and everything after it, including calls, results, context,
and any refusal or handover in progress. The task becomes `Completed` and accepts a
follow-up. Cutting back to `0` makes it `Pending` so it runs from the prompt again.

`Task::branch(index)` makes the same cut in a copy and leaves the original intact. Pass
the conversation length to copy everything. The new task has its own ID and no usage.

For each message, `Task::claude_code_entries` stores the last corresponding entry in the
Claude Code session transcript. A cut resumes at the entry before the cut
(`--resume-session-at`) and resends subsequent host messages. A branch forks the session
(`Task::claude_code_fork_of`, `--fork-session --session-id`).

Claude Code saves a cut or creates a fork only on the first new message. The task keeps
the resume point until the session answers that message. If the CLI exits or the host
crashes first, the next launch retries from the same entry. A fork retries with a new
ID. The runtime rejects cuts that would retain model work without a known transcript
entry, for example work from before entry tracking or a compaction.

#### Saving and resuming

Use `Task::save_to_path` and `Task::load_from_path` to save and load JSON. Running a
returned task continues it. A pending, in-progress, or interrupted task makes its next
model request. A task awaiting a command keeps waiting. Before running a saved task,
use `prepare_for_resumption_with_user_response` to answer an `AwaitingUserResponse`
task or `prepare_for_resumption_from_completed` to add a follow-up to a completed task.

Unlike `SuspendTask`, a command timeout or closed command channel interrupts a wait
without preserving the awaiting state. Each pending approval gets a result explaining
why the call didn't run. `ToolRejected` includes the same reason:

- "Human approval timed out after 60 seconds, so this call was not run. You can call it
  again if it is still needed."
- "The approval wait ended because the host stopped responding, so this call was not run."

The runtime adds those results and the rest of the turn's results to the conversation
so every call has a result and the task can run again. It drops any tool-error pause
waiting for those decisions.

In output-based mode, if a turn pauses or waits for approval of other calls,
`Task::pending_text_tool_results` keeps the results of completed calls. They survive
suspension and saving and reach the model along with the outcome of the wait.

`Task::total_usage()` sums the usage of every model call. `Task::total_usage_cost()` is
what the account is billed. ChatGPT OAuth calls are covered by the subscription and add
zero, while their `UsageInfo::total_cost` keeps the list-price estimate.

## Task snapshots and recovery

Normally the host gets the task back when the run ends. To recover after a host crash,
pass a `TaskSnapshotSink` to `AgentRuntime::with_task_snapshots`. The sink saves the
task at safe points so it can resume from the latest snapshot. arko_workflows does this
for its agents.

The runtime reports changes at these points:

- After adding the model's turn, before running its calls.
- Before each group of tool calls starts and after recording its results.
- At each turn boundary, including pauses and waits.
- After a handover and at the end of a run.

The runtime skips reports if nothing changed. Before starting a group, it records the
calls in `Task::running_tool_calls`. Normally this report must be *durable*. The calls
wait for `TaskSnapshotSink::task_changed(task, true)` to return after saving the task.

Two cases allow the calls to proceed without waiting. A crash before the save would
only repeat the calls or requests for them:

- Every tool in a group uses `ToolRecovery::Rerun` and the host hasn't supplied output.
- A Claude Code agent calls a read-only built-in (`claude_code::READ_ONLY_BUILT_IN_TOOLS`
  lists `Read`, `Glob`, `Grep`, `WebFetch`, `WebSearch`, `TaskOutput`, `LSP`, and `ToolSearch`).

The sink can defer other saves and replace unsaved reports with the latest one. The
runtime logs sink errors and continues. Each call records its result as it finishes in
`pending_native_tool_results` or `pending_text_tool_results`. Snapshots include every
result so far. The final conversation is the same with or without a sink.

An approval decision returns the task to `InProgress` before the approved calls run.
A snapshot taken then won't wait for that decision again. A task saved while awaiting
approval, an answer, or a recovery decision resumes the wait.

On restart the runtime resolves running calls first. `Tool::recovery_mode_for` uses
`recovery_mode` unless the tool chooses per call:

| `ToolRecovery` | What happens on restart |
| --- | --- |
| `InDoubt` (default) | The runtime doesn't repeat the call. The result explains that the task restarted during the call and the tool may have run partly or fully. It asks the agent to check the effects before trying again. |
| `Rerun` | The call runs again unchanged with `TaskContext::recovering` set. This covers `read_file`, `list_files`, `load_skill`, `ask_user`, and MCP tools marked read-only by the server. `message_user` sends the message again. `complete_task` repeats the host's completion checks. |
| `Resume` | The call runs again with `recovering` set and the original `TaskContext::tool_call_id`. The tool can find work started by the first call and return its result. For example, `run_workflow_agent` recovers the agent run it started. |

A call with host-supplied output returns that output again. If a tool is no longer
available, the call is in doubt. Calls that never started get results saying so.
Any pause for the turn's tool errors still applies. Results reach the model as they
would at the end of a turn. Output-based mode adds a note that calls without a result
didn't run. For older tasks saved without running-call records, the runtime answers
native calls missing results as not run before adding any other message.

For Claude Code the runtime records a call before the gate or an approval allows it
and records the result when Claude Code reports it. It keeps the record until the next
model message confirms receipt. After a crash Claude Code marks calls in its transcript
as interrupted without running them. The transcript can omit calls arko already ran.

The resumed session's first message therefore lists each open call's outcome according
to arko's records. The same note follows a Claude Code crash if the host survives:

- Completed calls include the result.
- Arko tools with `Rerun` or `Resume` run again now.
- Other outcomes are unknown. Commands started by built-in tools may still be running.

If a tool call starts a task, store `TaskParent { task_id, tool_call_id }` in
`Task::parent` so a `Resume` tool can find that task. Update the field if the host
resumes the task in a different call. The runtime doesn't read it and older saved tasks
omit it. arko_workflows saves agents this way and recovers them with
`Workflow::recover_agent`. See the [task journal](../arko_workflows/INDEX.md#task-journal-and-recovery).

## Model-call recovery

Use `llm_error_policy` to choose how the runtime handles a failed model request and
`llm_retry_config` to set the timing.

| Policy | Behavior |
| --- | --- |
| `RetryThenPauseAndAwaitApproval { max_attempts }` | The default, with 10 attempts. Retries with backoff. When recovery ends, the task waits in `AwaitingErrorRecoveryApproval`. |
| `RetryThenInformAgent { max_attempts }` | Retries the same way. When recovery ends, the task is returned `Interrupted`. |
| `InformAgentAndContinue` | Retries failed requests until the time budget runs out, without an attempt limit. Retries unusable responses up to 10 times. Returns the task as `Interrupted` when recovery ends. |
| `PauseAndAwaitApproval` | Waits in `AwaitingErrorRecoveryApproval` after the first failure. |

Recovery ends on a nonretryable error or when the attempt limit or time budget runs out.
The first request counts as an attempt. A limit of zero counts as one. By default retry
delays start around 2 seconds and increase to a maximum of 64 seconds. During an outage
the task retries for up to 5 minutes before pausing.

The time budget starts at the first failure in a recovery episode. It limits the waits
between attempts and determines whether another attempt can start. It never cuts off a
request in flight. A request runs until it succeeds or fails or the host cancels or
suspends the task, no matter how long the model spends reasoning.

Once the provider accepts a request, the timer pauses while the response runs. If the
response fails, the timer resumes. This allows retries after a late failure in a long
response while still limiting delays and repeated failures. Any completed response
ends the time budget for that failure.

The runtime distinguishes failed requests from unusable responses:

- For a failed request, it resends the request unchanged without adding a note to the
  conversation. The model didn't cause the failure. Examples include connection errors,
  HTTP 408, 409, or 5xx responses, truncated streams (including a stream idle timeout),
  and errors after streaming starts.
- For an unusable response, it adds a note telling the model what to do and retries
  immediately without backoff. Only the attempt limit applies (10 under
  `InformAgentAndContinue`). Examples include unparseable output-based calls and
  responses without a tool call in either mode. In native mode, `text_reply_as_message`
  and `text_reply_ends_task` can turn text into a message or final reply instead
  (see [Tools](#tools)).

To resolve a pause, send one of these commands:

- `ApproveErrorRecovery { message }` starts a new recovery episode. It adds a note
  describing the previous error and the user's approval, including their message.
- `RejectErrorRecovery { message }` fails the task using the message as the reason if
  provided.
- `ContinueAfterError { note }` lets an unattended host start a new episode. Without a
  note it resends the failed request unchanged, including any pending tool results
  reporting their errors. If supplied, the note appears as runtime text instead of a
  user-approval note.

Running an interrupted task again also starts a new episode.

arko_ai classifies errors with `Error::retry_class()`. Retryable errors include HTTP
408, 409, 429, and 5xx responses, connection failures and timeouts, truncated streams,
stream errors without a permanent code, and responses without a tool call. Invalid
requests, missing provider configuration, authentication failures, and permanent
provider codes (including quota exhaustion and invalid refresh grants) end recovery
immediately.

For classified errors the pause records `Error::kind()` in `error_kind`. An interrupted
task reports it in `ErrorEncountered`. A lost login (`Authentication`) or insufficient
credit (`Billing`) affects every request using the credential. `InvalidRequest` and
`ContextOverflow` can affect a single task. For a request over the model's input limit,
the runtime first tries shrinking and resending it up to twice. See
[Tool result size](#tool-result-size).

| `LLMRetryConfig` field | Default | Meaning |
| --- | --- | --- |
| `initial_delay_ms` | 2,000 | First backoff delay. |
| `max_delay_ms` | 64,000 | Cap of the exponential backoff. |
| `max_elapsed_ms` | 300,000 | Recovery budget from the first failure. It limits the waits between attempts and the decision to try again, never a request in flight. |
| `jitter` | `true` | Each backoff delay is drawn between half and all of its capped value. |
| `rate_limit_retry` | On | Waits for short rate limits and capacity errors. See below. |
| `capacity_retry` | `None` | Opt-in indefinite waits for capacity errors. |
| `usage_limit_policy` | `Pause` | Handling of plan usage limits. |
| `stream_idle_timeout_ms` | `None` | Opt-in. The longest gap between data on a streamed response before it is cut off. See below. |

For example, twenty attempts with indefinite capacity waits:

```rust
use arko_agents::{LLMCapacityRetryConfig, LLMErrorPolicy, LLMRetryConfig};

let builder = builder
    .llm_error_policy(LLMErrorPolicy::RetryThenPauseAndAwaitApproval { max_attempts: 20 })
    .llm_retry_config(LLMRetryConfig {
        capacity_retry: Some(LLMCapacityRetryConfig::default()),
        ..LLMRetryConfig::default()
    });
```

Delays and budgets must be positive and `max_delay_ms` must be at least
`initial_delay_ms`. `Error::retry_after()` reports the delay requested by the provider
in `Retry-After`, rate-limit reset headers, or the error body. The runtime treats this
as a minimum and adds jitter so agents sharing a reset don't retry together. The delay
can exceed `max_delay_ms` but must fit the remaining budget. Otherwise recovery ends
rather than retrying early.

A turn with valid tool calls ends the recovery episode. A token refresh or an injected
context message does not.

### Rate limits and capacity errors

Both `RetryThen*` policies handle short rate limits separately from ordinary recovery.
This covers HTTP 429, `rate_limit_exceeded`, `slow_down`, and other providers' 429 codes.
Unless you set `capacity_retry`, it also covers explicit overload and unavailability
errors.

The runtime waits for the provider's delay plus jitter. Without a delay it backs off
from 1 s to 60 s. It resends the request unchanged until it succeeds, the task is
cancelled or suspended, or the wait limit applies. These retries don't change the
conversation or consume or reset the ordinary attempt limit or time budget. The budget
timer pauses during each wait.

The total wait for rate limits in one recovery episode is capped at `max_wait_ms`
(15 minutes). Reaching the cap ends recovery with `RetriesExhausted`. A rate limit
requesting a longer delay counts as a plan usage limit with that reset. A capacity
error requesting a longer wait uses ordinary recovery.

Use `LLMRateLimitRetryConfig` to set `initial_delay_ms`, `max_delay_ms`, and `max_wait_ms`.
Set `rate_limit_retry: None` (JSON `null`) for ordinary recovery from both kinds of error.

### Indefinite capacity waits

Set `capacity_retry: Some(LLMCapacityRetryConfig::default())` to retry capacity errors
until service resumes under either `RetryThen*` policy. Backoff runs from 30 seconds to
5 minutes with the same provider minimums and jitter but without the ordinary limits.
Success ends the capacity episode. Any other error continues ordinary recovery.
`PauseAndAwaitApproval` still pauses on the first failure.

### Plan usage limits

A ChatGPT plan limit (`usage_limit_reached`) triggers `UsageLimitReached` with the reset
time. The default `UsageLimitPolicy::Pause` ends recovery under every error policy.

To wait instead, set `WaitUntilReset { max_wait_ms }`. Under any error policy the
runtime waits until one second after the reported reset and adds up to 30 seconds if
jitter is enabled. It then resends the request unchanged. You can cancel the wait.
If the provider omits the reset time or the full wait exceeds `max_wait_ms`, recovery
still ends.

### Stream idle timeout

Model requests have no timeout by default. The runtime waits as long as the connection
stays open. Models can reason silently for a long time (over an hour for GPT Pro) and
send nothing until they finish reasoning.

Set `stream_idle_timeout_ms` to stop a streamed response after a gap of that length
without data. This applies arko_ai's `LLMClient::with_stream_idle_timeout` to the
agent's requests. Recovery treats a timeout as a truncated stream and retries the
request. The provider may bill work done before the timeout.

Allow more than the longest silent interval you expect, for example two hours
(7,200,000 ms), to avoid interrupting healthy responses. The timeout limits only gaps
between data. It imposes no overall deadline and isn't sent to the model.

### Streams

The runtime discards output from a failed stream before resending the request unchanged.
If the conversation ends with assistant text (for example after `SuspendTask` during a
stream), the runtime first adds a user message asking the model to continue. Some
providers reject a final assistant turn. Claude 4.6 and later reject prefill.

For each native call announced by `ToolCallInitiated` that never runs, the runtime emits
`ToolRejected`. This covers failed, interrupted, or refused streams and calls missing
from the final response. Model recovery never reruns a tool call. Failed streams can
consume provider tokens without reporting usage.

### ChatGPT OAuth

An OpenAI request uses [`Model::openai_route`](../arko_ai/src/model.rs) or the client's
default route at the start of the request. A change to the default applies to the next
request. The current request keeps the same route for credential refresh, limits, and
every retry. A model without a route needs a default or the request fails before sending.

Before each OpenAI request sent with the ChatGPT login, the runtime refreshes ChatGPT OAuth
credentials that expire within five minutes. The refresh makes at most one token request,
under the same attempt and elapsed limits as model requests, and a failed refresh is
recovered like a failed request. A request rejected with HTTP 401 `token_expired` is
refreshed and resent once by arko_ai. With credentials from a Codex `auth.json`, build the
client with `LLMClient::with_codex_auth_file`, so that every refresh re-reads the file
first and rotated tokens are saved to it at once. See
[ChatGPT OAuth credentials](arko_ai-guide.md#chatgpt-oauth-credentials).
The example CLI's `--openai-auth-json` does this.

`CancelTask`, `SuspendTask`, and closing the command channel interrupt recovery waits and
requests in flight.

## Monitoring

Each ChatGPT OAuth call reports the plan's usage windows from the backend's `x-codex-*`
headers in `ModelCallUsage::plan_usage` and a `PlanUsageReported` event. If a different
model serves the request, `ModelRerouted` identifies both models. This can happen with
an OpenRouter fallback, router, or alias, or a ChatGPT backend reroute.

Use `AgentConfig::monitoring` to enable either monitor:

- `plan_usage: Some(PlanUsageThreshold { percent, action })` checks the latest report
  before each request. When usage in the most-used window reaches or exceeds `percent`,
  `PlanUsageThresholdReached` fires once per window and reset. `PlanUsageAction::Pause`
  pauses once. `SlowDown { delay_ms }` waits before each request while usage stays
  that high. Context received during the wait goes into the same request as a second
  context update.

  `Task::plan_usage_threshold_reported` saves the reported window so a resumed task
  won't report it again. The runtime ignores reports for windows that have since reset.
- `cache: Some(CacheMonitorConfig::default())` emits `CacheEfficiencyReported` after
  each call. Efficiency is the cache read count divided by the maximum possible read
  count (the smaller of the previous and current input sizes). The event reports the
  ratio for this call and over the last `window_calls` (5) calls.

  The monitor skips the first `warmup_calls` (2) calls, calls without cache figures,
  and calls to the refusal fallback. After `window_calls` eligible calls, a rolling
  efficiency below `warn_below` (0.5) triggers `CacheEfficiencyLow` once until efficiency
  recovers. Set `pause_below` to pause before the next request too.

A monitor pause waits in `AwaitingErrorRecoveryApproval` under the pausing error policies
and returns the task `Interrupted` under the others. Approving it continues without an
error note. A message given with the approval is added as a user message.

### Choosing a plan-usage action

Neither action saves usage. The same request counts equally against the plan whenever
you send it. To decide whether to continue as the limit approaches, compare the window
reset time in `PlanUsageThresholdReached` with the prompt cache lifetime. Once the
cache expires, the next request reads the whole context as uncached input. The extra
usage compared with cached input outweighs any savings from waiting.

Get the lifetime from `arko_ai::prompt_cache::prompt_cache_lifetime` or
`LLMClient::prompt_cache_lifetime`:

| Provider | Lifetime |
| --- | --- |
| Anthropic | 5 minutes by default. 1 hour with `AnthropicCacheTtl::OneHour` or `long_prompt_cache`. |
| OpenAI GPT-5.6 and later with an API key | 30 minutes by default. 12 hours with `long_prompt_cache`. |
| Earlier OpenAI models with an API key | A conservative 5 minutes. |
| ChatGPT OAuth | 30 minutes. |
| Claude Code | The requested TTL if set. Otherwise Claude Code chooses 1 hour on a Claude subscription within its usage limits and 5 minutes with an API key. |

Claude Code subagents (`Agent` tool) and helper requests always cache for 5 minutes.
A pause longer than about 4½ minutes loses their caches regardless of the main
conversation's TTL.

### When a conversation's cache expires

`Task::latest_request` saves a `RequestRecord` for the current conversation's last
completed request. Use it to estimate prompt cache cost and expiry even after a run
ends or you reload a task. In arko_workflows, `TaskInfo::latest_request` provides the
same information without loading the task.

`RequestRecord::Latest` holds a `LatestRequest` with the send time (`sent_at`) and input
counts (`input_tokens`, `cached_tokens`, and `cache_write_tokens`). For Claude Code,
`cache_lifetime()` gives the lifetime observed in the latest cache write.

The cache expires around `sent_at` plus the lifetime. `sent_at` comes from
`ModelRequestStarted`. In arko's own runtime that's just before the provider call after
any credential refresh. Claude Code sends its own requests, so the timestamp comes
from the first streamed token. Allow a margin of a few seconds for that delay.

Failed requests, streams abandoned by Claude Code, requests to the refusal fallback,
and Claude Code subagent requests leave the record unchanged.

`RequestRecord::NoRequest` means nothing is cached. This applies to new tasks and after
a handover, compaction, cut, or branch until the next request completes. For tasks saved
before this record existed, `RequestRecord::Unrecorded` means the cache state is unknown.

### Keeping a cache warm

To refresh a waiting task's cache, call
`AgentRuntime::refresh_prompt_cache(task, registry, skill_prompt_context)`. It sends the
next request (system prompt, tools, conversation) with a short ping asking for one word.
The output limit is one token on Anthropic and 16 on OpenAI (the minimum). The ChatGPT
backend has no cap. The runtime discards the reply and returns a `CacheRefresh` with
usage and the output limit. It adds nothing to the task.

A task awaiting approval may have calls without results. A message can't follow those
calls, so the runtime resends the last request unchanged (`resent_last_request`). If the
provider rejects the output limit, the runtime records the error in `refused_cap` and
retries once with 1,024 tokens. Thinking settings stay unchanged so the refresh can
read the cached conversation. Claude Code pings an unsaved fork of the session
(`--fork-session --no-session-persistence`).

These cases return `arko_ai::Error::UnsupportedFeature`:

- Gemini or Antigravity.
- Non-Anthropic models on OpenRouter.
- Anthropic models on OpenRouter with reasoning enabled. OpenRouter derives the thinking
  budget from the output limit.
- A manual Anthropic thinking budget.
- A task that hasn't sent a request with its current prompt.

To check a route with live requests, set its API key and run
`cargo test -p arko_agents keep_warm_live -- --ignored`.

| Situation | Action | Cache effect |
| --- | --- | --- |
| The reset is far off | `Pause`, so the rest of the window isn't spent before someone decides | The request that resumes after the cache expired reads the context uncached, once |
| The reset is close | Keep going, with `UsageLimitPolicy::WaitUntilReset` to wait out the limit if it's reached first | One uncached read once a long wait ends |
| The reset is close and the task shouldn't stop | `SlowDown { delay_ms }`, to stretch what is left until the reset | None while `delay_ms` stays well under the cache lifetime |

`SlowDown` spreads the same usage over more time. It helps only if the window resets
before the remaining usage runs out. A delay as long as the cache lifetime causes a
cache miss on every subsequent request and uses up the window faster than no delay.
The runtime warns once per run if the delay comes within 30 seconds of the lifetime.
For Claude Code agents with `Agent` or `Task` it uses the subagents' 5-minute lifetime.

## Claude Code models

For a Claude Code model, `AgentRuntime::run_task` starts a session in the user's
installed CLI under its current login instead of sending requests through `LLMClient`
(see [Claude Code](arko_ai-guide.md#claude-code)). The provider determines the runtime.
Claude Code runs the agent loop. The host uses the same task, events, commands,
approvals, and handovers as for any agent.

The runtime streams the reply and thinking a few tokens at a time as
`AssistantResponseChunk` and `ReasoningChunk` events from Claude Code's partial messages.
Subagent streams stay separate. A failed request that Claude Code retries triggers
`ErrorEncountered` without a decision, then `RetryScheduled` with the attempt number,
delay, rate-limit flag, and maximum retries.

```rust
use arko_agents::{ClaudeCodeSettings, ClaudeCodeTools};

let config = AgentConfig::builder(id, name, AgentLLMConfig {
    model: Model::claude_code(Model::anthropic_claude_opus_5_5()),
    generation_config: GenerationConfig::default()
        .with_reasoning(ReasoningConfig::AnthropicAdaptive {
            effort: Some(AnthropicReasoningEffort::High),
        }),
})
// ...
.tool_config(AgentToolConfig {
    // Offer Claude Code's tools alongside the agent's arko tools.
    available_tool_names: ClaudeCodeTools::editing(),
    ..AgentToolConfig::default()
})
.claude_code(ClaudeCodeSettings::default())
.build()?;
```

### Tools

The in-process MCP server `arko` exposes the agent's tools as `mcp__arko__<name>`.
The system prompt explains this naming. Examples include `complete_task`, `ask_user`,
`message_user`, a workflow's `send_message`, and custom tools. Claude Code reaches a
hub's servers through `mcp__arko__mcp`. The usual execution middleware, result
interception, and time limits apply. After a stop, `Tool::recovery_mode_for` determines
how to recover each call.

Tools marked `read_only` get the MCP annotation `readOnlyHint`. Claude Code runs calls
to these tools in the same response concurrently. They include:

- `read_file`, `list_files`, `load_skill`, and `terminal_status`.
- A workflow's `read_memory`, `list_memories`, `list_recipients`, and `list_agents`.
- MCP tools marked read-only by their servers.

With `text_reply_as_message` enabled, a turn ending without `complete_task` sends the
final text as `MessageToUser` before the runtime's note. With `text_reply_ends_task`
enabled, the final text completes the task and `complete_task` isn't available.
Interrupted turns don't count as replies. Neither do turns Claude Code ends on request
for a handover report, `/compact`, or an `ask_user` call that waits. A nonblocking
`ask_user` call with `async_questions` returns the IDs immediately and the turn continues.

Claude Code offers built-in tools only if `available_tool_names` lists them. Examples
from `claude_code::BUILT_IN_TOOLS` include `Read`, `Edit`, `Bash`, `Grep`, and `WebFetch`.
Use `ClaudeCodeTools::{read_only, editing, shell, web, all}` for common sets. Any name
that doesn't identify an arko tool counts as a built-in, so you can also list tools
added in newer CLI versions.

### The gate

The runtime handles a `PreToolUse` hook before every built-in or arko call:

| Setting | Applies to built-ins | Notes |
| --- | --- | --- |
| Offered tools | Yes | A tool not listed is refused with a result saying it's not available |
| `auto_approve_tool_use` and approvals | Yes | A permission request waits for `ApproveToolUse` or `RejectToolUse` (`ToolCallAwaitingApproval`, `AwaitingToolApproval`). The usual `user_command_timeout_seconds` and `HostDecisions` settings apply. `custom_tool_output` supplies the result instead of running the tool. `message_to_agent` accompanies the result. |
| Workspace path policy | Yes | Covers the path inputs of `Read`, `Write`, `Edit`, `MultiEdit`, `NotebookEdit`, `Glob`, and `Grep` (`claude_code::built_in_path_parameters`). |
| Execution middleware | Yes | Runs `before` in the gate and `after` following execution. Rejection, pause, failure, and cancellation work as for any call. |
| Terminal command guard | `Bash`, `PowerShell` | Commands must pass [`CommandGuard`](interactive-terminals.md) for the working directory. Each `Bash` call starts there. Arko sets `CLAUDE_BASH_MAINTAIN_PROJECT_WORKING_DIR=1` unless `ClaudeCodeSettings::env` overrides it. Use `ClaudeCodeSettings::{allow_commands_outside_workspace, allowed_command_paths, dangerously_allow_all_commands}` to opt in to broader access. `ClaudeCodeSettings::command_rules` sets [command rules](interactive-terminals.md#command-rules) like read-only git. The default is no rules. |
| Result interception | No | Claude Code produces a built-in's output. A workflow rejects a distiller aimed at one |
| `tool_timeout_seconds`, `parallel_safe` | No | Claude Code runs its built-ins. `validate` rejects these settings for them |
| `ToolErrorPolicy` | Arko tools only | A built-in's failure (a command that exits non-zero, say) is its result |

`AskUserQuestion`, `ExitPlanMode`, and `EnterPlanMode` can't be offered (they would bypass
the host, so ask with `ask_user`). Claude Code shows a refused call to the model as
`PreToolUse:<tool> hook error: <reason>`, so the gate's reasons say who refused it and why
(`arko did not run this Read call: …`). A call held for the handover report says it isn't
an error.

### Sessions

Use `ClaudeCodeSettings` to configure the CLI:

- `cli_path` selects the program. Use `cli_args` when running it through an interpreter.
  Set environment variables in `env`.
- By default the runtime appends the agent's system prompt to Claude Code's. Set
  `replace_system_prompt` to replace Claude Code's prompt instead.
- `setting_sources` selects the user's settings files to load. The default loads none
  and uses `--strict-mcp-config` for consistent behaviour across machines.

The effort in an `Anthropic` or `AnthropicAdaptive` reasoning configuration sets
`--effort`. `anthropic_fast_mode` controls Claude Code's fast mode. `anthropic_cache_ttl`
or `long_prompt_cache` sets `promptCacheTtl` for the main conversation (1 hour or 5
minutes). Otherwise Claude Code caches for 1 hour on a Claude subscription within its
usage limits and 5 minutes on an API key.

Subagents (`Agent` tool) and helper requests always cache for 5 minutes. A pause longer
than about 4½ minutes loses their caches even if the main conversation caches for an
hour. This can happen while waiting for an `ask_user` answer, approval, error-recovery
decision, `SlowDown` delay, or paused workflow.

`UsageInfo::cache_write_1h_tokens` records 1-hour cache writes. The list-price estimate
uses the 1-hour write rate. On a subscription the writes count against plan usage but
incur no separate charge. For per-token billing (an API key, cloud credits, or a
host-managed provider), set `ClaudeCodeSettings::metered_billing`. Each call's
list-price estimate then counts as billed cost against workflow budgets.

The session stays open while the task is in progress. Waiting for an `ask_user` answer
or an error-recovery decision closes it. The task resumes it through
`Task::claude_code_session` when work continues. By default a turn without `complete_task`
gets a note asking the model to continue or complete the task. After 10 consecutive
such turns the task is interrupted.

If the CLI exits or Claude Code exhausts its retries, the error policy determines what
happens next. Pausing policies pause with `RetriesExhausted` or `NonRetryable` if the
CLI can't start. Other policies return `Interrupted`. `ContinueAfterError` and
`ApproveErrorRecovery` resume the session.

### Context and usage

`InjectContext` and updates from the turn-context source reach the model with the next
tool result (`PostToolUse`) or the next message. `TurnContext::user_content` arrives
at the same point as a user message. The task records the update after the result under
`# Workflow context update`. Its conversation mirrors the session's task messages,
model text, calls, and results for the host. It excludes subagent messages.

The runtime records usage per request from the final `message_delta` stream event.
Total input adds Anthropic's separate counts for uncached input, cache reads, and cache
writes. Output includes thinking. By default the subscription covers each call and the
cost is an estimate at list prices.

### Monitors and limits

Claude Code's `rate_limit_event` triggers `PlanUsageReported`. The report uses the
five-hour window as primary and the seven-day window as secondary. It applies to
subsequent requests and the plan-usage threshold. `PlanUsage::extra_usage` includes
the event's extra usage flags.

At the start of each turn (each message in a chat), the runtime calls `get_usage`
without waiting. A rate-limit event triggers another call if the last one was over five
minutes ago. When a turn ends with plan usage reported, the runtime requests one last
update and waits up to a second for it unless the task has already completed.

The reply adds the monthly limit, credits used, currency, and decimal places to later
reports. If it arrives after an event, it also produces its own report. Without a reply
only the flags remain.

`Pause` interrupts the turn and pauses the task as a monitor. While usage exceeds the
threshold, `SlowDown` delays each tool call and thus the next request. Cancellation or
suspension ends the delay immediately.

A turn that fails while Claude Code reports a reached plan limit pauses with
`ErrorRecoveryCause::UsageLimit` and the reset time (`UsageLimitReached`). Automatic
workflow recovery waits for the reset. Under `UsageLimitPolicy::WaitUntilReset` the
runtime waits and resumes the session if the delay fits `max_wait_ms`. The cache
monitor evaluates requests from the main conversation.

### Errors

Under a pausing policy, a missing CLI or one that exits at startup pauses the task with
`ErrorRecoveryCause::NonRetryable`. The same applies when a turn ends with an error
that retrying can't fix. The runtime classifies these errors with
`arko_ai::ErrorKind::from_claude_code` and records the kind with the pause:

- `Authentication` means the CLI isn't signed in or the login expired or was revoked.
  Claude Code can start without a login. The first turn then returns an API error with
  `error` set to `authentication_failed` or a result with `api_error_status` 401.
- `Billing` means the account can't be billed (`billing_error`, `account_on_hold`, or
  HTTP 402).
- `Permission` means the organization or plan doesn't allow the request
  (`oauth_org_not_allowed` or HTTP 403).

Under a pausing policy, other session failures pause with `RetriesExhausted`
(`UsageLimit` at a plan limit). Examples include a CLI exit or a turn that fails
despite Claude Code's retries.

Both runtimes report a state change and then `ErrorEncountered` for the host to
answer on every pause. A turn can end in a pause after a tool error under
`PauseAndAwaitApproval`, a completion the verifier couldn't review, or `PauseTask`
from the middleware.

Workflow error recovery depends on the cause. Under `ErrorRecoveryPolicy::Automatic`,
the run fails if the session can't start, sign in, bill the account, or make the
request, or if a refusal stands. `TaskState::Failed` records the cause and kind. For
other session failures the workflow resumes the session after the policy's wait.

### Refusals

By default Claude Code retries a refused request on a fallback model of its choice.
The runtime emits `RefusalReceived` followed by `RefusalFallback`. A model switch for
availability triggers `ModelRerouted` instead. Claude Code keeps the fallback for the
rest of the session. For example, it may switch from Opus 5.5 to Opus 4.8 after a
`cyber` classifier refusal. Each `ModelCallUsage` names the serving model and the
list-price estimate uses that model's prices. A handover starts a new session with
the configured model.

The refused call's `ModelCallUsage` records `stop_reason` as `"refusal"` and includes
the API's `stop_details`. If Claude Code's message omits the explanation,
`RefusalReceived` uses those details.

If Claude Code doesn't retry, the runtime emits `RefusalReceived`. With a Claude Code
model configured as `refusal_fallback`, the session switches to it with `set_model`,
asks it to continue for one turn, and switches back. A refusal on that turn stands.
Without a fallback, pausing policies pause with `ErrorRecoveryCause::Refusal`.

The refused request stays in Claude Code's conversation. `ResolveRefusal` doesn't
apply and triggers another `ErrorEncountered` requiring a decision. The task keeps
waiting.

### Handovers

With `handover` enabled, the runtime checks each main conversation request against the
threshold as Claude Code reports it. At the threshold the runtime rejects the next tool
call and returns the report request as its result. If the turn ends first, it sends
the request as a message. The agent's text for that turn becomes the report. A fresh
session starts from the seed and report. Claude Code auto-compaction is disabled
(`autoCompactEnabled: false`) so it can't replace the conversation first.

If a turn exceeds the model's input limit, handover omits the last step as in arko's
own runtime. The session resumes at the message ending the last answered request
(`--resume-session-at`). The report request starts with `STEP_LEFT_OUT`. This happens
only once per handover. If that request also exceeds the limit, the error ends the run.

### Compaction

Set `HandoverConfig::compact_in_claude_code` to compact instead of handing over at the
same threshold or on `RequestHandover`. At the threshold the runtime holds the next tool
call, interrupts the turn, and sends `/compact`. The agent continues in the same session
from Claude Code's summary. A message lists the held calls and asks the agent to continue.

If the previous turn ended above the threshold or a request arrived between sessions,
compaction runs at the next session start before new input. A turn that exceeds the
input limit triggers immediate compaction. If `/compact` ends without `compact_boundary`,
the runtime hands over instead. If the report request also exceeds the limit, it omits
the last step as above.

`ConversationCompacted` reports the size before and after each compaction, whether
initiated by the runtime or Claude Code. The task keeps all messages. Tools observing
the conversation start over and the cache monitor evaluates only the compacted
conversation. `HandoverHook::on_compaction` can restore context with the next input.
arko_workflows uses it to restore standing notes.

#### Moving the workspace

`Task::move_to` leaves the session in its original directory so Claude Code can find it.
The CLI gets the new directory through `--add-dir`. The runtime redirects built-in tool
calls there and applies the command guard and path policy in the new directory.

- `Bash` commands start with `cd` into the new directory (`Set-Location` for `PowerShell`).
  `Glob` and `Grep` default to searching it and resolve relative `path` values against
  it. The runtime passes the changes in `updatedInput` in the `PreToolUse` reply or in
  the approval if one is required. The host sees the original calls.
- Before the hook runs, Claude Code resolves `file_path` for `Read`, `Edit`, and `Write`
  and `notebook_path` for `NotebookEdit` against the session directory. For paths under
  that directory but outside the workspace, the runtime substitutes the task directory
  and preserves the remaining components as written. The path policy, host, and CLI all
  see the mapped path. Paths already inside the workspace stay unchanged.

The directory match resolves links just like the path policy. A link to the session
directory counts as that directory, as do case variants and a `\\?\` prefix on Windows.

`examples/claude_code_agent.rs` runs an agent with Claude Code's read-only tools and
prints calls, usage, and handovers. Pass `--compact` to compact at the threshold instead.

`examples/claude_code_move.rs` moves a task after its first run and prints where `Bash`,
`Glob`, `Grep`, and `Read` run, then where the framework's `terminal_start` runs. On Windows
it adds `PowerShell` and runs `terminal_start` with cmd.exe and PowerShell. With `--ask`,
each call waits for approval.

Both examples use the CLI's login and count against plan usage. Tests use a scripted
fake CLI (`tests/fixtures/fake_claude_agent.py`). They require Python 3. Set
`ARKO_TEST_PYTHON` to choose the interpreter.

## Conversation handover

As a conversation grows, costs rise and response quality can suffer. A handover starts
a fresh conversation from the task and a report written by the agent. The task keeps
its ID, state, budget, and usage history. A host addressing the agent by name or task ID
sees no restart.

```rust
use arko_agents::HandoverConfig;

let config = AgentConfig::builder(id, name, llm_config)
    // ...
    // The lower threshold takes precedence.
    .handover(HandoverConfig {
        at_input_tokens: Some(200_000),
        at_context_fraction: Some(0.4),
        report_request: None,
        compact_in_claude_code: false,
    })
    .build()?;
```

### The request

Before each model request the runtime estimates the input size. Handover starts when
the estimate reaches the lower of `at_input_tokens` and `at_context_fraction` of the
model's input limit. The runtime ignores the fraction if the limit is unknown. A host
can also request handover with `UserCommand::RequestHandover`.

If the conversation's first request was already over the threshold, a fresh conversation
would start over it too. The runtime logs one warning and skips automatic handover.

The estimate starts with the latest request's reported input. The runtime adds the
reply (at least its reported output tokens) and the turn's tool results. It uses the
[overflow guard](#tool-result-size)'s bytes-per-token ratio calibrated from the task's
requests, not the guard's lower bound of one token per 10 bytes. If the results push
the conversation over the threshold, handover starts before the request that would
include them. `HandoverRequested` and the handover record use the latest request's
reported input. Claude Code checks that reported count directly.

The runtime waits for a boundary that accepts a user message. It skips requests with
outstanding tool results and refusal fallback requests. It then adds a user message
asking for the report and emits `HandoverRequested`. The default request is
`DEFAULT_REPORT_REQUEST` for agents with `handover_report` and `DEFAULT_TEXT_REPORT_REQUEST`
for agents that reply in text. Set `report_request` to override either. The maximum is
`MAX_REPORT_REQUEST_BYTES` (8,000 bytes) so the request fits a Claude Code hook.

### The report turn

With native tool calling and `handover` enabled, the agent gets `handover_report` from
the first request. It passes the report in the `report` argument, so it can still follow
instructions to call a tool in every response. Output-based agents, Claude Code agents,
and agents responding to a host request without `handover` configured use plain text.

The request asks the agent to describe:

- The task, work done, evidence, and decisions.
- Where it stopped and what to do next.
- What it's waiting for and from whom, including answers to questions.
- Every message it hasn't fully answered and the reply it intended to send.

From that point on, `Task::pending_context_injections` holds incoming context for the
fresh conversation. This includes injected context, turn-context updates, and file-tree
changes. The agent can then read any messages needing replies in full after handover.

The runtime rejects other tool calls with a reminder that the report is due, except
`complete_task` so a finished task can complete instead. If an agent with the tool
replies without a call, or another agent replies without text, the runtime adds a note
and keeps the report request open. It rejects `handover_report` calls without a report
or when none is due. The tool list stays the same to preserve the cache prefix.

`HandoverRequest::report` stores a report submitted by tool until the next turn boundary
after the results arrive. If the task stops in between, it hands over when it resumes.

### The fresh conversation

`Task::start_fresh_conversation` clears the messages and associated state, including
runtime-message indices, refused input, ChatGPT turn state, and the user-message count.
It keeps the system prompt, pending context injections, and usage.

The first message contains:

1. The seed text as a task prompt with initial environment details and reminder. The
   default seed uses `initial_task_prompt`.
2. `# Handover report`, a sentence explaining that the conversation was replaced, and
   the report itself.
3. The task's images (`Task::initial_images`).

The runtime resets conversation tracking. Tools start over with `Tool::reset_context`,
the file tree goes out in full again, and the cache monitor evaluates only calls in the
fresh conversation (`Task::conversation_usage_start`). The first call has no input delta.
`ConversationHandedOver` includes the report. `Task::handovers` stores a
`HandoverRecord { at, input_tokens, replaced_messages, report }` for each handover.

`Task::initial_task_prompt` is not changed. A task saved during the report turn keeps
`Task::handover_requested` and hands over when it runs again. Continuing a completed task
clears it.

### Chats

A chat (`AgentToolConfig::chat`, see [Tool calling modes](#tool-calling-modes)) writes
its report in plain text. It gets no tools, not even `handover_report` with `handover`
enabled. `HandoverConfig::chat_report_request` uses `report_request` or
`DEFAULT_CHAT_REPORT_REQUEST`. The default asks for a summary that leaves the user's
latest message unanswered.

The fresh conversation starts with that message rather than the task's original prompt.
`HandoverSeed::for_chat` repeats the user's messages since the model's last reply
(`handover::unanswered_user_messages`), followed by the summary. Their images go in the
same first message. The model uses the summary to answer the user and the reply ends
the task as usual. The workflow engine's hook works the same way.

The host can configure `handover` with a threshold, supply a `HandoverThreshold`, or
send `UserCommand::RequestHandover`. A Claude Code chat ends each turn with a reply
and no tool call, so it can't receive a report request during the turn. It writes the
summary at the start of the next run before receiving the host's new message. The fresh
session receives and answers that message.

### Hosts

Pass a `HandoverHook` to `AgentRuntime::with_handover_hook`. The arko_workflows engine
uses all three hooks for every agent it runs:

- `on_handover(task, report)` runs while the task still holds the old conversation.
  It returns a `HandoverSeed { task_prompt, context, ids }` for the fresh conversation
  (default `HandoverSeed::for_task`). Use it to update records of delivered messages
  and files read, restate the task without material covered by the report, or add
  context after the report.
- `on_compaction(task)` runs after Claude Code compacts the conversation. It returns
  context to restore with the agent's next input.
- `handover_config(task)` can replace an older saved configuration with a new one
  using the same model. The task keeps it. The new tools and system prompt apply from
  the first request in the fresh conversation, when the prompt cache is rewritten
  anyway.

If the skills change, the runtime reloads them and updates `load_skill` and the skills
section of the prompt. A configuration without skills gets neither. The runtime warns
and skips an invalid configuration, one with a different model, or one whose skills
fail to load.

#### Requesting only a report

Use `Task::request_report(request)` to get a report without handing over, for example
before continuing in another conversation with a different model. The task must be
completed, awaiting the user's answer, or cancelled. The runtime resolves any open turn
first. It treats calls in progress when the task stopped as in doubt instead of running
them again.

The next run sends `request` (at most `MAX_REPORT_REQUEST_BYTES`). The default is
`DEFAULT_REPORT_ONLY_REQUEST` or `DEFAULT_TEXT_REPORT_ONLY_REQUEST` for a text reply.
The runtime rejects every other call, including `complete_task`, until the report
arrives. The task then completes with the report as its summary. The conversation keeps
the request and report. New context waits for the next run.

Neither runtime waits for a plan usage reset during a report-only request. If an error
ends the request, the task pauses for error-recovery approval regardless of
`LLMErrorPolicy` so the host gets the cause.

Claude Code writes the report in a session fork. The task continues in the fork even
when configured for Claude Code compaction. The original session stays intact in case
the host restores the task. Claude Code cleans up the fork like any other transcript
after `cleanupPeriodDays` in the user's settings (30 days by default). Runtime sessions
start with `--setting-sources=` and skip cleanup. A later Claude Code process that reads
the user's settings performs it.

#### Changing the threshold

`AgentRuntime::with_handover_threshold` lets the host change when tasks hand over. Use
`HandoverThreshold::set` to change the shared threshold on every clone, or `with_each` to
choose a size by the run's configuration and task ID. The runtime checks the per-run
size first, then the shared size, then the configured size. Use `with_most` to cap any
of them, leaving room for the report under each model's input limit. Changes apply from
the next check without changing the prompt cache. The threshold isn't saved with the
task.

## Refusals

The runtime emits `RefusalReceived` with the `arko_ai::Refusal`, then `RefusedInput`.
It treats the refusal as nonretryable. Depending on the error policy the task pauses or
returns as `Interrupted`. The runtime doesn't retry the same request unchanged.

A model's own refusal (`RefusalSource::Model`, for example an OpenAI structured refusal)
stays in history so the model can see what it declined. The runtime discards tool calls
without running them. Announced calls get `ToolRejected` with reason `turn refused`.

In native mode the explanation supplies the turn's text if none was present. In
output-based mode it replaces the text. If there's no explanation, output-based mode
keeps the text without tool-call markup. The runtime discards turns left without text
and removes classifier and content-filter refusals from history.

### Changing the refused input

`RefusedInput` lists user messages after the last assistant turn. Each `RefusedMessage`
includes `message_index`, the `runtime` and `runtime_text` flags, `tool_results` by
provider call ID, and the image count including images inside tool results.
`Task::refused_input` keeps the list until the refusal is resolved, recovery is approved,
or a later turn completes.

You can't edit messages marked `runtime` (file-tree updates, error and recovery notes,
requests to continue) or a recovery note beside native tool results (`runtime_text`).

While the task awaits recovery approval, send `UserCommand::ResolveRefusal { changes }`.
For an interrupted task, call `Task::resolve_refusal(changes)` before running it again.
The changes apply together or not at all. An invalid change triggers `ErrorEncountered`
and the waiting task stays paused.

| `RefusalResolution` | Effect |
| --- | --- |
| `RephraseUserMessage { message_index, text }` | Replaces the message's text and keeps the sections the runtime appended to it (`# Initial Environment Information`, `# Current Environment Information (updated this turn)`, `# Reminder`). In a message with tool results, it replaces the text beside them, such as a native `ask_user` answer. The text must not be empty. Rephrasing the task prompt applies its `output_based_only` markers and updates `Task::initial_task_prompt`. |
| `RemoveUserMessage { message_index }` | Removes a message without tool results. At least one user message not added by the runtime must remain. |
| `RemoveImages { message_index }` | Removes all images from the message and its tool results, including screenshots and any descriptions added by the runtime. Tool results keep their text. |
| `RedactToolResults { call_ids, replacement }` | Replaces tool outputs' text. Each call stays paired with its result. Images inside the results stay. Remove them with `RemoveImages`. |

The refused input must still be last, apart from any retained refusal. The runtime
removes the refused turn and sends the changed input as supplied. Tools tracking the
conversation observe it again from the start.

Use the task methods rather than arko_ai's `Conversation` methods
(`rephrase_last_user_turn`, `remove_last_user_turn`, `redact_tool_result`). The latter
don't update the task's records of runtime messages or refused input.

`ApproveErrorRecovery` continues without changing the input. The model's own refusal
stays in history, so the next input is usually just the runtime's recovery note.
You can't edit that note if the model refuses again.

### Fallback model

To enable fallback, set `AgentConfig::refusal_fallback` to an `AgentLLMConfig` for
the same provider as the configured model. The runtime rejects other providers because
they can't replay one another's turns.

The runtime reports the configured model's refusal and `RefusedInput`, discards the
refused turn, and sends the same input once to the fallback (`RefusalFallback`). Its
response continues the task. Later turns use the configured model. If the fallback
also refuses, the refusal stands and you can resolve it as above.

`Task::fallback_for` saves the pending fallback across monitor pauses. Context updates
and file-tree changes wait for the answer. The task saves pending context updates too.

Other failures follow normal recovery for that error. Dropped connections, server
errors, and rate limits retry on the fallback model. If recovery ends, the task pauses
with the error's cause (`RetriesExhausted`, `NonRetryable`, ...) and the fallback stays
pending. `ContinueAfterError` and `ApproveErrorRecovery` resend the fallback request
unchanged without adding an error note. Any note or message supplied with the command
waits as context until the fallback answers. Resolving the refusal instead sends the
changed input to the configured model.

Replay between models depends on the provider:

- Each model keeps its own ChatGPT turn-state token. Requests never use the other
  model's token.
- OpenAI reasoning is replayed only between `Provider::OpenAI` models in the same Codex
  compaction family (the GPT-5.6 and GPT-6 models). Otherwise the runtime drops the
  reasoning and the IDs of the response's other items. The Responses API would reject
  those IDs without the reasoning.
- Anthropic thinking is preserved.
- Gemini thought signatures and OpenRouter `reasoning_details` (including those of
  `openai/*` models) are replayed unchanged. Another model from the same provider may
  reject them.

## Saved tasks and configurations

`AgentLLMConfig` saves the provider, the model ID, and a copy of the model's data. When a
configuration or task is loaded, a model the registry knows takes the registry's current
data (pricing and limits). An unknown ID keeps its saved copy, and an OpenRouter slug
without a saved copy loads without catalog metadata. A hand-written configuration can
therefore give only `provider` and `model_id` for a registry model or an OpenRouter slug.
Optional fields of `AgentConfig` and `Task` have serde defaults, so files saved by older
versions still load (a task saved without `running_tool_calls` has none).

## Testing

The tests use scripted model responses, a paused clock, and local HTTP fixtures, so they
make no provider calls and need no credentials:

```bash
cargo test -p arko_agents --locked
```

The terminal tests run Python fixtures. See
[interactive terminals](interactive-terminals.md#testing).
