# ROST — Product Requirements

Status: draft for review · 2026-12-09

Requirement IDs are stable and referenced from the roadmap, ADRs and tests. Priority: **MVP** (v0.1), **P2** (v0.2–v0.3), **Later**, **Rejected**.

Every requirement is written to be testable. Numbers marked *(provisional)* are placeholders until the first benchmark run ([RESOURCE_BUDGET.md](RESOURCE_BUDGET.md)) replaces them.

---

## 1. Use cases for Claude Code, ranked by expected value

Ranking is by expected token and round-trip savings per session. This is an estimate based on how agent sessions usually proceed; it has not been measured yet.

| # | Use case | Today (agent alone) | With ROST | Priority |
|---|---|---|---|---|
| U1 | **Locate code relevant to a change** ("fix work order saving, check billing impact") | Several Grep calls, then reading 3–10 whole files | One `rost context --query "work order save billing"` returning ranked symbols with ranges and reasons, under a byte cap | MVP |
| U2 | **See the structure of a file without reading it** | Read the whole file | `rost symbols --file src/orders.ts` returns an outline with line ranges | MVP |
| U3 | **Find where a symbol is defined and used** | Grep for the name, then filter false positives by reading | `rost symbols --name saveWorkOrder` returns definitions and referencing files | MVP |
| U4 | **Orient in an unfamiliar repository** | `ls`, reading manifests, README and config files | `rost inspect` returns project type, manifests, entry points, scripts, test layout and size in one compact object | MVP |
| U5 | **Summarise the current change set** | `git status`, `git diff --stat`, `git log` | `rost changes` returns modified files with changed symbols, related tests and affected modules | MVP |
| U6 | **Ranked overview of the whole repository** | none comparable | `rost map` (no query, seeded by Git changes) | P2 |
| U7 | **Dependency questions** ("which package provides X", "what depends on module Y") | Read manifests and lockfiles | `rost deps` | P2 |
| U8 | **Project health report** | Manual checks | `rost doctor` (report only) | Later |
| U9 | Plain text search | Claude Code's built-in Grep (ripgrep) | **Not duplicated.** ROST does not replace Grep. | Rejected |

---

## 2. Functional requirements

### 2.1 Workspace and file discovery (FR-WS)

| ID | Requirement | Priority |
|---|---|---|
| FR-WS-1 | Resolve the workspace root from `--root`, else the `ROST_ROOT` environment variable, else the nearest ancestor containing `.git`, else the current directory. No vendor-specific variables are read by the core (FR-AG-4). | MVP |
| FR-WS-2 | Walk the workspace honouring `.gitignore`, `.git/info/exclude`, global Git excludes, `.ignore` and an optional `.rostignore`. Ignore files above the root are not read (containment), so a `--root` below the repository root does not see the repository root's `.gitignore`. | MVP |
| FR-WS-3 | Always skip well-known generated or vendored directories unless explicitly included: `.git`, `node_modules`, `target`, `dist`, `build`, `.next`, `.nuxt`, `.output`, `vendor`, `__pycache__`, `.venv`, `venv`, `.gradle`, `.idea`, `coverage`. The list is configurable. | MVP |
| FR-WS-4 | Never follow symbolic links, junctions or other reparse points by default ([ADR-0009](DECISIONS/0009-filesystem-containment-and-secrets.md)). | MVP |
| FR-WS-5 | Refuse any path argument whose canonical form lies outside the workspace root. | MVP |
| FR-WS-6 | Exclude sensitive files by default and never read their contents ([§2.8](#28-security-and-privacy-fr-sec)). | MVP |
| FR-WS-7 | Skip files larger than `--max-file-bytes` (default 1 MiB *(provisional)*) and files detected as binary (NUL byte in the first 8 KiB). Report how many were skipped. | MVP |
| FR-WS-8 | Report all paths relative to the root, using `/` separators, exactly as stored on disk (no Unicode normalisation), so the agent can open them. Paths that are not valid Unicode are reported with U+FFFD replacement characters and flagged (implemented in M3; such paths cannot be opened from the reported form). | MVP |

### 2.2 Project inspection — `rost inspect` (FR-IN)

| ID | Requirement | Priority |
|---|---|---|
| FR-IN-1 | Detect ecosystems from manifests: `Cargo.toml`, `package.json`, `pyproject.toml`/`setup.cfg`/`requirements*.txt`, `pom.xml`/`build.gradle(.kts)`, `composer.json`. | MVP |
| FR-IN-2 | Detect frameworks from declared dependencies and marker files (for example `nuxt.config.*`, `next.config.*`, `vite.config.*`, `manage.py`, `artisan`). Each detection lists its evidence (file and key). | MVP |
| FR-IN-3 | Report workspaces and monorepo members (Cargo workspace members, npm/pnpm/yarn workspaces). | MVP |
| FR-IN-4 | Report entry points: `[[bin]]` and `src/main.rs`, `package.json` `main`/`bin`/`exports`, `scripts` names, Python `[project.scripts]`, `__main__.py`. | MVP |
| FR-IN-5 | Report test layout: test directories, test file patterns found, and the test command declared in a manifest (never executed). | MVP |
| FR-IN-6 | Report language mix by file count and bytes (not SLOC, see TOOL_LANDSCAPE, tokei/scc). | MVP |
| FR-IN-7 | Report important documents and configuration files that exist: README, CONTRIBUTING, `CLAUDE.md`, `AGENTS.md`, `.editorconfig`, linter and formatter configs, CI configs. Report names and sizes only, not contents. | MVP |
| FR-IN-8 | Report a top-level directory map with file counts, to a depth limit. | MVP |

### 2.3 Symbols — `rost symbols` (FR-SY)

| ID | Requirement | Priority |
|---|---|---|
| FR-SY-1 | Extract definitions (functions, methods, classes, structs, enums, traits/interfaces, type aliases, constants, modules) with name, kind, file, start/end line and, where available, a one-line signature. | MVP |
| FR-SY-2 | Extract references (calls, type uses, imports) by name using Tree-sitter tag queries. References are **name-based**, not type-resolved; output says so (`"resolution": "name"`). | MVP |
| FR-SY-3 | `--file PATH`: outline of one file. | MVP |
| FR-SY-4 | `--name NAME` (exact, or prefix with `--prefix`): definitions and referencing locations across the workspace. | MVP |
| FR-SY-5 | `--include-source`: attach source text for the selected ranges, subject to `--max-bytes`. | MVP |
| FR-SY-6 | MVP languages: Rust, TypeScript, TSX, JavaScript, JSX, Python, and the `<script>` blocks of Vue single-file components (parsed with the TS/JS grammar). | MVP |
| FR-SY-7 | Java and PHP grammars. | P2 |
| FR-SY-8 | Unsupported languages degrade gracefully: the file is still eligible for lexical matching, and the output marks it `"parsed": false`. | MVP |

### 2.4 Context construction — `rost context` (FR-CX)

| ID | Requirement | Priority |
|---|---|---|
| FR-CX-1 | Accept `--query TEXT` (free text treated as a bag of terms), plus optional `--symbol NAME`, `--path GLOB`, `--changed` (seed with Git changes). At least one seed is required. | MVP |
| FR-CX-2 | Term processing is purely lexical: lower-casing, splitting on non-alphanumerics, camelCase/snake_case/kebab-case splitting, a small fixed English stop-word list, and optional light suffix stripping (`-s`, `-es`, `-ing`, `-ed`). No synonyms, translation or inference. The processed terms are echoed in the output. | MVP |
| FR-CX-3 | Rank candidates using the signals in [ARCHITECTURE.md §6](ARCHITECTURE.md#6-ranking-model): term matches in symbol names, paths and comments; personalized PageRank over the definition/reference graph; Git change status; test↔source links. | MVP |
| FR-CX-4 | Return a ranked list of items (file, symbol, range, optional source excerpt). Each item has a `reasons` array listing each contributing signal with its value and weight. | MVP |
| FR-CX-5 | Respect `--max-bytes` as a hard ceiling on the serialized output. Lower-ranked items are dropped first, then excerpts shrink to signatures. `truncated: true` and a count of omitted items are reported. | MVP |
| FR-CX-6 | Report `est_tokens` with its method ([ADR-0003](DECISIONS/0003-byte-budgets-and-token-estimates.md)). `--budget N` is accepted as an alias that converts a token estimate into a byte limit using the documented ratio, and the output reports the conversion. | MVP |
| FR-CX-7 | Ranking weights are fixed in code and identified by a `rank_profile` field in the output. An optional `[rank]` section in `rost.toml` may override them. | P2 |
| FR-CX-8 | `--explain` adds per-signal raw scores for every returned item and the top 5 rejected candidates. | MVP |

### 2.5 Git — `rost changes` (FR-GIT)

| ID | Requirement | Priority |
|---|---|---|
| FR-GIT-1 | Use the installed `git` executable as the only source of truth ([ADR-0006](DECISIONS/0006-git-via-cli-subprocess.md)). | MVP |
| FR-GIT-2 | Report branch, upstream, ahead/behind counts, staged, unstaged, untracked and conflicted files (from `git status --porcelain=v2 -z --branch`). | MVP |
| FR-GIT-3 | Report per-file added and deleted line counts (`git diff --numstat -z`, staged and unstaged separately). | MVP |
| FR-GIT-4 | Map changed hunks to enclosing symbols (from `git diff -U0` hunk headers plus the symbol table). | MVP |
| FR-GIT-5 | List related tests for changed files (FR-CX-3 test↔source heuristics) and affected modules (reverse references, depth 1). | MVP |
| FR-GIT-6 | `--since REV` / `--last N`: recent commits as hash, subject and changed paths, capped by `--max-results`. | MVP |
| FR-GIT-7 | If `git` is missing or the directory is not a repository, return a structured `git_unavailable` warning, not a failure, from every command except `changes`, which fails with exit code 3. | MVP |

### 2.6 Dependencies — `rost deps` (FR-DEP)

| ID | Requirement | Priority |
|---|---|---|
| FR-DEP-1 | Declared direct dependencies per manifest (name, version requirement, kind: normal/dev/build/optional), parsed from the manifest file without running a package manager. | P2 |
| FR-DEP-2 | Resolved versions from lockfiles where the format is stable: `Cargo.lock`, `package-lock.json`, `pnpm-lock.yaml`, `yarn.lock` (v1), `poetry.lock`, `uv.lock`, `composer.lock`. | P2 |
| FR-DEP-3 | Internal module graph (file → file imports) for the MVP languages. | P2 |
| FR-DEP-4 | "Missing dependency" report: imports of packages not declared in a manifest (heuristic, labelled as such). | Later |
| FR-DEP-5 | Full transitive resolution, vulnerability data, license data for dependencies. **Delegated** to the ecosystem's own tools (`cargo tree`, `npm ls`, `pip`, `cargo-deny`, `npm audit`). | Rejected |

### 2.7 Diagnostics — `rost doctor` (FR-DOC)

Report-only. ROST never modifies or deletes files.

| ID | Requirement | Priority |
|---|---|---|
| FR-DOC-1 | Large generated or vendored directories inside the workspace, with sizes, and whether they are ignored by Git. | Later |
| FR-DOC-2 | Manifest and lockfile inconsistencies (lockfile missing or older than manifest; several lockfiles for one ecosystem). | Later |
| FR-DOC-3 | Declared test or build commands, and whether their executables are on `PATH`. Commands are never executed. | Later |
| FR-DOC-4 | Sensitive files that are **not** Git-ignored (names only), as a security hint. | Later |
| FR-DOC-5 | Building or testing the project. | Rejected (the agent runs the project's own commands) |

### 2.8 Security and privacy (FR-SEC)

| ID | Requirement | Priority |
|---|---|---|
| FR-SEC-1 | No network access. The binary contains no HTTP client. CI checks this with `cargo tree` against a deny-list of networking crates. | MVP |
| FR-SEC-2 | No telemetry and no update checks. | MVP |
| FR-SEC-3 | Default sensitive-file deny-list (names and globs, case-insensitive on every platform, checked by name before any filesystem access): `.env`, `.env.*` (except `*.example`, `*.sample`, `*.template`), `*.env`, `.envrc`, `.dev.vars`, `*.pem`, `*.key`, `*.p12`, `*.pfx`, `*.jks`, `*.keystore`, `*.kdbx`, `id_rsa*`, `id_ed25519*`, `id_ecdsa*`, `*.ppk`, `.npmrc`, `.pypirc`, `.netrc`, `_netrc`, `.git-credentials`, `credentials*.json`, `*service-account*.json`, `secrets.*`, `.aws/`, `.ssh/`, `.gnupg/`, `terraform.tfstate*`. | MVP |
| FR-SEC-4 | Sensitive files are never opened. Output reports only a count (`excluded_sensitive: N`), not names, except in `doctor` (FR-DOC-4). | MVP |
| FR-SEC-5 | The deny-list can be extended in `rost.toml`. Removing entries requires an explicit `allow_sensitive = [...]` list; there is no global off switch. | P2 |
| FR-SEC-6 | Every output item (manifest scripts and names since M4, source excerpts from M7) is scanned for high-confidence secret patterns (private key blocks, common provider token prefixes, JWTs, passwords in URLs). Matches are redacted as `«redacted:kind»` and counted in the envelope's `redacted` field. Documentation placeholders such as `user:password@` are left alone. This is a safety net, not a guarantee, and the documentation says so. | MVP |
| FR-SEC-7 | ROST writes no files in the workspace. A later cache lives in the per-user cache directory (`%LOCALAPPDATA%\rost\cache` on Windows), never in the repository. | MVP |

### 2.9 Output contract (FR-OUT)

| ID | Requirement | Priority |
|---|---|---|
| FR-OUT-1 | `--format json` (default when stdout is not a terminal), `--format text` (default on a terminal). `--format jsonl` (since M6): line 1 holds every top-level field except `result`, then one line per item; errors stay one line. With `--pretty` the byte limit and `size` still describe the compact form. | MVP |
| FR-OUT-2 | Every JSON document has a top-level `schema` field such as `"rost.context/1"`. Breaking changes bump the major number ([ADR-0010](DECISIONS/0010-versioned-deterministic-json-output.md)). | MVP |
| FR-OUT-3 | Deterministic: same input, same bytes. Stable sort orders with explicit tie-breakers; no timestamps, durations, absolute paths or hash-map iteration order in default output. Timing appears only with `--stats`. | MVP |
| FR-OUT-4 | Compact: no pretty-printing by default for JSON (`--pretty` to enable); omit empty and default-valued fields; short, documented field names. | MVP |
| FR-OUT-5 | Global limits on every command: `--max-results N`, `--max-bytes N`. Defaults (16 KiB for `context`, 24 KiB for other commands) stay below Claude Code's 30,000-character default for Bash output, which is the MVP integration path, and below its 50,000-character threshold for MCP results ([AGENT_INTEGRATION.md §3.3](AGENT_INTEGRATION.md#33-output-limits-in-claude-code)). A byte count is never smaller than the character count, so a byte cap is a safe bound. | MVP |
| FR-OUT-6 | Errors are JSON objects on stdout with `schema: "rost.error/1"`, a stable `code` and a message; human text goes to stderr. Exit codes: 0 ok, 1 internal error, 2 usage error, 3 precondition unmet (for example not a Git repository), 4 limit exceeded with `--strict-limits`. | MVP |
| FR-OUT-7 | JSON Schema files for every output type are published in the repository and tested against golden outputs. | MVP |

### 2.10 Agent integration (FR-AG)

| ID | Requirement | Priority |
|---|---|---|
| FR-AG-1 | A Claude Code Skill (`SKILL.md`) teaching the agent when and how to call the ROST CLI. It is shipped in the repository and installed only by explicit user action. | MVP |
| FR-AG-2 | `rost mcp`: a stdio MCP server exposing at most 4 tools, backed by the same library functions as the CLI. | P2 |
| FR-AG-3 | `rost setup claude --print` prints the `.mcp.json` entry and Skill install steps. `--write` writes them only after an interactive confirmation, and never edits user-scope settings. | P2 |
| FR-AG-4 | No vendor-specific logic in the core library. Claude-specific behaviour lives only in the integration layer and the Skill text. | MVP |

---

## 3. Non-functional requirements

| ID | Requirement | Measure | Priority |
|---|---|---|---|
| NFR-1 | Process model: start, compute, print, exit. No daemon, no child processes other than `git`, no watchers. The MCP server (P2) runs only as long as its client keeps it alive, and it does no work between requests. | Code review; process inspection in tests | MVP |
| NFR-2 | Startup: `rost --version` wall time | ≤ 20 ms p50 on the reference machine *(provisional)* | MVP |
| NFR-3 | `rost context` cold run, 10k-file corpus | ≤ 1.5 s p50, ≤ 300 MiB peak working set *(provisional; spike S2: time at risk without lexical pre-filtering, memory well within budget at < 50 MiB)* | MVP |
| NFR-4 | Thread count bounded by `--threads N` (default: min(logical CPUs, 8)) | Test | MVP |
| NFR-5 | Memory bounded: per-file size cap, streaming walk, no whole-repository content buffer | Peak working set recorded in benchmarks | MVP |
| NFR-6 | Release binary size | ≤ 15 MiB stripped *(provisional; spike S1 measured 6.43 MiB with the MVP grammars)* | MVP |
| NFR-7 | Clean release build time on the CI Windows runner | Recorded per release, with a regression alert at +25% | MVP |
| NFR-8 | Determinism: identical output across 10 repeated runs and across thread counts 1 and N | CI test | MVP |
| NFR-9 | Platforms: Windows 11 x64 (MSVC) as primary; Linux x64 and macOS arm64 built and tested in CI | CI matrix | MVP |
| NFR-10 | Stable Rust only; MSRV declared and tested | CI | MVP |
| NFR-11 | Dependency and license policy enforced by `cargo-deny` | CI | MVP |
| NFR-12 | No `unsafe` in ROST's own code, except in a dedicated Windows FFI module if one becomes necessary (justified in an ADR) | `#![deny(unsafe_code)]` at crate root, with a single targeted `#[allow(unsafe_code)]` on the FFI module if needed (`forbid` cannot be relaxed in submodules) | MVP |
| NFR-13 | Windows paths: Unicode names, paths longer than 260 characters, mixed case, reserved names (`CON`, `NUL`, …) found in a repository must not crash or escape the root | Fixture tests | MVP |

---

## 4. MVP definition (v0.1)

The smallest release that is measurably useful to Claude Code:

1. `rost inspect`
2. `rost symbols` (`--file`, `--name`)
3. `rost context --query` with `--max-bytes`, `--explain`
4. `rost changes`
5. Languages: Rust, TS/TSX/JS/JSX, Vue SFC script blocks, Python
6. JSON output contract with schemas and golden tests
7. A Claude Code Skill that calls the CLI
8. Published benchmark results on pinned corpora

Explicitly **not** in the MVP: `map`, `deps`, `doctor`, `search`, MCP server, persistent cache, Java and PHP, configuration file overrides beyond ignore rules.

Rationale: U1 to U5 cover most exploratory round trips. The MCP server is deferred because the CLI plus a Skill reaches Claude Code without any tool-schema context cost and without a long-lived process, and because adding MCP pulls in an async runtime ([ADR-0007](DECISIONS/0007-agent-integration-surface.md)). That cost should be paid only after the CLI's value is shown.

## 5. Acceptance criteria for v0.1

- All MVP functional requirements have passing tests.
- On the context-quality benchmark ([RESOURCE_BUDGET.md §6](RESOURCE_BUDGET.md#6-context-quality-and-token-savings)), `rost context` at a 16 KiB cap reaches a recall of changed files at least as high as the baseline workflow, while returning at most 50% of the baseline's bytes *(provisional target, to be confirmed after the first measurement)*.
- Performance numbers are published for every corpus. Any NFR still marked provisional is either confirmed, revised with a written reason, or recorded as a known gap.
- `cargo-deny` passes and no networking crates are present in the dependency tree.
