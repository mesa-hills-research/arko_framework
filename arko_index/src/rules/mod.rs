//! Chunking rules for each grammar. The engine in `syntax.rs` prefers
//! definition nodes as chunk boundaries and names them in symbol paths and
//! scopes. The rules identify those nodes and the containers that expose
//! their members. They also specify what attaches to the next node, where to
//! find names and bodies, and how to label scopes. See
//! `docs/arko_index-languages.md` for each language.
//!
//! The output for the first nine languages is frozen. Rust, Python,
//! TypeScript, TSX, JavaScript, Go, Java, C, and C++ share the original lists
//! of node kinds in [`CLASSIC`] and keep their original scope labels. For
//! other grammars, `tools/gen_language_rules.py` generates `tags.rs` from
//! definitions in `tags.scm`. The rules are then refined by hand.
mod tables;
// Some grammars' tags.scm lists are reference only, and their tables name the
// definitions directly (see docs/arko_index-languages.md).
#[allow(dead_code)]
mod tags;

use std::sync::OnceLock;
use tree_sitter::{Language, Node};

pub(crate) use tables::table;

/// How a scope label is made from a node.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Label {
    /// `keyword name` (`fn f`, `class C`). Nothing when the node has no name.
    Keyword(&'static str),
    /// The prefix and the name with nothing between (`directive @auth`), or the prefix
    /// alone when the node has no name (GraphQL's `schema`).
    Prefix(&'static str),
    /// The name alone (a JSON key, a Make target).
    Name,
    /// The node's text up to the body or the whole text if there is no body.
    /// Whitespace collapses and any trailing `{`, `:`, `=`, or `do` is
    /// removed. Examples include `@media (min-width: 800px)` and
    /// `resource "a" "b"`.
    Header,
    /// The text at a path (see [`resolve`]), as [`Label::Header`] cleans it
    /// (`<section id="x">`).
    Path(&'static str),
    /// The node's first line, as [`Label::Header`] cleans it (`CREATE TABLE orders`).
    Line,
}

/// What a keyed kind is when its key matches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Role {
    /// A definition, a preferred boundary, named, kept whole when it fits.
    Definition,
    /// A definition whose body always exposes its members (a module).
    Container,
    /// Attached to the next unit, like a comment (`@doc` in Elixir).
    Attach,
}

/// A kind whose role depends on the text at a path. Elixir's `call` is a definition
/// when its target is `def` or `defmodule`, HTML's `element` when its tag is `section`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Keyed {
    pub(crate) kind: &'static str,
    /// The path of the key (see [`resolve`]).
    pub(crate) key: &'static str,
    pub(crate) values: &'static [&'static str],
    pub(crate) role: Role,
    /// When set, the label is `key name` (`def add`, `defmodule Shop.Cart`).
    pub(crate) key_label: bool,
}

/// What a grammar's files hold, for a size bound per kind of content.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Content {
    Code,
    Prose,
    Data,
}

/// One grammar's rules. Kinds are node kind names (named or not, as the engine matched
/// strings before). Every list is checked against the grammar by the tests.
///
/// The fields after `classic` are for the next chunker steps (token bounds per kind of
/// content, breadcrumbs inside split definitions, grouping small members, splitting at
/// seams). The engine does not read them yet.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Table {
    /// The grammar key (`languages::grammar`).
    #[allow(dead_code)]
    pub(crate) key: &'static str,
    /// tags.scm definitions `(kind, category)`. The category is the default label
    /// keyword.
    pub(crate) tags: &'static [(&'static str, &'static str)],
    /// tags.scm kinds that are not definitions here.
    pub(crate) skip_tags: &'static [&'static str],
    /// More definition kinds.
    pub(crate) definitions: &'static [&'static str],
    /// Kinds that always expose their members (a module, a class body).
    pub(crate) containers: &'static [&'static str],
    /// Kinds that attach forward, besides every kind whose name contains `comment`.
    pub(crate) attach: &'static [&'static str],
    /// Kinds that stay with the unit before them (closing tags, `end module`).
    pub(crate) attach_back: &'static [&'static str],
    /// Wrappers whose inner (last) definition is what they define (`decorated_definition`).
    pub(crate) wrappers: &'static [&'static str],
    /// `(kind, path)` pairs where the kind is a definition when the node at the path is one of
    /// `callables` (`const f = () => {}`).
    pub(crate) bindings: &'static [(&'static str, &'static str)],
    pub(crate) callables: &'static [&'static str],
    pub(crate) keyed: &'static [Keyed],
    /// `(kind, path)` pairs say where a kind's members are. Every other kind uses its `body` field.
    pub(crate) bodies: &'static [(&'static str, &'static str)],
    /// Fields tried first for every kind's name.
    pub(crate) name_fields: &'static [&'static str],
    /// `(kind, path)` pairs give the name of a kind, when no name field has one.
    pub(crate) names: &'static [(&'static str, &'static str)],
    /// Kinds named by C's declarator chain (`int *f(void)` names `f`).
    pub(crate) declarators: &'static [&'static str],
    /// Scope labels. A definition without one is labelled by its tags.scm category.
    pub(crate) labels: &'static [(&'static str, Label)],
    /// Callable kinds that can pair as a function family.
    pub(crate) families: &'static [&'static str],
    /// Containers kept whole while smaller than 700 bytes (a small class).
    pub(crate) compact: &'static [&'static str],
    /// Kinds kept whole when they fit, even if they contain definitions.
    pub(crate) atomic: &'static [&'static str],
    /// Split a node that fits when it contains definitions (code), or keep it whole and
    /// split only what exceeds the bound (prose, markup, data).
    pub(crate) split_small: bool,
    /// Whitespace-only units attach forward (Markdown's blank sections).
    pub(crate) attach_blank: bool,
    /// Adjacent definitions with the same name and kind merge while they fit (Haskell
    /// and Elixir write one function as several clauses).
    pub(crate) merge_clauses: bool,
    /// A short first part of a split definition (its header, `module Orders =`) joins
    /// the definition after it instead of staying a chunk of its own.
    pub(crate) join_header: bool,
    /// Packing joins only units of the node being split that stayed whole, because the pieces
    /// of a split unit were packed when it was split, and never join another unit (the
    /// end of a large JSON value stays apart from the next key).
    pub(crate) pack_whole_units: bool,
    /// The packing bound inside containers.
    pub(crate) container_pack: usize,
    /// The original rules (`CLASSIC`), whose scope labels come from `syntax::classic_label`.
    pub(crate) classic: bool,
    /// Code, prose, or data, which decides which size bound applies.
    #[allow(dead_code)]
    pub(crate) content: Content,
    /// `(kind, path)` pairs for kinds that continue the scope chain inside a split definition
    /// (match arms, conditionals, loops, closures, inner functions). The label is the
    /// node's text up to the node at the path, as `Label::Header` cleans it
    /// (`if let Some(guard) = overflow_guard`, `ToolCall { .. } =>`). An empty path
    /// takes the first line.
    #[allow(dead_code)]
    pub(crate) breadcrumbs: &'static [(&'static str, &'static str)],
    /// Members that can group when small and adjacent (methods, functions).
    #[allow(dead_code)]
    pub(crate) members: &'static [&'static str],
    /// Field and property declarations, which stay with the members next to them.
    #[allow(dead_code)]
    pub(crate) fields: &'static [&'static str],
    /// Containers inside which small members group (impl, class, module bodies).
    #[allow(dead_code)]
    pub(crate) group_in: &'static [&'static str],
    /// Preferred split points inside a large definition (statements, match arms).
    #[allow(dead_code)]
    pub(crate) seams: &'static [&'static str],
}

impl Table {
    pub(crate) const DEFAULT: Table = Table {
        key: "",
        tags: &[],
        skip_tags: &[],
        definitions: &[],
        containers: &[],
        attach: &[],
        attach_back: &[],
        wrappers: &[],
        bindings: &[],
        callables: &[],
        keyed: &[],
        bodies: &[],
        name_fields: &["name"],
        names: &[],
        declarators: &[],
        labels: &[],
        families: &[],
        compact: &[],
        atomic: &[],
        split_small: true,
        attach_blank: true,
        merge_clauses: false,
        join_header: true,
        pack_whole_units: true,
        container_pack: 1000,
        classic: false,
        content: Content::Code,
        breadcrumbs: &[],
        members: &[],
        fields: &[],
        group_in: &[],
        seams: &[],
    };
}

// Kind flags, per node kind id.
const DEFINITION: u16 = 1;
const CONTAINER: u16 = 1 << 1;
const ATTACH: u16 = 1 << 2;
const WRAPPER: u16 = 1 << 3;
const FAMILY: u16 = 1 << 4;
const COMPACT: u16 = 1 << 5;
const ATOMIC: u16 = 1 << 6;
const CALLABLE: u16 = 1 << 7;
const BINDING: u16 = 1 << 8;
const KEYED: u16 = 1 << 9;
const ATTACH_BACK: u16 = 1 << 10;

/// A table with its kinds resolved against the grammar, with flags by node kind id.
pub(crate) struct Rules {
    pub(crate) table: &'static Table,
    flags: Vec<u16>,
}

impl Rules {
    fn new(table: &'static Table, language: &Language) -> Self {
        let count = language.node_kind_count();
        let mut flags = vec![0u16; count];
        for (id, slot) in flags.iter_mut().enumerate() {
            let Some(kind) = language.node_kind_for_id(id as u16) else {
                continue;
            };
            *slot = table.flags_of(kind);
        }
        Self { table, flags }
    }

    fn flags(&self, n: Node) -> u16 {
        self.flags.get(n.kind_id() as usize).copied().unwrap_or(0)
    }

    /// A definition is a listed or tags.scm kind, a binding of a callable, or a keyed kind
    /// whose key makes it one.
    pub(crate) fn definition(&self, n: Node, text: &str) -> bool {
        let f = self.flags(n);
        f & DEFINITION != 0
            || (f & BINDING != 0 && self.binds_callable(n))
            || (f & KEYED != 0
                && self
                    .keyed(n, text)
                    .is_some_and(|k| matches!(k.role, Role::Definition | Role::Container)))
    }

    pub(crate) fn container(&self, n: Node, text: &str) -> bool {
        let f = self.flags(n);
        f & CONTAINER != 0
            || (f & KEYED != 0
                && self
                    .keyed(n, text)
                    .is_some_and(|k| k.role == Role::Container))
    }

    /// Attaches forward, covering comments, the listed kinds, keyed attachments and, when the
    /// table says so, whitespace-only nodes.
    pub(crate) fn attaches(&self, n: Node, text: &str) -> bool {
        let f = self.flags(n);
        f & ATTACH != 0
            || (f & KEYED != 0 && self.keyed(n, text).is_some_and(|k| k.role == Role::Attach))
            || (self.table.attach_blank && text[n.byte_range()].trim().is_empty())
    }

    /// Whether `n`'s kind is a definition only under a condition (a binding or a keyed
    /// kind).
    pub(crate) fn conditional(&self, n: Node) -> bool {
        self.flags(n) & (BINDING | KEYED) != 0
    }

    pub(crate) fn attaches_back(&self, n: Node) -> bool {
        self.flags(n) & ATTACH_BACK != 0
    }

    pub(crate) fn wrapper(&self, n: Node) -> bool {
        self.flags(n) & WRAPPER != 0
    }

    pub(crate) fn family(&self, n: Node) -> bool {
        self.flags(n) & FAMILY != 0
    }

    pub(crate) fn compact(&self, n: Node) -> bool {
        self.flags(n) & COMPACT != 0
    }

    pub(crate) fn atomic(&self, n: Node) -> bool {
        self.flags(n) & ATOMIC != 0
    }

    fn binds_callable(&self, n: Node) -> bool {
        let kind = n.kind();
        self.table
            .bindings
            .iter()
            .filter(|(k, _)| *k == kind)
            .any(|(_, path)| resolve(n, path).is_some_and(|v| self.flags(v) & CALLABLE != 0))
    }

    /// The keyed rule that applies to `n`, if its key matches.
    pub(crate) fn keyed(&self, n: Node, text: &str) -> Option<&'static Keyed> {
        let kind = n.kind();
        self.table.keyed.iter().find(|k| {
            k.kind == kind
                && resolve(n, k.key).is_some_and(|key| k.values.contains(&&text[key.byte_range()]))
        })
    }

    /// The node holding `n`'s members, found by the kind's body path or else its `body` field.
    pub(crate) fn body<'t>(&self, n: Node<'t>) -> Option<Node<'t>> {
        let kind = n.kind();
        match self.table.bodies.iter().find(|(k, _)| *k == kind) {
            Some((_, path)) => resolve(n, path),
            None => n.child_by_field_name("body"),
        }
    }
}

impl Table {
    fn flags_of(&self, kind: &str) -> u16 {
        let has = |list: &[&str]| list.contains(&kind);
        let mut f = 0;
        let tagged = self.tags.iter().any(|(k, _)| *k == kind) && !has(self.skip_tags);
        if tagged || has(self.definitions) {
            f |= DEFINITION;
        }
        if has(self.containers) {
            f |= CONTAINER;
        }
        if kind.contains("comment") || has(self.attach) {
            f |= ATTACH;
        }
        if has(self.wrappers) {
            f |= WRAPPER;
        }
        if has(self.families) {
            f |= FAMILY;
        }
        if has(self.compact) {
            f |= COMPACT;
        }
        if has(self.atomic) {
            f |= ATOMIC;
        }
        if has(self.callables) {
            f |= CALLABLE;
        }
        if self.bindings.iter().any(|(k, _)| *k == kind) {
            f |= BINDING;
        }
        if has(self.attach_back) {
            f |= ATTACH_BACK;
        }
        if self.keyed.iter().any(|k| k.kind == kind) {
            f |= KEYED;
        }
        f
    }

    /// The default label keyword of a tags.scm definition, its category.
    pub(crate) fn tag_category(&self, kind: &str) -> Option<&'static str> {
        if self.skip_tags.contains(&kind) {
            return None;
        }
        self.tags.iter().find(|(k, _)| *k == kind).map(|(_, c)| *c)
    }
}

/// The node at `path` below `n`. Segments are separated by `/`:
/// - `field` is the child in that field.
/// - `#kind` or `#a|b` is the first named child of one of those kinds.
/// - `*` is the first named child.
/// - `~field` is the nearest node in that field among the named descendants, breadth
///   first, at most four levels down.
pub(crate) fn resolve<'t>(n: Node<'t>, path: &str) -> Option<Node<'t>> {
    let mut at = n;
    for segment in path.split('/') {
        at = if let Some(kinds) = segment.strip_prefix('#') {
            let mut cursor = at.walk();
            let found = at
                .named_children(&mut cursor)
                .find(|c| kinds.split('|').any(|k| k == c.kind()));
            found?
        } else if segment == "*" {
            let mut cursor = at.walk();
            let found = at.named_children(&mut cursor).find(|c| !c.is_extra());
            found?
        } else if let Some(field) = segment.strip_prefix('~') {
            nearest_field(at, field)?
        } else {
            at.child_by_field_name(segment)?
        };
    }
    Some(at)
}

fn nearest_field<'t>(n: Node<'t>, field: &str) -> Option<Node<'t>> {
    let mut level = vec![n];
    for _ in 0..4 {
        let mut next = Vec::new();
        for node in level {
            if let Some(found) = node.child_by_field_name(field) {
                return Some(found);
            }
            let mut cursor = node.walk();
            next.extend(node.named_children(&mut cursor));
        }
        level = next;
    }
    None
}

/// The rules of a parser key, resolved once per process.
pub(crate) fn rules(parser: &str) -> Option<&'static Rules> {
    static CACHE: OnceLock<Vec<OnceLock<Rules>>> = OnceLock::new();
    let index = crate::languages::PARSERS
        .iter()
        .position(|p| *p == parser)?;
    let cache = CACHE.get_or_init(|| {
        crate::languages::PARSERS
            .iter()
            .map(|_| OnceLock::new())
            .collect()
    });
    let language = crate::languages::grammar(parser)?;
    Some(cache[index].get_or_init(|| Rules::new(table(parser), &language)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::languages::{PARSERS, grammar};

    /// Every kind and field a table names exists in its grammar, so a typo or a grammar
    /// upgrade that renames one fails here instead of silently matching nothing. The
    /// classic lists name the kinds of all nine grammars at once, so for the classic
    /// tables only their per-language fields are checked.
    #[test]
    fn every_kind_exists_in_its_grammar() {
        let mut errors = Vec::new();
        for parser in PARSERS {
            let t = table(parser);
            assert_eq!(t.key, *parser);
            let language = grammar(parser).unwrap();
            let kinds: std::collections::HashSet<&str> = (0..language.node_kind_count())
                .filter_map(|id| language.node_kind_for_id(id as u16))
                .collect();
            let mut named: Vec<&str> = Vec::new();
            let mut fields: Vec<&str> = Vec::new();
            let mut paths: Vec<&str> = Vec::new();
            for list in [t.members, t.fields, t.group_in, t.seams] {
                named.extend(list);
            }
            named.extend(t.breadcrumbs.iter().map(|(k, _)| *k));
            paths.extend(
                t.breadcrumbs
                    .iter()
                    .map(|(_, p)| *p)
                    .filter(|p| !p.is_empty()),
            );
            if !t.classic {
                named.extend(t.tags.iter().map(|(k, _)| *k));
                for list in [
                    t.skip_tags,
                    t.definitions,
                    t.containers,
                    t.attach,
                    t.attach_back,
                    t.wrappers,
                    t.callables,
                    t.declarators,
                    t.families,
                    t.compact,
                    t.atomic,
                ] {
                    named.extend(list);
                }
                named.extend(t.bindings.iter().map(|(k, _)| *k));
                named.extend(t.keyed.iter().map(|k| k.kind));
                named.extend(t.bodies.iter().map(|(k, _)| *k));
                named.extend(t.names.iter().map(|(k, _)| *k));
                named.extend(t.labels.iter().map(|(k, _)| *k));
                fields.extend(t.name_fields);
                paths.extend(t.bindings.iter().map(|(_, p)| *p));
                paths.extend(t.bodies.iter().map(|(_, p)| *p));
                paths.extend(t.names.iter().map(|(_, p)| *p));
                paths.extend(t.keyed.iter().map(|k| k.key));
                paths.extend(t.labels.iter().filter_map(|(_, l)| match l {
                    Label::Path(p) => Some(*p),
                    _ => None,
                }));
            }
            for path in paths {
                for segment in path.split('/') {
                    if let Some(list) = segment.strip_prefix('#') {
                        named.extend(list.split('|'));
                    } else if segment != "*" {
                        fields.push(segment.trim_start_matches('~'));
                    }
                }
            }
            for kind in named {
                if !kinds.contains(kind) {
                    errors.push(format!("{parser}: no node kind {kind:?}"));
                }
            }
            for field in fields {
                if language.field_id_for_name(field).is_none() {
                    errors.push(format!("{parser}: no field {field:?}"));
                }
            }
        }
        assert!(errors.is_empty(), "{}", errors.join("\n"));
    }
}
