//! Resource and output limits shared by every layer (FR-OUT-5, NFR-4, NFR-5).

use crate::error::Error;

/// Smallest accepted `--max-bytes`. Below this even an empty envelope does not fit.
pub const MIN_MAX_BYTES: usize = 1024;
/// Hard ceiling for `--max-bytes`, regardless of what a caller asks for.
/// Stays below Claude Code's 30,000-character default for Bash output (AGENT_INTEGRATION §3.3).
pub const MAX_MAX_BYTES: usize = 28_000;
/// Default output cap for `rost context`.
pub const DEFAULT_CONTEXT_BYTES: usize = 16 * 1024;
/// Default output cap for every other command.
pub const DEFAULT_OTHER_BYTES: usize = 24 * 1024;
/// Default skip threshold for individual files.
pub const DEFAULT_MAX_FILE_BYTES: u64 = 1024 * 1024;
/// Upper bound for the default thread count.
pub const DEFAULT_MAX_THREADS: usize = 8;

/// Bytes per estimated token (ADR-0003). Starting value, to be calibrated offline.
/// Expressed as a ratio of integers so the arithmetic stays exact: 3.5 = 7 / 2.
const BYTES_PER_TOKEN_NUM: usize = 7;
const BYTES_PER_TOKEN_DEN: usize = 2;
/// Disclosed in every output next to the estimate.
pub const TOKEN_METHOD: &str = "bytes/3.5";

/// Which command the limits are for; selects defaults.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandKind {
    Inspect,
    Symbols,
    Context,
    Changes,
}

impl CommandKind {
    fn default_max_bytes(self) -> usize {
        match self {
            CommandKind::Context => DEFAULT_CONTEXT_BYTES,
            CommandKind::Inspect | CommandKind::Symbols | CommandKind::Changes => {
                DEFAULT_OTHER_BYTES
            }
        }
    }

    fn default_max_results(self) -> usize {
        match self {
            CommandKind::Context => 30,
            CommandKind::Symbols => 100,
            CommandKind::Inspect | CommandKind::Changes => 200,
        }
    }
}

/// Validated limits for one invocation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Limits {
    pub max_results: usize,
    pub max_bytes: usize,
    pub max_file_bytes: u64,
    pub threads: usize,
    /// Fail with exit code 4 instead of truncating.
    pub strict: bool,
    /// Set when `max_bytes` came from `--budget` (estimated tokens).
    pub budget_tokens: Option<usize>,
}

/// Raw, unvalidated limit requests (from CLI flags or MCP arguments).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LimitRequest {
    pub max_results: Option<usize>,
    pub max_bytes: Option<usize>,
    pub budget_tokens: Option<usize>,
    pub max_file_bytes: Option<u64>,
    pub threads: Option<usize>,
    pub strict: bool,
}

impl Limits {
    /// Validate a request against defaults and hard bounds.
    ///
    /// `available_threads` is passed in (instead of queried here) so the result is
    /// deterministic in tests.
    pub fn resolve(
        kind: CommandKind,
        req: &LimitRequest,
        available_threads: usize,
    ) -> Result<Limits, Error> {
        if req.max_bytes.is_some() && req.budget_tokens.is_some() {
            return Err(Error::Usage(
                "--max-bytes and --budget cannot be combined".into(),
            ));
        }
        let max_bytes = match (req.max_bytes, req.budget_tokens) {
            (Some(b), _) => b,
            (None, Some(t)) => tokens_to_bytes(t),
            (None, None) => kind.default_max_bytes(),
        };
        if max_bytes < MIN_MAX_BYTES {
            return Err(Error::Usage(format!(
                "output limit {max_bytes} bytes is below the minimum of {MIN_MAX_BYTES}"
            )));
        }
        let max_bytes = max_bytes.min(MAX_MAX_BYTES);
        let max_results = req.max_results.unwrap_or(kind.default_max_results());
        if max_results == 0 {
            return Err(Error::Usage("--max-results must be at least 1".into()));
        }
        let threads = match req.threads {
            Some(0) => return Err(Error::Usage("--threads must be at least 1".into())),
            Some(n) => n,
            None => available_threads.clamp(1, DEFAULT_MAX_THREADS),
        };
        Ok(Limits {
            max_results,
            max_bytes,
            max_file_bytes: req.max_file_bytes.unwrap_or(DEFAULT_MAX_FILE_BYTES),
            threads,
            strict: req.strict,
            budget_tokens: req.budget_tokens,
        })
    }
}

/// Estimated tokens for a byte count: `ceil(bytes / 3.5)` (ADR-0003).
pub fn estimate_tokens(bytes: usize) -> usize {
    (bytes * BYTES_PER_TOKEN_DEN).div_ceil(BYTES_PER_TOKEN_NUM)
}

/// Byte limit for an estimated token budget: `floor(tokens * 3.5)`.
pub fn tokens_to_bytes(tokens: usize) -> usize {
    tokens.saturating_mul(BYTES_PER_TOKEN_NUM) / BYTES_PER_TOKEN_DEN
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req() -> LimitRequest {
        LimitRequest::default()
    }

    #[test]
    fn defaults_per_command() {
        let c = Limits::resolve(CommandKind::Context, &req(), 12).expect("test setup");
        assert_eq!((c.max_bytes, c.max_results, c.threads), (16384, 30, 8));
        let s = Limits::resolve(CommandKind::Symbols, &req(), 4).expect("test setup");
        assert_eq!((s.max_bytes, s.max_results, s.threads), (24576, 100, 4));
    }

    #[test]
    fn max_bytes_is_clamped_to_ceiling() {
        let r = LimitRequest {
            max_bytes: Some(1_000_000),
            ..req()
        };
        let l = Limits::resolve(CommandKind::Context, &r, 1).expect("test setup");
        assert_eq!(l.max_bytes, MAX_MAX_BYTES);
    }

    #[test]
    fn boundary_values() {
        let at_min = LimitRequest {
            max_bytes: Some(MIN_MAX_BYTES),
            ..req()
        };
        assert!(Limits::resolve(CommandKind::Context, &at_min, 1).is_ok());
        let below = LimitRequest {
            max_bytes: Some(MIN_MAX_BYTES - 1),
            ..req()
        };
        assert!(matches!(
            Limits::resolve(CommandKind::Context, &below, 1),
            Err(Error::Usage(_))
        ));
        let zero_results = LimitRequest {
            max_results: Some(0),
            ..req()
        };
        assert!(Limits::resolve(CommandKind::Context, &zero_results, 1).is_err());
        let zero_threads = LimitRequest {
            threads: Some(0),
            ..req()
        };
        assert!(Limits::resolve(CommandKind::Context, &zero_threads, 1).is_err());
        let no_cpus = Limits::resolve(CommandKind::Context, &req(), 0).expect("test setup");
        assert_eq!(no_cpus.threads, 1);
    }

    #[test]
    fn budget_converts_and_conflicts() {
        let r = LimitRequest {
            budget_tokens: Some(4000),
            ..req()
        };
        let l = Limits::resolve(CommandKind::Context, &r, 1).expect("test setup");
        assert_eq!(l.max_bytes, 14000);
        assert_eq!(l.budget_tokens, Some(4000));
        let both = LimitRequest {
            budget_tokens: Some(4000),
            max_bytes: Some(5000),
            ..req()
        };
        assert!(Limits::resolve(CommandKind::Context, &both, 1).is_err());
    }

    #[test]
    fn token_estimate_rounds_up() {
        assert_eq!(estimate_tokens(0), 0);
        assert_eq!(estimate_tokens(1), 1);
        assert_eq!(estimate_tokens(7), 2);
        assert_eq!(estimate_tokens(8), 3);
        assert_eq!(estimate_tokens(16384), 4682);
        assert_eq!(tokens_to_bytes(usize::MAX), usize::MAX / 2);
    }
}
