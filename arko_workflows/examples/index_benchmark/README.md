# The arko_index agent benchmark

Does arko_index help coding agents understand code more accurately or at lower cost than a
terminal alone? Agents answer questions about real repositories at fixed revisions. A grader scores
each answer against a checked key without knowing which arm produced it.

| Arm | The solver has |
|---|---|
| A | a terminal (a `shell` tool in a read-only checkout, with `rg`, `grep`, `sed`, `git grep`, ...) |
| B | the same terminal, plus the arko_index CLI as `arko_index`, with an index of the checkout built beforehand |
| C (opt-in) | B, plus dense search over the same chunks (`arko_index_dense`, Voyage embeddings) |
| variants (opt-in) | B's tools over an index built, or searched, with other arko_index options ([Variant arms](#variant-arms)) |

All solvers, the grader, the question writer, and the verifier run in an arko workflow. By
default they use `gpt-6-astra` at `xhigh` effort in Fast mode with a ChatGPT login (Codex's
`auth.json`). The only differences between arms are the prompt paragraph that describes
the extra tools and the programs first on `PATH`. In arm A, stubs return "command not found"
for every arko_index program.

## The tasks

Each of the four kinds of question has an answer key that lists the required items.

| Kind | Asks | Key |
|---|---|---|
| definition | where something is defined (by name, or by what it does) | its location |
| callers | who calls a function or method (in a stated scope) | every call site |
| behaviour | how a feature works | 3 to 6 facts, and the functions or files that implement it |
| impact | what a change would affect | the places affected, and why |

Items are locations (`path:start-end`), files, or facts. A deterministic check also compares
locations and files with the answer's `LOCATIONS:` section and allows 3 lines of slack. Some
keys list known wrong answers (for example, a variant of a different enum with the same name).
Citing one first fails the check.

The task set (`OUT/tasks.json`) combines seed tasks and generated questions.

- The built-in `seed-tasks.json` contains 15 definition and 4 callers tasks about this
  repository at the pinned commit. Each key was checked by hand.
- A writer agent generates up to four questions per run for a repository and kind.
  Each run covers different directories. The `submit_question` tool rejects duplicates,
  questions that name the answer's file, and keys that cite locations outside the checkout.
- An independent verifier answers each question before seeing the key. It then checks every
  difference against the code and returns `agree`, `disagree`, or `ambiguous`. Only questions
  with an `agree` verdict are kept.

`--per-kind` sets the target per repository and kind. Seed tasks count toward the
target but are always kept. The default of 9 gives up to 258 tasks across seven repositories,
including all 15 of arko's seed definition questions.

`generate` requests more questions until the verified questions and the expected share of
pending questions (one in `--oversample`) meet the target. For each repository and kind it allows enough
writer runs for twice the requested questions.

By default the writer and verifier use only arm A's terminal so the tool under test
doesn't shape the questions. A writer that found code with arko_index would tend to reuse
the search terms in the question. Pass `--writer-tools index` to give both agents arko_index
too.

The benchmark checks out each repository in `repos.json` at its pinned tag or commit with
depth 1 and makes the checkout read-only:

| Id | Repository | Tag | Language | Files | MB |
|---|---|---|---|---|---|
| arko | mesa-hills-research/arko_framework (`--source arko=PATH` takes a local checkout) | commit 8f8569a | Rust | 294 | 7.2 |
| redis | redis/redis | 7.2.5 | C | 1,583 | 15.5 |
| leveldb | google/leveldb | 1.23 | C++ | 152 | 1.0 |
| caddy | caddyserver/caddy | v2.8.4 | Go | 471 | 2.7 |
| jsoup | jhy/jsoup | jsoup-1.18.1 | Java | 245 | 2.3 |
| scrapy | scrapy/scrapy | 2.11.2 | Python | 532 | 4.2 |
| vite | vitejs/vite | v5.4.10 | TypeScript | 2,125 | 13.3 |

## Requirements

Use Linux with `git`, `bash`, and network access for `prepare`. Arm C and variants that use
embeddings require a Unix host. Install `rg` (ripgrep) if possible. Both arms are told when
it's available. Don't run the benchmark as root. The read-only checkouts keep concurrent
agents from changing each other's code.

Run `codex login` to sign in to ChatGPT. If you have several logins, set `CODEX_HOME` for
each one. Pass the home directory with `--codex-home` (default `$CODEX_HOME`, otherwise
`~/.codex`). Repeat the flag for multiple accounts in order of preference. If an account's
usage limit blocks a request, arko's `ChatGptAccounts` tries the next account and returns
to the first as soon as it's available again.

For arm C set `VOYAGE_API_KEY` in the benchmark's environment. Agents' shells don't receive
this key or any other variable that looks like a credential.

## Running it

Build the benchmark and the arko_index CLI in the same target directory. The benchmark
looks for `arko_index_cli` next to its own binary. To use a different path, pass `--index-cli`
to `prepare`, `generate`, and `run`.

```sh
cargo build --release -p arko_index --example arko_index_cli
cargo build --release -p arko_workflows --example index_benchmark
B=target/release/examples/index_benchmark
OUT=~/index-benchmark
```

1. Fetch the repositories and build their indexes. The report lists build times separately
   from the timed runs.

   ```sh
   $B prepare --out $OUT --source arko=/path/to/arko_framework
   # Arm C too: VOYAGE_API_KEY=... $B prepare --out $OUT --source arko=... --dense
   ```

2. Generate and verify the questions, and assemble the task set:

   ```sh
   $B generate --out $OUT --codex-home ~/.codex --concurrency 24
   $B validate --out $OUT                  # count tasks and recheck key locations
   ```

   Run `generate` again after a stop or with a higher `--per-kind` or `--oversample`. It writes
   and verifies only missing questions and reports any repositories and kinds that
   fall short. Use `assemble --per-kind N` to rebuild `tasks.json` from verified questions
   without running agents.

3. Run the benchmark (start with a pilot), then read the report:

   ```sh
   $B run --out $OUT --codex-home ~/.codex --name pilot --limit 20
   $B run --out $OUT --codex-home ~/.codex --name main --concurrency 24
   $B report --out $OUT --name main          # also written at the end of every run
   ```

   `--arms A,B,C` adds arm C. With `--samples 3`, each task runs three times per arm and the
   interval estimates resample tasks with all their samples. Every agent run counts toward
   plan usage limits. At a limit, arko's automatic recovery waits for the reset. The wait
   doesn't count toward the run's time limit.

Ctrl-C, `SIGTERM`, or `touch $OUT/runs/NAME/STOP` prevent new agent runs and let the current
ones finish. A second signal cancels active runs. They run again on resume without using up
an attempt. A third signal exits.

Repeat the command to resume. Each solver run and grading is saved on completion in
`attempts.jsonl` or `grades.jsonl`, so only unfinished work remains. Keep the same model,
shell settings, and limits when resuming. You can add arms, samples, and tasks.

A lost login, billing error, or permission error stops the entire run or `generate`. The
affected agents run again on resume without using up an attempt. Other runs that end for
reasons outside the agent's control retry up to `--max-attempts` (3).

Only one process at a time can work on a given run, on `generate`, or on `prepare`. A `LOCK`
file records its process ID. Because `prepare` replaces checkouts and indexes, it refuses to
start during a run or `generate`. Neither can start while `prepare` is active.

## Metrics

`attempts.jsonl` records each attempt. `attempts.csv` summarises completed results by task,
arm, and sample. The records cover the following:

- Outcome (answered, failed, or over a limit). Look in `attempts.jsonl` for the answer and
  transcript reference when available.
- Model, tool, and shell calls. The count of arko_index invocations includes commands that
  run `arko_index`, not those that merely mention it.
- Input tokens (including cached tokens), output tokens (including reasoning), and largest
  context.
- Wall time and working time. The report uses working time, calculated by subtracting waits
  for usage limits and retries from wall time.
- Token cost at Fast mode API list prices. ChatGPT OAuth has no per-call charge.

`report.md` and `report.json` break results down by arm, kind, and repository.

| Metric | Meaning |
|---|---|
| Pass | Share of answers the grader marks `correct`. A run without an answer fails. The 95% interval uses Wilson for one sample and a bootstrap over tasks when `--samples` exceeds 1. |
| Items | Share of required items the grader found in the answer. The 95% interval uses a bootstrap over tasks. |
| Check | Deterministic check of locations and files. A citation longer than three times the key's range plus 30 lines earns no credit, so citing whole files doesn't help. |

The report also includes:

- Tokens, calls, wall time, and cost with intervals, plus cost per pass.
- Paired differences on the same tasks (B − A, etc.) with bootstrap intervals and the number
  of tasks each arm did better on.
- A cost/quality frontier for each kind of question. An arm drops off the frontier if another
  arm costs less for at least the same item score or scores higher at no extra cost.
  Use `frontier.csv` to plot the results.
- Agreement between the grader and deterministic check on locations, and any ungraded
  answers.
- Runs where commands or their output suggest the solver reached benchmark files outside
  the checkout (`tasks.json`, records, transcripts, or other files under `--out`). All arms
  get instructions to stay inside the checkout, but the solver's shell can reach these
  files. Check those transcripts by hand.

Grading runs interleave with solver runs. The grader sees the question, key, and answer but
not the arm. To avoid identifying the arm, the benchmark removes lines that describe a search
from every arm's answers. Examples include `$ARKO_INDEX_STATE`, `arko_index_dense`, and search
commands like `arko_index search2`, `rg -n`, `grep -r`, or `git grep` next to "I ran" or "searched".
The grader has a shell in the checkout to check claims the key doesn't settle. Use
`--grader-without-shell` to grade from the key alone.

## Limits

| Flag | Default | |
|---|---|---|
| `--concurrency` | 24 | Agent runs at once (solvers and graders). |
| `--max-output-bytes` | 16,384 | Output of one shell command returned to the agent (head and tail). |
| `--command-timeout` | 120 s | Per shell command. |
| `--max-shell-calls` | 80 | At the limit the agent is asked to answer. Ten more calls stop the run. |
| `--max-input-tokens` | 8,000,000 | Total input across all calls, including cached tokens. Exceeding the limit stops the run and counts as a failure. |
| `--attempt-timeout-minutes` | 60 | Working time (waits for usage limits excluded). 0 for none. |

Every arm scores a run stopped by a limit as a failure (0). Check the pilot's "over limit"
counts. If many runs hit a limit, the score measures cost as well as correctness. Each request
carries the whole conversation. At 3,000 to 8,000 new tokens per call, 8M input tokens is
roughly 45 to 65 model calls in a long investigation.

## Dry run

With `--mock`, a local server plays every role from a script without making model calls.

- Solvers alternate searches and reads for `--mock-steps` (12) shell commands before answering.
  Arm A uses `rg`. Arms B and C use `arko_index search2`. Arm C also uses `arko_index_dense`.
- The writer submits definition questions based on `grep` or `arko_index outline` for one file.
- The verifier and grader return verdicts.

The shell commands actually run, so a dry run exercises the checkouts, indexes, tools,
grading, resume, and reporting. It measures prompt and tool-output sizes and estimates token
counts at 4 bytes per token. Each call adds `--mock-reasoning-tokens` (1,500) reasoning tokens
and includes earlier reasoning in the input. Use `prepare --dense --mock-embeddings` to build
arm C's index with an offline hashing embedder.

```sh
$B prepare --out $OUT/dry --source arko=/path/to/arko_framework --dense --mock-embeddings
$B generate --out $OUT/dry --mock --per-kind 4
$B run --out $OUT/dry --mock --name dry --arms A,B,C
```

## Variant arms

Compare arko_index options and prompts on the same tasks with the same solvers. Each variant
uses arm B's tools with its own index built with different `index2` flags or another arm's
index (`base`). A variant can also add `search2` flags to every search or describe the tools
differently. Define variants in a file. The included `variant-arms.json` defines these arms:

| Arm | What changes |
|---|---|
| `lex` | Default lexical index built by this CLI (baseline) |
| `lex-scope` | Lexical search also indexes each chunk's scope (`--lexical-scope`) |
| `lex-scope-desc` | As `lex-scope`, with Markdown scopes rooted at the front matter's title and description |
| `hyb-src`, `hyb-path`, `hyb-scope` | Hybrid search. Embed source alone, path and source, or path, scope, and source respectively. |
| `hyb-scope-desc` | As `hyb-scope`, with Markdown scopes rooted at title and description |
| `B-guided`, `C-guided`, `lex-guided`, `hyb-scope-guided` | That arm's index and tools with the guided tool section |

A variant's fields:

| Field | |
|---|---|
| `name` | The arm's name in `--arms`, records, and reports, made of letters, digits, `-`, and `_` |
| `description` | For the report |
| `index` | `index2` flags, such as `["--lexical-scope"]` or `["--embed", "voyage-code-4", "--embed-text", "source"]` |
| `base` | Use the index of arm B, C (with `arko_index_dense`), or a variant with its own index instead of building one. The run uses the base index as it was at startup and the variant's own `search`, `prompt`, and `tools_text`. |
| `search` | `search2` flags put before the solver's own, such as `["--text"]` or `["--mode", "lexical"]` |
| `prompt` | The tool section, `standard` (arm B's, its hybrid version when the index embeds, arm C's with base C) or `guided` |
| `tools_text` | A tool section of your own, for search flags whose output the standard ones don't describe |

The guided tool section (`TOOLS_GUIDED` in `prompts.rs`) recommends `search2` first for "where
is X handled" and "how does Y work". Use `rg -n` for exact identifiers and complete call-site
lists and `outline` for a table of contents. In about 15 lines the section shows how to run a
search, read its first hit, and get an outline.

```sh
V=arko_workflows/examples/index_benchmark/variant-arms.json
# Build each variant's index for every prepared repository. This can run alongside
# `generate` or a run that reads none of the indexes being rebuilt.
VOYAGE_API_KEY=... $B prepare-variants --out $OUT --variants $V
$B prepare-variants --out $OUT --variants $V --names lex,lex-scope --only redis
# Run the variants with the built-in arms.
VOYAGE_API_KEY=... $B run --out $OUT --codex-home ~/.codex --name variants --arms B,lex,lex-scope,hyb-scope
```

`prepare-variants` builds `indexes/<id>@<name>/` with `arko_index_cli index2 FLAGS`. For
indexes with embeddings it adds `--wait-embeddings` so all embeddings are ready when the
build finishes. Each build uses only its own flags. It keeps the index directory across
rebuilds so the embedding cache retains vectors already paid for.

Only changes to the build flags, CLI, or commit trigger a rebuild. A new description, search
flags, or tool section won't trigger one. Use `--force` to rebuild everything. After `prepare`
checks out a different commit, rerun `prepare-variants`. The `run` command rejects variants
whose index commit differs from the checkout.

For variants with embeddings, set `VOYAGE_API_KEY` in the benchmark's environment for both
`prepare-variants` and `run`. The latter won't start without it. In agents' shells,
`arko_index search2` uses a service in the benchmark process to run the CLI with the key,
just as arm C's `arko_index_dense` does. Use `--max-embed-tokens 0` in a variant's flags to
count tokens without embedding them.

A resumed run keeps each variant's definition and indexes. You can add more variants using
new `index2` flags in the variants file, for example to vary chunk sizes or breadcrumbs inside
large definitions. Eight arms can cover a 2×2×2 factorial design.

Dry run, with the offline hashing embedder in place of Voyage:

```sh
$B prepare-variants --out $OUT/dry --variants $V --mock-embeddings
$B run --out $OUT/dry --mock --name dry-variants --arms A,B,lex,lex-scope,hyb-src,hyb-scope
```

## Layout of `--out`

```text
repos/<id>/               read-only checkouts
indexes/<id>/             arko_index index2 state (and <id>.dense/ for arm C)
indexes/<id>@<variant>/   a variant arm's index
prepare.json              commits, sizes, index build times, the CLI's hash
variants.json             the variants' definitions, index flags, builds and CLI hashes
bin/arm-<arm>/            the programs first on each arm's PATH
tasks/                    candidates, verifications and writer runs (JSON lines), transcripts
tasks.json                the task set
runs/<name>/              manifest.json, attempts.jsonl, grades.jsonl, transcripts/,
                          report.md, report.json, attempts.csv, frontier.csv, progress.json
scratch/                  each agent run's TMPDIR, removed when it ends
```

`runs/<name>/`, `tasks/`, `prepare/`, and `variants/` hold a `LOCK` file while a process works on them.
