# ROST — Agent Integration

Status: draft for review · 2026-12-09

## 1. Principles

- **One core, thin adapters.** CLI and MCP call the same `app::*` functions and render the same `Envelope<T>` types. No logic in adapters ([ARCHITECTURE.md §3](ARCHITECTURE.md#3-package-structure)).
- **Small surface.** Few commands and tools, short descriptions, explicit limits. Tool definitions themselves consume context.
- **Vendor-neutral core.** Claude-specific text lives in `integrations/claude/` only.
- **Nothing is installed or configured silently.** ROST never edits Claude Code settings, `.mcp.json`, `CLAUDE.md` or Skills without an explicit, interactive user confirmation.

## 2. CLI contract (MVP)

### 2.1 Commands

```
rost inspect  [--depth N]
rost symbols  --file PATH | --name NAME [--prefix] [--kind KIND] [--include-source]
rost context  --query TEXT [--symbol NAME]... [--path GLOB]... [--changed] [--explain]
rost changes  [--staged | --unstaged] [--last N | --since REV]
rost --version | rost help [COMMAND]
```

`rost symbols --file` works for Rust, TypeScript, TSX, JavaScript (M5), Python and the `<script>` blocks of Vue single-file components (M9; parsed with the TypeScript grammar at their positions in the `.vue` file; templates are not parsed, so a handler used only in a template has no reference). Items are `{name, kind, line, end_line, signature?, parent?}` in file order; `--kind` takes one of class, constant, enum, function, impl, interface, macro, method, module, struct, trait, type, union. Other files return `"parsed": false` with `reason` (`unsupported_language`, `binary`, `too_large`). A file named explicitly is outlined even if `.gitignore` excludes it; sensitive files are refused. `rost symbols --name NAME` (M6) returns definitions first, then references, each with `path` and `role`; references have kind `call`, `type` or `import`, the line, and the enclosing definition as `parent`. They are matched by name, not resolved by type (`"resolution": "name"`), so same-named methods of different types are mixed. In Rust, macro arguments (`assert_eq!(save(x), …)`, `println!`) are not parsed as code, so calls inside them are recognized from tokens: a name directly followed by `(…)` is a call, `name!(…)` a nested macro, `name::` a path; a function passed as a value (`.map(save)`) is not a reference. `--prefix` matches names starting with NAME (at least 2 characters); `--kind` filters definitions only. The header gives totals (`definitions`, `references`, `files_parsed`) and lists files that contain the name but could not be parsed (`unparsed`, for example Go): search those as text. `--include-source` attaches the item's lines (a reference: its line), redacted; it is the first thing dropped when the output is over budget. For every command, once one item has been reduced to fit (source, excerpt or signature dropped), all later items are reduced too, so detail never reappears further down.

Differences between the two modes: `--file` outlines a file even when `.gitignore` excludes it, while `--name` searches only the files the walk includes (gitignored files are skipped). Files larger than `--max-file-bytes` are skipped by `--name` and counted in `excluded.too_large`, not listed in `unparsed`. With `--file --include-source` every item carries its own lines, so a class or `impl` repeats the text of its methods; combine it with `--kind`. When definitions alone exceed `--max-results`, no references are shown (`--kind` or a higher `--max-results` helps).

`--format jsonl` (all commands): line 1 is the envelope without `result`, then one item per line. As with `--pretty`, `size` and the byte limit describe the compact JSON document.

`rost context` (M7) needs at least one seed: `--query` with a term that is not a stop-word, `--symbol NAME` or `--path GLOB` (both repeatable). `--changed` (M8) adds the files changed in Git as seeds and the `git.changed` signal; the profile becomes `fused-2` and the header reports `query.changed`, the number of changed files used. If Git is unavailable, `context --changed` still answers, with a `git_unavailable` warning. The header echoes the processed `query.terms`, the `rank_profile` and `candidates` (all items with a positive score). Items are files (`kind: "file"`) and definitions (`symbol`, `kind`, `lines`, `signature`, `parent`), each with `score` and `reasons` as `[signal, normalized value, weight]`. A definition carries an `excerpt` of at most 30 lines (`excerpt_truncated` when longer), redacted; a definition that contains another returned definition shows only its signature. Under budget pressure excerpts are dropped in rank order and do not come back for lower items. `--explain` adds each item's `raw` signal values and `rejected`, the next 5 candidates. `--max-results` caps what is serialized; `omitted` counts only what the byte budget dropped among those, so `--strict-limits` fails only on the byte budget. At most 64 query terms are used (all are echoed). `--path` globs follow globset: `*` also matches across `/`; anchor with a directory prefix such as `src/billing/**`. Files ROST cannot parse (Go, Java and other languages without a grammar) appear only as file items matched by path.

`rost changes` (M8) summarises the working tree: `branch` (head, upstream, ahead/behind, `detached`, `initial`), counts, and one item per changed file sorted by path with `change` (`modified`, `added`, `deleted`, `renamed`, `copied`, `type_changed`, `untracked`, `conflicted`), `staged`/`unstaged`, `from` for renames, `added`/`deleted` line counts (staged and unstaged together; absent for untracked and binary files), `symbols` (the innermost definitions containing changed lines, with line ranges), `tests` (linked by file name) and `dependents` (files referencing a changed definition's name). `--staged` or `--unstaged` narrows the scope; `--last N` or `--since REV` lists commits instead (hash, subject, paths). Under budget pressure an item keeps its counts and drops its lists. Outside a work tree, or without `git`, `changes` exits 3 with `git_unavailable`.

Later: `rost map`, `rost deps`, `rost doctor`, `rost mcp`, `rost setup claude`, `rost cache clear`.

**Changes from the initial proposal:**

- `search` is dropped. Claude Code's Grep (ripgrep) already does text search well; duplicating it adds surface without value.
- `map` moves to P2. It is `context` without a query, seeded by Git changes and global rank, so it shares the engine.
- `--task` becomes `--query` ([ADR-0002](DECISIONS/0002-deterministic-core-no-ai.md)).
- `--budget` is no longer the primary limit. `--max-bytes` is the hard limit; `--budget N` converts an estimated token count into bytes, and the output reports the conversion ([ADR-0003](DECISIONS/0003-byte-budgets-and-token-estimates.md)).

### 2.2 Global options

| Option | Default | Meaning |
|---|---|---|
| `--root PATH` | `ROST_ROOT`, else nearest `.git` ancestor, else CWD | Workspace root (the core reads no vendor-specific variables) |
| `--format json\|jsonl\|text` | `json` if stdout is not a TTY, else `text` | Output format |
| `--pretty` | off | Indented JSON |
| `--max-results N` | per command (context 30, symbols 100, changes 200) | Item cap |
| `--max-bytes N` | per command (context 16 KiB, others 24 KiB) | Hard output byte cap |
| `--budget N` | — | Token-estimate alias for `--max-bytes` |
| `--max-file-bytes N` | 1 MiB | Skip larger files |
| `--threads N` | min(CPUs, 8) | Parse parallelism |
| `--no-cache` | — | Reserved; no-op until a cache exists |
| `--stats` | off | Add timing and counters (makes output non-deterministic) |
| `--strict-limits` | off | Exit 4 instead of truncating |

Default caps keep every result below Claude Code's 30,000-character default for Bash output (the MVP path) and its 50,000-character threshold for MCP results (§3.3). A truncated single-line JSON document cannot be parsed, so staying under the agent's limit is a correctness requirement, not only an efficiency one.

### 2.3 Output envelope

```json
{
  "schema": "rost.context/1",
  "rost": "0.1.0",
  "root": ".",
  "query": {"text": "work order save billing", "terms": ["work", "order", "save", "billing"]},
  "limits": {"max_bytes": 16384, "max_results": 30},
  "result": { "items": [ … ] },
  "truncated": true,
  "omitted": 12,
  "redacted": 1,
  "size": {"bytes": 16011, "est_tokens": 4575, "token_method": "bytes/3.5"},
  "warnings": [{"code": "git_unavailable"}],
  "excluded": {"sensitive": 3, "too_large": 1, "binary": 40, "links": 2}
}
```

`redacted` counts secrets replaced by `«redacted:kind»` (for example `«redacted:github_token»`) in the items. Redaction catches known token shapes only; it is a safety net, not a guarantee.

Rules: relative `/` paths; stable ordering; no absolute paths, timestamps or durations unless `--stats`; empty fields omitted. `size.bytes` is the exact length of the document itself (without the trailing newline) and never exceeds `limits.max_bytes`. `limits.budget` appears only when the byte limit was derived from `--budget`. Items are always a prefix of the ranking: the budgeter never skips a higher-ranked item to fit a lower one. JSON Schemas live in [`schemas/`](../schemas/).

### 2.4 Errors

`{"schema":"rost.error/1","code":"path_outside_root","message":"…"}` on stdout, human-readable text on stderr, non-zero exit code (2 usage, 3 precondition, 4 strict limit, 1 internal).

## 3. Claude Code

### 3.1 Integration options compared

| Option | How Claude calls ROST | Context cost at session start | Process lifetime | Setup | Verdict |
|---|---|---|---|---|---|
| **A. CLI + project Skill** | Bash tool runs `rost … --format json` | Skill name and description only; body loads when used [V: Skills docs] | One process per call (meets "start, execute, terminate") | Copy one `SKILL.md` into `.claude/skills/rost/`; `rost` on `PATH` | **MVP** |
| **B. CLI + CLAUDE.md note** | Bash | A few lines always loaded | Per call | Edit `CLAUDE.md` | Fallback for users who do not want Skills |
| **C. stdio MCP server** | MCP tools `rost_*` | Tool names and server instructions; tool search defers full definitions by default [V: MCP docs] | Lives for the Claude Code session, idle between requests, no watching | `.mcp.json` entry; the user approves project servers on first use [V] | **P2** |
| **D. Claude Code plugin** (bundles Skill + MCP config) | Either | As above | As above | Plugin install | **Later**, once A and C are stable |

Why A first:

- Zero tool-schema cost.
- No long-lived process.
- No async runtime.
- Works in every agent that has a shell.

The cost is that Claude must know the CLI exists. The Skill solves that with progressive disclosure: only its description is loaded until it is relevant [V: code.claude.com/docs/en/skills].

Why C at all: structured tool calls avoid shell quoting problems on Windows, give typed arguments, and work in agents without shell access. The "no permanent background process" principle is kept in spirit: the MCP server is a child of the client, does no background work, holds no file watchers, and exits when the client closes stdin. This trade-off is recorded in [ADR-0007](DECISIONS/0007-agent-integration-surface.md).

### 3.2 Skill (draft for `integrations/claude/skills/rost/SKILL.md`)

```markdown
---
name: rost
description: Repository facts for this project via the local `rost` CLI. Use before reading files to find relevant code, outline a file, locate symbol definitions and references, or summarise the current git changes.
---

Run `rost` from the project root. Output is JSON with a `schema` field.

- Orient in the project: `rost inspect`
- Outline a file instead of reading it: `rost symbols --file <path>`
- Find definitions and references: `rost symbols --name <Identifier>`
- Find code relevant to a task: `rost context --query "<identifiers and keywords>" --max-bytes 16000`
  - Put concrete identifiers, file-name words and domain terms in the query. rost matches terms lexically; it does not interpret sentences.
  - Each item has `reasons`; use them to decide what to read next.
  - Then read only the returned line ranges.
- Summarise current changes: `rost changes`

If `truncated` is true, narrow the query or add `--path`. rost never returns secrets or files outside the project.
```

The Skill text deliberately tells the agent that ROST is lexical, so the agent does the term expansion itself. This is the division of labour from [ADR-0002](DECISIONS/0002-deterministic-core-no-ai.md).

### 3.3 Output limits in Claude Code

Verified from the MCP docs [V: code.claude.com/docs/en/mcp, 2026-12-09]:

- A warning appears when an MCP tool output exceeds 10,000 tokens.
- `MAX_MCP_OUTPUT_TOKENS` sets the token limit for tools without their own declaration.
- Text results over 50,000 characters are saved to a file rather than inlined, unless the tool declares `_meta["anthropic/maxResultSizeChars"]` (up to 500,000).

For the Bash tool, `BASH_MAX_OUTPUT_LENGTH` sets the maximum number of characters Claude Code reads back from a command (default 30,000; maximum 150,000) [V: code.claude.com/docs/en/env-vars, 2026-12-09]. This is the binding limit for the MVP.

ROST's defaults (16 KiB for `context`, 24 KiB otherwise) stay below both limits. ROST does **not** declare a larger `maxResultSizeChars`: the goal is less context, not more. The Skill tells agents not to raise `--max-bytes` above 28,000 when calling through Bash.

### 3.4 MCP server design (P2)

Tools (four at most; names short, descriptions front-loaded because tool search matches on the start of the description [V: MCP docs]):

| Tool | Maps to | Required args | Notes |
|---|---|---|---|
| `rost_context` | `app::context` | `query` | optional `symbols[]`, `paths[]`, `changed`, `max_bytes` (server clamps to a hard ceiling) |
| `rost_symbols` | `app::symbols` | `file` or `name` | |
| `rost_overview` | `app::inspect` + `app::changes` | — | One call for session start |
| `rost_changes` | `app::changes` | — | Possibly merged into `rost_overview`; decide on usage data |

- Root: fixed at server start by `--root` (else the standard resolution order). The Claude-specific configuration passes the project directory through `${CLAUDE_PROJECT_DIR:-.}` expansion in `.mcp.json` args [V: MCP docs], so the ROST core needs no vendor logic. Tool arguments cannot change the root.
- Results are returned as a text content block holding the JSON envelope. `structuredContent` is evaluated in S5 for size overhead.
- Server instructions: one or two sentences, also telling the agent that matching is lexical.
- Example project entry (`integrations/claude/mcp.json.example`):

```json
{
  "mcpServers": {
    "rost": { "type": "stdio", "command": "rost", "args": ["mcp", "--root", "${CLAUDE_PROJECT_DIR:-.}"] }
  }
}
```

`type` is set explicitly: an entry without `type` is read as stdio, and setting it avoids ambiguity [V: MCP docs]. Claude Code asks users to approve project-scoped servers from `.mcp.json` before using them [V].

### 3.5 Setup automation (P2)

`rost setup claude` defaults to `--print`: it shows what it would add (Skill path, `.mcp.json` entry) and the exact commands, for example `claude mcp add --scope project rost -- rost mcp`. `--write` asks for confirmation on a TTY and refuses in non-interactive mode. It never touches user-scope configuration (`~/.claude.json`, `~/.claude/settings.json`) and never adds permission rules.

## 4. Other agents

| Agent type | Integration | Work needed |
|---|---|---|
| Any agent with a shell (Codex CLI, Gemini CLI, Aider, Cursor terminal, scripts) | CLI JSON | None beyond documentation; an `AGENTS.md` snippet is provided |
| MCP-capable clients | `rost mcp` | Same server; test with the MCP Inspector and at least one non-Claude client before calling it compatible |
| Agent Skills standard consumers | `SKILL.md` | Claude Code Skills follow the Agent Skills open standard [V: Skills docs]; keep frontmatter to standard fields (`name`, `description`) for portability |
| Editors / humans | `--format text` | Text renderer |

## 5. Versioning and compatibility

- Output schemas are versioned independently per type (`rost.context/1`). Additive changes keep the major number; removals and renames bump it.
- CLI flags follow semver from v1.0. Before v1.0, breaking changes are listed in the changelog.
- MCP tool names are stable once released. New behaviour comes through optional arguments.
