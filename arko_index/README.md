# arko_index

arko_index splits source repositories into chunks and searches them with BM25. It uses
tree-sitter to split code, prose, markup, and data in 53 languages along syntax boundaries.
A fallback with strict size limits handles other UTF-8 text. Durable watchers report each
file change as a set of chunk deltas. Chunking, lexical search, and watching all run on your
machine.

arko_index is built for coding agents and their tools. Each result gives exact byte and
line ranges in the source. Every chunk has a context header that lists the enclosing
definitions (`impl Display for Point › fn fmt`) or the Markdown document's title and
headings. The same tree and options always produce the same chunks and IDs.

For dense or hybrid search, supply a `dense::Embedder` or run a [local model](#local-models)
on a CPU or GPU. The CLI uses Voyage through arko_ai. The library itself makes no network calls.
Lexical search works as soon as the build has split the tree into chunks. Dense results
become available as the model embeds each chunk, even if the model is slow.

[Caprock](https://github.com/mesa-hills-research/caprock) stores the vectors in pure Rust
and updates them in place as they arrive. A search scans int8 codes in memory and rescores
the best candidates at full precision. On 199,999 code chunks the median query took 13.5 ms
and the search returned the exact top ten
([measurements](../docs/arko_index-reference.md#vector-store-measurements)).

## Search quality

The table counts how often the expected code appeared in the top ten results for 19
questions about a snapshot of this repository. Dense search used voyage-code-4.

| Mode | Depth (9) | Breadth, definitions (4) | Breadth, callers (7) | Behaviour (6) |
|---|---|---|---|---|
| Lexical (BM25) | 4 | 4 | 5 | 4 |
| Dense | 9 | 4 | 2 | 4 |
| Hybrid | 9 | 4 | 3 | 4 |

Dense search finds code even when the question uses different words. Lexical search finds
callers by name. The [retrieval evaluation](../docs/arko_index-evaluation.md#retrieval-evaluation)
describes the questions and the method.

## Install

```toml
[dependencies]
arko_index = "0.6.0"
```

The library uses [Mesquite](https://github.com/mesa-hills-research/mesquite) for parsing
and Caprock for vector storage. Both are pure Rust, so you don't need a C compiler. The
examples use the dev-dependency arko_ai for Voyage. Some of its dependencies require a C
compiler, so you need one to build tests and examples.

Linux is the primary platform. macOS supports everything but `watch2`. The crate also
compiles on Windows (see [Platforms](../docs/arko_index-reference.md#platforms)).

## Usage

The CLI ships as the `arko_index_cli` example:

```sh
cargo build --release -p arko_index --example arko_index_cli
CLI=target/release/examples/arko_index_cli
$CLI chunk ./repo > chunks.jsonl
$CLI index2 ./repo ./index-state           # disk-resident BM25 index
$CLI search2 ./index-state 'exponential backoff retry'
$CLI outline ./repo                        # path:start-end, kind, and enclosing symbols
$CLI watch2 ./repo ./watch-state           # JSONL durable delta stream (Linux)
# Choosing files (any command that walks a tree)
$CLI chunk --respect-ignore --exclude 'vendor/' --report skipped.json ./repo
# Dense and hybrid search (opt-in, spends Voyage tokens)
export VOYAGE_API_KEY=...
$CLI index2 --embed voyage-code-4 --max-embed-tokens 5000000 ./repo ./index-state
$CLI status ./index-state                  # progress of background embedding
$CLI index2 ./repo ./index-state           # later builds reuse the saved model and cache
$CLI search2 --text ./index-state 'where is the input limit applied'   # hybrid
$CLI search2 --mode lexical --language rust ./index-state 'RetryPolicy'
$CLI search2 --path-prefix src/net ./index-state 'retry'   # one folder (whole path components)
# Local dense search needs no key and costs nothing. Build with --features local-embed.
$CLI index2 --embed local ./repo ./index-state
```

In Rust:

```rust
use arko_index::bench_v1::{chunk_str, Options};
use std::path::Path;
let chunks = chunk_str(Path::new("sample.rs"), "fn hello() {}\n", &Options::default())?;
```

By default arko_index indexes every regular file under the root, including hidden files and
files ignored by Git. It skips `.git`, its own state directories, and directories marked with
`CACHEDIR.TAG` (for example, Cargo's `target/`). If a file is binary, unreadable, or isn't
UTF-8, arko_index skips and reports it, then continues with the next file.

- `--respect-ignore` honours `.gitignore`, `.ignore`, and `.git/info/exclude`.
- `--exclude` and `--include` accept gitignore patterns.
- `--report FILE` lists everything arko_index skipped and why.

Use `FileRules` to set the same rules in Rust. See
[File selection](../docs/arko_index-reference.md#file-selection).

## Context headers

A chunk's `scope` lists the enclosing definitions from the syntax tree. In Markdown it
lists the document title and the sequence of headings that lead to the chunk. The header
of each search result has the form `path:start_line-end_line · scope`:

```text
src/geometry.rs:27-34 · mod geometry › impl fmt::Display for Point › fn fmt
tools/retry.py:22-32 · class RetryPolicy › async def run
src/pool.ts:5-17 · namespace Storage
include/router.h:18-26 · namespace net › namespace http › class Router › function find
docs/guide.md:14-21 · Guide › ## Install › ### Linux
```

Headers are metadata and don't affect chunk boundaries or IDs. See
[arko_index languages](../docs/arko_index-languages.md) for each language's labels and
[Context headers](../docs/arko_index-reference.md#context-headers) for limits and formats.

## Local models

Enable `local-embed` to run a code-embedding model on the CPU with the pure Rust
`dense::local::LocalEmbedder`. Dense search then needs no API key and costs nothing per
token. `--embed local` selects nomic-ai/CodeRankEmbed (137M parameters, MIT). The first
build downloads the pinned files (548 MB) into the Hugging Face cache.

CodeRankEmbed uses int8 for most arithmetic. In the evaluation it ran about 1.4 times
as fast as f32 (`local:f32`). The cosine similarity between the int8 and f32 vectors was
at least 0.998. On the questions above, dense search with CodeRankEmbed found the answers
that voyage-code-4 found.

On 6 cores of a laptop's i9-13980HX, CodeRankEmbed processed about 7.6 chunks per second.
The 7,521 chunks in the evaluation snapshot took about 16 minutes. You can search by
keyword during that time. Later builds reuse the cached vectors.

To run the same models on a GPU, enable `local-embed-cuda` (NVIDIA through CUDA) or
`local-embed-gpu` (Vulkan, Metal, or DirectX 12 through wgpu). Choose f32, f16, or bf16
(for example, `--embed local:f16:gpu`). See
[arko_index local embeddings](../docs/arko_index-local-embeddings.md) for models, GPUs,
measurements, and evaluation results.

## Watchers

`watch` (any platform) and `watch2` (Linux, inotify) stream chunk deltas as JSON lines.
The watcher commits each delta to disk before delivery and replays it until the consumer
acknowledges it. To receive every change at least once even after a crash, acknowledge each
delta only after saving the result to durable storage. See
[Watchers](../docs/arko_index-reference.md#watchers).

## Languages

Astro, Bash, C, C#, C++, CMake, CSS, CUDA, Dart, diffs and patches, DTD, Elixir, Elm,
embedded templates (ERB, EJS), Erlang, F#, Fortran, GLSL, Go, GraphQL, Haskell, HCL
(Terraform), HTML, Java, JavaScript, JSON, Julia, Kotlin, Lua, Make, Markdown and MDX,
Objective-C, OCaml, Odin, Perl, PHP, PowerShell, Protocol Buffers, Python, R, Ruby, Rust,
Scala, Solidity, SQL, Svelte, Swift, TOML, TypeScript and TSX, Verilog, XML, YAML, and Zig.

arko_index splits code by definition, prose by section, markup by element, and data by
key or table. It splits diffs into file sections and hunks.
[arko_index languages](../docs/arko_index-languages.md) lists each language's file names,
extensions, and rules. It also explains how arko_index handles ambiguous extensions
(`.h`, `.m`, `.v`, `.pl`).

## Parsing

[Mesquite](https://github.com/mesa-hills-research/mesquite) ports tree-sitter 0.25.10
and 58 grammars to pure, safe Rust. It produces the same chunks as the C tree-sitter
library arko_index used before.

## Documentation

- The [arko_index reference](../docs/arko_index-reference.md) covers the API, the CLI, file
  selection, chunking, context headers, search, dense and hybrid search, the watchers, environment
  variables, defaults, on-disk state, platforms, and trade-offs.
- [arko_index languages](../docs/arko_index-languages.md) says which grammar parses a file,
  gives the rules of each language, and describes Markdown front matter.
- [arko_index tests and evaluation](../docs/arko_index-evaluation.md) gives the test commands
  and validation tools, and the retrieval evaluation behind the table above.
- [arko_index local embeddings](../docs/arko_index-local-embeddings.md) describes the local
  models, how they run, their speed, and their retrieval quality.

## License

Licensed under either of [Apache License, Version 2.0](../LICENSE-APACHE) or
[MIT license](../LICENSE-MIT), at your option.
