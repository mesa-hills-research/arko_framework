# arko_index reference

arko_index uses tree-sitter to split source trees along syntax boundaries. It builds
offline BM25 indexes and keeps chunk snapshots current with durable watchers. You can
also embed chunks for dense and hybrid search.

The library makes no network calls and depends on no other Arko crate. Supply your own
`dense::Embedder` or run a local model on the CPU (`local-embed`) or GPU
(`local-embed-cuda` or `local-embed-gpu`). The examples use arko_ai's Voyage client as
a dev-dependency.

See the [crate README](../arko_index/README.md) for an overview. This reference covers
file selection, chunk boundaries and IDs, context headers, dense and hybrid search, and
watcher durability. It also lists the API, CLI, environment variables, defaults, and
on-disk state.

## Modules

| Module | What it holds | Code |
|---|---|---|
| `arko_index::bench_v1` | Chunking and the polling watcher, with `Options`, `SourceSpan`, `Chunk`, `FileMetadata`, `FileChunks`, `CHUNK_FORMAT`, `Delta`, `Error`, `Watcher`, `chunk_str`, `chunk_str_with_metadata`, `chunk_file`, `chunk_file_with_metadata`, `chunk_dir`, `chunk_dir_each`, `chunk_dir_map`, `open_watch`, the `_with` variants. It re-exports `FileRules`, `Report`, `SkipReason`, `Skipped`. | `arko_index/src/bench_v1.rs`, `arko_index/src/watch.rs`, `arko_index/src/syntax.rs`, `arko_index/src/languages.rs`, `arko_index/src/rules/`, `arko_index/src/headers.rs`, `arko_index/src/front_matter.rs` |
| `arko_index::search` | The first index format (one JSON file), with `index`, `index_with`, `search`, `outline`. | `arko_index/src/search.rs` |
| `arko_index::index2` | The disk-resident index, with `index`, `index_with`, `build`, `BuildOptions`, `search`, `dense_info`, `BuildStats`, and its embedding, `embed`, `status`, `IndexStatus`. | `arko_index/src/index2.rs` |
| `arko_index::dense` | Embeddings, with `Embedder`, `ModelDescriptor`, `EmbedLimits`, `Embedding`, `InputKind`, `HashEmbedder`, `embed_query`, `render`, `render_with`, `EmbedText`, `RENDER_VERSION`, `DenseConfig`, `DenseBuild`, `EmbedProgress`, `EmbedStats`, `EmbedState`, `DenseIndexInfo`. | `arko_index/src/dense/` |
| `arko_index::dense::local` | Behind the feature `local-embed`, with `LocalEmbedder`, `LocalModel`, `Precision`, `Device`, `Placement`, `BatchStats`, `ModelFile`, `Architecture`, `Pooling`, `MODELS`, `DEFAULT_MODEL`, `CODE_RANK_EMBED`, `JINA_CODE_V2`, `DEFAULT_BATCH_TOKENS`, `DEFAULT_GPU_BATCH_TOKENS`, `find`. GPUs with `local-embed-cuda` and `local-embed-gpu`. | `arko_index/src/dense/local/` |
| `arko_index::vector` | Vector storage, with `VectorStore`, `CaprockStore`, `StoreConfig`, `Quantization`, `VectorIndex`, `Filter`, `VectorId`, `VectorMeta`, `VectorRecord`, `VectorHit`. | `arko_index/src/vector.rs` |
| `arko_index::hybrid` | Lexical, dense, and hybrid search, with `search`, `SearchRequest`, `Mode`, `Fusion`, `fuse`, `Fused`, `SearchHit`, `SearchResults`. | `arko_index/src/hybrid.rs` |
| `arko_index::watch2` | `Watcher2`, the inotify watcher, on Linux only. | `arko_index/src/watch2.rs` |
| crate root | `FileRules`, `Report`, `SkipReason`, `Skipped`, `threads()`, and on Unix `bench_scan`, `bench_scan_with`. | `arko_index/src/lib.rs`, `arko_index/src/files.rs`, `arko_index/src/par.rs`, `arko_index/src/scan.rs` |

Errors are `bench_v1::Error`, a boxed `std::error::Error + Send + Sync`.

## Chunking

| Item | What it does |
|---|---|
| `Options { max_bytes, front_matter_description }` | `max_bytes` limits source bytes per chunk (default 4,096, minimum 4). The rendered chunk (path, newline, source) is also limited to 24,000 bytes. Enable `front_matter_description` (default `false`) to start Markdown scopes with the title and description instead of the title alone. |
| `chunk_str(path, text, options)` | Chunks the text and keeps the supplied path verbatim. The extension or file name selects the grammar. |
| `chunk_str_with_metadata(path, text, options)` | Returns `FileChunks { metadata, chunks }`. For Markdown this includes the metadata region (`FileMetadata`) along with the chunks. |
| `chunk_file(path, options)`, `chunk_file_with_metadata(path, options)` | Reads and chunks one file under its file name. A binary or non-UTF-8 file gives no chunks. |
| `chunk_dir(root, options)`, `chunk_dir_with(root, options, rules)` | Every file the rules select, in path order. `_with` also returns the `Report`. |
| `chunk_dir_each[_with](root, options, [rules,] threads, sink)` | Streams each file's chunks to `sink` in path order, chunking on `threads` workers. A panic in `sink` returns the error `panicked: MESSAGE`. |
| `chunk_dir_map[_with](root, options, [rules,] threads, map, sink)` | Like `chunk_dir_each`, applying `map` to each file's `FileChunks` on the worker (the CLI renders JSON there). Memory is bounded by a reorder window of source bytes. A panic in `map` or `sink` returns the error `panicked: MESSAGE`. |

```rust
use arko_index::bench_v1::{chunk_str, Options};
use std::path::Path;
let chunks = chunk_str(Path::new("sample.rs"), "fn hello() {}\n", &Options::default())?;
```

arko_index recognises 53 languages by extension and well-known file names like
`Makefile`, `CMakeLists.txt`, and `PKGBUILD`. See
[arko_index languages](arko_index-languages.md) for the rules. All other files use
`text` and the bounded fallback.

### Paths and coverage

For directory input, paths are slash-separated and relative.
`chunk_file` uses the file name, and `chunk_str` keeps the supplied UTF-8 path verbatim.
On Unix, literal backslashes are filename characters rather than separators. To avoid
path collisions, a directory walk skips and reports names it can't decode. `chunk_file`
and `chunk_str` return an error for those names.

Empty files produce no chunks. Each byte of included text, even whitespace, belongs to
exactly one chunk or to a Markdown metadata region. `chunk_str_with_metadata` and
`chunk_file_with_metadata` return this region with the chunks.

A result is metadata, not a copy of the source. Read the half-open UTF-8 byte range
`start_byte..end_byte` of `ROOT/path` to see the exact text. Lines are inclusive and
1-based, and a final newline belongs to its line.

### `Chunk` fields

The CLI writes one JSON object per chunk with the following fields in order:

| Field | Meaning |
|---|---|
| `id` | SHA-256 ID based on the path, trimmed content, and occurrence number. |
| `path` | Relative path with slash separators. |
| `start_byte`, `end_byte` | Half-open UTF-8 byte range. |
| `start_line`, `end_line` | Inclusive line range starting at 1. |
| `language` | Detected language. |
| `symbol_path` | Enclosing symbols. |
| `kind` | Syntax kind, `function_family` for a merged pair, or a fallback kind. |
| `token_estimate` | Conservative upper bound based on the byte count of the path, newline, and source. |
| `scope` | Enclosing definitions (`impl Display for Point › fn fmt`) or Markdown heading chain. Omitted when empty. |

`Chunk::header()` returns `path:start_line-end_line · scope`.

### `FileMetadata` fields

Only Markdown files with front matter or leading MDX import/export lines have a
`FileMetadata` record. Each byte belongs to exactly one chunk or to this region. In
format 3 the CLI writes one JSON line before the file's chunks:

| Field | Meaning |
|---|---|
| `file` | File path. |
| `metadata_range` | `SourceSpan` from byte 0 with `start_byte`, `end_byte`, `start_line`, and `end_line`. |
| `front_matter` | Raw block including delimiters. Omitted when empty. |
| `title`, `description` | Omitted if absent from the front matter. |

A `Delta` contains a monotonic `sequence`, `added` chunks, `removed` IDs, and `changed`
chunks. A chunk counts as changed if its ID stays the same but its bytes or any other
field changes, including the range, line numbers, scope, or symbol path. Applying a
delta as set operations to the previous snapshot produces the next snapshot.

### Boundaries and identities

* Default `max_bytes=4096` is a strict source bound. Values below 4 are rejected
  because one UTF-8 scalar can occupy four bytes. Every range endpoint is on a UTF-8
  boundary.
* A separate 24,000 **rendered-byte** safety cap includes the entire path and
  newline, even for arbitrarily large `max_bytes`. Pathological paths with no room
  for a scalar are rejected, not silently truncated. `token_estimate` is a
  conservative byte upper bound including the path, not an exact tokenizer count.
* Function, method, and type boundaries are preferred. Comments and attributes attach
  forward. Namespace, class, and impl bodies and nested object-call wrappers expose
  member boundaries. Oversized nodes split recursively, and adjacent non-definition
  siblings are packed within the same syntax scope.
* Exactly two adjacent short callable definitions may form a `function_family` if
  they are true AST siblings and share an overload name or a nontrivial first word in
  compound identifiers (`render_plain` / `render_debug`). The pair is at most 1,200
  bytes and each constituent supplies at least a third of its nonwhitespace bytes.
  Identical duplicates stay separate, and long same-family runs are not greedily
  paired. Family chunks are not merged again as tiny definitions.
* Sustained runs (eight or more) of tiny same-kind definitions can be combined into
  coherent groups up to 768 bytes. Content-derived cut points resynchronize after an
  insertion, unlike fixed-count windows. Ordinary short files and substantial
  unrelated functions stay independent.
* The C++ grammar parses `.h` files but their `language` remains `c`. If parsing C or
  C++ fails, the parser retries with generic annotation macros replaced by spaces in a
  temporary buffer. It keeps the new tree only if ERROR coverage decreases. Returned
  ranges always refer to the original source.
* The parser stops after `100 × min(1,000 + one per 32 bytes of input, 50,000)`
  operations (at most 5 million). Counting operations instead of time gives the same
  result on every machine. Some files still take minutes to parse, especially deeply
  nested, unclosed XML or Svelte tags.
* The bounded fallback splits the whole file if parsing exhausts the budget or any
  physical line exceeds 65,536 bytes. It also handles grammar panics and scanners
  stopped by the runtime for repeatedly advancing at end of input. A directory walk
  records the latter two failures in `warnings` (see
  [File selection](#file-selection)).
* The parser descends through single-child AST wrappers iteratively with a depth limit.
  Missing parses, unsupported formats, deep recovery trees, and oversized atomic
  literals also use the fallback. It prefers complete lines or whitespace, then a UTF-8
  boundary. Exact coverage and the size limit take priority, so an oversized atom or
  string splits internally.
* IDs hash the path plus the trimmed chunk content, with a per-content occurrence
  ordinal. Absolute offsets are excluded, so unrelated edits do not change the IDs of
  unchanged units. Identical duplicates get distinct IDs. Renames change IDs. Edits
  to a merged unit can change that unit's membership and identity, and nearby
  content-defined groups resynchronize. Source offsets are always current.

### Context headers

A search result displays `scope` in its header (`path:start_line-end_line · scope`).
The scope depends on the content:

* In code, the syntax tree supplies the enclosing definitions including the chunk's own
  definition. For merged chunks (function families or groups of tiny definitions), the
  members follow the enclosing scope separated by ` | `. Text between definitions shows
  the enclosing scope.
* In Markdown (`.md`, `.markdown`, `.mdx`), the document title precedes the heading
  chain in effect at the start of the chunk.
* Other text has no scope.

See [arko_index languages](arko_index-languages.md) for Markdown rules and labels for
each language, including the original nine.

Labels longer than 200 bytes end in `…`, and a scope over 1,000 bytes keeps its innermost
elements after `… › `. `symbol_path` is unchanged, with names only (`Point::fmt`), without
modules or keywords. Headers are metadata and never change chunk boundaries or IDs.

#### Chunk format versions

`bench_v1::CHUNK_FORMAT` is now 3.

* Format 1 had ten fields ending with `token_estimate`.
* Format 2 added `scope` without changing boundaries or IDs. An empty scope is omitted,
  so chunks without a scope serialize exactly as before. Readers treat a missing
  `scope` as empty.
* Format 3 keeps the format 2 chunk fields. In `chunk` output it adds a `FileMetadata`
  line before the chunks of Markdown files with a metadata region (front matter or
  leading MDX imports and exports). This line has `file` instead of `id`.

Watcher states and index documents from before format 2 still load. Their chunks have
no scope. On first open the watcher delivers a one-time `changed` delta for every chunk
that gains a scope. IDs, bytes, and lines stay the same.

## File selection

The same rules apply to every command that walks a tree and to the library
(`chunk_dir`, `chunk_dir_each`, `chunk_dir_map`, `open_watch`, `search::index`,
`index2::index`, `Watcher2::open`, and their `_with` variants).

### Defaults

The index includes all regular files under the root, even hidden and gitignored files,
with these exceptions:

* `.git` directories and `.git` files (one-line `gitdir:` pointers for submodules or
  linked worktrees).
* Directories with a valid `CACHEDIR.TAG`. The first 43 bytes of the file must be
  `Signature: 8a477f597d28d172789f06886806bc55` (see the
  [Cache Directory Tagging Specification](https://bford.info/cachedir/)). Cargo writes
  this tag in `target/`, as do other build tools and caches in their directories. An
  untagged `target` directory like Linux's `drivers/target` is indexed normally. The
  root is always indexed even if tagged. Use `--include` to include a tagged
  subdirectory explicitly.
* State directories inside the root. This includes the `STATE_DIR` passed to `index`,
  `index2`, `watch`, or `watch2` and any directory with the `.arko-index-state` marker
  created by these commands.

No other name is excluded. Symbolic links are never followed. A link is reported, and
a target inside the root is indexed under its own path. Ignore files are read only when
you opt in, and ignore files in directories **above** the root never apply.

### Files that cannot be indexed are skipped and reported

The [report](#the-report) lists each skipped entry and the reason. The run continues.

| Reason | Meaning |
|---|---|
| `binary` | the file contains a NUL byte |
| `not-utf8` | no NUL byte, but not valid UTF-8 (Latin-1 text, for example) |
| `name-not-utf8` | the file or directory name is not UTF-8 (chunk paths are UTF-8), and a directory is skipped whole |
| `unreadable` | reading the file or listing the directory failed (`detail` has the error) |
| `symlink` | a symbolic link (not followed) |
| `special` | a FIFO, socket, or device |
| `git-dir`, `git-file`, `cachedir-tag`, `state-dir` | the default exclusions above (a directory's contents are not visited) |

A missing or unreadable root is still an error.

#### File selection options

| CLI (repeatable where it takes a pattern) | `FileRules` field in the library | Effect |
|---|---|---|
| `--respect-ignore` | `respect_ignore: true` | Honour `.gitignore`, `.ignore`, and repository `.git/info/exclude` files at or below the root. Git syntax applies even outside a checkout. Deeper files override shallower ones and `!` re-includes entries. `.ignore` overrides `.gitignore`, and `.gitignore` overrides `.git/info/exclude`. |
| `--exclude PATTERN` | `exclude` | A file or directory matching a pattern is not indexed (a directory is not entered). |
| `--include PATTERN` | `include` | When given, only files matching a pattern, directly or through one of their directories, are indexed. A pattern that matches a `CACHEDIR.TAG` directory itself brings it back. |
| `--report FILE` | (returned) | Also write the full report as JSON to `FILE`. |

Patterns use gitignore syntax relative to the root. For example, `vendor/` matches any
directory named `vendor` and `/build/` matches only at the root. Other examples include
`*.min.js`, `docs/**/*.svg`, and `!keep.md` to re-include within the same list. An
invalid pattern fails before any work starts.

`--exclude` always wins. To include a tagged directory, match the directory itself with
`--include` (`target/`, `/build/cache/`, or even `*`). A pattern like `*.rs` that
matches only files inside it won't work. `.git` and state directories stay excluded.

The CLI also accepts `--opt=value`. Use `--` to end the options. In Rust, set the
fields on `FileRules` directly:

```rust
use arko_index::bench_v1::{chunk_dir_with, FileRules, Options};
let mut rules = FileRules::default(); // non_exhaustive: set fields on a default
rules.respect_ignore = true;
rules.exclude.push("vendor/".into());
let (chunks, report) = chunk_dir_with(std::path::Path::new("."), &Options::default(), &rules)?;
eprintln!("{}", report.summary());
```

`--respect-ignore` reads `.gitignore` and `.ignore` files at or below the root. It also
reads `.git/info/exclude` for every repository with a `.git` directory in the tree.
Those exclusions apply to everything under that repository, including nested
repositories.

The following files don't apply:

* Ignore files above the root. If you index a subdirectory, the repository's top-level
  `.gitignore` has no effect. Index the repository root or repeat those patterns with
  `--exclude`.
* Global Git excludes (`core.excludesFile`, `~/.config/git/ignore`).
* `info/exclude` for a repository with a `.git` file rather than a directory.
  Submodules and linked worktrees store that file in a separate Git directory.

The first matching exclusion determines the reported reason. Checks run in this order:

1. Ignore files if enabled, symlinks, special files, `.git` directories or files, then
   state directories.
2. `--exclude`, `--include` (files only), invalid UTF-8 names, then `CACHEDIR.TAG`
   unless `--include` matches the directory.
3. On reading the file, `unreadable`, `binary`, then `not-utf8`.

### The report

`skipped` lists every file omitted and why, except entries excluded by your rules.
Ignore files have separate counters (`ignored_by_gitignore`, `ignored_by_ignore_file`,
`ignored_by_git_info_exclude`). Each directory counts once. `ignored` lists up to 1,000
entries in sorted order. The counts include all entries. `excluded_by_pattern` and
`not_included` count exclusions by `--exclude` and `--include`.

* `chunk` and `outline` print a summary to stderr only if nothing was indexed, a
  warning occurred, or something beyond the built-in exclusions was skipped. Built-in
  exclusions are `.git`, `CACHEDIR.TAG` directories, and state directories. The summary
  ends in `; N warnings` if applicable. The CLI then prints up to 20 entries per reason
  and each warning as `arko_index: warning: …`. It reports only counts for `binary`,
  `symlink`, `git-dir`, `git-file`, and `state-dir`. `--report FILE` always writes the
  full report:

  ```text
  arko_index: 90419 files indexed, 87 skipped (4 binary, 2 not-utf8, 81 symlink)
  arko_index: skipped (not-utf8): arch/m68k/hp300/hp300map.map
  arko_index: skipped (not-utf8): drivers/tty/vt/defkeymap.map
  ```
* `index` and `index2` always print the summary and entries after their own status
  line. They write the full report to `STATE_DIR/report.json` after committing the
  index.
* `watch` and `watch2` print the report at startup and a new summary when counts
  change. They replace `STATE_DIR/report.json` atomically whenever the report changes.
  `watch2` does this immediately after delivering the batch's delta. Watchers rebuild
  the report at startup, so they skip `fsync` for it.
* `bench-scan` accepts the rules but writes no report.

In the library, `chunk_dir_with` and `chunk_dir_each_with` return a `Report`.
`search::index_with` returns `(chunk count, Report)` and `index2::index_with` includes
it in `BuildStats::report`. Read the current report with `Watcher::report()` or
`Watcher2::report()`. `Report::summary()` and `Report::notable(limit)` produce the CLI
lines.

In `report.json`, paths are relative with slash separators. Directory paths end in `/`
and invalid UTF-8 bytes appear as `\xHH`:

```json
{
  "rules": { "respect_ignore": false, "exclude": [], "include": [] },
  "files": 90419,
  "counts": { "binary": 4, "not-utf8": 2, "symlink": 81 },
  "skipped": [
    { "path": "arch/m68k/hp300/hp300map.map", "reason": "not-utf8" },
    { "path": "secret.key", "reason": "unreadable", "detail": "Permission denied (os error 13)" }
  ],
  "excluded_by_pattern": 0,
  "not_included": 0,
  "ignored_by_gitignore": 0,
  "ignored_by_ignore_file": 0,
  "ignored_by_git_info_exclude": 0
}
```

With `--respect-ignore`, `ignored` contains entries like
`{ "path": "target/", "reason": "gitignore" }`. Possible reasons are `gitignore`,
`ignore-file`, and `git-info-exclude`.

`warnings` lists problems that didn't cause a skip. It's omitted when empty. Examples
include invalid lines in ignore files and parser failures that caused a file to be
chunked as plain text:

```text
PATH: the LANG parser panicked (MESSAGE), chunked as plain text
PATH: the LANG parser stopped (a scanner never returned), chunked as plain text
```

Parser warnings come from `chunk_dir*` walks, `index2` builds (`report.json` and
`BuildStats::report`), and both watchers' `report()`. A watcher keeps one in memory
only, while the file is unchanged in that process. `chunk_str`, `chunk_file`, and
`search::index` chunk such a file as text without a warning.

### The API

`FileRules` is `#[non_exhaustive]`, so set fields on `FileRules::default()`.
`respect_ignore` defaults to `false`. Both lists of gitignore patterns (`exclude` and
`include`) start empty. `FileRules::validate` rejects invalid patterns before any work
begins.

`Report` is also `#[non_exhaustive]`. Its fields are `rules`, `files` (number indexed),
`counts` (per `SkipReason`), `skipped` (`Skipped { path, reason, detail }`), `ignored`
(up to 1,000 entries), and `warnings`. The remaining counters are `excluded_by_pattern`,
`not_included`, `ignored_by_gitignore`, `ignored_by_ignore_file`, and
`ignored_by_git_info_exclude`. The CLI uses `summary()`, `notable(limit)`,
`worth_printing()`, and `ignored_total()` for its output.

`SkipReason` is one of `binary`, `not-utf8`, `name-not-utf8`, `unreadable`, `symlink`,
`special`, `git-dir`, `git-file`, `cachedir-tag`, `state-dir`, and with
`respect_ignore` `gitignore`, `ignore-file`, `git-info-exclude`.
`is_default_exclusion()` is true for `git-dir`, `git-file`, `cachedir-tag`, and
`state-dir`.

#### Watchers and rule changes

`watch` reapplies the rules on every poll. Adding or removing a `CACHEDIR.TAG` or
editing an active ignore file (including `.git/info/exclude`) produces a delta like any
other change.

`watch2` runs a full reconciliation for any `CACHEDIR.TAG` event. If ignore files are
enabled, it does the same for `.gitignore`, `.ignore`, and `.git/info/exclude`. It
watches `.git/info` only for `exclude`. A newly created `.git/info` under an existing
`.git` is detected at the next full reconciliation. An excluded tagged directory keeps
a watch only on itself to detect tag removal.

For other file events, `watch2` walks from the root to each affected directory and
lists it again. This applies all rules along the path just as in a full walk. Full
reconciliations refresh the `excluded_by_pattern`, `not_included`, and `ignored_by_*`
counts and the `ignored` list.

Both watchers save their rules. On restart, they reconcile changed rules just like
changes made while offline. The first delta removes chunks for newly excluded files and
adds chunks for newly included files. `rules_changed()` reports the change and the CLI
prints a note. To avoid this, use the same options on every start.

## Search

| Item | What it does |
|---|---|
| `search::index[_with](root, state_dir, options, [rules])` | Chunks the tree and writes `index.json`. Returns the chunk count (and the `Report`). |
| `search::search(state_dir, query)` | Loads `index.json`. Returns up to ten chunks, best first. |
| `search::outline(chunks)` | Groups chunks by path for a human-readable outline. |
| `index2::index[_with](root, state_dir, options, threads, mem_budget, [rules])` | Builds a new generation with postings memory bounded by `mem_budget` bytes, lexical only. Returns `BuildStats { docs, terms, runs, report, dense }`. |
| `index2::build(root, state_dir, options, &BuildOptions)` | Uses `BuildOptions { threads, mem_budget, rules, lexical_scope, dense }` (`#[non_exhaustive]`, `Default`, `with_*`). Enable `lexical_scope` (default `false`) to index words in the scope too. With `dense: Some(DenseBuild)`, `build` publishes the generation for lexical search before embedding. It embeds before returning unless you set `DenseBuild::embed_later` and call `index2::embed` separately. |
| `index2::embed(state_dir, &DenseBuild)` | Embeds missing texts with the current generation's model and settings. Stores vectors after each request and returns `EmbedStats`. |
| `index2::search(state_dir, query)` | Reads only the query terms' postings of the current generation. Same results as `search::search` on the same tree (unless the index was built with `lexical_scope`). |
| `index2::dense_info(state_dir)` | Returns `DenseIndexInfo` for the current generation or `None`. It reports the format version, model, render version, embedded text, quantization, vector index, vector store directory, chunk count, chunks with vectors, and `state`. It also provides `store_config()`. Like `hybrid::search`, it retries if the generation changes mid-read so `search2` can choose its default mode from the current generation. |
| `index2::status(state_dir)` | Returns `IndexStatus { generation, docs, dense, embedding, progress, stopped }`. This includes the current generation, chunk count, `DenseIndexInfo`, whether embedding is active, and the latest `EmbedProgress` for this generation. If a stop signal ended the run, `stopped` gives the reason. |

`search` and `search2` score with BM25 (k1 = 1.2, b = 0.75) over lowercase words plus
identifier components (snake_case parts and camelCase humps), so `retryPolicy` matches
`retry policy`. Ties break by path, then start byte. At most ten hits are returned
(`search2 --limit` and the library's `hybrid::search` choose another number).

`index2` writes each generation to a new directory and atomically replaces `CURRENT2`
to publish it. Readers use the previous generation until the switch. If a build fails
before publication, it removes the new directory.

The build accumulates postings in memory up to a budget (CLI default 256 MB,
`ARKO_INDEX_INDEX_MEM_MB`), then spills them into sorted runs for merging. With
embeddings enabled, the build opens the vector store to count existing vectors for this
generation. The embedding run opens the store for writing. Both load the codes (1 KB
per chunk at 1,024 dimensions with int8, 4 KB with f32).

Watchers maintain chunk snapshots. Rerun `index2` to refresh search or pass `--index`
to a CLI watcher to rebuild automatically as the tree changes. Only chunks with changed
text need embedding again.

## Dense and hybrid search

Dense search compares embeddings to find code even when the query uses different words.
Hybrid search combines dense and lexical results. Indexes support only lexical search
unless you enable embeddings at build time. Providers may bill for embeddings.

Lexical search is available as soon as the build publishes a generation. Dense coverage
increases as the [embedding run](#embedding-runs) progresses. See the
[retrieval evaluation](arko_index-evaluation.md#retrieval-evaluation) for a comparison
of all three modes.

### Embedders

Implement `dense::Embedder` to supply a provider:

* `descriptor()` identifies the provider, model, dimensions, and optional revision. It
  also specifies whether documents and queries use different input types.
* `limits()` returns the request limits.
* `count_tokens()` counts tokens or estimates an upper bound.
* `embed(texts, Document | Query)` returns vectors and the number of tokens billed.

Local models (`dense::local::LocalEmbedder`) implement this trait too. For offline
tests and experiments, `dense::HashEmbedder` uses deterministic feature hashing without
modelling meaning.

The examples adapt arko_ai's Voyage client in `support/voyage.rs` for HTTP, error
classification, and tokenization. The adapter sets `input_type` to `document` or `query`
and always sends the dimensions and `truncation: false`. Each request contains up to
1,000 texts and 320,000 tokens (the measured limit for voyage-code-4). The adapter
retries transient failures four times with backoff.

### What is embedded

The embedded text (render version 1, `dense::render`) is the path, the scope on its
own line when there is one, then the chunk's source without leading and trailing
whitespace. Line numbers are left out, so an edit above a chunk does not change its
text. `--embed-text source` embeds the source alone and `path-source` the path and the
source (`dense::EmbedText`, saved in `dense.json`).

### The model is chosen per index and saved

Each build with embeddings saves its settings in `STATE_DIR/dense.json`
(`dense::DenseConfig`). This includes the provider, model, dimensions, input types,
render version, vector codes and index, token cap, and embedded text.

Later CLI builds reuse these settings unless you specify `--embed`. For example, a
rebuild after a watcher reports changes automatically uses the same model. Library
callers use `DenseConfig::load` with `DenseBuild::from_config`. To turn off embeddings
for the index, use `--no-embed` or `DenseConfig::remove`.

Each generation's own `dense.json` records its model and vector coverage. Dense search
uses that model for queries and rejects an embedder for a different model.

### Embeddings are cached

The cache in `STATE_DIR/embed-cache/<model key>/` spans generations. Its keys combine
the model descriptor with the SHA-256 of the rendered text. A run embeds each distinct
missing text once. Set `DenseBuild::borrow_caches` to copy matching vectors from other
index state directories before embedding.

Changing the model, dimensions, or input types requires new embeddings in a separate
cache directory. Switching back reuses the original cache at no cost. Each request
appends vectors to the cache and calls `fsync`, so completed requests stay cached if
the run fails, stops, or is killed.

After publishing, a build compacts the model's cache if it contains more records than
twice the number of distinct texts in the index plus 1,024. If embedding is in
progress, a later build handles compaction. Other models' caches remain until you
delete their directories.

### Token accounting and the cap

`index2::embed` returns `dense::EmbedStats`. Builds that embed before returning include
the same statistics in `BuildStats::dense`. The CLI prints the statistics for chunks,
distinct texts, cache hits, borrowed vectors, texts embedded, requests, and tokens
billed (as reported by Voyage for Voyage requests).

Set `DenseBuild::max_tokens` (`--max-embed-tokens N`) to limit billed tokens. The index
saves the cap. There's no limit by default. Each run gets its own allowance, including
a run taking over a newer generation. Use `--max-embed-tokens 0` to report the full
count without sending requests.

The run stops before a request would exceed the cap. The generation stays searchable.
Chunks without vectors can still match lexical queries, including the lexical part of
a hybrid search. `not_embedded` counts the remaining texts and `not_embedded_tokens`
estimates the tokens needed to finish. A later run with a higher cap embeds only
those texts.

For query budgets, `SearchResults::query_tokens` reports tokens billed for the query.
It returns 0 for lexical search or if the caller supplies a vector already embedded
with `dense::embed_query`.

### Vectors

[Caprock](https://github.com/mesa-hills-research/caprock) stores vectors in
`STATE_DIR/vectors-<digest>/`. This pure, safe Rust library uses one store per model
and settings combination (`vector::StoreConfig::dir_name`). Embedding runs update it in
place. Each update commits atomically. A crash preserves the last commit.

A vector ID hashes the chunk's path, the hash of its embedded text, and its rank among
chunks with identical text in that file. An unchanged chunk keeps its vector even if
the document ID changes. After a rebuild, the run adds vectors for new or edited chunks
and removes obsolete vectors (`EmbedStats::vectors_added`, `vectors_removed`).

* Dense search scans the int8 codes of every vector in memory (1 byte per dimension).
  It rescores each segment's best `max(4 × k, 40)` candidates with full-precision
  vectors on disk for exact cosine similarities. Equal scores are ordered by vector ID.
* `--quantize f32` (`Quantization::F32`) stores exact f32 codes at 4 bytes per
  dimension.
* `--vector-index graph` (`VectorIndex::Graph`) adds a Vamana graph to each segment of
  at least 20,000 vectors. For very large indexes or high query rates, this trades some
  recall and build time for searches that take about a millisecond. See the
  [measurements](#vector-store-measurements) below.

The first step of an embedding run removes vectors from older generations that the
current generation no longer needs. Until then, searches skip those vectors and request
as many extra candidates as there are excess vectors. If a build switches generations
during a search, the search starts over.

A run for a new model or settings and a build without embeddings both remove obsolete
stores. They first rename the directories to `vectors-removed-...` so an interrupted
removal can't leave a store another run might open.

If the store is damaged, missing a file, or in an unreadable format, the run replaces it
and restores vectors from the embedding cache. A search requests a rebuild if the store
has fewer vectors than the recorded coverage. This can happen after an external
replacement or if a run stops before updating coverage for the replacement.

### Hybrid fusion

By default, `hybrid::search` uses reciprocal rank fusion on the top 50 chunks
(`candidates`) from each side. A chunk scores `Σ weight / (60 + rank)` across the lists
containing it. Ranks start at 1 and both weights default to 1. This favours chunks that
rank high on both lists regardless of the raw score scales.

`Fusion::Linear` (`--fusion linear --lexical-weight W`) adds `W` times the min-max
normalized BM25 score to `1 − W` times the normalized similarity. Document IDs break
ties. Path and language filters (`--path-prefix`, `--language`) apply to both sides. A
path prefix matches whole components of a file or directory path. For example,
`src/net` matches `src/net/retry.rs` and `src/net` but not `src/network.rs`.

| Item | What it does |
|---|---|
| `dense::Embedder` | The provider interface (`Send + Sync`), with `descriptor()`, `limits()`, `count_tokens(texts)`, `embed(texts, InputKind)` returning `Embedding { vectors, tokens }` (tokens billed, where 0 means "use the counted tokens"). |
| `dense::ModelDescriptor` | `provider`, `model`, `dimensions`, `input_types`, `revision` (optional), with `new`, `with_input_types`, `with_revision`, `key()` (16 hex digits naming the cache directory), `display()`. Part of the embedding cache key. |
| `dense::EmbedLimits::new(max_items, max_request_tokens, max_input_tokens)` | Batching limits. A text over `max_input_tokens` is not embedded (`EmbedStats::too_long`), and one over `max_request_tokens` alone goes in a request of its own. |
| `dense::HashEmbedder::new(dimensions)` | Offline, deterministic, non-semantic feature hashing of the lexical terms (provider `hash`, model `hash-v1`), for tests and examples. |
| `dense::render(chunk, chunk_text)`, `RENDER_VERSION` | Returns the text to embed. Version 1 starts with `path` and `\n`, adds the scope followed by `\n` if present, and ends with the trimmed source. |
| `dense::render_with(chunk, chunk_text, EmbedText)`, `EmbedText` | Selects which parts to embed. `Source` includes only the trimmed source. `PathSource` adds the path on the first line. `PathScopeSource` (default) gives the same result as `render`. `as_str` and `FromStr` use `source`, `path-source`, and `path-scope-source`. |
| `dense::embed_query(embedder, query)` | The query's vector and billed tokens, for `SearchRequest::query_vector`. |
| `dense::DenseConfig` | Every build with embeddings saves `STATE_DIR/dense.json`. Fields are `version` (1), `embedder` (`ModelDescriptor`), `render_version`, `quantization`, `vector_index` (`Flat` if absent), `max_tokens_per_run`, `embed_text` (`PathScopeSource` if absent). Methods include `new`, `with_*`, `load(state_dir)`, `read(path)`, `save(state_dir)`, `remove(state_dir)`. |
| `dense::DenseBuild` | Per-build or per-run settings (`new`, `from_config`, `with_*`). Supply an `embedder`. Defaults are `quantization: Int8`, `vector_index: Flat`, `max_tokens: None`, `embed_text: PathScopeSource`, `embed_later: false` (embed before returning), `stop: None`, and empty `borrow_caches`. The optional `progress` callback receives `EmbedProgress { texts, total, tokens, requests, embedded_docs, docs }` after each request. A `StopSignal` stops the run before its next request. A run with nothing left to send finishes normally. `index2::embed` uses the embedder, cap, `progress`, `stop`, and `borrow_caches`. Other settings come from the generation. |
| `dense::EmbedStats` | Returned by `index2::embed` and in `BuildStats::dense`. Identifies the `embedder`, `render_version`, and `embed_text`. Counts include `docs`, `embedded_docs`, `texts` (distinct), `cached`, `borrowed`, `new`, `requests`, `tokens` (billed), `not_embedded`, `not_embedded_tokens` (counted), `too_long`, and `cache_records`. It also reports `max_tokens`, `cap_reached`, `vectors_added`, `vectors_removed`, `store_created`, `superseded` (newer generation published), and `stopped`. With `embed_later`, the published generation already has vectors for `embedded_docs` chunks and needs to embed `texts - cached - borrowed` texts. |
| `dense::local::LocalEmbedder::load(model, dir)` | Requires `local-embed`. Checks the size and SHA-256 of `config.json`, `tokenizer.json`, and `model.safetensors` in `dir` and loads a `LocalModel` in int8. Choose another precision with `load_with_precision(model, dir, precision)`, a `Device` with `load_on(model, dir, precision, device)`, or a previously selected device with `load_placed(model, dir, precision, &placement)`. |
| `LocalEmbedder` settings | `with_threads(n)` defaults to `threads()`. `with_batch_tokens(n)` limits tokens per forward pass (8,192 on CPU and 4,096 including padding on GPU). Inspect settings with `model()`, `precision()`, `threads()`, `batch_tokens()`, `device()` (`CPU`, `CUDA: NAME`, or `wgpu: NAME (API, type)`), and `on_gpu()`. `batch_stats()` counts forward passes, sequences, tokens, and padded tokens since loading. |
| `LocalEmbedder` requests | Implements `Embedder`. CPU requests hold up to 256 texts and 8,192 tokens. GPU requests hold up to 1,024 texts and eight passes of tokens. A longer text runs alone. `LocalModel::limits()` returns limits without loading. |
| `LocalEmbedder` output | Embeds whole texts with query and document prefixes. Texts exceeding `max_tokens` run in windows of that size including special tokens and the query prefix. Window vectors are averaged by text token count and normalized. Outputs are unit vectors and `tokens` counts processed tokens. |
| `dense::local::Precision` | The model descriptor includes the arithmetic precision. CPUs support `Int8` (default) and `F32`. In int8 the linear layers after attention use 7-bit weights per output channel, 8-bit activations per token, and exact integer sums. GPUs support `F32`, `F16`, and `Bf16` (CUDA only). The latter two use 16-bit inputs for all matrix products. `as_str` and `FromStr` use `int8`, `f32`, `f16`, and `bf16`. Check support with `runs_on_cpu` and `runs_on_gpu`. |
| `dense::local::Device` | `Auto` (default) runs int8 on CPU and f16 or bf16 on GPU. For f32 it prefers CUDA, then a discrete wgpu GPU if supported by the build and machine, then CPU. `Gpu` prefers CUDA over any wgpu GPU. Other options are `Cpu`, `Cuda`, and `Wgpu`. `as_str` and `FromStr` use `auto`, `cpu`, `gpu`, `cuda`, and `wgpu`. `default_precision()` returns int8 for `Auto` and `Cpu`, f32 for GPU selections. |
| `dense::local::Placement` | `find(device, precision)` selects a device on this machine without loading the model. It fails if the requested device doesn't support the precision. Methods include `cpu()`, `on_gpu()`, `name()`, and `limits(model)` for request limits on that device. |
| `dense::local::LocalModel` | A pinned model with `name`, `repo`, `revision` (commit), `dimensions`, `max_tokens`, `query_prefix`, `document_prefix`, `licence`, `architecture` (`JinaBert`, `NomicBert`), `pooling` (`Mean`, `Cls`), and `files`. `descriptor(precision)` uses provider `local`, the repository as model, and the commit as revision. It appends `+int8`, `+f16`, or `+bf16` for those precisions and uses input types when the prefixes differ. `for_descriptor` returns the model and precision. See also `download_size`. `MODELS` lists `CODE_RANK_EMBED` (`DEFAULT_MODEL`) and `JINA_CODE_V2`. `find(name)` matches a name or repository. |
| `dense::StopSignal` | Share a signal across threads to stop a run before its next request. Use `new` or `linked` to check another stop source too. `stop(reason)` keeps the first reason and returns whether this call stopped the run. Inspect it with `is_stopped` and `reason`. |
| `dense::EmbedState` | `DenseIndexInfo::state` reports `Embedding`, `Complete`, or `CapReached`. `Complete` is the default, including for generations saved before embedding runs existed. |
| `vector::VectorStore` | Inspect the store with `dimensions`, `len`, and `is_empty`. `upsert(&[VectorRecord { id, vector, meta: VectorMeta { path, language } }])` inserts or replaces vectors as a single batch. Either all changes apply or none do. `delete(&[id])` removes vectors and `persist` saves changes atomically. `ids()` returns `VectorId` values (`u128`) in ascending order. `search(query, k, &Filter) -> Vec<VectorHit { id, score }>` ranks by descending cosine similarity and breaks ties by ascending ID. |
| `vector::CaprockStore` | `create(dir, &StoreConfig)` creates a store. `open_for(dir, &StoreConfig)` opens it for writing and fails if the model or settings differ. `open(dir)` gives read-only access to the last persisted state. Each directory allows one writer and any number of readers. Caprock limits searches to 1,000 hits. See also `matches(&StoreConfig)` and `compact()`. |
| `vector::StoreConfig` | Holds `model` (a `ModelDescriptor`), `text_format` (how the texts were rendered), `quantization`, and `index`. Configure it with `new`, `with_quantization`, and `with_index`. `dir_name()` returns `vectors-` followed by 16 hex digits from a digest of the model and settings. |
| `vector::Quantization` | `Int8` (default) keeps 1 byte per dimension in memory. Search rescores the best `max(4k, 40)` candidates in each segment using full-precision vectors. `F32` keeps exact values in memory. |
| `vector::VectorIndex` | `Flat` (default) scans every code. `Graph` uses approximate search on a Vamana graph for each segment with at least 20,000 vectors. |
| `vector::Filter` | Filters by `path_prefix` (a file or folder) and `language` (the chunk's `language`). Paths match on whole components, so `src/net` matches `src/net/retry.rs` but not `src/network.rs`. Methods include `with_path_prefix`, `with_language`, `matches`, and `is_empty`. |
| `hybrid::search(state_dir, &SearchRequest, Option<&dyn Embedder>)` | One generation, read consistently. Returns `SearchResults { hits, mode, query_tokens, dense }`, where `dense` holds the generation's coverage. A search that loses a race with a build's switch starts over on the new generation, embedding the query once. |
| `hybrid::SearchRequest::new(query)` | `mode` (`Lexical`), `limit` (10), `candidates` (50, hybrid), `fusion` (RRF), `filter` (none), `query_vector` (none), with `with_*`. |
| `hybrid::SearchHit` | The chunk (flattened in JSON), `header`, `score` (BM25, cosine, or fused), `lexical_rank`, `dense_rank` (1-based). |
| `hybrid::Fusion` | `Rrf { k: 60, lexical_weight: 1, dense_weight: 1 }` (the default) scores `Σ weight / (k + rank)`. `Linear { lexical_weight }` scores `w · minmax(lexical) + (1 − w) · minmax(dense)`. Ties by document id. |
| `hybrid::fuse(lexical, dense, &Fusion, limit)` | The fusion on its own, over `(id, score)` lists. |

Dense and hybrid modes need the generation to have embeddings and an embedder whose
descriptor equals the generation's (or a `query_vector`), and filters apply to both
sides. The dense side returns at most 1,000 candidates (Caprock's `MAX_K`), so
hybrid `candidates` above 1,000 are capped there.

### Embedding runs

A build publishes its lexical generation as soon as the tree is chunked. It records the
vector ID and text hash of each chunk. By default `index2::build` embeds after
publishing and waits for the run to finish. Set `DenseBuild::embed_later` to return
immediately and call `index2::embed` on any thread or in another process. The CLI's
`index2` starts a background process.

Each run works on the current generation:

1. Remove obsolete vectors for edited chunks and deleted files. Remove stores for other
   models or settings.
2. Restore missing vectors from the embedding cache and commit every 16,384 vectors.
3. Embed the remaining texts from the generation's `embed.spool` file. After each
   request, append the vectors to the cache, add them to the store, commit, and record
   coverage in `STATE_DIR/embed-progress.json`.

The run finishes when every eligible chunk has a vector. Texts over the model's input
limit stay unembedded. A run can also end at its token cap, on a stop signal, on error,
or when a newer generation is published.

* `DenseBuild::stop` accepts a `dense::StopSignal`. A stopped run sets
  `EmbedStats::stopped` and records the reason for `index2::status`.
* The run checks for errors and a newer generation after each request and while adding
  cached vectors. A newer generation sets `EmbedStats::superseded` even if the build
  removes the old generation before the run reads it.

After a new build, crash, stop, or error, the next run uses cached results so it only
pays for remaining texts. `STATE_DIR/.embed.lock` allows one run at a time. A new run
waits for the current run to finish. Publishing a newer generation ends the old run
after its current request. Builds use `.index.lock` and needn't wait for embedding
runs. The exception is a build without embeddings. It waits for the current run to stop
before removing the vector stores.

If embedding fails (for instance, during a provider outage), `index2::build` returns
the error. The published generation remains searchable with the available vectors.

A watcher-driven host should start a run after each rebuild and whenever a run returns
`superseded`. A generation published after the previous run's last check or return
won't mark that run as superseded. Both CLI watchers handle these cases with `--index`.

#### Searching during a run

Dense and hybrid search compute exact similarity scores for the vectors they return.
Hybrid search can also return lexical matches for chunks without vectors. Before the
first vectors are stored, `--mode dense` returns no hits and skips embedding the query.

`SearchResults::dense` (`DenseIndexInfo`) reports at least `embedded` of `docs` chunks
with vectors. Coverage is recorded after each commit. The `state` field indicates
progress:

* `Embedding` while the run adds vectors or after it stops early.
* `CapReached` after the run reaches its token cap.
* `Complete` when finished.

For dense or hybrid queries with partial coverage, `search2` prints the number of
chunks with vectors and the total number of chunks to stderr.

Each search maps vector IDs to keys in its own generation. An ID identifies a path and
embedded text, so dense results include an edited chunk only after its new text is
embedded.

`index2::status` reports the current generation, coverage, and whether embedding is
active. It also returns the latest `EmbedProgress` with texts embedded and remaining,
tokens billed, and request count.

## Vector store measurements

The measurements used `vector::CaprockStore` with mhr_vector d7eb201. Caprock was then
called mhr_vector. That revision used the same search kernels as Caprock 5ec18cc.
Searches ran on one thread with a warm page cache in a
VMware VM with 6 Intel i9-13980HX cores (AVX2) and 22 GB of RAM.

Each store started with vectors in memory. The build upserted batches of 1,024 vectors,
then called `compact` and `persist` as for a new store. Searches reopened the store
read-only and requested the top 10 without filters. Recall@10 uses an exact f64 cosine
ranking of all vectors as the reference.

Latencies are medians of three runs. Each Voyage set used 2,000, 1,000, and 1,000
queries. The synthetic set used 500, 300, and 300. Memory measures the increase in
resident memory after opening the store. Disk measures its directory size.

| Vectors (1,024 dimensions) | Store | Build | Disk | Memory | Open | Median | p99 | Recall@10 |
|---|---|---|---|---|---|---|---|---|
| 34,601 documentation chunks (voyage-4) | int8, flat (default) | 1.2 s | 172 MB | 38 MB | 0.02 s | 2.2 ms | 2.8 ms | 1.000 |
| | f32, flat | 0.8 s | 138 MB | 139 MB | 0.11 s | 4.8 ms | 5.5 ms | 1.000 |
| | int8, graph | 15 s | 180 MB | 46 MB | 0.04 s | 0.41 ms | 1.0 ms | 0.999 |
| 199,999 code chunks (voyage-code-4) | int8, flat (default) | 6.1 s | 987 MB | 207 MB | 0.13 s | 13.5 ms | 18.8 ms | 1.000 |
| | f32, flat | 4.5 s | 791 MB | 793 MB | 0.60 s | 28.2 ms | 30.9 ms | 1.000 |
| | int8, graph | 192 s | 1,035 MB | 256 MB | 0.24 s | 1.6 ms | 3.0 ms | 0.973 |
| 1,000,000 synthetic | int8, flat (default) | 130 s | 4,933 MB | 1,033 MB | 0.65 s | 67.0 ms | 87.0 ms | 1.000 |

Recall used 2,000 queries per Voyage set. Code queries were doc-comment sentences.
Documentation queries were Cloudflare evaluation questions and page headings. See the
[Caprock benchmarks](https://github.com/mesa-hills-research/caprock/blob/main/docs/benchmarks.md)
for `docs-voyage4-200k` and `code-voyagecode4-200k`. The synthetic set used 500 queries
and Caprock's clustered generator (1,000 clusters, spread 0.35, seed 1).

Builds write the whole store and are disk-bound, so other work on the machine affects
timings. Earlier int8 builds of the code set took 6 to 37 s. The synthetic build
includes vector generation.

The table shows how int8 rescoring depth affects recall@10 for the same 2,000 queries
per Voyage set. The default is `max(4k, 40)`, or 40 at k = 10.

| Candidates rescored per segment | 10 | 20 | 32 | 40 | 64 | 100 |
|---|---|---|---|---|---|---|
| Documentation chunks | 0.99665 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 |
| Code chunks | 0.9954 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 |

Opening the 199,999-vector store for a build update took 0.13 s including loading
codes. Upserting 1,000 vectors and deleting 1,000 took 6 ms. Persisting the changes
took 17 ms. A search runs on one thread. A one-off search like `search2` also incurs
the opening time.

## Watchers

| Item | What it does |
|---|---|
| `open_watch[_with](root, state_dir, options, [rules])` | Opens (or creates) a polling watcher's state and reconciles with the tree. Any platform. |
| `Watcher::next_change(timeout)` | The next pending delta, or `None` when the tree is quiet. |
| `Watcher::ack(sequence)` | Durable, cumulative acknowledgement. A future sequence is rejected. |
| `Watcher::snapshot()`, `flush()`, `report()`, `rules_changed()` | Get the current chunks, save state, get the current `Report`, or check whether the watcher applied new rules on open. |
| `watch2::Watcher2::open[_with](root, state_dir, options, [rules])` | The inotify watcher, on Linux. `next_change`, `next_change_to(timeout, writer)` (streams the delta's JSON line), `ack`, `report`, `rules_changed`, `file_count`, and `stats` (timings). |

`open_watch(ROOT, STATE, &options)` holds an OS advisory single-writer lock. State
contains the complete snapshot, exact per-chunk fingerprints, a monotone sequence, the
cumulative acknowledgement, and pending deltas. A transaction writes a temporary file
through a buffered writer, flushes, fsyncs, atomically renames, and fsyncs the
directory. Snapshot and outbox commit together **before** delivery. Pre-rename
failures do not advance in-memory state and can be retried. If the rename succeeds but
the directory sync fails, the on-disk outcome is uncertain, and all further operations on
that `Watcher` return an error. **Drop and reopen it** to recover the actual journal
before proceeding. A killed writer releases the OS lock automatically.

On open, the watcher reconciles changes made while it was offline. Polling hashes file
contents to detect edits even if size and mtime stay the same. It reuses cached chunks
and exact-byte fingerprints for unchanged files. After reopening, reuse requires
a matching source SHA-256, options, and [engine digest](#compatibility).

The watcher waits for the inventory to remain stable for 75 ms. This debounce spans
short `next_change` calls. Each open instance delivers a pending delta once.
Unacknowledged deltas replay in order after restart. `ack(sequence)` is durable and
cumulative and rejects future sequences. `next_change(timeout)` returns `None` when
quiet. `flush` persists the committed snapshot and journal.

On Linux, `watch2` (`Watcher2`) provides the same guarantees using three stores:

* A checkpoint (`watch2.snap`) contains the file table and undelivered deltas.
* An append-only store keeps chunks for each file version.
* Before delivering a delta, the watcher appends to the write-ahead journal
  (`watch2.wal`) and calls `fdatasync`.

`watch2` selects files using inotify events and metadata reconciliation (size, mtime,
ctime, inode, device, and the racy-git rule). Commit cost scales with the change rather
than the repository. After a failed pass, the next call reconciles the entire tree
including pending changes. If `next_change_to` fails to write a delta, it remains
undelivered. The next call writes it in full, possibly after a partial line in the
stream.

A change that keeps a chunk's ID but alters its bytes or any other field (range, lines,
scope, symbol path) emits `changed`, and a content-ID change emits remove plus add. Exact
fingerprints detect same-sized trailing-whitespace changes that trimmed IDs alone would
miss, including while the watcher was down. Applying deltas as sets transforms the prior
snapshot into the next complete snapshot.

The CLI flushes stdout before acknowledging a delivered line. SIGINT or SIGTERM stops a
watcher after its current batch, and a second signal ends it at once. It prints
`arko_index: stopped by a second signal` and exits with status 130 (a delta not yet
acknowledged replays on the next start). A broken output pipe leaves the delta
unacknowledged. Library callers should acknowledge only after their own durable
processing and deduplicate by sequence, because delivery is at-least-once across crashes.

## Command line

Run the `arko_index_cli` example with
`cargo run --release -p arko_index --example arko_index_cli -- COMMAND ...`.

| Command | What it does and prints |
|---|---|
| `chunk ROOT` (directory or file) | Every chunk of a directory (or of one file) as one JSON line, in path order, and a `FileMetadata` line before a Markdown file's chunks when it has front matter. |
| `outline ROOT` | The same partition as `path:start-end<TAB>kind<TAB>symbol_path` lines. A metadata region is `path:start-end<TAB>metadata<TAB>title`. |
| `index2 ROOT STATE_DIR` | Builds and publishes the disk-resident BM25 index. Prints `indexed N chunks, T terms, R runs` and the report summary to stderr. With embeddings (`--embed` or the saved `dense.json` unless `--embed-config` or `--no-embed` overrides it), also reports chunks with vectors and texts left to embed. It starts `embed STATE_DIR` in a detached copy of the executable and returns. Lexical search works immediately. [The background run](#the-background-run) logs to `STATE_DIR/embed.log` and stops when its owner exits. Use `--wait-embeddings` to embed in this process and wait for completion. It prints progress per request, the token summary, and the vector store update. |
| `embed STATE_DIR` | Waits for any active run and embeds missing texts in this process using the saved model. Prints progress per request and a summary. `--max-embed-tokens N\|none` overrides the saved cap for this run. SIGINT, SIGTERM, or the exit of the owner specified by `--owner-pid PID` or `ARKO_INDEX_OWNER_PID` stops the run after its current request. A second signal stops it immediately. |
| `status STATE_DIR` | Prints `index2::status` as one JSON line and a summary to stderr. Includes the current generation, chunks, embeddings, coverage, and `state`. `embedding` indicates an active run. Also reports the latest progress and any stop reason (`stopped`). |
| `search2 STATE_DIR QUERY...` | Prints up to `--limit` hits (default 10) as JSON lines. Each includes the chunk's fields plus `header`, `score`, `lexical_rank`, and `dense_rank`. `--text` prints `rank. header  [mode score; ranks]` per hit. Lexical search reads only the postings for the query terms. Dense and hybrid searches print the query token count to stderr if the index has any vectors. They also report coverage if any chunks lack vectors. See flags below. |
| `index ROOT STATE_DIR` | Writes the original index format. Each search loads the entire JSON file. Prints `indexed N chunks` and the report summary to stderr. |
| `search STATE_DIR QUERY...` | Joins the query words with spaces and returns up to ten chunks from `index` as JSON lines. Tokens, scores, and ranking match a lexical `search2` on an `index2` built without `--lexical-scope`. |
| `watch ROOT STATE_DIR` | Polls on any platform and hashes the whole tree on each poll. Streams deltas as JSON lines and acknowledges each delta after flushing it. SIGINT or SIGTERM stops the watcher after the current batch. A second signal stops it immediately (status 130). `--index INDEX_STATE_DIR` also keeps that index current (see below). |
| `watch2 ROOT STATE_DIR` | Inotify plus metadata reconciliation on Linux, otherwise as `watch`. stderr also gets a JSON line with the file count and timings at start, and one with the sequence and timings per delta. |
| `bench-scan ROOT` | On Unix, one JSON line of timings of the scan primitives a watcher pass needs. |
| `--help`, `-h` | Usage on stderr. |

`chunk`, `outline`, `index`, `index2`, `watch`, `watch2`, and `bench-scan` accept
`--respect-ignore`, `--exclude PATTERN`, `--include PATTERN`, and `--report FILE`. You
can repeat pattern flags. `bench-scan` ignores `--report FILE`. These commands also
take `--front-matter-description` (`Options::front_matter_description`). Use
`--opt=value` or separate arguments and `--` to end the options. Additional `index2`
and `search2` flags appear below.

Use `--index INDEX_STATE_DIR` with `watch` or `watch2` to keep an `index2` index
current. After deltas, the first quiet poll triggers a rebuild with the watcher's file
selection flags. Pass `--lexical-scope` if the index uses it. Set a model with
`index2 --embed` first to reuse it during rebuilds. A watcher thread embeds each new
generation after rebuilding and continues any superseded run.

Each rebuild prints
`arko_index: index rebuilt: N chunks; dense: E have vectors, T distinct texts to embed`
to stderr followed by progress per embedding request. A failed rebuild prints
`arko_index: index rebuild: <error>`. The watcher retries at the first quiet poll after
five seconds.

On startup with an existing index, the thread continues embedding and the watcher
rebuilds on the first quiet poll. This covers changes acknowledged before the previous
process could rebuild because those deltas won't replay. A signal or an error that ends
the watcher stops embedding after the current request.

### The background run

The `embed` process started by `index2` normally runs until the program that launched
`index2` exits. Use `--owner-pid PID` on `index2` or `ARKO_INDEX_OWNER_PID` to choose
the owner. `--owner-pid 0` removes ownership so the run can continue to completion.
`embed` and `index2 --wait-embeddings` have no default owner.

* Unix defaults to the session leader (usually the terminal shell or the harness that
  started the session). A short-lived `sh -c` wrapper can exit with `index2` without
  stopping the run. If the session leader is init or `index2` itself, the parent of
  `index2` becomes the owner.
* Windows defaults to the parent process.

The run checks its owner every second. Linux and macOS compare both PID and start time
to detect PID reuse. Other Unix systems check only the PID. Windows holds a handle to
the owner.

If the owner exits, the run stops after its current request just as on a signal. It
logs the reason to `embed.log` and `status` reports it. If the request is still running
after 30 s, the process exits without waiting for it. Earlier results stay in the cache
and store for the next run.

The process runs in its own session in the state directory (detached in a new process
group on Windows). It redirects stdin and stdout to `/dev/null` and stderr to
`embed.log`. Unix closes all other inherited descriptors on startup, so locks and pipes
passed to `index2` are released when it exits. Windows doesn't inherit standard
handles, so readers see the end of `index2` output. Other inheritable handles from the
caller stay open until the run ends.

`chunk`, `search`, `search2` without `--text`, `watch`, and `watch2` write only JSON
lines to stdout. Diagnostics and token counts go to stderr. Report lines start with
`arko_index: `. Errors print `arko_index: <message>` and exit with status 1.

After restarting, you can search a saved index without the source tree. An advisory
lock makes concurrent writers fail immediately while readers keep using the last
published snapshot. The state directory can't equal or contain the source root. It can
be inside the root because the walk skips it.

The worker count defaults to all CPUs available to the process. Override it with
`ARKO_INDEX_THREADS`. Chunk output is identical at any thread count. To reduce peak
memory, the CLI sets glibc's mmap threshold to 1 MB unless `MALLOC_MMAP_THRESHOLD_` is
set. The library doesn't change it.

| `index2` flag | Effect |
|---|---|
| `--embed MODEL` | Saves the model in `dense.json`. For Voyage, use a model name like `voyage-code-4` or `voyage:MODEL` and set `VOYAGE_API_KEY`. For a [local model](arko_index-local-embeddings.md), use `local`, `local:NAME`, `local:PRECISION`, or `local:NAME:PRECISION` with `--features local-embed`. CPU precision is `int8` by default or `f32`. Append `:DEVICE` (`auto`, `cpu`, `gpu`, `cuda`, or `wgpu`) for this command and its background process. GPU support requires `local-embed-cuda` or `local-embed-gpu`. GPUs default to `f32` and support `f16` or, on CUDA, `bf16`. Use `hash` for offline experiments. |
| `--dimensions N` | Vector dimensions (256, 512, 1024 by default, or 2048 for voyage-code-4, and only 768 for local models). |
| `--embed-text source\|path-source\|path-scope-source` | What each chunk's embedded text holds besides its source (default `path-scope-source`). Saved in `dense.json`. |
| `--embed-config FILE` | Take the settings from a file in the format of `dense.json`. `--dimensions` applies after it, checked against the file's model. With `--embed` it is an error (`--embed and --embed-config both choose the model: give one`). |
| `--quantize f32\|int8` | Keep vector codes in memory as `int8` (default) or `f32` (exact, 4 bytes per dimension). Saved in `dense.json`. |
| `--vector-index flat\|graph` | Choose how dense search finds candidates. `flat` (default) scans the codes. `graph` adds Vamana graphs for very large indexes. Saved in `dense.json`. |
| `--max-embed-tokens N\|none` | The token cap of each embedding run (default none). Saved in `dense.json`. |
| `--no-embed` | Build lexically and remove `dense.json` (the cache stays). |
| `--wait-embeddings` | Embed in this process after publishing, and return when the run ends (by default a background process embeds). |
| `--owner-pid PID` | The process the embedding belongs to, whose end stops the run. The background run defaults to `ARKO_INDEX_OWNER_PID`, else the session leader (Unix) or the parent (Windows). `0` means no owner. |
| `--lexical-scope` | Also index the words of each chunk's scope for lexical search (`BuildOptions::lexical_scope`, this build only). |

Without these flags, `index2` follows the saved `dense.json` if there is one. For
example, with the offline `hash` embedder on a 285-file tree, `index2` returns once
lexical search is ready:

```text
$ $CLI index2 --embed hash ./tree ./state
arko_index: embedding with hash/hash-v1 (256 dimensions), text path-scope-source
indexed 7412 chunks, 15730 terms, 6 runs
arko_index: 285 files indexed
arko_index: lexical search is ready; dense: 0 of 7412 chunks have vectors, 7412 of 7412 distinct texts to embed (0 in the cache)
arko_index: embedding in the background (process 2477566); `status ./state` shows the progress, ./state/embed.log the run's output
$ $CLI status ./state > /dev/null
arko_index: index2-1791518349020582000-2477525: 7412 chunks; dense (hash/hash-v1 (256 dimensions)): 0 of 7412 chunks have vectors (embedding continues in the background)
```

With a cap and `--wait-embeddings`, it prints a progress line per request and the run's
summary:

```text
$ $CLI index2 --embed hash --max-embed-tokens 300000 --wait-embeddings ./tree ./state
arko_index: embedding with hash/hash-v1 (256 dimensions), text path-scope-source, at most 300000 tokens per run
indexed 7412 chunks, 15730 terms, 6 runs
arko_index: 285 files indexed
arko_index: lexical search is ready; dense: 0 of 7412 chunks have vectors, 7412 of 7412 distinct texts to embed (0 in the cache)
arko_index: embedded 256/7412 texts, 44395 tokens, 1 requests; 256 of 7412 chunks have vectors
...
arko_index: embeddings: hash/hash-v1 (256 dimensions); 7412 chunks, 7412 distinct texts: 0 from the cache, 1756 embedded now in 7 requests, 299823 tokens
arko_index: stopped at the token cap (300000): 5656 texts (776862 counted tokens) not embedded; their chunks are found by lexical search only. Run `embed STATE_DIR` with a higher --max-embed-tokens (or none) to finish; embedded texts come from the cache
arko_index: 1756 of 7412 chunks have vectors; the cache holds 1756 vectors for this model
arko_index: vector store (new): 1756 vectors added, 0 removed
```

`embed --max-embed-tokens none ./state` then reported `1756 from the cache, 5656 embedded
now in 23 requests, 776862 tokens`.

| `search2` flag | Effect |
|---|---|
| `--mode lexical\|dense\|hybrid` | `hybrid` by default when the index has embeddings, else `lexical`. |
| `--limit N`, `--candidates N` | Results (10) and hybrid candidates per side (50). |
| `--fusion rrf\|linear`, `--rrf-k K`, `--lexical-weight W`, `--dense-weight W` | Fusion (RRF, k 60, weights 1, linear weight 0.5). |
| `--path-prefix P`, `--language L` | Filters. A path prefix is a folder or a file, matched by whole components. |
| `--text` | One line per hit, with the rank, header, mode, score, and ranks. |

```text
$ $CLI search2 --text --limit 2 ./index-state effective_max_input_tokens input limit
 1. arko_ai/src/client.rs:467-476 · impl LLMClient › fn max_input_tokens  [hybrid 0.0325; lexical #2, dense #1]
 2. arko_ai/src/input_limit.rs:10-27 · fn effective_max_input_tokens  [hybrid 0.0320; lexical #3, dense #2]
arko_index: query embedded with hash/hash-v1 (256 dimensions): 7 tokens
```

`dense_live_check` builds an index with Voyage embeddings for a small corpus and
evaluates all three modes. It prints ranks, scores, and token counts. Use `--dry-run` to
count tokens only. The example spends Voyage tokens unless you run a local model with
`--model local`. See the file header and
[retrieval evaluation](arko_index-evaluation.md#retrieval-evaluation).

`local_embed_bench` (feature `local-embed`) measures local model throughput on a tree
at selected thread counts. Add `--index STATE` to measure index size too.
`local_embed_device_bench` measures a device and precision on a fixed corpus of
rendered chunks (`--device`, `--precision`, `--batch-tokens`). It compares sample
vectors with a saved reference run.

## Environment variables

| Variable | Default | Effect |
|---|---|---|
| `ARKO_INDEX_THREADS` | Number of CPUs available to the process. `available_parallelism` honours affinity masks and cgroup quotas. | Worker count for chunking, `index2`, and parallel passes in `watch2` (`threads()`). |
| `ARKO_INDEX_WINDOW_MB` | 32 MB of source per thread | Limits how far workers may run ahead of the output in the ordered parallel map. |
| `ARKO_INDEX_INDEX_MEM_MB` | 256 | `index2`'s postings memory budget in the CLI before spilling to runs. |
| `ARKO_INDEX_STATS` | Unset | When set, `index2` prints per-phase timings to stderr. |
| `MALLOC_MMAP_THRESHOLD_` | Unset, and the CLI sets 1 MB | glibc's own variable. When it is set, the CLI leaves the threshold to glibc. |
| `HF_HOME` | `~/.cache/huggingface` | Examples only (through hf-hub). Local models are downloaded into `$HF_HOME/hub`. |
| `VOYAGE_API_KEY` | Unset | Examples only (through arko_ai's `EmbeddingClient::from_env`). The key for embedding with Voyage. The library reads no credentials. |
| `ARKO_INDEX_OWNER_PID` | Unset | The owner of an embedding run in the CLI when no `--owner-pid` is given (`0` for none). |
| `ARKO_INDEX_EMBED_DEVICE` | Unset (`auto`) | Selects the device for local models in the CLI (`auto`, `cpu`, `gpu`, `cuda`, or `wgpu`) unless `--embed` specifies one. |
| `CUDA_PATH` | Unset. Tries `/usr/local/cuda`, `/opt/cuda`, or `/usr` with `nvcc`. | With `local-embed-cuda`, the CUDA toolkit folder. Kernels compile against headers in its `include/` directory. |
| `ARKO_INDEX_HASH_DELAY_MS` | 0 | Examples only. The offline `hash` embedder waits this long per request, to try background embedding at the pace of a real model. |

## Parsing

arko_index uses [Mesquite](https://github.com/mesa-hills-research/mesquite) 0.26.0 and
its grammar crates from crates.io. Mesquite ports tree-sitter 0.25.10 and 58 grammars
to pure, safe Rust. Its libraries keep tree-sitter's names (`tree_sitter`,
`tree_sitter_rust`, ...). The library needs no C compiler.

Mesquite pins grammars because upgrades change chunk boundaries and IDs. The original
nine languages use the same versions as the C library did:

| Grammar | Version |
|---|---|
| tree-sitter-rust | 0.24.2 |
| tree-sitter-python | 0.25.0 |
| tree-sitter-typescript (TypeScript and TSX) | 0.23.2 |
| tree-sitter-javascript | 0.25.0 |
| tree-sitter-go | 0.25.0 |
| tree-sitter-java | 0.23.5 |
| tree-sitter-c | 0.24.2 |
| tree-sitter-cpp | 0.23.4 |

Mesquite fixes an infinite loop in the Kotlin scanner on an annotation at end of file
and an overflow in the Markdown scanner at 255 nested blocks. Unlike the C library,
`Parser::parse` returns no tree if a lexer or scanner advances 2^20 times at end of
input in a single token. See
[arko_index tests and evaluation](arko_index-evaluation.md#the-pure-rust-parser) for
the comparison with the C library.

Dense search stores vectors with
[Caprock](https://github.com/mesa-hills-research/caprock) 0.1.0 from crates.io. Caprock
also uses pure, safe Rust.

`local-embed` adds CPU embedding models in `dense::local` using gemm, rayon, tokenizers
(fancy-regex engine), and libm. `local-embed-gpu` and `local-embed-cuda` add GPU support
through burn 0.21. All three features are off by default and use pure Rust. The CUDA
backend loads the driver and NVRTC at startup and compiles kernels at run time, so
building needs no CUDA toolkit. See
[arko_index local embeddings](arko_index-local-embeddings.md).

The examples use arko_ai as a dev-dependency for Voyage. Its dependencies require a C
compiler, so building the tests and examples requires one too.

## Defaults

| Setting | Default |
|---|---|
| `Options::max_bytes` | 4,096 source bytes, and the rendered cap is 24,000 bytes |
| `Options::front_matter_description` | `false`, so a Markdown scope's root is the front matter's title alone (or the first level-1 heading) |
| `BuildOptions::lexical_scope` (CLI `index2 --lexical-scope`) | `false`, so lexical search indexes each chunk's path and source, not its scope |
| `FileRules::respect_ignore` | `false`, so ignore files aren't read and gitignored files are indexed |
| `FileRules::exclude`, `include` | Empty |
| Built-in exclusions | `.git` directories and files, `CACHEDIR.TAG` directories (not the root), state directories |
| Non-UTF-8, binary, unreadable files | Skipped and reported, and the run continues |
| Symbolic links | Not followed, and reported |
| Search results | At most ten (`SearchRequest::limit` 10) |
| Polling watcher debounce | 75 ms of stable inventory |
| Threads | All available CPUs (chunking, `index2`, `watch2`) |
| Embeddings (`BuildOptions::dense`) | `None`, so indexes are lexical, and dense is opt-in per index |
| When a build embeds (`DenseBuild::embed_later`) | `false`, so `build` publishes the generation, then runs the embedding before it returns. The CLI's `index2` returns once lexical search is ready and embeds in a background process (`--wait-embeddings` waits) |
| Owner of the CLI's background run (`--owner-pid`) | `ARKO_INDEX_OWNER_PID`, else the session leader (Unix) or the parent (Windows) of `index2`, whose end stops the run |
| Embedding model (CLI `--embed`) | None until chosen, then the saved `dense.json`. The CLI's Voyage models default to the model's dimensions (voyage-code-4: 1,024) with input types on |
| Token cap (`DenseBuild::max_tokens`, `DenseConfig::max_tokens_per_run`) | `None`, so there's no cap. A cap applies to each embedding run |
| Embedded text (`DenseBuild::embed_text`, `DenseConfig::embed_text`, CLI `--embed-text`) | `PathScopeSource`, the path, the scope, then the source |
| Vector codes (`Quantization`, CLI `--quantize`) | `Int8`, with each segment's best `max(4k, 40)` candidates rescored at full precision, and `F32` is exact |
| Vector search (`VectorIndex`, CLI `--vector-index`) | `Flat` scans every code, and `Graph` adds Vamana graphs |
| Search mode (`SearchRequest::mode`) | `Lexical`, and the CLI's `search2` uses hybrid when the index has embeddings |
| Hybrid candidates (`SearchRequest::candidates`) | 50 per side |
| Fusion (`Fusion::default`) | Reciprocal rank fusion, k = 60, both weights 1 (`Linear` has lexical weight 0.5 in the CLI) |
| Filters (`Filter::default`) | None |
| Render version (`RENDER_VERSION`) | 1: path, scope, trimmed source |
| Embedding cache compaction | When the model's cache holds more than twice the index's distinct texts plus 1,024 records |
| Local model (CLI `--embed local`) | `nomic-ai/CodeRankEmbed` at commit `3c4b608`, 768 dimensions, int8 |
| Local embedder (`LocalEmbedder`) | Int8 (`Precision::Int8`) on the CPU (`Device::Auto`), `threads()` workers, 8,192 tokens per forward pass, 256 texts per request, longer texts in windows of 8,192 tokens. On a GPU, `f32`, 4,096 padded tokens per forward pass, 1,024 texts, and eight passes per request |
| Voyage adapter (examples) | 1,000 texts and 320,000 tokens per request for voyage-code-4, and 4 retries of transient failures |

## On-disk state

A state directory holds the `.arko-index-state` marker (the walk excludes any
directory that holds it) and `report.json` (the last walk's report).

| Writer | Files |
|---|---|
| `search::index` | `index.json` (version 1), `.index.lock` |
| `index2::index`, `index2::build` | `CURRENT2` (current generation name), `.index.lock`, `.embed.lock`, and `index2-<stamp>-<pid>/`. The next rows list the files in each generation. Old generations are removed after switching or on a later build if removal fails. |
| Each generation | `meta.json` (version 2, `dense` indicates embeddings and defaults to `false`), `lens.dat`, `docs.off`, `docs.dat`, `terms.dat`, `terms.idx`, `post.dat`, `files.dat` (first document and path per file for filtering). |
| Generations with embeddings | `dense.json` (`DenseIndexInfo` version 2, vector store and coverage at publication). `vkeys.dat` lists documents by vector ID (big-endian 128-bit ID followed by a u32 document number). `vhash.dat` stores each document's 32-byte embedded text hash in document order. `embed.spool` contains texts missing from the cache until all have been embedded. |
| `index2::build` with embeddings, `index2::embed` | `vectors-<digest>/` holds Caprock's `CURRENT`, manifests, segments, tombstones, and `LOCK`. Generations share the store and embedding runs update it in place. `dense.json` (`DenseConfig` version 1) saves the model and settings for later CLI builds. The CLI background process writes `embed.log`. |
| Embedding cache | `embed-cache/<model key>/` holds `cache.json` (full descriptor and epoch), `keys.<epoch>` (32-byte text hashes), and `vectors.<epoch>` (vectors as returned). Each request appends vectors and calls `fsync`. |
| Embedding progress | `embed-progress.json` (version 1) identifies the latest run's generation, `state`, `EmbedProgress`, and stop reason. The run replaces this file after every store commit. |
| The examples' local models | Hugging Face cache, outside the state, in `$HF_HOME/hub/models--<org>--<name>/` with `snapshots/<commit>/` (the files) and `blobs/`. |
| `open_watch` | `watch.json` (version 1: snapshot, fingerprints, sequence, acknowledgement, pending deltas, rules, and the engine-qualified parse cache) |
| `Watcher2` | `watch2.snap` (version 3), `watch2.recs.N`, `watch2.wal` |

Writers take an advisory lock on the state (the marker, or `.index.lock`), so a second
writer fails fast with an error that downcasts to `arko_index::StateInUse`. Any other
lock failure, such as a file system without working locks, is reported as it is. An
embedding run takes `.embed.lock` and waits for one in progress.
Commits write a temporary file, fsync it, rename it, and fsync the directory (on Unix).

### Compatibility

arko_index doesn't guarantee on-disk compatibility between versions. An earlier index
or watcher state may be rejected or rebuilt. For example, `watch2` rejects version 2
snapshots and requests a rebuild.

A watcher reuses cached parses only if `max_bytes` and the engine digest match. The
digest includes the crate version, chunking sources, and locked Mesquite parser and
grammar versions. It also changes with `Options::front_matter_description`.
Reparsing doesn't cause spurious deltas. On the first upgrade to chunk format 2, chunks
that gain a `scope` appear as `changed`.

Older `index2` generations support lexical search. Filters require `files.dat`, so
rebuild if it's missing. Saved embedding files carry format versions. The index uses
`dense.json` version 1, the generation uses `dense.json` version 2, `cache.json` uses
version 1, and Caprock versions its own files. New fields have serde defaults.

* A generation from before embedding runs lacks `vhash.dat`. Searches still work and
  treat `state` as `Complete`. `index2::embed` requests a rebuild.
* If the generation's `dense.json` is version 1, use `--mode lexical`. Dense and hybrid
  search (the CLI default with embeddings) request a rebuild before embedding the
  query. Rebuilding reuses vectors from the embedding cache.
* If the vector store is damaged, incomplete, or in an unreadable format, a build
  replaces it from the embedding cache. This includes stores from versions that used
  mhr_vector before it became Caprock. Dense search requests a rebuild and the first
  build replaces the store.
* This crate can't read SQLite databases from the earlier arko_index that used a model
  for chunking.

## Platforms

Linux is the primary platform. All commands and tests run there, including the identity
checks and measurements reported here. macOS supports everything except `watch2`
(inotify). Windows lacks `bench-scan` and `watch2`. Watchers skip directory `fsync` on
Windows because directories can't be opened as files. CI runs the crate tests on macOS.
On Windows it compiles the crate and runs only the local model tests.

## Trade-offs

* `watch` reads the whole tree on every poll (cached parsing, not incremental
  filesystem I/O), and `watch2` is the incremental alternative on Linux.
* `search` loads the entire JSON index, and `search2` reads only the query terms'
  postings.
* Dense search is opt-in and uses tokens at build time and per query. By default a
  single thread scans every vector's int8 codes in memory (1 KB per chunk at 1,024
  dimensions).
  Search time grows with the index. For millions of chunks, consider
  `--vector-index graph`. A one-off search like `search2` must also load the codes. An
  embedding run needs about 300 bytes of memory per chunk for text hashes, vector
  keys, and the cache index in addition to the codes. It spools texts to disk.
* Until embedding finishes, only chunks with vectors participate in dense ranking.
  Hybrid search can still find other chunks lexically. Searches report coverage as of
  the last commit. When publishing, a build counts the vectors its generation already
  has. If it overlaps the previous generation's first embedding step, it may count a
  few vectors that step then removes. The new generation's run corrects the count.
* C/C++ recovery is heuristic, not a C preprocessor. Tiny merged definitions can lose
  retrieval concentration.
* The first `watch2` delta of a large tree is one JSON line holding every chunk.
