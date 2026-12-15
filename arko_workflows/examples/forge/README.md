# The forge

Describe the workflow you want in your own words. The forge designs and writes an
`arko_workflows` binary crate, then checks that it builds, passes its tests, and starts.
You get the crate with a README and a design note.

```sh
cargo run -p arko_workflows --example forge -- \
    --output ../morning-digest \
    --use-case "Every morning, read the RSS feeds in feeds.txt, pick the five stories most
                relevant to Rust and AI agents, and write a short digest to digest.md.
                It runs unattended on a VM."
```

Without `--use-case` or `--use-case-file`, it asks for the use case at the terminal.

To change an existing arko workflow crate, pass its directory with `--update` and describe
the change as the use case. This works whether or not the forge built the crate.

```sh
cargo run -p arko_workflows --example forge -- \
    --update ../longcoder --use-case-file change.md
```

## Requirements

| Program | When required | Purpose |
|---|---|---|
| `cargo` | always | Builds, tests, and runs the workflow crate. Install Rust with [rustup](https://rustup.rs). |
| `bash` | Linux and macOS | Runs commands for `run_shell` and `trial_run`. On Windows these tools use `cmd.exe`. |
| `claude`, signed in | when an agent runs in Claude Code (the default `--backend claude-code` with Claude models) | Runs agents in the Claude Code CLI. Run `claude` once to sign in. |
| `rg` (ripgrep) | optional | Speeds up code searches in the shell. Without it agents use slower tools like `grep`. Install with `apt install ripgrep`, `brew install ripgrep`, or `winget install BurntSushi.ripgrep.MSVC`. |

The forge checks for these programs at startup and on `--resume`. If a required program is
missing, the forge prints its name and installation instructions and exits with status 1
before anything runs. A missing optional program triggers a warning.

The check doesn't cover accounts or keys.

- `--backend api` needs `ANTHROPIC_API_KEY`.
- OpenAI models (used in the deliberation presets) need a ChatGPT login or `OPENAI_API_KEY`.
  For a ChatGPT login use Codex's `auth.json` or set `OPENAI_OAUTH_ACCESS_TOKEN` and
  `OPENAI_OAUTH_ACCOUNT_ID`.
- Google models need `GEMINI_API_KEY` or `GOOGLE_API_KEY`.

## How it works

The architect is responsible for the result. By default it uses Claude Opus 5.5 at xhigh
effort. It reads the workflow-creation skill, design guides, reference map, and examples,
then designs the smallest workflow that fits. As it writes the crate it runs `cargo build`,
`cargo test`, and `--help`. It also writes `README.md` and `DESIGN.md`. At `--handover-at`
input tokens the architect continues in a fresh conversation so long builds can finish.

- The architect can call explorers through `run_workflow_agent` to answer questions about
  the framework. Explorers return exact signatures and file references. By default they
  are enabled and use Claude Sonnet 5.5. Up to `--max-active-calls` (4) run at once. Use
  `--no-explorers` to turn them off and reduce usage.
- After the architect finishes, the forge checks for `README.md` and `DESIGN.md` and runs
  `cargo build --all-targets`, `cargo test`, and `cargo run -- --help`. It sends failures
  back to the architect in the same conversation up to `--max-repairs` (3) times.
- The architect can use `record_lesson` to record API pitfalls and patterns that worked.
  To avoid repeating mistakes, the forge keeps lessons in `~/.arko/forge/lessons.md` and
  gives them to the architect at the start of every run. Use `--no-lessons` to disable this.

Trial runs are off by default. With `--trial-runs N`, the architect can run the new workflow
up to N times for at most `--trial-minutes` each and fix problems it finds in the output.
Trials make real model calls in separate processes, so the forge can't see their actual
spend. With `--trial-budget` or `--budget`, each trial reserves its full cap. The architect
must pass that same cap to the workflow's budget flag for the workflow to enforce it.

The new crate has its own `[workspace]` and depends on this checkout by path. It starts
with the checkout's `Cargo.lock` and builds in the checkout's `target` directory
(`--target-dir`) so the arko crates compile only once.

With `--update DIR`, the forge edits the crate in `DIR` instead. It appends the change to
`USE_CASE.md` below the original use case. Before designing the change, the architect reads
the crate's README, DESIGN.md, decision records, and code. The crate keeps its own
`Cargo.lock`. The forge warns if its arko dependencies point somewhere other than `--arko`.

## What the agents may run

You control publishing, commits, branches, and the Git index. Review and commit the crate
yourself. Each agent uses Claude Code's `Bash` or the forge's `run_shell` on the API backend.
Arko's command guard applies the following rules to both (`tools::command_rules`):

- The forge limits Git to read operations. The allowed commands are `git --version`, `status`, `log`,
  `diff`, `show`, `rev-parse`, `rev-list`, `merge-base`, `cat-file`, `ls-files`, `ls-tree`, `blame`,
  `describe`, `shortlog`, `grep`, `show-ref`, `for-each-ref`, `worktree list`, `submodule status`,
  `check-ignore`, `help`, `remote -v`, `config --get`, and `config --list`. The guard also allows
  these forms:
  - `branch` alone or with `-a`, `-r`, `-v`, `-vv`, `-a -v`, `-a -vv`, `--list …`, or `--show-current`.
    Passing a name to `git branch` would create a branch.
  - `tag` alone or with `--list …`, `stash list`, `reflog` alone, or `reflog show …`.
  - The only allowed global options are `-C`, `--no-pager`, `-P`, and `--no-optional-locks`.
    The guard refuses `--output` because it writes a file. Read the command's output directly.
    It also refuses `git grep -O` and `--open-files-in-pager` because they run a program.
- The same restriction applies to `gh`. The list is `gh --version`, `pr view`, `pr list`,
  `pr diff`, `pr checks`, `pr status`, `issue view`, `issue list`, `repo view`, `auth status`,
  `run list`, and `run view`.
- The guard refuses `publish`, `login`, `logout`, `owner`, and `yank` as Cargo subcommands, even
  after a `+toolchain` or one option like `--locked`. It allows everything else, including
  `cargo run -- publish` and `cargo test login`.
- Spikes have full access to Git inside their scratch folder (`deliberations/` in the state
  directory) to test claims about Git in toy repositories.

The rules apply to commands the shell will run anywhere on the line (`cd sub && git commit`,
`bash -c '…'`, `$(…)`, `xargs`). Merely mentioning a program doesn't count, so
`ls /usr/share/doc/git` and `grep -rn git` run. As for any arko agent, the guard also refuses
destructive commands on paths outside the crate.

The agent receives the reason for a refusal. The forge prints it as `✗ Bash: Refused: …` or
as an error for `run_shell`. The architect and all deliberation agents with a shell are told
to respect the policy and report any refusal that blocks their work.

## Deliberation

Some decisions become expensive to reverse once work depends on them. The forge calls
these one-way doors. Examples include the workflow's topology, autonomy and recovery design,
shared state, and model choices.

With `--deliberate light` or `--deliberate full`, the architect submits these decisions for
deliberation instead of making them in one turn. It calls `request_deliberation` with the
question, constraints, evidence so far, and criteria for a good answer. Once the architect
ends its turn, the forge runs the following stages:

1. Proposers draft designs independently in separate conversations on different models.
   Each lists assumptions, risks, and the evidence that would disprove the design.
2. One critic reviews each proposal. For every finding the critic gives the severity,
   supporting evidence, and a realistic trigger (the circumstances in which the problem
   occurs). Critics get instructions on what makes a useful finding. Style preferences and
   failures without a plausible cause don't count.
3. Each proposer answers the findings in its own conversation. It can accept a finding and
   revise the design or contest it as incorrect, inapplicable, out of scope, or implausible.
   It can also accept part, revise that part, and contest the rest. The forge accepts each
   submission only at the appropriate stage. Once reviewed, a proposal can be revised only
   in the answer. With two rounds, each critic then upholds or withdraws contested findings.
4. Spikes test contested critical and major findings in order of severity. Each spike is a
   small experiment in a scratch crate that depends on the arko checkout. It might compile
   a snippet or run the framework's offline tests. Spikes make no model calls.
5. A judge rules on each contested finding, selects a design, and incorporates specific
   fixes from the others. The architect can judge, or a panel can decide by majority vote.
   Judges don't see which model wrote each proposal.
6. The forge saves a record in the crate's `decisions/` folder and sends it to the architect.
   The record includes the decision, chosen design, reasons for rejecting alternatives,
   upheld and dismissed findings, and spike results. The architect builds on the decision
   and summarises it in DESIGN.md. It may reopen the decision once if the decision causes
   repeated failures in checks or trial runs.

If the architect submits several decisions together, the forge takes them in submission
order so each can use the earlier records. The architect resumes work only after all are
settled. If it's the judge, it rules on each in turn first. The architect makes the remaining
reversible decisions (two-way doors) directly.

The forge records proposals, findings, answers, spikes, and rulings in `deliberations.json`
in the state directory. It saves each part on submission so an interrupted deliberation can
resume where it stopped without repeating completed stages.

| | `light` | `full` |
|---|---|---|
| Proposers | 2: Opus 5.5 and GPT-6.1 Sol | 4: Opus 5.5, GPT-6.1 Sol, Fable 5.1, GPT-6 Astra |
| Critique rounds | 1 | 2 |
| Spikes per decision | 0 | up to 3 |
| Who rules | the architect | a judge on Fable 5.1 |
| Which decisions | the top-level architecture, as one decision | every one-way door, up to 4 |

Every model runs at xhigh effort. Each critic uses the next proposer's model so a different
model reviews each design. OpenAI models use a ChatGPT login when available (Codex's
`auth.json` or `OPENAI_OAUTH_ACCESS_TOKEN` with `OPENAI_OAUTH_ACCOUNT_ID`). Otherwise they use
`OPENAI_API_KEY`. Without either, the presets use only Opus 5.5 and Fable 5.1. The flags below
let you change every setting. Specify a model as `id` or `id:effort`.

Deliberation makes real model calls. In `full` mode each decision takes about a dozen agent
runs. Compare runs of the same use case with and without deliberation to see if the rework
it saves justifies the cost.

## Involvement

Use `--involvement` to choose how often the forge consults you while it builds:

| Level | What happens |
|---|---|
| `clarify` (default) | Once the architect knows your use case and its options, it asks one batch of questions, each with a suggested default. Then it works alone, asking again only when it's blocked on a decision that's yours. |
| `none` | It never asks. It chooses what fits and lists every assumption in `DESIGN.md`. |

Choose the new workflow's autonomy separately. Say in your use case whether it should run
unattended on a VM, ask questions at startup, or run under continuous supervision. If you
don't specify, the architect chooses and explains why.

## Flags

| Flag | Default | Meaning |
|---|---|---|
| `--use-case TEXT` / `--use-case-file PATH` | asked at the terminal | What the workflow should do (with `--update`, the change to make). |
| `--output DIR` | required | The new crate's directory, new or empty. |
| `--update DIR` | | Change the existing crate in `DIR` instead of building a new one. |
| `--name NAME` | the directory's name | The crate's name. |
| `--involvement none\|clarify` | `clarify` | See above. |
| `--backend claude-code\|api` | `claude-code` | Run the agents in the installed Claude Code CLI (plan usage), or through the Anthropic API (`ANTHROPIC_API_KEY`, billed per token). |
| `--architect-model`, `--architect-effort` | `claude-opus-5-5`, `xhigh` | The architect's model and effort. |
| `--explorer-model`, `--explorer-effort` | `claude-sonnet-5-5`, `high` | The explorers' model and effort. |
| `--no-explorers` | off | No explorers. |
| `--max-active-calls N` | 4 | Explorers running at once. |
| `--trial-runs N`, `--trial-minutes M` | 0, 20 | Maximum number of live trials and time limit per trial. |
| `--trial-budget DOLLARS` | none | Total budget for trial runs. Each trial reserves its full cap and the workflow's own budget flag enforces it. If you omit this flag, reservations count toward `--budget`. |
| `--handover-at TOKENS` | 300000 | The architect's handover threshold. |
| `--deliberation-handover-at TOKENS` | 200000 | The deliberation agents' handover threshold (at most `--handover-at`). |
| `--openai-handover-at TOKENS` | | Override both thresholds for agents on OpenAI models. The value is capped at the ChatGPT login's 272,000-token input limit. By default the thresholds above apply up to 204,000 tokens. |
| `--max-repairs N` | 3 | Failed checks sent back to the architect. |
| `--lessons PATH`, `--no-lessons` | `~/.arko/forge/lessons.md` | The lessons file. |
| `--arko PATH` | this checkout | The arko checkout agents read and the crate uses as a dependency. |
| `--target-dir PATH` | the checkout's `target` | The shared Cargo target directory. |
| `--state-dir PATH` | `~/.arko/forge/runs/<name>-<time>` | Checkpoints, the event log, trial logs, and the report. |
| `--resume STATE_DIR` | | Continue an interrupted run with its saved settings. |
| `--budget DOLLARS` | none | Pause and stop when charges reach this amount on the API backend or Claude Code with `--metered`. With `--resume`, replaces the saved budget. |
| `--plan-budget-5h POINTS` | none | Pause and stop after this many percentage points of usage in a subscription plan's five-hour window. Each plan (Claude Code, ChatGPT sign-in) counts separately from its level at the start of the run. Other use of that plan during the run counts too. With `--resume`, replaces the saved limit. |
| `--plan-budget-7d POINTS` | none | The same for each plan's seven-day window. |
| `--claude-code-budget-5h`, `--claude-code-budget-7d POINTS` | none | The Claude Code plan's own limits, replacing the two above for that plan. |
| `--chatgpt-budget-5h`, `--chatgpt-budget-7d POINTS` | none | The ChatGPT plan's own limits. |
| `--metered` | off | Use when the Claude Code CLI bills per token (API key, cloud credits, or a host-managed provider). The list-price estimate counts toward costs and `--budget`. |
| `--deliberate light\|full` | off | Deliberate on one-way-door decisions (see [Deliberation](#deliberation)). The flags below override the preset. |
| `--proposers N` | 2 / 4 | Proposers per decision. |
| `--proposer-models MODELS` | see the table | Cycle through a comma-separated list of models. |
| `--critic-models MODELS` | the next proposer's | Critic models in proposal order. |
| `--critique-rounds 1\|2` | 1 / 2 | 2 adds the critics' replies to the rebuttals. |
| `--spikes N` | 0 / 3 | The most spikes per decision. |
| `--spike-model MODEL` | the architect's | The model that runs spikes. |
| `--judges lead\|MODELS` | `lead` / `claude-fable-5-1` | Use `lead` for the architect's ruling or list several models for a panel vote. |
| `--gate top\|one-way` | `top` / `one-way` | Only the top-level architecture, or every one-way door. |
| `--max-decisions N` | 1 / 4 | Decisions deliberated per run (reopening one doesn't count). |
| `--verbose` | off | Print every agent's tool calls and text. |

## What you get

The new crate in `--output` includes the workflow source, `README.md` (how to run it),
`DESIGN.md` (why it's built this way), and `USE_CASE.md` (your request). With deliberation
enabled, `decisions/` holds the decision records.

The state directory contains the checkpoints and these files:

- `report.md` gives the architect's summary, decisions deliberated, checks, and usage per agent.
- `events.jsonl` records every event in the run.
- `trials/` holds full trial logs.
- `deliberations.json` records every stage of each deliberation. The spikes use scratch crates
  in `deliberations/`.

## Resuming

After a crash, closed terminal, or reboot, run the forge again with `--resume <state dir>`.
The forge saves the settings and architect's instructions at startup, so you don't need
other flags. If the architect finished, the forge goes straight to the checks.

The forge saves agents as they work. An interrupted architect resumes its conversation
along with any explorer it was waiting for. The forge tells the architect that tool calls in
progress at the time of interruption may or may not have finished. If the conversation can't be
recovered, a new architect continues from the crate. The architect keeps `DESIGN.md` up to
date for this purpose. The forge then recovers any explorer run the architect didn't resume.

For usage limits and provider errors, the forge waits and retries. It also waits before
resuming a failed Claude Code session.

If a model request needs new credentials or a configuration change, the agent gets one
fresh start per process. This includes expired or invalidated logins, bad keys, and a
Claude Code CLI that can't start or isn't signed in. It also applies if the Claude Code
account can't be billed or lacks permission for the request.

- The architect starts again from the crate.
- The architect can ask an explorer again.
- A deliberation agent repeats its part.

If the same failure recurs, the forge saves the run, prints the agent's name and model, and
exits with status 3. Sign in again (`claude` for Claude Code, `codex login` for ChatGPT) and
run `forge --resume <state dir>`. The agent starts afresh.

The forge identifies these failures by `AgentResult::failure_kind`. Other failures affect
only that agent's run. For example, a request that's too large for the model can fail with
`ContextOverflow` if it's still too long after arko's overflow guard shortens the largest
new tool result and retries twice. The guard doesn't retry a `RequestTooLarge` error.

At the `--budget` limit each agent finishes any current tool call and pauses before the
next model request. Nothing is cancelled. Once all agents pause, the forge saves them,
prints instructions, and exits with status 2. Resume with a higher budget to continue from
those pauses:

```text
forge --resume <state dir> --budget <dollars>
```

Plan budgets work the same way but count percentage points of a subscription window used
since the run started. The forge tracks each window separately for Claude Code and ChatGPT.
Reaching any limit stops the run. For example, you can combine `--claude-code-budget-5h 85`,
`--chatgpt-budget-7d 25`, and `--budget 35`. Only per-token charges count toward the dollar
budget, so subscription usage can't exhaust it. The stop message names the plan, window, and
flag to raise. To resume with a higher limit:

```text
forge --resume <state dir> --claude-code-budget-5h <points>
```

Spending can go past a budget by the requests already in flight when it is reached.
