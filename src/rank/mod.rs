//! Ranking for `rost context` (ARCHITECTURE §6, ADR-0012): explained fusion
//! of lexical, graph and test-link signals. Pure arithmetic over the index, in
//! a fixed order, so the same input always gives the same ranking.

pub mod terms;

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::index::Index;
use crate::lang;

/// Signal names, in the order of [`Ranked::value`] and [`Ranked::raw`].
pub const SIGNALS: [&str; SIGNAL_COUNT] = [
    "term.symbol",
    "term.path",
    "graph.rank",
    "test.link",
    "git.changed",
];
pub const SIGNAL_COUNT: usize = 5;
const TERM_SYMBOL: usize = 0;
const TERM_PATH: usize = 1;
const GRAPH: usize = 2;
const TEST: usize = 3;
const GIT: usize = 4;

/// A name defined in more files than this adds no graph edges: `new`, `get`
/// or `fmt` would otherwise connect almost every file to every other.
pub const MAX_DEFINERS: usize = 16;
const DAMPING: f64 = 0.85;
const ITERATIONS: usize = 30;
/// term.symbol of an `impl` block relative to its type.
const IMPL_FACTOR: f64 = 0.5;
/// Smallest score that survives rounding to 3 decimals in the output.
pub const MIN_SCORE: f64 = 0.0005;
/// At most this many query terms take part (a 64-bit mask per name).
pub const MAX_TERMS: usize = 64;

/// Weight set. Changing any weight or constant above changes the profile name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Profile {
    Fused,
    /// Baseline for the benchmark (ADR-0012): term signals only.
    Lexical,
    /// Baseline for the benchmark: graph only, seeded by term hits.
    Graph,
}

impl Profile {
    pub fn parse(name: &str) -> Option<Profile> {
        match name {
            "fused" => Some(Profile::Fused),
            "lexical" => Some(Profile::Lexical),
            "graph" => Some(Profile::Graph),
            _ => None,
        }
    }

    /// Value of the `rank_profile` output field. `changed`: the query has
    /// changed-file seeds (`--changed`), which switches the fused weights.
    pub fn name(self, changed: bool) -> &'static str {
        match (self, changed) {
            (Profile::Fused, false) => "fused-1",
            (Profile::Fused, true) => "fused-2",
            (Profile::Lexical, _) => "lexical-1",
            (Profile::Graph, _) => "graph-1",
        }
    }

    /// Weights in [`SIGNALS`] order. The baselines ignore Git.
    pub fn weights(self, changed: bool) -> [f64; SIGNAL_COUNT] {
        match (self, changed) {
            (Profile::Fused, false) => [0.45, 0.25, 0.20, 0.10, 0.0],
            (Profile::Fused, true) => [0.35, 0.20, 0.20, 0.10, 0.15],
            (Profile::Lexical, _) => [0.70, 0.30, 0.0, 0.0, 0.0],
            (Profile::Graph, _) => [0.0, 0.0, 1.0, 0.0, 0.0],
        }
    }
}

/// Seeds of one ranking call.
#[derive(Debug, Default, Clone)]
pub struct Query {
    /// Processed query terms ([`terms::query_terms`]), at most [`MAX_TERMS`] used.
    pub terms: Vec<String>,
    /// Exact definition names (`--symbol`).
    pub symbols: Vec<String>,
    /// Paths matched by `--path` globs.
    pub path_hits: BTreeSet<String>,
    /// Changed files (`--changed`) and their changed lines.
    pub changed: BTreeMap<String, ChangedFile>,
}

/// Changed lines of one file, new side, 1-based and inclusive.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ChangedFile {
    /// New or untracked: every top-level definition counts as changed.
    pub whole: bool,
    pub ranges: Vec<(usize, usize)>,
}

/// What a ranked item points at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// Index into the `paths` given to [`rank`].
    File(usize),
    /// `index.files[file].symbols.symbols[symbol]`.
    Definition { file: usize, symbol: usize },
}

#[derive(Debug, Clone)]
pub struct Ranked {
    pub target: Target,
    /// `Σ weight · value`, full precision (round for output only).
    pub score: f64,
    /// Signals normalized to [0, 1] within the call.
    pub value: [f64; SIGNAL_COUNT],
    /// Signals before normalization (`--explain`).
    pub raw: [f64; SIGNAL_COUNT],
}

#[derive(Debug, Default, Clone, Copy)]
pub struct GraphStats {
    pub nodes: usize,
    pub edges: usize,
    /// Names left out of the graph because more than [`MAX_DEFINERS`] files define them.
    pub skipped_names: usize,
}

#[derive(Debug)]
pub struct Ranking {
    /// Every item with a positive score, best first.
    pub items: Vec<Ranked>,
    pub weights: [f64; SIGNAL_COUNT],
    /// [`Profile::name`] for this query.
    pub profile: &'static str,
    pub graph: GraphStats,
}

/// Rank files and definitions. `paths` are all walked files, sorted; the
/// parsed ones appear in `index.files`, also sorted by path.
pub fn rank(index: &Index, paths: &[String], query: &Query, profile: Profile) -> Ranking {
    let changed = !query.changed.is_empty();
    let weights = profile.weights(changed);
    let terms: Vec<&str> = query
        .terms
        .iter()
        .take(MAX_TERMS)
        .map(String::as_str)
        .collect();
    let file_of: HashMap<&str, usize> = index
        .files
        .iter()
        .enumerate()
        .map(|(i, f)| (f.path.as_str(), i))
        .collect();

    // term.symbol: idf-weighted coverage of the query by a definition's name,
    // scaled by how much of the name the query covers.
    let mut def_masks: Vec<Vec<(u64, usize)>> = Vec::with_capacity(index.files.len());
    let mut def_df = vec![0usize; terms.len()];
    let mut def_count = 0usize;
    for file in &index.files {
        let masks: Vec<(u64, usize)> = file
            .symbols
            .symbols
            .iter()
            .map(|s| term_mask(&terms::name_terms(&s.name), &terms))
            .collect();
        for &(mask, _) in &masks {
            count_terms(mask, &mut def_df);
        }
        def_count += masks.len();
        def_masks.push(masks);
    }
    let def_idf = idf(&def_df, def_count);
    let symbol_seeds: BTreeSet<&str> = query.symbols.iter().map(String::as_str).collect();

    // term.path: idf-weighted coverage of the query by the path's segments.
    let path_masks: Vec<(u64, usize)> = paths
        .iter()
        .map(|p| term_mask(&path_terms(p), &terms))
        .collect();
    let mut path_df = vec![0usize; terms.len()];
    for &(mask, _) in &path_masks {
        count_terms(mask, &mut path_df);
    }
    let path_idf = idf(&path_df, paths.len());
    let path_raw: Vec<f64> = paths
        .iter()
        .zip(&path_masks)
        .map(|(p, &(mask, _))| {
            let lexical = coverage(mask, &path_idf);
            if query.path_hits.contains(p) {
                lexical.max(1.0)
            } else {
                lexical
            }
        })
        .collect();
    let symbol_raw: Vec<Vec<f64>> = index
        .files
        .iter()
        .zip(&def_masks)
        .map(|(file, masks)| {
            file.symbols
                .symbols
                .iter()
                .zip(masks)
                .map(|(s, &(mask, n))| {
                    let lexical = if n == 0 {
                        0.0
                    } else {
                        let matched = f64::from(mask.count_ones());
                        coverage(mask, &def_idf) * (0.5 + 0.5 * matched / n as f64)
                    };
                    let lexical = if symbol_seeds.contains(s.name.as_str()) {
                        lexical.max(1.0)
                    } else {
                        lexical
                    };
                    // An impl block extends a type of the same name: rank it below the type.
                    if s.kind == "impl" {
                        lexical * IMPL_FACTOR
                    } else {
                        lexical
                    }
                })
                .collect()
        })
        .collect();
    let path_max = max_of(path_raw.iter().copied());
    let symbol_max = max_of(symbol_raw.iter().flatten().copied());

    // Personalization: the strongest lexical hit of each parsed file.
    let personalization: Vec<f64> = index
        .files
        .iter()
        .enumerate()
        .map(|(i, f)| {
            let path = paths
                .binary_search(&f.path)
                .map_or(0.0, |p| norm(path_raw[p], path_max));
            let symbol = max_of(symbol_raw[i].iter().map(|&r| norm(r, symbol_max)));
            let changed = if query.changed.contains_key(&f.path) {
                1.0
            } else {
                0.0
            };
            path.max(symbol).max(changed)
        })
        .collect();
    // graph.rank is the rank a file or definition gets above its baseline
    // (uniform personalization), so hubs every file uses do not dominate.
    let graph = Graph::build(index);
    let (seeded_rank, seeded_flow) = graph.rank(index, &personalization);
    let (base_rank, base_flow) = if seeded_flow.is_empty() {
        (vec![0.0; index.files.len()], HashMap::new())
    } else {
        graph.rank(index, &vec![1.0; index.files.len()])
    };
    let file_rank: Vec<f64> = seeded_rank
        .iter()
        .zip(&base_rank)
        .map(|(s, b)| (s - b).max(0.0))
        .collect();
    let def_flow: HashMap<(usize, u32), f64> = seeded_flow
        .iter()
        .map(|(k, s)| (*k, (s - base_flow.get(k).copied().unwrap_or(0.0)).max(0.0)))
        .collect();
    let file_rank_max = max_of(file_rank.iter().copied());
    let def_flow_max = max_of(def_flow.values().copied());

    // test.link: tests named after a source file with lexical hits, and the
    // reverse; tests that reference a strongly matched definition count half.
    let seeded: Vec<bool> = (0..paths.len())
        .map(|p| {
            path_raw[p] > 0.0
                || query.changed.contains_key(&paths[p])
                || file_of
                    .get(paths[p].as_str())
                    .is_some_and(|&f| symbol_raw[f].iter().any(|&r| r > 0.0))
        })
        .collect();
    let ambiguous = ambiguous_test_keys(paths.iter().map(String::as_str));
    let mut source_keys = BTreeSet::new();
    let mut test_keys = BTreeSet::new();
    for (p, path) in paths.iter().enumerate() {
        if seeded[p] && lang::is_source(path) {
            let (is_test, key) = test_key(path);
            if ambiguous.contains(&key) {
                continue;
            }
            if is_test {
                test_keys.insert(key);
            } else {
                source_keys.insert(key);
            }
        }
    }
    let strong_names: BTreeSet<&str> = index
        .files
        .iter()
        .zip(&symbol_raw)
        .flat_map(|(file, raws)| {
            file.symbols
                .symbols
                .iter()
                .zip(raws)
                .filter(|&(_, &r)| norm(r, symbol_max) >= 0.5)
                .map(|(s, _)| s.name.as_str())
        })
        .collect();
    let test_raw: Vec<f64> = paths
        .iter()
        .map(|path| {
            // Test links pair code files only, never docs of the same name.
            if !lang::is_source(path) {
                return 0.0;
            }
            let (is_test, key) = test_key(path);
            let named = if is_test {
                source_keys.contains(&key)
            } else {
                test_keys.contains(&key)
            };
            if named {
                return 1.0;
            }
            let references = is_test
                && file_of.get(path.as_str()).is_some_and(|&f| {
                    index.files[f]
                        .symbols
                        .references
                        .iter()
                        .any(|r| strong_names.contains(r.name.as_str()))
                });
            if references { 0.5 } else { 0.0 }
        })
        .collect();

    let mut items = Vec::new();
    for (p, path) in paths.iter().enumerate() {
        let graph_raw = file_of.get(path.as_str()).map_or(0.0, |&f| file_rank[f]);
        let git = if query.changed.contains_key(path) {
            1.0
        } else {
            0.0
        };
        let raw = [0.0, path_raw[p], graph_raw, test_raw[p], git];
        let value = [
            0.0,
            norm(raw[TERM_PATH], path_max),
            norm(raw[GRAPH], file_rank_max),
            raw[TEST],
            raw[GIT],
        ];
        push(&mut items, Target::File(p), value, raw, &weights);
    }
    for (f, file) in index.files.iter().enumerate() {
        let touched: BTreeSet<usize> = query
            .changed
            .get(&file.path)
            .map(|c| lang::touched_definitions(&file.symbols.symbols, &c.ranges, c.whole))
            .unwrap_or_default()
            .into_iter()
            .collect();
        for (s, symbol) in file.symbols.symbols.iter().enumerate() {
            // An impl block shares its type's name; the flow belongs to the type.
            let flow = graph
                .name_id(&symbol.name)
                .filter(|_| symbol.kind != "impl")
                .and_then(|n| def_flow.get(&(f, n)))
                .copied()
                .unwrap_or(0.0);
            let git = if touched.contains(&s) { 1.0 } else { 0.0 };
            let raw = [symbol_raw[f][s], 0.0, flow, 0.0, git];
            let value = [
                norm(raw[TERM_SYMBOL], symbol_max),
                0.0,
                norm(flow, def_flow_max),
                0.0,
                raw[GIT],
            ];
            push(
                &mut items,
                Target::Definition { file: f, symbol: s },
                value,
                raw,
                &weights,
            );
        }
    }
    let key = |r: &Ranked| match r.target {
        Target::File(p) => (paths[p].as_str(), 0usize, ""),
        Target::Definition { file, symbol } => {
            let s = &index.files[file].symbols.symbols[symbol];
            (index.files[file].path.as_str(), s.line, s.name.as_str())
        }
    };
    items.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then_with(|| key(a).cmp(&key(b)))
    });
    Ranking {
        items,
        weights,
        profile: profile.name(changed),
        graph: graph.stats,
    }
}

fn push(
    items: &mut Vec<Ranked>,
    target: Target,
    value: [f64; SIGNAL_COUNT],
    raw: [f64; SIGNAL_COUNT],
    w: &[f64; SIGNAL_COUNT],
) {
    let score = value.iter().zip(w).map(|(v, w)| v * w).sum::<f64>();
    // Items that would print as score 0 are not candidates.
    if score >= MIN_SCORE {
        items.push(Ranked {
            target,
            score,
            value,
            raw,
        });
    }
}

/// Bit mask of the query terms found in `words`, and the number of words.
fn term_mask(words: &[String], terms: &[&str]) -> (u64, usize) {
    let mut mask = 0u64;
    for (i, t) in terms.iter().enumerate() {
        if words.iter().any(|w| w == t) {
            mask |= 1 << i;
        }
    }
    (mask, words.len())
}

fn count_terms(mask: u64, df: &mut [usize]) {
    for (i, n) in df.iter_mut().enumerate() {
        if mask & (1 << i) != 0 {
            *n += 1;
        }
    }
}

/// Smoothed inverse document frequency; always positive.
fn idf(df: &[usize], total: usize) -> Vec<f64> {
    df.iter()
        .map(|&d| ((total as f64 + 1.0) / (d as f64 + 1.0)).ln() + 1.0)
        .collect()
}

/// Share of the query's idf mass matched by `mask`.
fn coverage(mask: u64, idf: &[f64]) -> f64 {
    let total: f64 = idf.iter().sum();
    if total <= 0.0 || mask == 0 {
        return 0.0;
    }
    let matched: f64 = idf
        .iter()
        .enumerate()
        .filter(|(i, _)| mask & (1 << i) != 0)
        .map(|(_, v)| v)
        .sum();
    matched / total
}

fn max_of(values: impl Iterator<Item = f64>) -> f64 {
    values.fold(0.0, f64::max)
}

/// `value / max`, or 0 when nothing scored (never NaN).
fn norm(value: f64, max: f64) -> f64 {
    if max > 0.0 { value / max } else { 0.0 }
}

/// Terms of a path: every segment, the last one without its extension.
fn path_terms(path: &str) -> Vec<String> {
    let stem = match path.rfind('.') {
        Some(dot) if dot > path.rfind('/').map_or(0, |s| s + 1) => &path[..dot],
        _ => path,
    };
    terms::name_terms(stem)
}

/// Source files sharing a stem beyond this count make it ambiguous for test
/// links: `__init__.py`, `mod.rs`, `index.ts`, `models.py`.
pub const MAX_STEM_SOURCES: usize = 3;

/// Stems ([`test_key`]) of more than [`MAX_STEM_SOURCES`] source files that
/// are not tests: linking tests by such a name says nothing.
pub fn ambiguous_test_keys<'a>(paths: impl Iterator<Item = &'a str>) -> BTreeSet<String> {
    let mut count: HashMap<String, usize> = HashMap::new();
    for path in paths.filter(|p| lang::is_source(p)) {
        let (is_test, key) = test_key(path);
        if !is_test {
            *count.entry(key).or_default() += 1;
        }
    }
    count
        .into_iter()
        .filter(|&(_, n)| n > MAX_STEM_SOURCES)
        .map(|(key, _)| key)
        .collect()
}

/// Whether a path is a test, and the stem that links it to its source file:
/// `foo.rs` ↔ `tests/foo.rs`, `foo.ts` ↔ `foo.test.ts` / `foo.spec.ts`,
/// `foo.py` ↔ `test_foo.py`, `foo.go` ↔ `foo_test.go`.
pub fn test_key(path: &str) -> (bool, String) {
    let lower = path.to_ascii_lowercase();
    let (dirs, file) = lower.rsplit_once('/').unwrap_or(("", lower.as_str()));
    let mut stem = file.split('.').next().unwrap_or(file).to_string();
    let mut is_test = dirs
        .split('/')
        .any(|d| matches!(d, "test" | "tests" | "__tests__" | "spec" | "specs"));
    let marked = file.contains(".test.") || file.contains(".spec.");
    is_test |= marked;
    if let Some(s) = stem.strip_prefix("test_") {
        stem = s.to_string();
        is_test = true;
    } else if let Some(s) = stem
        .strip_suffix("_test")
        .or_else(|| stem.strip_suffix("_spec"))
    {
        stem = s.to_string();
        is_test = true;
    }
    (is_test, stem)
}

/// File graph: edge referencer → definer for every name a file references
/// and other files define, weighted by `sqrt(count) · specificity / definers`,
/// where specificity is `ln((files + 1) / (referencing files + 1))`: a name
/// that every file uses (an error type, a logger) says little about relevance.
struct Graph {
    names: HashMap<String, u32>,
    /// Per file: (name id, reference count), sorted by name id; only names
    /// that some file defines.
    refs: Vec<Vec<(u32, u32)>>,
    /// Per name id: defining files, ascending.
    definers: Vec<Vec<usize>>,
    /// Per name id: specificity factor of its edges.
    specificity: Vec<f64>,
    /// Compressed rows: `targets[offsets[a]..offsets[a + 1]]`.
    offsets: Vec<usize>,
    targets: Vec<(usize, f64)>,
    out_weight: Vec<f64>,
    stats: GraphStats,
}

impl Graph {
    fn build(index: &Index) -> Graph {
        let mut names: HashMap<String, u32> = HashMap::new();
        let mut definers: Vec<Vec<usize>> = Vec::new();
        for (f, file) in index.files.iter().enumerate() {
            for s in &file.symbols.symbols {
                let next = u32::try_from(definers.len()).unwrap_or(u32::MAX);
                let id = *names.entry(s.name.clone()).or_insert(next);
                if id == next {
                    definers.push(Vec::new());
                }
                let list = &mut definers[id as usize];
                if list.last() != Some(&f) {
                    list.push(f);
                }
            }
        }
        let refs: Vec<Vec<(u32, u32)>> = index
            .files
            .iter()
            .map(|file| {
                let mut ids: Vec<u32> = file
                    .symbols
                    .references
                    .iter()
                    .filter_map(|r| names.get(r.name.as_str()).copied())
                    .collect();
                ids.sort_unstable();
                let mut counted: Vec<(u32, u32)> = Vec::new();
                for id in ids {
                    match counted.last_mut() {
                        Some((last, n)) if *last == id => *n += 1,
                        _ => counted.push((id, 1)),
                    }
                }
                counted
            })
            .collect();
        let mut referencing = vec![0usize; definers.len()];
        for counted in &refs {
            for &(id, _) in counted {
                referencing[id as usize] += 1;
            }
        }
        let files = index.files.len() as f64;
        let specificity: Vec<f64> = referencing
            .iter()
            .map(|&n| ((files + 1.0) / (n as f64 + 1.0)).ln())
            .collect();
        let mut skipped = BTreeSet::new();
        let mut offsets = vec![0];
        let mut targets = Vec::new();
        let mut out_weight = Vec::with_capacity(index.files.len());
        for (a, counted) in refs.iter().enumerate() {
            let mut row: Vec<(usize, f64)> = Vec::new();
            for &(id, count) in counted {
                let defs = &definers[id as usize];
                if defs.len() > MAX_DEFINERS {
                    skipped.insert(id);
                    continue;
                }
                let others = defs.iter().filter(|&&b| b != a).count();
                if others == 0 || specificity[id as usize] <= 0.0 {
                    continue;
                }
                let w = f64::from(count).sqrt() * specificity[id as usize] / others as f64;
                row.extend(defs.iter().filter(|&&b| b != a).map(|&b| (b, w)));
            }
            row.sort_by_key(|&(b, _)| b);
            let mut merged: Vec<(usize, f64)> = Vec::with_capacity(row.len());
            for (b, w) in row {
                match merged.last_mut() {
                    Some((last, sum)) if *last == b => *sum += w,
                    _ => merged.push((b, w)),
                }
            }
            out_weight.push(merged.iter().map(|&(_, w)| w).sum());
            targets.extend(merged);
            offsets.push(targets.len());
        }
        let stats = GraphStats {
            nodes: index.files.len(),
            edges: targets.len(),
            skipped_names: skipped.len(),
        };
        Graph {
            names,
            refs,
            definers,
            specificity,
            offsets,
            targets,
            out_weight,
            stats,
        }
    }

    fn name_id(&self, name: &str) -> Option<u32> {
        self.names.get(name).copied()
    }

    /// Personalized PageRank over files; returns the rank each file receives
    /// along edges, and the rank passed to each (definer, name). Empty when
    /// nothing is seeded.
    fn rank(
        &self,
        index: &Index,
        personalization: &[f64],
    ) -> (Vec<f64>, HashMap<(usize, u32), f64>) {
        let n = index.files.len();
        let total: f64 = personalization.iter().sum();
        if n == 0 || total <= 0.0 {
            return (vec![0.0; n], HashMap::new());
        }
        let p: Vec<f64> = personalization.iter().map(|v| v / total).collect();
        let mut rank = p.clone();
        for _ in 0..ITERATIONS {
            let mut next = vec![0.0; n];
            let mut dangling = 0.0;
            for a in 0..n {
                if self.out_weight[a] > 0.0 {
                    let share = rank[a] / self.out_weight[a];
                    for &(b, w) in &self.targets[self.offsets[a]..self.offsets[a + 1]] {
                        next[b] += share * w;
                    }
                } else {
                    dangling += rank[a];
                }
            }
            for (b, value) in next.iter_mut().enumerate() {
                *value = (1.0 - DAMPING) * p[b] + DAMPING * (*value + dangling * p[b]);
            }
            rank = next;
        }
        // What a file receives along edges, without the teleport to the
        // seeds: a lexical hit must not count again as structure.
        let mut inflow = vec![0.0; n];
        for a in 0..n {
            if self.out_weight[a] > 0.0 {
                let share = rank[a] / self.out_weight[a];
                for &(b, w) in &self.targets[self.offsets[a]..self.offsets[a + 1]] {
                    inflow[b] += share * w;
                }
            }
        }
        let mut flow: HashMap<(usize, u32), f64> = HashMap::new();
        for (a, counted) in self.refs.iter().enumerate() {
            if self.out_weight[a] <= 0.0 {
                continue;
            }
            let share = rank[a] / self.out_weight[a];
            for &(id, count) in counted {
                let defs = &self.definers[id as usize];
                if defs.len() > MAX_DEFINERS {
                    continue;
                }
                let others = defs.iter().filter(|&&b| b != a).count();
                if others == 0 || self.specificity[id as usize] <= 0.0 {
                    continue;
                }
                let w = f64::from(count).sqrt() * self.specificity[id as usize] / others as f64;
                for &b in defs.iter().filter(|&&b| b != a) {
                    *flow.entry((b, id)).or_insert(0.0) += share * w;
                }
            }
        }
        (inflow, flow)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_keys_link_tests_to_sources() {
        assert_eq!(test_key("src/orders/save.ts"), (false, "save".into()));
        assert_eq!(test_key("src/orders/save.test.ts"), (true, "save".into()));
        assert_eq!(test_key("src/orders/save.spec.tsx"), (true, "save".into()));
        assert_eq!(test_key("tests/save.rs"), (true, "save".into()));
        assert_eq!(test_key("pkg/test_save.py"), (true, "save".into()));
        assert_eq!(test_key("pkg/save_test.go"), (true, "save".into()));
        assert_eq!(test_key("src/attest.rs"), (false, "attest".into()));
    }

    #[test]
    fn common_stems_are_ambiguous_for_test_links() {
        let paths = [
            "a/__init__.py",
            "b/__init__.py",
            "c/__init__.py",
            "d/__init__.py",
            "tests/__init__.py",
            "src/save.rs",
            "tests/save.rs",
            "x/mod.rs",
            "y/mod.rs",
            "README.md",
            "docs/save.md",
        ];
        let ambiguous = ambiguous_test_keys(paths.into_iter());
        assert_eq!(ambiguous.into_iter().collect::<Vec<_>>(), ["__init__"]);
    }

    #[test]
    fn path_terms_drop_the_extension_only() {
        assert_eq!(
            path_terms("src/workOrders/save.ts"),
            ["src", "work", "order", "sav"]
        );
        assert_eq!(path_terms("a.b/Makefile"), ["a", "b", "makefil"]);
    }

    #[test]
    fn scores_that_round_to_zero_are_not_candidates() {
        let mut items = Vec::new();
        let w = Profile::Graph.weights(false);
        push(
            &mut items,
            Target::File(0),
            [0.0, 0.0, 0.0004, 0.0, 0.0],
            [0.0; SIGNAL_COUNT],
            &w,
        );
        assert!(items.is_empty());
        push(
            &mut items,
            Target::File(1),
            [0.0, 0.0, 0.0005, 0.0, 0.0],
            [0.0; SIGNAL_COUNT],
            &w,
        );
        assert_eq!(items.len(), 1);
    }

    #[test]
    fn normalization_never_divides_by_zero() {
        assert_eq!(norm(0.0, 0.0), 0.0);
        assert_eq!(coverage(0b1, &[]), 0.0);
        assert!(idf(&[0, 5], 5).iter().all(|v| v.is_finite() && *v > 0.0));
    }
}
