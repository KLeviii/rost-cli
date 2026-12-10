//! Workspace root resolution (FR-WS-1).

use std::ffi::OsString;
use std::path::{Component, Path, PathBuf, Prefix};

use crate::error::Error;

/// Environment variable that selects the root when `--root` is not given.
pub const ROOT_ENV_VAR: &str = "ROST_ROOT";

/// Canonical workspace root. On Windows this is the verbatim (`\\?\`) form, so
/// canonicalized paths can be compared to it with `starts_with` (spike S3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Root {
    path: PathBuf,
    /// Same directory in the plain Win32 form (`C:\x` instead of `\\?\C:\x`)
    /// when that form names the same directory. Walking from it is about twice
    /// as fast as walking from the verbatim form (rust-lang/rust, measured in M3).
    walk_path: PathBuf,
}

impl Root {
    /// Resolve the root: `explicit` (`--root`), else `env` (the value of
    /// [`ROOT_ENV_VAR`]), else the nearest ancestor of `cwd` containing `.git`,
    /// else `cwd`. Inputs are passed in so the function is deterministic in tests.
    pub fn resolve(
        explicit: Option<&Path>,
        env: Option<OsString>,
        cwd: &Path,
    ) -> Result<Root, Error> {
        let chosen: PathBuf = match (explicit, env.filter(|v| !v.is_empty())) {
            (Some(p), _) => cwd.join(p),
            (None, Some(v)) => cwd.join(v),
            (None, None) => find_git_ancestor(cwd).unwrap_or_else(|| cwd.to_path_buf()),
        };
        Root::at(&chosen)
    }

    /// Use `dir` as the root. `dir` must be a local path: UNC and device paths
    /// are refused before any filesystem access (ARCHITECTURE §9).
    pub fn at(dir: &Path) -> Result<Root, Error> {
        if dir.is_absolute() && !is_local_absolute(dir) {
            return Err(Error::Usage("workspace root must be a local path".into()));
        }
        let path = std::fs::canonicalize(dir).map_err(|source| match source.kind() {
            // The message names no absolute path (FR-OUT-3).
            std::io::ErrorKind::NotFound => Error::NotFound("workspace root".into()),
            _ => Error::Io {
                context: "cannot resolve workspace root".into(),
                source,
            },
        })?;
        if !path.is_dir() {
            return Err(Error::Usage("workspace root is not a directory".into()));
        }
        let walk_path = plain_form(&path).unwrap_or_else(|| path.clone());
        Ok(Root { path, walk_path })
    }

    /// Absolute canonical path. Never printed in default output (FR-OUT-3).
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Directory the walker starts from; see the field comment.
    pub(crate) fn walk_path(&self) -> &Path {
        &self.walk_path
    }
}

/// Win32 path parsing rewrites names that end in `.` or a space, and names
/// that look like devices, so the verbatim form is kept for those.
const DEVICE_NAMES: &[&str] = &["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"];

/// The plain Win32 form of a verbatim disk path, if it names the same directory.
fn plain_form(path: &Path) -> Option<PathBuf> {
    let mut components = path.components();
    let Some(Component::Prefix(prefix)) = components.next() else {
        return None;
    };
    let Prefix::VerbatimDisk(drive) = prefix.kind() else {
        return None;
    };
    let mut plain = PathBuf::from(format!(
        "{}:{}",
        char::from(drive),
        std::path::MAIN_SEPARATOR
    ));
    for component in components {
        match component {
            Component::RootDir => {}
            Component::Normal(name) => {
                let name = name.to_str()?;
                if name.ends_with('.') || name.ends_with(' ') || is_device_name(name) {
                    return None;
                }
                plain.push(name);
            }
            _ => return None,
        }
    }
    Some(plain)
}

fn is_device_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).trim_end();
    let numbered = stem.len() == 4
        && stem.is_char_boundary(3)
        && (stem[..3].eq_ignore_ascii_case("COM") || stem[..3].eq_ignore_ascii_case("LPT"))
        && stem.as_bytes()[3].is_ascii_digit();
    DEVICE_NAMES.iter().any(|d| stem.eq_ignore_ascii_case(d)) || numbered
}

/// Nearest ancestor (including `start`) containing a `.git` directory or file
/// (worktrees and submodules use a `.git` file). Only metadata is read.
fn find_git_ancestor(start: &Path) -> Option<PathBuf> {
    start
        .ancestors()
        .find(|dir| dir.join(".git").exists())
        .map(Path::to_path_buf)
}

/// True for absolute paths on a local drive: `/…` on Unix; `C:\…` or
/// `\\?\C:\…` on Windows. UNC (`\\host\share`), device (`\\.\…`) and other
/// verbatim forms are refused, because touching them can reach the network.
pub(crate) fn is_local_absolute(path: &Path) -> bool {
    let mut components = path.components();
    match components.next() {
        Some(Component::Prefix(prefix)) => {
            matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))
                && matches!(components.next(), Some(Component::RootDir))
        }
        Some(Component::RootDir) => !cfg!(windows),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn plain_form_of_verbatim_paths() {
        let p = |s: &str| plain_form(Path::new(s));
        assert_eq!(p(r"\\?\C:\work\repo"), Some(PathBuf::from(r"C:\work\repo")));
        assert_eq!(p(r"\\?\C:\"), Some(PathBuf::from(r"C:\")));
        assert_eq!(p(r"\\?\C:\work\trailing."), None);
        assert_eq!(p(r"\\?\C:\work\trailing "), None);
        assert_eq!(p(r"\\?\C:\work\nul"), None);
        assert_eq!(p(r"\\?\C:\work\COM1.txt"), None);
        assert_eq!(p(r"\\?\UNC\host\share"), None);
        assert_eq!(p(r"C:\already\plain"), None);
        assert!(!is_device_name("console"));
        assert!(!is_device_name("COMX"));
    }

    #[test]
    fn local_absolute_paths() {
        if cfg!(windows) {
            assert!(is_local_absolute(Path::new(r"C:\x")));
            assert!(is_local_absolute(Path::new(r"\\?\C:\x")));
            assert!(!is_local_absolute(Path::new(r"\\host\share\x")));
            assert!(!is_local_absolute(Path::new(r"\\?\UNC\host\share")));
            assert!(!is_local_absolute(Path::new(r"\\.\pipe\x")));
            assert!(!is_local_absolute(Path::new(r"\x")));
            assert!(!is_local_absolute(Path::new("C:x")));
        } else {
            assert!(is_local_absolute(Path::new("/x")));
        }
        assert!(!is_local_absolute(Path::new("x")));
    }
}
