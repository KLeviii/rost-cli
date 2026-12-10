//! `rost inspect` (FR-IN-1..8).

use std::time::Instant;

use serde::Serialize;

use super::RootRequest;
use crate::error::Error;
use crate::limits::{CommandKind, LimitRequest, Limits};
use crate::output::{Candidate, Document, Excluded, Warning};
use crate::project::{self, Fact};
use crate::workspace::{Root, Workspace};

/// Schema identifier of the result document.
pub const SCHEMA: &str = "rost.inspect/1";
/// Default and maximum depth of the directory map (FR-IN-8).
pub const DEFAULT_DEPTH: usize = 2;
pub const MAX_DEPTH: usize = 8;

#[derive(Debug, Clone)]
pub struct InspectRequest {
    pub root: RootRequest,
    pub limits: LimitRequest,
    pub depth: usize,
    /// Add timings (non-deterministic output).
    pub stats: bool,
    pub available_threads: usize,
}

#[derive(Serialize)]
struct Header {
    root: &'static str,
    depth: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    stats: Option<Stats>,
}

#[derive(Serialize)]
struct Stats {
    files: usize,
    walk_ms: u128,
    total_ms: u128,
}

pub fn inspect(req: &InspectRequest) -> Result<String, Error> {
    let started = Instant::now();
    if req.depth == 0 || req.depth > MAX_DEPTH {
        return Err(Error::Usage(format!(
            "--depth must be between 1 and {MAX_DEPTH}"
        )));
    }
    let limits = Limits::resolve(CommandKind::Inspect, &req.limits, req.available_threads)?;
    let root = Root::resolve(
        req.root.explicit.as_deref(),
        req.root.env.clone(),
        &req.root.cwd,
    )?;
    let ws = Workspace::open(root, &limits);

    let walk = ws.walk();
    let walk_ms = started.elapsed().as_millis();
    let info = project::inspect(&ws, &walk, req.depth);

    let mut candidates = Vec::with_capacity(info.facts.len());
    for fact in &info.facts {
        candidates.push(Candidate::new(fact, reduced(fact).as_ref())?);
    }

    let mut doc = Document::new(
        SCHEMA,
        Header {
            root: ".",
            depth: req.depth,
            stats: req.stats.then(|| Stats {
                files: walk.files.len(),
                walk_ms,
                total_ms: started.elapsed().as_millis(),
            }),
        },
    );
    doc.excluded = Excluded {
        sensitive: walk.sensitive,
        too_large: walk.too_large,
        binary: 0,
        links: walk.links,
    };
    for issue in &walk.issues {
        let mut w = Warning::new("walk_error");
        w.path = issue.path.clone();
        w.message = Some(issue.message.clone());
        doc.warnings.push(w);
    }
    if walk.issue_count > walk.issues.len() {
        let mut w = Warning::new("walk_error");
        w.message = Some(format!(
            "{} more paths could not be read",
            walk.issue_count - walk.issues.len()
        ));
        doc.warnings.push(w);
    }
    if walk.lossy_names > 0 {
        let mut w = Warning::new("lossy_paths");
        w.message = Some(format!(
            "{} paths are not valid Unicode and are shown approximately",
            walk.lossy_names
        ));
        doc.warnings.push(w);
    }
    for (kind, shown, total) in &info.capped {
        let mut w = Warning::new("facts_capped");
        w.message = Some(format!("{kind}: {shown} of {total} shown"));
        doc.warnings.push(w);
    }
    for (path, message) in info.problems {
        let mut w = Warning::new("manifest_unreadable");
        w.path = Some(path);
        w.message = Some(message);
        doc.warnings.push(w);
    }
    doc.render(candidates, &limits)
}

/// Shorter form used when a fact does not fit whole.
fn reduced(fact: &Fact) -> Option<Fact> {
    match fact {
        Fact::Tests {
            dirs_total,
            patterns,
            commands,
            ..
        } => Some(Fact::Tests {
            dirs: Vec::new(),
            dirs_total: *dirs_total,
            patterns: patterns.clone(),
            commands: commands.clone(),
        }),
        Fact::Framework { name, evidence } if evidence.len() > 1 => Some(Fact::Framework {
            name,
            evidence: evidence[..1].to_vec(),
        }),
        _ => None,
    }
}
