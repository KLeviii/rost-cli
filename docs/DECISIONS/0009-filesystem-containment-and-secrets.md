# ADR-0009: Filesystem containment, no link following, and a default sensitive-file deny-list

- Status: Accepted (2026-12-09, after spike S3)
- Date: 2026-12-09
- Deciders: ROST maintainers

## Context
ROST reads repositories on behalf of agents, and its output goes into LLM context. Arguments come from an agent, which may be steered by prompt injection. Repositories can contain symbolic links, junctions or other reparse points that point outside the root, and they can contain secrets (`.env`, keys, credentials).

## Options considered
1. **Single file-access owner (`workspace`), canonicalized root, every path checked to lie inside the root, no link following, deny-list of sensitive names that are never opened, redaction of excerpts.** Strong by default.
2. **Follow `.gitignore` only.** Many secret files are ignored, but not all (for example committed test keys), and ignored files can still be named by `--file`.
3. **Make the deny-list configurable with an off switch.** Flexible, but one setting away from leaking.

## Decision
We will implement option 1. All file reads go through `workspace`. Links and reparse points are not followed. Sensitive files (list in PRODUCT_REQUIREMENTS FR-SEC-3) are never opened, and only a count is reported. Relaxing the list needs an explicit per-pattern allow-list; there is no global off switch. Excerpts pass through a redaction filter for high-confidence secret patterns. The documentation states that redaction is a safety net, not a guarantee.

## Consequences
- Positive: a single enforcement point that can be tested; safe defaults.
- Negative: projects that deliberately keep code behind links or junctions (some monorepo setups) see less. False positives on names such as `secrets.ts` hide legitimate code until it is allow-listed.
- Follow-up: spike S3 (Windows reparse-point classification through std and `ignore`); fixture repository W with hostile paths.

## Reversibility
Cheap to relax later with opt-ins; costly to tighten after users rely on permissive behaviour, hence strict defaults now.

## Spike S3 evidence (2026-12-09)
- Junctions report `is_symlink() == true` through `std::fs::symlink_metadata`, and the `ignore` walker with `follow_links(false)` does not descend into them.
- `canonicalize` + `starts_with(canonical_root)` rejects both `..` traversal and paths through a junction. The root must be canonicalized the same way, because `canonicalize` returns the `\\?\` verbatim form.
- Paths over 260 characters, NFC/NFD-distinct names and `nul.rs` all walk and read correctly with std. No `windows-sys` dependency is needed.
- Directory symlinks were not tested (they need Developer Mode or admin rights). The fixture tests in M3 must cover them on a CI runner where they can be created.
- Details: [spikes/README.md](../../spikes/README.md#s3--windows-filesystem-behaviour).
