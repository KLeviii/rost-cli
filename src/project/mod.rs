//! Project facts for `rost inspect` (FR-IN-1..8): ecosystems, members,
//! frameworks, entry points, test layout, language mix, documents and a
//! directory map. Reads manifests only, through `workspace`; never executes
//! anything a manifest declares.

mod facts;
mod manifests;

use std::collections::{BTreeMap, BTreeSet};

pub use facts::{Fact, TestCommand, TestPattern};

use crate::workspace::{Content, FileEntry, Walk, Workspace};

/// Longest string copied from a manifest into the output.
const MAX_FIELD_CHARS: usize = 200;
/// Evidence entries kept per framework.
const MAX_EVIDENCE: usize = 5;
/// Test directories listed in detail.
const MAX_TEST_DIRS: usize = 20;
/// Per-kind caps for facts that grow with the number of manifests or files, so
/// that one kind cannot fill the output on a large monorepo. Overflow is
/// reported in `ProjectInfo::capped`.
const MAX_ECOSYSTEMS: usize = 20;
const MAX_MEMBERS: usize = 20;
const MAX_ENTRIES: usize = 30;
const MAX_DOCS: usize = 30;

/// Inspection result: facts in output order (most useful first) plus
/// manifests that could not be parsed.
#[derive(Debug, Default)]
pub struct ProjectInfo {
    pub facts: Vec<Fact>,
    /// `(path, message)` for manifests that failed to parse or were too large.
    pub problems: Vec<(String, String)>,
    /// `(kind, shown, total)` for kinds cut by a per-kind cap.
    pub capped: Vec<(&'static str, usize, usize)>,
}

/// Collect facts from an already walked workspace. `depth` limits the directory map.
pub fn inspect(ws: &Workspace, walk: &Walk, depth: usize) -> ProjectInfo {
    let mut info = ProjectInfo::default();
    let mut frameworks: BTreeMap<&'static str, BTreeSet<String>> = BTreeMap::new();
    let mut entries = Vec::new();
    let mut members = Vec::new();
    let mut ecosystems = Vec::new();
    let mut commands = Vec::new();

    // Manifests, shallowest first so the root project leads.
    let mut manifests: Vec<&FileEntry> = walk
        .files
        .iter()
        .filter(|f| manifests::kind_of(f.rel.file_name()).is_some())
        .collect();
    manifests.sort_by_key(|f| (f.rel.components().count(), f.rel.clone()));
    for file in manifests {
        let Some(kind) = manifests::kind_of(file.rel.file_name()) else {
            continue;
        };
        let text = match ws.read(file) {
            Ok(Content::Text(bytes)) => String::from_utf8_lossy(&bytes).into_owned(),
            Ok(Content::TooLarge) => {
                info.problems
                    .push((file.rel.to_string(), "larger than --max-file-bytes".into()));
                continue;
            }
            Ok(Content::Binary) => continue,
            Err(e) => {
                info.problems.push((file.rel.to_string(), e.to_string()));
                continue;
            }
        };
        let path = file.rel.to_string();
        let mut out = manifests::Found::default();
        if let Err(message) = manifests::parse(kind, &path, &text, &mut out) {
            info.problems.push((path.clone(), message));
        }
        if kind != manifests::Kind::PnpmWorkspace {
            ecosystems.push(Fact::Ecosystem {
                name: kind.ecosystem(),
                manifest: path.clone(),
                package: out.package.map(clip),
            });
        }
        members.extend(out.members.into_iter().map(|pattern| Fact::Member {
            ecosystem: kind.ecosystem(),
            manifest: path.clone(),
            pattern: clip(pattern),
        }));
        for (name, key) in out.frameworks {
            frameworks
                .entry(name)
                .or_default()
                .insert(format!("{path}:{key}"));
        }
        entries.extend(out.entries);
        commands.extend(out.test_commands);
    }

    // Marker files (FR-IN-2) and conventional entry points (FR-IN-4).
    for file in &walk.files {
        let name = file.rel.file_name();
        if let Some(fw) = manifests::marker_framework(name, file.rel.components().count()) {
            frameworks
                .entry(fw)
                .or_default()
                .insert(file.rel.to_string());
        }
        if let Some(entry) = manifests::conventional_entry(&file.rel) {
            entries.push(entry);
        }
    }

    // A file declared by a manifest is listed once, with its manifest.
    let declared: BTreeSet<String> = entries
        .iter()
        .filter_map(|e| match e {
            Fact::Entry {
                path: Some(p),
                manifest: Some(_),
                ..
            } => Some(p.clone()),
            _ => None,
        })
        .collect();
    entries.retain(
        |e| !matches!(e, Fact::Entry { path: Some(p), manifest: None, .. } if declared.contains(p)),
    );
    // Shallow manifests and paths first, so the root project's entry points lead.
    entries.sort_by_key(entry_order);
    entries.dedup();

    // Output order: small summaries first, then lists that grow with repository size.
    info.push_capped("ecosystem", ecosystems, MAX_ECOSYSTEMS);
    info.push_capped("member", members, MAX_MEMBERS);
    info.facts.extend(
        frameworks
            .into_iter()
            .map(|(name, evidence)| Fact::Framework {
                name,
                evidence: evidence.into_iter().take(MAX_EVIDENCE).collect(),
            }),
    );
    if let Some(tests) = test_layout(walk, commands) {
        info.facts.push(tests);
    }
    info.facts.extend(languages(walk));
    info.push_capped("entry", entries, MAX_ENTRIES);
    info.push_capped("doc", documents(walk), MAX_DOCS);
    info.facts.extend(directories(walk, depth));
    info
}

impl ProjectInfo {
    fn push_capped(&mut self, kind: &'static str, mut facts: Vec<Fact>, cap: usize) {
        let total = facts.len();
        if total > cap {
            facts.truncate(cap);
            self.capped.push((kind, cap, total));
        }
        self.facts.extend(facts);
    }
}

/// Truncate a manifest-supplied string on a character boundary.
pub(crate) fn clip(s: String) -> String {
    match s.char_indices().nth(MAX_FIELD_CHARS) {
        Some((cut, _)) => format!("{}…", &s[..cut]),
        None => s,
    }
}

const TEST_DIR_NAMES: &[&str] = &["test", "tests", "__tests__", "spec", "specs", "e2e"];

fn test_layout(walk: &Walk, commands: Vec<TestCommand>) -> Option<Fact> {
    let mut dirs = BTreeSet::new();
    let mut patterns: BTreeMap<&'static str, usize> = BTreeMap::new();
    for file in &walk.files {
        let parts: Vec<&str> = file.rel.components().collect();
        if let Some(i) = parts[..parts.len() - 1]
            .iter()
            .position(|d| TEST_DIR_NAMES.iter().any(|t| d.eq_ignore_ascii_case(t)))
        {
            dirs.insert(parts[..=i].join("/"));
        }
        if let Some(glob) = facts::test_pattern(file.rel.file_name(), &parts) {
            *patterns.entry(glob).or_default() += 1;
        }
    }
    if dirs.is_empty() && patterns.is_empty() && commands.is_empty() {
        return None;
    }
    let dirs_total = dirs.len();
    Some(Fact::Tests {
        dirs: dirs.into_iter().take(MAX_TEST_DIRS).collect(),
        dirs_total,
        patterns: patterns
            .into_iter()
            .map(|(glob, files)| TestPattern { glob, files })
            .collect(),
        commands,
    })
}

fn languages(walk: &Walk) -> Vec<Fact> {
    let mut by: BTreeMap<&'static str, (usize, u64)> = BTreeMap::new();
    for file in &walk.files {
        if let Some(lang) = facts::language_of(file.rel.file_name()) {
            let e = by.entry(lang).or_default();
            e.0 += 1;
            e.1 += file.size;
        }
    }
    let mut out: Vec<(&'static str, usize, u64)> =
        by.into_iter().map(|(n, (f, b))| (n, f, b)).collect();
    out.sort_by(|a, b| b.2.cmp(&a.2).then(b.1.cmp(&a.1)).then(a.0.cmp(b.0)));
    out.into_iter()
        .map(|(name, files, bytes)| Fact::Language { name, files, bytes })
        .collect()
}

fn documents(walk: &Walk) -> Vec<Fact> {
    walk.files
        .iter()
        .filter_map(|f| {
            facts::doc_role(&f.rel).map(|role| Fact::Doc {
                role,
                path: f.rel.to_string(),
                bytes: f.size,
            })
        })
        .collect()
}

fn directories(walk: &Walk, depth: usize) -> Vec<Fact> {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for file in &walk.files {
        let parts: Vec<&str> = file.rel.components().collect();
        for d in 1..parts.len().min(depth + 1) {
            *counts.entry(parts[..d].join("/")).or_default() += 1;
        }
    }
    counts
        .into_iter()
        .map(|(path, files)| Fact::Dir { path, files })
        .collect()
}

fn entry_order(fact: &Fact) -> (usize, String, Fact) {
    let anchor = match fact {
        Fact::Entry {
            manifest: Some(m), ..
        } => m.clone(),
        Fact::Entry { path: Some(p), .. } => p.clone(),
        _ => String::new(),
    };
    (anchor.split('/').count(), anchor, fact.clone())
}
