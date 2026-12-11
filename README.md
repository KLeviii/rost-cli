# ROST

> **Status: early development.** Design, decision records and Phase 1 spike results are in place; `rost inspect`, `rost symbols` (`--file` and `--name`), `rost context` (including `--changed`) and `rost changes` work for Rust, TypeScript, JavaScript, Python and Vue single-file components. Nothing here is ready for general use.

ROST is a planned small, native, local-first command-line tool that gives AI coding agents (Claude Code first) compact, structured and explainable facts about a repository: its layout, symbols, references, Git changes, and the code most relevant to a query. The aim is that agents read fewer files, run fewer exploratory commands and use less context.

ROST is **deterministic software, not an AI system**. It does lexical retrieval, Tree-sitter-based symbol extraction, reference-graph ranking and byte-budgeted output. The calling agent interprets the user's request; ROST returns evidence with a reason attached to every item.

## Planned commands (v0.1)

```text
rost inspect                          # project type, manifests, entry points, test layout
rost symbols --file src/orders.ts     # outline of one file, with line ranges
rost symbols --name saveWorkOrder     # definitions and referencing locations
rost context --query "work order save billing" --max-bytes 16000
rost changes                          # git status and diff mapped to symbols, related tests
```

Planned installation: `cargo install rost-cli` (the crate is named `rost-cli` because `rost` is taken on crates.io; the command is still `rost`), plus prebuilt Windows binaries with SHA-256 checksums on GitHub Releases.

All commands produce versioned, deterministic JSON with hard output-size limits. Token counts are reported only as estimates, and the estimation method is stated in the output.

## Principles

- No daemon, no file watcher, no network access, no telemetry.
- No LLM, embedding model or vector database in the core.
- Reads only inside the selected workspace; never follows links outside it; never opens likely secret files.
- Never modifies your files.
- Resource use is measured and published, not just claimed.

## Documentation

| Document | Contents |
|---|---|
| [docs/PROJECT_VISION.md](docs/PROJECT_VISION.md) | Vision, users, goals, non-goals |
| [docs/PRODUCT_REQUIREMENTS.md](docs/PRODUCT_REQUIREMENTS.md) | Functional and non-functional requirements, MVP |
| [docs/TOOL_LANDSCAPE.md](docs/TOOL_LANDSCAPE.md) | Repomix, Aider repo map, ripgrep, Serena, … and how ROST relates |
| [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) | Modules, data flow, ranking model, security |
| [docs/RESOURCE_BUDGET.md](docs/RESOURCE_BUDGET.md) | Performance budgets, dependency evaluation, benchmark methodology |
| [docs/AGENT_INTEGRATION.md](docs/AGENT_INTEGRATION.md) | CLI contract, Claude Code Skill and MCP plans |
| [docs/ROADMAP.md](docs/ROADMAP.md) | Phases, spikes, testing strategy, risks, open questions |
| [docs/DECISIONS/](docs/DECISIONS/) | Architecture Decision Records |

## Acknowledgements

ROST's ranking approach is inspired by the repository map in [Aider](https://github.com/Aider-AI/aider) (Apache-2.0), which combines Tree-sitter tags with personalized PageRank. ROST re-implements the idea independently. File walking is planned to use the `ignore` crate from [ripgrep](https://github.com/BurntSushi/ripgrep).

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in the work by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.
