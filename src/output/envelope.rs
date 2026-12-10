//! The common response envelope (AGENT_INTEGRATION §2.3) and error documents (§2.4).

use serde::Serialize;
use serde_json::value::RawValue;

use super::budget::{Candidate, fit};
use super::redact::redact;
use crate::error::Error;
use crate::limits::{Limits, TOKEN_METHOD, estimate_tokens};

/// A non-fatal condition reported next to the results.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct Warning {
    /// Stable identifier, for example `git_unavailable`.
    pub code: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// Workspace-relative path with `/` separators, when the warning concerns one file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

impl Warning {
    pub fn new(code: impl Into<String>) -> Warning {
        Warning {
            code: code.into(),
            message: None,
            path: None,
        }
    }
}

/// Counts of files left out of the work, by reason. Counts only, never paths of
/// sensitive files (FR-SEC-3).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Excluded {
    #[serde(skip_serializing_if = "is_zero")]
    pub sensitive: usize,
    #[serde(skip_serializing_if = "is_zero")]
    pub too_large: usize,
    #[serde(skip_serializing_if = "is_zero")]
    pub binary: usize,
    /// Symbolic links, junctions and other reparse points, not followed.
    #[serde(skip_serializing_if = "is_zero")]
    pub links: usize,
}

impl Excluded {
    fn is_empty(&self) -> bool {
        *self == Excluded::default()
    }
}

/// A response under construction. `H` holds the command-specific top-level
/// fields (such as `root` and `query`); it is flattened into the envelope and
/// must not reuse envelope field names.
#[derive(Debug)]
pub struct Document<H> {
    pub schema: &'static str,
    pub header: H,
    pub warnings: Vec<Warning>,
    pub excluded: Excluded,
}

impl<H: Serialize> Document<H> {
    pub fn new(schema: &'static str, header: H) -> Document<H> {
        Document {
            schema,
            header,
            warnings: Vec::new(),
            excluded: Excluded::default(),
        }
    }

    /// Budget `candidates` (in rank order) and render the compact JSON document,
    /// without a trailing newline. The result never exceeds `limits.max_bytes`.
    ///
    /// Errors with [`Error::LimitExceeded`] if items had to be dropped or reduced
    /// and `limits.strict` is set, or if even the empty envelope does not fit.
    pub fn render(&self, candidates: Vec<Candidate>, limits: &Limits) -> Result<String, Error> {
        let max = limits.max_bytes;
        // Upper bound for everything except the items: the real values of
        // `truncated`, `omitted` and `size` can only be equal or shorter.
        let worst = Size::for_bytes(max);
        let worst_redacted: usize = candidates
            .iter()
            .map(|c| c.redactions.0.max(c.redactions.1))
            .sum();
        let overhead = self
            .serialize(limits, &[], true, candidates.len(), worst_redacted, &worst)?
            .len();
        if overhead > max {
            return Err(Error::LimitExceeded {
                needed: overhead,
                limit: max,
            });
        }
        let fitted = fit(candidates, max - overhead, limits.max_results);
        if limits.strict && fitted.truncated() {
            return Err(Error::LimitExceeded {
                needed: overhead + fitted.full_bytes,
                limit: max,
            });
        }

        // `size.bytes` describes the document that contains it: iterate to a fixed point.
        let mut size = Size::for_bytes(0);
        for _ in 0..4 {
            let json = self.serialize(
                limits,
                &fitted.items,
                fitted.truncated(),
                fitted.omitted,
                fitted.redacted,
                &size,
            )?;
            if json.len() == size.bytes {
                if json.len() > max {
                    return Err(Error::Internal(format!(
                        "budgeter invariant violated: {} > {max} bytes",
                        json.len()
                    )));
                }
                return Ok(json);
            }
            size = Size::for_bytes(json.len());
        }
        Err(Error::Internal("size field did not converge".into()))
    }

    fn serialize(
        &self,
        limits: &Limits,
        items: &[Box<RawValue>],
        truncated: bool,
        omitted: usize,
        redacted: usize,
        size: &Size,
    ) -> Result<String, Error> {
        // Warnings may be collected in thread order; sort them here (FR-OUT-3).
        // Their text can quote repository content, so it is redacted too.
        let mut warnings: Vec<Warning> = self.warnings.iter().map(redact_warning).collect();
        warnings.sort();
        warnings.dedup();
        let wire = Wire {
            schema: self.schema,
            rost: crate::VERSION,
            header: &self.header,
            limits: WireLimits {
                max_bytes: limits.max_bytes,
                max_results: limits.max_results,
                budget: limits.budget_tokens,
            },
            result: WireResult { items },
            truncated,
            omitted,
            redacted,
            size,
            warnings: &warnings,
            excluded: (!self.excluded.is_empty()).then_some(&self.excluded),
        };
        serde_json::to_string(&wire)
            .map_err(|e| Error::Internal(format!("envelope serialization failed: {e}")))
    }
}

/// Render a `rost.error/1` document (FR-OUT-6), without a trailing newline.
pub fn render_error(error: &Error) -> String {
    #[derive(Serialize)]
    struct ErrorDoc<'a> {
        schema: &'static str,
        code: &'a str,
        message: String,
    }
    let doc = ErrorDoc {
        schema: "rost.error/1",
        code: error.code(),
        message: error.to_string(),
    };
    // A struct of strings cannot fail to serialize; fall back to a fixed document anyway.
    serde_json::to_string(&doc).unwrap_or_else(|_| {
        r#"{"schema":"rost.error/1","code":"internal","message":"error serialization failed"}"#
            .into()
    })
}

#[derive(Serialize)]
struct Wire<'a, H> {
    schema: &'a str,
    rost: &'a str,
    #[serde(flatten)]
    header: &'a H,
    limits: WireLimits,
    result: WireResult<'a>,
    #[serde(skip_serializing_if = "is_false")]
    truncated: bool,
    #[serde(skip_serializing_if = "is_zero")]
    omitted: usize,
    /// Secrets replaced by `«redacted:kind»` in the items (FR-SEC-6).
    #[serde(skip_serializing_if = "is_zero")]
    redacted: usize,
    size: &'a Size,
    #[serde(skip_serializing_if = "<[Warning]>::is_empty")]
    warnings: &'a [Warning],
    #[serde(skip_serializing_if = "Option::is_none")]
    excluded: Option<&'a Excluded>,
}

#[derive(Serialize)]
struct WireLimits {
    max_bytes: usize,
    max_results: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    budget: Option<usize>,
}

#[derive(Serialize)]
struct WireResult<'a> {
    items: &'a [Box<RawValue>],
}

#[derive(Debug, Serialize)]
struct Size {
    bytes: usize,
    est_tokens: usize,
    token_method: &'static str,
}

impl Size {
    fn for_bytes(bytes: usize) -> Size {
        Size {
            bytes,
            est_tokens: estimate_tokens(bytes),
            token_method: TOKEN_METHOD,
        }
    }
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

fn is_false(b: &bool) -> bool {
    !*b
}

fn redact_warning(w: &Warning) -> Warning {
    let clean = |s: &Option<String>| s.as_deref().map(|text| redact(text).0.into_owned());
    Warning {
        code: w.code.clone(),
        message: clean(&w.message),
        path: clean(&w.path),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::limits::{CommandKind, LimitRequest};

    #[derive(Serialize)]
    struct Header {
        root: &'static str,
    }

    #[derive(Serialize)]
    struct Item {
        path: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        excerpt: Option<String>,
    }

    fn limits(max_bytes: usize, strict: bool) -> Limits {
        let req = LimitRequest {
            max_bytes: Some(max_bytes),
            strict,
            ..LimitRequest::default()
        };
        Limits::resolve(CommandKind::Context, &req, 1).expect("test setup")
    }

    fn items(n: usize, excerpt_len: usize) -> Vec<Candidate> {
        (0..n)
            .map(|i| {
                let full = Item {
                    path: format!("src/f{i:03}.rs"),
                    excerpt: Some("x".repeat(excerpt_len)),
                };
                let reduced = Item {
                    path: full.path.clone(),
                    excerpt: None,
                };
                Candidate::new(&full, Some(&reduced)).expect("test setup")
            })
            .collect()
    }

    fn doc() -> Document<Header> {
        Document::new("rost.test/1", Header { root: "." })
    }

    #[test]
    fn output_never_exceeds_limit_and_size_is_exact() {
        for max in [1024, 1500, 2048, 4096, 9999, 16384] {
            for n in [0, 1, 5, 50, 400] {
                let json = doc()
                    .render(items(n, 120), &limits(max, false))
                    .expect("test setup");
                assert!(json.len() <= max, "{} > {max} (n={n})", json.len());
                let v: serde_json::Value = serde_json::from_str(&json).expect("test setup");
                assert_eq!(v["size"]["bytes"].as_u64(), Some(json.len() as u64));
                let kept = v["result"]["items"].as_array().expect("test setup").len();
                let omitted = v["omitted"].as_u64().unwrap_or(0) as usize;
                assert_eq!(kept + omitted, n.min(400));
            }
        }
    }

    #[test]
    fn dense_sweep_around_digit_boundaries() {
        // Exercises the worst-case overhead bound and the size fixed point where
        // `size.bytes` and `est_tokens` gain a digit.
        for max in (1024..=1200).chain(9_900..=10_100) {
            for excerpt in [0, 37, 120] {
                let json = doc()
                    .render(items(50, excerpt), &limits(max, false))
                    .expect("render succeeds");
                assert!(json.len() <= max, "{} > {max}", json.len());
                let v: serde_json::Value = serde_json::from_str(&json).expect("valid JSON");
                assert_eq!(
                    v["size"]["bytes"].as_u64(),
                    Some(json.len() as u64),
                    "max={max}"
                );
            }
        }
    }

    #[test]
    fn small_result_is_not_truncated_and_omits_empty_fields() {
        let json = doc()
            .render(items(1, 10), &limits(4096, false))
            .expect("test setup");
        assert!(!json.contains("truncated"));
        assert!(!json.contains("omitted"));
        assert!(!json.contains("warnings"));
        assert!(!json.contains("excluded"));
        assert!(json.starts_with(r#"{"schema":"rost.test/1","rost":""#));
    }

    #[test]
    fn strict_limits_fail_instead_of_truncating() {
        let err = doc()
            .render(items(400, 120), &limits(2048, true))
            .expect_err("expected an error");
        assert!(matches!(err, Error::LimitExceeded { limit: 2048, .. }));
        assert!(doc().render(items(1, 10), &limits(2048, true)).is_ok());
    }

    #[test]
    fn oversized_envelope_is_reported() {
        let mut d = doc();
        d.warnings = (0..200).map(|i| Warning::new(format!("w{i}"))).collect();
        assert!(matches!(
            d.render(vec![], &limits(1024, false)),
            Err(Error::LimitExceeded { .. })
        ));
    }

    #[test]
    fn rendering_is_deterministic() {
        let a = doc()
            .render(items(30, 200), &limits(4096, false))
            .expect("test setup");
        let b = doc()
            .render(items(30, 200), &limits(4096, false))
            .expect("test setup");
        assert_eq!(a, b);
    }

    #[test]
    fn error_document_shape() {
        let json = render_error(&Error::Usage("bad \"flag\"".into()));
        assert_eq!(
            json,
            r#"{"schema":"rost.error/1","code":"usage","message":"bad \"flag\""}"#
        );
    }
}
