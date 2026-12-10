//! Language detection and symbol extraction with Tree-sitter (FR-SY-1, 2, 6, 8).
//!
//! ROST owns its query files (`queries/*.scm`) instead of using each grammar's
//! stock `TAGS_QUERY`: spike S1 showed the stock queries miss most TypeScript
//! definitions and fold Rust structs, enums and unions into one `class` kind.
//! An [`Extractor`] compiles each language's query once, on first use, and
//! shares it between worker threads; each thread owns a [`Worker`].

use std::cmp::Reverse;
use std::sync::OnceLock;

use serde::Serialize;
use tree_sitter::{Node, Parser, Query, QueryCursor, StreamingIterator};

use crate::error::Error;

const RUST_DEFS: &str = include_str!("queries/rust.scm");
const RUST_REFS: &str = include_str!("queries/rust_refs.scm");
const ECMA_DEFS: &str = include_str!("queries/ecma.scm");
const ECMA_REFS: &str = include_str!("queries/ecma_refs.scm");
const TYPESCRIPT_DEFS: &str = include_str!("queries/typescript.scm");
const TYPESCRIPT_REFS: &str = include_str!("queries/typescript_refs.scm");
const JAVASCRIPT_DEFS: &str = include_str!("queries/javascript.scm");
const JAVASCRIPT_REFS: &str = include_str!("queries/javascript_refs.scm");
const JSX_REFS: &str = include_str!("queries/jsx_refs.scm");

/// Symbol kinds, as they appear in output and in `--kind`.
pub const KINDS: &[&str] = &[
    "class",
    "constant",
    "enum",
    "function",
    "impl",
    "interface",
    "macro",
    "method",
    "module",
    "struct",
    "trait",
    "type",
    "union",
];

/// Reference kinds (FR-SY-2). Matched by name, not resolved by type.
pub const REFERENCE_KINDS: &[&str] = &["call", "import", "type"];

/// Longest name or signature kept, in characters.
const MAX_TEXT: usize = 200;

/// A language ROST can parse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    Rust,
    TypeScript,
    Tsx,
    /// JavaScript including JSX.
    JavaScript,
}

impl Language {
    /// Language of a file, by its extension. `None` for unsupported files.
    pub fn from_file_name(name: &str) -> Option<Language> {
        let ext = name.rsplit_once('.')?.1.to_ascii_lowercase();
        Some(match ext.as_str() {
            "rs" => Language::Rust,
            "ts" | "mts" | "cts" => Language::TypeScript,
            "tsx" => Language::Tsx,
            "js" | "mjs" | "cjs" | "jsx" => Language::JavaScript,
            _ => return None,
        })
    }

    /// Name used in output.
    pub fn name(self) -> &'static str {
        match self {
            Language::Rust => "rust",
            Language::TypeScript => "typescript",
            Language::Tsx => "tsx",
            Language::JavaScript => "javascript",
        }
    }

    fn index(self) -> usize {
        match self {
            Language::Rust => 0,
            Language::TypeScript => 1,
            Language::Tsx => 2,
            Language::JavaScript => 3,
        }
    }

    fn grammar(self) -> tree_sitter::Language {
        match self {
            Language::Rust => tree_sitter_rust::LANGUAGE.into(),
            Language::TypeScript => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
            Language::Tsx => tree_sitter_typescript::LANGUAGE_TSX.into(),
            Language::JavaScript => tree_sitter_javascript::LANGUAGE.into(),
        }
    }

    fn query_source(self, mode: Mode) -> String {
        let parts: &[&str] = match (self, mode) {
            (Language::Rust, Mode::Definitions) => &[RUST_DEFS],
            (Language::Rust, Mode::References) => &[RUST_DEFS, RUST_REFS],
            (Language::JavaScript, Mode::Definitions) => &[ECMA_DEFS, JAVASCRIPT_DEFS],
            (Language::JavaScript, Mode::References) => &[
                ECMA_DEFS,
                JAVASCRIPT_DEFS,
                ECMA_REFS,
                JAVASCRIPT_REFS,
                JSX_REFS,
            ],
            (Language::TypeScript | Language::Tsx, Mode::Definitions) => {
                &[ECMA_DEFS, TYPESCRIPT_DEFS]
            }
            (Language::TypeScript, Mode::References) => {
                &[ECMA_DEFS, TYPESCRIPT_DEFS, ECMA_REFS, TYPESCRIPT_REFS]
            }
            (Language::Tsx, Mode::References) => &[
                ECMA_DEFS,
                TYPESCRIPT_DEFS,
                ECMA_REFS,
                TYPESCRIPT_REFS,
                JSX_REFS,
            ],
        };
        parts.join("\n")
    }
}

/// Indices of the innermost definitions that contain changed lines, in file
/// order. An enclosing definition is included only if a changed range touches
/// it outside all of its touched inner definitions; definitions with identical
/// line ranges are all included. With `whole`, the top-level definitions.
pub fn touched_definitions(defs: &[Symbol], ranges: &[(usize, usize)], whole: bool) -> Vec<usize> {
    if whole {
        return (0..defs.len())
            .filter(|&i| defs[i].parent.is_none())
            .collect();
    }
    let touches = |s: &Symbol, (a, b): (usize, usize)| s.line <= b && a <= s.end_line;
    let hit: Vec<usize> = (0..defs.len())
        .filter(|&i| ranges.iter().any(|&r| touches(&defs[i], r)))
        .collect();
    let strictly_inside = |inner: &Symbol, outer: &Symbol| {
        outer.line <= inner.line
            && inner.end_line <= outer.end_line
            && (outer.line, outer.end_line) != (inner.line, inner.end_line)
    };
    hit.iter()
        .copied()
        .filter(|&o| {
            let outer = &defs[o];
            let inner: Vec<&Symbol> = hit
                .iter()
                .map(|&i| &defs[i])
                .filter(|i| strictly_inside(i, outer))
                .collect();
            inner.is_empty()
                || ranges
                    .iter()
                    .filter(|&&r| touches(outer, r))
                    .any(|&(a, b)| {
                        // Some changed line of this range lies outside every inner hit.
                        (a.max(outer.line)..=b.min(outer.end_line))
                            .any(|line| !inner.iter().any(|i| i.line <= line && line <= i.end_line))
                    })
        })
        .collect()
}

/// Whether a file name is source code in any language, parsed or not.
pub fn is_source(name: &str) -> bool {
    Language::from_file_name(name).is_some() || unsupported_source(name).is_some()
}

/// Source language of a file ROST cannot parse yet, by extension. Used to
/// report name matches the index could not examine (FR-SY-8).
pub fn unsupported_source(name: &str) -> Option<&'static str> {
    let ext = name.rsplit_once('.')?.1.to_ascii_lowercase();
    Some(match ext.as_str() {
        "py" | "pyi" => "python",
        "vue" => "vue",
        "svelte" => "svelte",
        "java" => "java",
        "kt" | "kts" => "kotlin",
        "scala" => "scala",
        "php" => "php",
        "go" => "go",
        "rb" => "ruby",
        "c" | "h" => "c",
        "cc" | "cpp" | "cxx" | "hpp" | "hh" | "hxx" => "c++",
        "cs" => "c#",
        "swift" => "swift",
        "dart" => "dart",
        "lua" => "lua",
        "ex" | "exs" => "elixir",
        _ => return None,
    })
}

/// What to extract. `--file` needs only definitions, and the smaller query
/// compiles faster.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Definitions,
    /// Definitions and references.
    References,
}

/// One definition in a file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Symbol {
    pub name: String,
    pub kind: &'static str,
    /// First and last line, 1-based.
    pub line: usize,
    pub end_line: usize,
    /// Declaration text up to the body, whitespace collapsed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signature: Option<String>,
    /// Name of the innermost enclosing definition.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
}

/// One use of a name: a call, a type use or an import (FR-SY-2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Reference {
    pub name: String,
    pub kind: &'static str,
    /// Line of the name, 1-based.
    pub line: usize,
    /// Name of the innermost enclosing definition.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
}

/// Result of an extraction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileSymbols {
    /// Ordered by position in the file.
    pub symbols: Vec<Symbol>,
    /// Ordered by position; empty in [`Mode::Definitions`].
    pub references: Vec<Reference>,
    /// The parser recovered from syntax errors; results may be incomplete.
    pub syntax_errors: bool,
}

#[derive(Clone, Copy)]
enum Capture {
    Name,
    Definition(&'static str),
    Reference(&'static str),
    Other,
}

struct Compiled {
    query: Query,
    captures: Vec<Capture>,
}

/// Compiled queries for one [`Mode`], shared between threads.
pub struct Extractor {
    mode: Mode,
    compiled: [OnceLock<Result<Compiled, String>>; 4],
}

impl std::fmt::Debug for Extractor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Extractor")
            .field("mode", &self.mode)
            .finish_non_exhaustive()
    }
}

/// Per-thread parsing state.
pub struct Worker {
    parser: Parser,
    cursor: QueryCursor,
}

impl std::fmt::Debug for Worker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Worker").finish_non_exhaustive()
    }
}

impl Default for Worker {
    fn default() -> Worker {
        Worker {
            parser: Parser::new(),
            cursor: QueryCursor::new(),
        }
    }
}

/// Extract the definitions of one file.
pub fn extract(lang: Language, source: &[u8]) -> Result<FileSymbols, Error> {
    Extractor::new(Mode::Definitions).extract(&mut Worker::default(), lang, source)
}

impl Extractor {
    pub fn new(mode: Mode) -> Extractor {
        Extractor {
            mode,
            compiled: Default::default(),
        }
    }

    fn compiled(&self, lang: Language) -> Result<&Compiled, Error> {
        self.compiled[lang.index()]
            .get_or_init(|| compile(lang, self.mode))
            .as_ref()
            .map_err(|e| Error::Internal(e.clone()))
    }

    /// Parse one file and run the language's query.
    pub fn extract(
        &self,
        worker: &mut Worker,
        lang: Language,
        source: &[u8],
    ) -> Result<FileSymbols, Error> {
        let compiled = self.compiled(lang)?;
        worker
            .parser
            .set_language(&lang.grammar())
            .map_err(|e| Error::Internal(format!("{} grammar: {e}", lang.name())))?;
        let tree = worker
            .parser
            .parse(source, None)
            .ok_or_else(|| Error::Internal("the parser returned no tree".into()))?;

        let mut found: Vec<Found<'_>> = Vec::new();
        let mut matches = worker
            .cursor
            .matches(&compiled.query, tree.root_node(), source);
        while let Some(m) = matches.next() {
            let mut name = None;
            let mut role = None;
            for c in m.captures() {
                match compiled.captures.get(c.index as usize) {
                    Some(Capture::Name) => name = Some(c.node),
                    Some(Capture::Definition(kind)) => {
                        role = Some((c.node, Role::Definition(kind)))
                    }
                    Some(Capture::Reference(kind)) => role = Some((c.node, Role::Reference(kind))),
                    _ => {}
                }
            }
            let pattern = m.pattern_index;
            match (name, role) {
                (Some(name), Some((node, role))) => found.push(Found {
                    pattern,
                    name,
                    node,
                    role,
                }),
                // A reference without `@name` (an import) stands for each identifier in it.
                (None, Some((node, role @ Role::Reference(_)))) => {
                    let mut leaves = Vec::new();
                    identifiers(node, &mut leaves);
                    found.extend(leaves.into_iter().map(|name| Found {
                        pattern,
                        name,
                        node: name,
                        role,
                    }));
                }
                _ => {}
            }
        }
        Ok(FileSymbols {
            syntax_errors: tree.root_node().has_error(),
            ..resolve(found, source)
        })
    }
}

fn compile(lang: Language, mode: Mode) -> Result<Compiled, String> {
    let query = Query::new(&lang.grammar(), &lang.query_source(mode))
        .map_err(|e| format!("{} query: {e}", lang.name()))?;
    let captures = query
        .capture_names()
        .iter()
        .map(|n| {
            if *n == "name" {
                Capture::Name
            } else if let Some(k) = n.strip_prefix("definition.").and_then(|k| find(KINDS, k)) {
                Capture::Definition(k)
            } else if let Some(k) = n
                .strip_prefix("reference.")
                .and_then(|k| find(REFERENCE_KINDS, k))
            {
                Capture::Reference(k)
            } else {
                Capture::Other
            }
        })
        .collect();
    Ok(Compiled { query, captures })
}

fn find(list: &[&'static str], name: &str) -> Option<&'static str> {
    list.iter().copied().find(|k| *k == name)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    Definition(&'static str),
    Reference(&'static str),
}

impl Role {
    /// When two captures share a name node, the lower rank wins: a definition
    /// over any reference, an import over a call over a type use.
    fn rank(self) -> u8 {
        match self {
            Role::Definition(_) => 0,
            Role::Reference("import") => 1,
            Role::Reference("call") => 2,
            Role::Reference(_) => 3,
        }
    }
}

struct Found<'t> {
    /// Query pattern; among definitions of one name node the earlier pattern wins.
    pattern: usize,
    name: Node<'t>,
    /// The whole definition, or the name itself for a reference.
    node: Node<'t>,
    role: Role,
}

fn identifiers<'t>(node: Node<'t>, out: &mut Vec<Node<'t>>) {
    if matches!(node.kind(), "identifier" | "type_identifier") {
        out.push(node);
        return;
    }
    for i in 0..u32::try_from(node.named_child_count()).unwrap_or(0) {
        if let Some(child) = node.named_child(i) {
            identifiers(child, out);
        }
    }
}

/// Deduplicate, nest by byte range and turn captures into symbols and references.
fn resolve(mut found: Vec<Found<'_>>, source: &[u8]) -> FileSymbols {
    found.sort_by_key(|f| (f.name.start_byte(), f.role.rank(), f.pattern));
    found.dedup_by_key(|f| f.name.start_byte());
    let range = |f: &Found<'_>| match f.role {
        Role::Definition(_) => (f.node.start_byte(), f.node.end_byte()),
        Role::Reference(_) => (f.name.start_byte(), f.name.end_byte()),
    };
    found.sort_by_key(|f| {
        let (start, end) = range(f);
        (start, Reverse(end), f.role.rank(), f.name.start_byte())
    });

    let mut symbols = Vec::new();
    let mut references = Vec::new();
    // Open definitions: (end byte, name, kind). The innermost one is the parent.
    let mut open: Vec<(usize, String, &'static str)> = Vec::new();
    for f in &found {
        let (start, end) = range(f);
        while open.last().is_some_and(|(e, _, _)| *e < end || *e <= start) {
            open.pop();
        }
        let parent = open.last();
        match f.role {
            Role::Reference(kind) => {
                let name = text(f.name, source);
                if !name.is_empty() {
                    references.push(Reference {
                        name,
                        kind,
                        line: f.name.start_position().row + 1,
                        parent: parent.map(|(_, n, _)| n.clone()),
                    });
                }
            }
            Role::Definition(kind) => {
                let name = if kind == "impl" {
                    base_type_name(f.name, source)
                } else {
                    text(f.name, source)
                };
                if name.is_empty() {
                    continue;
                }
                let kind = match (kind, parent) {
                    ("function", Some((_, _, "impl" | "trait"))) => "method",
                    (kind, _) => kind,
                };
                symbols.push(Symbol {
                    name: name.clone(),
                    kind,
                    line: f.node.start_position().row + 1,
                    end_line: end_line(f.node),
                    signature: signature(f.node, source),
                    parent: parent.map(|(_, n, _)| n.clone()),
                });
                open.push((end, name, kind));
            }
        }
    }
    FileSymbols {
        symbols,
        references,
        syntax_errors: false,
    }
}

/// Last line of a node; a node that ends right after a newline ends on the line before.
fn end_line(node: Node<'_>) -> usize {
    let (start, end) = (node.start_position(), node.end_position());
    if end.column == 0 && end.row > start.row {
        end.row
    } else {
        end.row + 1
    }
}

fn text(node: Node<'_>, source: &[u8]) -> String {
    let raw = String::from_utf8_lossy(&source[node.start_byte()..node.end_byte()]);
    clip(&collapse(&raw))
}

/// `Foo` for `impl<T> fmt::Display for a::b::Foo<T>`.
fn base_type_name(node: Node<'_>, source: &[u8]) -> String {
    let mut n = node;
    loop {
        let next = match n.kind() {
            "generic_type" | "reference_type" | "pointer_type" => n.child_by_field_name("type"),
            "scoped_type_identifier" => n.child_by_field_name("name"),
            _ => None,
        };
        match next {
            Some(inner) => n = inner,
            None => return text(n, source),
        }
    }
}

/// Declaration text from the start of the item (or its `export`) to its body;
/// the first line when there is no body.
fn signature(def: Node<'_>, source: &[u8]) -> Option<String> {
    let start = match def.parent() {
        Some(p) if p.kind() == "export_statement" => p.start_byte(),
        _ => def.start_byte(),
    };
    let end = match body(def).map(|b| b.start_byte()) {
        Some(b) if b > start => b,
        _ => {
            let rest = &source[start..def.end_byte()];
            start + rest.iter().position(|&b| b == b'\n').unwrap_or(rest.len())
        }
    };
    let sig = clip(&collapse(&String::from_utf8_lossy(&source[start..end])));
    (!sig.is_empty()).then_some(sig)
}

fn body(def: Node<'_>) -> Option<Node<'_>> {
    if let Some(b) = def.child_by_field_name("body") {
        return Some(b);
    }
    // `const f = () => {}`: the body of the function value.
    (0..u32::try_from(def.named_child_count()).unwrap_or(0))
        .filter_map(|i| def.named_child(i))
        .find(|c| c.kind() == "variable_declarator")
        .and_then(|d| d.child_by_field_name("value"))
        .and_then(|v| v.child_by_field_name("body"))
}

fn collapse(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn clip(s: &str) -> String {
    match s.char_indices().nth(MAX_TEXT) {
        Some((i, _)) => format!("{}…", &s[..i]),
        None => s.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LANGUAGES: [Language; 4] = [
        Language::Rust,
        Language::TypeScript,
        Language::Tsx,
        Language::JavaScript,
    ];

    fn outline(lang: Language, src: &str) -> Vec<String> {
        let found = extract(lang, src.as_bytes()).expect("extract");
        found
            .symbols
            .iter()
            .map(|s| {
                let parent = s
                    .parent
                    .as_deref()
                    .map(|p| format!(" in {p}"))
                    .unwrap_or_default();
                format!("{} {} {}-{}{parent}", s.kind, s.name, s.line, s.end_line)
            })
            .collect()
    }

    #[test]
    fn every_query_compiles_and_names_known_kinds() {
        for lang in LANGUAGES {
            for mode in [Mode::Definitions, Mode::References] {
                let compiled = compile(lang, mode).expect("query compiles");
                for (name, capture) in compiled
                    .query
                    .capture_names()
                    .iter()
                    .zip(&compiled.captures)
                {
                    assert!(
                        !matches!(capture, Capture::Other),
                        "{} {mode:?}: unknown capture @{name}",
                        lang.name()
                    );
                }
            }
        }
    }

    #[test]
    fn detects_languages_by_extension() {
        assert_eq!(Language::from_file_name("main.rs"), Some(Language::Rust));
        assert_eq!(
            Language::from_file_name("a.d.ts"),
            Some(Language::TypeScript)
        );
        assert_eq!(Language::from_file_name("App.TSX"), Some(Language::Tsx));
        assert_eq!(
            Language::from_file_name("x.jsx"),
            Some(Language::JavaScript)
        );
        assert_eq!(
            Language::from_file_name("x.mjs"),
            Some(Language::JavaScript)
        );
        assert_eq!(Language::from_file_name("x.py"), None);
        assert_eq!(Language::from_file_name("App.vue"), None);
        assert_eq!(Language::from_file_name("Makefile"), None);
    }

    #[test]
    fn rust_outline() {
        let src = "\
//! doc
pub mod inner {
    pub const MAX: usize = 20;
}
#[derive(Debug)]
pub struct Point<T> { x: T }
enum Shape { A, B }
union U { a: u8 }
pub trait Draw {
    fn draw(&self);
    fn twice(&self) { self.draw(); }
}
type Alias = Vec<u8>;
static NAME: &str = \"x\";
impl<T: Clone> std::fmt::Display for my::x::Point<T> {
    fn fmt(
        &self,
        f: &mut std::fmt::Formatter<'_>,
    ) -> std::fmt::Result {
        fn helper() {}
        Ok(())
    }
}
macro_rules! m { () => {}; }
fn main() {}
";
        assert_eq!(
            outline(Language::Rust, src),
            [
                "module inner 2-4",
                "constant MAX 3-3 in inner",
                "struct Point 6-6",
                "enum Shape 7-7",
                "union U 8-8",
                "trait Draw 9-12",
                "method draw 10-10 in Draw",
                "method twice 11-11 in Draw",
                "type Alias 13-13",
                "constant NAME 14-14",
                "impl Point 15-23",
                "method fmt 16-22 in Point",
                "function helper 20-20 in fmt",
                "macro m 24-24",
                "function main 25-25",
            ]
        );
        let found = extract(Language::Rust, src.as_bytes()).expect("extract");
        let sig = |name: &str| {
            found
                .symbols
                .iter()
                .find(|s| s.name == name)
                .and_then(|s| s.signature.clone())
        };
        assert_eq!(
            sig("fmt").as_deref(),
            Some("fn fmt( &self, f: &mut std::fmt::Formatter<'_>, ) -> std::fmt::Result")
        );
        let impl_sig = found
            .symbols
            .iter()
            .find(|s| s.kind == "impl")
            .and_then(|s| s.signature.clone());
        assert_eq!(
            impl_sig.as_deref(),
            Some("impl<T: Clone> std::fmt::Display for my::x::Point<T>")
        );
        assert_eq!(sig("Point").as_deref(), Some("pub struct Point<T>"));
        assert_eq!(sig("MAX").as_deref(), Some("pub const MAX: usize = 20;"));
        assert!(!found.syntax_errors);
    }

    #[test]
    fn typescript_outline() {
        let src = "\
export interface Props { a: string }
export type Id = string | number;
export enum Color { Red }
export const LIMIT = 10;
let counter = 0;
export function load(id: Id): Promise<void> {
  const inner = () => 1;
  return Promise.resolve();
}
export const save = async (p: Props) => {
  return p;
};
export default class Store extends Base {
  private items: string[] = [];
  private save2 = async (id: Id) => {};
  get size() { return 1; }
  add(item: string): void {}
}
abstract class Shape { abstract area(): number; }
namespace NS { export function f() {} }
declare function ext(a: number): void;
";
        assert_eq!(
            outline(Language::TypeScript, src),
            [
                "interface Props 1-1",
                "type Id 2-2",
                "enum Color 3-3",
                "constant LIMIT 4-4",
                "function load 6-9",
                "function inner 7-7 in load",
                "function save 10-12",
                "class Store 13-18",
                "method save2 15-15 in Store",
                "method size 16-16 in Store",
                "method add 17-17 in Store",
                "class Shape 19-19",
                "method area 19-19 in Shape",
                "module NS 20-20",
                "function f 20-20 in NS",
                "function ext 21-21",
            ]
        );
        let found = extract(Language::TypeScript, src.as_bytes()).expect("extract");
        let sig = |name: &str| {
            found
                .symbols
                .iter()
                .find(|s| s.name == name)
                .and_then(|s| s.signature.clone())
        };
        assert_eq!(
            sig("load").as_deref(),
            Some("export function load(id: Id): Promise<void>")
        );
        assert_eq!(
            sig("save").as_deref(),
            Some("export const save = async (p: Props) =>")
        );
        assert_eq!(
            sig("Store").as_deref(),
            Some("export default class Store extends Base")
        );
    }

    #[test]
    fn tsx_and_jsx_components() {
        let tsx = "export function App({ n }: { n: number }) {\n  return <div>{n}</div>;\n}\nconst Row = () => <tr />;\n";
        assert_eq!(
            outline(Language::Tsx, tsx),
            ["function App 1-3", "function Row 4-4"]
        );
        let jsx = "export default function Page() {\n  return <main />;\n}\nclass Old extends React.Component {\n  render() { return null; }\n  onClick = () => {};\n}\nmodule.exports = { Page };\n";
        assert_eq!(
            outline(Language::JavaScript, jsx),
            [
                "function Page 1-3",
                "class Old 4-7",
                "method render 5-5 in Old",
                "method onClick 6-6 in Old"
            ]
        );
    }

    #[test]
    fn crlf_lines_and_syntax_errors() {
        let src = "fn a() {}\r\n\r\nfn b() {\r\n    let x = ;\r\n}\r\nfn c() {}\r\n";
        let found = extract(Language::Rust, src.as_bytes()).expect("extract");
        assert!(found.syntax_errors);
        let lines: Vec<(String, usize, usize)> = found
            .symbols
            .iter()
            .map(|s| (s.name.clone(), s.line, s.end_line))
            .collect();
        assert_eq!(
            lines,
            [
                ("a".to_string(), 1, 1),
                ("b".to_string(), 3, 5),
                ("c".to_string(), 6, 6)
            ]
        );
    }

    #[test]
    fn unnamed_and_empty_input_do_not_fail() {
        assert!(
            extract(Language::JavaScript, b"export default function () {}\n")
                .expect("extract")
                .symbols
                .is_empty()
        );
        assert!(
            extract(Language::Rust, b"")
                .expect("extract")
                .symbols
                .is_empty()
        );
        let garbage = extract(Language::TypeScript, b"}}}{{{ class ( =>").expect("extract");
        assert!(garbage.syntax_errors);
    }

    fn refs(lang: Language, src: &str) -> Vec<String> {
        let found = Extractor::new(Mode::References)
            .extract(&mut Worker::default(), lang, src.as_bytes())
            .expect("extract");
        found
            .references
            .iter()
            .map(|r| {
                let parent = r
                    .parent
                    .as_deref()
                    .map(|p| format!(" in {p}"))
                    .unwrap_or_default();
                format!("{} {} {}{parent}", r.kind, r.name, r.line)
            })
            .collect()
    }

    #[test]
    fn rust_references() {
        let src = "\
use crate::store::{Store, save as persist};
// save() in a comment is not a reference
fn run(s: &Store) -> Result<(), Error> {
    let msg = \"save\";
    save(s);
    s.save();
    Store::new();
    helpers::save::<u8>(s);
    println!(\"{}\", msg);
    assert_eq!(save_all(s), helpers::load(1));
    assert!(s.check(format!(\"{}\", items[0])));
    Ok(())
}
";
        assert_eq!(
            refs(Language::Rust, src),
            [
                "import store 1",
                "import Store 1",
                "import save 1",
                "import persist 1",
                "type Store 3 in run",
                "type Result 3 in run",
                "type Error 3 in run",
                "call save 5 in run",
                "call save 6 in run",
                "type Store 7 in run",
                "call new 7 in run",
                "type helpers 8 in run",
                "call save 8 in run",
                "call println 9 in run",
                "call assert_eq 10 in run",
                "call save_all 10 in run",
                "type helpers 10 in run",
                "call load 10 in run",
                "call assert 11 in run",
                "call check 11 in run",
                "call format 11 in run",
                "call Ok 12 in run",
            ]
        );
    }

    #[test]
    fn typescript_and_jsx_references() {
        let ts = "\
import { save, type User } from './api';
import Default, * as ns from './x';
export class Repo extends Base implements Store<User> {
  run(u: User) { save(u); this.save(u); return new Client(); }
}
";
        assert_eq!(
            refs(Language::TypeScript, ts),
            [
                "import save 1",
                "import User 1",
                "import Default 2",
                "import ns 2",
                "type Base 3 in Repo",
                "type Store 3 in Repo",
                "type User 3 in Repo",
                "type User 4 in run",
                "call save 4 in run",
                "call save 4 in run",
                "call Client 4 in run",
            ]
        );
        let tsx = "export function App() {\n  return <Card title={fmt(x)} />;\n}\n";
        assert_eq!(
            refs(Language::Tsx, tsx),
            ["call Card 2 in App", "call fmt 2 in App"]
        );
        let jsx =
            "class Page extends Component { render() { return <Layout><Nav /></Layout>; } }\n";
        assert_eq!(
            refs(Language::JavaScript, jsx),
            [
                "type Component 1 in Page",
                "call Layout 1 in render",
                "call Nav 1 in render"
            ]
        );
    }

    #[test]
    fn definitions_win_over_references_on_the_same_name() {
        let found = Extractor::new(Mode::References)
            .extract(
                &mut Worker::default(),
                Language::TypeScript,
                b"interface User { id: string }\ntype Id = User;\n",
            )
            .expect("extract");
        let names: Vec<&str> = found.symbols.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["User", "Id"]);
        assert_eq!(
            refs(
                Language::TypeScript,
                "interface User { id: string }\ntype Id = User;\n"
            ),
            ["type User 2 in Id"]
        );
    }

    #[test]
    fn long_signatures_are_clipped() {
        let params: Vec<String> = (0..100).map(|i| format!("a{i}: u8")).collect();
        let src = format!("fn big({}) {{}}\n", params.join(", "));
        let found = extract(Language::Rust, src.as_bytes()).expect("extract");
        let sig = found.symbols[0].signature.clone().expect("signature");
        assert_eq!(sig.chars().count(), MAX_TEXT + 1);
        assert!(sig.ends_with('…'));
    }
}
