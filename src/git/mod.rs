//! Read-only access to Git through the `git` executable (ADR-0006, FR-GIT).
//!
//! Every call uses a fixed argument list, a hardened environment, a timeout
//! and an output cap. Output is parsed defensively: malformed records are
//! skipped, never trusted.

mod parse;

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub use parse::{Branch, Commit, FileDiff, FileStatus, Status};

/// Default time limit for one `git` invocation.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(10);
/// Largest output read from one invocation; more is an error.
const OUTPUT_CAP: usize = 64 * 1024 * 1024;

/// Why Git signals are not available.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unavailable {
    /// `git` is not installed or cannot be started.
    NotInstalled,
    /// The workspace root is not inside a work tree (or Git refuses it, for
    /// example because of `safe.directory`).
    NotARepository,
    /// A command exceeded the time limit.
    Timeout { command: String },
    /// A command failed or produced output that could not be used. `detail`
    /// is Git's first error line; it may contain absolute paths, so it is not
    /// part of [`Unavailable::message`].
    Failed { command: String, detail: String },
}

impl Unavailable {
    pub fn message(&self) -> String {
        match self {
            Unavailable::NotInstalled => "git is not installed or not on PATH".into(),
            Unavailable::NotARepository => "the workspace root is not inside a git work tree, \
                 or git refuses it (see safe.directory)"
                .into(),
            Unavailable::Timeout { command } => {
                format!("git {command} exceeded the time limit")
            }
            Unavailable::Failed { command, .. } => format!("git {command} failed"),
        }
    }
}

/// A work tree, seen from the workspace root.
#[derive(Debug, Clone)]
pub struct Git {
    root: PathBuf,
    /// The workspace root relative to the top of the work tree, with `/` and a
    /// trailing `/`, or empty when they are the same.
    prefix: String,
    timeout: Duration,
}

/// What a diff compares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// Index against `HEAD` (`--cached`).
    Staged,
    /// Work tree against the index.
    Unstaged,
    /// Work tree against `HEAD`: staged and unstaged together.
    Head,
}

impl Git {
    /// Open the work tree that contains `root`: the nearest ancestor with a
    /// `.git` entry, as Git's own discovery finds it. Found without starting
    /// `git` (each start costs 100–250 ms on Windows); a directory Git then
    /// refuses (for example through `safe.directory`) fails on first use.
    pub fn open(root: &Path, timeout: Duration) -> Result<Git, Unavailable> {
        let top = root
            .ancestors()
            .find(|dir| std::fs::symlink_metadata(dir.join(".git")).is_ok())
            .ok_or(Unavailable::NotARepository)?;
        let rel = root
            .strip_prefix(top)
            .map_err(|_| Unavailable::NotARepository)?;
        let mut prefix = String::new();
        for component in rel.components() {
            if let std::path::Component::Normal(name) = component {
                prefix.push_str(&name.to_string_lossy());
                prefix.push('/');
            }
        }
        Ok(Git {
            root: root.to_path_buf(),
            prefix,
            timeout,
        })
    }

    /// `git status --porcelain=v2 --branch`, limited to the workspace root.
    pub fn status(&self) -> Result<Status, Unavailable> {
        let out = self
            .run(&[
                "status",
                "--porcelain=v2",
                "-z",
                "--branch",
                "--untracked-files=all",
                "--ignore-submodules=dirty",
                "--",
                ".",
            ])
            .map_err(|e| match e {
                // Status is the first command: a refusal means the directory
                // is not a usable work tree.
                Unavailable::Failed { .. } => Unavailable::NotARepository,
                other => other,
            })?;
        let mut status = parse::status(&out);
        self.relativize(&mut status.files, |f| &mut f.path);
        for f in &mut status.files {
            if let Some(from) = &mut f.from {
                *from = self.strip(from).unwrap_or_else(|| from.clone());
            }
        }
        Ok(status)
    }

    /// Changed line ranges and line counts per file. One `git diff -U0`
    /// gives both.
    pub fn diff(&self, side: Side) -> Result<Vec<FileDiff>, Unavailable> {
        let mut args = vec![
            "diff",
            "-U0",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "--no-renames",
            "--src-prefix=a/",
            "--dst-prefix=b/",
        ];
        match side {
            Side::Staged => args.push("--cached"),
            Side::Unstaged => {}
            Side::Head => args.extend(["HEAD"]),
        }
        args.extend(["--", "."]);
        let out = self.run(&args)?;
        let mut files = parse::diff(&out);
        self.relativize(&mut files, |f| &mut f.path);
        Ok(files)
    }

    /// The last `n` commits reachable from `HEAD`, or those in `since..HEAD`.
    pub fn log(&self, n: usize, since: Option<&str>) -> Result<Vec<Commit>, Unavailable> {
        let count = format!("-n{n}");
        let range = since.map(|rev| format!("{rev}..HEAD"));
        let mut args = vec![
            "log",
            count.as_str(),
            "-z",
            "--name-only",
            "--no-renames",
            "--format=%x1e%h%x1f%s",
        ];
        if let Some(range) = &range {
            args.push("--end-of-options");
            args.push(range);
        }
        args.extend(["--", "."]);
        let out = self.run(&args)?;
        let mut commits = parse::log(&out);
        for c in &mut commits {
            c.paths = c.paths.iter().filter_map(|p| self.strip(p)).collect();
        }
        Ok(commits)
    }

    /// Keep only paths under the workspace root, relative to it.
    fn relativize<T>(&self, items: &mut Vec<T>, path: impl Fn(&mut T) -> &mut String) {
        items.retain_mut(|item| {
            let p = path(item);
            match self.strip(p) {
                Some(rel) => {
                    *p = rel;
                    true
                }
                None => false,
            }
        });
    }

    fn strip(&self, path: &str) -> Option<String> {
        let rel = path.strip_prefix(self.prefix.as_str())?;
        (!rel.is_empty()).then(|| rel.to_string())
    }

    /// Run one read-only `git` command in the workspace root.
    fn run(&self, args: &[&str]) -> Result<Vec<u8>, Unavailable> {
        let mut cmd = Command::new("git");
        cmd.arg("-C")
            .arg(&self.root)
            .args([
                "--no-pager",
                "--no-optional-locks",
                "-c",
                "core.fsmonitor=false",
                "-c",
                "core.quotePath=false",
                "-c",
                "core.pager=cat",
                "-c",
                "diff.external=",
                "-c",
                "color.ui=false",
                "-c",
                "log.showSignature=false",
                "-c",
                "core.abbrev=12",
                "-c",
                "diff.relative=false",
                "-c",
                "status.relativePaths=false",
            ])
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_OPTIONAL_LOCKS", "0")
            .env("LC_ALL", "C");
        // The repository is chosen by the workspace root, never by the caller's
        // environment.
        for var in [
            "GIT_DIR",
            "GIT_WORK_TREE",
            "GIT_INDEX_FILE",
            "GIT_OBJECT_DIRECTORY",
            "GIT_ALTERNATE_OBJECT_DIRECTORIES",
            "GIT_CEILING_DIRECTORIES",
            "GIT_NAMESPACE",
            "GIT_CONFIG_PARAMETERS",
            "GIT_CONFIG_COUNT",
            "GIT_EXTERNAL_DIFF",
            "GIT_PAGER",
            "PAGER",
        ] {
            cmd.env_remove(var);
        }
        let mut child = cmd.spawn().map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => Unavailable::NotInstalled,
            _ => Unavailable::Failed {
                command: "git".into(),
                detail: format!("cannot start git: {e}"),
            },
        })?;
        let name = args.first().copied().unwrap_or("git").to_string();
        let failed = |detail: String| Unavailable::Failed {
            command: name.clone(),
            detail,
        };
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        let reader = std::thread::spawn(move || read_capped(stdout, OUTPUT_CAP));
        let err_reader = std::thread::spawn(move || read_capped(stderr, 64 * 1024));
        let started = Instant::now();
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if started.elapsed() >= self.timeout => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(Unavailable::Timeout { command: name });
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(2)),
                Err(e) => return Err(failed(e.to_string())),
            }
        };
        let out = reader
            .join()
            .map_err(|_| failed("reader panicked".into()))?;
        let err = err_reader
            .join()
            .unwrap_or(Ok(Vec::new()))
            .unwrap_or_default();
        let out = out.map_err(failed)?;
        if !status.success() {
            let first = String::from_utf8_lossy(&err)
                .lines()
                .find(|l| !l.trim().is_empty())
                .unwrap_or("non-zero exit status")
                .trim()
                .to_string();
            return Err(failed(first));
        }
        Ok(out)
    }
}

fn read_capped<R: Read>(source: Option<R>, cap: usize) -> Result<Vec<u8>, String> {
    let Some(source) = source else {
        return Ok(Vec::new());
    };
    let mut buf = Vec::new();
    let mut limited = source.take(cap as u64 + 1);
    limited
        .read_to_end(&mut buf)
        .map_err(|e| format!("read failed: {e}"))?;
    if buf.len() > cap {
        // Drain the rest so the child does not block on a full pipe.
        let _ = std::io::copy(&mut limited.into_inner(), &mut std::io::sink());
        return Err(format!("output larger than {cap} bytes"));
    }
    Ok(buf)
}
