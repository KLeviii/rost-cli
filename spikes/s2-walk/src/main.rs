//! Spike S2: walk speed (ignore::Walk vs WalkParallel) and parse throughput
//! (std::thread::scope vs rayon) on real corpora, with in-process peak working set.
//! Usage: s2-walk <mode> <root> [threads]
//!   modes: walk-seq | walk-par | parse-scope | parse-rayon
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Instant;
use tree_sitter_tags::{TagsConfiguration, TagsContext};

const EXTRA_TS: &str = r#"
(lexical_declaration (variable_declarator name: (identifier) @name value: [(arrow_function) (function_expression)]) @definition.function)
"#;

struct Langs {
    configs: Vec<(&'static [&'static str], TagsConfiguration)>,
}

impl Langs {
    fn new() -> Self {
        let ts_q = format!("{}\n{}\n{}", tree_sitter_javascript::TAGS_QUERY, tree_sitter_typescript::TAGS_QUERY, EXTRA_TS);
        let mk = |l: tree_sitter::Language, q: &str| TagsConfiguration::new(l, q, "").expect("query");
        Langs {
            configs: vec![
                (&["rs"], mk(tree_sitter_rust::LANGUAGE.into(), tree_sitter_rust::TAGS_QUERY)),
                (&["ts", "mts", "cts"], mk(tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(), &ts_q)),
                (&["tsx"], mk(tree_sitter_typescript::LANGUAGE_TSX.into(), &ts_q)),
                (&["js", "mjs", "cjs", "jsx"], mk(tree_sitter_javascript::LANGUAGE.into(), tree_sitter_javascript::TAGS_QUERY)),
                (&["py", "pyi"], mk(tree_sitter_python::LANGUAGE.into(), tree_sitter_python::TAGS_QUERY)),
            ],
        }
    }
    fn for_path(&self, p: &std::path::Path) -> Option<&TagsConfiguration> {
        let ext = p.extension()?.to_str()?.to_ascii_lowercase();
        self.configs.iter().find(|(e, _)| e.contains(&ext.as_str())).map(|(_, c)| c)
    }
}

fn peak_ws_mib() -> f64 {
    use windows_sys::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let mut c: PROCESS_MEMORY_COUNTERS = unsafe { std::mem::zeroed() };
    c.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
    let ok = unsafe { GetProcessMemoryInfo(GetCurrentProcess(), &mut c, c.cb) };
    if ok == 0 { return -1.0; }
    c.PeakWorkingSetSize as f64 / 1048576.0
}

fn walker(root: &str, threads: usize) -> ignore::WalkBuilder {
    let mut b = ignore::WalkBuilder::new(root);
    b.threads(threads).follow_links(false);
    b
}

/// Sequential walk; returns (all files, candidate source files under 1 MiB).
fn walk_seq(root: &str) -> (u64, Vec<PathBuf>) {
    let langs_exts = ["rs", "ts", "mts", "cts", "tsx", "js", "mjs", "cjs", "jsx", "py", "pyi"];
    let mut n = 0;
    let mut out = Vec::new();
    for e in walker(root, 1).build().flatten() {
        if e.file_type().is_some_and(|t| t.is_file()) {
            n += 1;
            let ext = e.path().extension().and_then(|x| x.to_str()).unwrap_or("").to_ascii_lowercase();
            if langs_exts.contains(&ext.as_str()) && e.metadata().map(|m| m.len() <= 1 << 20).unwrap_or(false) {
                out.push(e.into_path());
            }
        }
    }
    out.sort();
    (n, out)
}

fn walk_par(root: &str, threads: usize) -> u64 {
    let n = AtomicU64::new(0);
    walker(root, threads).build_parallel().run(|| {
        let n = &n;
        Box::new(move |e| {
            if let Ok(e) = e {
                if e.file_type().is_some_and(|t| t.is_file()) {
                    n.fetch_add(1, Ordering::Relaxed);
                }
            }
            ignore::WalkState::Continue
        })
    });
    n.into_inner()
}

#[derive(Default)]
struct Acc { bytes: u64, defs: u64, refs: u64 }

fn parse_one(ctx: &mut TagsContext, langs: &Langs, p: &PathBuf, acc: &mut Acc) {
    let Some(cfg) = langs.for_path(p) else { return };
    let Ok(src) = std::fs::read(p) else { return };
    acc.bytes += src.len() as u64;
    if let Ok((iter, _)) = ctx.generate_tags(cfg, &src, None) {
        for t in iter.flatten() {
            if t.is_definition { acc.defs += 1 } else { acc.refs += 1 }
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mode = args.get(1).expect("mode").as_str();
    let root = args.get(2).expect("root").as_str();
    let threads: usize = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(8);
    let t0 = Instant::now();
    match mode {
        "walk-seq" => {
            let (n, c) = walk_seq(root);
            println!("mode=walk-seq files={n} candidates={} ms={} peak_mib={:.1}", c.len(), t0.elapsed().as_millis(), peak_ws_mib());
        }
        "walk-par" => {
            let n = walk_par(root, threads);
            println!("mode=walk-par threads={threads} files={n} ms={} peak_mib={:.1}", t0.elapsed().as_millis(), peak_ws_mib());
        }
        "parse-scope" | "parse-rayon" => {
            let (n, files) = walk_seq(root);
            let t_walk = t0.elapsed().as_millis();
            let langs = Langs::new();
            let t_load = t0.elapsed().as_millis();
            let total = Mutex::new(Acc::default());
            if mode == "parse-scope" {
                let next = AtomicUsize::new(0);
                std::thread::scope(|s| {
                    for _ in 0..threads {
                        s.spawn(|| {
                            let mut ctx = TagsContext::new();
                            let mut acc = Acc::default();
                            loop {
                                let i = next.fetch_add(1, Ordering::Relaxed);
                                let Some(p) = files.get(i) else { break };
                                parse_one(&mut ctx, &langs, p, &mut acc);
                            }
                            let mut t = total.lock().unwrap();
                            t.bytes += acc.bytes; t.defs += acc.defs; t.refs += acc.refs;
                        });
                    }
                });
            } else {
                use rayon::prelude::*;
                let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap();
                pool.install(|| {
                    files.par_iter().for_each_init(TagsContext::new, |ctx, p| {
                        let mut acc = Acc::default();
                        parse_one(ctx, &langs, p, &mut acc);
                        let mut t = total.lock().unwrap();
                        t.bytes += acc.bytes; t.defs += acc.defs; t.refs += acc.refs;
                    });
                });
            }
            let t = total.into_inner().unwrap();
            println!(
                "mode={mode} threads={threads} files={n} parsed={} MiB={:.1} defs={} refs={} walk_ms={t_walk} load_ms={} parse_ms={} total_ms={} peak_mib={:.1}",
                files.len(), t.bytes as f64 / 1048576.0, t.defs, t.refs, t_load - t_walk,
                t0.elapsed().as_millis() - t_load, t0.elapsed().as_millis(), peak_ws_mib()
            );
        }
        _ => panic!("unknown mode"),
    }
}
