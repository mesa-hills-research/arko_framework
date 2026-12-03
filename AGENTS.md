# Notes for AI coding agents

- Read [docs/defaults-reference.md](docs/defaults-reference.md) first. It collects the
  defaults, the opt-ins and the behaviours to configure explicitly. Then read the crate
  READMEs, the crate guides in `docs/` and [arko_workflows/INDEX.md](arko_workflows/INDEX.md)
  for details and examples.
- A workflow built with arko_workflows is always a binary. It isn't a wrapper around
  arko_agents (such as a configuration run through `arko_agents_cli`) unless the user asks
  for one.
- When designing an agent or workflow, treat the [design guides](docs/guides/README.md)
  as ideas, not rules. Start with the simplest approach that could work and build up
  only when it falls short. Aim for autonomy. Set-and-forget workflows keep the default
  `ApprovalPolicy::ApproveAll` and `ErrorRecoveryPolicy::Automatic` rather than trading
  them for `Limited`, `ReturnToCaller` or approval gates out of caution. Workflow runs are
  expensive, so gauge the user's budget before iterating on a workflow with live test
  runs or benchmarks. Extensive testing and refinement is fine once they authorize it.
  Either way, start simple and change only what the results show is necessary.
- arko_agents builds on arko_ai, and arko_workflows on both. arko_index stands alone
  (tree-sitter chunking, lexical and dense search, watchers).
- Building needs Rust 1.89 or later and a C compiler, for arko_ai's dependencies (AWS-LC
  through rustls, and ring and Oniguruma through tokenizers). arko_index as a dependency
  needs none. Run `cargo fmt --all` before committing, because CI checks formatting.
- Test with `cargo test --workspace --locked`. The tests make no provider calls. The
  terminal, MCP and Claude Code tests need Python 3 (`ARKO_TEST_PYTHON` selects the
  interpreter).
- Tests, fixtures, examples and docs use made-up paths and names (`/home/ada/proj`,
  `C:\Users\ada`, "Example Studio"), never a real machine's or person's.
- Saved data must stay loadable. Agent configurations, tasks, conversations and workflow
  checkpoints written by earlier versions have to load in later ones, so give new fields
  serde defaults and keep reading old ones. arko_index's on-disk data (index and watcher
  state) has no compatibility guarantee while the crate is unpublished.
- A function that readies a struct for a new phase (a fresh conversation, a new session, a
  reopen) names every field in a pattern without `..`, so a new field fails to build there
  until someone decides whether that phase resets it. Bind the fields that stay as
  `field: _`, with a short reason where it isn't plain. A struct with many fields and
  several such boundaries groups the fields that end together into a struct of their own,
  reset with `Default::default()`.
- Commit subjects name the crate when a change is in one (`arko_agents: ...`) and are plain
  sentences otherwise, as `git log` shows. Messages are public, so they say what changed and
  why for any user of the project. Every word a user reads (errors, tool descriptions, the
  prompts the agents get, docs) uses the fewest plain words that keep the meaning, as a person
  would explain it to a colleague. Join clauses with a period or a comma, not a colon or a
  semicolon.
