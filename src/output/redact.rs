//! Secret redaction (FR-SEC-6, ADR-0009).
//!
//! Every output item passes through [`redact_json`] before budgeting, so any
//! command that copies repository text (manifest scripts today, source excerpts
//! later) is covered. Matches are replaced by `«redacted:kind»` and counted.
//!
//! This is a safety net for high-confidence patterns, not a guarantee: secrets
//! without a recognizable shape (plain passwords, custom tokens) pass through.
//! The sensitive-file deny-list in `workspace` is the primary control.

use std::borrow::Cow;
use std::sync::OnceLock;

use regex::{Captures, Regex};

/// A JSON string body: any character except `"` and `\`, or an escape pair.
/// Used so a match can span escaped newlines but never leave the string.
const JSON_CHARS: &str = r#"(?:[^"\\]|\\.)"#;

struct Pattern {
    kind: &'static str,
    regex: Regex,
    /// Capture group to replace; 0 replaces the whole match.
    group: usize,
}

fn patterns() -> &'static [Pattern] {
    static PATTERNS: OnceLock<Vec<Pattern>> = OnceLock::new();
    PATTERNS.get_or_init(|| {
        let key_block = format!(
            "-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----(?:{JSON_CHARS}*?-----END [A-Z0-9 ]*PRIVATE KEY-----|{JSON_CHARS}*)"
        );
        let table: Vec<(&'static str, String, usize)> = vec![
            ("private_key", key_block, 0),
            ("aws_access_key_id", r"(?:AKIA|ASIA)[A-Z0-9]{16}".into(), 0),
            ("github_token", r"(?:ghp|gho|ghu|ghs|ghr)_[A-Za-z0-9]{36,}".into(), 0),
            ("github_token", r"github_pat_[A-Za-z0-9_]{60,}".into(), 0),
            ("gitlab_token", r"glpat-[A-Za-z0-9_\-]{20,}".into(), 0),
            ("slack_token", r"xox[abposr]-[A-Za-z0-9\-]{10,}".into(), 0),
            ("stripe_key", r"(?:sk|rk)_live_[A-Za-z0-9]{24,}".into(), 0),
            ("google_api_key", r"AIza[0-9A-Za-z_\-]{35}".into(), 0),
            ("anthropic_key", r"sk-ant-[A-Za-z0-9_\-]{20,}".into(), 0),
            ("openai_key", r"sk-(?:proj|svcacct|admin)-[A-Za-z0-9_\-]{20,}".into(), 0),
            ("npm_token", r"npm_[A-Za-z0-9]{36}".into(), 0),
            (
                "jwt",
                r"eyJ[A-Za-z0-9_\-]{8,}\.eyJ[A-Za-z0-9_\-]{8,}\.[A-Za-z0-9_\-]{8,}".into(),
                0,
            ),
            // Password in a URL: scheme://user:PASSWORD@host. ASCII classes
            // only: the release build has no Unicode tables (`\s` would not parse).
            (
                "url_password",
                r#"[A-Za-z][A-Za-z0-9+.\-]*://[^ \t\r\n/:@"\\]+:([^ \t\r\n/@"\\]+)@"#.into(),
                1,
            ),
        ];
        table
            .into_iter()
            .map(|(kind, pattern, group)| Pattern {
                kind,
                // Built-in constants covered by tests; a failure here is a bug.
                regex: Regex::new(&pattern)
                    .unwrap_or_else(|e| panic!("invalid redaction pattern {kind}: {e}")),
                group,
            })
            .collect()
    })
}

/// Redact secrets in a plain string. Returns the text and the number of matches.
pub fn redact(text: &str) -> (Cow<'_, str>, usize) {
    let mut out = Cow::Borrowed(text);
    let mut count = 0;
    for p in patterns() {
        if !p.regex.is_match(&out) {
            continue;
        }
        let replaced = p
            .regex
            .replace_all(&out, |c: &Captures<'_>| {
                let whole = c.get(0).map_or("", |m| m.as_str());
                if p.group != 0 && c.get(p.group).is_some_and(|m| is_placeholder(m.as_str())) {
                    return whole.to_string();
                }
                count += 1;
                let marker = format!("«redacted:{}»", p.kind);
                if p.group == 0 {
                    return marker;
                }
                let (start, end) = c.get(p.group).map_or((0, 0), |m| (m.start(), m.end()));
                let base = c.get(0).map_or(0, |m| m.start());
                format!("{}{marker}{}", &whole[..start - base], &whole[end - base..])
            })
            .into_owned();
        out = Cow::Owned(replaced);
    }
    (out, count)
}

/// Documentation placeholders and variable references in URL passwords, such
/// as `user:password@` or `user:${DB_PASSWORD}@`. Redacting them only adds noise.
/// Only whole-value forms count, so `$uperS3cret` or `%21abc` are still redacted.
fn is_placeholder(value: &str) -> bool {
    const WORDS: &[&str] = &["password", "pass", "passwd", "pwd", "secret", "pw"];
    let env_name = |s: &str| {
        s.chars()
            .next()
            .is_some_and(|c| c.is_ascii_uppercase() || c == '_')
            && s.chars()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
    };
    let wrapped = |open: &str, close: &str| {
        value.len() > open.len() + close.len() && value.starts_with(open) && value.ends_with(close)
    };
    // Already replaced by an earlier pattern: do not count it twice.
    value.starts_with("«redacted:")
        || wrapped("${", "}")
        || wrapped("{{", "}}")
        || wrapped("<", ">")
        || value.strip_prefix('$').is_some_and(env_name)
        || (wrapped("%", "%")
            && value[1..value.len() - 1]
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_'))
        || WORDS.iter().any(|w| value.eq_ignore_ascii_case(w))
        || value.chars().all(|c| c == '*' || c == 'x' || c == 'X')
}

/// Redact secrets inside serialized JSON. Patterns never match `"` or a lone
/// `\`, so the result stays valid JSON; callers still re-validate it.
pub(crate) fn redact_json(json: &str) -> (Cow<'_, str>, usize) {
    redact(json)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(text: &str) -> (String, usize) {
        let (out, n) = redact(text);
        (out.into_owned(), n)
    }

    #[test]
    fn redacts_known_shapes() {
        // Prefix and body are joined at run time, so the source holds no token
        // that secret scanners would flag.
        let cases = [
            ("AKIA", "IOSFODNN7EXAMPLE", "aws_access_key_id"),
            (
                "ghp_",
                "0123456789abcdefghijABCDEFGHIJ012345",
                "github_token",
            ),
            ("glpat-", "abcdefghij0123456789", "gitlab_token"),
            ("xoxb-", "1234567890-abcdefghij", "slack_token"),
            ("sk_live_", "0123456789abcdefghijABCD", "stripe_key"),
            (
                "AIza",
                "SyA0123456789abcdefghijklmnopqrstuv",
                "google_api_key",
            ),
            ("sk-ant-", "api03-abcdefghij0123456789", "anthropic_key"),
            ("sk-proj-", "abcdefghij0123456789xyz", "openai_key"),
            ("npm_", "0123456789abcdefghijABCDEFGHIJ012345", "npm_token"),
            (
                "eyJ",
                "hbGciOiJIUzI1.eyJzdWIiOiIxMjM0.SflKxwRJSMeKKF2QT4",
                "jwt",
            ),
        ];
        for (prefix, body, kind) in cases {
            let secret = format!("{prefix}{body}");
            let (out, n) = kinds(&format!("TOKEN={secret} jest"));
            assert_eq!(n, 1, "{secret}");
            assert_eq!(out, format!("TOKEN=«redacted:{kind}» jest"));
        }
    }

    #[test]
    fn url_password_keeps_user_and_host() {
        let (out, n) = kinds("git clone https://deploy:s3cr3t-Pass@example.com/repo.git");
        assert_eq!(n, 1);
        assert_eq!(
            out,
            "git clone https://deploy:«redacted:url_password»@example.com/repo.git"
        );
    }

    #[test]
    fn url_password_placeholders_are_whole_value_only() {
        for (text, redacted) in [
            ("https://u:$uperS3cret@h/", true),
            ("https://u:%21abc@h/", true),
            ("https://u:hunter2@h/", true),
            ("https://u:${DB_PASSWORD}@h/", false),
            ("https://u:$DB_PASSWORD@h/", false),
            ("https://u:%DB_PASS%@h/", false),
            ("https://u:{{ secret }}@h/", false),
            ("https://u:<password>@h/", false),
            ("https://u:PASSWORD@h/", false),
        ] {
            assert_eq!(redact(text).1, usize::from(redacted), "{text}");
        }
    }

    #[test]
    fn a_secret_is_counted_once() {
        let (out, n) = kinds(&format!(
            "https://x:{}{}@github.com/r",
            "ghp_", "0123456789abcdefghijABCDEFGHIJ012345"
        ));
        assert_eq!(n, 1);
        assert_eq!(out, "https://x:«redacted:github_token»@github.com/r");
    }

    #[test]
    fn private_key_blocks_in_json_text() {
        let json = r#"{"x":"a -----BEGIN RSA PRIVATE KEY-----\nMIIEow\nIBAAK\n-----END RSA PRIVATE KEY----- b","y":"-----BEGIN PRIVATE KEY-----\nMIIE\"cut"}"#;
        let (out, n) = redact_json(json);
        assert_eq!(n, 2);
        assert_eq!(
            out,
            r#"{"x":"a «redacted:private_key» b","y":"«redacted:private_key»"}"#
        );
        serde_json::from_str::<serde_json::Value>(&out).expect("still valid JSON");
    }

    #[test]
    fn leaves_ordinary_text_alone() {
        for text in [
            "vitest run --coverage",
            "cargo test --workspace",
            "https://example.com/path?a=b",
            "mailto:user@example.com",
            "sk-short",
            "AKIA-not-a-key",
            "the ghp_ prefix alone",
            "postgres://localhost:5432/db",
            "eyJ.eyJ.x",
            "http://username:password@example.com/",
            "redis://user:${REDIS_PASSWORD}@localhost:6379",
            "https://u:****@host/",
        ] {
            let (out, n) = kinds(text);
            assert_eq!((out.as_str(), n), (text, 0), "{text}");
        }
    }

    #[test]
    fn escaped_newline_before_token_is_still_redacted() {
        let json = format!(
            r#"{{"s":"line\n{}{}"}}"#,
            "ghp_", "0123456789abcdefghijABCDEFGHIJ012345"
        );
        let (out, n) = redact_json(&json);
        assert_eq!(n, 1);
        assert_eq!(out, r#"{"s":"line\n«redacted:github_token»"}"#);
    }
}
