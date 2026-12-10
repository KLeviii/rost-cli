//! Spike S1: do the grammar crates load with tree-sitter 0.27, do their TAGS_QUERY
//! constants compile and yield definitions/references, and what do they cost?
//! Throwaway code. Usage: s1-grammars <dir-or-file>...

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Instant;
use tree_sitter_tags::{TagsConfiguration, TagsContext};

struct Lang {
    name: &'static str,
    exts: &'static [&'static str],
    config: TagsConfiguration,
}

#[derive(Default)]
struct Stats {
    files: u64,
    bytes: u64,
    defs: u64,
    refs: u64,
    errors: u64,
    nanos: u128,
    kinds: BTreeMap<String, u64>,
}

#[allow(unused_mut)]
fn languages() -> Vec<Lang> {
    let mut v: Vec<Lang> = Vec::new();
    let mut add = |name, exts, lang: tree_sitter::Language, q: &str| {
        let t = Instant::now();
        match TagsConfiguration::new(lang.clone(), q, "") {
            Ok(config) => {
                eprintln!(
                    "[load] {name:<5} abi={} query_ok compile={:?}",
                    lang.abi_version(),
                    t.elapsed()
                );
                v.push(Lang { name, exts, config });
            }
            Err(e) => eprintln!("[load] {name:<5} abi={} QUERY ERROR: {e:?}", lang.abi_version()),
        }
    };
    #[cfg(feature = "rust")]
    add("rust", &["rs"], tree_sitter_rust::LANGUAGE.into(), tree_sitter_rust::TAGS_QUERY);
    #[cfg(feature = "ts")]
    {
        // The TS grammar's tags.scm only covers TS-specific nodes; upstream intends it to be
        // combined with the JavaScript tags query. S1_COMBINE=1 tests that, plus an extra
        // ROST-owned pattern for `const x = () => ...` / `const x = function ...`.
        let combine = std::env::var("S1_COMBINE").is_ok();
        let extra = r#"
(lexical_declaration (variable_declarator name: (identifier) @name value: [(arrow_function) (function_expression)]) @definition.function)
(export_statement declaration: (lexical_declaration (variable_declarator name: (identifier) @name) @definition.constant))
"#;
        let q: String = if combine {
            #[cfg(feature = "js")]
            { format!("{}
{}
{}", tree_sitter_javascript::TAGS_QUERY, tree_sitter_typescript::TAGS_QUERY, extra) }
            #[cfg(not(feature = "js"))]
            { tree_sitter_typescript::TAGS_QUERY.to_string() }
        } else {
            tree_sitter_typescript::TAGS_QUERY.to_string()
        };
        add("ts", &["ts", "mts", "cts"], tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(), &q);
        add("tsx", &["tsx"], tree_sitter_typescript::LANGUAGE_TSX.into(), &q);
    }
    #[cfg(feature = "js")]
    add("js", &["js", "mjs", "cjs", "jsx"], tree_sitter_javascript::LANGUAGE.into(), tree_sitter_javascript::TAGS_QUERY);
    #[cfg(feature = "py")]
    add("py", &["py", "pyi"], tree_sitter_python::LANGUAGE.into(), tree_sitter_python::TAGS_QUERY);
    #[cfg(feature = "java")]
    add("java", &["java"], tree_sitter_java::LANGUAGE.into(), tree_sitter_java::TAGS_QUERY);
    #[cfg(feature = "php")]
    add("php", &["php"], tree_sitter_php::LANGUAGE_PHP.into(), tree_sitter_php::TAGS_QUERY);
    v
}

/// Extract the first <script> block of a Vue SFC. Returns (lang attr, byte offset, content).
/// Deliberately naive: good enough to test whether byte-offset mapping works.
fn vue_script(src: &[u8]) -> Option<(String, usize, &[u8])> {
    let s = std::str::from_utf8(src).ok()?;
    let start = s.find("<script")?;
    let tag_end = start + s[start..].find('>')? + 1;
    let tag = &s[start..tag_end];
    let lang = if tag.contains("lang=\"ts\"") || tag.contains("lang='ts'") { "ts" } else { "js" };
    let end = tag_end + s[tag_end..].find("</script>")?;
    Some((lang.to_string(), tag_end, &src[tag_end..end]))
}

fn walk(p: &Path, out: &mut Vec<PathBuf>) {
    if p.is_file() {
        out.push(p.to_path_buf());
        return;
    }
    let Ok(rd) = std::fs::read_dir(p) else { return };
    for e in rd.flatten() {
        let path = e.path();
        let name = e.file_name();
        let n = name.to_string_lossy();
        if n.starts_with('.') || n == "node_modules" || n == "target" || n == "dist" {
            continue;
        }
        let Ok(ft) = e.file_type() else { continue };
        if ft.is_dir() {
            walk(&path, out);
        } else if ft.is_file() {
            out.push(path);
        }
    }
}

fn main() {
    let langs = languages();
    let mut files = Vec::new();
    for a in std::env::args().skip(1) {
        walk(Path::new(&a), &mut files);
    }
    files.sort();
    let mut ctx = TagsContext::new();
    let mut stats: BTreeMap<&str, Stats> = BTreeMap::new();
    let mut vue_ok = 0u64;
    let mut vue_files = 0u64;
    let mut sample_printed: BTreeMap<&str, u32> = BTreeMap::new();

    for f in &files {
        let ext = f.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        let Ok(src) = std::fs::read(f) else { continue };
        if src.len() > 1 << 20 {
            continue;
        }
        let (lang, base, body): (&Lang, usize, &[u8]) = if ext == "vue" {
            vue_files += 1;
            let Some((l, off, body)) = vue_script(&src) else { continue };
            let Some(lang) = langs.iter().find(|x| x.name == l) else { continue };
            (lang, off, body)
        } else {
            let Some(lang) = langs.iter().find(|x| x.exts.contains(&ext.as_str())) else { continue };
            (lang, 0, &src[..])
        };
        let key: &str = if ext == "vue" { "vue" } else { lang.name };
        let st = stats.entry(key).or_default();
        st.files += 1;
        st.bytes += body.len() as u64;
        let t = Instant::now();
        if std::env::var("S1_PARSE_ONLY").is_ok() {
            ctx.parser.set_language(&lang.config.language).unwrap();
            let tree = ctx.parser.parse(body, None);
            if tree.map(|t| t.root_node().has_error()).unwrap_or(true) {
                st.errors += 1;
            }
            st.nanos += t.elapsed().as_nanos();
            continue;
        }
        match ctx.generate_tags(&lang.config, body, None) {
            Ok((iter, has_error)) => {
                if has_error {
                    st.errors += 1;
                }
                let mut defs_here = 0;
                for tag in iter.flatten() {
                    let kind = lang.config.syntax_type_name(tag.syntax_type_id).to_string();
                    let name = String::from_utf8_lossy(&body[tag.name_range.clone()]).to_string();
                    if tag.is_definition {
                        st.defs += 1;
                        defs_here += 1;
                        *st.kinds.entry(format!("def:{kind}")).or_default() += 1;
                    } else {
                        st.refs += 1;
                        *st.kinds.entry(format!("ref:{kind}")).or_default() += 1;
                    }
                    let shown = sample_printed.entry(key).or_default();
                    if *shown < 4 && tag.is_definition {
                        *shown += 1;
                        // Line numbers in the original file, proving offset mapping for Vue.
                        let line = src[..base + tag.range.start].iter().filter(|&&b| b == b'\n').count() + 1;
                        eprintln!("[sample] {key:<5} {}:{} {kind} {name}", f.display(), line);
                    }
                }
                if ext == "vue" && defs_here > 0 {
                    vue_ok += 1;
                }
            }
            Err(e) => {
                eprintln!("[error] {}: {e:?}", f.display());
                st.errors += 1;
            }
        }
        st.nanos += t.elapsed().as_nanos();
    }

    println!("lang   files     KiB    defs    refs  err_files  MiB/s");
    for (k, s) in &stats {
        let mibs = if s.nanos > 0 { (s.bytes as f64 / 1048576.0) / (s.nanos as f64 / 1e9) } else { 0.0 };
        println!(
            "{k:<5} {:>6} {:>7} {:>7} {:>7} {:>10} {:>6.1}",
            s.files, s.bytes / 1024, s.defs, s.refs, s.errors, mibs
        );
    }
    for (k, s) in &stats {
        let top: Vec<String> = s.kinds.iter().map(|(a, b)| format!("{a}={b}")).collect();
        println!("kinds {k}: {}", top.join(" "));
    }
    if vue_files > 0 {
        println!("vue: {vue_files} files, {vue_ok} with >=1 definition from <script>");
    }
}
