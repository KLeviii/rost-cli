//! Per-call symbol index over the workspace (ARCHITECTURE §4, ADR-0004:
//! nothing is persisted).
//!
//! Files are parsed in parallel with `std::thread::scope` and an atomic work
//! index (spike S2 found this as fast as rayon). With a [`Filter`], only files
//! whose bytes contain the name are parsed: a name-based reference cannot
//! exist in a file that does not contain the name.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use regex::bytes::Regex;

use crate::error::Error;
use crate::lang::{self, Extractor, FileSymbols, Language, Mode, Worker};
use crate::workspace::{Content, FileEntry, Walk, Workspace};

/// Byte-level pre-filter for identifiers (exact) or one identifier prefix.
#[derive(Debug, Clone)]
pub struct Filter {
    regex: Regex,
    /// Sorted, deduplicated.
    names: Vec<String>,
    prefix: bool,
}

impl Filter {
    /// Match `name` as a whole identifier, or as an identifier prefix.
    /// Word boundaries are added only next to word characters, so `$emit`
    /// and `_private` still match.
    pub fn name(name: &str, prefix: bool) -> Result<Filter, Error> {
        Filter::build(vec![name.to_string()], prefix)
    }

    /// Match any of `names` as a whole identifier.
    pub fn names(names: &[String]) -> Result<Filter, Error> {
        Filter::build(names.to_vec(), false)
    }

    fn build(mut names: Vec<String>, prefix: bool) -> Result<Filter, Error> {
        names.retain(|n| !n.is_empty());
        names.sort();
        names.dedup();
        if names.is_empty() {
            return Err(Error::Internal("name filter without names".into()));
        }
        let word = |c: Option<char>| c.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
        // ASCII-only boundary: the release build has no Unicode tables.
        let boundary = "(?-u:\\b)";
        let alternatives: Vec<String> = names
            .iter()
            .map(|name| {
                let left = if word(name.chars().next()) {
                    boundary
                } else {
                    ""
                };
                let right = if !prefix && word(name.chars().last()) {
                    boundary
                } else {
                    ""
                };
                format!("{left}{}{right}", regex::escape(name))
            })
            .collect();
        let regex = Regex::new(&format!("(?:{})", alternatives.join("|")))
            .map_err(|e| Error::Internal(format!("name filter: {e}")))?;
        Ok(Filter {
            regex,
            names,
            prefix,
        })
    }

    /// Whether an extracted name is one looked up.
    pub fn matches_name(&self, name: &str) -> bool {
        if self.prefix {
            self.names.iter().any(|n| name.starts_with(n.as_str()))
        } else {
            self.names
                .binary_search_by(|n| n.as_str().cmp(name))
                .is_ok()
        }
    }

    pub fn is_match(&self, bytes: &[u8]) -> bool {
        self.regex.is_match(bytes)
    }

    /// The looked-up names that occur in `bytes` (exact filters only).
    pub fn names_in(&self, bytes: &[u8]) -> BTreeSet<String> {
        self.regex
            .find_iter(bytes)
            .map(|m| String::from_utf8_lossy(m.as_bytes()).into_owned())
            .filter(|n| self.matches_name(n))
            .collect()
    }
}

/// Symbols of one parsed file.
#[derive(Debug, Clone)]
pub struct FileIndex {
    pub path: String,
    pub language: Language,
    pub symbols: FileSymbols,
}

/// A file ROST could not parse.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unparsed {
    pub path: String,
    /// Source language, for files in a language ROST does not parse yet.
    pub language: Option<&'static str>,
    pub reason: &'static str,
}

#[derive(Debug, Default)]
pub struct Index {
    /// Parsed files, sorted by path.
    pub files: Vec<FileIndex>,
    /// Source files that matched the filter but could not be parsed
    /// (unsupported language, binary, too large), sorted by path.
    pub unparsed: Vec<Unparsed>,
    /// `(path, message)` for files that failed to read or extract.
    pub problems: Vec<(String, String)>,
    /// Files read to test the filter.
    pub files_read: usize,
}

/// Parse the workspace's source files, or only those matching `filter`.
/// For each name of an exact `filter`, the files of `walk` in a parsable
/// language whose text contains it, as indices into `walk.files`. A byte scan
/// only: no parsing.
pub fn scan_names(
    ws: &Workspace,
    walk: &Walk,
    filter: &Filter,
    threads: usize,
) -> BTreeMap<String, Vec<usize>> {
    let candidates: Vec<usize> = (0..walk.files.len())
        .filter(|&i| Language::from_file_name(walk.files[i].rel.file_name()).is_some())
        .collect();
    let next = AtomicUsize::new(0);
    let merged = Mutex::new(BTreeMap::<String, Vec<usize>>::new());
    let threads = threads.clamp(1, candidates.len().max(1));
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                let mut local: BTreeMap<String, Vec<usize>> = BTreeMap::new();
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(&file) = candidates.get(i) else {
                        break;
                    };
                    if let Ok(Content::Text(bytes)) = ws.read(&walk.files[file]) {
                        for name in filter.names_in(&bytes) {
                            local.entry(name).or_default().push(file);
                        }
                    }
                }
                let mut all = merged.lock().unwrap_or_else(|e| e.into_inner());
                for (name, files) in local {
                    all.entry(name).or_default().extend(files);
                }
            });
        }
    });
    let mut all = merged.into_inner().unwrap_or_else(|e| e.into_inner());
    for files in all.values_mut() {
        files.sort_unstable();
    }
    all
}

pub fn build(
    ws: &Workspace,
    walk: &Walk,
    filter: Option<&Filter>,
    mode: Mode,
    threads: usize,
) -> Index {
    // Unsupported source files are read only to report them when they match.
    let candidates: Vec<(&FileEntry, Option<Language>, Option<&'static str>)> = walk
        .files
        .iter()
        .filter_map(|f| {
            let name = f.rel.file_name();
            match (
                Language::from_file_name(name),
                lang::unsupported_source(name),
            ) {
                (Some(l), _) => Some((f, Some(l), None)),
                (None, Some(other)) if filter.is_some() => Some((f, None, Some(other))),
                _ => None,
            }
        })
        .collect();

    let extractor = Extractor::new(mode);
    let next = AtomicUsize::new(0);
    let merged = Mutex::new(Index::default());
    let threads = threads.clamp(1, candidates.len().max(1));
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                let mut worker = Worker::default();
                let mut local = Index::default();
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(&(entry, language, other)) = candidates.get(i) else {
                        break;
                    };
                    index_file(
                        ws,
                        entry,
                        language,
                        other,
                        filter,
                        &extractor,
                        &mut worker,
                        &mut local,
                    );
                }
                // A poisoned lock means another worker panicked; the scope re-raises it.
                if let Ok(mut all) = merged.lock() {
                    all.files.append(&mut local.files);
                    all.unparsed.append(&mut local.unparsed);
                    all.problems.append(&mut local.problems);
                    all.files_read += local.files_read;
                }
            });
        }
    });
    let mut index = merged.into_inner().unwrap_or_else(|e| e.into_inner());
    index.files.sort_by(|a, b| a.path.cmp(&b.path));
    index.unparsed.sort_by(|a, b| a.path.cmp(&b.path));
    index.problems.sort();
    index
}

#[allow(clippy::too_many_arguments)]
fn index_file(
    ws: &Workspace,
    entry: &FileEntry,
    language: Option<Language>,
    other: Option<&'static str>,
    filter: Option<&Filter>,
    extractor: &Extractor,
    worker: &mut Worker,
    out: &mut Index,
) {
    let path = entry.rel.as_str().to_string();
    let unparsed = |reason| Unparsed {
        path: path.clone(),
        language: other,
        reason,
    };
    let bytes = match ws.read(entry) {
        Ok(Content::Text(bytes)) => bytes,
        Ok(Content::Binary) => return,
        Ok(Content::TooLarge) => {
            // Size is known without reading; report it only for parsable files.
            if language.is_some() {
                out.unparsed.push(unparsed("too_large"));
            }
            return;
        }
        Err(e) => {
            out.problems.push((path, e.to_string()));
            return;
        }
    };
    out.files_read += 1;
    if filter.is_some_and(|f| !f.is_match(&bytes)) {
        return;
    }
    let Some(language) = language else {
        out.unparsed.push(unparsed("unsupported_language"));
        return;
    };
    match extractor.extract(worker, language, &bytes) {
        Ok(mut symbols) => {
            // With a filter only matching symbols are kept: a common name can
            // match thousands of files (peak memory, measured in M6).
            if let Some(f) = filter {
                symbols.symbols.retain(|s| f.matches_name(&s.name));
                symbols.references.retain(|r| f.matches_name(&r.name));
            }
            out.files.push(FileIndex {
                path,
                language,
                symbols,
            });
        }
        Err(e) => out.problems.push((path, e.to_string())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_matches_whole_identifiers() {
        let f = Filter::name("save", false).expect("filter");
        assert!(f.is_match(b"x.save()"));
        assert!(f.is_match(b"save"));
        assert!(!f.is_match(b"saveAll()"));
        assert!(!f.is_match(b"autosave"));
        let p = Filter::name("save", true).expect("filter");
        assert!(p.is_match(b"saveAll()"));
        assert!(!p.is_match(b"autosave"));
        let dollar = Filter::name("$emit", false).expect("filter");
        assert!(dollar.is_match(b"this.$emit('x')"));
        assert!(!dollar.is_match(b"this.$emitter"));
        let regexy = Filter::name("a.b", false).expect("filter");
        assert!(!regexy.is_match(b"axb"));
        let unicode = Filter::name("größe", false).expect("filter");
        assert!(unicode.is_match("let größe = 1;".as_bytes()));
    }
}
