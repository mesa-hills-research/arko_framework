# Defaults to know

These defaults have the most effect on how agents work. The
[reference map](reference-map.md) lists every public setting, its default, and what
happens if you omit it. It also covers opt-ins and persistence compatibility, with
links to the code and the crate guides.

## Tool results and replies

Arko's own runtime enables `ToolResultLimits::overflow_guard` by default. The guard
shortens an agent's tool results only when the next request would certainly exceed the model's
input limit. It checks a lower bound on the request size by counting the turn's
additions at 10 bytes per token. If the provider still rejects a request as too long,
the runtime shortens the largest new result and resends the request up to twice. See
[Tool result size](reference-map.md#tool-result-size-arko_agents).

Result caps are opt-in. `ToolResultLimits::max_result_tokens` and
`PerToolConfigOverride::max_result_tokens` both default to `None`. To enable line
ranges in `read_file`, set `AgentToolConfig::read_file_line_ranges` (default `false`).

By default, a plain text reply without a tool call triggers error recovery in native
mode. The agent gets a note asking it to call a tool. The following `AgentToolConfig`
settings change how the runtime handles replies. All three default to `false`.

- `text_reply_as_message` sends the reply to the user as a message. The built-in
  `message_user` tool sends a message regardless of this setting if you list it.
- `text_reply_ends_task` completes the task with the reply as the summary. The agent
  doesn't get `complete_task`. This works in native mode and with Claude Code and
  Antigravity models. You can't combine it with `text_reply_as_message` or use it on
  a verifier agent or an agent a completion verifier reviews. See
  [Tools](reference-map.md#tools-arko_agents).
- `chat` makes the agent a chat. It has no tools and ends the task with a text reply.
  A workflow omits its recipient list and tools for messaging, memory, and subagents,
  along with any registered tools. A handover asks for a text summary. An empty tool
  list alone doesn't enable chat, so the agent still gets the workflow's tools.

With `text_reply_ends_task`, an agent that returns neither text nor a tool call gets
a note asking for a reply. If the reply is optional, the task completes with an empty
summary once the model finishes the response. For example, a host might start a run
for news rather than in response to a user's message. `Task::reply_optional` defaults
to `false`.
In arko_workflows, set it with `RunOptions::reply_optional` or
`ContinueOptions::reply_optional`.

## Background calls and monitors

To move a call to the background, give the runtime a terminal manager with
`AgentRuntime::with_background_jobs` or `WorkflowBuilder::background_jobs`. The host
must move the call unless you set an automatic timeout with `set_background_after`
(default `None`). The host's time limit still applies in the background. See
[Moving calls to the background](arko_agents-guide.md#moving-calls-to-the-background).

An agent can use monitors (`monitor_start`, `TerminalManager::start_monitor`) only
if its allowlist includes the monitor tools. It gets at most one monitor update per
minute across all its monitors. A monitor keeps running after an alert unless the
agent sets `once`.

Timed monitors last at most 30 minutes unless rearmed. Set `lasts` to `session` for
a monitor that doesn't expire. Hosts that report whether workers are running (including
workflows with subagents) also offer `while_workers_run` to extend a timed monitor
until the last worker finishes. A `standing` monitor lasts the session and pauses
while no workers are running.

An expiry warning wakes an idle agent only within 2 hours of the user's last message
(`set_warning_wakes_within`). If the host supplies the prompt cache expiry time, the
warning wakes the agent before then. See [Monitors](interactive-terminals.md#monitors).

## MCP and skills

Each `McpHub` starts its own process for each MCP server (`McpServerConfig::shared`
is `false`). A server has 60 s to start and list its tools. Workers can access the
server through `mcp` (`McpServerConfig::workers` is `true`). See
[The MCP hub and the mcp tool](arko_agents-guide.md#the-mcp-hub-and-the-mcp-tool).

Every agent and model gets the list of skills unless a skill restricts access with
`models` or `workers: false`. In `SkillsConfig`, `model_names` is empty (no model
filter), `only` is `None`, and `subagent` is `false`. Workflows enable `subagent` for
subagent runs. `offer_when_empty` defaults to `false`, so a conversation that starts
without skills has no `load_skill` tool. Each call to `load_skill` reads the skill
sources again. A missing `SkillSource` directory triggers a warning unless marked
`optional`. See [Skills](arko_agents-guide.md#skills).

## Models and error recovery

Antigravity models require the `agy` CLI (1.5.14 or later) installed and signed in.
They use the Google plan and retain list prices for estimates. A private profile
holds the system prompt, tools, and Antigravity's copy of the conversation. If you set
a profile root, the next run resumes a saved session that finished its last turn.
Without a root, after an interrupted turn, or if the session can't be read, the run
starts from Arko's conversation record. This record omits earlier images and shortens
long tool outputs. Antigravity doesn't support prompt cache refresh.

If a turn ends because the plan quota ran out, the agent pauses at a plan limit. It
uses the reset time from `agy` if available, otherwise the time in the plan's usage
report. See [`AntigravitySettings`](../arko_agents/src/antigravity.rs).

Pauses and failures record error kinds (`arko_ai::ErrorKind`). A kind alone doesn't
stop a run. Workflows recover from errors automatically (`ErrorRecoveryPolicy::Automatic`).
After an agent exhausts its retries, the workflow waits and sends the request again.
At a plan usage limit, it waits until the reset. If the reset time is unknown, the
agent pauses and returns control to the caller. See
[Approvals and error recovery](reference-map.md#approvals-and-error-recovery-arko_workflows).

A client with both an OpenAI API key and a ChatGPT login sends OpenAI models that name no
route ([`Model::openai_route`](../arko_ai/src/model.rs)) by the route configured last.
`from_env` makes the login the default. A request whose route has no credentials fails
rather than going the other way. See
[OpenAI routes](arko_ai-guide.md#openai-routes).

A client uses one ChatGPT account unless you pass an ordered list to
`LLMClient::with_chatgpt_accounts`. The client switches accounts only when the backend
refuses a request because of a usage limit or exhausted credits or quota. It keeps
using an account while credits cover the requests. It checks higher-priority accounts
at most every 5 minutes and only during requests, not in the background. Use
`with_file_following` to let an account follow its Codex file to a different ChatGPT
account and `set_accounts` to edit the list in place. See
[Client and credentials](reference-map.md#client-and-credentials-arko_ai).

## Operator notes and graceful stops

Operator notes have no effect until someone posts one. To let another process post
notes, enable `WorkflowBuilder::control_folder`. Completion verifiers get only notes
addressed to them during reviews. Agents have no default reply hint
(`WorkflowBuilder::notes_reply_hint`). See
[Builder defaults](reference-map.md#builder-defaults-arko_workflows).

`Workflow::stop` skips the wrap-up unless the `StopRequest` asks for one. Timers start
only when a stop is under way. This includes both grace periods for `StopAwareCommand`
(10 s, then 5 s after `SIGTERM`). See
[Stopping tool calls](reference-map.md#stopping-tool-calls-arko_agents).

`Workflow::stop_run` and `stop_agent` take the same request to stop one agent run.
You must also choose `RunStopIntent::Retire` or `Relaunch`.

A stop request in the control folder (`notes::control::request_stop`) defaults to an
operator stop that retires the runs without a wrap-up. The workflow checks for requests every
second while agents run and reads only requests written after the workflow was built.
`runctl stop` requests a 600-second wrap-up.

## Background subagents

Enable [background subagents](reference-map.md#background-subagents-arko_workflows)
with `WorkflowBuilder::subagents`. The following defaults apply once enabled:

- Up to 4 subagents run at once (`max_running`). Additional runs wait in a queue.
- `max_depth` defaults to 1, so subagents can't start subagents. Callers keep
  `run_workflow_agent`. At higher limits, subagents of caller agents below the depth
  limit get the tools to start runs unless `SubagentHook::offers_start_tools` refuses.
- Stopping a subagent stops all its descendants with the same wrap-up. When a subagent
  ends, it stops its remaining subagents with a two-minute wrap-up.
- While a subagent's own subagents run, the workflow refuses its `complete_task` call
  up to five times in a row. It then accepts the report and stops the subagents. A
  subagent waiting in `wait_for_agents` doesn't count toward `max_running`.
- On resume, the workflow stops a subagent rather than relaunching it if its lead
  won't run again.
- A lead can link subagents as peers. Two peers can exchange up to 20 messages
  (`max_peer_messages`) before the lead must message either of them to reset the
  count. The lead gets copies only if
  `copy_peer_messages_to_lead` is set.
- A subagent directs `ask_user` to its lead (`questions_to_lead`). `ask_user` waits
  for an answer by default. If the host delivers answers later, enable
  `AgentToolConfig::async_questions` so the agent can pass `wait: false` and continue.
- Like a host-driven run, a subagent can recover from any number of failed model
  requests. Set `max_failed_requests` to fail the run after that many consecutive
  failures.
- A `workspace` must be inside the caller's directory unless `workspaces_anywhere`
  is set. Only a host with a `WorkspaceProvider` offers `isolated`.
- Workflow service calls above `max_active_calls` (4) fail immediately unless
  `queue_active_calls` is set.

## Indexing and search

For the full list, see [Defaults (arko_index)](reference-map.md#defaults-arko_index).

arko_index indexes every regular file under the root, including hidden and gitignored
files. It reads ignore files only with `FileRules::respect_ignore` (`--respect-ignore`)
and only at or below the root. It always skips `.git` directories and files,
`CACHEDIR.TAG` directories, and its own state directories. It lists binary, non-UTF-8,
and unreadable files in the report and continues without them.

Chunking, `index2` builds, and the inotify watcher (`watch2`) use every available CPU.
Set `ARKO_INDEX_THREADS` to override the thread count. Output is the same at any
thread count. The JSON index (`search::index`) and the polling watcher use one thread.

arko_index parses 53 languages and splits files along structural boundaries. Other
files use the bounded fallback. A chunk's context header (`scope`) lists the enclosing
definitions or Markdown headings. Chunk JSON format 2 added this header without
changing chunk boundaries or IDs. Chunk format 3 records Markdown front matter as file
metadata. Each Markdown scope starts with the title. Set `Options::front_matter_description`
to include the description. See [arko_index languages](arko_index-languages.md).

By default, an index supports lexical search on the path and source of each chunk.
Set `BuildOptions::lexical_scope` (`index2 --lexical-scope`) to index the scope too.
Enable dense search with `BuildOptions::dense` (CLI `index2 --embed MODEL`). The library
makes no network calls and reads no credentials. The examples support two options:

- Voyage through arko_ai with `VOYAGE_API_KEY`.
- Local models with `local-embed` (off by default). `--embed local` downloads
  nomic-ai/CodeRankEmbed into the Hugging Face cache on first use and runs it in int8
  on the CPU. Use `local:f32` for full precision. GPUs require `local-embed-cuda` or
  `local-embed-gpu` (both off by default). With the default `auto` device, int8 stays
  on the CPU. For f32, `auto` uses an NVIDIA GPU through CUDA or a discrete GPU through
  wgpu if the build and hardware support it. GPUs use f32 unless you request f16 or bf16.

The CLI saves the model in `STATE_DIR/dense.json` and reuses it on later `index2`
builds. Library callers use `DenseConfig::load` with `DenseBuild::from_config`.
Embeddings are cached by model and text, so a rebuild embeds only changed chunks.
The default text includes the path, scope, and source (`EmbedText::PathScopeSource`,
CLI `--embed-text`).

Each build publishes its generation for lexical search before embedding starts.
`index2::build` embeds before returning unless you set `DenseBuild::embed_later` and
call `index2::embed` separately. The CLI's `index2` returns immediately and embeds
in a background process unless you pass `--wait-embeddings`.

The background process finishes its current request and exits when its owner exits.
The owner defaults to the session leader on Unix and the parent on Windows. Use
`--owner-pid PID` to name a different owner or `0` for none. Dense and hybrid searches
use the vectors available so far and report coverage. A newer generation takes over
from an embedding run in progress and reuses its cached results.

Set a token cap for unattended builds (`DenseBuild::max_tokens`, `--max-embed-tokens`).
There's no default cap. The cap applies per embedding run. At the cap the run stops
and reports how much work remains. The generation stays searchable. Runs and searches
report the tokens billed.

Searches return ten results. The library's `SearchRequest` defaults to lexical search.
The CLI's `search2` defaults to hybrid search if the index has embeddings. Hybrid
search uses reciprocal rank fusion (k = 60, equal weights) on 50 candidates per side.

Dense search scans the int8 codes of every vector in memory (1 byte per dimension).
It rescores the best candidates with full-precision vectors for exact scores
(`Quantization::Int8`, `VectorIndex::Flat`). You can opt into exact f32 codes
(`--quantize f32`, 4 bytes per dimension) or Vamana graphs for very large indexes
(`--vector-index graph`). Embedding runs update the vector store in place, adding and
removing vectors only for changed chunks.
