//! The only module that touches the filesystem (ADR-0009, ARCHITECTURE §4).
//!
//! Responsibilities: resolve the workspace root, walk files with ignore rules,
//! keep every access inside the root, never follow links, filter sensitive
//! files by name before they are opened, and enforce size and binary checks.

mod path;
mod root;
mod sensitive;
mod walk;

use std::fs::File;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

pub use path::RelPath;
pub use root::{ROOT_ENV_VAR, Root};
pub use sensitive::is_sensitive;
pub use walk::{SKIPPED_DIRS, Walk, WalkIssue};

use crate::error::Error;
use crate::limits::Limits;

/// Bytes inspected for a NUL byte when classifying a file as binary (FR-WS-7).
pub const BINARY_SNIFF_BYTES: usize = 8 * 1024;

/// A regular file inside the workspace that passed the name filters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileEntry {
    pub rel: RelPath,
    pub size: u64,
    abs: PathBuf,
}

/// Result of reading a file.
#[derive(Debug, PartialEq, Eq)]
pub enum Content {
    Text(Vec<u8>),
    /// A NUL byte in the first [`BINARY_SNIFF_BYTES`].
    Binary,
    /// Larger than `max_file_bytes` (possibly grown since the walk).
    TooLarge,
}

/// An opened workspace: a canonical root plus the limits that govern access.
#[derive(Debug)]
pub struct Workspace {
    root: Root,
    max_file_bytes: u64,
    threads: usize,
}

impl Workspace {
    pub fn open(root: Root, limits: &Limits) -> Workspace {
        Workspace {
            root,
            max_file_bytes: limits.max_file_bytes,
            threads: limits.threads,
        }
    }

    pub fn root(&self) -> &Root {
        &self.root
    }

    /// Walk all candidate files (FR-WS-2..8). Files are sorted by path.
    pub fn walk(&self) -> Walk {
        walk::walk(&self.root, self.max_file_bytes, self.threads)
    }

    /// Read a file found by [`walk`](Self::walk) or [`resolve_file`](Self::resolve_file).
    pub fn read(&self, entry: &FileEntry) -> Result<Content, Error> {
        if entry.size > self.max_file_bytes {
            return Ok(Content::TooLarge);
        }
        let io = |source| Error::Io {
            context: format!("cannot read {}", entry.rel),
            source,
        };
        let file = File::open(&entry.abs).map_err(io)?;
        let mut bytes = Vec::with_capacity(usize::try_from(entry.size).unwrap_or(0));
        // Read one byte past the cap so growth since the walk is detected.
        file.take(self.max_file_bytes + 1)
            .read_to_end(&mut bytes)
            .map_err(io)?;
        if bytes.len() as u64 > self.max_file_bytes {
            return Ok(Content::TooLarge);
        }
        let sniff = &bytes[..bytes.len().min(BINARY_SNIFF_BYTES)];
        if sniff.contains(&0) {
            return Ok(Content::Binary);
        }
        Ok(Content::Text(bytes))
    }

    /// Resolve a file path given by the caller (an agent, possibly steered by
    /// prompt injection) to a file inside the workspace (FR-WS-5, ADR-0009).
    ///
    /// Relative paths are resolved against the root without following links;
    /// absolute paths are accepted only if their canonical form lies inside the
    /// root. Sensitive files are refused by name, before anything is opened.
    /// Ignored files may be named explicitly.
    pub fn resolve_file(&self, arg: &str) -> Result<FileEntry, Error> {
        if arg.is_empty() {
            return Err(Error::Usage("empty path".into()));
        }
        let given = Path::new(arg);
        check_lexically(arg, given)?;
        let candidate = if given.has_root() || given.is_absolute() {
            // Only local absolute paths reach the filesystem: on Windows a UNC or
            // device path would be opened (and an SMB server contacted) before
            // containment could reject it.
            if !root::is_local_absolute(given) {
                return Err(Error::PathOutsideRoot(arg.to_string()));
            }
            given.to_path_buf()
        } else {
            self.join_relative_without_links(arg, given)?
        };
        let canonical =
            std::fs::canonicalize(&candidate).map_err(|source| match source.kind() {
                std::io::ErrorKind::NotFound => Error::NotFound(arg.to_string()),
                _ => Error::Io {
                    context: format!("cannot resolve {arg}"),
                    source,
                },
            })?;
        let rel = canonical
            .strip_prefix(self.root.path())
            .map_err(|_| Error::PathOutsideRoot(arg.to_string()))?;
        let rel = RelPath::from_relative(rel);
        if is_sensitive(&rel) {
            return Err(Error::SensitivePath(arg.to_string()));
        }
        let meta = std::fs::metadata(&canonical).map_err(|source| Error::Io {
            context: format!("cannot stat {arg}"),
            source,
        })?;
        if !meta.is_file() {
            return Err(Error::Usage(format!("not a file: {arg}")));
        }
        Ok(FileEntry {
            rel,
            size: meta.len(),
            abs: canonical,
        })
    }

    /// Join `given` to the root component by component, refusing `..` above the
    /// root and any component that is a symbolic link, junction or other
    /// reparse point.
    fn join_relative_without_links(&self, arg: &str, given: &Path) -> Result<PathBuf, Error> {
        let mut path = self.root.path().to_path_buf();
        let mut depth = 0usize;
        for component in given.components() {
            match component {
                Component::CurDir => {}
                Component::ParentDir => {
                    if depth == 0 {
                        return Err(Error::PathOutsideRoot(arg.to_string()));
                    }
                    path.pop();
                    depth -= 1;
                }
                Component::Normal(name) => {
                    path.push(name);
                    depth += 1;
                    match std::fs::symlink_metadata(&path) {
                        Ok(m) if m.file_type().is_symlink() => {
                            return Err(Error::LinkNotFollowed(arg.to_string()));
                        }
                        Ok(_) => {}
                        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                            return Err(Error::NotFound(arg.to_string()));
                        }
                        Err(source) => {
                            return Err(Error::Io {
                                context: format!("cannot resolve {arg}"),
                                source,
                            });
                        }
                    }
                }
                // `C:foo` (drive-relative) and similar forms are not workspace paths.
                Component::Prefix(_) | Component::RootDir => {
                    return Err(Error::PathOutsideRoot(arg.to_string()));
                }
            }
        }
        Ok(path)
    }
}

/// Checks that need no filesystem access, run before any is made: the
/// sensitive-file deny-list on the path as written, and (on Windows) names that
/// address NTFS alternate data streams such as `.env::$DATA`.
fn check_lexically(arg: &str, given: &Path) -> Result<(), Error> {
    let names: Vec<&std::ffi::OsStr> = given
        .components()
        .filter_map(|c| match c {
            Component::Normal(name) => Some(name),
            _ => None,
        })
        .collect();
    if cfg!(windows) && names.iter().any(|n| n.to_string_lossy().contains(':')) {
        return Err(Error::Usage(format!("invalid path: {arg}")));
    }
    let lexical = RelPath::from_relative(&names.iter().collect::<PathBuf>());
    if is_sensitive(&lexical) {
        return Err(Error::SensitivePath(arg.to_string()));
    }
    Ok(())
}
