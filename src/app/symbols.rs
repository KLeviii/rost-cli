//! `rost symbols` (FR-SY-1..6, 8).
//!
//! `--file PATH` outlines one file. `--name NAME` (or `--prefix`) finds the
//! definitions of a name across the workspace and the places that use it.
//! References are matched by name, not resolved by type (`"resolution": "name"`).

use std::collections::BTreeMap;
use std::time::Instant;

use serde::Serialize;

use super::RootRequest;
use crate::error::Error;
use crate::index::{self, Filter, Unparsed};
use crate::lang::{self, Language, Mode, Reference, Symbol};
use crate::limits::{CommandKind, LimitRequest, Limits};
use crate::output::{Candidate, Document, Excluded, Warning};
use crate::workspace::{Content, Root, Workspace};

/// Schema identifier of the result document.
pub const SCHEMA: &str = "rost.symbols/1";
/// Shortest `--prefix`: a one-character prefix would parse almost every file.
pub const MIN_PREFIX_CHARS: usize = 2;
/// Unparsed matching files listed by path in `--name` mode; the rest are counted.
const MAX_UNPARSED_LISTED: usize = 20;

#[derive(Debug, Clone)]
pub struct SymbolsRequest {
    pub root: RootRequest,
    pub limits: LimitRequest,
    /// `--file`: path relative to the root (FR-SY-3). Files ignored by
    /// `.gitignore` are allowed: naming a file is a request for that file.
    pub file: Option<String>,
    /// `--name`: identifier to look up across the workspace (FR-SY-4).
    pub name: Option<String>,
    /// Treat `name` as a prefix.
    pub prefix: bool,
    /// Keep only definitions of this kind. References are not filtered.
    pub kind: Option<String>,
    /// Attach source lines to each item (FR-SY-5).
    pub include_source: bool,
    /// Add timings (non-deterministic output).
    pub stats: bool,
    pub available_threads: usize,
}

pub fn symbols(req: &SymbolsRequest) -> Result<String, Error> {
    let started = Instant::now();
    if let Some(kind) = &req.kind
        && !lang::KINDS.contains(&kind.as_str())
    {
        return Err(Error::Usage(format!(
            "unknown --kind '{kind}'; expected one of: {}",
            lang::KINDS.join(", ")
        )));
    }
    match (&req.file, &req.name) {
        (Some(file), None) if !req.prefix => {
            let (ws, limits) = open(req)?;
            by_file(req, &ws, &limits, file, started)
        }
        (None, Some(name)) => {
            let name = name.trim();
            if name.is_empty() {
                return Err(Error::Usage("--name must not be empty".into()));
            }
            if req.prefix && name.chars().count() < MIN_PREFIX_CHARS {
                return Err(Error::Usage(format!(
                    "--prefix needs at least {MIN_PREFIX_CHARS} characters"
                )));
            }
            let (ws, limits) = open(req)?;
            by_name(req, &ws, &limits, name, started)
        }
        (Some(_), None) => Err(Error::Usage("--prefix needs --name".into())),
        (Some(_), Some(_)) => Err(Error::Usage("use either --file or --name, not both".into())),
        (None, None) => Err(Error::Usage("give --file PATH or --name NAME".into())),
    }
}

fn open(req: &SymbolsRequest) -> Result<(Workspace, Limits), Error> {
    let limits = Limits::resolve(CommandKind::Symbols, &req.limits, req.available_threads)?;
    let root = Root::resolve(
        req.root.explicit.as_deref(),
        req.root.env.clone(),
        &req.root.cwd,
    )?;
    Ok((Workspace::open(root, &limits), limits))
}

#[derive(Serialize)]
struct FileHeader<'a> {
    root: &'static str,
    file: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    language: Option<&'static str>,
    /// `false` when the file was not parsed (FR-SY-8); `reason` says why.
    parsed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<&'static str>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    syntax_errors: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    kind: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    stats: Option<FileStats>,
}

#[derive(Serialize)]
struct FileStats {
    bytes: u64,
    parse_ms: u128,
    total_ms: u128,
}

/// A definition in `--file` mode. Without source it serializes exactly like
/// [`Symbol`].
#[derive(Serialize)]
struct FileItem<'a> {
    #[serde(flatten)]
    symbol: &'a Symbol,
    #[serde(skip_serializing_if = "Option::is_none")]
    source: Option<String>,
}

fn by_file(
    req: &SymbolsRequest,
    ws: &Workspace,
    limits: &Limits,
    file: &str,
    started: Instant,
) -> Result<String, Error> {
    let entry = ws.resolve_file(file)?;
    let path = entry.rel.as_str().to_string();
    let language = Language::from_file_name(entry.rel.file_name());

    let mut header = FileHeader {
        root: ".",
        file: &path,
        language: language.map(Language::name),
        parsed: false,
        reason: None,
        syntax_errors: false,
        kind: req.kind.as_deref(),
        stats: None,
    };
    let mut found = Vec::new();
    let mut text = Vec::new();
    let parse_started = Instant::now();
    match (language, ws.read(&entry)?) {
        (None, _) => header.reason = Some("unsupported_language"),
        (Some(_), Content::Binary) => header.reason = Some("binary"),
        (Some(_), Content::TooLarge) => header.reason = Some("too_large"),
        (Some(lang), Content::Text(bytes)) => {
            let extracted = lang::extract(lang, &bytes)?;
            header.parsed = true;
            header.syntax_errors = extracted.syntax_errors;
            found = extracted.symbols;
            text = bytes;
        }
    }
    let parse_ms = parse_started.elapsed().as_millis();
    if let Some(kind) = &req.kind {
        found.retain(|s| s.kind == kind);
    }

    let mut candidates = Vec::with_capacity(found.len());
    for symbol in &found {
        let full = FileItem {
            symbol,
            source: req
                .include_source
                .then(|| lines(&text, symbol.line, symbol.end_line)),
        };
        let bare = Symbol {
            signature: None,
            ..symbol.clone()
        };
        let reduced = (full.source.is_some() || symbol.signature.is_some()).then_some(FileItem {
            symbol: &bare,
            source: None,
        });
        candidates.push(Candidate::new(&full, reduced.as_ref())?);
    }
    if req.stats {
        header.stats = Some(FileStats {
            bytes: entry.size,
            parse_ms,
            total_ms: started.elapsed().as_millis(),
        });
    }
    Document::new(SCHEMA, header).render(candidates, limits)
}

#[derive(Serialize)]
struct NameHeader<'a> {
    root: &'static str,
    name: &'a str,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    prefix: bool,
    /// References are matched by name, not resolved by type (FR-SY-2).
    resolution: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    kind: Option<&'a str>,
    /// Totals before limits are applied.
    definitions: usize,
    references: usize,
    /// Files that contained the name and were parsed.
    files_parsed: usize,
    #[serde(skip_serializing_if = "is_zero")]
    files_with_syntax_errors: usize,
    /// Files that contain the name but could not be parsed: search them as text.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    unparsed: Vec<UnparsedItem<'a>>,
    #[serde(skip_serializing_if = "is_zero")]
    unparsed_total: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    stats: Option<NameStats>,
}

#[derive(Serialize)]
struct UnparsedItem<'a> {
    path: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    language: Option<&'static str>,
    reason: &'static str,
}

#[derive(Serialize)]
struct NameStats {
    files: usize,
    files_read: usize,
    walk_ms: u128,
    parse_ms: u128,
    total_ms: u128,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

#[derive(Serialize)]
struct DefinitionItem<'a> {
    path: &'a str,
    role: &'static str,
    #[serde(flatten)]
    symbol: &'a Symbol,
    #[serde(skip_serializing_if = "Option::is_none")]
    source: Option<String>,
}

#[derive(Serialize)]
struct ReferenceItem<'a> {
    path: &'a str,
    role: &'static str,
    #[serde(flatten)]
    reference: &'a Reference,
    #[serde(skip_serializing_if = "Option::is_none")]
    source: Option<String>,
}

fn by_name(
    req: &SymbolsRequest,
    ws: &Workspace,
    limits: &Limits,
    name: &str,
    started: Instant,
) -> Result<String, Error> {
    let walk = ws.walk();
    let walk_ms = started.elapsed().as_millis();
    let filter = Filter::name(name, req.prefix)?;
    let parse_started = Instant::now();
    let index = index::build(ws, &walk, Some(&filter), Mode::References, limits.threads);
    let parse_ms = parse_started.elapsed().as_millis();

    let matches = |n: &str| {
        if req.prefix {
            n.starts_with(name)
        } else {
            n == name
        }
    };
    let mut definitions: Vec<(&str, &Symbol)> = Vec::new();
    let mut references: Vec<(&str, &Reference)> = Vec::new();
    for file in &index.files {
        definitions.extend(
            file.symbols
                .symbols
                .iter()
                .filter(|s| matches(&s.name))
                .filter(|s| req.kind.as_deref().is_none_or(|k| s.kind == k))
                .map(|s| (file.path.as_str(), s)),
        );
        references.extend(
            file.symbols
                .references
                .iter()
                .filter(|r| matches(&r.name))
                .map(|r| (file.path.as_str(), r)),
        );
    }

    // Source lines, read again only for files that have items to show.
    let mut sources: BTreeMap<&str, Vec<u8>> = BTreeMap::new();
    if req.include_source {
        let entries: BTreeMap<&str, _> = walk.files.iter().map(|f| (f.rel.as_str(), f)).collect();
        for path in definitions
            .iter()
            .map(|d| d.0)
            .chain(references.iter().map(|r| r.0))
        {
            if sources.contains_key(path) {
                continue;
            }
            if let Some(entry) = entries.get(path)
                && let Ok(Content::Text(bytes)) = ws.read(entry)
            {
                sources.insert(path, bytes);
            }
        }
    }
    let source =
        |path: &str, from: usize, to: usize| sources.get(path).map(|bytes| lines(bytes, from, to));

    // Definitions first, so the budget drops references before definitions.
    let mut candidates = Vec::with_capacity(definitions.len() + references.len());
    for &(path, symbol) in &definitions {
        let full = DefinitionItem {
            path,
            role: "definition",
            symbol,
            source: source(path, symbol.line, symbol.end_line),
        };
        let bare = Symbol {
            signature: None,
            ..symbol.clone()
        };
        let reduced =
            (full.source.is_some() || symbol.signature.is_some()).then_some(DefinitionItem {
                path,
                role: "definition",
                symbol: &bare,
                source: None,
            });
        candidates.push(Candidate::new(&full, reduced.as_ref())?);
    }
    for &(path, reference) in &references {
        let full = ReferenceItem {
            path,
            role: "reference",
            reference,
            source: source(path, reference.line, reference.line).map(|s| s.trim().to_string()),
        };
        let reduced = full.source.is_some().then_some(ReferenceItem {
            path,
            role: "reference",
            reference,
            source: None,
        });
        candidates.push(Candidate::new(&full, reduced.as_ref())?);
    }

    let header = NameHeader {
        root: ".",
        name,
        prefix: req.prefix,
        resolution: "name",
        kind: req.kind.as_deref(),
        definitions: definitions.len(),
        references: references.len(),
        files_parsed: index.files.len(),
        files_with_syntax_errors: index
            .files
            .iter()
            .filter(|f| f.symbols.syntax_errors)
            .count(),
        unparsed: index
            .unparsed
            .iter()
            .take(MAX_UNPARSED_LISTED)
            .map(|u: &Unparsed| UnparsedItem {
                path: &u.path,
                language: u.language,
                reason: u.reason,
            })
            .collect(),
        unparsed_total: index.unparsed.len(),
        stats: req.stats.then(|| NameStats {
            files: walk.files.len(),
            files_read: index.files_read,
            walk_ms,
            parse_ms,
            total_ms: started.elapsed().as_millis(),
        }),
    };
    let mut doc = Document::new(SCHEMA, header);
    doc.excluded = Excluded {
        sensitive: walk.sensitive,
        too_large: walk.too_large,
        binary: 0,
        links: walk.links,
    };
    for (path, message) in &index.problems {
        let mut w = Warning::new("read_error");
        w.path = Some(path.clone());
        w.message = Some(message.clone());
        doc.warnings.push(w);
    }
    doc.render(candidates, limits)
}

/// Lines `from..=to` (1-based) without line terminators, joined with `\n`.
fn lines(bytes: &[u8], from: usize, to: usize) -> String {
    let text = String::from_utf8_lossy(bytes);
    text.split('\n')
        .skip(from.saturating_sub(1))
        .take(to.saturating_sub(from) + 1)
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect::<Vec<_>>()
        .join("\n")
}
