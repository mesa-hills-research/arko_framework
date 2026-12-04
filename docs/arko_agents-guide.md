# arko_agents guide

This guide covers arko_agents in depth. An `AgentConfig` describes an agent with its role
and instructions, model, tools, and approval and error policies. A `Task` holds one run's
conversation and state. `AgentRuntime` runs a task as a Tokio task, streams `AgentEvent`s,
and accepts `UserCommand`s for approvals, answers, error recovery, context updates,
cancellation, and suspension. [arko_workflows](arko_workflows-guide.md) builds multi-agent
orchestration on this crate. The [README](../arko_agents/README.md) shows how to add the
crate and runs a first task, and the [reference map](reference-map.md#arko_agents) lists
every setting's default.

## Events and commands

`run_task` returns the event receiver, the command sender, and a join handle that
resolves to the task in its final state. `TaskStreamEnd` is the last event of a run. Keep
receiving events until then. The channel holds 100 events and the runtime waits while it
is full, and if the receiver is dropped, the run ends with `ArkoAgentsError::ChannelSend`
instead of returning the task. Keep the command sender alive too, because when every sender has
been dropped, the runtime returns the task as `Interrupted`. Tools only hold weak senders.

The task's working directory is the agent's workspace. File tools resolve relative paths
against it, and paths outside it are rejected by default (see
[Approvals and workspace paths](#approvals-and-workspace-paths)). A relative working
directory is resolved against the process's current directory.

The `arko_agents_cli` example runs one agent from a JSON configuration, with interactive
approvals, answers, and error recovery (the README shows how to run it). Its options include `--tool-calling-mode native|output_based`,
`--simplified-tool-events false` (output-based calls also reported parameter by
parameter, `true` by default), `--mcp-config PATH`,
`--openai-auth-json PATH` (ChatGPT OAuth from a Codex `auth.json`, and the `OPENAI_OAUTH_*`
variables are then not read), `--save-task-state PATH` (the final task as JSON), and the
opt-in `--user-command-timeout SECONDS`, after
which a task waiting for a command is returned `Interrupted`. Without it the task waits
until a command arrives. The example loads a `.env` file and then reads other credentials
from the environment with `LLMClient::from_env()`.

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
| `environment_details_config` | Nothing included | Working directory, file tree, date and time, and operating system, each placed in the system prompt, the task prompt, or every user message. |
| `error_recovery_config` | `InformAgentAndContinue` | What a failed tool execution does. |
| `llm_error_policy`, `llm_retry_config` | 10 attempts over up to 5 minutes, then pause | What a failed model request does. See [Model-call recovery](#model-call-recovery). |
| `user_command_timeout_seconds` | None (waits indefinitely) | An opt-in limit on how long an awaiting task waits for a decision before it is returned `Interrupted`, counted from when the wait starts. `InjectContext` and commands the wait ignores don't restart it, and a wait the host is deciding (`HostDeciding`, or every wait of a run with `HostDecisions` set, as in a workflow) isn't timed. At least 1. |
| `user_reminder` | None | Text appended as `# Reminder` to the task prompt, every user message, or every Nth message (N at least 1). |
| `skills_config` | None | Skill sources. See [Skills](#skills). |
| `monitoring` | Nothing monitored | Plan-usage and prompt-cache monitors. See [Monitoring](#monitoring). |
| `refusal_fallback` | None | A model that answers a refused turn once. See [Refusals](#refusals). |
| `handover` | None | Opt-in. At a context size, the agent writes a report (with native tool calling, through the `handover_report` tool) and continues from it in a fresh conversation. See [Conversation handover](#conversation-handover). |
| `claude_code` | None (the defaults) | How the Claude Code CLI runs, for a Claude Code model. See [Claude Code models](#claude-code-models). |
| `complete_task_summary_prompt_override` | None | Replaces the description of `complete_task`'s `summary` parameter. |
| `parsing_config_override` | Default tags | Tag syntax for output-based tool calls. |

In `role_description` and `instructions`, text between `{{#output_based_only}}` and
`{{/output_based_only}}` is kept, without the markers, in output-based mode and removed
in native mode, so one configuration can carry tool-call examples for text-parsed calls.

Details placed in every user message (`EachUserMessage`) and reminders for every user
message or every Nth go with each message the model receives, tool results included. In
native mode they are text after the turn's results, in the same user message, which every
provider accepts. Every such message counts toward `EveryNUserMessages`. A context update
that follows another user message of the same turn (tool results, say) doesn't repeat the
environment details that message carried.

The system prompt is written once, when a task starts, so a date and time placed there
is labelled `Task Start Datetime (UTC)`. Placed in a user message it is labelled
`Current Datetime (UTC)`.

Developer-defined environment details are passed to `Task::new`. Each has static content
or a `Fn(&Task)` provider, which is not serialized. A task loaded from JSON needs its
dynamic providers set again. A task that starts with a detail it will show (every
`EachUserMessage` detail, and the others until the system prompt is written) that has no
content fails at once with `ArkoAgentsError::Configuration` naming the detail and its
provider. File-tree details default to a full
first snapshot followed by changes at model-call boundaries. See
[context management](context-efficiency.md#file-tree-context).

## Tools

`ToolRegistry::new()` registers the built-in tools `complete_task`, `read_file`,
`write_file`, `edit_file`, `apply_diff`, `list_files`, `ask_user`, `close_questions` and
`message_user`.
`edit_file` replaces one exact piece of text in a file (or every occurrence, with
`replace_all`) and changes nothing when the text isn't there exactly once. Its `ToolResult`
event carries a receipt of what it changed (`ToolReceipt::Edit`), diff hunks of whole lines
made from the text it read and wrote, which a host can show without reading the file.
`apply_diff` makes several changes to a file in one call, as SEARCH/REPLACE blocks. Each
block's search lines must match whole lines of the file exactly and be found once (or with
`replace_all`, at least once), and blocks must not overlap. It applies every block or none,
and its error names each block that failed and why. A new file takes the file's place in one
step (a rename, or `ReplaceFileW` on Windows) with its owner, group, permissions, ACL and
other properties, so an error or a crash leaves the old file whole. A file with a property the
new file can't keep, or one not known to be kept, is refused unchanged. Its result carries the same receipt, covering every
block. An agent is
offered the registered tools named in `tool_config.available_tool_names`, and always
`complete_task`, which ends the task as `Completed { summary }`. `ask_user` puts the task
in `AwaitingUserResponse` until `UserCommand::SubmitUserResponse` answers it.

### Questions

`ask_user` takes `questions`, a list of `{question, choices?, multiple?, default?}`.
`choices` are up to six suggested answers, `multiple` lets the user pick several, and
`default` is what the agent assumes without an answer. A plain string is one question, as
older configurations and models write it. Each question gets an id in its task (`q1`,
`q2`, ...), and `Task::questions` (a `QuestionLog`) keeps the count and the questions still
open, so a checkpoint saves them. `UserQuestionsAsked { questions, asked, wait }` gives the
host the questions as text (`questions_text`), the numbered questions, and whether the task
waits.

Every ask waits by default, and the result the model reads is the questions as text. With
`AgentToolConfig::async_questions` on, `ask_user` also offers `wait`, true unless the agent
passes false. Its description tells the agent to pass `wait: false` only when it has work
that no answer could change, such as reading. Such an ask returns at once ("Asked q3 and q4.
Their answers reach you as a note. Until then, do only work that no answer could change."),
and the host delivers the answers as context, such as a note, worded with the helpers of
`arko_agents::questions`:

```text
The user answered q3 and q4.
q3 Tabs or spaces? Spaces
q4 Push now? You decide (you said you'd assume: not yet), plus “after the review”
Still open: q5.
```

`answer_note` names each question by its id and an excerpt of its text (`excerpt`, at most
`EXCERPT_CHARS` characters), and gives the user's answers whole. `dismissed_note` says the
user dismissed questions, `message_answers` labels a message that
answers them ("(This message answers q3 and q4.)"), and `still_open` ends a message with
those still open. An agent with `async_questions` that waits gets the host's
`SubmitUserResponse` as it is, so the host words it as such a note.

`close_questions { ids, why? }` closes questions that no longer need an answer. The runtime
settles them in the task's log and reports `QuestionsClosed { ids, why }`. It runs without
approval, as `ask_user` does. A handover's fresh conversation restates the questions still
open (`# Your open questions`), and so does the context given after Claude Code compacts a
conversation. `HandoverHook::open_questions` returns the questions the host still has open,
or `None` (the default) to go by the task's log, which knows of answers given while the agent
waited and of the questions it closed. An answer to questions the agent waited for settles
those the host no longer has open, so a host may answer some of a batch and keep the rest.
Claude Code waits for the answer only when the turn that asked ends, and doesn't wait for
questions settled while that turn went on, those the agent closed or `open_questions` leaves out.
A host that shows several tasks' questions gives out their numbers with
`HandoverHook::question_numbers`, one ask at a time, and `questions_asked` tells it of each ask
as the runtime records it, before the agent goes on.

`message_user` shows the user a message while the agent works, with nothing to wait for,
such as an answer to a question the user asked meanwhile, or progress. The runtime sends its
`message` parameter to the host as `MessageToUser { message, tool_call_id }`, between the
call's `ToolCallFormatted` and its `ToolResult`, and the task carries on in the state it
was in. The model's result says the message was sent. Like any tool, it follows
`default_auto_approve_tool_use`. A host tool registered under the same name replaces the
built-in, as for any built-in other than `complete_task`. It then runs as the host wrote
it, and the runtime sends no `MessageToUser` for its calls.

With `tool_config.text_reply_as_message` on (off by default), a native response with text
and no tool call is a message too. The runtime sends the text as `MessageToUser` without a
`tool_call_id`, adds a note that the user has it and the task is still open, and asks
again, outside error recovery. Only the first such reply since the agent's last tool call
or new message counts as a message. Another one right after it gets the usual note (see
[Model-call recovery](#model-call-recovery)), so a model that keeps answering in text
still reaches the attempt limit. The system prompt tells the model that a plain-text reply
reaches the user. Output-based mode ignores the setting.

With `tool_config.text_reply_ends_task` on (off by default), a native response with text and
no tool call is the agent's final reply instead. The task completes with the text as its
summary, exactly as a `complete_task` call with it would, and the agent isn't offered
`complete_task`. Text written beside tool calls stays progress. A response with neither
text nor a tool call still gets the note and counts as a recovery attempt, and a handover
report that is due comes first. The system prompt tells the model that a response without a
tool call ends the task. The reply needs no approval and passes no execution middleware, so
arko_workflows refuses the setting on an agent a completion verifier reviews or runs on. It
is refused together with `text_reply_as_message`, and output-based mode ignores it.

A host that starts such an agent's run for news rather than for a person's message may let
it end without a reply, with `Task::reply_optional` (off by default, saved with the task). A
response the model finished with neither text nor a tool call then completes the task with an
empty summary, with no note and no recovery attempt. One cut short at a limit, a paused one
(Anthropic's `pause_turn`) and a stream that ended without a response still get the note. On
Claude Code models, a turn whose last response the model finished without text or a call does
the same. The host sets the field for each run (arko_workflows' `RunOptions::reply_optional`
and `ContinueOptions::reply_optional`), and a run resumed from a pause or a crash keeps it.
The system prompt stays as it is, so the host says in its own prompt when a reply may be left
out. An agent that ends its task with `complete_task` can end without a reply by calling it
with an empty summary.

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
  batch of calls to the same parallel-safe tool, which run in order. Every parameter value
  arrives as a JSON string, except that `true` or `false` (in any case) for a `bool`
  parameter becomes a boolean.

A configuration that does not name a mode gets `Native`. A saved task records the mode it
ran with. A task saved by an older version without it ran output-based and loads that way.

In native mode, a `tool_config` in the model's `GenerationConfig` is honoured. Its
`tool_choice` and `parallel_tool_calls` are sent with the agent's tools (its own tool
definitions aren't, since the agent's tools come from the registry). Without one, no tool choice
is sent and the provider's `auto` applies, so tool use is optional and a plain answer is a
valid response. The system prompt tells the model that the task ends only when it calls
`complete_task`, and a response without a tool call gets a note asking it to continue with
its tools or call `complete_task` (see [Model-call recovery](#model-call-recovery)).
`ToolChoice::Required` forces a call on the models that accept it. A forced choice the
configured model (or the refusal fallback) doesn't accept
(`Model::supports_forced_tool_choice`) fails validation, at build and when a task starts.

An agent offered no tools at all (an empty `available_tool_names` with `text_reply_ends_task`
on, so it isn't offered `complete_task` either) makes requests with no tool configuration,
and its system prompt has no section about tools. On a Claude Code model it runs with Claude
Code's built-in tools off. A request without tools sends earlier tool calls and results as
text (`arko_ai::Conversation::tool_history_as_text`), so a conversation that used tools goes
on without them.

A chat is an agent set as one with `AgentToolConfig::chat()` (the `chat` field, off by default).
It is offered no tools, its reply in text ends its task, a host gives it none of its own
tools (a workflow adds no messaging, memory, subagent or registered tools, and lists no
agents to message), and a handover asks it for a summary in text and answers the user's
latest message from it (see [Conversation handover](#conversation-handover)). An agent that
only lists no tools isn't a chat, and it keeps what its host gives every agent.

### Several calls in one response

Every call of a response runs, and each gets exactly one result. No response is rejected
for holding several. Calls run in call order as under a fair read/write lock, as Codex
runs them. A parallel-safe call starts once every earlier call that isn't parallel-safe has
finished, and any other call once every earlier call has finished. So `[read, read]` run
together, and `[read, write, read]` runs the first read, then the write, then the second
read. A tool is parallel-safe when its definition sets
`parallel_safe`, unless its `tool_specific_configs` entry sets `parallel_safe` otherwise. A
tool whose calls differ overrides the definition for a call with `Tool::parallel_safe_for`,
which returns `Some(bool)` from the call's arguments (`None`, the default, leaves it to the
definition). An entry in `tool_specific_configs` still wins over both.
The built-in `read_file`, `list_files`, `message_user`, and `load_skill` are parallel-safe. `write_file`,
`edit_file`, `apply_diff`, `ask_user`, and `complete_task` are not. An MCP tool is parallel-safe only
when its server marks it `readOnlyHint: true`. Calls after one that ends the turn
(`complete_task`, `ask_user`, a tool error under `FailTask`, or a middleware's decision)
are not run, and their results say so. Parallel-safe calls already running beside it
finish. A call awaiting approval counts as not finished. See
[Approvals and workspace paths](#approvals-and-workspace-paths).

`complete_task` after an earlier call of its turn was rejected or failed does not complete
the task, since the model chose to finish before it saw those results. Its result says the
task wasn't completed and asks the model to review the results and call `complete_task`
again if the task is done. This holds even when `complete_task` needs approval. When the
failure is known before the approval would be asked, it isn't asked, and an approval given
before a failure became known doesn't complete the task either. `complete_task` always
runs alone, after the calls before it, whatever a per-tool setting says. (An output-based
response can't call `complete_task` after another tool, because it holds one call or one batch of
calls to the same tool.)

`tool_config.one_tool_call_per_turn: true` (off by default) asks for one call per
response. Native requests then disable parallel tool calls where the provider can (OpenAI
and OpenRouter `parallel_tool_calls: false`, Anthropic `disable_parallel_tool_use`), the
system prompt asks for one call per response, and a response that still holds several
(Gemini can't turn parallel calls off) runs them one at a time, in order.
`parallel_tool_calls: Some(false)` in the model's `tool_config` means the same. In
output-based mode the switch turns batching off.

Configurations saved with the former batching settings still load, and none of them makes
calls run at the same time. Those settings let a response hold several calls, which ran
one after another. `allow_batched_tool_calls` is ignored (`false` logs a warning once). A
per-tool `allow_batched_calls: false` loads as `parallel_safe: Some(false)` and `true` is
ignored. A saved tool definition's `supports_batched_calls` is ignored, so it loads as
not parallel-safe, and in output-based mode it can no longer be batched until its
definition or a per-tool setting makes it parallel-safe.

### Tool time limit

Every tool call runs under a host-side time limit, 20 minutes by default
(`tool_config.tool_timeout_seconds`, `DEFAULT_TOOL_TIMEOUT_SECONDS`). The limit is never
shown to the model and is not a tool parameter. A call that runs longer is stopped (an
end-user command it started is killed), and its result tells the model that the tool did
not finish within the host's time limit and was stopped. The tool-error policy then
applies as to any failed call (by default `InformAgentAndContinue`, which tells the model and
goes on with the task). Set `tool_timeout_seconds: None` (JSON `null`) to turn the limit off.
A tool's `tool_specific_configs` entry sets its own, with `tool_timeout_seconds:
Some(Some(seconds))` (a JSON number) or `Some(None)` (JSON `null`) for none. Tools with
their own job and wait handling are exempt (`Tool::uses_host_timeout` returns `false`).
Those are the terminal tools, whose jobs run in the background with their own deadlines, and a
workflow's `run_workflow_agent`, which runs another agent to completion, and
`wait_for_message`, which has its own limit. A per-tool setting applies to them too.
Output supplied with an approval runs nothing and has no limit.

Response text is streamed as it arrives in native mode. In output-based mode, a turn's
text and tool events are emitted once the response has been parsed.

### Tool result size

A tool returns all of its output, `read_file` the whole file, `list_files` the whole
tree, and command and MCP tools everything they print. One 8 MB file is about two million
tokens, more than any model's input limit, so a request carrying it would fail. The
**overflow guard** (`tool_config.result_limits.overflow_guard`, on by default) prevents
that, and changes nothing while the request may fit:

- Once per turn, as the turn's results (parallel calls included) go into the
  conversation, after result interceptors and distillers, it checks whether the next
  request would certainly be over the model's input limit (`LLMClient::max_input_tokens`,
  on ChatGPT OAuth the model's window there). No tokenizer is used. It counts the latest request's
  reported input, plus every byte added since (the reply and the results) at 10 bytes per
  token, more than any content packs into a token (code takes about 3.6 to 4.8 bytes per
  token, padded tables 8.6). When the request may fit, nothing changes. It is sent, and an
  overflow the provider reports is recovered from (below).
- When the overflow is certain, the largest results are shortened first, each to a
  head-and-tail preview of about 2% of the limit (4,000 to 16,000 tokens), until it no
  longer is. The others stay as they were. In a nearly full context, where even the
  previews leave it certain, the room left (by a bytes-per-token ratio calibrated from the
  task's own requests, less `margin_tokens`, by default 2% of the limit and at least 4,000
  tokens) is shared between the results above about 500 tokens. A smaller result is never
  shortened, and none is replaced by a notice larger than it.
- A shortened result keeps its first and last lines, a marker for what was left out, and
  a notice. The notice is the only part the model sees:

  ```text
  [Shortened: this result is about 2,100,000 tokens (8.2 MB, 81,431 lines), too large for
  your context. Shown: the first 410 and the last 80 lines. Look at the parts you need with
  the terminal, for example: wc -l data/big.csv; grep -n 'pattern' data/big.csv; head -n
  100 data/big.csv; sed -n '5000,5400p' data/big.csv; or a short script.]
  ```

  With the terminal tools offered it names commands (on the file, for `read_file`).
  Without them, with `read_file_line_ranges` on, it names `read_file`'s ranges.
  Otherwise it says the output was too large and to ask for less.
- If the provider still answers that the request is over the model's input limit (an
  `ErrorKind::ContextOverflow` error), the largest result added since the last answered
  request is shortened and the request is sent again, at most twice. The result becomes a preview
  when it is larger than one, and otherwise (or when it was shortened before) its notice
  alone.
  After that, or at once when that result is under about 500 tokens (it is then left
  alone), an agent that hands over (with `handover`, or a host's `HandoverThreshold`)
  leaves out the step that request added, the model's reply and its results, and hands
  over from the conversation as it was at the last answered request, which fit. Its
  report request starts with `STEP_LEFT_OUT`, which says the step was left out and asks
  the report to say what it was for, so the fresh conversation can do it in smaller
  parts. Context updates added since stay, and so does an answer the task recorded
  beside the step's results, without them. Without a handover, the error ends recovery
  like any error that retrying can't fix, recorded as `ContextOverflow`.
- `ToolResultShortened` reports each shortened result, with its estimated size and the
  reason. The `ToolResult` event before it has the whole output.

Tighter limits are opt-in. `result_limits.max_result_tokens` caps every result, and a tool's
`tool_specific_configs` entry sets its own (`max_result_tokens: Some(Some(tokens))`, or
`Some(None)` for none). A result over its cap keeps its head and tail up to the cap, with
the same notice. Turn the guard off with
`ToolResultLimits::default().without_overflow_guard()`. Results then go in whole.

```rust
use arko_agents::{PerToolConfigOverride, ToolResultLimits};

// A researcher that should never pull more than about 20,000 tokens per call.
tool_config.result_limits = ToolResultLimits::default().max_result_tokens(20_000);
// One MCP tool that returns huge JSON gets a tighter cap.
tool_config.tool_specific_configs.insert(
    "mcp__db__query".into(),
    PerToolConfigOverride { max_result_tokens: Some(Some(8_000)), ..Default::default() },
);
```

When an agent is offered both `read_file` and the terminal tools, `read_file`'s
description gains one sentence (`read_file::TERMINAL_HINT`) pointing to the terminal for
large or generated files. Likewise, when it is offered both `write_file` and `apply_diff`,
`write_file`'s description gains one sentence (`write_file::APPLY_DIFF_HINT`) pointing to
`apply_diff` for changes to part of a file, and when it is offered `edit_file` instead, one
pointing to `edit_file` (`write_file::EDIT_FILE_HINT`). Each is part of the tool's description, not of the agent's
instructions, so the same configuration always shows the same definitions, and a
workflow's resume check, which compares configurations, not tool definitions, isn't
affected. (In output-based mode the definitions are in the system prompt written when a
task starts, so a saved task keeps its own.) `tool_config.read_file_line_ranges` (off by default) adds the optional
`start_line` and `end_line` (1-based, inclusive) to `read_file`. Off, they are neither in
its schema nor mentioned, and a call that passes them anyway reads the whole file. Agents
given ranges tend to read in short pieces, so prefer the terminal where an agent has one.

The guard covers native tool calling in arko's own runtime. Output-based (legacy) tool
calling is not guarded, and neither are Claude Code agents, because Claude Code manages its
own context, and its `Read` and `Bash` have their own output limits.

### Approvals and workspace paths

Tool calls wait for approval unless `default_auto_approve_tool_use` or a per-tool
`auto_approve_tool_use` override is set. `ask_user` runs without approval, since its
question already waits for an answer, unless its own override sets `auto_approve_tool_use:
Some(false)`. When a response holds one call that needs
approval, the runtime emits `ToolCallAwaitingApproval`. When it holds several calls, it
emits `BatchToolCallAwaitingApproval` listing those that need approval. Each call carries
an `approval_reason` (`ApprovalReason`, also kept in the awaiting state), which says whether the
agent's configuration doesn't auto-approve the tool (`tool_not_auto_approved`), and which
path parameter is outside the workspace under `RequireApproval`
(`path_outside_workspace`). `describe()` puts it in words. Answer with
`ApproveToolUse`, `RejectToolUse`, or `SubmitBatchToolApprovals`, where a call without a
decision is rejected. An approval can carry `custom_tool_output`, which is used instead
of running the tool, and a `message_to_agent`. Approvals keep call order. A call awaiting
approval counts as not finished, and so does a call held behind one. For
`[apply_diff awaiting approval, read_file]`, the read waits until the diff is decided and
has run, or has been rejected. A call that must wait is held, saved with the task, until
the approvals are decided, and then runs with the approved calls in call order. The calls
after a rejected call run all the same. If the wait ends without a decision (the opt-in
command timeout or a closed channel), a held call's result says an earlier call of the turn
was still waiting for approval. Among the calls that run once approvals are decided, only
a call that ends the task (failing or cancelling it, or `complete_task`) leaves the rest
unrun. Every call gets exactly one result either way, although the results of calls that
waited follow the others in the message. Output-based mode answers its calls the same way.
When a call of a batch ends the task, makes it wait, or is stopped by a suspension, each
call of the batch that didn't run gets `ToolRejected` and a line in the turn's message
saying why.

Parameters marked `is_path` are checked against the task's working directory. A path
outside it is handled by `default_out_of_workspace_path_policy` or a per-tool override.
`AutoReject` (the default) rejects the call, `RequireApproval` asks for approval even for
auto-approved tools, and `AutoApprove` allows it. A native call is rejected with an error
result and `ToolRejected`. An output-based call is rejected as a tool error, under
`on_tool_execution_error`. A path that cannot be resolved, such as one holding a NUL
byte, is rejected this way under every policy.

The built-in file tools resolve a path with `arko_agents::utils::resolve_path`.
Surrounding whitespace is trimmed, `~` and `$VAR` are not expanded (`~/notes` names a
directory called `~`), a relative path is joined to the working directory, and the result
is made absolute and its `.` and `..` resolved by name, so `link/..` is the working
directory. On Windows this follows Win32, so `\` and `/` both separate components, a
drive-relative `C:dir` uses that drive's current directory, trailing dots and spaces are
dropped, and a verbatim `\\?\` path is kept as written. A custom tool with an `is_path`
parameter should open the path `resolve_path` returns. End-user command tools receive
that path. A non-string value for an `is_path` parameter is rejected.

A path that starts with `~` (`~` alone, `~/...`, and `~\...` on Windows) counts as outside,
because Claude Code's search tools and programs a tool starts may expand it to the home
directory. A link named `~` in the workspace that leads outside is still refused, as below.

The check resolves symbolic links in the working directory and in the path, and on
Windows junctions, case and short 8.3 names too. It compares the two in canonical form,
component by component, so a link to the working directory, its canonical form and the
spelling it was given in all get the same answer. On macOS, for example, `/var` links to
`/private/var`, where temporary directories live. For a path that doesn't exist yet, its
deepest existing parent is resolved and the missing names are added to it. A trailing
separator or a final `.` doesn't change the answer, so `link/` is judged as `link`.

Tools don't all read a path alike. `resolve_path` trims it and resolves `..` by name from
the working directory as given. A program, such as one behind Claude Code's built-in tools,
may take it untrimmed, resolve `..` by name from its current directory, which the operating
system reports in canonical form, or leave `..` to the operating system, which follows a link
before going up. The check judges each of these readings, and a path is inside only when all
of them are. These paths are rejected under every policy, as one that cannot be resolved is:

- A path that enters the working directory and leaves it through a symbolic link, such as
  `link/x` or `link/../x` where `link` points outside, however the path and the working
  directory are spelled.
- A path through a link whose target doesn't exist.
- A path that some readings find inside and others outside, such as ` ../x`, which names a
  directory ` ..` when it isn't trimmed.
- On Windows, a `\\?\` path holding `/`, which Win32 takes as part of a name and other tools as
  a separator, and a name with `:`, which opens a stream of a file. A name Win32 rejects is
  refused too, unless it holds a control character, such as a line break, which no file can
  have. Such a name is judged by the directory it would be in.

The check isn't a sandbox. It judges a path when the call is admitted, and the tool opens it
later, so a link created or changed in between isn't seen. A wait for approval can make that
interval long. It covers `is_path` parameters and the path inputs of Claude Code's file and
search tools. Paths inside other arguments, a command's working directory, what a program
does with the paths it gets, the files a search tool reads below the directory it was
given, and a direct `Tool::execute` call are outside it. So are hard links and bind mounts,
which the check can't tell from ordinary files and directories.

### Tool errors

`error_recovery_config.on_tool_execution_error` handles a tool that returns an error:

- `InformAgentAndContinue` (the default) reports the error as that call's result (a
  native error result, or a text result in output-based mode) and emits
  `ErrorEncountered`. The other calls of the response run as usual.
- `PauseAndAwaitApproval` (opt-in) reports each error as its call's result too, lets the
  other calls of the response run first, including calls that wait for approval, and
  then pauses once, whatever number of calls failed, for `ApproveErrorRecovery` or
  `RejectErrorRecovery`. The pause's `ErrorEncountered` lists every failure and names the
  call when one failed. A rejected recovery fails the task with the turn's results
  recorded.
- `FailTask` (opt-in) fails the task at the first error. The calls of the response it
  did not run get a result saying so ("The task failed on an earlier tool error, so this
  call was not run."), so every call keeps its result.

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

The runtime does not check arguments against the definition before calling `execute`.
`ToolDefinition::validate_params` is available for tools that want the check. Set
`parallel_safe` only for tools whose calls don't affect each other, such as reads (see
[Several calls in one response](#several-calls-in-one-response)), and `read_only` only for
tools whose calls change nothing, whatever their arguments. Claude Code runs a response's
calls to read-only tools together (see [Claude Code models](#claude-code-models)). A tool can opt out of
the agent's time limit with `uses_host_timeout`, and out of being stopped mid-call by
`CancelTask` or `SuspendTask` with `interruptible`, when it winds its own work down (see
[Stopping tool calls](#stopping-tool-calls)). It
can opt out of result interception with `allow_result_interception`, and track what
reached the conversation with `reset_context` and `observe_context`. `bind_runtime` gives
a background tool a weak command sender for the task, through which it can send
`UserCommand::InjectContext`. `TaskContext::tool_call_id` is the runtime's id of the call
(as its events and the execution middleware see it), and `recovering` is set when the call
runs again after its task stopped while it ran. `recovery_mode` says whether it may (see
[Task snapshots and recovery](#task-snapshots-and-recovery)).

A tool can return images with `execute_with_output`, each with a `description`. In native
mode they go inside the call's own result, after its text, each after its description.
arko_ai sends them there where the model accepts images in tool results, and otherwise
after all of the turn's results, each after "Image from tool NAME, call ID: DESCRIPTION".
In output-based mode they follow the results' text the same way. Images aren't passed to
result interceptors and never appear in events. A host that shows them gets each call's
images from a `ToolImageSink` (`AgentRuntime::with_tool_image_sink`), keyed by the call's ID
in the events. `read_file` and MCP tools return PNG,
JPEG, GIF and WebP images this way too. See [tool images](reference-map.md#tool-images-arko_agents)
for size limits, embedded resources and Claude Code forwarding.

End-user tools wrap a command without Rust code. Each is a `ToolDefinition` whose
`tool_type_details` is `EndUserDefined { command_template }`, loaded with
`ToolRegistry::load_end_user_tool`. The template's `~` and environment variables are
expanded and it is split on whitespace, without interpreting quotes. String parameters
without a `flag` follow as positional arguments, in order, and then flagged string
parameters as `flag value` and each true boolean parameter as its flag. An `is_path`
parameter passes the path the workspace check judged, with `..` resolved so a symbolic
link can't redirect it. It is relative to the working directory inside it (`./src/main.rs`,
never a verbatim `\\?\` path on Windows) and absolute outside it, so the program can't
read it as an option. The command runs in the task's working directory without a shell,
with an empty standard input, and its standard output is the result. A nonzero exit
status is a tool error. The process
is killed when its call is dropped, for example when the task's runtime is aborted
mid-call. A boolean parameter takes a JSON boolean or the text `true` or `false`, so it
works in both tool calling modes.

A host that calls a tool itself (outside a runtime, or in a test) builds its context with
`TaskContext::new(task_id, agent_name, initial_task_prompt, working_directory)`, which
leaves the call fields unset and its stop signal one that never fires. Set the public
fields afterwards, or the stop signal with `with_stop`. `TaskContext::prompt_cache` says how
long the task's prompt cache lasts and when its latest request used it, so a tool that waits
can keep the wait inside it (`terminal_control wait` does). `TaskContext` is `#[non_exhaustive]`,
so fields can be added without breaking callers. Outside this crate it can't be built with
a struct literal, so use `new`.

### Stopping tool calls

A long tool call can learn that its task is being stopped and wind its work down instead
of being dropped mid-work. `TaskContext::stop` is a `StopSignal` (`arko_agents::stop`) with
`is_stopping()`, `reason()`, and `stopping().await`, which resolves when it fires. It
fires when:

- the runtime receives `CancelTask` or `SuspendTask` while the call runs (reason `Task
  cancelled.` or `Task suspended.`). An interruptible call (the default) is dropped at that
  moment anyway, so this matters to a tool that isn't interruptible, which the runtime
  waits for.
- the host fires the signal it gave the runtime with `AgentRuntime::with_stop_signal`
  (`StopSource::new()`, `.signal()`, `.stop(reason)`). An arko_workflows graceful stop
  fires it at the start of its wrap-up, while its agents still run. Firing it changes
  nothing else, and the task goes on until the host cancels or suspends it.

A stop has no time limit of its own. The host bounds it (a workflow aborts an agent that
hasn't stopped within its grace period), and so does the tool's own grace. Make a tool's
stop safe to repeat, because a call that stops part way is settled on recovery like any other (see
[Task snapshots and recovery](#task-snapshots-and-recovery)).

`StopAwareCommand` runs a child process that stops cooperatively. The child gets
`ARKO_STOP_FILE`, the path of a file that exists once the task is stopping. A script checks
it between units of work, saves its state and exits. When the signal fires, the file is
created and the child has `grace` (10 seconds by default) to exit. Then, on Unix, its
process group gets `SIGTERM` and `terminate_grace` (5 seconds) more. Then it is killed.
Without a stop the child runs as long as it takes, since nothing is timed until a stop is
under way.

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
standard streams. `StopAwareOutput::stopped` says how a stop ended the child
(`ChildStop::Exited` within the grace, `Terminated` by `SIGTERM`, or `Killed`), and is
`None` when it ended without one. `stop_file(path)` names the file (for a child in a
sandbox that sees only some directories). Otherwise it is a fresh path in the system's
temporary directory, removed afterwards. On Unix the child leads a new process group, the
signals reach the processes it starts (unless one leaves the group with `setsid`), and
after a stop the group is killed once the child has ended. Elsewhere there is no `SIGTERM`
step, and only the child itself is terminated, so processes it started may outlive it.
Dropping the call (an interruptible call cancelled, or over its time limit) kills the child
at once, with its group on Unix. A tool that wants its child to have the grace when its
task is cancelled outright, not only in a host's graceful stop, returns `false` from
`interruptible`.

On Unix, being in its own process group, the child is out of the terminal's reach. The
terminal's Ctrl-C doesn't reach it (the host's stop does), and it can't read the terminal.
A read stops it (`SIGTTIN`), and the call waits until a stop kills it. Give a child that may
read its standard input a null one (`command_mut().stdin(Stdio::null())`) or a file when it
runs with `status`. `output` always does. A host that exits without unwinding
(`std::process::exit` runs no destructors, so no call kills its child) calls
`kill_stop_aware_commands()` first, which kills the process group of every
`StopAwareCommand` child running in the process. arko_workflows' `stop_on_signals` does at
its third signal.

### Context that arrives while a call runs

The runtime gives the model context the host sends (`UserCommand::InjectContext`, such as
a note or a terminal update) at the next turn boundary, after the calls of the turn. A call
that waits a long time (for other agents, for a message, for a job) would hold it up.
`TaskContext::context_arrived` is a `ContextSignal`, with `has_arrived()` and
`arrived().await`, that fires when context arrives for the task while the call runs. Such a
tool returns early, and the model reads the context with the call's result. Context the
model's request already held doesn't count. Context taken after that request (while an
earlier call of the turn ran, say) fires it as soon as the call starts. Both runtimes fire
it, a Claude Code agent's calls of arko tools included. Context the host's turn context
source keeps for the boundary (`TurnContextSource::wakes_calls`) doesn't fire it.

A host can also hold context in its turn context source and give it in the next update,
as a workflow does with its notes and its agents' mail. The runtime learns of that context
only when it asks for the update, so the source says what it holds.
`TurnContextSource::has_waking_update(task_id)` tells whether the next update holds context
a waiting call should return for. `has_waking_note(task_id)` tells whether a note waits
there, so `ContextSignal::note_waits()` reports it too. Both must take nothing.
`update_changed(task_id)` returns a future that resolves when that answer may have changed,
subscribed before it returns. The signal of every call counts as fired for as long as the
source says so, and the update still gives the context at the boundary (or, in Claude Code,
at the next call's hook). A host that shares a `ContextSource` with
`AgentRuntime::with_context_source` gets the same signal for its own waits (question or
tool-approval handlers) from `ContextSource::call_signal`, adding turn-context updates with
`ContextSignal::with_updates`, which holds the source weakly. A call that takes that
context itself, as `wait_for_agents` takes its mail, uses `without_updates()`. A call made
from inside a call (`NestedCalls`) gets a signal that never fires, so the outer call
decides when to return.

A Claude Code agent reads a note the user typed, sent as their message, only after every
call of the response it came in. So a call that starts while such a note waits (a wait the
model asked for after another call in the same response, say) sees the signal fire at once.
`note_waits()` says whether a note the user typed waits for the model, so a wait can say a
note ended it.

A host or a test that runs a tool itself makes the signal with `ContextSource::new()`, sets
the field from its `signal()`, and fires it with `notify()`, after
`set_note_waits(true)` for a note the user typed. `TaskContext::new` gives a signal that
never fires.

### Moving calls to the background

A call that runs long can move to the background, so the agent goes on with other work
while it runs. A tool says how its calls move with `Tool::background_mode`.

| `ToolBackground` | What a move does | For |
|---|---|---|
| `Never` (the default) | Nothing. The call can't move. | Quick calls, and calls whose result has to come in the turn |
| `Detach` | The runtime moves the call's future to a background job, answers the call with the job's ID, and sends the real result as a note when the job ends | Calls that just await their result. `McpTool` and command-template tools are `Detach`. |
| `Own` | `TaskContext::moved` fires, and the tool returns soon after with a result that says what happened | A tool that moves its own work (a command it runs as a terminal job), or a wait that can simply end |

Moving needs a terminal manager, which runs the moved calls as its jobs and delivers their
notes (see [interactive terminals](interactive-terminals.md#moved-tool-calls)). Give it to the
runtime with `AgentRuntime::with_background_jobs(manager)`, or to a workflow's agents with
arko_workflows' `WorkflowBuilder::background_jobs(manager)`. Then, while a call of a tool that
can move runs, the manager lists it (`foreground_calls`), and the host moves it with
`move_to_background(task_id, Some(tool_call_id))`, or every call of a task with `None`. A
call is listed once the execution middleware lets it run, so a call that waits for an
approval or a middleware's decision isn't. `set_background_after(Some(after))` makes calls of
`Detach` tools move by themselves after running that long (`None`, never, by default).

A `Detach` call that moves gets this result, and is settled with it:

```text
in the background as job 4d2c1a9b-…, 95.3 s
The user moved this call to the background. It goes on running until it ends or reaches its time limit, 20 minutes from its start. Its result reaches you as a note when it ends. terminal_status shows whether it still runs, and terminal_control waits for it or stops it.
```

The last sentence is there when the agent is offered `terminal_status` and
`terminal_control`. A call that moved by itself says "It ran longer than 10 minutes, so it
moved to the background." instead of the user. The first line starts with
`terminal::IN_THE_BACKGROUND`, which a host can match to show such a result. The middleware's
`after` and the result interceptor run on the real result in the background, and the note
carries what they give.

A moved call keeps its host time limit, counted from its start. Its `TaskContext::stop`
follows the turn's stop until it moves, and the job's afterwards, so cancelling or
suspending the task no longer stops it, and stopping the job (`terminal_control cancel`,
the manager's `stop_for_user` or `shutdown`) does. It then has 3 seconds to return before
its future is dropped. A call that ends as it is moved keeps its result, and a call whose
turn is already being stopped doesn't move.

An `Own` tool sees `TaskContext::moved` fire, a `MoveSignal` with `is_moved()` and
`moved().await`. A wait ends, and a tool that runs a command as a held terminal job releases
it (`TerminalManager::release`) and returns its job's ID. Only an `Own` tool's calls see the
signal fire, and the runtime doesn't move them by themselves.

Both runtimes move calls the same way. A Claude Code agent's arko tool calls answer Claude
Code's request at once with the moved result, and the note reaches the agent with its next
call's result or at the end of its turn. Claude Code's own tools (`Bash`, `Read`) can't move.

A host or a test that runs a tool itself makes the signal with `MoveSource::new()`, sets
`TaskContext::moved` from its `signal()`, and fires it with `fire()`. `TaskContext::new`
gives one that never fires.

### Result interception and execution middleware

The last two `run_task` arguments wrap tool execution:

- An `InterceptorConfig` holds a `ToolResultInterceptor`, which can replace a result
  before it enters the conversation (for example with a summary), and an
  `InterceptionFailurePolicy` for interceptor errors. `UseRawResult` (the default) and
  `RetryThenUseRawResult { max_attempts }` fall back to the original result, and
  `InformAgent` and `RetryThenInformAgent { max_attempts }` give the original result with
  a note telling the agent the interceptor failed. `ToolResult` carries the original
  output. `ToolResultIntercepted` follows with the replacement. Results of `complete_task`
  and `ask_user` are never intercepted, and `load_skill` results only when the agent's
  `SkillsConfig::load_skill_interception` opts in (see [Skills](#skills)).
  The event pair is emitted even when an approval supplies a message to the agent, so the
  audit stream still contains both the raw and effective result.
- A `ToolExecutionMiddleware` runs `before` and `after` every execution, whether
  approved or auto-approved, native or output-based. `before` returns `Continue`,
  `Reject { message_to_agent }`, `FailTask { reason }`, `CancelTask { reason }`,
  which ends the task as `Cancelled { reason }` (arko_workflows uses it when a run is
  cancelled), or `PauseTask { message_to_agent, reason }`. The rejected call gets
  `reason` as its result, and the calls of the response the stopped task did not run
  get a result saying so ("This call was not run: Workflow cancelled."). `PauseTask`
  leaves a decision to the host. The call doesn't run and gets `message_to_agent` as
  its result, and once the other calls of its batch have run the task awaits
  error-recovery approval with the cause `Middleware` and `reason` as its error
  (arko_workflows uses it for a completion its verifier could not review). A call
  answered with `custom_tool_output` skips `before`, and `after` receives
  `CallerProvided`. If a middleware hook returns an error, the runtime treats it as
  the same kind of host decision. A `before` error leaves the call unrun and pauses
  with the hook error. An `after` error keeps the tool's result and pauses after
  recording it, so continuing does not execute the tool again. In a batch, the other
  calls finish before the pause is reported.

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

An entry can also set `workers` (`false` keeps the server from workers, `true` by default),
`shared` (`false` by default) and `description` (what the server is for). The
[hub](#the-mcp-hub-and-the-mcp-tool) uses all three. `McpServerConfig` is `#[non_exhaustive]`,
so outside the crate build one with `McpServerConfig::new(name, command)`, `with_args` and
`with_env`.

An MCP tool is parallel-safe only when its server marks it `readOnlyHint: true`. Its
calls otherwise run one at a time. A call that ends before the server answers (it was
stopped, ran past its time limit, or its task was cancelled) cancels its request with
MCP's `notifications/cancelled`, so the server can stop working on it. `register_tools` adds them to a registry and
`tool_names` returns the names to add to
`available_tool_names`. `shutdown` closes each connection and gives the server three
seconds to exit before killing it, and dropping the manager kills the servers. MCP tools
require native tool calling, and the workspace path policy cannot apply to them.

Each server runs in a process group of its own (on Windows, a job object), so stopping
or dropping it ends the programs it started too. A server behind a launcher such as
`npx`, `uvx` or `sh -c` doesn't outlive it, and neither does a program the server left
in the background. The same happens when the server exits by itself. A host that is
killed outright, or ends with `std::process::exit`, runs no destructor. On Windows the
job object still ends the servers. On Unix they end once they notice their input has
closed, so a server that ignores that keeps running. A host about to call
`std::process::exit` calls `kill_mcp_servers()` first, which kills every server's
process group in the process at once, as `kill_stop_aware_commands()` does for commands.
It also kills a server whose start is under way, and keeps any more from starting.
Out of the terminal's foreground group, a server doesn't get the terminal's Ctrl-C.

A server's stderr goes to the log (the `log` crate) at info level, a line at a time,
tagged with the server's name (`MCP server 'filesystem' stderr: ...`). It is not printed
to the host's stderr. A server that exits while the manager still uses it is reported
once, with a warning giving its exit status and last stderr lines. Its tools then fail
with a tool error, which the tool-error policy handles.

A server can print its environment and arguments, so the log shows `${NAME}` in place of
each value of its `env` and of `McpServerConfig::expanded`, the `${VAR}`s a host put into
its command, arguments and environment (values shorter than 4 characters stay). The same goes
for the variables it inherits from the host (a shared server's environment as it started)
whose names hold `TOKEN`, `KEY`, `SECRET`, `PASSWORD`, `CREDENTIAL` or `AUTH`, or end in
`PASS`, in any case, for values of 4 characters or more. The
errors and failure reasons an agent reads hold neither the command nor what the server
wrote, only fixed words such as "it exited with code 1" or "its program wasn't found".

### The MCP hub and the mcp tool

`McpHub` holds a session's servers and changes them while agents run. Agents reach every
server through one tool, `McpBridgeTool`, named `mcp` (`MCP_TOOL_NAME`), so a conversation's
tool list stays the same while servers start, stop, come and go, and big servers' schemas stay
out of every request.

```rust
use arko_agents::mcp::{AllServers, DEFAULT_START_TIMEOUT};
use arko_agents::{McpBridgeTool, McpHub};

let hub = McpHub::new(configs); // a Vec<McpServerConfig>
hub.start_all(DEFAULT_START_TIMEOUT).await;
// The main agent's tool takes every action. `changes` is your McpChanges.
registry.register(Arc::new(McpBridgeTool::lead(hub.clone(), Arc::new(AllServers), changes)));
// A worker's takes servers, tools, call and start, for the servers `access` allows.
let worker_mcp = McpBridgeTool::worker(hub.clone(), access);
// At the session's end.
hub.shutdown().await;
```

Like any tool, `mcp` must be in the agent's `available_tool_names`.

| Action | What it does |
| --- | --- |
| `servers` | One line per server with its state, tool count and what it's for (its `description`, else the first sentence of its own instructions) |
| `tools` | One line per tool, at most 60, narrowed by `filter`, and the full input schema of the tools named in `schema` |
| `call` | Runs a tool with `arguments`, starting a server that isn't running, with results as `McpTool` gives them |
| `start`, `stop` | Starts or stops a server for this hub |
| `add`, `remove` | Passed to the host's `McpChanges`, which asks the user, writes the entry and calls `McpHub::add` or `remove` |

`tools` asks the server each time, so a server that changes its tools needs no
notification. A `call` checks the tool's required arguments first, and a missing one or
the server's "invalid params" error (`-32602`) comes back with the tool's schema.
`McpAccess::servers_for` limits the servers a run reaches (`None` for all), and a
worker's tool never reaches a server whose config sets `workers: false`. `with_note`
adds a fixed sentence to the description, such as where added servers are written.

The main agent's `add` takes `command`, `args`, `env`, `scope` (`project` or `user`),
`workers`, `shared` and `why`, and gives them to `McpChanges::add` as an `AddServer`. `env`
holds the names of environment variables and never their values. The host checks the request,
asks the user, writes the entry, records it and calls `McpHub::add`, and the text it returns is
what the agent reads. `remove` gets the server's name and `why`, and the host decides
which servers may go. A name the hub doesn't have, such as a server that never started, goes
to the host too, unless the run's `McpAccess` leaves it out.

`servers` and `tools` calls, and `call` of a tool the server marks read-only, run beside
other calls and run again after a crash (`Tool::parallel_safe_for`,
`Tool::recovery_mode_for`). Other calls run alone and are in doubt. `direct_tools(access)`
returns a tool per server tool (`mcp__<server>__<tool>`, see `direct_tool_name`), with
calls made through the hub, for conversations saved with them. Each call checks
`access.servers_for` first, as `mcp` does. `worker_direct_tools(access)` gives workers the
same tools with the same definitions, and their calls also refuse a server whose config
sets `workers: false` when the call is made.

A server whose config sets `shared: true` runs once per process for every hub that names
the same command, arguments and environment, on a runtime of its own. The host's
environment and working directory, and the program the command finds on `PATH`, count
too. The process starts with exactly the environment and working directory the host had
when the server was first started, so a host whose environment changed since gets a
process of its own. `stop` and `start`
change only the calling hub's use of it, and its process stops, with what it started,
when the last hub lets go. A start that is cancelled before the server answers ends the
process it started. A shared server mixes sessions up if it keeps anything for a
client or a session, so share only one that keeps nothing. The `shared` parameter of `add` tells
the agent to set it only after checking that the server keeps no state per client or session,
holds no browser or open files, uses no per-project paths, environment or credentials and
behaves the same in every session, and to say in `why` what it checked.

### Skills

`SkillManager::load(&skills_config, workspace_root)` reads the skills an agent's
`SkillsConfig` names from a `workspace_source` (relative to `workspace_root`) and any
`global_sources`, each with
optional `include` and `exclude` name lists and an `optional` flag for a directory that may
not exist yet. A skill is a directory with a `SKILL.md`
(other Markdown files in it, outside `scripts/`, become loadable resources), a `.skill` zip
bundle of the same layout, or a single Markdown file other than `README.md`. Its YAML
front matter sets `name`, `description` and `auto_load`, and optionally `models` and `workers`
(see [Skills for some models](#skills-for-some-models-and-for-the-main-agent)). Identical skills
are loaded once, and other name collisions get a numeric suffix. Invalid skills
are skipped with a warning unless `on_invalid_skill` is `Error`.

`SkillsConfig::embedded` holds skills given in memory, such as ones built into a
program, so nothing is written to a folder. Each is an `EmbeddedSkill::new(name, content)`
with the full text of a `SKILL.md`, front matter included.

```rust
let skills = SkillsConfig {
    embedded: vec![EmbeddedSkill::new(
        "commit-style",
        include_str!("skills/commit-style/SKILL.md"),
    )],
    ..Default::default()
};
```

An embedded skill is parsed, checked, listed and loaded like a folder skill, with
`on_invalid_skill` deciding what an invalid one does. It has no resource files, so
`load_skill` answers a request for one by saying the skill has none. Embedded skills
load after the folder sources and have the lowest priority. A folder skill with the same
name replaces the embedded one instead of being renamed, which lets a user override a
built-in skill. A folder skill that its source's `include` or `exclude` list leaves out
replaces nothing. `skill::scan` lists embedded skills last, with `SkillScan::embedded` set and an empty
`path`, and names the folder skill that replaced one.

Embedded skills are program code, so a saved configuration, and the task that holds it,
leaves them out. A host that loads a saved task gives them again before `SkillManager::load`.
A workflow does this for its agents. A run it continues, resumes or recovers takes the
embedded skills its agent is registered with now (a run the host reconfigured, only when its
skills configuration is set), and `resume_from` ignores them, so a built-in skill that
changed between versions doesn't stop a resume. A subagent has the skills of its own agent's
configuration, not its lead's. A workflow turns `SkillsConfig::subagent` on for a new subagent
run, so its prompt neither lists nor holds a skill with `workers: false`, even when the host left
it off. A subagent continued or recovered from a configuration saved with it off (before it
existed, say) keeps its prompt and tool list, and only its `load_skill`'s copy of the
configuration turns it on, so it never loads such a skill either.

When there are on-demand skills, `SkillManager::setup`, given the tool registry and the
`AgentConfig`, registers the `load_skill` tool and adds it to the agent's tools with
auto-approval. Call it before `Task::new`, which keeps its own copy of the
configuration. It returns the `SkillPromptContext` to pass to `run_task`. Auto-loaded
skills are placed in the system prompt. The others are listed there by name and
description and loaded on demand.

`load_skill` reads the skill sources at each call, so it finds a skill written after the run
started, finds an edit, and no longer finds a removed skill. The system prompt keeps the list
it started with. A conversation that starts with no skills has no `load_skill` and gains the
tool, and misses its prompt cache, when a skill appears later. Set
`SkillsConfig::offer_when_empty` to register the tool with no skills. A `SkillSource` with
`optional: true` may not exist yet. A missing one is empty, with no warning and no error under
`InvalidSkillPolicy::Error`.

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

`SkillsConfig::model_names` holds the names the agent's model goes by, which the host fills
in. The system prompt lists only the skills whose `models` match a name, and `auto_load`
applies only to those. Any other skill leaves the prompt and still loads by its exact name
with `load_skill`, and the "not found" answer lists only the matching skills. A skill with no
`models`, and an empty `model_names`, match everything.

A pattern is matched against the whole name, ignoring case. `*` matches any run of
characters and `?` one character. A name has one of three kinds, and a pattern reaches
only names of its own kind.

| Pattern starts with | Matches names of |
|---|---|
| `cc:` or `claude-code:` | A model run through Claude Code, such as `cc:haiku` |
| `openrouter:` | The model's slug on OpenRouter, such as `openrouter:anthropic/claude-haiku-5.5` |
| Anything else | A plain name, such as a model id or a short name for it |

So `*haiku*` never reaches an OpenRouter slug. The host decides which names a model goes by
and passes them in `model_names`, with the `cc:` and `openrouter:` prefixes on the names of
those kinds. `skill::models_match(patterns, names)` is the matcher. Write a pattern that
starts with `*` in quotes in YAML.

`SkillsConfig::subagent` leaves out the skills with `workers: false`, for a worker. `only`
is the list of the only skills the agent has, by the name they load under. Both apply after
deduplication, to embedded skills too, so names mean what they mean to the main agent. `only`
filters at load, so a resumed run that gets its embedded skills again has no more than the
list. `skill::scan` reports `models`, `workers` and `listed`, and names the reason a skill
was left out.

`skill::read_candidate(path)` reads a skill folder, a `.md` file or a `.skill` or `.zip`
bundle as loading reads it, and `skill::read_bundle(bytes)` reads a bundle already in memory.
They return the `LoadedSkill`, so a host can check a skill before it saves one. A bundle with
an absolute path, a `..` or a link in it, a `.md` file that isn't UTF-8 text, more than
16 MB unpacked, more than 1,000 files, or local headers that don't match its central
directory is refused, and so is a bundle file larger than 17 MB. `skill::unpack_bundle(bytes, dest)` checks
a bundle the same way and then writes all its files to the new folder `dest`, without the
executable bit. It writes to a hidden folder beside `dest` and renames it, so a failure leaves
nothing at `dest`. A `.skill` bundle in a source folder is skipped as an invalid skill
when its local headers don't match its central directory, a name appears twice, or it is over
the same limits (16 MB unpacked, 1,000 files, a 17 MB file).

A skill carries exact instructions, so `load_skill` results reach the agent as written,
and a result interceptor, such as a workflow's distiller, doesn't see them. The opt-in
`SkillsConfig::load_skill_interception: Some(policy)` lets it replace them, with `policy`
(an `InterceptionFailurePolicy`) deciding what a failure the interceptor reports does
(retry, fall back to the full result, or give the full result with a note). (When
arko_workflows chains several interceptors, the chain applies this policy to each
interceptor in it and reports no failures itself.)

### Interactive terminals

The opt-in `terminal` module provides PTY and pipe terminal tools that run commands in the
background and notify the agent of input requests and completion, and monitors that alert
the agent of output lines that match a pattern or of a check whose result changes. See
[interactive terminals](interactive-terminals.md).

## Running tasks

`TaskState` is one of `Pending`, `InProgress`, `AwaitingToolApproval`,
`AwaitingBatchToolApproval`, `AwaitingUserResponse`, `AwaitingErrorRecoveryApproval`,
`Interrupted`, `Completed`, `Failed`, or `Cancelled { reason }`. `Completed`, `Failed`,
and `Cancelled` are terminal. `AwaitingErrorRecoveryApproval { error_message, cause }`
says why the task paused, as an `ErrorRecoveryCause`. It is `RetriesExhausted { retry_after_ms }`
(a request that may succeed later kept failing until recovery ended, and `retry_after_ms` is
the delay the provider asked for, or the wait the runtime had scheduled, when known), `NonRetryable` (the request, a
credential, or the configuration must change), `UnusableResponses` (responses the runtime
couldn't use, up to the attempt limit), `UsageLimit { resets_at_unix_ms }`, `Refusal`
(after the opt-in refusal fallback, if configured, also refused), `ToolError` (under
`PauseAndAwaitApproval`), `Monitor` (an opt-in monitor paused it), `Middleware` (the
execution middleware paused it with `PauseTask`), or `BudgetExceeded` (the host held its
next model request, see `TurnContextSource::hold_request` below). A task saved before
causes were recorded loads with `Unknown`. Both runtimes report every pause as the
`TaskStateChanged` that gives its cause, then `ErrorEncountered` with
`requires_approval_to_retry`. While the task waits at the pause, a command the runtime
can't apply (a `ResolveRefusal` whose changes are invalid, or any for a Claude Code agent)
is answered with another `ErrorEncountered` needing a decision, without a state change,
and the pause stands.

In `Failed { reason, cause }`, `cause` is the pause's cause when the task failed at an
error-recovery pause the host rejected (`RejectErrorRecovery`, as a workflow's error
recovery policy does for `NonRetryable`, `Refusal` and `UnusableResponses`), so a host can
tell, for example, an expired login or a bad key (`NonRetryable`, where starting the agent again
only helps once the credential or configuration is fixed) from other failures without
reading the reason. It is `None` for other failures and in a task saved by an older
version, and left out of the saved form when `None`.

`AwaitingErrorRecoveryApproval` and `Failed` also record `error_kind`, the
`arko_ai::ErrorKind` of the model-request error that ended recovery, when it was
classified, such as `Authentication` for a lost login, `Billing` for a credit wall,
`ContextOverflow` for a request over the model's input limit, and so on (see
[Error kinds](arko_ai-guide.md#error-kinds)). `ErrorEncountered` carries it too. A
rejected recovery keeps it with the failure. It is `None` for other pauses and errors,
unclassified ones, and in a task saved by an older version, and left out when `None`.

| Events | Meaning |
| --- | --- |
| `TaskStateChanged` | The task's state changed. |
| `AssistantResponseChunk`, `ReasoningChunk` | Response text and reasoning. `event_throttle_ms` coalesces chunks. |
| `ToolCallInitiated`, `ToolCallFormatted` | A tool call was announced, then parsed. Output-based mode with `simplified_tool_events` off also emits `ToolParamName`, `ToolParamValueChunk`, and `ToolParamEnd`. |
| `ToolCallAwaitingApproval`, `BatchToolCallAwaitingApproval` | The task waits for a command. |
| `UserQuestionsAsked` | The agent asked. With `wait` the task waits for `SubmitUserResponse`, and without it the agent goes on. See [Questions](#questions). |
| `QuestionsClosed` | The agent closed questions it asked (`close_questions`). |
| `MessageToUser` | The agent sent the user a message and carries on, from a `message_user` call (`tool_call_id` names it) or, with `text_reply_as_message`, a reply in plain text (`tool_call_id` is `None`, and the text has already streamed as `AssistantResponseChunk`). See [Tools](#tools). |
| `ToolResultShortened` | A result was shortened before it went into the conversation (`reason` names the overflow guard, a cap, or overflow recovery). See [Tool result size](#tool-result-size). |
| `ToolResult`, `ToolResultIntercepted`, `ToolRejected`, `UnavailableToolAttempted` | Tool outcomes. `ToolRejected` also reports calls that didn't run (timed out waiting for approval, withdrawn by Claude Code, left waiting when a Claude Code session ended, stopped, held, not reached, announced in an output-based turn that can't run them, or a `complete_task` refused after an earlier call of its turn was rejected or failed). |
| `ErrorEncountered`, `RetryScheduled`, `UsageLimitReached` | Errors and recovery. `requires_approval_to_retry` marks a pause. `error_kind` is a failed model request's `arko_ai::ErrorKind`, when classified. `RetryScheduled` carries the attempt, delay, and elapsed milliseconds, `rate_limit` when the retry waits out a provider rate limit, and `max_attempts`, the last attempt, when recovery counts them. The `ErrorEncountered` before it says what failed ("The request failed. …", "Rate limited. …", "The provider is over capacity. …", "The response couldn't be used. …"), and the pause after the last attempt starts "Gave up after 10 attempts." |
| `ServiceWarning { text }` | A Claude Code agent's own message about a failed model request, such as "API Error: Connection lost mid-response." A host shows `text` as a warning line, apart from the reply. The conversation doesn't keep it. Claude Code ends the turn with an error that carries the same text, so an `ErrorEncountered` and a retry or pause follow. A host shows one line for the failure and shows those as a state, without repeating a message that holds the text of a `ServiceWarning` of the same turn. |
| `OutputTokenLimitReached` | A response ended at its output-token limit, so its text may be cut short and a call still being written was dropped. The response is handled as usual. A host can tell the user, who can ask the agent to continue. |
| `RefusalReceived`, `RefusedInput`, `RefusalFallback` | Refusals. |
| `ModelRequestStarted { model, subagent, sizes, bytes_per_token, sent_at }` | A model request is going out, reported just before each request is sent, after any credential refresh (each attempt, a retry and a refusal fallback's included), or for a Claude Code model when its response starts. `sent_at` is that time, which the task's latest request records once the request finishes (`None` in events saved by an older version). `sizes` is its `arko_ai::RequestSizes` (`None` for a Claude Code subagent's request, named by `subagent`), and `bytes_per_token` the ratio calibrated from the conversation's earlier requests (`calibrated_bytes_per_token`, `DEFAULT_BYTES_PER_TOKEN`, 3, before one was answered), which turns the sizes into tokens. A host times a prompt cache's lifetime from the latest one. |
| `StreamedOutputDiscarded { text_bytes, reasoning_bytes }` | The response the latest `ModelRequestStarted` (of the conversation's own requests) began failed after streaming part of it. A host drops the `AssistantResponseChunk` and `ReasoningChunk` text it showed since then (`text_bytes` and `reasoning_bytes` of it). It comes before the failure's `ErrorEncountered` and `RetryScheduled`, and a retry streams anew after its own `ModelRequestStarted`. In Claude Code it also comes when a response's stream stops before the response finished. Claude Code may then ask for the response again without streaming, and its text comes whole, with no `ModelRequestStarted` before it. A response that streams to its end is followed by its `UsageReported` instead. |
| `ImagesUnavailable { reasons }` | Images of the task's conversation are gone (their saved files were deleted or damaged), each now a line `(image no longer available: REASON)` in its place (`Task::settle_unavailable_images`). Reported as the run starts. |
| `UsageReported`, `ModelCallUsageReported`, `PlanUsageReported`, `ModelRerouted` | Usage after each model call. A Claude Code subagent's calls carry `ModelCallUsage::subagent`. |
| `CacheEfficiencyReported`, `CacheEfficiencyLow`, `PlanUsageThresholdReached` | Opt-in monitors. |
| `HandoverRequested`, `ConversationHandedOver` | A handover started (the agent was asked for its report), then the conversation was replaced. See [Conversation handover](#conversation-handover). |
| `ConversationCompacted { input_tokens, compacted_tokens }` | Claude Code compacted a Claude Code agent's conversation, with its size before and after. See [Claude Code models](#claude-code-models). |
| `ConversationCutBack { message_index, removed_messages }`, `Reconfigured { chat, tools }` | The host cut the conversation back (`Task::cut_back`) or continued the task under another configuration (`Task::reconfigure`). The runtime doesn't emit them. A host that changes a task this way reports them, as a workflow does before the run's own events. |
| `ContextInjected { ids, bytes }` | A `# Workflow context update` went into the conversation. `bytes` is its size, and `ids` names what it held, as the turn-context source identifies it (below). |
| `TaskStreamEnd` | The run ended. |

Besides answers to the waiting states, a running task accepts:

- `InjectContext { content }` is queued and added at the next turn boundary as a user
  message headed `# Workflow context update`. A stream in progress is not changed. Every
  injection sent before the boundary (including while a tool call ran, approved or not)
  joins that one message, in the order sent. A `TurnContextSource` given to
  `AgentRuntime::with_turn_context` is also asked for context at each such boundary,
  before each model request, and its answer joins that message. Its `hold_request`
  (by default never) can hold the request. The request isn't made, and the task pauses
  with `AwaitingErrorRecoveryApproval { cause: BudgetExceeded }` whatever its
  `llm_error_policy`. `ContinueAfterError` asks again, and approving adds no error note.
  A workflow holds agents over their budget this way. A Claude Code agent is asked before
  each turn and at each message of a turn, and a turn it holds is interrupted.
  Each update that goes into the conversation is reported with `ContextInjected`. Its
  `ids` come from the source. `context_update` returns a `TurnContext { content, user_content, ids, user_ids, images, marks }`
  (by default `turn_context` with no ids), where `ids` name what `content` holds and
  `user_ids` what `user_content` holds, and `identify` gives an id for each queued
  `InjectContext` (by default none). A workflow names notes `note:N`, subagent mail
  `mail:N` and bus messages `message:<uuid>`, so its host can tell what each run has
  read. `wakes_calls` says whether a queued `InjectContext` fires the running calls'
  `TaskContext::context_arrived` (by default it does). A workflow's context notices
  don't, so they wait for the turn boundary. `TurnContext::marks` are the source's
  high-water marks of what the update gives, by name. The task keeps the highest of each
  in `Task::context_marks` once it holds the update (in its conversation, or pending in it).
  The marks rise in the step the update joins the task's pending context, and are saved with
  the task and kept through handovers and compactions (a cut back clears them), so a host can
  tell from a saved task what it was given after its conversation no longer shows it. A
  workflow marks the newest note (`notes`) and recovers a run's notes from that mark.
  `TurnContext::user_content` is the part of an update the user typed themselves (a
  workflow's operator notes), which follows `content` in the same message. During a turn, a
  Claude Code agent gets it as a message from the user (`ClaudeSession::send_human`) at the
  next tool boundary, even while context queued before it waits for later hooks (the rest
  of a split update, for one), so it needs its own introduction. The user's notes keep
  their order among themselves, also when one goes in hooks because its message couldn't be
  sent. It stays pending, and
  nothing behind it goes, until both its hook is acknowledged and the CLI says it took the
  message into the turn (`started`, at the next tool boundary). The CLI says `completed`
  only when that turn ends, which counts too when no `started` came before it. One the CLI
  cancels before taking it in (the turn stopped before the model's next request) waits again
  where it is.

  Everything that waits for the model is an item of `Task::pending_context_injections`
  (a `PendingContext` with its number, its `PendingKind`, its text, the host's ids and how
  much of it the conversation holds already), from the step the runtime takes it until the
  conversation records its last part. Nothing in that list moves. `Task::context_records`
  says by number and id what each context message of the conversation holds, and records
  follow their messages through cut backs, refusal fixes and steps left out.
  `Task::holding(id)` answers `Recorded`, `Pending`, `NotHeld` or `Unknown`, where only
  text can say for context a task saved before it kept ids (`Task::unidentified_context`).
  A host records what its own prompts present with `Task::initial_prompt_ids`,
  `Task::record_held_ids`, `HandoverSeed::ids` and the `ids` of `SubmitUserResponse`.
  A handover's fresh conversation records with its first message the seed's ids and what
  the old conversation held whole (`Task::recorded_ids`), which the report covers.

  A Claude Code agent gets its pending context during a turn in its calls' PostToolUse
  hooks. Claude Code replaces a hook's text of over 10,000 characters with a preview and a
  file name, so the runtime keeps every text it gives the model through a hook, report
  requests and other denials included, within 9,500 bytes, whatever the source and the host
  give. A hook carries the pending items in order, whole while they fit. An item that would
  fit an empty hook waits whole for the next one. An item longer than that is split, cut at
  a line break near the end of the part where there is one, and its parts end with
  `(This update goes on in the next one.)` and start with `(Continued from the previous update.)`.
  An item saved as bare text, which only its whole text identifies, isn't split. It waits
  whole for the next input, with what is behind it.
  What a hook carries stays pending until the CLI reports the call's result. Then the hook's
  text joins the conversation after the result with its record, and its items leave the
  pending context or move on to their next part, in one step, so a stop or a crash before
  that leaves them pending for the next input, which carries everything from where it was. A
  denial too long for its answer is cut too, and its rest joins the pending context, ahead of
  what waits, once its call's result is reported. The task is saved with that rest, and with
  an approval's message, before the answer goes out. `TurnContext::images` (each a `ContextImage { label, image }`) follow the
  update's text in the same message, each after its label, and wait with it in
  `Task::pending_context_images` when it can't go yet. During a turn, a Claude Code agent
  gets an update's text at once, in a hook (a hook's context is text), with a line saying
  its images come with the next input, and the images go with that input, at the turn's
  end, after `The images an earlier update said would follow.`
- `HostDeciding` says that, while the task awaits a command, the host is deciding that wait itself
  (an approval handler, or a wait before it continues after a usage limit), so
  `user_command_timeout_seconds` doesn't end it. The next wait is timed again. Ignored
  outside a wait. A host that decides every wait of a run gives the runtime a
  `HostDecisions` set to `true` instead (`AgentRuntime::with_host_decisions`), and then no
  wait of the run is timed. It is a run-level setting, not saved with the task, and a workflow sets
  it for the runs it drives.
- `RequestHandover` makes the agent hand its conversation over at the next turn boundary
  where a user message can go, whether or not `AgentConfig::handover` is set. See
  [Conversation handover](#conversation-handover). It doesn't end a wait, and is ignored
  while a handover is under way. An agent that compacts in Claude Code compacts instead.
- `CancelTask` ends the task as `Cancelled { reason }` with `CANCELLED_BY_USER` ("Task
  cancelled by user."). Tool calls running when it arrives are stopped, and calls it
  waited on or that had not run yet get a result saying they were not run. A task saved
  by an older version as `Failed { reason: "Task cancelled by user." }` loads as
  `Cancelled`.
- `SuspendTask` stops the runtime, which returns the task in its current state, for example
  to save it. A task suspended while it awaits a command, in any awaiting state, keeps
  its pending calls and results and waits for that command when it runs again. Tool calls
  running when it arrives are stopped, their results and those of the turn's calls not
  yet run say so ("Call it again if it is still needed."), and the task, in progress,
  makes its next request when it runs again.

A stopped tool call is dropped, which kills an end-user command it started. A call to a
tool that isn't interruptible (`Tool::interruptible` returns `false`) finishes first, and
the cancellation or suspension then takes effect. Its stop signal (`TaskContext::stop`)
fires so that it can wind down (see [Stopping tool calls](#stopping-tool-calls)).

`CancelTask` and `SuspendTask` stop the task without another model request, also when
queued behind context. Context the runtime has taken from the channel is never lost when a
task stops, for any reason. It is added to the conversation before the task is returned,
unless a user message can't go there yet, which is while the task awaits a command (a native
call's result must come right after the call), or while a refusal is unresolved (a pending
fallback answers exactly the refused input, and `Task::resolve_refusal` needs it to be the
last input). Then it is kept in `Task::pending_context_injections`, saved with the task,
and added at the first turn boundary where it can go once the task runs again, before
context sent later. A completed task also keeps the context taken during its last turn
there, since the model has not read it, and a continued task gets it.

`prepare_for_resumption_from_completed` applies the same `EachUserMessage` environment
details and reminder schedule as an ordinary user message. Pending context is delivered
once at the next safe turn boundary, including file-tree changes, without duplication.

### User images

A user's images go into the same message as the text they come with,
after it. `Task::initial_task_images` holds the task prompt's until the first message is
written (set them before the task first runs, the runtime then moves them into that message,
and `Task::initial_images` gives them either way), `prepare_for_resumption_from_completed_with_images` and
`prepare_for_resumption_with_user_response_and_images` take a follow-up's or an answer's,
and `TurnContext::images` a context update's (below). Both runtimes send them, and a
Claude Code agent receives them as image blocks of its input. A host fits a user's image to
the model first with `arko_ai::Model::sendable_image`, which shrinks one over the provider's
limits and says why one can't go (a workflow does this for the images it is given). The
images a tool returns are fitted when the runtime admits them (`ToolOutput::admit_images`),
and those past the number of images a request takes are left out, with a line saying so (see
[Tool images and Gemini 3.x](reference-map.md#tool-images-and-gemini-3x-arko_ai)).

### A new configuration

`Task::reconfigure(config)` continues a task under another
configuration, between turns (pending, completed, or awaiting the user's answer) and with
the same model. The next run offers `config`'s tools and writes a system message from it,
in place of the current one, and the conversation, its prompt cache key and the task's
usage stay. That is how a chat becomes an agent and back. The new tools and system message
are a new prefix, so the next request writes the prompt cache afresh. The task records it
(`Task::reconfigured`). A Claude Code task's session resumes with the new flags, and with
`--system-prompt-snapshot off` from then on (`Task::claude_code_prompt_changed`), since
Claude Code otherwise sends the prompt it recorded at the session's first request. A
handover's fresh session records the new one.

### Cutting back and branching

`Task::user_turns()` lists the messages of the current
conversation the host sent (`UserTurn { index, kind, text, images }`, `kind` one of
`Prompt`, `Message` and `ContextUpdate`. The runtime's own messages and tool results are
not among them, and `text` leaves out the environment details and reminder the runtime
added). `Task::cut_back(index)` cuts the conversation back to just before one of them, to
edit it or send it again. The later messages go, with what waited with them (calls and
results, context taken, a refusal or handover under way), the usage stays, and the task is
`Completed`, ready for a follow-up. Cut back to `0` it is `Pending` and runs from its prompt
again. `Task::branch(index)` is a copy cut back the same way (or whole, at the
conversation's length) as a new task with its own ID and no usage, and the original stays.
A Claude Code task records, for each message, its last entry in the session's transcript
(`Task::claude_code_entries`). A cut resumes the session at the entry before the cut
(`--resume-session-at`), sending the host's messages after it again, and a branch forks the
session into its own (`Task::claude_code_fork_of`, `--fork-session --session-id`). Claude
Code saves a cut, and creates a fork, only with the first new message, so the task keeps the
resume point until the session answers that message. A launch that fails first (the CLI
exits, or the host crashes) resumes at the same entry again, and a fork tries again under a
new ID. A cut that would leave the model's work without a known entry (a task recorded
before entries were, or before a compaction) is refused.

Tasks serialize to JSON (`Task::save_to_path`, `Task::load_from_path`). Running a
returned task again continues it. A task that is pending, in progress, or interrupted
makes its next model request, and a task awaiting a command waits for it.
`prepare_for_resumption_with_user_response` answers a saved `AwaitingUserResponse` task
before it runs, and `prepare_for_resumption_from_completed` adds a follow-up prompt to a
completed one. A wait that ends in `Interrupted` (the opt-in command timeout or a closed
command channel) does not keep the awaiting state. Calls still awaiting approval are
answered with the reason they did not run, which `ToolRejected` also carries ("Human
approval timed out after 60 seconds, so this call was not run. You can call it again if
it is still needed.", or "The approval wait ended because the host stopped responding,
so this call was not run."), and the turn's results are added to the conversation with
them, so every call keeps its result and the task can run again. A pause on a tool
error that waited for those decisions is dropped. `SuspendTask` keeps the awaiting state
instead.

In output-based mode, the results of the calls that ran in a turn that then waits, for
the approval of its other calls or on a pause, wait with the task, including when it is
suspended and saved (`Task::pending_text_tool_results`), and go to the model with the
outcome of the wait.

`Task::total_usage()` sums the usage of every model call. `Task::total_usage_cost()` is
what the account is billed. ChatGPT OAuth calls are covered by the subscription and add
zero, while their `UsageInfo::total_cost` keeps the list-price estimate.

## Task snapshots and recovery

A task is returned when its run ends. A host that must survive its own crash gives the
runtime a `TaskSnapshotSink` (`AgentRuntime::with_task_snapshots`), which receives the
running task at its safe points and saves it. arko_workflows does this for its agents.
After a crash, the saved task runs again from where it was saved.

The runtime reports the task after the model's turn is added (before its calls run),
before each group of tool calls starts, after each group's results are recorded, at every
turn boundary (which covers pauses and waits), after a handover, and when the run ends. A
safe point where nothing changed reports nothing. Before a group of calls starts, the calls
are recorded in `Task::running_tool_calls` and the report is *durable*.
`TaskSnapshotSink::task_changed(task, true)` returns only once the task is saved, and the
calls start afterwards. A group whose calls recovery simply runs again (every tool
`ToolRecovery::Rerun`, without the host's own output) is reported without waiting, and so
is a Claude Code agent's call to a read-only built-in
(`claude_code::READ_ONLY_BUILT_IN_TOOLS`, which are `Read`, `Glob`, `Grep`, `WebFetch`,
`WebSearch`, `TaskOutput`, `LSP` and `ToolSearch`), since a crash before the save only has
them run, or asked for, again. The other reports may be saved later, the latest one replacing any
not yet saved. A sink error is logged and the run goes on. Results are recorded in the
task as their calls end (`pending_native_tool_results`, `pending_text_tool_results`), so
a snapshot holds every result produced so far. The conversation the task ends up with is
the same with or without a sink. An approval decision puts the task back in progress
before the approved calls run, so a snapshot taken meanwhile no longer waits for it. A
task saved while it waited for an approval, an answer or a recovery decision waits for it
again.

When a task with running calls runs again, each is settled first, by its tool's
`Tool::recovery_mode_for` (`recovery_mode` unless the tool answers per call):

| `ToolRecovery` | The call |
| --- | --- |
| `InDoubt` (default) | Is not run again. Its result says the task was restarted while it ran, that it may have run partly or fully, and to check its effects before calling it again. |
| `Rerun` | Runs again as it was made, with `TaskContext::recovering` set. `read_file`, `list_files`, `load_skill`, `ask_user`, `message_user` (its message is sent again), `complete_task` (the host's completion checks run again) and MCP tools the server marks read-only. |
| `Resume` | Runs again with `recovering` set and its original `TaskContext::tool_call_id`, so the tool can find the work its first run started and return its result (a workflow's `run_workflow_agent` recovers the agent run it started). |

A call the host answered with its own output gives that output again, and a call to a tool
the run no longer offers is in doubt. The calls of the turn that never started are
answered as not run, a pause on the turn's tool errors still happens, and the results go
to the model as at the end of the turn (in output-based mode, with a note that calls
without a result were not run). A task saved by a version that did not record running
calls, with a native turn whose calls have no result, has them answered as not run
before any other message.

In a Claude Code session, a call is recorded before the gate allows it (or an approval
does), and its result as Claude Code reports it, until the model's next message shows
Claude Code has it. When the session resumes after a crash, Claude Code settles the calls
its transcript holds as interrupted without running them, and its transcript can lack
calls arko already ran, so the resumed session's first message lists each open call's
outcome as arko recorded it, as completed (with its result), run again now (an arko tool
that is `Rerun` or `Resume`) or unknown (the others, and for a built-in, commands it
started may still be running). The same note follows a Claude Code crash the host survives.

A host that runs a task inside another task's tool call records it in
`Task::parent` (`TaskParent { task_id, tool_call_id }`, absent in tasks saved before it
existed), so that a `Resume` tool can find the task its call started. The runtime doesn't
read it. A host that resumes the task in another call points it there. arko_workflows saves its agents this way and recovers them with
`Workflow::recover_agent`. See its [task journal](../arko_workflows/INDEX.md#task-journal-and-recovery).

## Model-call recovery

`llm_error_policy` decides what a failed model request does, and `llm_retry_config` sets
the timing:

| Policy | Behavior |
| --- | --- |
| `RetryThenPauseAndAwaitApproval { max_attempts }` | The default, with 10 attempts. Retries with backoff. When recovery ends, the task waits in `AwaitingErrorRecoveryApproval`. |
| `RetryThenInformAgent { max_attempts }` | Retries the same way. When recovery ends, the task is returned `Interrupted`. |
| `InformAgentAndContinue` | Retries failed requests without an attempt limit until the elapsed budget ends, and responses it can't use up to 10 times, then returns the task `Interrupted`. |
| `PauseAndAwaitApproval` | Waits in `AwaitingErrorRecoveryApproval` after the first failure. |

Recovery ends when the attempts or the elapsed budget run out or the error cannot be
retried. The elapsed budget, counted from the first failure of an episode, decides
whether another attempt is made and bounds the waits between attempts. It never cuts off
a request that has been sent. A request runs until it completes or fails, or the host
cancels or suspends the task, however long the model reasons. While a response the
provider accepted runs, the budget stops counting. It resumes if the response fails, so a
failure late in a long response is retried, while the waits between attempts still count
and failures that keep coming stay bounded. Attempt limits count the first request, and zero counts as one. With the
defaults, retries back off from about 2 seconds to the 64-second cap, so an outage is
retried for up to the 5-minute elapsed budget before the task pauses.

A failed request (a connection failure, an HTTP 408, 409 or 5xx response, a truncated
stream, including one cut by the opt-in stream idle timeout, or an error reported after a
stream started) is sent again unchanged, without a note in the conversation, since the model
had no part in it. A response the runtime can't use is retried with a note that tells
the model what to do. Such responses are a native response without a tool call (unless
`text_reply_as_message` makes it a message to the user, or `text_reply_ends_task` the
final reply, see [Tools](#tools)), an
output-based response without one, and output-based calls that can't be read. Such a retry isn't an outage. It
is made at once, without backoff, and bounded by the attempt limit (10 under
`InformAgentAndContinue`, which has none), not by the elapsed budget. Any completed
response ends the elapsed budget a failed request started. From a pause,
`ApproveErrorRecovery { message }` adds a note that the previous attempt resulted in the
error and that the user approved continuing (with the message) and starts a new recovery
episode, and `RejectErrorRecovery { message }` fails the task, with the message as its
reason when given. `ContinueAfterError { note }` is the
host's own decision to go on, for an unattended host. Without a note the failed request
is sent again unchanged (with any tool results the pause left waiting, which report their
errors), and a note is added as the runtime's text instead of the user-approval note. It
also starts a new episode. An interrupted task starts a new episode when it is run again.

Errors are classified by arko_ai's `Error::retry_class()`. HTTP 408, 409, 429, and 5xx
responses, connection failures and timeouts, truncated streams, errors reported after a
stream started without a permanent code, and responses without a tool call are retried.
Invalid requests, missing provider configuration, authentication failures, and permanent
provider codes (such as quota exhaustion and invalid refresh grants) end recovery at once.
The pause (or the `ErrorEncountered` of an interrupted task) records the error's
`Error::kind()` as `error_kind` when it is classified, so a host can tell a lost login
(`Authentication`) or a credit wall (`Billing`), which every request on the credential
meets, from a request one task got wrong (`InvalidRequest`, `ContextOverflow`). A request
over the model's input limit is first made smaller and sent again, at most twice. See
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

Zero delays, a zero budget, and a `max_delay_ms` below `initial_delay_ms` are rejected.
A delay the provider asks for (`Retry-After`, rate-limit reset headers, or a delay in the
error body, as `Error::retry_after()` reports it) is a minimum, and jitter is added above
it so that agents sharing a reset do not retry together. It may exceed `max_delay_ms` but
must fit in the remaining budget. Otherwise recovery ends rather than retrying early. A
turn with valid tool calls ends the recovery episode. A token refresh or an injected
context message does not.

### Rate limits and capacity errors

Under either `RetryThen*` policy, short rate limits
(HTTP 429, `rate_limit_exceeded`, `slow_down`, and other providers' 429 codes) and,
unless `capacity_retry` is set, capacity errors (explicit overloaded or unavailable
signals) are retried after the provider's delay plus jitter, or with backoff from 1 s to
60 s when it gives none, until they succeed or the task is cancelled or suspended. These
retries resend the request unchanged, add nothing to the conversation, and neither use nor
reset the attempt limit and elapsed budget. The budget's clock stops while they wait. Rate
limits are waited out for at most `max_wait_ms` (15 minutes) in total per recovery
episode. After that, recovery ends with `RetriesExhausted`. A rate limit that asks for a
longer wait is handled as a plan usage limit with that reset. A capacity error asking for
a longer wait gets ordinary recovery.
`LLMRateLimitRetryConfig` sets the backoff (`initial_delay_ms`, `max_delay_ms`) and
`max_wait_ms`. `rate_limit_retry: None` (JSON `null`) gives both kinds of error ordinary
recovery.

### Indefinite capacity waits

`capacity_retry: Some(LLMCapacityRetryConfig::default())`
retries capacity errors under either `RetryThen*` policy until the service recovers, with
backoff from 30 seconds to 5 minutes and the same provider minimums and jitter, outside
the ordinary limits. A success ends the capacity episode. Another kind of error continues
ordinary recovery. `PauseAndAwaitApproval` still pauses at the first failure.

### Plan usage limits

A ChatGPT plan usage limit (`usage_limit_reached`) emits
`UsageLimitReached` with the reset time. The default `UsageLimitPolicy::Pause` ends
recovery under every error policy. The opt-in `WaitUntilReset { max_wait_ms }` waits,
under every error policy and cancellably, until the reported reset plus one second and,
with jitter, up to 30 seconds more, then resends the request unchanged. If no reset time
is reported, or the whole wait would not fit in `max_wait_ms`, recovery still ends.

### Stream idle timeout

Model requests have no timeout by default, so a response is
waited for as long as its connection stays open. This is deliberate. Models can reason
silently for a long time, GPT Pro models for over an hour, and a stream may carry nothing
until the reasoning ends. The opt-in `stream_idle_timeout_ms` (arko_ai's
`LLMClient::with_stream_idle_timeout`, applied to this agent's requests) cuts a streamed
response off once no data has arrived for that long. The cut is a truncated stream, which
recovery sends again, and the provider may bill the work that was cut off. A value
shorter than the longest silent stretch of the models you use cuts healthy responses off,
so make it generous (for example two hours, 7,200,000). Only the gaps between data count.
There is no total deadline. It is never sent to the model.

### Streams

Output a failed stream delivered is not kept, since the request is sent
again unchanged. A request whose conversation ends on assistant text, such as a task
resumed after `SuspendTask` mid-stream, first gets a user message asking the model to
continue, because some providers reject a conversation that ends on an assistant turn
(Claude 4.6 and later reject prefill). Native calls announced with `ToolCallInitiated` that never run (the
stream failed, was interrupted, or was refused, or the final response does not hold
them) get a `ToolRejected` event. Model recovery never runs a tool call again. A stream
that fails may have used provider tokens without reporting its usage.

### ChatGPT OAuth

Before each OpenAI request, the runtime refreshes ChatGPT OAuth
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

Every ChatGPT OAuth call reports the plan's usage windows (from the backend's `x-codex-*`
headers) in `ModelCallUsage::plan_usage` and a `PlanUsageReported` event. A call served by
another model than the one requested (an OpenRouter fallback, router, or alias, or a
ChatGPT backend reroute) emits `ModelRerouted` with both models.

`AgentConfig::monitoring` adds opt-in monitors:

- `plan_usage: Some(PlanUsageThreshold { percent, action })` is checked before each model
  request against the latest report. When the most-used window is at or above `percent`,
  `PlanUsageThresholdReached` is emitted once per window and reset, and
  `PlanUsageAction::Pause` pauses once, or `SlowDown { delay_ms }` waits before every
  request while usage stays that high. Context sent during the wait joins that request,
  in a second context update. The reported window is saved in
  `Task::plan_usage_threshold_reported`, so a resumed task does not report it again, and
  a report whose window has since reset is ignored.
- `cache: Some(CacheMonitorConfig::default())` emits `CacheEfficiencyReported` after each
  call, with cache reads divided by the most that could have been read (the smaller of the
  previous and the current input), for the call and over the last `window_calls` (5)
  calls. The first `warmup_calls` (2) calls, calls without a cache figure, and calls to
  the refusal fallback model are not judged. Once `window_calls` calls have been judged,
  a rolling efficiency below `warn_below` (0.5) emits `CacheEfficiencyLow` once until it
  recovers. The opt-in `pause_below` also pauses before the next request.

A monitor pause waits in `AwaitingErrorRecoveryApproval` under the pausing error policies
and returns the task `Interrupted` under the others. Approving it continues without an
error note. A message given with the approval is added as a user message.

### Choosing a plan-usage action

Neither action saves usage, because a task's requests count the
same against the plan whenever they're made. The choice is whether the task keeps going as the limit
nears, and it turns on two times, when the window resets (`PlanUsageThresholdReached`
carries it) and how long the prompt cache lasts. A request made after the cache has
expired reads the whole context again as uncached input, which uses more of the plan than
cached input, more than any wait saves. `arko_ai::prompt_cache::prompt_cache_lifetime` (or `LLMClient::prompt_cache_lifetime`)
gives a model's lifetime, which is 5 minutes for Anthropic by default (1 hour with
`AnthropicCacheTtl::OneHour` or `long_prompt_cache`), 30 minutes for OpenAI GPT-5.6 and
later with an API key (12 hours with `long_prompt_cache`), a conservative 5 minutes for
earlier OpenAI models, and 30 minutes over ChatGPT OAuth. For a Claude Code
model it is the TTL asked for when set, otherwise Claude Code's choice, 1 hour on a
Claude subscription within its usage limits and 5 minutes on an API key. Claude Code's
subagents (its `Agent` tool) and helper requests cache for 5 minutes whatever the main
conversation's TTL, so a stop of more than about 4½ minutes loses their caches.

### When a conversation's cache expires

`Task::latest_request`, a `RequestRecord` saved with the task, holds the current
conversation's latest completed request. A host times and prices the conversation's prompt
cache by it, also for a task read back or a run that ended. `RequestRecord::Latest` holds a
`LatestRequest` with its send time (`sent_at`), its input (`input_tokens`, with
`cached_tokens` and `cache_write_tokens`) and, for a Claude Code model, the lifetime its latest
cache write showed (`cache_lifetime()`). The cache expires about `sent_at` plus the lifetime.
It is the `sent_at` of the request's `ModelRequestStarted`. In arko's own runtime that is just
before the provider call, after any credential refresh. Claude Code sends a Claude Code model's
requests itself, so there it is the response's first streamed token, a few seconds late, and a
host takes a margin off. Only a request whose response finished counts. A request to the refusal
fallback's model, a Claude Code subagent's request, and a request that failed or whose stream
Claude Code gave up on leave the record as it was.
`RequestRecord::NoRequest` means nothing of the conversation is cached, as in a new task, and
after a handover, a compaction, a cut back or a branch until the next request is answered. A
task saved before the record existed reads as `RequestRecord::Unrecorded`, whose cache isn't
known. arko_workflows' `TaskInfo::latest_request` has the same without reading the task.

### Keeping a cache warm

`AgentRuntime::refresh_prompt_cache(task, registry,
skill_prompt_context)` keeps a waiting task's cache from expiring. It sends the task's next
request (system prompt, tools, conversation) with a short ping after it, the output capped
where the provider allows (one token on Anthropic, OpenAI's minimum of 16, none on the
ChatGPT backend, and the ping asks for one word), discards the reply, and returns
`CacheRefresh` with the request's usage and output limit. A task waiting with calls that have
no results yet (paused for an approval) can't take a message after them, so its last request
goes again unchanged (`resent_last_request`). A provider that refuses the limit gets the
request once more with 1,024, and `refused_cap` holds its error. Thinking settings stay as the
task's requests have them, so the refresh reads the cached conversation. A Claude Code task
pings a fork of its session that Claude Code doesn't save
(`--fork-session --no-session-persistence`). Nothing is added to the task. Gemini, OpenRouter
models other than Anthropic's, Anthropic's on OpenRouter with reasoning on (OpenRouter derives
the thinking budget from the output limit), a manual Anthropic thinking budget, and a task
that has made no request with its current prompt return `arko_ai::Error::UnsupportedFeature`.
Opt-in live tests check each route (`cargo test -p arko_agents keep_warm_live -- --ignored`,
with the route's API key set).

| Situation | Action | Cache effect |
| --- | --- | --- |
| The reset is far off | `Pause`, so the rest of the window isn't spent before someone decides | The request that resumes after the cache expired reads the context uncached, once |
| The reset is close | Keep going, with `UsageLimitPolicy::WaitUntilReset` to wait out the limit if it's reached first | One uncached read once a long wait ends |
| The reset is close and the task shouldn't stop | `SlowDown { delay_ms }`, to stretch what is left until the reset | None while `delay_ms` stays well under the cache lifetime |

`SlowDown` spends the same usage over more time, so it only helps when the reset comes
before the rest of the window runs out. A delay that reaches the cache lifetime makes every
request after it miss the cache, which uses the window up faster than no delay at all. The
runtime logs a warning, once per run, for a delay within 30 seconds of the lifetime (for a
Claude Code agent offered the `Agent` or `Task` tool, of its subagents' 5 minutes).

## Claude Code models

An agent whose model is a Claude Code model runs in a session of the user's installed
Claude Code CLI, under its login, instead of through `LLMClient` requests (see
[Claude Code](arko_ai-guide.md#claude-code) in the arko_ai guide). Claude Code runs the agent loop. The runtime drives the session
and keeps the task, its events, commands, approvals and handovers as for any agent.
Nothing else changes for a host, because `AgentRuntime::run_task` picks the Claude Code runtime
from the model's provider. The reply and the model's thinking stream as Claude Code streams
them (`AssistantResponseChunk` and `ReasoningChunk` from its partial messages, a few tokens at
a time, while a subagent's stay its own), and Claude Code's retries of a failed request are
reported as the runtime reports its own, with `ErrorEncountered` needing no decision, then
`RetryScheduled` with the attempt, Claude Code's delay, whether it waits out a rate limit and
Claude Code's most retries.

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
    // Claude Code's own tools, next to the agent's arko tools.
    available_tool_names: ClaudeCodeTools::editing(),
    ..AgentToolConfig::default()
})
.claude_code(ClaudeCodeSettings::default())
.build()?;
```

### Tools

The agent's arko tools (`complete_task`, `ask_user`, `message_user`, a
workflow's `send_message`, custom tools) are served to Claude Code in-process as the MCP
server `arko`, so the model sees them as `mcp__arko__<name>` (the system prompt says so). A
hub's `mcp` tool is served the same way, as `mcp__arko__mcp`, and is how a Claude Code agent
reaches its servers. They run as for any agent, with the execution middleware, result
interception and time limits, and a call is settled after a stop by `Tool::recovery_mode_for`.
A tool whose definition sets `read_only` is served with the MCP annotation `readOnlyHint`, and
Claude Code runs a response's calls to such tools at the same time instead of one after
another. The built-in `read_file`, `list_files`, `load_skill` and `terminal_status`, a
workflow's `read_memory`, `list_memories`, `list_recipients` and `list_agents`, and the MCP
tools their servers mark read-only set it. With `text_reply_as_message` on, a turn that ends without `complete_task` sends
its final text as `MessageToUser` before the runtime's note. With `text_reply_ends_task`
on, a turn that ends with text completes the task with it, and `complete_task` isn't
served. The turns Claude Code is told to end (after an `ask_user` that waits, for a
handover report or a `/compact`) and the turns arko interrupts aren't replies. An `ask_user`
that doesn't wait (with `async_questions`) returns its ids at once and the turn goes on, as
in other runtimes. Claude Code's built-in tools (`claude_code::BUILT_IN_TOOLS`, such as `Read`,
`Edit`, `Bash`, `Grep` and `WebFetch`) are offered when `available_tool_names` lists them, and
only then. `ClaudeCodeTools::{read_only, editing, shell, web, all}` list common sets. A
name that isn't an arko tool is offered as a built-in, so tools a newer CLI adds can be
listed too.

### The gate

Every call, built-in or arko, first passes a `PreToolUse` hook the runtime
answers:

| Setting | Applies to built-ins | Notes |
| --- | --- | --- |
| Offered tools | Yes | A tool not listed is refused with a result saying it's not available |
| `auto_approve_tool_use` and approvals | Yes | A call that needs approval goes to a permission request that waits for `ApproveToolUse` or `RejectToolUse` (`ToolCallAwaitingApproval`, `AwaitingToolApproval`), with `user_command_timeout_seconds` and `HostDecisions` as usual. `custom_tool_output` becomes the call's result instead of running it, and `message_to_agent` comes with the result |
| Workspace path policy | Yes | On the path inputs of `Read`, `Write`, `Edit`, `MultiEdit`, `NotebookEdit`, `Glob` and `Grep` (`claude_code::built_in_path_parameters`) |
| Execution middleware | Yes | `before` in the gate (a rejection, pause, failure or cancellation applies as for any call) and `after` once the call ran |
| Terminal command guard | `Bash`, `PowerShell` | The command must pass [`CommandGuard`](interactive-terminals.md) for the working directory, where each `Bash` call starts (arko starts the CLI with `CLAUDE_BASH_MAINTAIN_PROJECT_WORKING_DIR=1` unless `ClaudeCodeSettings::env` sets it). `ClaudeCodeSettings::{allow_commands_outside_workspace, allowed_command_paths, dangerously_allow_all_commands}` are its opt-ins, and `ClaudeCodeSettings::command_rules` its [command rules](interactive-terminals.md#command-rules) (none by default), such as read-only git |
| Result interception | No | Claude Code produces a built-in's output. A workflow rejects a distiller aimed at one |
| `tool_timeout_seconds`, `parallel_safe` | No | Claude Code runs its built-ins. `validate` rejects these settings for them |
| `ToolErrorPolicy` | Arko tools only | A built-in's failure (a command that exits non-zero, say) is its result |

`AskUserQuestion`, `ExitPlanMode` and `EnterPlanMode` can't be offered (they would bypass
the host, so ask with `ask_user`). Claude Code shows a refused call to the model as
`PreToolUse:<tool> hook error: <reason>`, so the gate's reasons say who refused it and why
(`arko did not run this Read call: …`). A call held for the handover report says it isn't
an error.

### Sessions

`ClaudeCodeSettings` sets the CLI (`cli_path`, and `cli_args` for one run
through an interpreter), `env`, whether the agent's system prompt replaces Claude Code's
(`replace_system_prompt`, appended by default), and the user's settings files the
session loads (`setting_sources`, none by default, with `--strict-mcp-config`, so the
agent behaves the same on any machine). The reasoning effort of an `Anthropic` or
`AnthropicAdaptive` reasoning config becomes `--effort`, `anthropic_fast_mode` Claude
Code's fast mode, and `anthropic_cache_ttl` (or `long_prompt_cache`, 1 hour or 5 minutes)
the main conversation's prompt-cache TTL (Claude Code's `promptCacheTtl` setting).
Without either, Claude Code caches for 1 hour on a
Claude subscription within its usage limits and 5 minutes on an API key. Its subagents
(the `Agent` tool) and helper requests cache for 5 minutes regardless, so any stop longer
than about 4½ minutes (an `ask_user` answer, an approval, an error-recovery decision, a
`SlowDown` hold, a paused workflow) loses the subagents' caches, even when the main
conversation's lasts an hour. 1-hour cache writes are recorded
(`UsageInfo::cache_write_1h_tokens`) and counted at the 1-hour write rate in the list-price
estimate. Under a subscription nothing is billed, and they count against the plan's
usage. When the CLI is billed per token instead (an API key, cloud credits, a host-managed
provider), set `ClaudeCodeSettings::metered_billing`, so each call's list-price estimate is
its billed cost and counts against workflow budgets. The session lives while the task is in progress. A wait for an
answer (`ask_user`) or an error-recovery decision closes it, and the task resumes it
(`Task::claude_code_session`) when it continues. A turn that ends without `complete_task`
gets a note asking the model to continue or complete. After 10 in a row the task is
interrupted. If the CLI exits, or a turn ends in an error Claude Code's own retries
didn't recover from, the error policy decides. The pausing policies pause (`RetriesExhausted`, or
`NonRetryable` when the CLI can't start), and the others return `Interrupted`. `ContinueAfterError` and `ApproveErrorRecovery` resume the session.

### Context and usage

`InjectContext` and the turn-context source's context reach the
model with the next tool result (`PostToolUse`), or with the next message. What the user
typed (`TurnContext::user_content`) reaches it at the same point as a message from the
user. The task's conversation records them after that result, as a `# Workflow context update`. The
conversation mirrors the session's (the task's messages, the model's text and calls, and
their results) as a record for hosts. Subagents' messages aren't included. Usage is
recorded per request from Claude Code's stream events (its final `message_delta`), with the
whole input, adding Anthropic's exclusive uncached, cache-read and cache-write counts, and
the output with thinking. It is billed as a subscription (nothing per call, and the cost is
the estimate at list prices).

### Monitors and limits

Claude Code's `rate_limit_event` is reported as
`PlanUsageReported` (its five-hour window as the primary one, its seven-day window as the
secondary) and attached to the requests after it, and the plan-usage threshold applies.
The event's flags about extra usage are in `PlanUsage::extra_usage`. Each run asks Claude Code
for its usage data (`get_usage`) without waiting when its turn starts, so a chat asks at each
message, and an event asks again when the last ask is over five minutes old. A turn that ends
with plan usage reported asks once more and waits up to a second for the answer, so the plan usage
is current when the turn is over. A task that already completed doesn't ask. The answer adds the
monthly limit, the credits used, the currency and its decimal places to a report of its own when
it comes after an event, and to the reports after it. A Claude Code that doesn't answer leaves
the flags alone.
`Pause` interrupts the turn and pauses as a monitor. `SlowDown` holds each tool call (and
so the request after it) for its delay while usage stays over the threshold, and a
cancellation or suspension ends the hold at once. A turn that fails while Claude Code
reports the plan limit reached pauses with `ErrorRecoveryCause::UsageLimit` and its reset
(`UsageLimitReached`), so a workflow's automatic recovery waits for it. Under
`UsageLimitPolicy::WaitUntilReset` the runtime waits until the reset itself (as for other
agents, when the wait fits `max_wait_ms`) and resumes the session. The cache monitor judges the main conversation's
requests.

### Errors

A session that can't start (the CLI is missing or exits at once) pauses with
`ErrorRecoveryCause::NonRetryable`, and so does a turn that ends in a failure retrying
doesn't fix, by the error's kind (`arko_ai::ErrorKind::from_claude_code`):
- Claude Code can't authenticate (`Authentication`, when it isn't signed in or its login
  expired or was revoked). Claude Code starts without a login and reports it on the first turn,
  as an API error message whose `error` is `authentication_failed` (or a result whose
  `api_error_status` is 401).
- Its account can't be billed (`Billing`, from `billing_error`, `account_on_hold` or HTTP 402).
- Its organization or plan may not make the request (`Permission`, from
  `oauth_org_not_allowed` or HTTP 403).

The runtime reads those fields, and the pause records the kind. A session that fails otherwise (the CLI exits, or a turn
ends in an error Claude Code's own retries didn't recover from) pauses with
`RetriesExhausted` (`UsageLimit` at a plan limit), under the pausing error policies.
Every pause, also one taken after a turn (a tool error under `PauseAndAwaitApproval`, a
completion a verifier couldn't review, the execution middleware's `PauseTask`), is
reported as in arko's own runtime, with the pause's state change and then the
`ErrorEncountered` a host answers. A workflow's error recovery policy decides it by its
cause. Under `ErrorRecoveryPolicy::Automatic` a session that can't start, sign in, bill
its account or make the request (or a standing refusal) fails the run, with the cause and
kind in `TaskState::Failed`, and a failed session is resumed after the policy's wait.

### Refusals

By default Claude Code retries a refused request on a fallback model it
chooses. The runtime reports it as `RefusalReceived` then `RefusalFallback`, and a model
switch for availability as `ModelRerouted`. Claude Code keeps the rest of that session on
the fallback model (for example from Opus 5.5 to Opus 4.8 after a `cyber` classifier refusal).
Each call's `ModelCallUsage` names the model that served it, and the list-price estimate
uses that model's prices. A handover starts a new session, on the configured model. The
refused call's `ModelCallUsage` has `stop_reason` `"refusal"` and the API's `stop_details`,
and `RefusalReceived` takes its explanation from them when Claude Code's message leaves
it out. A refusal that stands (no retry ran) is
`RefusalReceived`. With `refusal_fallback` (a Claude Code model), the session switches to
that model (`set_model`) for one turn, asks it to continue, and switches back, and a
refusal on that turn stands. Without it, the task pauses with `ErrorRecoveryCause::Refusal`
under the pausing policies. The refused request stays in Claude Code's conversation, so
`ResolveRefusal` doesn't apply. It is answered with an `ErrorEncountered` needing a
decision, and the task keeps waiting.

### Handovers

With `handover` set, the threshold is checked against each request of the
main conversation as Claude Code reports it. Once reached, the model's next tool call is
refused with the report request as its result (or, if its turn ends first, the request is
sent as a message). The report is the turn's text, and a fresh Claude Code session starts
from the seed and the report. Claude Code's own auto-compaction is off for such an
agent (`autoCompactEnabled: false`), so it never replaces the conversation first. A turn
that goes over the model's input limit hands over without its last step, as in arko's own
runtime. The session resumes at the message that ended the last request Claude Code
answered (the CLI's `--resume-session-at`), and the report request there starts with
`STEP_LEFT_OUT`. This happens once per handover, so a report request that goes over the
limit as well ends the run on the error.

### Compaction

With `HandoverConfig::compact_in_claude_code`, the agent compacts instead
of handing over, at the same threshold (and on `RequestHandover`). Once the threshold is
reached, the model's next tool call is held and its turn interrupted, and the runtime
then sends Claude Code's own `/compact` into the session. The agent goes on in the same
session from Claude Code's summary, with a message that names the calls held and asks it
to continue. A conversation whose last turn ended over the threshold compacts as its next
session starts, before the new input, and so does a request sent while no session runs
(commands sent then are handled as the next session starts). A turn that fails over the
model's input limit compacts at once. When Claude Code doesn't compact (no
`compact_boundary` before the `/compact` turn ends), the agent hands over instead, and
leaves out its last step as above when the report request goes over the limit too. Each
compaction, the runtime's or Claude Code's own, is reported as `ConversationCompacted`
with the size before and after, and the task's conversation keeps every message. Tools
observing the conversation start over, the cache monitor judges the compacted
conversation alone, and `HandoverHook::on_compaction` can give the agent context again
(arko_workflows gives it the standing notes), sent with its next input.

A task moved to another directory (`Task::move_to`) keeps its Claude Code session in the
directory the session started in, where Claude Code finds it, and the CLI gets the new
directory with `--add-dir`. The runtime changes each call of Claude Code's own tools so that
it runs in the new directory, where the command guard and the path policy judge it. A `Bash`
command starts with a `cd` into the directory (`Set-Location` for `PowerShell`), a `Glob` or
`Grep` without a `path` searches it, and a relative `path` is made absolute from it. The
change travels in the answer to Claude Code's `PreToolUse` hook (`updatedInput`), or in the
approval for a call that waits for one, and the host still sees those calls as the model
wrote them. Claude Code makes the `file_path` of `Read`, `Edit` and `Write` (and the
`notebook_path` of `NotebookEdit`) absolute from the session's directory before the hook runs.
The runtime maps a path under that directory and outside the task's workspace to the same path
under the task's directory, and the path policy, the host and the CLI all see the mapped path.
A path inside the workspace stays as it is. The match resolves links as the path policy does,
so a link to the session's directory counts as the directory, and on Windows so do another
case and a `\\?\` prefix. The part of the path below it keeps its names as written.

`examples/claude_code_agent.rs` runs an agent with Claude Code's read-only tools and a
handover threshold, printing its calls, usage and handovers (with `--compact`, Claude Code
compacts at the threshold instead). `examples/claude_code_move.rs` moves a task after its
first run and prints where `Bash`, `Glob`, `Grep` and `Read` run, then where the framework's
`terminal_start` runs. On Windows it adds `PowerShell` and runs `terminal_start` with cmd.exe
and with PowerShell. With `--ask`, each call waits for an approval. They use the CLI's login
and count against its plan usage. The tests run a scripted fake CLI
(`tests/fixtures/fake_claude_agent.py`) and need Python 3 (`ARKO_TEST_PYTHON` selects the
interpreter).

## Conversation handover

A long task's conversation grows until its cost and quality suffer. A handover replaces
the conversation, in the same task, with a fresh one that starts from the task and a
report the agent writes. The task keeps its ID, state, budget and usage history, so a
host that addresses the agent by name or task ID sees no restart.

```rust
use arko_agents::HandoverConfig;

let config = AgentConfig::builder(id, name, llm_config)
    // ...
    // Hand over at 40% of the model's input limit, or 200K tokens, whichever is lower.
    .handover(HandoverConfig {
        at_input_tokens: Some(200_000),
        at_context_fraction: Some(0.4),
        report_request: None,
    })
    .build()?;
```

### The request

Before a model request, once that request is estimated to have at
   least the threshold's input tokens (the lower of `at_input_tokens` and
   `at_context_fraction` of the model's input limit, and the fraction is ignored for a model
   whose limit is unknown), or after a host sent
   `UserCommand::RequestHandover`, the runtime adds a user message asking for the report
   (`DEFAULT_REPORT_REQUEST` for an agent that gives it with the `handover_report` tool,
   `DEFAULT_TEXT_REPORT_REQUEST` for one that replies with it, or `report_request` for
   either, at most `MAX_REPORT_REQUEST_BYTES`, 8,000 bytes, so it fits a Claude Code hook)
   and emits `HandoverRequested`. It waits
   for a boundary where a user message can go, so not while calls wait for results, and not
   for a refusal fallback's request. A conversation whose first request was already over
   the threshold doesn't hand over (the fresh one would start over it too). A warning is
   logged once. The estimate is the latest request's reported input plus what the
   conversation gained since, the reply (at least its reported output tokens) and the
   turn's tool results, at the bytes-per-token ratio calibrated from the task's own
   requests (the [overflow guard](#tool-result-size)'s calibrated estimate, not the
   10-bytes-per-token lower bound it decides by). So a turn whose results take the
   conversation over the threshold hands over before the request that would carry them,
   not one request later. `HandoverRequested` and the record keep the latest request's
   reported input. The Claude Code runtime checks the latest request's input, as Claude
   Code reports it.
### The report turn

With native tool calling, an agent with `handover` set is
   offered the `handover_report` tool from its first request and gives the report as the
   tool's `report` argument. An agent told that every response must call a tool can keep
   to that while it writes the report. Other agents (output-based tool calling, Claude
   Code, and a host's request to an agent without `handover`) reply with the report as
   plain text. The request asks for the task, what was done and the evidence, decisions,
   where it stopped, the next steps, what it is still waiting for and from whom (such as
   a reply to a question it sent), and every message it hasn't fully answered, with what
   it meant to reply. Context that arrives from the moment the report is requested (injected
   context, the turn-context source's, file-tree changes) is held in
   `Task::pending_context_injections` and added to the fresh conversation, not the one
   being replaced, so a message that needs a reply is read in full after the handover.
   Other tool calls in this turn are rejected with a result saying the report is due,
   except `complete_task`, so a task that is done completes instead. A reply without the
   report gets a note, and the request stands. For an agent offered the tool that is a
   reply without a tool call, and for the others a reply without text. A `handover_report` call
   made when no report is due, or without a report, is rejected. The tools offered don't
   change, so the request keeps its cache prefix. A report given with the tool waits in
   `HandoverRequest::report` until the next turn boundary, once the turn's results are in,
   so a task stopped in between still hands over when it runs again.
### The fresh conversation

`Task::start_fresh_conversation` clears the messages (and
   what refers to them, such as runtime-message indices, a refused input, the ChatGPT turn
   state and the user-message count) and keeps the system prompt, the pending context injections,
   and the task's usage. Its first message is the seed's text, framed as a task prompt
   (with the initial environment details and reminder), by default the task's
   `initial_task_prompt`, then `# Handover report`, a sentence saying the conversation
   was replaced, and the report, followed by the task's images (`Task::initial_images`). The
   runtime then resets what it tracks about the old
   conversation. Tools observing the conversation start over
   (`Tool::reset_context`), the file tree is sent in full again, and the cache monitor
   judges only the fresh conversation's calls (`Task::conversation_usage_start`). The
   first call of the fresh conversation has no input delta. `ConversationHandedOver`
   carries the report, and `Task::handovers` records each handover
   (`HandoverRecord { at, input_tokens, replaced_messages, report }`).

`Task::initial_task_prompt` is not changed. A task saved during the report turn keeps
`Task::handover_requested` and hands over when it runs again. Continuing a completed task
clears it.

### Chats

A chat (`AgentToolConfig::chat`, see [Tool calling modes](#tool-calling-modes))
hands over without a tool, so its requests stay without tools. It is never offered
`handover_report`, even with `handover` set, and replies with the report in text. The
report request is `DEFAULT_CHAT_REPORT_REQUEST` (or `report_request`, read through
`HandoverConfig::chat_report_request`), which asks for a summary of the conversation that
leaves the user's latest message unanswered. The fresh conversation starts from that message
instead of the task's first one. `HandoverSeed::for_chat` restates the user's messages since the
model's last reply (`handover::unanswered_user_messages`), followed by the summary, and
their images go into the same first message. The model then answers that message from the
summary, and its reply ends the task as usual. The workflow engine's hook does the same for
these agents. A host turns it on as for any agent, with `handover` and a threshold, a
`HandoverThreshold`, or `UserCommand::RequestHandover`. A chat on a Claude Code model writes
its summary at the start of its next run, before the host's new message, because its turns end
with a reply and no tool call, so the report request can't reach it during one. The new message
waits for the fresh session, which answers it.

### Hosts

`AgentRuntime::with_handover_hook` takes a `HandoverHook`, whose
`on_handover(task, report)` is called while the task still holds the old conversation and
returns the `HandoverSeed { task_prompt, context }` that starts the fresh one
(`HandoverSeed::for_task` is the default). A host that tracks what a conversation holds
(messages delivered into it, files it read) updates its records there, and can restate
the task without material the report covers and add context after the report. Its
`on_compaction(task)` is called after Claude Code compacted a Claude Code agent's
conversation, and returns context the agent gets again with its next input. Its
`handover_config(task)` can give the fresh conversation another configuration with the
task's model, such as the one a host now runs the agent with where the task keeps an older
one it was saved with. Its tools and a system prompt written from it apply from the fresh
conversation's first request, which writes the prompt cache afresh anyway, and the task
keeps it. Its skills are loaded and set up again when they differ from the task's, with a new
`load_skill` and the prompt's skills section, or neither without skills. One with another model,
one that isn't valid, or one whose skills don't load is left out with a warning. The
arko_workflows engine does all three for every agent it runs.

`Task::request_report(request)` asks for the report alone, without a handover, such as before
the work goes on in another conversation on another model. The task's next run sends `request`
(by default `DEFAULT_REPORT_ONLY_REQUEST`, or `DEFAULT_TEXT_REPORT_ONLY_REQUEST` where the report
is a reply, and at most `MAX_REPORT_REQUEST_BYTES`) and rejects every other call, `complete_task` included, until the report comes. The
task then completes with the report as its summary, and the conversation keeps the request and the
report. Context that arrives meanwhile waits for the task's next run. A Claude Code agent writes it
in a copy of its session (a fork) that the task goes on in, so the session is left as it was for a
host that puts the task back, also when it compacts in Claude Code, and neither runtime waits for a
plan's usage limit to reset during it. An error that ends the request pauses the task for error-recovery
approval whatever the `LLMErrorPolicy`, so the host hears its cause. It takes a task that is
completed, awaiting the user's answer, or cancelled, whose open turn is settled first, and calls
the task was running when it stopped are answered as in doubt, not run again. The copy of the
session is a Claude Code transcript like any other, which Claude Code's own cleanup removes after
`cleanupPeriodDays` of its user settings (30 days by default). Claude Code skips that cleanup in
the runtime's sessions, which start with `--setting-sources=`, so a later Claude Code process that
reads the user's settings does it.

`AgentRuntime::with_handover_threshold` lets the host change when tasks hand over. Use
`HandoverThreshold::set` to change the shared threshold on every clone, or `with_each` to
choose a size by the run's configuration and task ID. The runtime checks the per-run
size first, then the shared size, then the configured size. Use `with_most` to cap any
of them, leaving room for the report under each model's input limit. Changes apply from
the next check without changing the prompt cache. The threshold isn't saved with the
task.

## Refusals

A refusal is never retried unchanged. The runtime emits `RefusalReceived` with the
`arko_ai::Refusal`, then `RefusedInput`, and handles the refusal as an error that can't
be retried, so the task pauses or is returned `Interrupted`, as the error policy decides.

A model's own refusal (`RefusalSource::Model`, such as an OpenAI structured refusal) stays
in history, so the model can see what it declined. Its tool calls are not run (announced
calls get `ToolRejected` with the reason `turn refused`) and are not kept. In native mode
the refusal explanation becomes the turn's text when the turn has none. In output-based
mode the explanation replaces the text, or without one, the text is kept without its
tool-call markup. A turn left without text is not kept. Classifier and content-filter
refusals are removed from history.

### Changing the refused input

`RefusedInput` lists the user messages after the last
assistant turn, each a `RefusedMessage` with its `message_index`, `runtime` and
`runtime_text` flags, `tool_results` (by provider call ID), and image count (images inside
its tool results included). It is also
kept in `Task::refused_input` until the refusal is resolved, recovery is approved, or a
later turn completes. Messages the runtime added (file-tree updates, error and recovery
notes, requests to continue) are marked `runtime` and cannot be changed, and neither can
a recovery note beside native tool results (`runtime_text`). While the task awaits
recovery approval, `UserCommand::ResolveRefusal { changes }` applies a list of changes.
For a task returned interrupted, call `Task::resolve_refusal(changes)` before running it
again. The changes apply together or not at all. An invalid one emits `ErrorEncountered`,
and the task keeps waiting.

| `RefusalResolution` | Effect |
| --- | --- |
| `RephraseUserMessage { message_index, text }` | Replaces the message's text and keeps the sections the runtime appended to it (`# Initial Environment Information`, `# Current Environment Information (updated this turn)`, `# Reminder`). In a message with tool results, it replaces the text beside them, such as a native `ask_user` answer. The text must not be empty. Rephrasing the task prompt applies its `output_based_only` markers and updates `Task::initial_task_prompt`. |
| `RemoveUserMessage { message_index }` | Removes a message without tool results. At least one user message not added by the runtime must remain. |
| `RemoveImages { message_index }` | Removes a message's images, such as tool screenshots, both those inside its tool results (which keep their text) and its own, with the descriptions the runtime added before them. |
| `RedactToolResults { call_ids, replacement }` | Replaces tool outputs' text. Each call stays paired with its result. Images inside the results stay. Remove them with `RemoveImages`. |

The refused input must still be the conversation's last input, followed at most by the
kept refused turn. The refused turn is removed, the changed input is sent as it is, and
tools that track the conversation observe it from the start again. Change a task's input
this way rather than with arko_ai's `Conversation` methods (`rephrase_last_user_turn`,
`remove_last_user_turn`, `redact_tool_result`), which do not update the task's record of
runtime messages or its refused input. `ApproveErrorRecovery` continues without a change.
After a model's own refusal, which stays in history, the next input is then usually only
the runtime's recovery note, which cannot be changed if the model refuses again.

### Fallback model

The opt-in `AgentConfig::refusal_fallback` is an `AgentLLMConfig` on
the configured model's provider. A fallback on another provider is rejected, since
providers cannot replay each other's turns. A refusal from the configured model is
reported (with its `RefusedInput`), and the same input goes once to the fallback model
(`RefusalFallback`). The refused turn is not kept. The fallback's response continues the
task, and later turns use the configured model again. The pending fallback is saved with
the task (`Task::fallback_for`), survives a monitor pause, and holds back context updates
(saved with the task too) and file-tree changes until it has answered. If the fallback
also refuses, the refusal stands and can be resolved as above. A fallback request that
fails otherwise is recovered from like any request, by its own error. A dropped
connection, server error or rate limit is retried to the fallback model, and when
recovery ends the task pauses with that error's cause (`RetriesExhausted`,
`NonRetryable`, ...) with the fallback still pending, so continuing
(`ContinueAfterError` or `ApproveErrorRecovery`) sends its request again, unchanged. No
error note is added, and a note or message given with the command waits as context
until the fallback has answered. Resolving the refusal instead sends the changed input
to the configured model.

Across the two models, the ChatGPT turn-state token of one is not sent with the other's
requests. OpenAI reasoning is replayed between them only when both are `Provider::OpenAI`
models of one Codex compaction family (the GPT-5.6 and GPT-6 models). Otherwise it is
dropped, together with the IDs of that response's other items, which the Responses API
would reject without their reasoning. Anthropic thinking is kept. Gemini thought
signatures and OpenRouter `reasoning_details`, including those of `openai/*` models, are
replayed unchanged, and a different model of the same provider may not accept them.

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
