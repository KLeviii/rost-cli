//! Parsers for `git` output. Input is untrusted: malformed records are
//! skipped, numbers that do not parse are treated as absent.

/// Branch state from `# branch.*` headers.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Branch {
    /// `None` when `HEAD` is detached.
    pub head: Option<String>,
    pub upstream: Option<String>,
    pub ahead: Option<u64>,
    pub behind: Option<u64>,
    /// `true` before the first commit.
    pub initial: bool,
}

/// One changed path from `git status`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileStatus {
    /// Path relative to the work tree top (made workspace-relative by `Git`).
    pub path: String,
    /// Original path of a rename or copy.
    pub from: Option<String>,
    /// Index status letter (`M`, `A`, `D`, `R`, `C`, `T`, `U`), or `None` if unchanged.
    pub staged: Option<char>,
    /// Work-tree status letter, or `None` if unchanged.
    pub unstaged: Option<char>,
    pub untracked: bool,
    pub conflicted: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Status {
    pub branch: Branch,
    pub files: Vec<FileStatus>,
}

/// One file of a `git diff -U0`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileDiff {
    pub path: String,
    /// Changed line ranges in the new version (1-based, inclusive). A pure
    /// deletion is recorded as the line it follows (at least line 1).
    pub ranges: Vec<(usize, usize)>,
    pub added: u64,
    pub deleted: u64,
    pub binary: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Commit {
    pub hash: String,
    pub subject: String,
    pub paths: Vec<String>,
}

fn letter(c: char) -> Option<char> {
    (c != '.').then_some(c)
}

/// `git status --porcelain=v2 -z --branch`.
pub fn status(out: &[u8]) -> Status {
    let text = String::from_utf8_lossy(out);
    let mut records = text.split('\0');
    let mut status = Status::default();
    while let Some(record) = records.next() {
        if let Some(header) = record.strip_prefix("# ") {
            let (key, value) = header.split_once(' ').unwrap_or((header, ""));
            match key {
                "branch.oid" => status.branch.initial = value == "(initial)",
                "branch.head" if value != "(detached)" => {
                    status.branch.head = Some(value.to_string());
                }
                "branch.upstream" => status.branch.upstream = Some(value.to_string()),
                "branch.ab" => {
                    let mut parts = value.split(' ');
                    status.branch.ahead = parts
                        .next()
                        .and_then(|a| a.strip_prefix('+'))
                        .and_then(|a| a.parse().ok());
                    status.branch.behind = parts
                        .next()
                        .and_then(|b| b.strip_prefix('-'))
                        .and_then(|b| b.parse().ok());
                }
                _ => {}
            }
            continue;
        }
        let kind = record.chars().next();
        let entry = match kind {
            Some('1') => record.splitn(9, ' ').collect::<Vec<_>>(),
            Some('2') => record.splitn(10, ' ').collect(),
            Some('u') => record.splitn(11, ' ').collect(),
            Some('?') => {
                if let Some(path) = record.strip_prefix("? ").filter(|p| !p.is_empty()) {
                    status.files.push(FileStatus {
                        path: path.to_string(),
                        from: None,
                        staged: None,
                        unstaged: None,
                        untracked: true,
                        conflicted: false,
                    });
                }
                continue;
            }
            _ => continue,
        };
        let expected = match kind {
            Some('1') => 9,
            Some('2') => 10,
            _ => 11,
        };
        let Some(path) = entry
            .last()
            .filter(|p| entry.len() == expected && !p.is_empty())
        else {
            continue;
        };
        let mut xy = entry[1].chars();
        let (x, y) = (xy.next().unwrap_or('.'), xy.next().unwrap_or('.'));
        // A rename record is followed by its original path as the next field.
        let from = if kind == Some('2') {
            records.next().filter(|p| !p.is_empty()).map(str::to_string)
        } else {
            None
        };
        status.files.push(FileStatus {
            path: path.to_string(),
            from,
            staged: letter(x),
            unstaged: letter(y),
            untracked: false,
            conflicted: kind == Some('u'),
        });
    }
    status.files.sort_by(|a, b| a.path.cmp(&b.path));
    status
}

/// `git diff -U0 --no-renames --src-prefix=a/ --dst-prefix=b/`.
pub fn diff(out: &[u8]) -> Vec<FileDiff> {
    let text = String::from_utf8_lossy(out);
    let mut files: Vec<FileDiff> = Vec::new();
    let mut current: Option<FileDiff> = None;
    let mut in_hunk = false;
    for line in text.lines() {
        if let Some(header) = line.strip_prefix("diff --git ") {
            files.extend(current.take());
            in_hunk = false;
            current = header_path(header).map(|path| FileDiff {
                path,
                ..FileDiff::default()
            });
            continue;
        }
        let Some(file) = current.as_mut() else {
            continue;
        };
        if let Some(rest) = line.strip_prefix("@@ ") {
            in_hunk = true;
            if let Some(new) = rest.split(' ').find_map(|p| p.strip_prefix('+')) {
                let (start, count) = match new.split_once(',') {
                    Some((s, c)) => (s.parse::<usize>().ok(), c.parse::<usize>().ok()),
                    None => (new.parse::<usize>().ok(), Some(1)),
                };
                if let (Some(start), Some(count)) = (start, count) {
                    let start = start.max(1);
                    file.ranges.push((start, start + count.max(1) - 1));
                }
            }
        } else if in_hunk && line.starts_with('+') {
            file.added += 1;
        } else if in_hunk && line.starts_with('-') {
            file.deleted += 1;
        } else if !in_hunk && line.starts_with("Binary files ") {
            file.binary = true;
        }
    }
    files.extend(current);
    files.sort_by(|a, b| a.path.cmp(&b.path));
    files
}

/// The new-side path of a `diff --git a/P b/P` header. Without renames both
/// paths are equal, which makes paths with spaces unambiguous.
fn header_path(header: &str) -> Option<String> {
    if let Some(quoted) = header.strip_prefix('"') {
        // Quoted: "a/P" "b/P" (either may be quoted).
        let mut escaped = false;
        let end = quoted.char_indices().find_map(|(i, c)| {
            let close = c == '"' && !escaped;
            escaped = c == '\\' && !escaped;
            close.then_some(i + 2)
        })?;
        let second = header[end..].trim_start();
        let path = unquote(second);
        return path.strip_prefix("b/").map(str::to_string);
    }
    if header.ends_with('"') {
        let start = header.find(" \"")?;
        return unquote(&header[start + 1..])
            .strip_prefix("b/")
            .map(str::to_string);
    }
    // a/P b/P: total length 2·len(P) + 5.
    let len = header.len().checked_sub(5)? / 2;
    let (a, b) = (header.get(2..2 + len)?, header.get(len + 5..)?);
    (header.starts_with("a/") && header.get(len + 2..len + 5) == Some(" b/") && a == b)
        .then(|| b.to_string())
}

/// `git log -z --name-only --format=%x1e%h%x1f%s`.
pub fn log(out: &[u8]) -> Vec<Commit> {
    let text = String::from_utf8_lossy(out);
    text.split('\u{1e}')
        .filter_map(|record| {
            let (hash, rest) = record.split_once('\u{1f}')?;
            let hash = hash.trim();
            if hash.is_empty() || !hash.chars().all(|c| c.is_ascii_hexdigit()) {
                return None;
            }
            let end = rest.find(['\n', '\0']).unwrap_or(rest.len());
            let subject = rest[..end].to_string();
            let mut paths: Vec<String> = rest[end..]
                .split(['\n', '\0'])
                .map(str::trim)
                .filter(|p| !p.is_empty())
                .map(str::to_string)
                .collect();
            paths.sort();
            paths.dedup();
            Some(Commit {
                hash: hash.to_string(),
                subject,
                paths,
            })
        })
        .collect()
}

/// Undo Git's C-style quoting of unusual path names (`"a\tb"`).
fn unquote(path: &str) -> String {
    let Some(inner) = path.strip_prefix('"').and_then(|p| p.strip_suffix('"')) else {
        return path.to_string();
    };
    let mut bytes = Vec::with_capacity(inner.len());
    let mut chars = inner.bytes().peekable();
    while let Some(b) = chars.next() {
        if b != b'\\' {
            bytes.push(b);
            continue;
        }
        match chars.next() {
            Some(b'n') => bytes.push(b'\n'),
            Some(b't') => bytes.push(b'\t'),
            Some(b'"') => bytes.push(b'"'),
            Some(b'\\') => bytes.push(b'\\'),
            Some(d @ b'0'..=b'7') => {
                let mut value = u32::from(d - b'0');
                for _ in 0..2 {
                    if let Some(&n @ b'0'..=b'7') = chars.peek() {
                        value = value * 8 + u32::from(n - b'0');
                        chars.next();
                    }
                }
                bytes.push(u8::try_from(value).unwrap_or(b'?'));
            }
            Some(other) => bytes.push(other),
            None => {}
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_records_and_branch() {
        let out = b"# branch.oid 1234\0# branch.head main\0# branch.upstream origin/main\0# branch.ab +2 -1\0\
1 .M N... 100644 100644 100644 aaa bbb src/a b.rs\0\
1 A. N... 000000 100644 100644 000 ccc new.rs\0\
2 R. N... 100644 100644 100644 ddd eee R100 src/new name.rs\0src/old.rs\0\
u UU N... 100644 100644 100644 100644 f1 f2 f3 conflict.rs\0\
? untracked file.txt\0\
1 broken\0";
        let s = status(out);
        assert_eq!(s.branch.head.as_deref(), Some("main"));
        assert_eq!(s.branch.upstream.as_deref(), Some("origin/main"));
        assert_eq!((s.branch.ahead, s.branch.behind), (Some(2), Some(1)));
        let paths: Vec<&str> = s.files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(
            paths,
            [
                "conflict.rs",
                "new.rs",
                "src/a b.rs",
                "src/new name.rs",
                "untracked file.txt"
            ]
        );
        let renamed = &s.files[3];
        assert_eq!(renamed.from.as_deref(), Some("src/old.rs"));
        assert_eq!(renamed.staged, Some('R'));
        assert_eq!(s.files[2].unstaged, Some('M'));
        assert_eq!(s.files[2].staged, None);
        assert!(s.files[0].conflicted && s.files[4].untracked);
    }

    #[test]
    fn detached_and_initial() {
        let s = status(b"# branch.oid (initial)\0# branch.head (detached)\0");
        assert!(s.branch.initial);
        assert_eq!(s.branch.head, None);
    }

    #[test]
    fn diff_ranges_counts_and_binary() {
        let out = b"diff --git a/src/a b.rs b/src/a b.rs\nindex 1..2 100644\n--- a/src/a b.rs\n+++ b/src/a b.rs\n@@ -1,0 +2,3 @@ fn x\n+a\n+b\n+c\n@@ -10 +12 @@\n-b\n+c\n@@ -20,2 +21,0 @@\n-d\n-e\n\
diff --git a/gone.rs b/gone.rs\ndeleted file mode 100644\n--- a/gone.rs\n+++ /dev/null\n@@ -1,2 +0,0 @@\n-x\n-y\n\
diff --git a/img.png b/img.png\nnew file mode 100644\nBinary files /dev/null and b/img.png differ\n\
diff --git \"a/tab\\tname.rs\" \"b/tab\\tname.rs\"\n--- \"a/tab\\tname.rs\"\n+++ \"b/tab\\tname.rs\"\n@@ -0,0 +1 @@\n+--- not a header\n";
        let d = diff(out);
        let paths: Vec<&str> = d.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(paths, ["gone.rs", "img.png", "src/a b.rs", "tab\tname.rs"]);
        assert_eq!(d[2].ranges, [(2, 4), (12, 12), (21, 21)]);
        assert_eq!((d[2].added, d[2].deleted), (4, 3));
        assert_eq!((d[0].added, d[0].deleted), (0, 2));
        assert!(d[1].binary && d[1].ranges.is_empty());
        assert_eq!((d[3].added, d[3].ranges.clone()), (1, vec![(1, 1)]));
    }

    #[test]
    fn log_records() {
        let out = b"\x1eabc123\x1fFix: save orders\n\0src/a.rs\0src/b.rs\0\x1edef456\x1fInitial\n\0README.md\0\x1enot-hex\x1fx\0";
        let l = log(out);
        assert_eq!(l.len(), 2);
        assert_eq!(l[0].hash, "abc123");
        assert_eq!(l[0].subject, "Fix: save orders");
        assert_eq!(l[0].paths, ["src/a.rs", "src/b.rs"]);
        assert_eq!(l[1].paths, ["README.md"]);
    }
}
