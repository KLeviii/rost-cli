//! Error type with stable, machine-readable codes and exit codes (FR-OUT-6).

use std::fmt;

/// All failures ROST reports. `code()` values are part of the public contract.
#[derive(Debug)]
pub enum Error {
    /// Invalid arguments or option combinations. Exit code 2.
    Usage(String),
    /// A path argument resolves outside the workspace root. Exit code 2.
    PathOutsideRoot(String),
    /// A path argument names a file on the sensitive-file deny-list. Exit code 2.
    SensitivePath(String),
    /// A path argument passes through a symbolic link or junction. Exit code 2.
    LinkNotFollowed(String),
    /// A path argument does not exist. Exit code 2.
    NotFound(String),
    /// A precondition is not met, such as `git` being unavailable. Exit code 3.
    Precondition { code: &'static str, message: String },
    /// Output did not fit the byte limit: items would be dropped under
    /// `--strict-limits`, or even the empty envelope is too large. `needed` is an
    /// upper estimate. Exit code 4.
    LimitExceeded { needed: usize, limit: usize },
    /// Unexpected I/O failure. Exit code 1.
    Io {
        context: String,
        source: std::io::Error,
    },
    /// Bug or invariant violation. Exit code 1.
    Internal(String),
}

impl Error {
    /// Stable identifier used in `rost.error/1` documents.
    pub fn code(&self) -> &'static str {
        match self {
            Error::Usage(_) => "usage",
            Error::PathOutsideRoot(_) => "path_outside_root",
            Error::SensitivePath(_) => "sensitive_path",
            Error::LinkNotFollowed(_) => "link_not_followed",
            Error::NotFound(_) => "not_found",
            Error::Precondition { code, .. } => code,
            Error::LimitExceeded { .. } => "limit_exceeded",
            Error::Io { .. } => "io",
            Error::Internal(_) => "internal",
        }
    }

    /// Process exit code for this error.
    pub fn exit_code(&self) -> i32 {
        match self {
            Error::Usage(_)
            | Error::PathOutsideRoot(_)
            | Error::SensitivePath(_)
            | Error::LinkNotFollowed(_)
            | Error::NotFound(_) => 2,
            Error::Precondition { .. } => 3,
            Error::LimitExceeded { .. } => 4,
            Error::Io { .. } | Error::Internal(_) => 1,
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Usage(m) | Error::Internal(m) => f.write_str(m),
            Error::PathOutsideRoot(p) => write!(f, "path is outside the workspace root: {p}"),
            Error::SensitivePath(p) => {
                write!(
                    f,
                    "refusing to read a file on the sensitive-file deny-list: {p}"
                )
            }
            Error::LinkNotFollowed(p) => {
                write!(f, "path passes through a symbolic link or junction: {p}")
            }
            Error::NotFound(p) => write!(f, "no such file or directory: {p}"),
            Error::Precondition { message, .. } => f.write_str(message),
            Error::LimitExceeded { needed, limit } => write!(
                f,
                "output needs about {needed} bytes but the limit is {limit}"
            ),
            Error::Io { context, source } => write!(f, "{context}: {source}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_and_exit_codes_are_stable() {
        let cases: [(Error, &str, i32); 9] = [
            (Error::SensitivePath(".env".into()), "sensitive_path", 2),
            (Error::LinkNotFollowed("l/x".into()), "link_not_followed", 2),
            (Error::NotFound("x".into()), "not_found", 2),
            (Error::Usage("x".into()), "usage", 2),
            (
                Error::PathOutsideRoot("../x".into()),
                "path_outside_root",
                2,
            ),
            (
                Error::Precondition {
                    code: "git_unavailable",
                    message: "no git".into(),
                },
                "git_unavailable",
                3,
            ),
            (
                Error::LimitExceeded {
                    needed: 10,
                    limit: 5,
                },
                "limit_exceeded",
                4,
            ),
            (
                Error::Io {
                    context: "read".into(),
                    source: std::io::Error::other("boom"),
                },
                "io",
                1,
            ),
            (Error::Internal("bug".into()), "internal", 1),
        ];
        for (e, code, exit) in cases {
            assert_eq!(e.code(), code);
            assert_eq!(e.exit_code(), exit);
            assert!(!e.to_string().is_empty());
        }
    }
}
