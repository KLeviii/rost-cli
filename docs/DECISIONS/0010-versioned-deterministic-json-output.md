# ADR-0010: Versioned, deterministic, compact JSON as the primary output contract

- Status: Proposed
- Date: 2026-12-09
- Deciders: ROST maintainers

## Context
Agents parse ROST's output, and tests compare it byte for byte. Output size is context cost. Parallel parsing and hash maps can make ordering nondeterministic.

## Options considered
1. **JSON with a `schema` field per document type (`rost.context/1`), stable ordering, compact fields, no timestamps by default, published JSON Schemas, golden tests.**
2. **Text-only output tuned for LLMs** (like Aider's map). Compact, but hard to parse reliably and to version.
3. **A binary format** (MessagePack, CBOR). Smaller, but agents cannot read it directly.
4. **Field-by-field streaming without an envelope.** Flexible, but no place for limits, truncation or warnings.

## Decision
We will use option 1, plus `--format text` for humans and `jsonl` for long lists. We will use short but readable field names, compact arrays for repeated tuples (reasons), and omit empty fields. Each document type is versioned independently: additive changes keep the major number; renames and removals bump it.

## Consequences
- Positive: machine-readable, testable, diffable; the agent sees limits and truncation explicitly.
- Negative: JSON punctuation costs bytes compared with plain text; maintaining the schema is ongoing work; golden files must be updated for intended changes.
- Follow-up: golden tests with thread counts 1 and N; schema validation in CI.

## Reversibility
Costly after v1.0 (public contract); cheap before. Revisit the field naming before v1.0, based on measured byte overhead.
