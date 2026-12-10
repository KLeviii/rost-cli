//! Parallel walk with ignore rules, skip lists and name filters (FR-WS-2..4, 6..8).

use std::path::Path;
use std::sync::Mutex;

use ignore::{WalkBuilder, WalkState};

use super::FileEntry;
use super::path::RelPath;
use super::root::Root;
use super::sensitive::is_sensitive;

/// Generated or vendored directories that are never descended into (FR-WS-3).
/// Matched case-insensitively against directory names below the root.
pub const SKIPPED_DIRS: &[&str] = &[
    ".git",
    "node_modules",
    "target",
    "dist",
    "build",
    ".next",
    ".nuxt",
    ".output",
    "vendor",
    "__pycache__",
    ".venv",
    "venv",
    ".gradle",
    ".idea",
    "coverage",
];

/// Workspace-specific ignore file, read like `.ignore` (FR-WS-2).
const ROST_IGNORE_FILE: &str = ".rostignore";

/// At most this many walk problems are kept with details; the rest are counted.
const MAX_ISSUES: usize = 20;

/// A path that could not be walked (for example permission denied).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct WalkIssue {
    /// Relative path when known; never a path outside the root.
    pub path: Option<String>,
    pub message: String,
}

/// Result of a walk. `files` are sorted by path; counters never contain names.
#[derive(Debug, Default)]
pub struct Walk {
    pub files: Vec<FileEntry>,
    /// Matched the sensitive-file deny-list (FR-SEC-3); never opened.
    pub sensitive: usize,
    /// Larger than `max_file_bytes` (FR-WS-7).
    pub too_large: usize,
    /// Symbolic links, junctions and other reparse points; not followed (FR-WS-4).
    pub links: usize,
    /// Paths that could not be read, in detail up to a cap.
    pub issues: Vec<WalkIssue>,
    pub issue_count: usize,
    /// Files whose names are not valid Unicode (reported with replacement characters).
    pub lossy_names: usize,
}

pub(super) fn walk(root: &Root, max_file_bytes: u64, threads: usize) -> Walk {
    let root_path = root.walk_path();
    let mut builder = WalkBuilder::new(root_path);
    builder
        .hidden(false)
        .parents(false) // never read ignore files above the root
        .ignore(true)
        .git_ignore(true)
        .git_exclude(true)
        .git_global(true)
        .require_git(false)
        .follow_links(false)
        .threads(threads)
        .filter_entry(|entry| {
            let is_dir = entry.file_type().is_some_and(|t| t.is_dir());
            !(is_dir && entry.depth() > 0 && is_skipped_dir(entry.file_name().to_str()))
        });
    builder.add_custom_ignore_filename(ROST_IGNORE_FILE);

    let acc = Mutex::new(Walk::default());
    builder.build_parallel().run(|| {
        // One accumulator per worker thread, merged once when the worker ends.
        let mut local = ThreadLocal {
            walk: Walk::default(),
            shared: &acc,
        };
        Box::new(move |result| {
            visit(root_path, max_file_bytes, result, &mut local.walk);
            WalkState::Continue
        })
    });
    let mut walk = acc
        .into_inner()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    walk.files
        .sort_by(|a, b| a.rel.cmp(&b.rel).then_with(|| a.abs.cmp(&b.abs)));
    walk.issues.sort();
    walk.issues.truncate(MAX_ISSUES);
    walk
}

fn is_skipped_dir(name: Option<&str>) -> bool {
    name.is_some_and(|n| SKIPPED_DIRS.iter().any(|s| n.eq_ignore_ascii_case(s)))
}

fn visit(
    root: &Path,
    max_file_bytes: u64,
    result: Result<ignore::DirEntry, ignore::Error>,
    out: &mut Walk,
) {
    let entry = match result {
        Ok(entry) => entry,
        Err(err) => {
            out.issue_count += 1;
            out.issues.push(WalkIssue {
                path: issue_path(root, &err),
                message: issue_message(&err),
            });
            return;
        }
    };
    let Some(file_type) = entry.file_type() else {
        return;
    };
    if file_type.is_symlink() {
        out.links += 1;
        return;
    }
    if !file_type.is_file() {
        return; // directories, and devices or sockets on Unix
    }
    let Ok(rel) = entry.path().strip_prefix(root) else {
        // The walker only yields paths under the root it was given.
        out.issue_count += 1;
        out.issues.push(WalkIssue {
            path: None,
            message: "entry outside the root".into(),
        });
        return;
    };
    let rel = RelPath::from_relative(rel);
    if is_sensitive(&rel) {
        out.sensitive += 1;
        return;
    }
    let size = match entry.metadata() {
        Ok(meta) => meta.len(),
        Err(err) => {
            out.issue_count += 1;
            out.issues.push(WalkIssue {
                path: Some(rel.to_string()),
                message: issue_message(&err),
            });
            return;
        }
    };
    if size > max_file_bytes {
        out.too_large += 1;
        return;
    }
    if rel.is_lossy() {
        out.lossy_names += 1;
    }
    out.files.push(FileEntry {
        rel,
        size,
        abs: entry.into_path(),
    });
}

struct ThreadLocal<'a> {
    walk: Walk,
    shared: &'a Mutex<Walk>,
}

impl Drop for ThreadLocal<'_> {
    fn drop(&mut self) {
        merge(self.shared, std::mem::take(&mut self.walk));
    }
}

fn merge(acc: &Mutex<Walk>, local: Walk) {
    let mut acc = acc.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    acc.files.extend(local.files);
    acc.sensitive += local.sensitive;
    acc.too_large += local.too_large;
    acc.links += local.links;
    acc.issue_count += local.issue_count;
    acc.lossy_names += local.lossy_names;
    acc.issues.extend(local.issues);
}

/// Relative path of a walk error, if it names one inside the root.
fn issue_path(root: &Path, err: &ignore::Error) -> Option<String> {
    fn find(err: &ignore::Error) -> Option<&Path> {
        match err {
            ignore::Error::WithPath { path, .. } => Some(path),
            ignore::Error::WithDepth { err, .. } | ignore::Error::WithLineNumber { err, .. } => {
                find(err)
            }
            _ => None,
        }
    }
    find(err)
        .and_then(|p| p.strip_prefix(root).ok())
        .map(|rel| RelPath::from_relative(rel).to_string())
}

/// Error text without absolute paths (FR-OUT-3).
fn issue_message(err: &dyn std::fmt::Display) -> String {
    let text = err.to_string();
    // `ignore` errors prefix the absolute path ("<path>: <reason>"); keep the reason.
    match text.rsplit_once(": ") {
        Some((_, reason)) => reason.to_string(),
        None => text,
    }
}
