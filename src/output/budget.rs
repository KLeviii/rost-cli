//! Greedy prefix budgeting over pre-serialized items (ARCHITECTURE §7).

use serde::Serialize;
use serde_json::value::RawValue;

use super::redact::redact_json;
use crate::error::Error;

/// One ranked result, serialized once.
#[derive(Debug, Clone)]
pub struct Candidate {
    /// Full form of the item.
    pub full: Box<RawValue>,
    /// Smaller form used when the full form does not fit (for example signature-only).
    pub reduced: Option<Box<RawValue>>,
    /// Secrets redacted in the full and reduced forms (FR-SEC-6).
    pub redactions: (usize, usize),
}

impl Candidate {
    /// Serialize `full` (and optionally `reduced`) into a candidate, redacting
    /// secrets in both (FR-SEC-6).
    pub fn new<T: Serialize>(full: &T, reduced: Option<&T>) -> Result<Candidate, Error> {
        let (full, full_n) = to_raw(full)?;
        let (reduced, reduced_n) = match reduced.map(to_raw).transpose()? {
            Some((raw, n)) => (Some(raw), n),
            None => (None, 0),
        };
        Ok(Candidate {
            full,
            reduced,
            redactions: (full_n, reduced_n),
        })
    }
}

fn to_raw<T: Serialize>(value: &T) -> Result<(Box<RawValue>, usize), Error> {
    let json = serde_json::to_string(value)
        .map_err(|e| Error::Internal(format!("item serialization failed: {e}")))?;
    let (redacted, count) = redact_json(&json);
    let raw = RawValue::from_string(redacted.into_owned())
        .map_err(|e| Error::Internal(format!("redaction produced invalid JSON: {e}")))?;
    Ok((raw, count))
}

/// Outcome of budgeting.
#[derive(Debug, Clone, Default)]
pub struct Fitted {
    pub items: Vec<Box<RawValue>>,
    /// Candidates dropped because of `max_results` or `max_bytes`.
    pub omitted: usize,
    /// Items kept only in their reduced form.
    pub reduced: usize,
    /// Secrets redacted in the kept items.
    pub redacted: usize,
    /// Bytes the items would need in full form, including separators. Used to
    /// report how much was needed under `--strict-limits`.
    pub full_bytes: usize,
}

impl Fitted {
    pub fn truncated(&self) -> bool {
        self.omitted > 0 || self.reduced > 0
    }
}

/// Keep the longest rank-order prefix of `candidates` whose items fit in
/// `available` bytes (separators included) and number at most `max_results`.
///
/// Stops at the first item that fits in neither form, so the output is always a
/// prefix of the ranking and never skips a higher-ranked item for a lower one.
pub fn fit(candidates: Vec<Candidate>, available: usize, max_results: usize) -> Fitted {
    let mut out = Fitted::default();
    let total = candidates.len();
    let mut used = 0usize;
    let mut stopped = false;
    // Once one item is reduced, later items are tried reduced first, so
    // excerpts never reappear below an item that lost its own (FR-CX-5).
    let mut reducing = false;
    for (i, c) in candidates.into_iter().enumerate() {
        let sep = usize::from(i > 0);
        out.full_bytes += sep + c.full.get().len();
        if stopped {
            continue;
        }
        if out.items.len() == max_results {
            stopped = true;
            continue;
        }
        let sep = usize::from(!out.items.is_empty());
        if reducing && let Some(r) = &c.reduced {
            if used + sep + r.get().len() <= available {
                used += sep + r.get().len();
                out.items.push(c.reduced.unwrap_or(c.full));
                out.reduced += 1;
                out.redacted += c.redactions.1;
            } else {
                stopped = true;
            }
        } else if used + sep + c.full.get().len() <= available {
            used += sep + c.full.get().len();
            out.items.push(c.full);
            out.redacted += c.redactions.0;
        } else if let Some(r) = c
            .reduced
            .filter(|r| used + sep + r.get().len() <= available)
        {
            used += sep + r.get().len();
            out.items.push(r);
            out.reduced += 1;
            reducing = true;
            out.redacted += c.redactions.1;
        } else {
            stopped = true;
        }
    }
    out.omitted = total - out.items.len();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw(s: &str) -> Box<RawValue> {
        RawValue::from_string(s.to_string()).expect("test setup")
    }

    fn cand(full: &str, reduced: Option<&str>) -> Candidate {
        Candidate {
            full: raw(full),
            reduced: reduced.map(raw),
            redactions: (0, 0),
        }
    }

    fn texts(f: &Fitted) -> Vec<&str> {
        f.items.iter().map(|r| r.get()).collect()
    }

    #[test]
    fn everything_fits() {
        let f = fit(vec![cand("1", None), cand("22", None)], 4, 10);
        assert_eq!(texts(&f), ["1", "22"]);
        assert!(!f.truncated());
        assert_eq!(f.full_bytes, 4);
    }

    #[test]
    fn exact_boundary_and_one_over() {
        // "1" + "," + "22" = 4 bytes.
        assert_eq!(
            fit(vec![cand("1", None), cand("22", None)], 4, 10).omitted,
            0
        );
        let f = fit(vec![cand("1", None), cand("22", None)], 3, 10);
        assert_eq!(texts(&f), ["1"]);
        assert_eq!(f.omitted, 1);
        assert!(f.truncated());
    }

    #[test]
    fn falls_back_to_reduced_form() {
        let f = fit(vec![cand("1", None), cand("\"long\"", Some("2"))], 3, 10);
        assert_eq!(texts(&f), ["1", "2"]);
        assert_eq!((f.reduced, f.omitted), (1, 0));
        assert!(f.truncated());
    }

    #[test]
    fn stops_at_first_misfit_and_keeps_prefix() {
        // The third item would fit, but the second does not: output stays a prefix.
        let f = fit(
            vec![cand("1", None), cand("\"long\"", None), cand("3", None)],
            4,
            10,
        );
        assert_eq!(texts(&f), ["1"]);
        assert_eq!(f.omitted, 2);
    }

    #[test]
    fn max_results_caps_count() {
        let f = fit(
            vec![cand("1", None), cand("2", None), cand("3", None)],
            100,
            2,
        );
        assert_eq!(texts(&f), ["1", "2"]);
        assert_eq!(f.omitted, 1);
    }

    #[test]
    fn empty_input_and_zero_space() {
        let f = fit(vec![], 0, 10);
        assert!(f.items.is_empty() && !f.truncated());
        let f = fit(vec![cand("1", None)], 0, 10);
        assert_eq!(f.omitted, 1);
    }

    #[test]
    fn excerpts_do_not_return_after_a_reduction() {
        // Budget 9: "1111" + "," + "2" (reduced; "222222" does not fit) leaves
        // room for "33" in full, but once reducing, "3" is used.
        let f = fit(
            vec![
                cand("1111", Some("1")),
                cand("222222", Some("2")),
                cand("33", Some("3")),
            ],
            9,
            10,
        );
        assert_eq!(texts(&f), ["1111", "2", "3"]);
        assert_eq!(f.reduced, 2);
    }
}
