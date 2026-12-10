//! Command-line adapter: parses arguments, calls `app`, renders the result.
//! Contains no business logic (ARCHITECTURE §4).

use std::io::{IsTerminal, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use clap::error::ErrorKind;
use clap::{Args, Parser, Subcommand, ValueEnum};

use crate::app::{
    self, ChangesRequest, ContextRequest, InspectRequest, LimitRequest, ROOT_ENV_VAR, RootRequest,
    SymbolsRequest,
};
use crate::error::Error;
use crate::output::{pretty, render_error, render_jsonl, render_text};

/// Repository facts for AI coding agents. Deterministic, local-only, read-only.
#[derive(Parser, Debug)]
#[command(
    name = "rost",
    bin_name = "rost",
    version = crate::VERSION,
    about,
    arg_required_else_help = true,
    subcommand_required = true
)]
struct Cli {
    #[command(flatten)]
    global: Global,
    #[command(subcommand)]
    command: Command,
}

#[derive(Args, Debug)]
struct Global {
    /// Workspace root [default: $ROST_ROOT, else nearest .git ancestor, else current directory]
    #[arg(long, global = true, value_name = "PATH")]
    root: Option<PathBuf>,
    /// Output format [default: json when stdout is not a terminal, else text]
    #[arg(long, global = true, value_enum)]
    format: Option<Format>,
    /// Indent JSON output (the byte limit applies to the compact form)
    #[arg(long, global = true)]
    pretty: bool,
    /// Maximum number of result items
    #[arg(long, global = true, value_name = "N")]
    max_results: Option<usize>,
    /// Hard limit on output size in bytes (compact JSON)
    #[arg(long, global = true, value_name = "N", conflicts_with = "budget")]
    max_bytes: Option<usize>,
    /// Output limit as estimated tokens (converted to bytes at 3.5 bytes per token)
    #[arg(long, global = true, value_name = "TOKENS")]
    budget: Option<usize>,
    /// Skip files larger than this many bytes [default: 1048576]
    #[arg(long, global = true, value_name = "N")]
    max_file_bytes: Option<u64>,
    /// Worker threads [default: number of CPUs, at most 8]
    #[arg(long, global = true, value_name = "N")]
    threads: Option<usize>,
    /// Reserved: there is no cache yet
    #[arg(long, global = true)]
    no_cache: bool,
    /// Add timings and counters (output is then not deterministic)
    #[arg(long, global = true)]
    stats: bool,
    /// Fail with exit code 4 instead of truncating output
    #[arg(long, global = true)]
    strict_limits: bool,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, ValueEnum)]
enum Format {
    Json,
    /// Header line, then one line per item
    Jsonl,
    Text,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// Project overview: ecosystems, frameworks, entry points, tests, languages, docs, directories
    Inspect {
        /// Depth of the directory map (1-8)
        #[arg(long, default_value_t = app::DEFAULT_DEPTH_INSPECT, value_name = "N")]
        depth: usize,
    },
    /// Outline of one file (--file), or definitions and uses of a name across the workspace (--name)
    Symbols {
        /// File to outline, relative to the root
        #[arg(
            long,
            value_name = "PATH",
            required_unless_present = "name",
            conflicts_with = "name"
        )]
        file: Option<String>,
        /// Identifier to look up; uses are matched by name, not by type
        #[arg(long, value_name = "NAME")]
        name: Option<String>,
        /// Match names that start with NAME (at least 2 characters)
        #[arg(long, requires = "name")]
        prefix: bool,
        /// Keep only one kind of definition (references are not filtered)
        #[arg(long, value_name = "KIND", value_parser = clap::builder::PossibleValuesParser::new(app::SYMBOL_KINDS))]
        kind: Option<String>,
        /// Attach the source lines of each item
        #[arg(long)]
        include_source: bool,
    },
    /// Ranked files and definitions relevant to a query, with the reasons for each
    Context {
        /// Free text; split into identifier terms (no synonyms, no inference)
        #[arg(long, value_name = "TEXT")]
        query: Option<String>,
        /// Definition name to seed the ranking with (repeatable)
        #[arg(long = "symbol", value_name = "NAME")]
        symbols: Vec<String>,
        /// Glob of paths to seed the ranking with (repeatable)
        #[arg(long = "path", value_name = "GLOB")]
        paths: Vec<String>,
        /// Add raw signal values and the next rejected candidates
        #[arg(long)]
        explain: bool,
        /// Seed with files changed in Git (staged, unstaged, untracked)
        #[arg(long)]
        changed: bool,
        /// Ranking profile (benchmark baselines)
        #[arg(long, hide = true, value_parser = ["fused", "lexical", "graph"])]
        rank: Option<String>,
    },
    /// Current Git changes with changed definitions, related tests and dependents; or recent commits
    Changes {
        /// Only changes staged in the index
        #[arg(long, conflicts_with = "unstaged")]
        staged: bool,
        /// Only changes not staged (including untracked files)
        #[arg(long)]
        unstaged: bool,
        /// The last N commits instead of the working tree
        #[arg(long, value_name = "N", conflicts_with_all = ["since", "staged", "unstaged"])]
        last: Option<usize>,
        /// Commits after REV up to HEAD instead of the working tree
        #[arg(long, value_name = "REV", conflicts_with_all = ["staged", "unstaged"])]
        since: Option<String>,
    },
}

/// Run the CLI with the process arguments and environment.
pub fn run() -> ExitCode {
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(e) if matches!(e.kind(), ErrorKind::DisplayHelp | ErrorKind::DisplayVersion) => {
            e.exit()
        }
        Err(e) => {
            // Human text on stderr, rost.error/1 on stdout (FR-OUT-6).
            let _ = e.print();
            return fail(&Error::Usage(usage_message(&e)), false);
        }
    };
    let format = cli
        .global
        .format
        .unwrap_or(if std::io::stdout().is_terminal() {
            Format::Text
        } else {
            Format::Json
        });
    let result = execute(&cli);
    match result {
        Ok(json) => {
            let rendered = match format {
                Format::Json if cli.global.pretty => pretty(&json),
                Format::Json => json,
                Format::Jsonl => render_jsonl(&json),
                Format::Text => render_text(&json).trim_end().to_string(),
            };
            let mut out = std::io::stdout().lock();
            // A closed stdout (for example `| head`) is not an error worth reporting.
            let _ = writeln!(out, "{rendered}");
            let _ = out.flush();
            ExitCode::SUCCESS
        }
        Err(e) => fail(&e, true),
    }
}

fn execute(cli: &Cli) -> Result<String, Error> {
    let g = &cli.global;
    let cwd = std::env::current_dir().map_err(|source| Error::Io {
        context: "cannot read the current directory".into(),
        source,
    })?;
    let root = RootRequest {
        explicit: g.root.clone(),
        env: std::env::var_os(ROOT_ENV_VAR),
        cwd,
    };
    let limits = LimitRequest {
        max_results: g.max_results,
        max_bytes: g.max_bytes,
        budget_tokens: g.budget,
        max_file_bytes: g.max_file_bytes,
        threads: g.threads,
        strict: g.strict_limits,
    };
    let available_threads = std::thread::available_parallelism().map_or(1, usize::from);
    match &cli.command {
        Command::Inspect { depth } => app::inspect(&InspectRequest {
            root,
            limits,
            depth: *depth,
            stats: g.stats,
            available_threads,
        }),
        Command::Symbols {
            file,
            name,
            prefix,
            kind,
            include_source,
        } => app::symbols(&SymbolsRequest {
            root,
            limits,
            file: file.clone(),
            name: name.clone(),
            prefix: *prefix,
            kind: kind.clone(),
            include_source: *include_source,
            stats: g.stats,
            available_threads,
        }),
        Command::Context {
            query,
            symbols,
            paths,
            explain,
            changed,
            rank,
        } => app::context(&ContextRequest {
            root,
            limits,
            query: query.clone(),
            symbols: symbols.clone(),
            paths: paths.clone(),
            explain: *explain,
            changed: *changed,
            rank: rank.clone(),
            stats: g.stats,
            available_threads,
        }),
        Command::Changes {
            staged,
            unstaged,
            last,
            since,
        } => app::changes(&ChangesRequest {
            root,
            limits,
            staged: *staged,
            unstaged: *unstaged,
            last: *last,
            since: since.clone(),
            stats: g.stats,
            available_threads,
        }),
    }
}

/// One-line summary of a clap usage error, without styling or the help text.
fn usage_message(e: &clap::Error) -> String {
    if e.kind() == ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand {
        return "no command given".into();
    }
    let rendered = e.render().to_string();
    let first = rendered.lines().next().unwrap_or_default();
    let first = first.strip_prefix("error: ").unwrap_or(first).trim();
    if first.is_empty() {
        "invalid arguments".into()
    } else {
        first.to_string()
    }
}

/// Report `error` as JSON on stdout (and as text on stderr) and return its exit code.
fn fail(error: &Error, human: bool) -> ExitCode {
    if human {
        let _ = writeln!(std::io::stderr().lock(), "rost: error: {error}");
    }
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{}", render_error(error));
    let _ = out.flush();
    ExitCode::from(u8::try_from(error.exit_code()).unwrap_or(1))
}
