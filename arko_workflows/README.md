# arko_workflows

arko_workflows runs multi-agent workflows on [arko_agents](../arko_agents/README.md) and
[arko_ai](../arko_ai/README.md). Write ordinary Rust code to decide which agents run and
in what order. The library runs them and provides hooks, context-freshness tracking, and
persistence.

- Run agents in sequence or in parallel. A lead agent can start subagents in the background.
- Give agents shared memory tiers and let them send and wait for messages.
- Set a budget in dollars and limit how much of a subscription plan a run can use.
- Have verifier agents check completed tasks.
- Distill large tool results.
- Send operator notes or stop a live run from the same process or another one.
- Resume from checkpoints and use durable steps for side effects.
- Enable the `python` feature for PyO3 bindings. You still need to package them as a
  Python module.

## Install

```toml
[dependencies]
arko_workflows = "0.13"
arko_agents = "0.12"
arko_ai = "0.5"
tokio = { version = "1", features = ["full"] }
```

## Example

```rust
use arko_workflows::prelude::*;
use arko_agents::AgentConfig;
use arko_ai::LLMClient;
use std::sync::Arc;

#[tokio::main]
async fn main() -> Result<(), WorkflowError> {
    // Configures every provider whose credentials are in the environment.
    let client = Arc::new(LLMClient::from_env()?);

    let workflow = Workflow::builder()
        .name("my-workflow")
        .workspace("./project")
        .llm_client(client)
        .agent("planner", AgentConfig::load_from_path("configs/planner.json".as_ref()).unwrap())
        .agent("coder", AgentConfig::load_from_path("configs/coder.json".as_ref()).unwrap())
        .budget(5.0)
        .build()?;

    let plan = workflow.run_agent("planner", "Create an implementation plan").await?;
    let _code = workflow.run_agent("coder", &format!("Implement:\n{}", plan.summary)).await?;

    println!("Done. Cost ${:.4}", workflow.result().total_cost);
    Ok(())
}
```

[`complete_workflow.rs`](examples/complete_workflow.rs) combines several workflow features
in one program. Use `--dry-run` to run it without credentials.

The [forge](examples/forge/README.md) designs and writes a workflow crate from your
description. It checks that the crate builds and passes its tests.

## Documentation

- The [arko_workflows guide](../docs/arko_workflows-guide.md) covers running and stopping
  agents, shared memory, hooks, budgets, messaging, operator notes, approvals and error
  recovery, verification, background subagents, persistence, and the Python bindings.
- The [API index](INDEX.md) lists every public type, signature, and default as well as
  the tools agents see.
- For design ideas, see the [workflow design guide](../docs/guides/workflow-design.md)
  and the [agent design guide](../docs/guides/agent-design.md).
- The [reference map](../docs/reference-map.md#arko_workflows) lists every public type with
  its defaults and the file that defines it.

## License

Licensed under either of [Apache License, Version 2.0](../LICENSE-APACHE) or
[MIT license](../LICENSE-MIT), at your option.
