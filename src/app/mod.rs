//! Use cases. The only module that composes the domain modules (ARCHITECTURE §4).
//! Each use case returns the finished compact JSON document.

mod changes;
mod context;
mod inspect;
mod symbols;

use std::ffi::OsString;
use std::path::PathBuf;

/// Re-exported so adapters depend only on `app` (ARCHITECTURE §4).
pub use crate::limits::LimitRequest;
pub use crate::workspace::ROOT_ENV_VAR;

pub use changes::{ChangesRequest, SCHEMA as CHANGES_SCHEMA, changes};
pub use context::{ContextRequest, SCHEMA as CONTEXT_SCHEMA, context};
pub use inspect::{
    DEFAULT_DEPTH as DEFAULT_DEPTH_INSPECT, InspectRequest, MAX_DEPTH as MAX_DEPTH_INSPECT,
    SCHEMA as INSPECT_SCHEMA, inspect,
};

pub use crate::lang::KINDS as SYMBOL_KINDS;
pub use symbols::{SCHEMA as SYMBOLS_SCHEMA, SymbolsRequest, symbols};

/// How to find the workspace root (FR-WS-1). Collected by the adapter, so the
/// core reads no environment variables itself.
#[derive(Debug, Clone, Default)]
pub struct RootRequest {
    /// `--root`.
    pub explicit: Option<PathBuf>,
    /// Value of `ROST_ROOT`.
    pub env: Option<OsString>,
    pub cwd: PathBuf,
}
