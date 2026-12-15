# Notes for AI coding agents

- Read [docs/defaults-reference.md](docs/defaults-reference.md) first. It lists the
  defaults, the features you opt into, and the behaviours to configure explicitly. For
  details and examples, read the crate READMEs, the crate guides in `docs/`, and
  [arko_workflows/INDEX.md](arko_workflows/INDEX.md).
- Write an arko_workflows workflow as a binary. Only write a wrapper around arko_agents
  (for example, a configuration run through `arko_agents_cli`) if the user asks for one.
- When designing an agent or workflow, treat the [design guides](docs/guides/README.md)
  as ideas, not rules. Start with the simplest approach that could work. Add complexity
  only when it falls short. Aim for autonomy. For unattended workflows keep the defaults
  `ApprovalPolicy::ApproveAll` and `ErrorRecoveryPolicy::Automatic`. Don't switch to
  `Limited` or `ReturnToCaller` or add approval gates just to be cautious.
- Workflow runs are expensive. Check the user's budget before iterating on a workflow
  with live tests or benchmarks. Extensive testing and refinement is fine once they
  authorize it. Change only what the results show is necessary.
- arko_agents builds on arko_ai, and arko_workflows builds on both. arko_index stands
  alone and provides tree-sitter chunking, lexical and dense search, and watchers.
- Building the workspace requires Rust 1.89 or later. The dependencies of arko_ai need
  a C compiler for AWS-LC (through rustls) and for ring and Oniguruma (through tokenizers).
  Using arko_index as a dependency doesn't require a C compiler. Run `cargo fmt --all`
  before committing because CI checks formatting.
- Test with `cargo test --workspace --locked`. The tests make no provider calls. The
  terminal, MCP, and Claude Code tests need Python 3. Set `ARKO_TEST_PYTHON` to choose
  the interpreter.
- Use made-up paths and names in tests, fixtures, examples, and docs (`/home/ada/proj`,
  `C:\Users\ada`, "Example Studio"). Don't use a real machine's or person's name or paths.
- Later versions must load agent configurations, tasks, conversations, and workflow
  checkpoints saved by earlier ones. Give new fields serde defaults and keep reading old
  fields. arko_index doesn't guarantee compatibility between versions for its on-disk
  index or watcher state.
- When a function prepares a struct for a new conversation, session, or other phase
  (including a reopen), list every field in a pattern without `..`. Adding a field then
  breaks the build until you decide whether to reset it. Bind fields you keep as
  `field: _` and explain why if it isn't obvious. For a large struct with several such
  transitions, group fields that reset together in a separate struct and reset it with
  `Default::default()`.
- If a change affects one crate, name it in the commit subject (`arko_agents: ...`).
  Otherwise use a plain sentence. See `git log` for examples. Commit messages are public,
  so explain what changed and why for any user of the project.
- Write errors, tool descriptions, agent prompts, and docs as you would explain them to
  a colleague. Use the fewest plain words that keep the meaning. Separate clauses with
  a period or comma rather than a colon or semicolon.
