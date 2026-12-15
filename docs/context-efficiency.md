# Context management

Arko sends exact changes to shared memory and the file tree during a run.
Background shell jobs report when they finish, and an overflow guard limits large
tool results.

A workflow can also use a model to summarize bulk tool output. Only the agents and
tools you select use these summaries. Interception events include the original
output, and workflows that persist their runs keep it in the event log. If an
agent needs the exact text of a distilled result like `read_file`, calling the
same tool again won't recover it.

## Memory reads

In an agent runtime, the `read_memory` tool from
[arko_workflows](../arko_workflows/README.md) returns a full, versioned snapshot on
the first read of a tier. Later reads return the exact change since the last
snapshot the agent received or an unchanged record. Request a fresh snapshot with
`full: true`.

If the text grew by appending, the change contains just the appended text.
Otherwise the change replaces one range of lines and can include deletions. If a
full snapshot is no larger than the change, the tool returns the snapshot instead.

Responses are JSON records with `tier`, `version`, and `kind`:

| `kind` | Meaning |
| --- | --- |
| `full` | `content` is the complete current text. |
| `append` | Append `content` to the text at `base_version`. |
| `replace` | At `base_version`, replace `delete_lines` lines starting at zero-based `start_line` with `content`. |
| `unchanged` | The text is unchanged. Adopt the returned `version`. |
| `partial` | `content` contains the last `max_chars` characters. `total_chars` is the length before truncation. |

Lines keep their newline terminators, so applying a change reproduces the current
text byte for byte. A version counts the tier's accepted writes. A `partial`
response is not a complete snapshot and does not establish a baseline. The
[API index](../arko_workflows/INDEX.md#memory) documents the full record contract.

The runtime keeps a baseline for each task and tier. It advances only when the
exact result enters the task's conversation, not while the tool batch is pending.
After a restart, resume, or conversation handover (`AgentConfig::handover`), the
next read returns a full snapshot. A handover resets the baselines in place. Start
a new runtime if your application replaces or compacts a conversation another way.

Custom runners can track delivery with two synchronous callbacks. Call
`Tool::reset_context(task_id)` to reset the baselines and pass the actual messages
sent to the model to `Tool::observe_context(task_id, message)`. Without
observations, reads return full snapshots.

Memory read results bypass result interceptors, including distillers. The
versioned protocol belongs to the agent tool, while `MemoryStore::read` and the Python
`read_memory` method return plain text.

## File-tree context

When file-tree environment details are enabled in `EnvironmentDetailsConfig`,
`file_tree_mode` defaults to `diff`. Before the first model call the runtime sends
the complete tree, within the configured depth (3 when unset) and ignore rules.
Before later calls it sends only visible additions, removals, type changes, and
identifiable moves. An unchanged tree adds no message. This works with native and
text-based tool calling. Configurations without `file_tree_mode` use diff mode.

Diff mode sends tree context as user messages at model-call boundaries, regardless
of the file tree's placement setting. `file_tree_mode: "full"` renders the full
tree at the configured placement instead. Agents can call `list_files` for a full
listing at any time, and a restarted or resumed runtime starts from a new full
snapshot.

The scanner sorts entries without following symlinked directories or reading file
contents. Notices track changes to the visible tree, including changes due to
ignore rules or depth, but not edits inside files. On Unix the scanner detects
moves when filesystem identity and metadata give an unambiguous match. On other
platforms or for ambiguous matches, it reports a removal and an addition. If a
scan fails, the runtime reports the failure, keeps the last successful baseline,
and tries again before the next call.

## Large tool results

By default, `read_file` returns the whole file, `list_files` returns the whole
tree, and command and MCP tools return everything they print. An 8 MB file
contains about two million tokens. A request that includes the whole file exceeds
every model's input limit.

### Read big files through the terminal

Use the [terminal tools](interactive-terminals.md) to read large or generated
files in parts. For data, logs, minified code, or generated sources, use `wc -l`
to count lines, `grep -n` to locate matches, and `head` or `sed -n '100,200p'` for
a range. A short script can print just the relevant data.

Terminal responses contain only a window of recent output. The full log stays on
disk. When agents have both the terminal tools and `read_file`, its description
includes this advice. Add it to the role instructions too if you expect large
files.

### The overflow guard is the safety net

Arko's own runtime enables the overflow guard (`AgentToolConfig::result_limits`)
by default for native tool calls. The guard uses the model's input limit, including
the window specific to ChatGPT OAuth. To estimate a lower bound on request size, it counts the turn's
additions at 10 bytes per token, more than a token ordinarily holds. If the
request might fit, the provider decides.

If the next request would certainly exceed the limit, the guard keeps just the
beginning and end of the largest results. A notice suggests terminal commands for
reading the rest. Without a terminal, it suggests `read_file` line ranges if
enabled or asks the agent to request less. If the provider still rejects the
request as too long, the guard shortens the largest new result further and resends
up to twice.

A result just under the limit stays intact. It can fill the context for one turn
before the next handover discards it. The runtime estimates the size of the next
request before sending it. If the results push the conversation past the handover
threshold, the handover happens first.

To keep a role from receiving large outputs, set
`ToolResultLimits::max_result_tokens` for all tools or
`PerToolConfigOverride::max_result_tokens` for one. Capped results keep the
beginning and end up to the cap. Prefer a cap to a hook that refuses large reads
because the same notice tells the agent how to get the rest. See
[Tool result size](arko_agents-guide.md#tool-result-size) for the settings and the
notice text.

### Ranges for agents without a terminal

`AgentToolConfig::read_file_line_ranges`
(off by default) adds `start_line` and `end_line` to `read_file`. Agents offered
ranges tend to read in short pieces, so turn it on only for agents that need to read
large files and have no terminal.

## Tool-result distillation

Register an optional distiller with `WorkflowBuilder::distiller`. Choose the
model, reasoning, target agents and tools, minimum input size in Unicode
characters, maximum output tokens, and instructions.

Use the names registered with `WorkflowBuilder::agent`, not `AgentConfig::name`.
`build` rejects unregistered agents and requires at least one target agent and one
target tool per distiller. Any tool that supports interception can be a target.
For example, target `read_file` to extract specific details from a large file if
the agent can work from a summary.

```rust,ignore
use arko_ai::{Model, OpenAIEffort, ReasoningConfig};
use arko_workflows::prelude::*;

let model = Model::openai_gpt_5_6_luna();
let distiller = DistillationConfig::new("bulk-research", model.clone())
    .reasoning(ReasoningConfig::openai(OpenAIEffort::High, false))
    .target_agent("researcher") // The registration name used below.
    .target_tool("search_documents")
    .min_chars(12_000)
    .max_output_tokens(model.max_output_tokens)
    .instructions("Preserve exact findings, qualifications, and source references. Remove irrelevant repetition.");

let workflow = Workflow::builder()
    // Name, workspace, and client as usual.
    .agent("researcher", researcher_config)
    .distiller(distiller)
    .build()?;
```

The default minimum input is 8,000 characters. Providers that accept an output
limit get 16,000 tokens or the model's maximum, whichever is smaller. An explicit
limit must be positive. Reasoning defaults to the provider's setting. If you
specify reasoning, it must match the provider.

Each request is independent, so distillation disables prompt caching when the
provider allows it. ChatGPT OAuth caches implicitly and rejects output limits. By
default the workflow sends neither setting on this backend. It sends an output
limit if you set one explicitly.

Reasoning tokens count toward the output limit on Anthropic and with OpenAI API
keys. GPT-5.5 and later and Claude Opus 5.5 reason by default. Leave room for both
reasoning and the summary. The example uses the model's own limit. A smaller limit
can truncate the summary. Truncated summaries are billed but discarded.

A distiller sees the task prompt, the tool name and parameters, and the raw
result. Its output is model-written, not a guaranteed-accurate transformation, so
keep source evidence reachable through tools. Interception events and the
`PostToolResultInterception` hook expose both the original and the delivered text.
Use a hook to retain source artifacts when needed.

Only a finished summary replaces the tool result, and every call is billed:

- If the model refuses or reaches the output limit, the workflow keeps the raw
  result without retrying. A retry would most likely have the same outcome.
- Any other early stop, a missing stop reason, or an empty summary counts as an
  interceptor error. The interception failure policy may retry the request before
  falling back to the distiller's input. Earlier interceptors don't run again.

Once the workflow run is stopped, cancelled, or aborted by a hook, distillers make
no further requests and leave tool output unchanged.

The workflow applies interceptors to the tool output, then distillers, then the
agent's overflow guard before sending the request. A distiller skips requests that
exceed its own model's input limit. It records the skip, leaves the result
unchanged, and incurs no charge. The overflow guard shortens the result if it's
too large for the agent's model too.

For very large outputs, choose a model with a larger input limit or limit output
in the tool itself. Use a tool limit if the raw fallback would be unsuitable.
`complete_task` and `ask_user` results are never
distilled, and `load_skill` results only when the agent's skills configuration
opts in (`SkillsConfig::load_skill_interception` in arko_agents). The
[API index](../arko_workflows/INDEX.md#tool-result-distillation) documents
configuration fields, records, and cost accounting.

## Background shell jobs

The [interactive terminal tools](interactive-terminals.md) in
`arko_agents::terminal` run commands as background jobs on Linux, macOS, and
Windows, accept input while they run, and notify the owning agent on completion.

Follow the same pattern for a custom shell tool. Return a job handle immediately
for long commands. For quick commands, allow a short, configurable foreground wait
and return the handle if the wait expires. Set the execution deadline separately.
The host runtime owns background jobs so they outlive the tool call. Include these
features:

- Starting a job returns a stable job ID, status, working directory, and log or
  artifact paths. Concurrency limits and execution deadlines are configurable.
- Send a short completion notice with the job ID, final status, exit code,
  relevant diagnostics, and log or artifact references. Preserve failure and
  cancellation details and report truncation. Support bounded range or cursor
  reads for logs and return only new output on repeated progress reads.
- The host monitors jobs and delivers notices through
  `SharedContext.messages` (`MessageBus::send` for a named recipient, or
  `inject_task` for an active task). A queued message does not start a model run
  on its own, so an idle owner needs a host continuation policy. Agents should not
  poll in a loop, and no separate polling agent is needed.
- For resumable workflows, persist ownership and notification IDs. Checkpoint
  queued deliveries before acknowledging them and deduplicate replayed notices by
  job or event ID. Before retrying commands with side effects, reconcile
  interrupted jobs against recorded state and artifacts.
- Provide status, bounded waits, log reads, and cancellation. Document pause and
  shutdown behavior and which shell state persists between invocations. Explicitly
  terminate owned processes when cancellation requires it.

Reusable agent instructions:

> Start long shell commands in background mode and keep their job IDs. Continue
> useful independent work while they run. Completion notifications identify the
> outcome and where to retrieve details. If the next step depends on a job, use the
> host's bounded wait or yield mechanism. Inspect progress only when it informs a
> decision, and cancel work that is no longer needed. Save substantial output and
> checkpoints to artifacts. Keep model turns purposeful. Avoid turns whose only
> purpose is to keep a prompt cache warm.
