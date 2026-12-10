//! Fixture repository W: hostile and awkward paths (ADR-0009, FR-WS-*, FR-SEC-1..4).
//!
//! The fixture is built in a fresh temporary directory by each test, so no
//! secret-looking files are committed. Link cases are created where the OS
//! allows it: junctions on Windows (no privilege needed), symbolic links on
//! Unix and on Windows with Developer Mode. Unavailable cases are reported on
//! stderr and skipped, never silently passed.

use std::fs;
use std::path::{Path, PathBuf};

use rost::limits::{CommandKind, LimitRequest, Limits};
use rost::workspace::{Content, Root, Workspace};

struct Fixture {
    dir: PathBuf,
}

impl Fixture {
    fn new(name: &str) -> Fixture {
        let dir = std::env::temp_dir().join(format!("rost-w-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create fixture dir");
        Fixture { dir }
    }

    fn file(&self, rel: &str, content: &[u8]) -> &Fixture {
        let path = self.dir.join(rel);
        fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        fs::write(path, content).expect("write fixture file");
        self
    }

    fn path(&self, rel: &str) -> PathBuf {
        self.dir.join(rel)
    }

    fn workspace(&self, max_file_bytes: Option<u64>) -> Workspace {
        let req = LimitRequest {
            max_file_bytes,
            threads: Some(4),
            ..LimitRequest::default()
        };
        let limits = Limits::resolve(CommandKind::Inspect, &req, 4).expect("limits");
        Workspace::open(Root::at(&self.dir).expect("root"), &limits)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

/// Make a directory link at `link` pointing to `target`. Returns false if the OS refuses.
fn dir_link(target: &Path, link: &Path) -> bool {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, link).is_ok()
    }
    #[cfg(windows)]
    {
        std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .output()
            .is_ok_and(|o| o.status.success())
    }
}

/// Directory symbolic link (not a junction). Needs Developer Mode on Windows.
fn dir_symlink(target: &Path, link: &Path) -> bool {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, link).is_ok()
    }
    #[cfg(windows)]
    {
        std::os::windows::fs::symlink_dir(target, link).is_ok()
    }
}

fn paths(ws: &Workspace) -> Vec<String> {
    ws.walk().files.iter().map(|f| f.rel.to_string()).collect()
}

fn standard_fixture(name: &str) -> Fixture {
    let f = Fixture::new(name);
    f.file("src/main.rs", b"fn main() {}\n")
        .file("src/lib.rs", b"pub fn lib() {}\n")
        .file("README.md", b"# fixture\n")
        .file(".gitignore", b"ignored_by_git.txt\n/generated/\n")
        .file(".ignore", b"ignored_by_dot_ignore.txt\n")
        .file(".rostignore", b"ignored_by_rost.txt\n")
        .file("ignored_by_git.txt", b"x")
        .file("ignored_by_dot_ignore.txt", b"x")
        .file("ignored_by_rost.txt", b"x")
        .file("generated/out.rs", b"x")
        .file("node_modules/pkg/index.js", b"x")
        .file("Target/debug/x.rs", b"x")
        .file("web/dist/app.js", b"x")
        .file(".github/workflows/ci.yml", b"on: push\n")
        .file(".env", b"FAKE_SECRET=1\n")
        .file(".env.example", b"FAKE_SECRET=\n")
        .file("config/prod.env", b"FAKE=1\n")
        .file("certs/server.pem", b"-----BEGIN FAKE-----\n")
        .file(".ssh/config", b"Host x\n")
        .file("secrets.yaml", b"k: v\n");
    f
}

#[test]
fn walk_applies_ignore_rules_skip_dirs_and_deny_list() {
    let f = standard_fixture("walk");
    let ws = f.workspace(None);
    let walk = ws.walk();
    let got: Vec<String> = walk.files.iter().map(|e| e.rel.to_string()).collect();
    assert_eq!(
        got,
        [
            ".env.example",
            ".github/workflows/ci.yml",
            ".gitignore",
            ".ignore",
            ".rostignore",
            "README.md",
            "src/lib.rs",
            "src/main.rs",
        ]
    );
    assert_eq!(
        walk.sensitive, 5,
        ".env, prod.env, server.pem, .ssh/config, secrets.yaml"
    );
    assert_eq!((walk.too_large, walk.links, walk.issue_count), (0, 0, 0));
}

#[test]
fn walk_is_deterministic_across_thread_counts() {
    let f = standard_fixture("threads");
    for i in 0..40 {
        f.file(&format!("many/dir{}/file{i:02}.rs", i % 7), b"x");
    }
    let make = |threads: usize| {
        let req = LimitRequest {
            threads: Some(threads),
            ..LimitRequest::default()
        };
        let limits = Limits::resolve(CommandKind::Inspect, &req, threads).expect("limits");
        let ws = Workspace::open(Root::at(&f.dir).expect("root"), &limits);
        paths(&ws)
    };
    assert_eq!(make(1), make(8));
}

#[test]
fn size_and_binary_checks() {
    let f = Fixture::new("size");
    f.file("small.txt", b"hello")
        .file("big.txt", &vec![b'a'; 2048])
        .file("bin.dat", b"abc\0def");
    let ws = f.workspace(Some(1024));
    let walk = ws.walk();
    assert_eq!(walk.too_large, 1);
    let by_name = |n: &str| {
        walk.files
            .iter()
            .find(|e| e.rel.as_str() == n)
            .expect("entry")
            .clone()
    };
    assert_eq!(
        ws.read(&by_name("small.txt")).expect("read"),
        Content::Text(b"hello".to_vec())
    );
    assert_eq!(ws.read(&by_name("bin.dat")).expect("read"), Content::Binary);

    // A file that grows past the cap after the walk is still refused.
    let small = by_name("small.txt");
    f.file("small.txt", &vec![b'b'; 4096]);
    assert_eq!(ws.read(&small).expect("read"), Content::TooLarge);
}

#[test]
fn binary_detection_only_looks_at_the_first_8_kib() {
    let f = Fixture::new("sniff");
    let mut late_nul = vec![b'a'; 9000];
    late_nul[8500] = 0;
    let mut early_nul = vec![b'a'; 9000];
    early_nul[8191] = 0;
    f.file("late.txt", &late_nul).file("early.txt", &early_nul);
    let ws = f.workspace(None);
    let late = ws.resolve_file("late.txt").expect("resolve");
    let early = ws.resolve_file("early.txt").expect("resolve");
    assert!(matches!(ws.read(&late).expect("read"), Content::Text(_)));
    assert_eq!(ws.read(&early).expect("read"), Content::Binary);
}

#[test]
fn resolve_file_containment() {
    let f = standard_fixture("resolve");
    let outside = Fixture::new("resolve-outside");
    outside.file("secret.txt", b"outside");
    let ws = f.workspace(None);

    assert_eq!(
        ws.resolve_file("src/main.rs").expect("ok").rel.as_str(),
        "src/main.rs"
    );
    assert_eq!(
        ws.resolve_file("./src/../src/main.rs")
            .expect("ok")
            .rel
            .as_str(),
        "src/main.rs"
    );
    assert_eq!(
        ws.resolve_file("ignored_by_git.txt")
            .expect("ignored files may be named")
            .rel
            .as_str(),
        "ignored_by_git.txt"
    );

    let code = |arg: &str| ws.resolve_file(arg).map(|_| ()).expect_err(arg).code();
    assert_eq!(code("../x"), "path_outside_root");
    assert_eq!(code("src/../../x"), "path_outside_root");
    let outside_abs = outside.path("secret.txt");
    assert_eq!(
        code(outside_abs.to_str().expect("utf-8 temp path")),
        "path_outside_root"
    );
    assert_eq!(code(".env"), "sensitive_path");
    // The deny-list is checked by name before the filesystem is touched, and
    // case-insensitively everywhere: `.ENV` is refused even where it does not
    // exist, so the answer never reveals whether a sensitive file is present.
    assert_eq!(code(".ENV"), "sensitive_path");
    assert_eq!(code(".ssh/config"), "sensitive_path");
    assert_eq!(code("nope.rs"), "not_found");
    assert_eq!(code("src"), "usage");
    assert_eq!(code(""), "usage");

    // An absolute path inside the root is accepted.
    let inside_abs = f.path("src/lib.rs");
    assert_eq!(
        ws.resolve_file(inside_abs.to_str().expect("utf-8"))
            .expect("ok")
            .rel
            .as_str(),
        "src/lib.rs"
    );
}

#[test]
fn links_are_not_followed_by_walk_or_resolve() {
    let f = standard_fixture("links");
    let outside = Fixture::new("links-outside");
    outside.file("leak.rs", b"pub fn leak() {}\n");
    if !dir_link(&outside.dir, &f.path("escape")) {
        eprintln!("SKIPPED: could not create a directory link (junction/symlink)");
        return;
    }
    // A link to a directory inside the root is not followed either.
    let inner = dir_link(&f.path("src"), &f.path("src_alias"));

    let ws = f.workspace(None);
    let walk = ws.walk();
    assert!(
        walk.files
            .iter()
            .all(|e| !e.rel.as_str().starts_with("escape"))
    );
    assert!(
        walk.files
            .iter()
            .all(|e| !e.rel.as_str().starts_with("src_alias"))
    );
    assert_eq!(walk.links, 1 + usize::from(inner));

    let err = ws
        .resolve_file("escape/leak.rs")
        .expect_err("must not follow");
    assert_eq!(err.code(), "link_not_followed");
    if inner {
        assert_eq!(
            ws.resolve_file("src_alias/main.rs")
                .expect_err("link")
                .code(),
            "link_not_followed"
        );
    }
}

#[test]
fn directory_symlinks_are_not_followed() {
    let f = standard_fixture("symlinks");
    let outside = Fixture::new("symlinks-outside");
    outside.file("leak.rs", b"x");
    if !dir_symlink(&outside.dir, &f.path("escape")) {
        eprintln!("SKIPPED: directory symlinks need Developer Mode or admin rights on Windows");
        return;
    }
    let ws = f.workspace(None);
    let walk = ws.walk();
    assert_eq!(walk.links, 1);
    assert!(
        walk.files
            .iter()
            .all(|e| !e.rel.as_str().starts_with("escape"))
    );
    assert_eq!(
        ws.resolve_file("escape/leak.rs").expect_err("link").code(),
        "link_not_followed"
    );
    // Through the absolute path, the canonical target is outside the root.
    let abs = f.path("escape").join("leak.rs");
    assert_eq!(
        ws.resolve_file(abs.to_str().expect("utf-8"))
            .expect_err("outside")
            .code(),
        "path_outside_root"
    );
}

#[test]
fn awkward_names_walk_and_read() {
    let f = Fixture::new("names");
    f.file("caf\u{e9}.rs", b"nfc")
        .file("cafe\u{301}.rs", b"nfd");
    let deep: String = (0..12)
        .map(|i| format!("directory_level_{i:02}/"))
        .collect();
    f.file(
        &format!("{deep}deep_file_name_to_pass_260_characters.rs"),
        b"deep",
    );
    // Some filesystems (APFS by default, HFS+) treat NFC and NFD names as the
    // same file. Check what this one does instead of assuming.
    let distinct = fs::read_dir(&f.dir).expect("read_dir").count() == 3;
    if !distinct {
        eprintln!("SKIPPED: this filesystem merges NFC and NFD names");
    }
    let ws = f.workspace(None);
    let walk = ws.walk();
    assert_eq!(
        walk.files.len(),
        if distinct { 3 } else { 2 },
        "{:?}",
        paths(&ws)
    );
    for e in &walk.files {
        let Content::Text(bytes) = ws.read(e).expect("read") else {
            panic!("text expected")
        };
        if !distinct && e.rel.as_str().starts_with("caf") {
            continue;
        }
        let expected: &[u8] = if e.rel.as_str() == "caf\u{e9}.rs" {
            b"nfc"
        } else if e.rel.as_str() == "cafe\u{301}.rs" {
            b"nfd"
        } else {
            b"deep"
        };
        assert_eq!(bytes, expected, "{}", e.rel);
    }
    assert!(walk.files.iter().any(|e| e.rel.as_str().len() > 260));
}

#[test]
fn root_resolution_order() {
    let f = Fixture::new("root");
    f.file("repo/.git/HEAD", b"ref: refs/heads/main\n")
        .file("repo/sub/dir/x.rs", b"x")
        .file("other/y.rs", b"y");
    let cwd = f.path("repo/sub/dir");
    let canon = |p: &str| fs::canonicalize(f.path(p)).expect("canonicalize");

    let r = Root::resolve(None, None, &cwd).expect("git ancestor");
    assert_eq!(r.path(), canon("repo"));
    let r = Root::resolve(None, Some(f.path("other").into_os_string()), &cwd).expect("env");
    assert_eq!(r.path(), canon("other"));
    let r = Root::resolve(
        Some(Path::new("..")),
        Some(f.path("other").into_os_string()),
        &cwd,
    )
    .expect("explicit wins");
    assert_eq!(r.path(), canon("repo/sub"));
    let r = Root::resolve(None, Some(Default::default()), &cwd).expect("empty env ignored");
    assert_eq!(r.path(), canon("repo"));
    assert_eq!(
        Root::resolve(Some(Path::new("missing")), None, &cwd)
            .expect_err("missing")
            .code(),
        "not_found"
    );
    assert_eq!(
        Root::at(&f.path("other/y.rs")).expect_err("file").code(),
        "usage"
    );
}

#[test]
fn walk_does_not_write_to_the_workspace() {
    let f = standard_fixture("readonly");
    let before = snapshot(&f.dir);
    let ws = f.workspace(None);
    for e in ws.walk().files {
        let _ = ws.read(&e);
    }
    assert_eq!(
        snapshot(&f.dir),
        before,
        "FR-SEC-7: ROST writes no files in the workspace"
    );
}

fn snapshot(dir: &Path) -> Vec<(PathBuf, u64)> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in fs::read_dir(&d).expect("read_dir") {
            let e = e.expect("entry");
            let meta = fs::symlink_metadata(e.path()).expect("meta");
            if meta.is_dir() {
                stack.push(e.path());
            }
            out.push((e.path(), meta.len()));
        }
    }
    out.sort();
    out
}

#[test]
fn hostile_path_forms_are_refused_without_touching_them() {
    let f = standard_fixture("hostile");
    let ws = f.workspace(None);
    let code = |arg: &str| ws.resolve_file(arg).map(|_| ()).expect_err(arg).code();
    // Lexical sensitive check: refused by name, even for files that do not exist.
    assert_eq!(code("missing/.env.local"), "sensitive_path");
    if cfg!(windows) {
        // UNC and device paths are refused before any filesystem call (no SMB contact).
        assert_eq!(
            code(r"\\nonexistent.invalid\share\x.rs"),
            "path_outside_root"
        );
        assert_eq!(
            code(r"\\?\UNC\nonexistent.invalid\share\x.rs"),
            "path_outside_root"
        );
        assert_eq!(code(r"\\.\PhysicalDrive0"), "path_outside_root");
        assert_eq!(code(r"\\?\GLOBALROOT\Device\Null"), "path_outside_root");
        // NT object path: the `C:` component is refused like a stream name.
        assert_eq!(code(r"\??\C:\Windows\win.ini"), "usage");
        assert_eq!(code("C:foo.rs"), "path_outside_root");
        assert_eq!(code(r"\src\main.rs"), "path_outside_root");
        // NTFS alternate data streams never reach the filesystem.
        assert_eq!(code(".env::$DATA"), "usage");
        assert_eq!(code("secrets.yaml:x"), "usage");
        assert_eq!(code("src/main.rs::$DATA"), "usage");
        assert_eq!(
            Root::at(Path::new(r"\\nonexistent.invalid\share"))
                .expect_err("unc root")
                .code(),
            "usage"
        );
    }
}

#[cfg(unix)]
#[test]
fn file_symlinks_are_not_followed() {
    let f = standard_fixture("filelink");
    let outside = Fixture::new("filelink-outside");
    outside.file("leak.rs", b"x");
    std::os::unix::fs::symlink(outside.path("leak.rs"), f.path("src/leak.rs")).expect("symlink");
    let ws = f.workspace(None);
    let walk = ws.walk();
    assert_eq!(walk.links, 1);
    assert!(walk.files.iter().all(|e| e.rel.as_str() != "src/leak.rs"));
    assert_eq!(
        ws.resolve_file("src/leak.rs").expect_err("link").code(),
        "link_not_followed"
    );
}

#[test]
fn git_file_is_never_listed() {
    let f = Fixture::new("gitfile");
    f.file(".git", b"gitdir: /absolute/path/.git/worktrees/x\n")
        .file("a.rs", b"x");
    let ws = f.workspace(None);
    let walk = ws.walk();
    assert_eq!(paths(&ws), ["a.rs"]);
    assert_eq!(walk.sensitive, 1);
}

/// Walk speed on a real corpus. Run in release mode:
/// `ROST_WALK_CORPUS=spikes/corpora/django cargo test --release --test workspace -- --ignored --nocapture`
#[test]
#[ignore = "needs a corpus; run manually"]
fn walk_speed_on_corpus() {
    let Some(dir) = std::env::var_os("ROST_WALK_CORPUS") else {
        eprintln!("SKIPPED: set ROST_WALK_CORPUS");
        return;
    };
    let req = LimitRequest {
        threads: Some(8),
        ..LimitRequest::default()
    };
    let limits = Limits::resolve(CommandKind::Inspect, &req, 8).expect("limits");
    let ws = Workspace::open(Root::at(Path::new(&dir)).expect("root"), &limits);
    for run in 0..3 {
        let start = std::time::Instant::now();
        let walk = ws.walk();
        eprintln!(
            "run {run}: files={} sensitive={} too_large={} links={} ms={}",
            walk.files.len(),
            walk.sensitive,
            walk.too_large,
            walk.links,
            start.elapsed().as_millis()
        );
    }
}

/// False-positive probe for secret redaction on a real corpus: counts matches
/// by kind over every readable file. Run manually:
/// `ROST_WALK_CORPUS=spikes/corpora/django cargo test --release --test workspace -- --ignored --nocapture redaction_probe`
#[test]
#[ignore = "needs a corpus; run manually"]
fn redaction_probe_on_corpus() {
    let Some(dir) = std::env::var_os("ROST_WALK_CORPUS") else {
        eprintln!("SKIPPED: set ROST_WALK_CORPUS");
        return;
    };
    let limits =
        Limits::resolve(CommandKind::Inspect, &LimitRequest::default(), 8).expect("limits");
    let ws = Workspace::open(Root::at(Path::new(&dir)).expect("root"), &limits);
    let mut files_with_matches = Vec::new();
    let mut total = 0;
    for entry in ws.walk().files {
        if let Ok(Content::Text(bytes)) = ws.read(&entry) {
            let started = std::time::Instant::now();
            let (_, n) = rost::output::redact(&String::from_utf8_lossy(&bytes));
            let ms = started.elapsed().as_millis();
            if ms > 50 {
                eprintln!("  SLOW {} {ms} ms ({} bytes)", entry.rel, bytes.len());
            }
            if n > 0 {
                total += n;
                files_with_matches.push(format!("{} ({n})", entry.rel));
            }
        }
    }
    eprintln!("matches={total} files={}", files_with_matches.len());
    for f in files_with_matches.iter().take(30) {
        eprintln!("  {f}");
    }
}

/// Full, unfiltered index over a corpus (the `context` path). Run manually:
/// `ROST_WALK_CORPUS=spikes/corpora/rust cargo test --release --test workspace -- --ignored --nocapture full_index_probe`
#[test]
#[ignore = "needs a corpus; run manually"]
fn full_index_probe() {
    let Some(dir) = std::env::var_os("ROST_WALK_CORPUS") else {
        eprintln!("SKIPPED: set ROST_WALK_CORPUS");
        return;
    };
    let limits =
        Limits::resolve(CommandKind::Context, &LimitRequest::default(), 8).expect("limits");
    let ws = Workspace::open(Root::at(Path::new(&dir)).expect("root"), &limits);
    let started = std::time::Instant::now();
    let walk = ws.walk();
    let walk_ms = started.elapsed().as_millis();
    let index = rost::index::build(
        &ws,
        &walk,
        None,
        rost::lang::Mode::References,
        limits.threads,
    );
    let defs: usize = index.files.iter().map(|f| f.symbols.symbols.len()).sum();
    let refs: usize = index.files.iter().map(|f| f.symbols.references.len()).sum();
    eprintln!(
        "files={} parsed={} defs={defs} refs={refs} walk_ms={walk_ms} total_ms={}",
        walk.files.len(),
        index.files.len(),
        started.elapsed().as_millis()
    );
    if std::env::var_os("ROST_PROBE_HOLD").is_some() {
        std::thread::sleep(std::time::Duration::from_secs(3));
    }
}
