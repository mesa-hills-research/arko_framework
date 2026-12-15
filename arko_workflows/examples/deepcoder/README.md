# DeepCoder example

DeepCoder runs coding tasks in sequence with `arko_workflows`. An orchestrator splits
a specification into small tasks. Verifiers check each coder's work and a final
verifier decides whether the workflow can finish.

```text
orchestrator
  -> run_workflow_agent(researcher)   (optional, bounded repository questions)
  -> run_workflow_agent(coder)
       -> correctness verifier
       -> efficiency verifier (minor repairs only)
  -> repeat for each dependency-ordered slice
  -> final verifier
  -> complete
```

The orchestrator runs one slice at a time. Each accepted slice gives the next
one a verified starting point. Small slices keep individual tasks manageable
without a graph or parallel scheduler.

Each verifier starts with a fresh review of the entire task. After a repair it
continues in the same conversation with its previous verdict and a bounded
summary of tracked changes to files and memory. It can reuse evidence for
unchanged work and focus its checks on the repair. The final review starts
automatically because the workflow service lets the orchestrator call only the
coder and the researcher, not the verifiers.

Verifiers can make several read-only calls in one response. Those calls run
together. `run_shell` isn't safe to run in parallel, so it waits for all earlier
calls to finish.

## Run

The example uses OpenAI models only. Credentials are tried in this order:

1. ChatGPT OAuth environment variables (the refresh token is optional):

   ```bash
   export OPENAI_OAUTH_ACCESS_TOKEN=...
   export OPENAI_OAUTH_REFRESH_TOKEN=...
   export OPENAI_OAUTH_ACCOUNT_ID=...
   ```

2. A Codex login in `$CODEX_HOME/auth.json` or `~/.codex/auth.json`. DeepCoder
   shares this file with Codex. Before each token refresh it rereads the file
   and adopts any tokens Codex has refreshed. It saves rotated tokens to the
   file immediately. See
   [ChatGPT OAuth credentials](../../../docs/arko_ai-guide.md#chatgpt-oauth-credentials).
3. An OpenAI API key:

   ```bash
   export OPENAI_API_KEY=...
   ```

Then run:

```bash
cargo run -p arko_workflows --example deepcoder -- \
  --workspace /absolute/path/to/project \
  --spec /absolute/path/to/specification.md
```

| Option | Default | Meaning |
| --- | --- | --- |
| `--budget` | `50` | Workflow budget in dollars. |
| `--max-minor-corrections` | `20` | Minor repairs the correctness verifier may request per coder task. |
| `--max-efficiency-corrections` | `3` | Repairs the efficiency verifier may request per coder task. |
| `--max-final-corrections` | `4` | Minor repairs the final verifier may request. |
| `--shell-timeout-seconds` | `1800` | Default and maximum `run_shell` timeout. |
| `--shell-output-bytes` | `65536` | Maximum `run_shell` output returned to an agent. |
| `--state-dir PATH` | new directory | Run directory for checkpoints and logs. Must be outside the workspace. |
| `--resume PATH` | none | Resume from a checkpoint file or a run directory. |
| `--ephemeral` | off | Disable checkpoints and run artifacts. Cannot be combined with `--resume`. |
| `--dangerously-allow-all-commands` | off | Turn off the `run_shell` command guard, so every command runs as written. |

The budget and reported total count billed costs. ChatGPT OAuth calls cost $0,
so `--budget` limits only API-key runs.

With persistence enabled, each run gets a uniquely named directory under
`.arko-deepcoder-runs` next to the workspace. DeepCoder rejects state directories
inside the workspace. Pass `--resume` a checkpoint file or a run directory with a
`latest-checkpoint` pointer. A small manifest records the canonical workspace
path and the specification hash to prevent accidental resumes with different
inputs.

## Shared memory

| Tier | Writer | Contents |
| --- | --- | --- |
| `requirements` | none (read-only) | The specification, visible to every role. |
| `decisions` | orchestrator | Durable architecture and product decisions. |
| `implementation_log` | coder | Changed files and the checks run. |
| `verification_notes` | verifiers | Findings shared between verifiers. |

Every tier has a size limit. The workflow library checkpoints memory, agent tasks,
verification records, messages, freshness state, event logs, and costs.

## Shell tool and isolation

Only the coder and verifiers get `run_shell`. It runs local commands in the
workspace with a timeout and a limit on the output it returns. It removes common
token, key, and secret variables from the child environment.

The [terminal command guard](../../../docs/interactive-terminals.md#command-guard)
refuses commands that would delete, move, overwrite, or reformat a protected path
or a path outside the workspace. Protected paths are the filesystem root,
the home directory and its parents, system directories, and devices.
`--dangerously-allow-all-commands` disables the guard.

The guard isn't a sandbox for untrusted code. Role prompts tell verifiers to
stay read-only and coders to avoid deployment or publication, but shell
commands can reach anything the host process can.

The example doesn't isolate workspace copies or support rollback on merge.
Use a disposable checkout. If you need to handle untrusted changes, concurrent
coders, or transactional rollback, you can also add isolation and merge logic
for your application. Shell output is truncated deterministically. A model
never rewrites verifier evidence to shorten it.
