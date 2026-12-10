# ADR-0005: Tree-sitter tag queries for symbol and reference extraction

- Status: Accepted (2026-12-09, after spike S1)
- Date: 2026-12-09
- Deciders: ROST maintainers

## Context
ROST needs definitions, references and outlines for Rust, TypeScript/JavaScript (including Vue `<script>` blocks) and Python in the MVP, then Java and PHP. Results must arrive within milliseconds per file, with no external processes.

## Options considered
1. **Tree-sitter with the grammars' `tags.scm` queries** (as GitHub code navigation and Aider use). Error-tolerant, fast, one API for all languages, MIT. References are name-based, not type-resolved. Grammars are C code compiled in, which adds binary size and needs a C compiler.
2. **Language servers on demand** (rust-analyzer, tsserver, Pyright). Precise, but start-up takes seconds or more, they need external installs, and some need a project build or index.
3. **Universal Ctags.** Broad language coverage, but GPL-2.0 and an external binary.
4. **Regex heuristics.** Tiny, but inaccurate for nested and multi-line constructs.
5. **Custom parsers.** Very high cost.

## Decision
We will use Tree-sitter and run tag queries per supported language. We will store the queries in the repository (adapted from the grammar repositories, with attribution) so we control them. References are labelled `"resolution": "name"` in the output. Grammars beyond the MVP set are behind Cargo features.

## Consequences
- Positive: one uniform pipeline; tolerant of broken code; no runtime dependencies.
- Negative: false reference edges for common names; binary size grows with each grammar; MSVC or another C compiler is a build requirement; the ABI of grammar crates and the core crate must stay compatible.
- Follow-up: spike S1 (compatibility and size per grammar); third-party notices for the queries.

## Reversibility
Costly: symbol extraction is central. Revisit if spike S1 shows incompatibility that cannot be fixed, or if users need type-resolved references. In that case, integrate an LSP bridge as an optional complement, not as a replacement.

## Spike S1 evidence (2026-12-09)
- All MVP and P2 grammar crates load with `tree-sitter` 0.27.2 (core accepts ABI 13–15; grammars are ABI 14–15 and depend on `tree-sitter-language`, not on the core).
- Stripped binary with the MVP grammars: 6.43 MiB; with Java and PHP: 7.82 MiB.
- The stock TypeScript `TAGS_QUERY` alone misses most definitions (580 vs 6,700 on `vuejs/core` when combined with the JavaScript query plus one extra pattern). This confirms the decision to own and test ROST's query files.
- The combined TS/JS query takes about 45 ms to compile. Queries must be compiled lazily per language and kept lean.
- Details: [spikes/README.md](../../spikes/README.md#s1--grammar-compatibility-size-tag-quality).
