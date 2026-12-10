//! Spike S4: the same CLI surface with lexopt and hand-written help/validation.
use lexopt::prelude::*;

#[derive(Debug, Default)]
struct Opts {
    cmd: String, root: Option<String>, format: Option<String>, pretty: bool,
    max_results: Option<u32>, max_bytes: Option<u64>, budget: Option<u64>, max_file_bytes: Option<u64>,
    threads: Option<u16>, no_cache: bool, stats: bool, strict_limits: bool,
    depth: Option<u8>, file: Option<String>, name: Option<String>, prefix: bool, kind: Option<String>,
    include_source: bool, query: Option<String>, symbol: Vec<String>, path: Vec<String>, changed: bool,
    explain: bool, staged: bool, unstaged: bool, last: Option<u32>, since: Option<String>,
}

const HELP: &str = "rost - repository facts for AI coding agents

Usage: rost <COMMAND> [OPTIONS]

Commands:
  inspect   Project type, manifests, entry points, test layout
  symbols   Outline a file or find a symbol
  context   Ranked, byte-budgeted context for a query
  changes   Git changes mapped to symbols

Global options:
  --root PATH  --format json|jsonl|text  --pretty  --max-results N  --max-bytes N
  --budget N  --max-file-bytes N  --threads N  --no-cache  --stats  --strict-limits
";

fn parse() -> Result<Opts, lexopt::Error> {
    let mut o = Opts::default();
    let mut p = lexopt::Parser::from_env();
    while let Some(arg) = p.next()? {
        match arg {
            Value(v) if o.cmd.is_empty() => {
                let s = v.string()?;
                match s.as_str() {
                    "inspect" | "symbols" | "context" | "changes" => o.cmd = s,
                    _ => return Err(format!("unknown command '{s}'").into()),
                }
            }
            Long("help") | Short('h') => { print!("{HELP}"); std::process::exit(0) }
            Long("version") | Short('V') => { println!("rost 0.0.0"); std::process::exit(0) }
            Long("root") => o.root = Some(p.value()?.string()?),
            Long("format") => {
                let f = p.value()?.string()?;
                if !["json", "jsonl", "text"].contains(&f.as_str()) { return Err(format!("invalid --format '{f}'").into()); }
                o.format = Some(f)
            }
            Long("pretty") => o.pretty = true,
            Long("max-results") => o.max_results = Some(p.value()?.parse()?),
            Long("max-bytes") => o.max_bytes = Some(p.value()?.parse()?),
            Long("budget") => o.budget = Some(p.value()?.parse()?),
            Long("max-file-bytes") => o.max_file_bytes = Some(p.value()?.parse()?),
            Long("threads") => o.threads = Some(p.value()?.parse()?),
            Long("no-cache") => o.no_cache = true,
            Long("stats") => o.stats = true,
            Long("strict-limits") => o.strict_limits = true,
            Long("depth") if o.cmd == "inspect" => o.depth = Some(p.value()?.parse()?),
            Long("file") if o.cmd == "symbols" => o.file = Some(p.value()?.string()?),
            Long("name") if o.cmd == "symbols" => o.name = Some(p.value()?.string()?),
            Long("prefix") if o.cmd == "symbols" => o.prefix = true,
            Long("kind") if o.cmd == "symbols" => o.kind = Some(p.value()?.string()?),
            Long("include-source") if o.cmd == "symbols" => o.include_source = true,
            Long("query") if o.cmd == "context" => o.query = Some(p.value()?.string()?),
            Long("symbol") if o.cmd == "context" => o.symbol.push(p.value()?.string()?),
            Long("path") if o.cmd == "context" => o.path.push(p.value()?.string()?),
            Long("changed") if o.cmd == "context" => o.changed = true,
            Long("explain") if o.cmd == "context" => o.explain = true,
            Long("staged") if o.cmd == "changes" => o.staged = true,
            Long("unstaged") if o.cmd == "changes" => o.unstaged = true,
            Long("last") if o.cmd == "changes" => o.last = Some(p.value()?.parse()?),
            Long("since") if o.cmd == "changes" => o.since = Some(p.value()?.string()?),
            _ => return Err(arg.unexpected()),
        }
    }
    if o.cmd.is_empty() { return Err("missing command (try --help)".into()); }
    if o.cmd == "context" && o.query.is_none() { return Err("context requires --query".into()); }
    if o.file.is_some() && o.name.is_some() { return Err("--file conflicts with --name".into()); }
    Ok(o)
}

fn main() {
    match parse() {
        Ok(o) => println!("{o:?}"),
        Err(e) => { eprintln!("error: {e}"); std::process::exit(2) }
    }
}
