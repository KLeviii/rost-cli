//! `rost` entry point. All work happens in the library (ADR-0001).

fn main() -> std::process::ExitCode {
    rost::cli::run()
}
