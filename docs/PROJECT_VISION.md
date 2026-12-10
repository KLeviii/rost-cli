# ROST — Project Vision

Status: draft for review · Phase 0 (research and design) · 2026-12-09

## 1. One-sentence summary

ROST is a small, native, local-first command-line tool that gives AI coding agents compact, structured and explainable evidence about a software repository (its layout, symbols, references, Git state and the files most relevant to a query) so that they read fewer files, run fewer exploratory commands and spend fewer tokens.

## 2. What ROST is — and what it is not

ROST is **deterministic local software**. It performs:

- lexical retrieval (term matching over paths, identifiers, symbol names and comments),
- symbol discovery (definitions and references extracted with Tree-sitter tag queries),
- syntax-aware source analysis (outlines, source ranges),
- dependency and reference graph construction,
- relevance ranking (lexical scores plus graph centrality, seeded by query terms and Git changes),
- context extraction under a hard byte budget,
- structured, versioned JSON output with a per-item explanation of why it was selected.

ROST is **not an AI system**. It does not interpret natural-language tasks, does not "understand" code, contains no LLM, performs no cloud inference and requires no embedding model. The calling agent (for example Claude Code) interprets the user's request, decides which concepts to look for, calls ROST, and interprets ROST's evidence. ROST's job is to make that evidence cheap to obtain and cheap to consume.

Because of this boundary, ROST's CLI uses `--query` (a bag of search terms supplied by the caller) rather than `--task`. See [ADR-0002](DECISIONS/0002-deterministic-core-no-ai.md).

## 3. Problem

When an agent such as Claude Code starts work in a repository it typically:

1. lists directories and globs for files,
2. greps for terms,
3. reads several whole files to find the one function that matters,
4. repeats much of this in the next session, because nothing persists between conversations except what the user writes into `CLAUDE.md`.

Every step costs a round trip and context tokens. Whole-file reads are the largest cost: the agent usually needs a symbol, an outline or a range, not the file.

Existing tools solve adjacent problems well (see [TOOL_LANDSCAPE.md](TOOL_LANDSCAPE.md)):

- **Packers** (Repomix, Gitingest, code2prompt, yek) put a whole repository, or a filtered part of it, into one prompt. That is the opposite of selective retrieval.
- **Aider's repo map** ranks symbols with a graph algorithm, but it lives inside Aider (Python) and is not available as a standalone, agent-agnostic tool.
- **Language-server bridges** (Serena) give precise symbol navigation, but they need per-language servers, a Python runtime and a long-running process. Their GPL-3.0 application license also limits reuse.
- **Search tools** (ripgrep, fd, ast-grep) are excellent primitives. Claude Code already uses ripgrep internally. They return matches, not ranked and budgeted context.

## 4. Differentiation

ROST's value lies in the combination below, not in any single technique (each one is borrowed from proven work):

| Property | What it means concretely |
|---|---|
| Query-oriented context construction | `rost context --query "work order save billing"` returns a ranked, byte-budgeted set of files, symbols and source ranges, not a whole repository. |
| Explainable selection | Every returned item carries the signals that selected it (term hits, graph rank, Git change, test link) and their numeric contribution. |
| Fast cross-file retrieval | Definitions and references are joined across files in one native process, with no language server to start. |
| Incremental project intelligence | Later phase: per-file extraction results are cached by content fingerprint, so repeated calls on an unchanged repository do little work. This is added only when benchmarks justify it ([ADR-0004](DECISIONS/0004-no-persistent-index-in-mvp.md)). |
| Efficient agent integration | A few well-scoped commands and tools, hard output limits that stay under Claude Code's limits for tool results, and a compact, versioned JSON schema. |
| Very low runtime overhead | A single native executable. No daemon, no watcher, no runtime to install, no network access. Resource use is measured and published. |

## 5. Target users

1. **AI coding agents** (primary consumer of output): Claude Code first; any MCP-capable or shell-capable agent later.
2. **Developers who use those agents** (primary installer): they install ROST once, optionally add a project-level Skill or MCP entry, and expect it to work across many repositories without configuration.
3. **Developers on their own** (secondary): `rost inspect` and `rost symbols` are useful as plain CLI utilities with human-readable output.

Initial platform: Windows 11 x64, stable Rust, MSVC toolchain. Linux and macOS are kept buildable where this costs little, and CI covers them from the start.

## 6. Goals

- G1. Reduce bytes and tool calls an agent spends to locate the code relevant to a change, measured against a baseline of the agent's own Grep/Glob/Read workflow ([RESOURCE_BUDGET.md](RESOURCE_BUDGET.md) §6).
- G2. Return results in well under a second on typical repositories with a cold cache, without a background process. Concrete thresholds are set after the first benchmarks.
- G3. Never leak secrets into output and never read outside the selected workspace.
- G4. Produce byte-identical output for identical input (repository state, version, options).
- G5. Remain small: a modest dependency tree, a single binary and a fast build, each with a measured and published budget.
- G6. Be a well-run open-source project from day one: dual MIT/Apache-2.0 licensing, CI, dependency and license auditing, and a public benchmark methodology.

## 7. Non-goals

- No natural-language understanding, LLM calls, embeddings or vector database in the core.
- No background daemon, file watcher, or resident index service.
- No telemetry, update pings or network access of any kind.
- No reimplementation of Git, of a language server, of a package manager or of ripgrep.
- No editing, refactoring or deleting of user files. ROST only reports.
- No complete five-ecosystem dependency analysis in the first versions.
- No GUI.
- No exact Claude token counts (no compatible local tokenizer is available; see [ADR-0003](DECISIONS/0003-byte-budgets-and-token-estimates.md)).

## 8. Guiding principle

> Build a small, exceptionally efficient developer utility that gives AI coding agents better information with less computation and less context consumption.

When a feature is interesting but not measurably useful, it waits.
