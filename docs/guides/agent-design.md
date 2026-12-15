# General Agent Design Guide for Arko Framework

Start with the simplest agent or workflow that could do the job. Aim for autonomy rather than requiring approval at every step. The suggestions below can help you improve performance and efficiency, but they aren't rules.

## Fundamentals

Frontier models used to need extensive guidance and safeguards. As training and model capabilities have improved, the simplest and often most effective setup is to give the agent a terminal and let it work independently. Commands like `cat`, `grep`, `sed`, and `ls` can replace dedicated tools like `read_file`, `write_file`, `apply_diff`, and `list_files`. Add tools, subagents, or controls only when the simpler approach falls short.

Some tools are still useful alongside a terminal. With `ask_user`, the agent can ask the user to clarify a request or choose an approach. Subagents have become more useful as models have improved. An agent can start subagents, give them instructions, and exchange messages with them. Decide how they should communicate before enabling them.

Use memory and progress reports to keep the conversation short. Set a handover threshold, usually 20–30% of the model's context window. In `arko_agents`, set `AgentConfig::handover` to a value like `HandoverConfig::at_context_fraction(0.25)`. At the threshold the agent writes a report and starts a fresh conversation with the task and the report. The agent continues the same task with the same name, task ID, and budget, so workflow messages still reach it. **Don't use hard limits for handovers. The agent can lose progress.**

## Prompting

Give each agent a clear task and role. [Writing prompts](../prompting/README.md) explains how prompts fit with the framework's configuration and workflow APIs.

Mentioning a rule or concept can steer an agent to use it even when the task doesn't require it. Offering a tool can have the same effect. Leave out anything the role doesn't need. If something is optional, say so and explain when to use it.

Tell agents how to handle a refusal from a command guard, tool hook, path rule, or approval policy. Otherwise they may try to work around it instead of reporting a gap in the policy. For example, include these instructions:

> A refusal means the policy is working. Don't rephrase, split, or encode a command to get past the check. Do the work another way or report what was refused and why you needed it. If you think the refusal was a mistake, report it to the policy owner.

## Model Choice

For most work, start with Opus 5.5 or GPT-6.1 Sol. Both perform about as well as Astra 6 on general tasks. GPT-6.1 Sol costs less at list prices ($2 per million input tokens and $10 per million output tokens, compared with $4 and $20 for Opus 5.5). It's a natural choice if you have OAuth access through a ChatGPT subscription. Use High or XHigh reasoning effort for GPT-6.1 Sol. Medium works for straightforward tasks that still need a more capable model than Luna.

With a Claude subscription, you can run Opus 5.5 through the installed Claude Code CLI (`Model::claude_code(Model::anthropic_claude_opus_5_5())`). Claude Code runs the agent loop under your login. The agent keeps its Arko tools, approvals, messaging, and handovers. To include Claude Code's own tools (`Read`, `Edit`, `Bash`, …), list them too.

Fable 5.1 and Astra 6 cost more. Bring them in when you need a different perspective or an independent check. For Opus 5.5, Fable 5.1, and Astra 6, start with XHigh reasoning effort. High usually works about as well. Max rarely justifies the extra time and cost.

- For 3D work, use Astra 6 for design and Fable 5.1 for interaction. In a game, for example, Astra 6 can build the 3D models and Fable 5.1 can integrate them.
- Use GPT-6 Luna at Max for high-volume tasks that need little reasoning, like converting unstructured data into structured data.
- For a subagent that explores a codebase in depth and reports its analysis to the parent, GPT-6.1 Sol at High or XHigh has largely replaced Sonnet 5.5. Avoid Sonnet 5.5 for other work. If you use it for codebase exploration, choose High or, for harder questions, XHigh. Avoid Max. When Max seems justified, Opus 5.5 at XHigh is usually better value.

GPT-6.1 Sol replaces GPT-6 Sol at the same price. GPT-6 Sol costs less per token than Opus 5.5 but about the same per task in practice. Opus 5.5 performs markedly better, so avoid GPT-6 Sol for new work.

Do not restrict a model's output token limit (`model.max_output_tokens`) unless there is a clear reason. Leaving it at the model's maximum is the safe default.

## Inter-agent Communication

`arko_framework` offers several ways for agents to communicate. The best one depends on your workflow's topology, and you can enable more than one.

### Shared Memory

In `arko_workflows`, agents can coordinate by recording progress in shared documents. Set access separately for each document. For example, let every agent read a document but only some agents update it. You can share lower-level memory tiers with a smaller group or limit a document to one agent.

### Messaging Tools

The built-in messaging tools in `arko_workflows` queue messages until the recipient can accept input. If Agent A messages Agent B during a tool call, B gets the message when the call finishes and the runtime can insert a user message. You can configure one-way access so A can message B but B can't message A.

A running agent gets a notice when a permitted recipient starts or finishes. By default, sending to a finished agent fails so the sender knows not to expect a reply. If you continue or rerun agents, use `MessagingPolicy::keep_messages_for_finished()` to queue messages for the recipient's next run.

### Best Practices

Sketch the workflow before looking at the framework code. Decide which agents you need, when to start them, and what information they should exchange. Then choose how they'll communicate and give each access setting a specific purpose. Agents that divide the work and share findings can finish sooner and avoid duplicating effort.

## Tooling

Plan the tools in advance whether you offer a terminal, dedicated tools, or both. This matters most when agents have a terminal.

Decide which tools the agent needs before you build the workflow. This is especially important in controlled environments, where agents may be unable to reach the network or install their own tools. For example, before writing a coding agent or workflow, consider whether to make tools such as ast-grep or semgrep available. Agents often use them more effectively than plain grep. If the agent will write Rust, make sure Rust is installed.

Agents tend to use the parameters you offer. For example, they'll almost always set a timeout if the tool accepts one. Offer only the tools and parameters a role needs. Mark optional ones as optional and explain when they're useful.

A data file, log, or minified bundle can contain millions of tokens, more than any model accepts in one request. If a role is likely to encounter files this large, tell the agent to read them in parts through the terminal. Use `wc -l` to count lines, `grep -n` to locate matches, and `head` or `sed -n '100,200p'` to read a range. A short script can print just the relevant data.

When the agent has terminal tools, `arko_agents` adds this advice to the `read_file` description. The overflow guard is on by default. It shortens a turn's results only when they would certainly exceed the model's input limit and names the commands above in its notice.

Rely on the guard as a fallback rather than implementing a read cap in a hook. Set `ToolResultLimits::max_result_tokens` or a tool's own `max_result_tokens` only for roles that should never receive large outputs. For agents without a terminal, you can enable line ranges in `read_file` (`read_file_line_ranges`). Offer ranges only when needed because agents tend to read short sections when given the option.
