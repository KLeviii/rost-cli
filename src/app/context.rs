//! `rost context`: ranked files and definitions for a query (FR-CX).

use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use globset::{Glob, GlobSetBuilder};
use serde::Serialize;

use super::RootRequest;
use super::changes::changed_files;
use crate::error::Error;
use crate::index;
use crate::lang::{Mode, Symbol};
use crate::limits::{CommandKind, LimitRequest, Limits};
use crate::output::{Candidate, Document, Excluded, Warning};
use crate::rank::{self, Profile, Query, Ranked, SIGNALS, Target, terms};
use crate::workspace::{Content, Root, Workspace};

pub const SCHEMA: &str = "rost.context/1";
/// Longest excerpt, in lines; longer definitions are cut and marked.
pub const MAX_EXCERPT_LINES: usize = 30;
/// Candidates after the returned ones that `--explain` shows.
const REJECTED_SHOWN: usize = 5;

#[derive(Debug, Clone, Default)]
pub struct ContextRequest {
    pub root: RootRequest,
    pub limits: LimitRequest,
    pub query: Option<String>,
    pub symbols: Vec<String>,
    pub paths: Vec<String>,
    pub explain: bool,
    /// `--changed`: files changed in Git are seeds (FR-GIT, `git.changed`).
    pub changed: bool,
    /// Hidden `--rank fused|lexical|graph` (benchmark baselines, ADR-0012).
    pub rank: Option<String>,
    pub stats: bool,
    pub available_threads: usize,
}

#[derive(Serialize)]
struct Header<'a> {
    root: &'static str,
    query: QueryEcho<'a>,
    rank_profile: &'static str,
    /// Items with a positive score, before `max_results` and the byte budget.
    candidates: usize,
    files_parsed: usize,
    #[serde(skip_serializing_if = "is_zero")]
    files_with_syntax_errors: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    rejected: Option<Vec<Item<'a>>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    stats: Option<Stats>,
}

#[derive(Serialize)]
struct QueryEcho<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<&'a str>,
    terms: &'a [String],
    #[serde(skip_serializing_if = "<[String]>::is_empty")]
    symbols: &'a [String],
    #[serde(skip_serializing_if = "<[String]>::is_empty")]
    paths: &'a [String],
    /// `--changed`: number of changed files used as seeds.
    #[serde(skip_serializing_if = "Option::is_none")]
    changed: Option<usize>,
}

#[derive(Serialize)]
struct Stats {
    files: usize,
    files_read: usize,
    graph_nodes: usize,
    graph_edges: usize,
    graph_skipped_names: usize,
    walk_ms: u128,
    parse_ms: u128,
    rank_ms: u128,
    total_ms: u128,
}

#[derive(Serialize, Clone)]
struct Item<'a> {
    path: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    symbol: Option<&'a str>,
    kind: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    lines: Option<[usize; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    signature: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    parent: Option<&'a str>,
    score: f64,
    /// `[signal, normalized value, weight]` for each contributing signal.
    reasons: Vec<(&'static str, f64, f64)>,
    #[serde(skip_serializing_if = "Option::is_none")]
    raw: Option<BTreeMap<&'static str, f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    excerpt: Option<String>,
    #[serde(skip_serializing_if = "is_false")]
    excerpt_truncated: bool,
}

pub fn context(req: &ContextRequest) -> Result<String, Error> {
    let started = Instant::now();
    let profile = match req.rank.as_deref() {
        None => Profile::Fused,
        Some(name) => Profile::parse(name).ok_or_else(|| {
            Error::Usage(format!(
                "unknown --rank '{name}'; expected fused, lexical or graph"
            ))
        })?,
    };
    let text = req
        .query
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty());
    let query_terms = text.map(terms::query_terms).unwrap_or_default();
    let symbols: Vec<String> = req
        .symbols
        .iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    let paths: Vec<String> = req
        .paths
        .iter()
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty())
        .collect();
    if query_terms.is_empty() && symbols.is_empty() && paths.is_empty() && !req.changed {
        return Err(Error::Usage(
            "give --query with at least one term that is not a stop-word, --symbol, --path or --changed"
                .into(),
        ));
    }
    let mut globs = GlobSetBuilder::new();
    for p in &paths {
        globs.add(
            Glob::new(p).map_err(|e| Error::Usage(format!("invalid --path glob '{p}': {e}")))?,
        );
    }
    let globs = globs
        .build()
        .map_err(|e| Error::Usage(format!("invalid --path globs: {e}")))?;

    let limits = Limits::resolve(CommandKind::Context, &req.limits, req.available_threads)?;
    let root = Root::resolve(
        req.root.explicit.as_deref(),
        req.root.env.clone(),
        &req.root.cwd,
    )?;
    let ws = Workspace::open(root, &limits);
    // Git runs beside the walk and the parse.
    let (walk, walk_ms, index, parse_ms, (changed, git_warnings)) = std::thread::scope(|scope| {
        let git = req
            .changed
            .then(|| scope.spawn(|| changed_files(ws.root().path())));
        let walk = ws.walk();
        let walk_ms = started.elapsed().as_millis();
        let parse_started = Instant::now();
        let index = index::build(&ws, &walk, None, Mode::References, limits.threads);
        let parse_ms = parse_started.elapsed().as_millis();
        let changed = match git.map(|h| h.join()) {
            None => (BTreeMap::new(), Vec::new()),
            Some(Ok(found)) => found,
            Some(Err(_)) => return Err(Error::Internal("git thread panicked".into())),
        };
        Ok((walk, walk_ms, index, parse_ms, changed))
    })?;

    let rank_started = Instant::now();
    let mut all_paths: Vec<String> = walk
        .files
        .iter()
        .map(|f| f.rel.as_str().to_string())
        .collect();
    all_paths.sort();
    all_paths.dedup();
    let query = Query {
        terms: query_terms.clone(),
        symbols: symbols.clone(),
        path_hits: all_paths
            .iter()
            .filter(|p| !paths.is_empty() && globs.is_match(p.as_str()))
            .cloned()
            .collect(),
        changed,
    };
    let ranking = rank::rank(&index, &all_paths, &query, profile);
    let rank_ms = rank_started.elapsed().as_millis();

    // Only the returned items (and the shown rejected ones) are serialized.
    let shown = ranking.items.len().min(limits.max_results);
    let selected = &ranking.items[..shown];
    let rejected_end = ranking.items.len().min(shown + REJECTED_SHOWN);
    let rejected = &ranking.items[shown..rejected_end];

    // Excerpts: read each file with a selected definition once.
    let entries: BTreeMap<&str, _> = walk.files.iter().map(|f| (f.rel.as_str(), f)).collect();
    let mut sources: BTreeMap<usize, Vec<u8>> = BTreeMap::new();
    for r in selected {
        if let Target::Definition { file, .. } = r.target
            && !sources.contains_key(&file)
            && let Some(entry) = entries.get(index.files[file].path.as_str())
            && let Ok(Content::Text(bytes)) = ws.read(entry)
        {
            sources.insert(file, bytes);
        }
    }
    // A definition that contains another selected definition of the same file
    // shows only its signature, so text is not repeated.
    let containers: BTreeSet<(usize, usize)> = selected
        .iter()
        .filter_map(|r| match r.target {
            Target::Definition { file, symbol } => Some((file, symbol)),
            Target::File(_) => None,
        })
        .filter(|&(file, symbol)| {
            let outer = &index.files[file].symbols.symbols[symbol];
            selected.iter().any(|other| match other.target {
                Target::Definition { file: f, symbol: s } if f == file && s != symbol => {
                    let inner = &index.files[f].symbols.symbols[s];
                    outer.line <= inner.line
                        && inner.end_line <= outer.end_line
                        && (outer.line, outer.end_line) != (inner.line, inner.end_line)
                }
                _ => false,
            })
        })
        .collect();

    let item = |r: &Ranked, with_excerpt: bool| -> Item<'_> {
        let reasons = SIGNALS
            .iter()
            .enumerate()
            .filter(|&(i, _)| round(r.value[i]) > 0.0 && ranking.weights[i] > 0.0)
            .map(|(i, &name)| (name, round(r.value[i]), ranking.weights[i]))
            .collect();
        let raw = req.explain.then(|| {
            SIGNALS
                .iter()
                .enumerate()
                .filter(|&(i, _)| r.raw[i] > 0.0)
                .map(|(i, &name)| (name, r.raw[i]))
                .collect()
        });
        match r.target {
            Target::File(p) => Item {
                path: &all_paths[p],
                symbol: None,
                kind: "file",
                lines: None,
                signature: None,
                parent: None,
                score: round(r.score),
                reasons,
                raw,
                excerpt: None,
                excerpt_truncated: false,
            },
            Target::Definition { file, symbol } => {
                let s: &Symbol = &index.files[file].symbols.symbols[symbol];
                let (excerpt, cut) = if with_excerpt && !containers.contains(&(file, symbol)) {
                    match sources.get(&file) {
                        Some(bytes) => {
                            let last = s.end_line.min(s.line + MAX_EXCERPT_LINES - 1);
                            (Some(lines(bytes, s.line, last)), last < s.end_line)
                        }
                        None => (None, false),
                    }
                } else {
                    (None, false)
                };
                Item {
                    path: &index.files[file].path,
                    symbol: Some(&s.name),
                    kind: s.kind,
                    lines: Some([s.line, s.end_line]),
                    signature: s.signature.as_deref(),
                    parent: s.parent.as_deref(),
                    score: round(r.score),
                    reasons,
                    raw,
                    excerpt,
                    excerpt_truncated: cut,
                }
            }
        }
    };

    let mut candidates = Vec::with_capacity(selected.len());
    for r in selected {
        let full = item(r, true);
        let reduced = full.excerpt.is_some().then(|| item(r, false));
        candidates.push(Candidate::new(&full, reduced.as_ref())?);
    }

    let header = Header {
        root: ".",
        query: QueryEcho {
            text,
            terms: &query_terms,
            symbols: &symbols,
            paths: &paths,
            changed: req.changed.then_some(query.changed.len()),
        },
        rank_profile: ranking.profile,
        candidates: ranking.items.len(),
        files_parsed: index.files.len(),
        files_with_syntax_errors: index
            .files
            .iter()
            .filter(|f| f.symbols.syntax_errors)
            .count(),
        rejected: req
            .explain
            .then(|| rejected.iter().map(|r| item(r, false)).collect()),
        stats: req.stats.then(|| Stats {
            files: walk.files.len(),
            files_read: index.files_read,
            graph_nodes: ranking.graph.nodes,
            graph_edges: ranking.graph.edges,
            graph_skipped_names: ranking.graph.skipped_names,
            walk_ms,
            parse_ms,
            rank_ms,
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
    doc.warnings.extend(git_warnings);
    for (path, message) in &index.problems {
        let mut w = Warning::new("read_error");
        w.path = Some(path.clone());
        w.message = Some(message.clone());
        doc.warnings.push(w);
    }
    doc.render(candidates, &limits)
}

/// Lines `from..=to` (1-based) without `\r`.
fn lines(bytes: &[u8], from: usize, to: usize) -> String {
    let text = String::from_utf8_lossy(bytes);
    text.split('\n')
        .skip(from.saturating_sub(1))
        .take(to.saturating_sub(from) + 1)
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect::<Vec<_>>()
        .join("\n")
}

fn round(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

fn is_false(b: &bool) -> bool {
    !*b
}
