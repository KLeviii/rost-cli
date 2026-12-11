# ROST — Architecture

Status: draft for review · 2026-12-09 · Decisions referenced as ADR-NNNN live in [DECISIONS/](DECISIONS/).

## 1. Architecture drivers

Ranked; the higher driver wins a conflict.

1. **Low, bounded resource use per invocation**: start, compute, print, exit. No daemon, no watcher, no network.
2. **Safety**: never read outside the workspace, never read or emit secrets, never modify files.
3. **Useful, compact, deterministic output for agents**: ranked, explained, byte-capped, versioned JSON.
4. **Maintainability by a small open-source team**: one package, few dependencies, no duplicated logic between CLI and MCP.
5. **Windows-first portability**: correct on Windows 11 (Unicode, long paths, junctions), and buildable on Linux and macOS.

Quantities assumed for design (not measured yet): repositories of 1k–100k tracked files; 95% of source files under 100 KiB; agent calls of 1–20 ROST invocations per session.

## 2. Context

```mermaid
flowchart LR
  user([Developer]) -->|asks| agent[Claude Code / other agent]
  agent -->|Bash: rost … --format json| cli[rost CLI process]
  agent -.->|P2: MCP stdio JSON-RPC| mcp[rost mcp process]
  cli --> core[(ROST core library)]
  mcp --> core
  core -->|read-only| fs[(Workspace files)]
  core -->|subprocess, read-only commands| git[git executable]
  core -.->|P2+: optional| cache[(Per-user cache dir)]
```

Trust boundaries (dashed in the threat model, §9): agent → ROST (arguments are untrusted input), ROST → filesystem (repository content is untrusted data), ROST → `git` (output is parsed defensively).

## 3. Package structure

**One Cargo package with a library target and a binary target** ([ADR-0001](DECISIONS/0001-single-package-lib-and-bin.md)). Modules enforce boundaries; a workspace split is deferred until a measured reason appears (for example, publishing the core separately or isolating the MCP runtime's compile cost).

```
rost/
  Cargo.toml            # [lib] + [[bin]] rost; feature "mcp" (P2)
  src/
    main.rs             # thin: parse args → call app::run → print
    lib.rs              # public API used by main.rs and tests
    cli/                # argument parsing, text rendering          (adapter)
    mcp/                # P2, cfg(feature = "mcp"): stdio server    (adapter)
    app/                # command use cases: inspect, symbols, context, changes
    workspace/          # root resolution, walk, containment, sensitive filter, file reading
    lang/               # language detection, Tree-sitter grammars, tag queries, Vue SFC extraction
    index/              # in-memory symbol table, reference graph (built per call)
    rank/               # term processing, lexical scoring, personalized PageRank, signal fusion
    git/                # git subprocess runner and porcelain parsers
    project/            # manifest parsing, ecosystem/framework detection, entry points, tests layout
    output/             # envelope, schemas, budgeting, deterministic serialization, redaction
    limits.rs           # Limits struct shared by all layers
    error.rs            # error enum with stable codes
  schemas/              # JSON Schema per output type
  tests/                # integration + golden tests over fixture repositories
  benches/              # corpus benchmarks (driven by a script, not by cargo bench alone)
  integrations/claude/  # SKILL.md, example .mcp.json
```

### Dependency direction rules

```mermaid
flowchart TD
  cli --> app
  mcp --> app
  app --> project & index & rank & git & output
  index --> lang & workspace & error
  rank --> index & lang & error
  project --> workspace
  lang --> error
  output --> limits & error
  workspace --> limits & error
  limits --> error
  app --> limits & workspace & error & lang & index & rank & git
  cli --> output & error
```

The edges between modules that exist are enforced by `tests/architecture.rs`; a new module or edge must be added there and here together.

- `cli` and `mcp` are adapters. They translate arguments into an `app` request and render the `app` response. They contain no business logic. CI enforces this: `tests/architecture.rs` allows `cli` to import only `app`, `output` (renderers) and `error` (the error type); `app` re-exports what adapters need (`LimitRequest`, `ROOT_ENV_VAR`).
- `app` is the only module that composes the domain modules.
- `workspace` depends on nothing internal. It is the single owner of file access: **no other module opens files**. This makes containment and sensitive-file filtering enforceable in one place.
- `git` is the single owner of subprocess execution.
- No cycles. Checked by a module-dependency test (a small `syn`-free script that greps `use crate::` lines) or by `cargo-modules` in CI.

## 4. Components

| Component | Responsibility | Owns | Interface (Rust, indicative) | Depends on |
|---|---|---|---|---|
| `workspace` | Resolve root, walk files with ignore rules, enforce containment, filter sensitive files, read files with size caps | File list, read buffers | `Root::resolve(explicit, env, cwd)`; `Workspace::open(root, &Limits)`; `ws.walk() -> Walk` (sorted files plus exclusion counts); `ws.read(&FileEntry) -> Result<Content>` (text, binary or too large); `ws.resolve_file(arg) -> Result<FileEntry>` for caller-supplied paths. Implemented in M3 | `ignore`, `globset`, `limits`, `error` |
| `lang` | Map file → language; parse with Tree-sitter; run ROST-owned queries (`src/lang/queries/*.scm`) with the core `Query` engine; Vue `<script>` blocks parsed in place (bytes outside them blanked) plus template references from text (M9); produce `FileSymbols` | Grammar registry, query files | `Language::from_file_name(name)`; `extract(Language, &[u8]) -> Result<FileSymbols { symbols, syntax_errors }>` (references and imports join in M6) | `tree-sitter`, grammar crates; `error` only inside the crate |
| `index` | Parse workspace files in parallel (`std::thread::scope`, atomic work index; one `Worker` per thread, queries shared); optional byte pre-filter for one identifier; M7 adds the file-level reference graph | `Index { files, unparsed, problems }`; M7: `RefGraph` (CSR adjacency) | `index::build(ws, &walk, Option<&Filter>, Mode, threads) -> Index`; `Filter::name(name, prefix)` | `lang`, `workspace`, `error` (rayon rejected in S2) |
| `rank` | Term processing (`rank::terms`), idf-weighted lexical scoring with identifier splitting, personalized PageRank over the file graph, signal fusion, explanations | Weights and constants per `Profile` (`fused-1`, baselines `lexical-1`, `graph-1`) | `rank(&Index, &paths, &Query, Profile) -> Ranking` | `index`, `lang`, `error` |
| `git` | Find the work tree (nearest ancestor with `.git`, without starting `git`); run `git` with fixed argument lists, a hardened environment, a 10 s timeout and a 64 MiB output cap; parse porcelain v2 status, `-U0` diffs (ranges and line counts in one pass) and log | — | `Git::open(root, timeout)`, `status()`, `diff(Side::{Staged, Unstaged, Head})`, `log(n, since)` | `std::process` only |
| `project` | Parse manifests (TOML, JSON, minimal XML/Gradle scanning), detect ecosystems, frameworks, entry points, test layout | — | `inspect(&Workspace) -> ProjectInfo` | `serde_json`, `toml` |
| `output` | Response envelope, field naming, stable ordering, byte budgeting, token estimate, secret redaction, JSON/text rendering | Schema versions | `Document<H>::render(Vec<Candidate>, &Limits) -> Result<String>`; `fit(candidates, available, max_results)`; `render_error(&Error)`. Implemented in M2: envelope, budgeter, error documents. Redaction and text rendering come later | `limits`, `error`, `serde`, `serde_json` |
| `app` | Use cases: `inspect`, `symbols`, `context`, `changes` (MVP); `map`, `deps`, `doctor` later | — | `app::inspect(&InspectRequest) -> Result<String>` (finished compact JSON; implemented in M4), later `app::context(...)` the same way | all of the above |
| `cli` | Argument parsing, help, format selection, exit codes | — | `main` | `clap` or `lexopt` ([ADR-0011](DECISIONS/0011-cli-argument-parser.md)) |
| `mcp` (P2) | stdio MCP server, tool schemas, request → `app` call mapping | Tool definitions | `rost mcp` | MCP implementation ([ADR-0007](DECISIONS/0007-agent-integration-surface.md)) |

### Data ownership

| Datum | Single writer | Validated at | Lifetime | Sensitive? |
|---|---|---|---|---|
| File list | `workspace` | walk (containment, ignore, deny-list) | one invocation | Names may be; sensitive names are never emitted |
| File contents | `workspace` (reads) | size and binary check | dropped after extraction, except excerpts selected for output | Potentially; redaction in `output` |
| Symbols and refs | `lang` → `index` | grammar parse result | one invocation (P2+: cache) | No |
| Rank scores | `rank` | — | one invocation | No |
| Git state | `git` | parser, defensive | one invocation | Commit subjects may contain names; emitted as-is (they are repository data the agent can already see) |
| Cache entries (P2+) | `index::cache` | fingerprint and version check on read | until evicted | No source text is stored, only extracted symbols |

## 5. Key flows

### 5.1 `rost context --query "work order save billing" --max-bytes 16384`

```mermaid
sequenceDiagram
  participant A as Agent
  participant C as cli
  participant P as app::context
  participant W as workspace
  participant L as lang/index
  participant G as git
  participant R as rank
  participant O as output
  A->>C: argv
  C->>P: ContextRequest{terms, seeds, limits}
  P->>W: open(root) + walk
  W-->>P: FileEntry stream (filtered)
  P->>L: parse supported files (parallel, size-capped)
  L-->>P: Index{symbols, refs, graph}
  P->>G: status + numstat (if --changed or default signals)
  G-->>P: changed files (or git_unavailable warning)
  P->>R: rank(index, seeds, weights)
  R-->>P: scored items + reasons
  P->>O: fit_to_budget(items, max_bytes), redact excerpts
  O-->>C: Envelope JSON (deterministic)
  C-->>A: stdout, exit 0
```

### 5.2 `rost symbols --file src/orders.ts`

Containment check on the argument → `workspace.read` → `lang::extract` on that one file only → outline → `output`. No walk and no graph. This is the cheapest command and the most frequent replacement for a whole-file Read.

### 5.3 `rost changes`

`git status --porcelain=v2 -z --branch` → `git diff --numstat -z` (staged and unstaged) → `git diff -U0` for hunk ranges → parse changed files only → map hunks to enclosing symbols → test links from filename conventions → reverse references at depth 1 (requires a walk and an index, bounded by `--max-results`) → output.

### 5.4 Failure flows

| Situation | Behaviour |
|---|---|
| `git` not installed / not a repository | `changes` exits 3 with `rost.error/1 {code: "git_unavailable"}`. Other commands continue without Git signals and add a warning. |
| `git` hangs (credential prompt, huge repository) | Every Git call uses `GIT_TERMINAL_PROMPT=0`, `GIT_OPTIONAL_LOCKS=0`, `-c core.fsmonitor=false` (plus `--no-ext-diff --no-textconv` for diffs), and a timeout (default 10 s). Exceeding it produces a warning and the Git signal is skipped. |
| Parse error in a file | Tree-sitter is error-tolerant: extract what parses, mark `"parse_errors": true`, continue. |
| File disappears during walk | Skip and count in `stats.skipped`. |
| Grammar panics or hits a pathological input | Each file parse has a timeout (Tree-sitter's progress callback or cancellation flag) and a byte cap. The file is skipped and reported. |
| Output would exceed `--max-bytes` | Budgeter drops items, reports `truncated`. With `--strict-limits`, exit 4. |
| Root contains 500k files | Walk stops at `--max-files` (default 200k *(provisional)*), warns, and results are partial with `"complete": false`. |
| Invalid UTF-8 content | Lossy decode for excerpts; flagged. Identifiers are extracted from bytes by Tree-sitter regardless. |

## 6. Ranking model

All ranking is deterministic arithmetic over lexical and structural features. Nothing here infers meaning.

### 6.1 Term processing

Query text → lower-case → split on non-alphanumerics → identifier splitting (`saveWorkOrder` → `save`, `work`, `order`; `work_order` → `work`, `order`) → drop stop-words → optional light suffix stripping. Identifiers in the index are split the same way. The processed term list is echoed in the output, so the agent sees exactly what was matched.

### 6.2 Signals

| Signal | Computation | Notes |
|---|---|---|
| `term.symbol` | Idf-weighted share of the query terms found in the split, stemmed name, times `0.5 + 0.5 · (matched name words / name words)`; 1 for an exact `--symbol` seed; halved for `impl` blocks, which rank below their type | IDF over the definitions of the call |
| `term.path` | Idf-weighted share of the query terms found in the path segments (last one without extension); 1 for a `--path` glob match | Applies to file items, including files ROST cannot parse |
| `term.text` | Term matches in comments and doc-strings captured by the tag query (when available) | Not implemented in M7 |
| `graph.rank` | Personalized PageRank over the file graph (edges referencer → definer, weight `sqrt(ref count) · ln((files + 1) / (referencing files + 1)) / definers`; names defined in more than 16 files add no edges), personalization = each file's strongest lexical hit (changed files from M8). A file item gets its rank, a definition the rank flowing to it along edges named after it; both minus the same quantity with uniform personalization, so hubs that every file uses do not dominate | Technique credited to Aider ([TOOL_LANDSCAPE §2.4](TOOL_LANDSCAPE.md#24-aider-repository-map--be-careful-not-to-copy)) |
| `git.changed` | 1 for a changed file (staged, unstaged or untracked; not deleted) and for its innermost changed definitions (a new file: its top-level definitions). Changed files also seed the personalization and `test.link` | Only with `--changed`, which switches the fused profile to `fused-2` (weights 0.35, 0.20, 0.20, 0.10, 0.15); without it no `git` runs |
| `git.recent` | Boost if the file was changed in the last N commits | P2 |
| `test.link` | Link between `foo.rs` ↔ `tests/foo.rs`, `foo.ts` ↔ `foo.test.ts`/`foo.spec.ts`, `foo.py` ↔ `test_foo.py`, and test files that reference the definition | Adds tests related to selected source and vice versa |

### 6.3 Fusion and explanation

`score(item) = Σ w_s · normalize_s(signal_s(item))`, where each signal is normalised to [0, 1] within the call and the weights `w_s` are versioned constants. Every returned item carries:

```json
{"path":"src/orders/save.ts","symbol":"saveWorkOrder","kind":"function","lines":[42,97],
 "score":0.81,"reasons":[["term.symbol",0.92,0.4],["graph.rank",0.55,0.3],["git.changed",1,0.1]]}
```

(`[signal, normalized value, weight]`; compact array form to save bytes, documented in the schema.)

### 6.4 Determinism

- Fixed PageRank iteration count (30), damping 0.85, dangling mass returned to the personalization vector, `f64` arithmetic in a fixed summation order (edges sorted).
- Ties broken by (score desc, path asc, line asc, name asc).
- Parallel extraction results are sorted by path before index construction, so thread scheduling cannot affect results.

## 7. Output budgeting

1. Rank all candidates.
2. Serialize the envelope without items, but with worst-case values for `truncated`, `omitted` (the candidate count) and `size` (`bytes` = `max_bytes`), and measure its bytes. The real values can only be equal or shorter, so the bound is safe.
3. Add items in rank order, each serialized once, while `total + item_bytes ≤ max_bytes`.
4. If an item with an excerpt does not fit, retry it as signature-only.
5. Stop at the first item that does not fit even as signature-only, or at `max_results`.
6. Report `truncated`, `omitted`, `bytes`, `est_tokens`, `token_method`. `size.bytes` describes the document that contains it, so it is computed by re-serializing until the value is stable (at most a few passes). The result is checked against `max_bytes` before it is returned.

Token estimate: `est_tokens = ceil(bytes / R)`, where `R` is a documented ratio calibrated offline per content class ([ADR-0003](DECISIONS/0003-byte-budgets-and-token-estimates.md)).

## 8. Caching and incremental work

MVP: **none persistent** ([ADR-0004](DECISIONS/0004-no-persistent-index-in-mvp.md)). Every call walks and parses what it needs, in parallel, with per-command shortcuts (`symbols --file` parses one file; `symbols --name` pre-filters files by a byte search for the identifier, with ASCII word boundaries, and parses only those that contain it; with the filter, the index keeps only matching symbols).

**Lexical pre-filtering (MVP, from spike S2):** `context` first selects candidate files by path terms and by a fast byte search for query terms and their split forms, then parses only those candidates and their direct neighbours. This bounds parse work without any persistence.

Trigger to add a cache: benchmarks show that `context` on the 10k-file corpus exceeds its time target, **and** a prototype cache cuts warm time by at least 50%.

Planned design if triggered:

- Location: per-user cache directory (`%LOCALAPPDATA%\rost\cache\<root-hash>\`), never inside the repository.
- Key per file: relative path + size + mtime (fast check). An optional content hash (BLAKE3) guards against coarse mtime resolution.
- Value: serialized `FileSymbols` (no source text), plus grammar version and ROST schema version. A version mismatch invalidates the entry.
- Format: a single append-friendly file per root, using a compact binary serialization. SQLite is considered only if multi-process write contention becomes a real issue ([ADR-0004](DECISIONS/0004-no-persistent-index-in-mvp.md)).
- Bounded size (default 64 MiB total *(provisional)*), LRU eviction by root, `rost cache clear`, `--no-cache`.

## 9. Security architecture

| Boundary | Threat | Control |
|---|---|---|
| Agent → ROST args | Path traversal (`--file ../../secrets`), absolute paths outside root, UNC paths, device names | Lexical checks first, with no filesystem access: refuse sensitive names, NTFS stream names (any `:` in a component on Windows), and absolute paths that are not on a local drive (UNC, device and NT object paths), because opening them can contact an SMB server. Then resolve relative paths component by component from the canonical root, refusing `..` above the root and any link or junction; canonicalize and require `starts_with(root)`; check the deny-list again on the canonical path (8.3 short names). Implemented in M3 |
| Repository content → walker | Symlinks and junctions pointing outside the root; reparse-point loops | `follow_links(false)`; on Windows, treat every reparse point (symlink, junction, mount point) as a non-followed link. Spike S3 verified junction handling by std and `ignore`; directory symlinks still need CI fixture tests |
| Repository content → output | Secrets inside manifest text and source excerpts | Deny-list (never open); redaction pass on every item and warning in `output` (FR-SEC-6, `Candidate::new`); excerpts only for ranked items, under the byte cap |
| Repository content → parser | Pathological files (huge, deeply nested, minified) | Size cap, minified-line heuristic (average line length > 1,000 bytes → skip parse), per-file parse timeout |
| ROST → git | Git config in the repository running commands (`core.fsmonitor`, `core.pager`, external diff drivers, textconv filters, aliases, hooks) | Only read-only plumbing and porcelain commands with fixed argument lists; `-c core.fsmonitor=false -c core.pager=cat`, `--no-optional-locks`, `--no-ext-diff --no-textconv` on every diff, `GIT_TERMINAL_PROMPT=0`; never invoke aliases; no hooks run for these commands. The residual risk from repository-local git config is documented in SECURITY.md |
| ROST → network | Data exfiltration | No networking crates; checked in CI |
| MCP client → `rost mcp` (P2) | Same as CLI arguments, plus large or malicious JSON | Size cap on requests; `serde` with `deny_unknown_fields`; per-request limits enforced server-side, regardless of client-supplied values above a hard ceiling |

## 10. Concurrency model

- Synchronous core. Parallelism only for CPU-bound file parsing, with a bounded thread pool (`--threads`, default min(logical CPUs, 8)).
- Parsing: `std::thread::scope` with an atomic work index and one `TagsContext` per thread. Spike S2 measured no difference from `rayon`, so rayon is not used.
- Walking starts from the plain Win32 form of the root (`C:\x`), not the verbatim form that `canonicalize` returns: the spike walker took 0.42–0.46 s on rust-lang/rust from the verbatim form and 0.17–0.21 s from the plain form (M3). Containment checks still compare against the verbatim form.
- Walking: `ignore::WalkParallel`, about 6× faster than the sequential walker on django in spike S2 (95 ms vs 584 ms). Results are sorted by path before indexing, to keep output deterministic.
- Tag queries are compiled lazily, per language actually present in the files being parsed. Compiling all MVP queries up front costs 130–180 ms per process (spike S2).
- No async runtime in the core. If the MCP adapter needs tokio, it is confined to `src/mcp/`, behind a Cargo feature, and uses a current-thread runtime that calls the synchronous core ([ADR-0007](DECISIONS/0007-agent-integration-surface.md)).

## 11. Configuration

Precedence: CLI flags > `ROST_*` environment variables > `rost.toml` at the workspace root (P2) > built-in defaults. The MVP reads only ignore files and flags. Configuration never disables containment, and it can relax the sensitive-file deny-list only through an explicit allow-list.

## 12. Observability

No telemetry. `--stats` adds timings per phase (walk, parse, rank, render), file counts, peak memory where the OS exposes it, and thread count. `ROST_LOG=debug` writes diagnostics to stderr. Logging uses a few `eprintln!`-based macros; no logging framework in the MVP.

## 13. Alternatives considered

| Question | Option chosen | Alternatives rejected (see ADRs) |
|---|---|---|
| Package layout | Single package, lib + bin | Multi-crate workspace (`rost-core`, `rost-cli`, `rost-mcp`) — premature; revisit when publishing the core or when MCP compile cost matters |
| Symbol extraction | Tree-sitter tag queries | LSP per call (too slow to start); ctags (GPL, external); custom parsers (cost); regex heuristics (inaccurate) |
| Persistence | None in MVP | SQLite index; redb; custom cache — deferred until measured need |
| Git | `git` CLI subprocess | `git2` (C libgit2, build complexity); `gix` (pure Rust, high compile cost, large API surface) |
| Ranking | Lexical + personalized PageRank + Git + tests, explained | Embeddings; BM25 alone; PageRank alone (Aider-style) — both kept as benchmark baselines |
| Agent surface | CLI + Skill first, MCP second | MCP first (pulls async runtime and session-long process before value is proven) |

## 14. Risks and open questions

See [ROADMAP.md §5](ROADMAP.md#5-technical-risks) for the full risk register. The architectural ones:

- Name-based references produce false edges for common names (`get`, `new`, `init`). Mitigation: IDF and "defined in more than K files" damping, as Aider does; measured on the benchmark.
- Stock tag queries are incomplete (TS) or miss `<script setup>` patterns (Vue). ROST must own and test its queries (found in spike S1).
- Directory symlinks are untested on Windows (spike S3 covered junctions only).
- Cold-start per call is **not** fast enough on L-class repositories without a cache: 7.9 s warm, about 48 s on a first run (spike S2).

## 15. First buildable slice and evolution

1. `workspace` + `output` + `rost inspect` (no parsing). This proves walking, containment, deny-list, the envelope and the determinism tests.
2. `lang` for Rust and TypeScript + `rost symbols --file`.
3. `index` + `rost symbols --name`.
4. `rank` + `rost context`.
5. `git` + `rost changes` + the Git signal in `context`.
6. Python and Vue; benchmarks; Skill; v0.1.
7. P2: MCP adapter, `map`, `deps`, Java/PHP, optional cache if triggered.
