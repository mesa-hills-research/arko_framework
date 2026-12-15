# arko_index tests and evaluation

The search quality table in the [crate README](../arko_index/README.md) compares
lexical, dense, and hybrid retrieval. Use the tools below to test the CLI and evaluate
retrieval on your own corpus.

## Tests and tools

```sh
cargo test -p arko_index --locked
python3 arko_index/tools/validate_cli.py target/release/examples/arko_index_cli
python3 arko_index/tools/audit_coverage.py CORPUS chunks.jsonl
python3 arko_index/scripts/language_check.py --cli CLI [--baseline OLD_CLI] CORPUS...
```

`validate_cli.py` tests the CLI end to end. It repeats `index`, checks hidden, ignored,
and state paths, and checks that `search` returns the best results first. It exercises
`watch` through restarts after SIGKILL, bursts of edits, SIGTERM, and a broken pipe.

`audit_coverage.py` compares `chunk` output with a corpus independently of the crate.
It checks that the chunks cover every UTF-8 file byte for byte in order. It also
checks ID uniqueness, line numbers, languages, and size limits. It reads every file, so
use a tree without `.git` or `CACHEDIR.TAG` directories.

`language_check.py` checks whole corpora by language. Use `--baseline` to compare
output for the original languages with an older build. See
[Checking whole corpora](arko_index-languages.md#checking-whole-corpora) and the
[per-language tests](arko_index-languages.md#checking).

## The pure-Rust parser

arko_index uses [Mesquite](https://github.com/mesa-hills-research/mesquite) for
[parsing](arko_index-reference.md#parsing). Mesquite ports tree-sitter 0.25.10 and 58
grammars to pure, safe Rust. Replacing the C library left `chunk` output unchanged on
eight source trees (237,312 files).

## Retrieval evaluation

`examples/dense_live_check.rs` builds an index with Voyage embeddings and runs each
question in lexical, dense, and hybrid modes. It prints ranks, scores, and token counts
for each question.

The evaluation used two JSON files (`breadth-depth-arko.json` and
`behaviour-arko.json`) with questions about a snapshot of this repository. Neither the
snapshot nor the question files are included. Point `--corpus` and `--eval-dir` at
your own data. Use `--dry-run` to count tokens without a key. A repeat run reuses the
saved state and spends only query tokens. The source file's header lists every flag.

```sh
cargo run --release -p arko_index --example dense_live_check -- --corpus DIR --eval-dir DIR --dry-run
VOYAGE_API_KEY=... cargo run --release -p arko_index --example dense_live_check -- --corpus DIR --eval-dir DIR
```

The 19 questions come in three kinds. Depth questions (9) ask where a given enum variant
is defined. Breadth questions (4) ask for a definition and its callers (7 callers in
all). Behaviour questions (6) describe in words what some code does. A question counts as
found when the expected chunk is in the top ten results.

The README results used voyage-code-4 at 1,024 dimensions. The index embedded the
path, scope, and source (the default) for 7,018 chunks. Indexing used 1,790,527 tokens
and queries used 161. Hybrid search used reciprocal rank fusion with k = 60 and 50
candidates per side.

| Mode | Depth (9) | Breadth, definitions (4) | Breadth, callers (7) | Behaviour (6) |
|---|---|---|---|---|
| Lexical (BM25) | 4 | 4 | 5 | 4 |
| Dense | 9 | 4 | 2 | 4 |
| Hybrid | 9 | 4 | 3 | 4 |

Embedding just the path and source without the context header left lexical results
unchanged. Dense search found one more behaviour answer (9, 4, 2, and 5).
