//! Spike S6: commit-derived ground truth for context quality.
//! For recent non-merge commits: query = cleaned subject, relevant = changed source files.
//! Index = HEAD tree (simplification: no checkout of each parent; only commits whose files
//! still exist at HEAD are used). Compares a lexical-only ROST prototype against a
//! grep-and-read baseline. Usage: s6-bench <repo> [commits=300] [--strip-identifiers]
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;
use std::process::Command;
use tree_sitter_tags::{TagsConfiguration, TagsContext};

const STOP: &[&str] = &[
    "the", "and", "for", "with", "from", "into", "when", "that", "this", "fix", "fixed", "refs", "add", "added",
    "use", "used", "make", "made", "not", "are", "was", "has", "have", "its", "all", "via", "test", "tests",
    "feat", "chore", "docs", "refactor", "perf", "should", "can", "don", "doesn", "more", "less", "out", "unnecessary",
    "removed", "remove", "update", "updated", "support", "allow", "allowed", "avoid", "handle", "handling", "correct",
];
const CAP: usize = 16 * 1024;

fn split_terms(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    for word in s.split(|c: char| !c.is_alphanumeric()) {
        let mut cur = String::new();
        let chars: Vec<char> = word.chars().collect();
        for (i, &c) in chars.iter().enumerate() {
            let boundary = i > 0 && c.is_uppercase() && (chars[i - 1].is_lowercase()
                || chars.get(i + 1).is_some_and(|n| n.is_lowercase()) && chars[i - 1].is_uppercase());
            if boundary && !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            cur.push(c);
        }
        if !cur.is_empty() {
            out.push(cur);
        }
    }
    out.into_iter()
        .map(|t| t.to_lowercase())
        .filter(|t| t.len() >= 3 && !t.chars().all(|c| c.is_ascii_digit()) && !STOP.contains(&t.as_str()))
        .collect()
}

fn looks_like_identifier(w: &str) -> bool {
    w.contains('_') || w.contains('(') || w.contains('.') || w.chars().skip(1).any(|c| c.is_uppercase())
}

fn clean_subject(s: &str, strip_idents: bool) -> String {
    let mut s = s.to_string();
    // django "Fixed #123 -- ", conventional-commit "fix(scope): "
    if let Some(i) = s.find(" -- ") { s = s[i + 4..].to_string(); }
    if let Some(i) = s.find("): ") { s = s[i + 3..].to_string(); } else if let Some(i) = s.find(": ") { if i < 12 { s = s[i + 2..].to_string(); } }
    if let Some(i) = s.find(" (#") { s.truncate(i); }
    if strip_idents {
        s = s.split_whitespace().filter(|w| !looks_like_identifier(w)).collect::<Vec<_>>().join(" ");
    }
    s
}

struct FileInfo { path: String, size: usize, text_lc: String, defs: Vec<String>, terms: HashMap<String, f64> }

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let repo = Path::new(&args[1]);
    let n_commits: usize = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(300);
    let strip = args.iter().any(|a| a == "--strip-identifiers");

    // --- Index HEAD ---
    let ts_q = format!("{}\n{}", tree_sitter_javascript::TAGS_QUERY, tree_sitter_typescript::TAGS_QUERY);
    let mk = |l: tree_sitter::Language, q: &str| TagsConfiguration::new(l, q, "").unwrap();
    let cfgs: Vec<(&[&str], TagsConfiguration)> = vec![
        (&["rs"], mk(tree_sitter_rust::LANGUAGE.into(), tree_sitter_rust::TAGS_QUERY)),
        (&["ts"], mk(tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(), &ts_q)),
        (&["tsx"], mk(tree_sitter_typescript::LANGUAGE_TSX.into(), &ts_q)),
        (&["js", "mjs", "cjs", "jsx"], mk(tree_sitter_javascript::LANGUAGE.into(), tree_sitter_javascript::TAGS_QUERY)),
        (&["py"], mk(tree_sitter_python::LANGUAGE.into(), tree_sitter_python::TAGS_QUERY)),
    ];
    let mut ctx = TagsContext::new();
    let mut files: Vec<FileInfo> = Vec::new();
    for e in ignore::WalkBuilder::new(repo).build().flatten() {
        let p = e.path();
        let ext = p.extension().and_then(|x| x.to_str()).unwrap_or("");
        let Some((_, cfg)) = cfgs.iter().find(|(x, _)| x.contains(&ext)) else { continue };
        let Ok(src) = std::fs::read(p) else { continue };
        if src.len() > 1 << 20 { continue; }
        let rel = p.strip_prefix(repo).unwrap().to_string_lossy().replace('\\', "/");
        let mut defs = Vec::new();
        if let Ok((it, _)) = ctx.generate_tags(cfg, &src, None) {
            for t in it.flatten().filter(|t| t.is_definition) {
                defs.push(String::from_utf8_lossy(&src[t.name_range.clone()]).to_string());
            }
        }
        let mut terms: HashMap<String, f64> = HashMap::new();
        for d in &defs { for t in split_terms(d) { *terms.entry(t).or_default() += 1.0; } }
        for t in split_terms(&rel) { *terms.entry(t).or_default() += 2.0; } // path weight
        files.push(FileInfo { path: rel, size: src.len(), text_lc: String::from_utf8_lossy(&src).to_lowercase(), defs, terms });
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    let by_path: BTreeMap<&str, usize> = files.iter().enumerate().map(|(i, f)| (f.path.as_str(), i)).collect();
    let mut df: HashMap<&str, f64> = HashMap::new();
    for f in &files { for t in f.terms.keys() { *df.entry(t.as_str()).or_default() += 1.0; } }
    let n = files.len() as f64;
    let idf = |t: &str| ((n + 1.0) / (df.get(t).copied().unwrap_or(0.0) + 0.5)).ln();

    // --- Commits ---
    let out = Command::new("git").arg("-C").arg(repo)
        .args(["log", "-n", &(n_commits * 3).to_string(), "--no-merges", "--format=@@%s", "--name-only"])
        .output().unwrap();
    let log = String::from_utf8_lossy(&out.stdout);
    let mut cases: Vec<(String, BTreeSet<usize>)> = Vec::new();
    for block in log.split("@@").skip(1) {
        let mut lines = block.lines();
        let subject = lines.next().unwrap_or("").to_string();
        let changed: Vec<&str> = lines.filter(|l| !l.trim().is_empty()).collect();
        let rel: BTreeSet<usize> = changed.iter().filter_map(|p| by_path.get(p).copied()).collect();
        let src_changed = changed.iter().filter(|p| cfgs.iter().any(|(x, _)| x.iter().any(|e| p.ends_with(&format!(".{e}"))))).count();
        if rel.is_empty() || rel.len() != src_changed || rel.len() > 10 { continue; }
        let q = clean_subject(&subject, strip);
        if split_terms(&q).is_empty() { continue; }
        cases.push((q, rel));
        if cases.len() >= n_commits { break; }
    }

    // --- Evaluate ---
    let (mut r_rost, mut r_grep5, mut r_grep_cap, mut mrr_rost, mut mrr_grep) = (0.0, 0.0, 0.0, 0.0, 0.0);
    let (mut bytes_rost, mut bytes_grep5) = (0usize, 0usize);
    for (q, rel) in &cases {
        let qt: Vec<String> = { let mut v = split_terms(q); v.sort(); v.dedup(); v };
        // ROST lexical prototype: idf-weighted saturated term matches over def names + path.
        let mut scored: Vec<(f64, usize)> = files.iter().enumerate().filter_map(|(i, f)| {
            let s: f64 = qt.iter().map(|t| f.terms.get(t).map(|tf| idf(t) * tf / (tf + 1.0)).unwrap_or(0.0)).sum();
            (s > 0.0).then_some((s, i))
        }).collect();
        scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap().then(a.1.cmp(&b.1)));
        // Output cost model: per file ~ path + matching def names (one line each), capped.
        let mut used = 64; let mut hit = 0; let mut first = None;
        for (rank, (_, i)) in scored.iter().enumerate() {
            let f = &files[*i];
            let m: usize = f.defs.iter().filter(|d| { let dt = split_terms(d); qt.iter().any(|t| dt.contains(t)) })
                .map(|d| d.len() + 48).take(8).sum::<usize>() + f.path.len() + 80;
            if used + m > CAP { break; }
            used += m;
            if rel.contains(i) { hit += 1; first.get_or_insert(rank + 1); }
        }
        r_rost += hit as f64 / rel.len() as f64; bytes_rost += used;
        mrr_rost += first.map(|r| 1.0 / r as f64).unwrap_or(0.0);
        // Grep-and-read baseline: rank files by total occurrences of query terms, read top 5 fully.
        let mut g: Vec<(usize, usize)> = files.iter().enumerate().filter_map(|(i, f)| {
            let c: usize = qt.iter().map(|t| f.text_lc.matches(t.as_str()).count()).sum();
            (c > 0).then_some((c, i))
        }).collect();
        g.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        let top5: Vec<usize> = g.iter().take(5).map(|x| x.1).collect();
        r_grep5 += top5.iter().filter(|i| rel.contains(i)).count() as f64 / rel.len() as f64;
        bytes_grep5 += top5.iter().map(|i| files[*i].size).sum::<usize>();
        mrr_grep += g.iter().position(|x| rel.contains(&x.1)).map(|r| 1.0 / (r + 1) as f64).unwrap_or(0.0);
        // Same baseline under the same 16 KiB cap: read whole files in rank order while they fit.
        let (mut u, mut h) = (0, 0);
        for (_, i) in &g { if u + files[*i].size > CAP { break; } u += files[*i].size; if rel.contains(i) { h += 1; } }
        r_grep_cap += h as f64 / rel.len() as f64;
    }
    let k = cases.len() as f64;
    println!("repo={} indexed_files={} cases={} strip_identifiers={strip}", repo.display(), files.len(), cases.len());
    println!("rost-lexical  recall@16KiB={:.3} MRR={:.3} avg_bytes={:.0}", r_rost / k, mrr_rost / k, bytes_rost as f64 / k);
    println!("grep+read5    recall@5files={:.3} MRR={:.3} avg_bytes={:.0}", r_grep5 / k, mrr_grep / k, bytes_grep5 as f64 / k);
    println!("grep+read     recall@16KiB={:.3} (whole files in rank order while they fit)", r_grep_cap / k);
}
