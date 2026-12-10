//! Enforces the module dependency rules (ADR-0001, ARCHITECTURE §4).
//!
//! Every top-level module of `src/` must be listed here with the modules it may
//! import through `crate::`. A new module or a new edge fails this test until
//! the table (and the architecture document) is updated on purpose.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const ALLOWED: &[(&str, &[&str])] = &[
    ("error", &[]),
    ("limits", &["error"]),
    ("output", &["error", "limits"]),
    ("workspace", &["error", "limits"]),
    ("project", &["workspace"]),
    ("lang", &["error"]),
    ("git", &[]),
    ("index", &["error", "lang", "workspace"]),
    ("rank", &["error", "index", "lang"]),
    (
        "app",
        &[
            "error",
            "git",
            "index",
            "lang",
            "limits",
            "output",
            "project",
            "rank",
            "workspace",
        ],
    ),
    ("cli", &["app", "error", "output"]),
];

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("read dir") {
        let path = entry.expect("entry").path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            out.push(path);
        }
    }
}

/// Top-level module a file belongs to, or `None` for crate-root files.
fn module_of(src: &Path, file: &Path) -> Option<String> {
    let rel = file.strip_prefix(src).ok()?;
    let first = rel.components().next()?.as_os_str().to_str()?.to_string();
    match first.as_str() {
        "lib.rs" | "main.rs" => None,
        name => Some(name.trim_end_matches(".rs").to_string()),
    }
}

/// The source with comments and string and character literals blanked out,
/// so that `crate::` inside test data or documentation is not an import.
fn code_only(text: &str) -> String {
    let b = text.as_bytes();
    let ident = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
    let mut out = Vec::with_capacity(b.len());
    let blank = |out: &mut Vec<u8>, bytes: &[u8]| {
        out.extend(bytes.iter().map(|&c| if c == b'\n' { b'\n' } else { b' ' }));
    };
    let mut i = 0;
    while i < b.len() {
        let rest = &b[i..];
        let end = if rest.starts_with(b"//") {
            rest.iter().position(|&c| c == b'\n').unwrap_or(rest.len())
        } else if rest.starts_with(b"/*") {
            let mut depth = 0;
            let mut j = 0;
            while j < rest.len() {
                if rest[j..].starts_with(b"/*") {
                    depth += 1;
                    j += 2;
                } else if rest[j..].starts_with(b"*/") {
                    depth -= 1;
                    j += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    j += 1;
                }
            }
            j
        } else if rest[0] == b'r' && (i == 0 || !ident(b[i - 1])) && {
            let hashes = rest[1..].iter().take_while(|&&c| c == b'#').count();
            rest.get(1 + hashes) == Some(&b'"')
        } {
            let hashes = rest[1..].iter().take_while(|&&c| c == b'#').count();
            let mut close = vec![b'"'];
            close.extend(std::iter::repeat_n(b'#', hashes));
            let body = 2 + hashes;
            rest[body..]
                .windows(close.len())
                .position(|w| w == close.as_slice())
                .map_or(rest.len(), |p| body + p + close.len())
        } else if rest[0] == b'"' {
            let mut j = 1;
            while j < rest.len() && rest[j] != b'"' {
                j += if rest[j] == b'\\' { 2 } else { 1 };
            }
            (j + 1).min(rest.len())
        } else if rest[0] == b'\'' && rest.get(1) == Some(&b'\\') {
            rest[2..]
                .iter()
                .position(|&c| c == b'\'')
                .map_or(1, |p| p + 3)
        } else if rest[0] == b'\'' {
            // A character literal closes within one UTF-8 character; a lifetime does not.
            rest.iter()
                .skip(2)
                .take(4)
                .position(|&c| c == b'\'')
                .map_or(0, |p| p + 3)
        } else {
            0
        };
        if end == 0 {
            out.push(rest[0]);
            i += 1;
        } else {
            blank(&mut out, &rest[..end]);
            i += end;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn crate_imports(text: &str) -> BTreeSet<String> {
    let text = &code_only(text);
    let mut found = BTreeSet::new();
    for (i, _) in text.match_indices("crate::") {
        let before = text[..i].chars().last();
        if before.is_some_and(|c| c.is_alphanumeric() || c == '_') {
            continue; // e.g. `some_crate::`
        }
        let rest = &text[i + "crate::".len()..];
        match rest.strip_prefix('{') {
            // `use crate::{a::X, b, c::{d, e}};`: every top-level segment names a module or item.
            Some(group) => top_level_segments(group)
                .into_iter()
                .for_each(|s| insert_module(&mut found, leading_ident(s))),
            None => insert_module(&mut found, leading_ident(rest)),
        }
    }
    found
}

/// Split the inside of a `{...}` use group at top-level commas, up to its closing brace.
fn top_level_segments(group: &str) -> Vec<&str> {
    let mut segments = Vec::new();
    let (mut depth, mut start) = (0usize, 0usize);
    for (i, c) in group.char_indices() {
        match c {
            '{' => depth += 1,
            '}' if depth == 0 => {
                segments.push(&group[start..i]);
                return segments;
            }
            '}' => depth -= 1,
            ',' if depth == 0 => {
                segments.push(&group[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    segments
}

fn leading_ident(s: &str) -> &str {
    let s = s.trim_start();
    let end = s
        .find(|c: char| !(c.is_alphanumeric() || c == '_'))
        .unwrap_or(s.len());
    &s[..end]
}

/// Record `name` if it is a module path segment. `crate::VERSION` and other
/// root items (types, constants) start with an uppercase letter.
fn insert_module(found: &mut BTreeSet<String>, name: &str) {
    if name.starts_with(|c: char| c.is_ascii_lowercase()) && name != "self" {
        found.insert(name.to_string());
    }
}

#[test]
fn modules_only_import_allowed_modules() {
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    rust_files(&src, &mut files);
    let mut violations = Vec::new();
    for file in &files {
        let Some(module) = module_of(&src, file) else {
            continue;
        };
        let Some((_, allowed)) = ALLOWED.iter().find(|(m, _)| *m == module) else {
            violations.push(format!(
                "module `{module}` is not listed in tests/architecture.rs"
            ));
            continue;
        };
        let text = std::fs::read_to_string(file).expect("read source");
        for import in crate_imports(&text) {
            if import != module && !allowed.contains(&import.as_str()) {
                violations.push(format!(
                    "{}: `{module}` may not import `{import}`",
                    file.display()
                ));
            }
        }
    }
    assert!(violations.is_empty(), "{violations:#?}");
}

#[test]
fn import_scanner_detects_edges() {
    let found = crate_imports("use crate::limits::X; use other_crate::y; crate::VERSION; super::z");
    assert_eq!(found.into_iter().collect::<Vec<_>>(), ["limits"]);
    let grouped = crate_imports(
        "use crate::{
    error::Error,
    limits::{Limits, estimate_tokens},
    output, VERSION,
};",
    );
    assert_eq!(
        grouped.into_iter().collect::<Vec<_>>(),
        ["error", "limits", "output"]
    );
}

#[test]
fn scanner_ignores_comments_and_literals() {
    let src = concat!(
        "use crate::error::Error;\n",
        "// use crate::cli::run;\n",
        "/* crate::app /* nested */ crate::output */\n",
        "const A: &str = \"use crate::index::x\";\n",
        "const B: &str = r#\"crate::lang \"quoted\" \"#;\n",
        "fn f<'a>(x: &'a str) -> char { let _ = '\"'; 'x' }\n",
        "use crate::{limits::Limits, workspace};\n",
    );
    let found: Vec<String> = crate_imports(src).into_iter().collect();
    assert_eq!(found, ["error", "limits", "workspace"]);
}
