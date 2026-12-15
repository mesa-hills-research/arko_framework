<h1 align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/mesa-hills-research/arko_framework/main/assets/readme-header-dark.svg">
    <img src="https://raw.githubusercontent.com/mesa-hills-research/arko_framework/main/assets/readme-header-light.svg" alt="Arko Framework" width="680">
  </picture>
</h1>

Rust crates for calling language models, running tool-using agents, orchestrating
multi-agent workflows, and searching source code.

<img src="https://raw.githubusercontent.com/mesa-hills-research/arko_framework/main/docs/images/arko-framework-demo.png" alt="Rust code runs three Arko agents in parallel. After 8.9 seconds the terminal below shows their answers to three questions about the code. Each answer cites a file and line." width="830">

| Crate | What it does |
| --- | --- |
| [arko_ai](arko_ai/README.md) | Calls OpenAI (API key or ChatGPT sign-in), Anthropic, Google Gemini, and OpenRouter. Supports Claude models through the Claude Code CLI and embeddings from Voyage. Handles streaming, tool calls, reasoning settings, usage, and cost. |
| [arko_agents](arko_agents/README.md) | An agent runtime with built-in and custom tools, skills, MCP servers, interactive terminals, approvals, and recovery from failed model calls. |
| [arko_workflows](arko_workflows/README.md) | Multi-agent workflows in plain Rust with shared memory, messaging, budgets, hooks, completion verification, and persistence. |
| [arko_index](arko_index/README.md) | Splits source repositories into chunks by syntax and supports lexical, dense, and hybrid search. Durable watchers keep the chunks up to date as files change. |

arko_agents builds on arko_ai, and arko_workflows builds on both. arko_index stands alone.

## Install

Add the crates you need:

```toml
[dependencies]
arko_ai = "0.5"
arko_agents = "0.12"
```

To build the workspace you need Rust 1.89 or later and a C compiler. If your project only
depends on arko_index, you don't need a C compiler.

Each crate has a first example in its README and programs you can run in `examples/`.

## Build and test

```bash
cargo check --workspace --all-targets --locked
cargo test --workspace --lib --locked
cargo test -p arko_index --locked
```

The tests make no provider calls. The terminal, MCP, and Claude Code tests need Python 3.

## Documentation

- The [reference map](docs/reference-map.md) lists every public type and setting in all four
  crates. It gives the defaults and the files that define them.
- See the guides to [arko_ai](docs/arko_ai-guide.md), [arko_agents](docs/arko_agents-guide.md),
  and [arko_workflows](docs/arko_workflows-guide.md). The [arko_workflows API index](arko_workflows/INDEX.md)
  lists the workflow APIs.
- The [arko_index reference](docs/arko_index-reference.md) covers chunking, search, the
  watchers, the CLI, and the on-disk state.
- The [agent design guide](docs/guides/agent-design.md) and the
  [workflow design guide](docs/guides/workflow-design.md) collect ideas for roles, tools,
  topology, shared state, verification, and persistence.
- [Writing prompts](docs/prompting/README.md) covers tasks, roles, and configuration.
- [Context management](docs/context-efficiency.md) explains versioned memory reads, file-tree
  change notices, tool-result distillation, and background shell jobs.
- [Interactive terminals](docs/interactive-terminals.md) describes the PTY and pipe terminal
  tools, their input requests, and their completion notices.
- [`complete_workflow.rs`](arko_workflows/examples/complete_workflow.rs) shows how to use
  agent configurations, memory, messaging, verification, and distillation in one workflow
  and how to save and resume it.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT), at your option.
