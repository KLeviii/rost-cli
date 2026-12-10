//! Spike S4: the planned ROST CLI surface expressed with clap derive.
use clap::{Args, Parser, Subcommand, ValueEnum};

#[derive(Parser, Debug)]
#[command(name = "rost", version, about = "Repository facts for AI coding agents")]
struct Cli {
    #[command(flatten)]
    global: Global,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Args, Debug)]
struct Global {
    #[arg(long, global = true)] root: Option<std::path::PathBuf>,
    #[arg(long, global = true, value_enum)] format: Option<Format>,
    #[arg(long, global = true)] pretty: bool,
    #[arg(long, global = true)] max_results: Option<u32>,
    #[arg(long, global = true)] max_bytes: Option<u64>,
    #[arg(long, global = true)] budget: Option<u64>,
    #[arg(long, global = true)] max_file_bytes: Option<u64>,
    #[arg(long, global = true)] threads: Option<u16>,
    #[arg(long, global = true)] no_cache: bool,
    #[arg(long, global = true)] stats: bool,
    #[arg(long, global = true)] strict_limits: bool,
}

#[derive(ValueEnum, Clone, Debug)]
enum Format { Json, Jsonl, Text }

#[derive(Subcommand, Debug)]
enum Cmd {
    /// Project type, manifests, entry points, test layout
    Inspect { #[arg(long)] depth: Option<u8> },
    /// Outline a file or find a symbol
    Symbols {
        #[arg(long, conflicts_with = "name")] file: Option<String>,
        #[arg(long)] name: Option<String>,
        #[arg(long)] prefix: bool,
        #[arg(long)] kind: Option<String>,
        #[arg(long)] include_source: bool,
    },
    /// Ranked, byte-budgeted context for a query
    Context {
        #[arg(long)] query: String,
        #[arg(long)] symbol: Vec<String>,
        #[arg(long)] path: Vec<String>,
        #[arg(long)] changed: bool,
        #[arg(long)] explain: bool,
    },
    /// Git changes mapped to symbols
    Changes {
        #[arg(long)] staged: bool,
        #[arg(long)] unstaged: bool,
        #[arg(long)] last: Option<u32>,
        #[arg(long)] since: Option<String>,
    },
}

fn main() {
    let cli = Cli::parse();
    println!("{cli:?}");
}
