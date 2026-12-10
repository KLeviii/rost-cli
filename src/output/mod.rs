//! Response envelope, byte budgeting and deterministic JSON rendering
//! (FR-OUT-2..6, ARCHITECTURE §7, ADR-0010).
//!
//! Commands hand over pre-serialized items in rank order. The budgeter keeps the
//! longest prefix that fits `max_bytes`, falling back to an item's reduced form
//! (for example signature-only) before stopping. The rendered document, including
//! its own `size` block, never exceeds `max_bytes`.

mod budget;
mod envelope;
mod format;
mod redact;

pub use budget::{Candidate, Fitted, fit};
pub use envelope::{Document, Excluded, Warning, render_error};
pub use format::{pretty, render_jsonl, render_text};
pub use redact::redact;
