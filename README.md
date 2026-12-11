# ROST

> **Status: early development (pre-0.1).** All MVP commands work; output schemas and flags may still change before 1.0.

ROST is a small, native, local-first command-line tool that gives AI coding agents (Claude Code first) compact, structured and explainable facts about a repository: its layout, symbols, references, Git changes, and the code most relevant to a query. The aim is that agents read fewer files, run fewer exploratory commands and use less context.

ROST is **deterministic software, not an AI system**. It does lexical retrieval, Tree-sitter-based symbol extraction, reference-graph ranking and byte-budgeted output. The calling agent interprets the user's request; ROST returns evidence with a reason attached to every item.

## Commands

```text
rost inspect                          # languages, manifests, frameworks, entry points, test layout
rost symbols --file src/orders.ts     # outline of one file, with line ranges
rost symbols --name saveWorkOrder     # definitions, then referencing locations
rost context --query "work order save billing"   # ranked files and definitions, with reasons
rost context --changed                # what the uncommitted changes touch
rost changes                          # git status mapped to definitions, tests and dependents
rost changes --last 5                 # recent commits with their paths
```

Every command prints one JSON document (`--format jsonl` for one item per line, `--format text` for people, `--pretty` for indented JSON) within a byte budget (`--max-bytes`, `--max-results`). Token counts are estimates and say how they were estimated. Supported languages: Rust, TypeScript/TSX, JavaScript/JSX, Python and Vue single-file components; other files still take part through their paths.

### Install

From source, with Rust 1.90 or later:

```sh
cargo install --locked --git https://github.com/KLeviii/rost-cli rost-cli
```

The crate is named `rost-cli` because `rost` is taken on crates.io; the command is `rost`. Prebuilt Windows binaries with SHA-256 checksums are planned for GitHub Releases.

### Use with an AI agent

- **Claude Code:** copy [integrations/claude/skills/rost](integrations/claude/skills/rost) to `.claude/skills/rost` in your project (or `~/.claude/skills/rost` for all projects). Claude then calls `rost` when it needs repository facts.
- **Any agent with a shell:** paste [integrations/agents/AGENTS.md](integrations/agents/AGENTS.md) into your `AGENTS.md` or `CLAUDE.md`.

Both only describe the CLI; nothing is installed or changed for you.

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

ROST's ranking approach is inspired by the repository map in [Aider](https://github.com/Aider-AI/aider) (Apache-2.0), which combines Tree-sitter tags with personalized PageRank. ROST re-implements the idea independently. File walking uses the `ignore` crate from [ripgrep](https://github.com/BurntSushi/ripgrep).

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in the work by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.
