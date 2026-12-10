//! Workspace-relative paths as reported to agents (FR-WS-8).

use std::fmt;
use std::path::{Component, Path};

/// A path relative to the workspace root with `/` separators, exactly as stored
/// on disk (no Unicode normalization). Names that are not valid Unicode are
/// reported with U+FFFD replacement characters and flagged as `lossy`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RelPath {
    text: String,
    lossy: bool,
}

impl RelPath {
    /// Build from a path that is already relative to the root.
    pub(crate) fn from_relative(rel: &Path) -> RelPath {
        let mut text = String::new();
        let mut lossy = false;
        for component in rel.components() {
            if let Component::Normal(name) = component {
                if !text.is_empty() {
                    text.push('/');
                }
                match name.to_str() {
                    Some(s) => text.push_str(s),
                    None => {
                        lossy = true;
                        text.push_str(&name.to_string_lossy());
                    }
                }
            }
        }
        RelPath { text, lossy }
    }

    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// True if the on-disk name was not valid Unicode and `as_str` is an approximation.
    pub fn is_lossy(&self) -> bool {
        self.lossy
    }

    /// Path components (`/`-separated).
    pub fn components(&self) -> impl Iterator<Item = &str> {
        self.text.split('/')
    }

    /// Last component.
    pub fn file_name(&self) -> &str {
        self.text.rsplit('/').next().unwrap_or(&self.text)
    }
}

impl fmt::Display for RelPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uses_forward_slashes_and_keeps_case_and_unicode() {
        let p = RelPath::from_relative(&Path::new("Src").join("Café.rs"));
        assert_eq!(p.as_str(), "Src/Café.rs");
        assert_eq!(p.file_name(), "Café.rs");
        assert!(!p.is_lossy());
    }

    #[test]
    fn nfc_and_nfd_stay_distinct() {
        let nfc = RelPath::from_relative(Path::new("caf\u{e9}.rs"));
        let nfd = RelPath::from_relative(Path::new("cafe\u{301}.rs"));
        assert_ne!(nfc, nfd);
    }

    #[cfg(windows)]
    #[test]
    fn unpaired_surrogate_is_flagged() {
        use std::ffi::OsString;
        use std::os::windows::ffi::OsStringExt;
        let name = OsString::from_wide(&[0x61, 0xD800, 0x62]);
        let p = RelPath::from_relative(Path::new(&name));
        assert!(p.is_lossy());
        assert_eq!(p.as_str(), "a\u{FFFD}b");
    }
}
