# ROST — Roadmap

Status: draft for review · 2026-12-09

No dates are promised. Phases end when their exit criteria are met.

## 1. Phases

### Phase 0 — Research and design (this phase)

Deliverables: the documents in `docs/`, ADRs 0001–0013, open-source repository files. Exit: maintainers review the architecture and resolve the open questions in §6.

### Phase 1 — Spikes (throwaway code kept in `spikes/` for transparency, outside the shipped package)

Each spike answers one question with numbers, and its result is recorded in the ADR it affects.

| Spike | Question | Output | Affects |
|---|---|---|---|
| S1 | Do the grammar crates for Rust, TS/TSX, JS, Python (and later Java, PHP) load with `tree-sitter` 0.27? What does each add to the stripped release binary? Do their `TAGS_QUERY` constants give usable defs and refs? Can Vue `<script>` blocks be parsed with the TS grammar using byte-offset mapping? | Compatibility table, size per grammar, sample tag output | ADR-0005, NFR-6 |
| S2 | Walk speed: `ignore::Walk` vs `WalkParallel` on the S/M/L corpora on Windows; parse throughput with `std::thread::scope` vs `rayon` | Timings | ARCHITECTURE §10, rayon decision |
| S3 | Windows: do `std::fs::symlink_metadata` / `FileType::is_symlink` and `ignore` (with `follow_links(false)`) treat junctions and other reparse points as links? Do paths longer than 260 characters work without a manifest? How are reserved names (`NUL`, `CON`) handled? | Fixture test results | ADR-0009, `windows-sys` decision |
| S4 | `clap` vs `lexopt`: binary size and clean build time difference | Numbers | ADR-0011 |
| S5 | MCP: `rmcp` (feature `server` + `transport-io`) vs minimal synchronous JSON-RPC: binary size, build time, spec coverage, behaviour with Claude Code | Numbers + working prototype | ADR-0007 |
| S6 | Commit-based benchmark harness on one corpus with a lexical-only prototype: is the ground-truth method workable? | Harness + first recall numbers | RESOURCE_BUDGET §6 |

Exit: every spike recorded; ADRs updated from Proposed to Accepted (or replaced).

**Status (2026-12-09):** S1–S6 have run. Results are in [spikes/README.md](../spikes/README.md). ADRs 0005, 0009 and 0011 are Accepted. ADR-0007 recommends rmcp, with the final decision after a P2 end-to-end test.

Follow-ups the spikes raised, folded into MVP tasks:

- Write ROST-owned tag queries (M5): the stock TS query misses most definitions, and Vue `<script setup>` needs its own patterns.
- Compile tag queries lazily per language (M5).
- Use `WalkParallel` (M3).
- In the benchmark harness (M10), evaluate against each commit's parent tree, and add a baseline that reads line ranges.
- Add a Vue application corpus (M10).
- Test directory symlinks in CI fixtures (M3).
- In `context` (M7), pre-filter candidate files lexically (path terms, and a fast byte search for query terms) before parsing. On rust-lang/rust, a full parse takes 7.9 s warm and 47.6 s cold.
- The per-file cache (ADR-0004) is effectively required for L-class repositories; plan it for P3 unless the M class also misses its target.

### Phase 2 — MVP (v0.1)

Order follows the buildable slices in [ARCHITECTURE.md §15](ARCHITECTURE.md#15-first-buildable-slice-and-evolution).

| # | Task | Requirements | Depends on |
|---|---|---|---|
| M1 | Repository bootstrap: `Cargo.toml` (lib + bin), `rust-toolchain.toml`, `deny.toml`, CI (fmt, clippy, test, deny, MSRV) on Windows, Linux, macOS. **Done locally 2026-12-09**: fmt, clippy, tests, MSRV 1.90 check and `cargo deny check` pass on Windows (MSVC target); the GitHub Actions workflow has not run yet (no remote repository) | NFR-9..11 | Phase 1 |
| M2 | `limits`, `error`, `output` envelope, deterministic JSON writer, budgeter, schemas folder, golden-test harness. **Done locally 2026-12-09.** `--format text`, `--pretty` and `jsonl` move to M4 with the first command | FR-OUT-* | M1 |
| M3 | `workspace`: root resolution, walk, ignore rules, containment, deny-list, size and binary checks; fixture repository W. **Done locally 2026-12-09.** Junctions tested on Windows; directory symlinks are tested only where they can be created (Linux and macOS CI, or Windows with Developer Mode). Making the skip-directory list configurable (FR-WS-3) waits for `rost.toml` (P2). Full walk with all filters, 8 threads, warm cache: django 0.12–0.19 s, rust-lang/rust 0.40–0.63 s | FR-WS-*, FR-SEC-1..4, 7 | M2, S3 |
| M4 | `project` + `rost inspect`. **Done locally 2026-12-10**: all global options, `--format json\|text`, `--pretty`; per-kind caps keep large monorepos readable. Warm, one machine: django 90 ms, rust-lang/rust 318 ms end to end. Release binary 2.51 MiB. Redaction (FR-SEC-6) moved here from M7 because `inspect` already prints manifest text; it runs on every item and warning, adds no measurable time (rust-lang/rust 270 ms warm), and the false-positive probe over every readable file found 3 hits in django (all URL-validator test fixtures such as `foo:bar@`), 28 in rust-lang/rust (AWS key IDs and URLs in CI test fixtures), none in vuejs/core or ripgrep. Deferred: `--format jsonl` (M6) and Maven/Gradle details beyond Spring Boot detection | FR-IN-* | M3 |
| M5 | `lang` for Rust and TS/JS + `rost symbols --file`. **Done locally 2026-12-10**: ROST-owned query files run with the core `Query` engine (`tree-sitter-tags` dropped); kinds function, method, class, struct, enum, union, trait, interface, type, constant, module, macro, impl, nested by range with `parent`; signatures up to the body; `--kind`; `parsed: false` with a reason for unsupported, binary and too-large files; `rost.symbols/1` already reserves the `--name` fields. Release, warm, one machine: 21 ms for a small TSX file, 32–39 ms for 69–106 KiB TypeScript, 49–85 ms for 157–213 KiB Rust (query compile included). Release binary 7.38 MiB; 11 direct dependencies, 52 crates in the normal build (109 with dev-dependencies). Files reported with `syntax_errors`: 0 of 22 (ROST), 0 of 105 (ripgrep), 2 of 455 (vuejs/core), 2 of 62 (rustc_borrowck), 10 of 46 (`library/core/src/iter`, 8 of them nightly-only `[const]` bounds); definitions after an error region are still found. Known limits: a large file shows a prefix of its symbols (use `--kind` or `--max-results`). The Linux clippy check can no longer run from Windows (the grammars need a Linux C compiler); CI's Linux job covers it | FR-SY-1, 3, 6, 8 | M3, S1 |
| M6 | `index` + `rost symbols --name`. **Done locally 2026-12-10**: name-based references (call, type, import) with the enclosing definition; `--name`, `--prefix` (2+ characters), `--include-source` (redacted, dropped first under budget), `--kind` filters definitions only; files are byte-filtered for the identifier before parsing, and matching files ROST cannot parse are listed under `unparsed`; `--format jsonl` for all commands. Release, warm, one machine: vuejs/core 138 ms (`createApp`) and 200 ms (`get`), ripgrep 147 ms, rust-lang/rust 1.3 s for a rare name (26 of 39,270 files parsed; reading the files dominates) and 5.5 s for `new` (7,282 files parsed, 35,356 matches); peak working set 54 MiB and 251 MiB for those two. Known limits: common names on L repositories are slow and every match is serialized before the budget cuts it; references are name-based, so same-named methods of different types are mixed | FR-SY-2, 4, 5 | M5 |
| M7 | `rank` + `rost context` with `--explain`. **Done locally 2026-12-10**, profile `fused-1`: `--query`, `--symbol`, `--path` seeds; signals `term.symbol`, `term.path`, `graph.rank`, `test.link` (`term.text` not implemented; `git.changed` comes with M8 and will change the profile name); excerpts of at most 30 lines, dropped in rank order under budget and not restored below; `--explain` adds raw values and the next 5 rejected candidates; hidden `--rank lexical|graph` baselines for M10. Release, warm, one machine: ripgrep 135 ms, vuejs/core 287–336 ms (S target ≤ 200 ms **missed**; parsing 529 files takes 266–306 ms), rust-lang/rust 8.0–10.0 s over runs (L target ≤ 6 s **missed**; parsing 39k files takes 6.4–8.4 s, ranking 1.4 s), peak working set 41 MiB (core) and 537 MiB (rust). django (M) cannot be judged until Python parsing (M9): only its JavaScript is ranked. Ranking quality is unmeasured until the M10 benchmark | FR-CX-1–6, 8 | M6 |
| M8 | `git` + `rost changes`; Git signal in `context`. **Done locally 2026-12-11**: `rost changes [--staged\|--unstaged]` lists changed files (branch, upstream, ahead/behind, change kind, rename source, line counts, binary flag), the innermost changed definitions, linked test files and dependents (files referencing a changed definition's name, depth 1); `--last N` / `--since REV` list commits (12-digit hash, subject, paths). Sensitive paths are left out and counted. `context --changed` seeds with changed files and adds the `git.changed` signal (profile `fused-2`); without `--changed`, `context` starts no `git`. Two `git` runs per call (status and one `-U0` diff, side by side; the work tree is found without starting `git`), because each start costs 100–250 ms on Windows. Names whose text occurs in more than 100 files (`new`, `build`) are not looked up for dependents and are reported as `dependents_skipped`. Release, warm, one machine, one changed file: ripgrep 185–245 ms, vuejs/core 205–245 ms, rust-lang/rust 1.3–1.4 s (git 0.7–0.8 s of it). Integration tests build temporary repositories (untracked, staged, unstaged, rename, conflict, detached HEAD, unborn branch, workspace root in a subdirectory). Known limits: dependents are found by name, so `Command` also matches users of `std::process::Command`; submodule contents are not listed | FR-GIT-* | M3 (parallel with M5–M7) |
| M9 | Python and Vue SFC support. **Done locally 2026-12-11**: `tree-sitter-python` 0.25.0 with ROST-owned queries (classes, functions, methods, decorated definitions starting at the first decorator, module-level UPPER_CASE constants, `type` aliases; calls, decorators, base classes, annotations, imported names). Vue: every byte outside the `<script>` blocks is blanked (line breaks kept) and the result is parsed with the TypeScript grammar, so lines and offsets are those of the `.vue` file; the template adds name-based `call` references for components used as tags (`<save-button>` resolves to `SaveButton`), event handlers and calls inside `{{ }}` and directive values. Test links ignore stems shared by more than 3 source files (`__init__`, `mod`, `index`, `models`). Release binary 8.55 MiB; 12 of 12 direct dependencies; 45 crates in the normal build. django (M) `context`: 2.6–2.7 s warm on a day the same machine measured rust-lang/rust at 16–18 s (8–10 s at M7), so all timings of this run are about twice the earlier ones; M target ≤ 1 s **missed**, parsing 2,988 Python files takes 2.2 s. Known limits: `lang="tsx"` blocks with JSX parse with errors; template references are found from text, and kebab-case tags are not found by `symbols --name` (the byte pre-filter looks for the PascalCase name) | FR-SY-6 | M5 |
| M10 | Benchmark harness, corpora pinned, first published results; tune weights on two corpora, hold out the third | RESOURCE_BUDGET | M7, M8, S6 |
| M11 | Claude Code Skill, README usage, `AGENTS.md` snippet. **Done 2026-12-11**: [integrations/claude/skills/rost/SKILL.md](../integrations/claude/skills/rost/SKILL.md) and [integrations/agents/AGENTS.md](../integrations/agents/AGENTS.md); both are copied by the user, nothing is installed automatically. Not yet measured with Claude Code (RESOURCE_BUDGET §6.4) | FR-AG-1, 4 | M7 |
| M12 | Release pipeline: reproducible Windows build, checksums, GitHub Release, `cargo install` path | §4 | M1 |

Exit (v0.1): acceptance criteria in [PRODUCT_REQUIREMENTS.md §5](PRODUCT_REQUIREMENTS.md#5-acceptance-criteria-for-v01).

### Phase 3 — Integration and breadth (v0.2–v0.3)

- `rost mcp` (feature `mcp`), at most 4 tools; `rost setup claude --print/--write`.
- `rost map`.
- `rost deps` (manifests, lockfiles, internal import graph).
- Java and PHP grammars behind features.
- Per-file cache, only if the ADR-0004 trigger fires.
- `rost.toml` configuration (rank weights, ignore additions, allow-list for sensitive patterns).

### Phase 4 — Hardening (towards v1.0)

- `rost doctor` (report only).
- Freeze schemas at `/1` majors and CLI flags; semver from here.
- Distribution: winget and Scoop manifests; signed Windows binaries (investigate options and cost for open-source code signing).
- End-to-end Claude Code evaluation (RESOURCE_BUDGET §6.4).

## 2. Testing strategy

| Level | What | Where |
|---|---|---|
| Unit | Term splitting, BM25, PageRank on small graphs, budgeter, redaction patterns, porcelain parsers, manifest parsers | `src/**` `#[cfg(test)]` |
| Golden | Full command output on fixture repositories, compared byte for byte; run with `--threads 1` and `--threads 8` | `tests/golden/` |
| Security fixtures | Repository W: links and junctions outside the root, `..` arguments, UNC paths, sensitive files (committed and ignored), secrets inside source, long and Unicode paths, reserved names | `tests/security/` |
| Property | Budgeter never exceeds `max_bytes`; output paths are always inside the root; determinism under file-order shuffles | `proptest` (dev-dependency only) |
| Integration with Git | Temporary repositories built in tests with the `git` CLI; status and diff edge cases (renames, conflicts, submodules, worktrees) | `tests/git/` |
| Schema | Every golden output validates against its JSON Schema | CI step |
| Benchmarks | Corpora S/M/L, quality and performance | `benches/` scripts, not in the default `cargo test` |
| Fuzz (P3) | Manifest parsers and Git output parsers | `cargo fuzz` (Linux CI) |

Dev-dependencies (e.g. `proptest`, `insta` or a hand-written golden helper, `tempfile`) are allowed, because they do not ship. They are still license-checked.

## 3. Open-source operations

- **CI (planned, not yet created).** GitHub Actions matrix (windows-latest, ubuntu-latest, macos-latest): `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test --locked`, MSRV job, `cargo deny check` (licenses, advisories, bans, sources), schema validation, S-corpus benchmark with regression thresholds. The workflow files are created in M1, together with the first crate, so CI is never red from day one.
- **Dependency and license audit.** `cargo-deny`, with the allow-list from ADR-0008 and a ban list for networking crates (FR-SEC-1). Dependabot or Renovate for updates.
- **Reproducible Windows builds.** Pinned toolchain (`rust-toolchain.toml`), committed `Cargo.lock`, `--locked`, `--remap-path-prefix` for source paths, and MSVC linker `/Brepro` for deterministic PE timestamps. Reproducibility is verified by building twice on different runners and comparing hashes. Whether bit-identical output is achievable with MSVC and the C grammars is an open question, to be checked in M12 [A].
- **Releases.** GitHub Releases with SHA-256 checksums, a CycloneDX SBOM (via `cargo-cyclonedx`, to be evaluated), and `cargo auditable` metadata, also to be evaluated.
- **Public benchmark methodology.** RESOURCE_BUDGET.md plus scripts and raw results in `benches/`.

## 4. Dependencies between workstreams

```mermaid
flowchart LR
  P0[Phase 0 docs] --> S[Spikes S1-S6]
  S --> M1 --> M2 --> M3
  M3 --> M4
  M3 --> M5 --> M6 --> M7
  M3 --> M8
  M5 --> M9
  M7 --> M10
  M8 --> M10
  M7 --> M11
  M1 --> M12
  M10 --> R01[v0.1]
  M11 --> R01
  M12 --> R01
  R01 --> P3[MCP, map, deps, cache?]
```

## 5. Technical risks

| # | Risk | Likelihood | Impact | Mitigation | Owner phase |
|---|---|---|---|---|---|
| R1 | Ranking quality does not beat the grep-and-read baseline enough to matter | Medium | High: no reason to exist | Benchmark early (S6), before polishing; publish negative results; simplify the ranking if fusion does not help | S6, M10 |
| R2 | Grammar crates incompatible with tree-sitter 0.27, or binary too large | Medium | Medium | S1; pin compatible versions; feature-gate grammars | S1 |
| R3 | Cold-run time on L repositories too slow without a cache | Medium | Medium | ADR-0004 trigger; name pre-filtering; parse only candidate files for `symbols --name` | M10 |
| R4 | Name-based references create noisy graphs for common identifiers | High | Medium | IDF damping, "defined in more than K files" damping, minimum identifier length; measured | M7 |
| R5 | Windows junction and long-path edge cases cause escapes or crashes | Low–Medium | High (security) | S3; fixture repository W; single file-access owner | S3, M3 |
| R6 | Secret leakage through excerpts of files not on the deny-list | Medium | High | Redaction net; excerpts only for ranked items; documentation; `doctor` hints | M7 |
| R7 | Agents do not call ROST even when it is installed | Medium | High | Skill description wording tested; MCP in P2; measure in end-to-end evaluation | M11, P4 |
| R8 | MCP spec churn or rmcp API churn (rmcp went from 0.x to 3.x quickly [V: docs.rs version list]) | High | Low–Medium | Feature-gate; minimal tool surface; S5 compares a hand-written option | S5 |
| R9 | Git config in the repository affects subprocess behaviour | Low | Medium | Fixed flags and environment (ADR-0006); documented | M8 |
| R10 | Crate name `rost-cli` gets registered by someone else before the first publish | Low | Low | Publish v0.1 to crates.io as soon as M12 is ready; fall back to `rostkit` (ADR-0013) | M12 |
| R11 | Commit-message ground truth is biased towards lexical methods | High | Medium (misleading results) | Second query set with identifiers removed; held-out corpus; optional end-to-end evaluation | M10 |
| R12 | Windows Defender scanning dominates cold timings | High | Low (measurement noise) | Record Defender state; report both configurations | M10 |

## 6. Architecture review questions

Resolved in the architecture review on 2026-12-09:

| # | Question | Resolution |
|---|---|---|
| 1 | Crate name for crates.io | `rost-cli`; binary and library stay `rost` ([ADR-0013](DECISIONS/0013-project-and-crate-name.md)) |
| 2 | MVP language set | Rust, TS/TSX/JS/JSX, Vue SFC script blocks (through the TS/JS grammar), Python, as in FR-SY-6 |
| 3 | Fold `rost changes` into `rost inspect`? | No. `rost changes` stays a separate command |
| 4 | Default `--max-bytes` for `context` | 16 KiB (about 4–5k estimated tokens) |
| 5 | `--rank` switch in release builds | Yes, as a hidden flag (`--rank graph\|lexical\|fused`) for users' own evaluation ([ADR-0012](DECISIONS/0012-ranking-lexical-plus-graph.md)) |
| 6 | Keep Phase 1 spike code? | Yes, in `spikes/`, outside the shipped package and excluded from releases, for transparency |
| 7 | Windows code-signing | Deferred until after v0.1; until then, releases ship SHA-256 checksums and the README explains the SmartScreen warning |

Still open: ADRs 0001–0012 remain Proposed until the spikes that affect them have run (§1, Phase 1).
