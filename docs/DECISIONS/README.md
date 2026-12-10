# Architecture Decision Records

One decision per file, numbered sequentially. Accepted records are never rewritten; a changed decision is recorded in a new ADR that supersedes the old one.

| ADR | Title | Status |
|---|---|---|
| [0001](0001-single-package-lib-and-bin.md) | Single Cargo package with library and binary targets | Proposed |
| [0002](0002-deterministic-core-no-ai.md) | Deterministic core with no LLM, embeddings or natural-language interpretation | Proposed |
| [0003](0003-byte-budgets-and-token-estimates.md) | Hard byte limits; token counts only as disclosed estimates | Proposed |
| [0004](0004-no-persistent-index-in-mvp.md) | No persistent index in the MVP; on-demand scanning | Proposed |
| [0005](0005-tree-sitter-tags-for-symbols.md) | Tree-sitter tag queries for symbols and references | Accepted (S1) |
| [0006](0006-git-via-cli-subprocess.md) | Read Git state through the `git` executable | Proposed |
| [0007](0007-agent-integration-surface.md) | CLI + Skill first; MCP server second, feature-gated | Proposed (S5: rmcp recommended) |
| [0008](0008-license-mit-or-apache.md) | Dual license, MIT OR Apache-2.0 | Proposed |
| [0009](0009-filesystem-containment-and-secrets.md) | Filesystem containment, no link following, sensitive-file deny-list | Accepted (S3) |
| [0010](0010-versioned-deterministic-json-output.md) | Versioned, deterministic, compact JSON output | Proposed |
| [0011](0011-cli-argument-parser.md) | CLI argument parser: clap | Accepted (S4) |
| [0012](0012-ranking-lexical-plus-graph.md) | Explained fusion of lexical, graph, Git and test signals | Proposed |
| [0013](0013-project-and-crate-name.md) | Project, binary and crate name (`rost-cli` crate, `rost` binary) | Proposed (name chosen) |

Template: see any record; sections are Context, Options considered, Decision, Consequences, Reversibility.
