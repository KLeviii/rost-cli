//! ROST: local-first, deterministic repository facts for AI coding agents.
//!
//! The library is the single home of ROST's logic. The `rost` binary and the
//! planned MCP adapter are thin layers over it (ADR-0001). Allowed dependencies
//! between modules are enforced by `tests/architecture.rs`.

pub mod app;
pub mod cli;
pub mod error;
pub mod git;
pub mod index;
pub mod lang;
pub mod limits;
pub mod output;
pub mod project;
pub mod rank;
pub mod workspace;

pub use error::Error;

/// Version of this build, as declared in `Cargo.toml`.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
