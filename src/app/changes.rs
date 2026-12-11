//! `rost changes`: the current Git changes, or recent commits (FR-GIT).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::Instant;

use serde::Serialize;

use super::RootRequest;
use crate::error::Error;
use crate::git::{self, FileDiff, Git, Side, Unavailable};
use crate::index::{self, Filter};
use crate::lang::{self, Language, Mode, Symbol};
use crate::limits::{CommandKind, LimitRequest, Limits};
use crate::output::{Candidate, Document, Excluded, Warning};
use crate::rank::{ChangedFile, ambiguous_test_keys, test_key};
use crate::workspace::{Content, RelPath, Root, Walk, Workspace, is_sensitive};

pub const SCHEMA: &str = "rost.changes/1";
/// Per changed file: at most this many symbols, tests and dependents listed.
const LISTED: usize = 20;
/// Changed definitions whose dependents are looked up, at most.
const MAX_DEPENDENT_NAMES: usize = 200;
/// Names whose text occurs in more files than this are too common to look up
/// dependents by; they are listed in `dependents_skipped`.
const MAX_DEPENDENT_FILES: usize = 100;
/// Names shorter than this are too ambiguous to look up dependents by.
const MIN_DEPENDENT_NAME: usize = 3;

#[derive(Debug, Clone, Default)]
pub struct ChangesRequest {
    pub root: RootRequest,
    pub limits: LimitRequest,
    pub staged: bool,
    pub unstaged: bool,
    pub last: Option<usize>,
    pub since: Option<String>,
    pub stats: bool,
    pub available_threads: usize,
}

#[derive(Serialize)]
struct BranchOut<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    head: Option<&'a str>,
    #[serde(skip_serializing_if = "is_false")]
    detached: bool,
    #[serde(skip_serializing_if = "is_false")]
    initial: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    upstream: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    ahead: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    behind: Option<u64>,
}

#[derive(Serialize)]
struct TreeHeader<'a> {
    root: &'static str,
    branch: BranchOut<'a>,
    scope: &'static str,
    files: usize,
    staged: usize,
    unstaged: usize,
    untracked: usize,
    conflicted: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    stats: Option<Stats>,
}

#[derive(Serialize)]
struct LogHeader<'a> {
    root: &'static str,
    branch: BranchOut<'a>,
    #[serde(skip_serializing_if = "Option::is_none")]
    last: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    since: Option<&'a str>,
    commits: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    stats: Option<Stats>,
}

#[derive(Serialize)]
struct Stats {
    git_ms: u128,
    total_ms: u128,
}

#[derive(Serialize, Clone)]
struct SymbolOut<'a> {
    name: &'a str,
    kind: &'a str,
    lines: [usize; 2],
}

#[derive(Serialize)]
struct FileItem<'a> {
    path: &'a str,
    change: &'static str,
    #[serde(skip_serializing_if = "is_false")]
    staged: bool,
    #[serde(skip_serializing_if = "is_false")]
    unstaged: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    from: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    added: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    deleted: Option<u64>,
    #[serde(skip_serializing_if = "is_false")]
    binary: bool,
    #[serde(skip_serializing_if = "<[SymbolOut]>::is_empty")]
    symbols: Vec<SymbolOut<'a>>,
    #[serde(skip_serializing_if = "is_zero")]
    symbols_total: usize,
    #[serde(skip_serializing_if = "<[&str]>::is_empty")]
    tests: Vec<&'a str>,
    #[serde(skip_serializing_if = "<[&str]>::is_empty")]
    dependents: Vec<&'a str>,
    #[serde(skip_serializing_if = "is_zero")]
    dependents_total: usize,
    #[serde(skip_serializing_if = "<[&str]>::is_empty")]
    dependents_skipped: Vec<&'a str>,
}

#[derive(Serialize)]
struct CommitItem<'a> {
    commit: &'a str,
    subject: &'a str,
    paths: Vec<&'a str>,
    #[serde(skip_serializing_if = "is_zero")]
    paths_total: usize,
}

pub fn changes(req: &ChangesRequest) -> Result<String, Error> {
    let started = Instant::now();
    if req.last.is_some() && req.since.is_some() {
        return Err(Error::Usage(
            "use either --last or --since, not both".into(),
        ));
    }
    let log_mode = req.last.is_some() || req.since.is_some();
    if log_mode && (req.staged || req.unstaged) {
        return Err(Error::Usage(
            "--staged and --unstaged apply to the working tree, not to --last or --since".into(),
        ));
    }
    if req.staged && req.unstaged {
        return Err(Error::Usage(
            "use either --staged or --unstaged, not both".into(),
        ));
    }
    if req.last == Some(0) {
        return Err(Error::Usage("--last must be at least 1".into()));
    }
    if let Some(rev) = &req.since {
        validate_rev(rev)?;
    }
    let limits = Limits::resolve(CommandKind::Changes, &req.limits, req.available_threads)?;
    let root = Root::resolve(
        req.root.explicit.as_deref(),
        req.root.env.clone(),
        &req.root.cwd,
    )?;
    let ws = Workspace::open(root, &limits);
    let git = Git::open(ws.root().path(), git::DEFAULT_TIMEOUT).map_err(unavailable)?;
    let n = req
        .last
        .unwrap_or(limits.max_results)
        .min(limits.max_results.max(1));
    if log_mode {
        // Status (for the branch) and the log run side by side.
        let (status, log) = std::thread::scope(|scope| {
            let log = scope.spawn(|| git.log(n, req.since.as_deref()));
            (git.status(), log.join())
        });
        let status = status.map_err(unavailable)?;
        let log = log.map_err(|_| Error::Internal("git thread panicked".into()))?;
        return log_document(req, &limits, started, &status, log);
    }
    let side = if req.staged {
        Side::Staged
    } else if req.unstaged {
        Side::Unstaged
    } else {
        Side::Head
    };
    let (status, diffs, warnings) = status_and_diff(&git, side).map_err(unavailable)?;
    let branch = branch_out(&status);
    let wanted = |f: &git::FileStatus| {
        if req.staged {
            f.staged.is_some() || f.conflicted
        } else if req.unstaged {
            f.unstaged.is_some() || f.untracked || f.conflicted
        } else {
            true
        }
    };
    let mut sensitive = 0usize;
    let files: Vec<&git::FileStatus> = status
        .files
        .iter()
        .filter(|f| wanted(f))
        .filter(|f| {
            let hidden = sensitive_path(&f.path);
            sensitive += usize::from(hidden);
            !hidden
        })
        .collect();
    let git_ms = started.elapsed().as_millis();

    // Changed definitions: the innermost definitions that contain changed lines.
    let mut symbols: BTreeMap<&str, Vec<Symbol>> = BTreeMap::new();
    for f in &files {
        let deleted = f.staged == Some('D') || f.unstaged == Some('D');
        let Some(language) = Language::from_file_name(&f.path) else {
            continue;
        };
        if deleted {
            continue;
        }
        let Ok(entry) = ws.resolve_file(&f.path) else {
            continue;
        };
        let Ok(Content::Text(bytes)) = ws.read(&entry) else {
            continue;
        };
        let Ok(extracted) = lang::extract(language, &bytes) else {
            continue;
        };
        let hunks = diffs
            .get(&f.path)
            .map(|d| d.ranges.as_slice())
            .unwrap_or(&[]);
        // A new file without hunk data is changed as a whole; any other file
        // without hunks (mode change, pure rename, failed diff) has no
        // changed definitions.
        let whole = f.untracked || (hunks.is_empty() && f.staged == Some('A'));
        symbols.insert(&f.path, changed_symbols(&extracted.symbols, hunks, whole));
    }

    // Related tests (by name) and dependents (files referencing changed names).
    let walk = ws.walk();
    let mut all: Vec<&str> = walk.files.iter().map(|e| e.rel.as_str()).collect();
    all.sort_unstable();
    let ambiguous = ambiguous_test_keys(all.iter().copied());
    let mut by_key: BTreeMap<String, Vec<(&str, bool)>> = BTreeMap::new();
    for p in &all {
        let (is_test, key) = test_key(p);
        if !ambiguous.contains(&key) {
            by_key.entry(key).or_default().push((p, is_test));
        }
    }
    let mut names: Vec<String> = symbols
        .values()
        .flatten()
        .filter(|s| {
            !matches!(s.kind, "impl" | "module") && s.name.chars().count() >= MIN_DEPENDENT_NAME
        })
        .map(|s| s.name.clone())
        .collect();
    names.sort();
    names.dedup();
    names.truncate(MAX_DEPENDENT_NAMES);
    // A byte scan first: names whose text occurs in too many files (`new`,
    // `build`) are not looked up, and only files containing a kept name are parsed.
    let mut referencing: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut common: BTreeSet<String> = BTreeSet::new();
    let mut kept = Vec::new();
    let mut to_parse: BTreeSet<usize> = BTreeSet::new();
    if !names.is_empty() {
        let filter = Filter::names(&names)?;
        for (name, found) in index::scan_names(&ws, &walk, &filter, limits.threads) {
            if found.len() > MAX_DEPENDENT_FILES {
                common.insert(name);
            } else {
                to_parse.extend(found);
                kept.push(name);
            }
        }
    }
    if !kept.is_empty() {
        let subset = Walk {
            files: to_parse.iter().map(|&i| walk.files[i].clone()).collect(),
            ..Walk::default()
        };
        let filter = Filter::names(&kept)?;
        let index = index::build(
            &ws,
            &subset,
            Some(&filter),
            Mode::References,
            limits.threads,
        );
        for file in &index.files {
            for r in &file.symbols.references {
                referencing
                    .entry(r.name.clone())
                    .or_default()
                    .insert(file.path.clone());
            }
        }
    }

    let mut candidates = Vec::with_capacity(files.len());
    let (mut n_staged, mut n_unstaged, mut n_untracked, mut n_conflicted) = (0, 0, 0, 0);
    for f in &files {
        n_staged += usize::from(f.staged.is_some());
        n_unstaged += usize::from(f.unstaged.is_some());
        n_untracked += usize::from(f.untracked);
        n_conflicted += usize::from(f.conflicted);
        let syms = symbols
            .get(f.path.as_str())
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let (is_test, key) = test_key(&f.path);
        // Test links pair code files only: a changed doc gets none.
        let tests: Vec<&str> = by_key
            .get(&key)
            .filter(|_| lang::is_source(&f.path))
            .map(|v| {
                v.iter()
                    .filter(|&&(p, t)| t != is_test && p != f.path && lang::is_source(p))
                    .map(|&(p, _)| p)
                    .collect()
            })
            .unwrap_or_default();
        let mut dependents: BTreeSet<&str> = BTreeSet::new();
        for s in syms {
            if let Some(files) = referencing.get(&s.name) {
                dependents.extend(files.iter().map(String::as_str).filter(|p| *p != f.path));
            }
        }
        let diff = diffs.get(&f.path);
        let binary = diff.is_some_and(|d| d.binary);
        let (added, deleted) = (diff.map(|d| d.added), diff.map(|d| d.deleted));
        let full = FileItem {
            path: &f.path,
            change: change_word(f),
            staged: f.staged.is_some(),
            unstaged: f.unstaged.is_some() || f.untracked,
            from: f.from.as_deref().filter(|p| !sensitive_path(p)),
            added: added.filter(|_| !binary),
            deleted: deleted.filter(|_| !binary),
            binary,
            symbols: syms
                .iter()
                .take(LISTED)
                .map(|s| SymbolOut {
                    name: &s.name,
                    kind: s.kind,
                    lines: [s.line, s.end_line],
                })
                .collect(),
            symbols_total: if syms.len() > LISTED { syms.len() } else { 0 },
            tests: tests.iter().take(LISTED).copied().collect(),
            dependents: dependents.iter().take(LISTED).copied().collect(),
            dependents_total: if dependents.len() > LISTED {
                dependents.len()
            } else {
                0
            },
            dependents_skipped: {
                let mut skipped: Vec<&str> = syms
                    .iter()
                    .map(|s| s.name.as_str())
                    .filter(|n| common.contains(*n))
                    .collect();
                skipped.sort_unstable();
                skipped.dedup();
                skipped
            },
        };
        let detailed =
            !(full.symbols.is_empty() && full.tests.is_empty() && full.dependents.is_empty());
        let reduced = detailed.then(|| FileItem {
            symbols: Vec::new(),
            symbols_total: syms.len(),
            tests: Vec::new(),
            dependents: Vec::new(),
            dependents_total: 0,
            ..full.clone_basic()
        });
        candidates.push(Candidate::new(&full, reduced.as_ref())?);
    }
    let header = TreeHeader {
        root: ".",
        branch,
        scope: if req.staged {
            "staged"
        } else if req.unstaged {
            "unstaged"
        } else {
            "all"
        },
        files: files.len(),
        staged: n_staged,
        unstaged: n_unstaged,
        untracked: n_untracked,
        conflicted: n_conflicted,
        stats: req.stats.then(|| Stats {
            git_ms,
            total_ms: started.elapsed().as_millis(),
        }),
    };
    let mut doc = Document::new(SCHEMA, header);
    doc.excluded = Excluded {
        sensitive,
        ..Excluded::default()
    };
    doc.warnings = warnings;
    doc.render(candidates, &limits)
}

impl<'a> FileItem<'a> {
    fn clone_basic(&self) -> FileItem<'a> {
        FileItem {
            path: self.path,
            change: self.change,
            staged: self.staged,
            unstaged: self.unstaged,
            from: self.from,
            added: self.added,
            deleted: self.deleted,
            binary: self.binary,
            symbols: Vec::new(),
            symbols_total: 0,
            tests: Vec::new(),
            dependents: Vec::new(),
            dependents_total: 0,
            dependents_skipped: Vec::new(),
        }
    }
}

/// The definitions [`lang::touched_definitions`] selects, cloned.
pub(crate) fn changed_symbols(
    defs: &[Symbol],
    ranges: &[(usize, usize)],
    whole: bool,
) -> Vec<Symbol> {
    lang::touched_definitions(defs, ranges, whole)
        .into_iter()
        .map(|i| defs[i].clone())
        .collect()
}

/// Changed files under `root` for `context --changed`: staged, unstaged,
/// untracked and conflicted ones, without deleted and sensitive files. When
/// Git is unavailable the map is empty and a `git_unavailable` warning says why.
pub(crate) fn changed_files(root: &Path) -> (BTreeMap<String, ChangedFile>, Vec<Warning>) {
    let found =
        Git::open(root, git::DEFAULT_TIMEOUT).and_then(|git| status_and_diff(&git, Side::Head));
    let (status, mut diffs, warnings) = match found {
        Ok(found) => found,
        Err(e) => return (BTreeMap::new(), vec![git_warning(&e)]),
    };
    let files = status
        .files
        .into_iter()
        .filter(|f| f.staged != Some('D') && f.unstaged != Some('D'))
        .filter(|f| !sensitive_path(&f.path))
        .map(|f| {
            let ranges = diffs.remove(&f.path).map(|d| d.ranges).unwrap_or_default();
            let whole = f.untracked || (ranges.is_empty() && f.staged == Some('A'));
            (f.path, ChangedFile { whole, ranges })
        })
        .collect();
    (files, warnings)
}

fn change_word(f: &git::FileStatus) -> &'static str {
    if f.conflicted {
        return "conflicted";
    }
    if f.untracked {
        return "untracked";
    }
    match f.staged.or(f.unstaged) {
        Some('A') => "added",
        Some('D') => "deleted",
        Some('R') => "renamed",
        Some('C') => "copied",
        Some('T') => "type_changed",
        Some('U') => "conflicted",
        _ => "modified",
    }
}

fn sensitive_path(path: &str) -> bool {
    is_sensitive(&RelPath::from_relative(Path::new(path)))
}

/// A revision for `--since`: no option-like or unusual characters.
fn validate_rev(rev: &str) -> Result<(), Error> {
    let ok = !rev.is_empty()
        && !rev.starts_with('-')
        && rev.len() <= 200
        && rev
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._/~^@{}-".contains(c));
    if ok {
        Ok(())
    } else {
        Err(Error::Usage(format!(
            "invalid revision for --since: '{rev}'"
        )))
    }
}

fn unavailable(e: Unavailable) -> Error {
    Error::Precondition {
        code: "git_unavailable",
        message: e.message(),
    }
}

pub(crate) fn git_warning(e: &Unavailable) -> Warning {
    let mut w = Warning::new("git_unavailable");
    w.message = Some(e.message());
    w
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

fn is_false(b: &bool) -> bool {
    !*b
}

fn branch_out(status: &git::Status) -> BranchOut<'_> {
    BranchOut {
        head: status.branch.head.as_deref(),
        detached: status.branch.head.is_none(),
        initial: status.branch.initial,
        upstream: status.branch.upstream.as_deref(),
        ahead: status.branch.ahead,
        behind: status.branch.behind,
    }
}

/// The `--last` / `--since` document.
fn log_document(
    req: &ChangesRequest,
    limits: &Limits,
    started: Instant,
    status: &git::Status,
    log: Result<Vec<git::Commit>, Unavailable>,
) -> Result<String, Error> {
    let branch = branch_out(status);
    {
        // An unborn branch has no commits to list.
        let commits = if status.branch.initial {
            Vec::new()
        } else {
            log.map_err(|e| match (&req.since, e) {
                (Some(rev), Unavailable::Failed { detail, .. }) => {
                    Error::Usage(format!("cannot list commits since '{rev}': {detail}"))
                }
                (_, e) => unavailable(e),
            })?
        };
        let git_ms = started.elapsed().as_millis();
        let mut sensitive = 0usize;
        let mut candidates = Vec::with_capacity(commits.len());
        for c in &commits {
            let paths: Vec<&str> = c
                .paths
                .iter()
                .map(String::as_str)
                .filter(|p| {
                    let hidden = sensitive_path(p);
                    sensitive += usize::from(hidden);
                    !hidden
                })
                .collect();
            let total = paths.len();
            let full = CommitItem {
                commit: &c.hash,
                subject: &c.subject,
                paths: paths.iter().take(LISTED).copied().collect(),
                paths_total: if total > LISTED { total } else { 0 },
            };
            let reduced = CommitItem {
                commit: &c.hash,
                subject: &c.subject,
                paths: Vec::new(),
                paths_total: total,
            };
            candidates.push(Candidate::new(&full, Some(&reduced))?);
        }
        let header = LogHeader {
            root: ".",
            branch,
            last: req.last,
            since: req.since.as_deref(),
            commits: commits.len(),
            stats: req.stats.then(|| Stats {
                git_ms,
                total_ms: started.elapsed().as_millis(),
            }),
        };
        let mut doc = Document::new(SCHEMA, header);
        doc.excluded = Excluded {
            sensitive,
            ..Excluded::default()
        };
        doc.render(candidates, limits)
    }
}

/// Status, the diff per path, and warnings about a diff that failed.
type WorkTree = (git::Status, BTreeMap<String, FileDiff>, Vec<Warning>);

/// Status and the diff for `side`, with the two `git` runs side by side. On
/// an unborn branch `HEAD` does not exist, so the working-tree diff is the
/// staged and the unstaged diff together. A failed diff is a warning.
fn status_and_diff(git: &Git, side: Side) -> Result<WorkTree, Unavailable> {
    let (status, diff) = std::thread::scope(|scope| {
        let diff = scope.spawn(|| git.diff(side));
        (git.status(), diff.join())
    });
    let status = status?;
    let mut warnings = Vec::new();
    let mut parts = Vec::new();
    match diff {
        Ok(Ok(files)) => parts.push(files),
        Ok(Err(_)) if side == Side::Head && status.branch.initial => {
            for side in [Side::Staged, Side::Unstaged] {
                match git.diff(side) {
                    Ok(files) => parts.push(files),
                    Err(e) => warnings.push(git_warning(&e)),
                }
            }
        }
        Ok(Err(e)) => warnings.push(git_warning(&e)),
        Err(_) => warnings.push(git_warning(&Unavailable::Failed {
            command: "diff".into(),
            detail: String::new(),
        })),
    }
    let mut merged: BTreeMap<String, FileDiff> = BTreeMap::new();
    for file in parts.into_iter().flatten() {
        let entry = merged.entry(file.path.clone()).or_insert_with(|| FileDiff {
            path: file.path.clone(),
            ..FileDiff::default()
        });
        entry.ranges.extend(file.ranges);
        entry.added += file.added;
        entry.deleted += file.deleted;
        entry.binary |= file.binary;
    }
    Ok((status, merged, warnings))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn def(
        name: &str,
        kind: &'static str,
        line: usize,
        end_line: usize,
        parent: Option<&str>,
    ) -> Symbol {
        Symbol {
            name: name.into(),
            kind,
            line,
            end_line,
            signature: None,
            parent: parent.map(str::to_string),
        }
    }

    fn names(defs: &[Symbol], ranges: &[(usize, usize)]) -> Vec<String> {
        changed_symbols(defs, ranges, false)
            .into_iter()
            .map(|s| s.name)
            .collect()
    }

    fn sample() -> Vec<Symbol> {
        vec![
            def("Store", "impl", 10, 40, None),
            def("save", "method", 12, 20, Some("Store")),
            def("load", "method", 22, 30, Some("Store")),
            def("helper", "function", 50, 60, None),
        ]
    }

    #[test]
    fn one_changed_method_hides_its_impl() {
        assert_eq!(names(&sample(), &[(15, 16)]), ["save"]);
    }

    #[test]
    fn two_changed_methods_hide_their_impl() {
        assert_eq!(names(&sample(), &[(15, 15), (25, 25)]), ["save", "load"]);
        assert_eq!(names(&sample(), &[(15, 25)]), ["Store", "save", "load"]);
    }

    #[test]
    fn a_change_between_methods_keeps_the_impl() {
        assert_eq!(names(&sample(), &[(21, 21)]), ["Store"]);
        assert_eq!(names(&sample(), &[(15, 15), (35, 35)]), ["Store", "save"]);
        assert!(names(&sample(), &[(45, 45)]).is_empty());
    }

    #[test]
    fn identical_ranges_are_both_kept() {
        let defs = vec![
            def("handler", "constant", 5, 9, None),
            def("handler", "function", 5, 9, None),
        ];
        assert_eq!(names(&defs, &[(7, 7)]), ["handler", "handler"]);
    }

    #[test]
    fn whole_new_files_list_top_level_definitions() {
        let all: Vec<String> = changed_symbols(&sample(), &[], true)
            .into_iter()
            .map(|s| s.name)
            .collect();
        assert_eq!(all, ["Store", "helper"]);
    }

    #[test]
    fn revisions_for_since_are_validated() {
        for ok in ["HEAD~3", "v1.0.0", "main@{2}", "origin/main", "abc123^"] {
            assert!(validate_rev(ok).is_ok(), "{ok}");
        }
        for bad in ["", "--output=x", "-n1", "a b", "a;b", "$(x)"] {
            assert!(validate_rev(bad).is_err(), "{bad}");
        }
    }
}
