# arko_index languages

arko_index uses [Mesquite](arko_index-reference.md#parsing) to parse files and split
them into chunks along structural boundaries. The rules below cover language
detection, chunk boundaries, Markdown front matter, and tests for each language.

Of Mesquite's 58 grammars, 55 parse files. The other three have no file type of their
own:

- `markdown_inline` parses inline Markdown syntax. Chunk boundaries don't depend on
  it.
- `php_only` parses PHP without HTML. The `php` grammar handles `.php` files.
- `jsdoc` parses tags in JavaScript and TypeScript doc comments. Each comment attaches
  intact to the following definition.

## Which grammar parses a file

Extensions are matched in lowercase with two exceptions. Only lowercase `.tsx` selects
TSX and only lowercase `.h` selects the C++ grammar. `.TSX` selects TypeScript and
`.H` selects C. Well-known file names must match exactly, including case.

| Language (`language` field) | Extensions | File names |
|---|---|---|
| astro | `astro` | |
| bash | `sh`, `bash`, `zsh` | `.bashrc`, `.bash_profile`, `.bash_login`, `.bash_logout`, `.profile`, `.zshrc`, `.zshenv`, `.zprofile`, `PKGBUILD`, `APKBUILD` |
| c | `c`, `h` (`.h` parsed with the C++ grammar) | |
| c_sharp | `cs`, `csx` | |
| cmake | `cmake` | `CMakeLists.txt` |
| cpp | `cc`, `cpp`, `hpp`, `cxx`, `hh`, `hxx`, `ipp`, `tpp` | |
| css | `css` | |
| cuda | `cu`, `cuh` | |
| dart | `dart` | |
| diff | `diff`, `patch` | |
| dtd | `dtd` | |
| elixir | `ex`, `exs` | |
| elm | `elm` | |
| embedded_template | `erb`, `ejs` | |
| erlang | `erl`, `hrl`, `escript` | |
| fortran | `f90`, `f95`, `f03`, `f08` | |
| fsharp | `fs`, `fsx` | |
| glsl | `glsl`, `vert`, `frag`, `geom`, `comp`, `tesc`, `tese`, `vsh`, `fsh` | |
| go | `go` | |
| graphql | `graphql`, `graphqls`, `gql` | |
| haskell | `hs` | |
| hcl | `hcl`, `tf`, `tfvars` | |
| html | `html`, `htm` | |
| java | `java` | |
| javascript | `js`, `jsx`, `mjs`, `cjs` | |
| json | `json`, `jsonc`, `geojson`, `webmanifest` | |
| julia | `jl` | |
| kotlin | `kt`, `kts` | |
| lua | `lua` | |
| make | `mk`, `mak`, `make` | `Makefile`, `makefile`, `GNUmakefile` |
| markdown | `md`, `markdown`, `mdx` | |
| objc | `m` | |
| ocaml | `ml`, and `mli` (parsed with the OCaml interface grammar) | |
| odin | `odin` | |
| perl | `pm`, and `pl` and `t` when they look like Perl | |
| php | `php`, `phtml` | |
| powershell | `ps1`, `psm1`, `psd1` | |
| proto | `proto` | |
| python | `py`, `pyi`, `pyw` | |
| r | `r` | |
| ruby | `rb`, `rake`, `gemspec`, `ru` | `Gemfile`, `Rakefile`, `Podfile`, `Vagrantfile`, `Brewfile` |
| rust | `rs` | |
| scala | `scala`, `sc`, `sbt` | |
| solidity | `sol` | |
| sql | `sql` | |
| svelte | `svelte` | |
| swift | `swift` | |
| toml | `toml` | `Cargo.lock`, `Pipfile` |
| typescript | `ts`, `tsx` (TSX grammar for `.tsx`), `mts`, `cts` | |
| verilog | `v`, `vh`, `sv`, `svh` | |
| xml | `xml`, `svg`, `xsd`, `xsl`, `xslt`, `rng`, `plist`, `xaml`, `csproj`, `fsproj`, `vbproj`, `vcxproj`, `props`, `targets`, `nuspec`, `resx` | |
| yaml | `yaml`, `yml` | |
| zig | `zig`, `zon` | |

All other files use `text` and the bounded fallback.

### Ambiguous extensions

- `.h` keeps its original classification as C with the C++ grammar.
- `.m` is Objective-C (MATLAB also uses it).
- `.v` is Verilog (Coq also uses it).
- `.fs` is F# (some GLSL fragment shaders use it).
- `.mdx` is Markdown. Its JSX blocks parse as HTML blocks, and its leading
  `import`/`export` lines are file metadata (see [Markdown](#markdown-and-mdx)).
- `.erb` and `.ejs` are embedded templates. `.cu` and `.cuh` use CUDA, `.svelte` uses
  Svelte, and `.php` uses PHP with HTML.
- `.mli` reports `ocaml`, just as `.tsx` reports `typescript`.

`.pm` always selects Perl. Prolog also uses `.pl` and other test frameworks use `.t`,
so those two extensions default to text unless either Perl check passes:

- The file starts with a `perl` shebang.
- One of the first 50 lines within 4 KB starts with `use strict`, `use warnings`,
  `use v5`, `use 5.`, `use Test::`, `package Name;`, `package Name {`, `sub name`, or
  `my $`/`@`/`%`/`(`.

Search filters use only the path and count all `.pl` and `.t` files as Perl.

The original nine languages still take precedence for their existing extensions. Their
grammars now also handle `mjs`, `cjs`, `mts`, `cts`, `pyi`, `pyw`, `cxx`, `hh`, `hxx`,
`ipp`, and `tpp`. These extensions previously selected text.

## How the rules work

One engine chunks every language (`arko_index/src/syntax.rs`). Each grammar has a table
of rules (`arko_index/src/rules/tables.rs`) that names node kinds:

| Field | What it does |
|---|---|
| definitions | Preferred chunk boundaries. A definition that fits stays intact and contributes its name to the symbol path. It shares a chunk only with its function family, merged clauses, or a run of at least eight tiny definitions. Each tiny definition must have the same kind and occupy at most 256 bytes. Groups can occupy up to 768 bytes. |
| bindings | Treat the node as a definition if the node at the specified path matches a callable kind. Examples include `const f = () => {}`, R's `f <- function(x)`, Zig's `const Point = struct {}`, and SQL `CREATE TABLE` statements. |
| keyed | Classify the node as a definition, container, or attachment if the text at a path matches a listed value. Elixir uses this rule for `call` nodes targeting `def` or `defmodule` and for `@doc` attributes. |
| containers | Kinds that always expose their members, even when small (modules, class bodies). |
| compact | Containers kept whole below 700 bytes (a small class). |
| attach | Kinds that join the next unit (comments, doc comments, attributes, decorators, signatures, Markdown headings). Every kind whose name contains `comment` attaches. |
| attach back | Kinds that join the unit before them (`end module`, `endfunction()`, closing tags). |
| bodies | Where a kind's members are (a field or a child kind). The default is the `body` field. |
| names, labels | The symbol name and the scope label (`fn f`, `class C`, `@media (min-width: 800px)`, `<section id="x">`). A label is a keyword and the name, a prefix joined to the name (`directive @auth`), the name alone, the text up to the body, the first line, or the text at a path. |
| families | Callables that can pair as a `function_family`. |
| atomic | Kinds kept whole when they fit, even if they contain definitions (HTML `<script>` and `<style>`). |
| split small | Split a node into definitions even if it fits. Enabled for most code, HCL, Protocol Buffers, GraphQL, and diffs. Prose, markup, other data formats, CSS, SQL, Make, and CMake split only nodes over the size limit. |
| merge clauses | Merge adjacent definitions while they fit if they have the same kind, name, and scope. Examples include Haskell equations and Elixir and Erlang function clauses. |

Eight tables start with the kinds marked `@definition.*` in `tags.scm` and omit some
of those kinds (see `rules/tags.rs`). They cover C#, Dart, Elm, PHP, Ruby, Scala,
Solidity, and Swift.

All tables except the classic table apply three more rules:

- Whitespace attaches to the following unit.
- If a definition splits, a header of at most 256 bytes before its first member joins
  that member.
- Only intact units can share a chunk. For example, the end of a large JSON value
  never shares a chunk with the next key.

`rules::tests::every_kind_exists_in_its_grammar` checks each table's kinds and fields
against its grammar except for the shared lists in the classic tables. A typo or a
renamed kind in a grammar update fails the test instead of silently matching nothing.

### The original nine languages

Rust, Python, TypeScript, TSX, JavaScript, Go, Java, C, and C++ share the `CLASSIC`
table. They retain the original lists of node kinds and scope labels
(`syntax::classic_label`). CUDA and GLSL extend C and C++ and use the same table and
labels.

The original nine languages produce the same output as before the other grammars were
added. `original_languages_match_the_golden_output` compares it with a golden file
from that version. [`language_check.py --baseline`](#checking-whole-corpora) compares
whole corpora.

A scope lists the definitions enclosing the chunk, including its own definition. Each
language uses the following labels:

- Rust labels `mod`, `impl Trait for Type`, `trait`, `struct`, `enum`, `fn`, `macro_rules!`
- Python labels `class`, `def`, `async def`, through decorators
- TypeScript and JavaScript label `namespace`, `module`, `class`, `interface`, `enum`, `type`,
  `function` (also an arrow function bound to a name), `method`, through `export`
- Go labels `func`, `func (r *T) Name`, `type`
- Java labels `class`, `interface`, `enum`, `record`, `method`, `constructor`
- C and C++ label `namespace`, `class`, `struct`, `enum`, `function`, through templates

## Code

In the table, `tags.scm` indicates a curated subset of the grammar's tags. Other rules
are hand-written.

| Language | Definitions (preferred boundaries) | Scope labels | Rule source |
|---|---|---|---|
| Bash | functions | `function f` | hand-written |
| C# | namespaces, classes, structs, records, interfaces, enums, methods, constructors, destructors, properties, indexers, events, delegates, operators, local functions | `namespace N › class C › method M` | tags.scm |
| CUDA, GLSL | as C and C++ | as C and C++ | classic |
| Dart | classes, mixins, enums, extensions, class members, functions, getters and setters, typedefs | `class Point › distanceTo` | tags.scm |
| Elixir | `defmodule`, `defprotocol`, `defimpl`, `describe` (containers), `def`, `defp`, `defmacro`, `defmacrop`, `defguard`, `defguardp`, `defdelegate`, `defn`, `defnp`, `test`. `@doc` and other attributes attach to what follows, and clauses of one function merge | `defmodule Shop.Cart › def add` | hand-written |
| Elm | values, types, type aliases, ports. Type annotations attach to their value | `update`, `type Msg` | tags.scm |
| Erlang | functions, records, types, macros. `-spec` and `-doc` attach, and clauses merge | `handle_call`, `record state` | hand-written |
| F# | modules, types, `let` bindings, members, exceptions | `namespace Shop › module Orders › let add` | hand-written |
| Fortran | modules, submodules, programs, functions, subroutines, derived types, interfaces | `module vectors › subroutine normalize` | hand-written |
| Haskell | functions, binds, data types, data families, newtypes, type synonyms and families, classes, instances, foreign imports, pattern synonyms. Signatures and Haddock comments attach, and equations of one function merge | `instance Pretty Instr › pretty` | hand-written |
| Julia | functions (also `f(x) = ...`), macros, structs, abstract and primitive types, modules. Docstrings attach | `module Geometry › function area` | hand-written |
| Kotlin | classes, objects, companion objects, functions, constructors, type aliases | `interface Pricing › fun priceOf` | hand-written |
| Lua | functions, and functions bound to names or table fields | `function Emitter:on` | hand-written |
| Objective-C | `@interface`, `@implementation`, `@protocol`, methods, C functions, structs, enums | `@implementation Rectangle › - (double)area` | hand-written |
| OCaml | `let`, `type`, `module`, `module type`, `class`, `class type`, `exception`, `external`, `val` | `module Queue › let dequeue` | hand-written |
| Odin | procedures, structs, unions, enums, bit fields | `proc area` | hand-written |
| Perl | subroutines. POD attaches | `sub new` | hand-written |
| PHP | namespaces, classes, interfaces, traits, enums, functions, methods | `class OrderTotals › method total` | tags.scm |
| PowerShell | functions, classes, methods, enums | `class Deployment › method Run` | hand-written |
| R | functions bound with `<-` or `=` | `function cv` | hand-written |
| Ruby | modules, classes, singleton classes, methods | `module Shop › class Cart › def add` | tags.scm |
| Scala | classes, objects, traits, enums, `def`, `given`, `type`, extensions | `class OrderTotals › def total` | tags.scm |
| Solidity | contracts, interfaces, libraries, functions, fallback and receive functions, modifiers, constructors, structs, enums | `contract Vault › function deposit` | tags.scm |
| Swift | classes, structs, enums, extensions, protocols, functions, initializers, deinitializers, subscripts, type aliases | `final class OrderTotals › func total` | tags.scm |
| Verilog | modules, interfaces, packages, classes, functions, tasks | `module counter` | hand-written |
| Zig | functions, tests, and `const` bindings of structs, unions, enums, and opaques | `const Point › fn distance` | hand-written |

## Prose and markup

### Markdown and MDX

Each section is a definition. It starts with an ATX heading and includes the content
that follows. Heading levels determine nesting. A section that fits stays in one
chunk. For larger sections, the chunker groups the heading with the following content
and recursively splits subsections. It packs paragraphs, lists, tables, and code blocks
between headings together and keeps fenced blocks intact when they fit.

In MDX, JSX blocks parse as HTML blocks. After the initial metadata region, `import`
and `export` lines count as ordinary content.

Each chunk's scope starts with the document title. The chunker uses `title` from the
front matter or the first level-1 heading (`# H1` or a `===` underline) if `title` is
absent. To compare retrieval with and without the description, enable
`Options::front_matter_description` (`--front-matter-description`, off by default).
The scope then starts with `title — description`.

The title is followed by the ATX and setext headings in effect at the start of the
chunk. For example, `SQLite storage › ## Storage API › ### Transactions`. A chunk
starting before the first heading uses that heading's chain if the chunk contains it.
The chain omits the heading used for the title and any level-1 heading that repeats
it. Headings inside fences or front matter don't count.

Only displayed results include line ranges (`Chunk::header`). Moving a chunk to
different lines leaves its embedded text and cached embedding unchanged.

#### The metadata region

Markdown front matter is file metadata. In `.md`, `.markdown`, and `.mdx` files the
metadata region can start with a YAML (`---` … `---` or `...`) or TOML (`+++` … `+++`)
block. In MDX the region also includes `import` and `export` paragraphs at the top or
immediately after that block. A leading byte order mark belongs to the region.
Bookkeeping fields like sidebar order, IDs, and content types appear in neither chunks
nor scopes.

Each byte belongs to exactly one chunk or to the metadata region starting at byte 0. A
`FileMetadata` record describes the region:

```json
{"file":"docs/storage.md","metadata_range":{"start_byte":0,"end_byte":112,"start_line":1,"end_line":6},"front_matter":"---\ntitle: SQLite storage\n...\n---\n","title":"SQLite storage","description":"How chunks are stored."}
```

`front_matter` contains the raw block including delimiters. It's empty if the region
contains only MDX lines. `title` and `description` appear only when present in the
front matter.

`chunk_str_with_metadata` and `chunk_file_with_metadata` return this record.
`chunk_dir_map` passes it to `map`. In chunk format 3, `chunk` writes the record on a
line before the file's chunks. Look for the `file` key to identify it. `outline`
prints the path, line range, `metadata`, and title on one line. Watcher deltas and
indexes store chunks only.

### HTML, XML, Svelte, Astro, and embedded templates

An element that fits stays intact. Larger elements split into child elements and text.
The chunker groups these together and keeps closing tags with the preceding content.
Scopes list the enclosing start tags, for example
`<html lang="en"> › <body> › <section id="summary">`. XML comments attach to the next
element.

In HTML, Svelte, and Astro, `<script>` and `<style>` blocks stay intact when they fit.
Astro treats a `---` frontmatter script like a `<script>` block. If it splits, each
part has the scope `---`. An embedded template (ERB or EJS) occupies one chunk when it
fits. Larger files split between text and directives.

### CSS

CSS definitions include rule sets and at-rules (`@media`, `@supports`, `@keyframes`,
`@font-face`). The selector or at-rule line supplies the label, as in
`@media (min-width: 800px) › .grid`. A small stylesheet occupies one chunk.

## Data and configuration

A JSON, YAML, or TOML file that fits is one chunk. A larger one splits along its
structure, and the scope is the key path:

- JSON splits into pairs, recursing into oversized values (`devDependencies › vitest`).
- YAML splits into documents, then mapping pairs (`jobs › lint`).
- In TOML, tables and arrays of tables are definitions (`workers.limits`), and the
  top-level keys before them pack together.
- In HCL, blocks are definitions labelled by their header
  (`resource "aws_lb" "web"`), and a file splits into them like code.
- Protocol Buffers split into messages, enums, services, RPCs, and `extend` blocks
  (`service Orders › rpc Get`).
- GraphQL files split at definitions like code. Definitions include `schema`, types
  (`type`, `interface`, `enum`, `input`, `union`, `scalar`), their `extend` forms,
  directives, fragments, and named operations. Example labels include `type Order`,
  `directive @auth`, and `query GetOrder`. The `{ ... }` query shorthand stays with
  surrounding content.

## Scripts and builds

- SQL splits into statements. `CREATE TABLE`, `VIEW`, `MATERIALIZED VIEW`, `FUNCTION`, `TYPE`,
  `TRIGGER`, `SCHEMA`, `SEQUENCE`, and `DATABASE` statements are definitions labelled by
  their first line, and the others pack together. Block comments attach.
- Make splits into rules (labelled by their targets) and `define` blocks. Variables and
  conditionals pack.
- CMake splits into `function()` and `macro()` definitions, and command blocks (`if`,
  `foreach`, `while`, `block`) with their `elseif`, `else`, and `end…` commands kept
  together.
- In Bash and PowerShell, functions (and PowerShell classes) are definitions, and the
  top-level commands between them pack into groups.

## Diffs

The chunker splits diffs into file sections starting at each `diff` line. That line
labels the section (`diff --git a/src/orders.rs b/src/orders.rs`). A section over the
limit splits into hunks labelled by their `@@` lines
(`diff --git a/src/orders.rs b/src/orders.rs › @@ -18,9 +19,14 @@ impl Orders`). The
section header joins the first hunk. Larger hunks split between lines if they exceed
the limit.

A unified diff without `diff` lines (plain `diff -u` output) has no file sections in
the grammar. The chunker groups its lines up to the size limit.

## Fields for the next chunker steps

The following fields reserve space for token limits, breadcrumbs within split
definitions, grouping small members, and splitting at seams. They don't affect current
output.

| Field | What it holds | Filled for |
|---|---|---|
| `content` | Classifies files for size limits by content type. The types are `Code`, `Prose` (Markdown, HTML, and embedded templates), and `Data` (JSON, YAML, TOML, XML, DTD, and HCL). | every grammar |
| `breadcrumbs` | Kinds that extend the scope inside split definitions (match arms, conditionals, loops, closures, inner functions). Each lists the field where its label ends. For example, a Rust `match_arm` up to `value` gives `ToolCall { .. } =>`. | the classic nine, CUDA, GLSL, Objective-C, Bash, C#, Kotlin, Swift, Scala, Ruby, PHP, Dart, Lua, Zig, Solidity, PowerShell, Julia, Perl, Elixir, Erlang, OCaml, R |
| `members`, `fields`, `group_in` | Small members to group, field and property declarations to keep with them, and containers that allow grouping. | `members` covers the same languages except Elixir. Most also have `fields` and `group_in`. `fields` is empty for Bash, Dart, Julia, OCaml, Perl, and R. `group_in` is empty for Erlang, Perl, R, and Zig. In Markdown it includes sections as a container. |
| `seams` | Preferred split points inside a large definition (statements, match arms, Markdown blocks). | the same, plus Markdown |

## Checking

`arko_index/tests/languages.rs` uses samples for every grammar
(`arko_index/tests/data/languages/`) and samples of the original nine languages. At
ten size limits from 4 to 100,000 bytes, it checks exact coverage after the metadata
region, chunk sizes, UTF-8 boundaries, line numbers, and one language per file. It
recomputes IDs from the path and trimmed content.

The tests also check:

- Deterministic output and stable IDs after edits in other chunks.
- Nine adversarial inputs for every grammar. Each must finish in under a minute.
  Inputs include a 70,000-byte line, deep bracket nesting, 1,000 unclosed tags, and
  runs of quotes and backticks.
- Every prefix ending at a character boundary in the first 300 bytes of each sample
  and an annotated Kotlin sample (17,491 files in one walk). All invariants must hold
  without parser warnings. A gap of 30 seconds without a file finishing fails the
  test.
- The same invariants on randomly mutated samples for every grammar. Mutations include
  deletions, duplications, inserted syntax, swapped lines, and truncation.
- Expected scopes for each sample and the structure of prose, markup, and data at small
  limits.
- Markdown metadata, title at the root of the scope, and the description option.
- Output for the original languages against a golden file.

`arko_index/tools/gen_language_rules.py GRAMMAR_META` regenerates `rules/tags.rs` from
the grammars' `tags.scm` and `node-types.json` (one folder per grammar key, with
`node-types.json` and `queries/`).

### Checking whole corpora

`arko_index/scripts/language_check.py` chunks whole corpora with the release CLI. It
checks coverage after the metadata region, size limits, UTF-8 boundaries, line
numbers, IDs, and token estimates independently of the crate. The report lists files,
chunks, sizes, the share of chunks with a scope, unparsed files, files with metadata,
and failures by language.

Use `--twice` to check determinism. With `--baseline`, the script also runs a build
from before the new languages were added. Output must match for every file the older
build parsed as one of the original nine languages.

```sh
cargo build --release -p arko_index --example arko_index_cli
python3 arko_index/scripts/language_check.py \
  --cli target/release/examples/arko_index_cli \
  --baseline /path/to/baseline/arko_index_cli \
  --twice --json report.json \
  ~/corpora/linux ~/corpora/django '~/src/repo:--exclude=runs/'
```

To set walk flags for a corpus, append a colon and a comma-separated list of flags.
