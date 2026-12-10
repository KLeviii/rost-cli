# Phase 1 spikes

Throwaway code that answers the Phase 1 questions in [docs/ROADMAP.md](../docs/ROADMAP.md#phase-1--spikes-throwaway-code-kept-in-spikes-for-transparency-outside-the-shipped-package) with measurements. Nothing here is shipped, and none of it is production quality. Raw outputs are in [`results/`](results/).

Run date: 2026-12-09.

## Environment

| Item | Value |
|---|---|
| Machine | Laptop, Intel Core i5-1235U (2 performance + 8 efficiency cores, 12 threads), 23.7 GiB RAM, Windows 11 Home 10.0.26300 |
| Defender real-time protection | On (not excluded) |
| Toolchain | rustc 1.100.1, target `x86_64-pc-windows-msvc` (MSVC 14.52 Build Tools); host toolchain is `-gnu`, and the MSVC target was added for these spikes |
| Profile | `release`: `opt-level=3`, `lto="thin"`, `codegen-units=1`, `strip=true` |
| Corpora (pinned commits) | `BurntSushi/ripgrep` 3e85c6c1 (231 tracked files) · `vuejs/core` fc6940a2 (705) · `django/django` 06ab068c (7,105) · `rust-lang/rust` 6dd44153 (see S2) |

Timings come from one laptop on battery/AC as found, with Defender on. Treat them as orders of magnitude, not as benchmarks. The methodology in RESOURCE_BUDGET.md still applies to v0.1.

## S1 — Grammar compatibility, size, tag quality

Code: [`s1-grammars`](s1-grammars/src/main.rs). Results: `results/s1-*.txt`.

**Compatibility.** `tree-sitter` 0.27.2 accepts grammar ABI 13–15. The grammar crates depend on `tree-sitter-language`, not on the core crate, so they are version-decoupled.

| Grammar crate | ABI | Loads | `TAGS_QUERY` compiles | Query compile time |
|---|---|---|---|---|
| rust 0.24.2 | 15 | yes | yes | 7–10 ms |
| typescript 0.23.2 (ts, tsx) | 14 | yes | yes | 8–9 ms alone; **44–48 ms** combined with the JS query |
| javascript 0.25.0 | 15 | yes | yes | 13–19 ms |
| python 0.25.0 | 15 | yes | yes | 5–6 ms |
| java 0.23.5 | 14 | yes | yes | 3–4 ms |
| php 0.25.2 | 15 | yes | yes | 13–18 ms |

**Binary size** (stripped, Windows x64, same `main`):

| Features | Size |
|---|---|
| tree-sitter + tags runtime, no grammar | 0.20 MiB |
| + rust | 2.89 MiB |
| + typescript (ts + tsx) | 4.54 MiB |
| + javascript | 2.22 MiB |
| + python | 2.26 MiB |
| + java | 2.22 MiB |
| + php | 2.84 MiB |
| **MVP set** (rust, ts/tsx, js, py) | **6.43 MiB** |
| All six | 7.82 MiB |

**Tag quality.**

- The TypeScript grammar's `tags.scm` alone covers only TS-specific constructs. On `vuejs/core` it found 580 definitions in 488 files, with no classes and few functions.
- Combined with the JavaScript query plus one ROST-owned pattern (`const x = () => …`), it found **6,700** definitions in the same files.
- Conclusion: ROST must own and test its query files instead of using each crate's `TAGS_QUERY` as is.
- Rust: 3,619 definitions and 15,992 references in ripgrep. Python: 47,127 definitions in django.
- References in the stock queries are mostly calls. Type references exist only for TS.

**Vue SFC.**

- Extracting `<script>` and parsing it with the TS or JS grammar, with byte-offset mapping, gives correct line numbers in the `.vue` file.
- But `<script setup>` code is mostly top-level statements, so the stock queries find little in it: 3 of the 4 scripts produced definitions.
- Vue needs ROST-owned patterns (top-level `const`, `defineProps`, `defineEmits`). The `vuejs/core` repository has few `.vue` files, so an application corpus is needed to measure this properly.

**Throughput (single thread).**

| Work | Throughput |
|---|---|
| Parse only | 5.5–6.2 MiB/s |
| Parse plus tags | 3–4 MiB/s |

Files with syntax errors were rare (2 of 488 TS files) and still yielded tags.

## S2 — Walk and parse speed

Code: [`s2-walk`](s2-walk/src/main.rs). Results: `results/s2*.txt`. Peak working set is measured in-process (`GetProcessMemoryInfo`).

| Corpus | Files walked | Source files parsed (MiB) | Walk seq | Walk parallel (8) | Parse, 1 thread | Parse, 8 threads | Total, 8 threads (seq walk) | Peak working set |
|---|---|---|---|---|---|---|---|---|
| ripgrep | 226 | 105 (2.0) | 22 ms | 12 ms | 0.44–0.57 s | 0.12 s | 0.29–0.31 s | 29 MiB |
| vuejs/core | 676 | 529 (4.9) | 22 ms | 11 ms | 1.2 s | 0.31 s | 0.51–0.53 s | 28–33 MiB |
| django | 7,051 | 3,052 (20.6) | 0.58 s | 0.10 s | 4.3–4.6 s | 1.1–1.2 s | 1.85–2.14 s | 37–49 MiB |

- **Walking**: `WalkParallel` is about 6× faster than the sequential walker on django (95 ms vs 584 ms). Use it, then sort.
- **Parallel parsing**: `std::thread::scope` with an atomic work index performs the same as `rayon` (within run-to-run noise). **rayon is not needed.**
- **Startup**: compiling all five tag queries costs 130–180 ms per process, most of it from the combined TS/JS query. Queries must be compiled lazily, only for languages present in the files being parsed, and the ROST-owned queries should be trimmed. `symbols --file x.ts` currently pays about 45 ms for the query alone.
- **Memory**: far below budget (under 50 MiB on django against a 300 MiB budget).
- **Time**: the M-class `context` target (≤ 1.5 s cold) is reachable with a parallel walk and lazy queries (estimate: about 0.1 s walk + 1.1 s parse), but there is little headroom. Name pre-filtering (`symbols --name`) and the per-file cache (ADR-0004) are the levers.

L corpus: see the addendum at the end of this file.

## S3 — Windows filesystem behaviour

Code: [`s3-winfs`](s3-winfs/src/main.rs). Results: `results/s3.txt`. The fixture is built in a scratch directory.

| Case | Result |
|---|---|
| Junction to a directory outside the root | `symlink_metadata().file_type().is_symlink()` is **true** for junctions; the `ignore` walker (default `follow_links(false)`) lists it but **does not descend** |
| Directory symlink | Creating one needs Developer Mode or admin (error 1314), so it was not tested; junctions are the case that needs no privilege |
| `canonicalize` on junction or `..` traversal | Resolves to the real target; `canonical.starts_with(canonical_root)` correctly rejects both. `canonicalize` returns the `\\?\` verbatim form, so the root must be canonicalized the same way before comparing |
| Path > 260 characters (337) | std creates, walks and reads it without a manifest or registry change |
| NFC `café.rs` and NFD `café.rs` | Both exist as **distinct** files with different content; reading by the walked path returns the right one. Confirms FR-WS-8: never normalize paths |
| Reserved name `nul.rs` | Created through `\\?\`; walked and read normally through the plain path on Windows 11 |
| Walker path separators | `\`; output must convert to `/` |

`windows-sys` is **not** needed for containment. std plus `ignore` are sufficient.

## S4 — clap vs lexopt

Code: [`s4-clap`](s4-clap/src/main.rs), [`s4-lexopt`](s4-lexopt/src/main.rs). Both implement the full planned v0.1 CLI surface. Results: `results/s4.txt`.

| Variant | Stripped size | Clean build alone |
|---|---|---|
| No parser (baseline) | 0.13 MiB | 1.8 s |
| lexopt (hand-written help and validation, ~70 lines) | 0.18 MiB | 3.1 s |
| clap 4.6 derive (trimmed features) | 0.62 MiB | 18.6 s |
| Clean build of MVP grammars alone / grammars + clap in the same build | — | 46 s / 44 s |

clap adds about **0.45 MiB** (below the 1 MiB threshold in ADR-0011), and **no measurable clean-build time** when built next to the C grammars, which dominate. clap also gives "did you mean" suggestions and generated help for free. **Decision: clap.**

## S5 — MCP: rmcp vs minimal synchronous server

Code: [`s5-rmcp`](s5-rmcp/src/main.rs), [`s5-minimal`](s5-minimal/src/main.rs). Each exposes one `rost_context` tool. Results: `results/s5.txt`.

| Variant | Stripped size | Crates (normal deps, incl. self) | Clean build | Scripted session (init, list, 2 calls) |
|---|---|---|---|---|
| rmcp 3.13 (`server`, `macros`, `transport-io`) + tokio current-thread | 2.65 MiB | 84 | 96 s | correct; unknown tool → JSON-RPC error |
| Hand-written sync JSON-RPC (serde_json) | 0.24 MiB | 14 | 15 s | responses well-formed, but it echoes the client's `protocolVersion` instead of negotiating, and it answers requests sent before `initialize` (both would need work) |

- Both produced well-formed responses to `initialize`, `tools/list` and `tools/call`. Only rmcp enforces the lifecycle and negotiates versions.
- A request sent **without** `initialize` is rejected by rmcp: it wants request `_meta` with `io.modelcontextprotocol/protocolVersion` and `clientCapabilities`. This shows that rmcp already implements newer MCP spec revisions (per-request metadata). That is exactly the spec-tracking work a hand-written server would have to repeat.
- **Not tested**: a live Claude Code session. That would have required adding a server to Claude Code's configuration, which this phase does not do.
- **Recommendation**: use rmcp behind the `mcp` feature. Its cost (about 2.4 MiB and a longer clean build, paid only in builds with the feature) buys spec conformance that keeps changing. The hand-written server remains the fallback if rmcp's churn or size becomes a problem. Final decision at P2, after an end-to-end test with Claude Code and one other MCP client.

## S6 — Commit-derived benchmark (prototype)

Code: [`s6-bench`](s6-bench/src/main.rs). Results: `results/s6.txt`.

Method:

- **Cases**: the last 300 non-merge commits that change 1–10 source files, all of which still exist at HEAD.
- **Query**: the commit subject, with ticket prefixes and conventional-commit scopes removed.
- **Relevant set**: the changed source files.
- **ROST prototype**: lexical only. IDF-weighted, saturated term matches over split definition names and path segments, with an output-size model (path plus matching names per file) capped at 16 KiB.
- **Baseline**: grep-and-read. Rank files by query-term occurrences, read the top 5 whole files.

| Corpus | Query set | ROST lexical recall @16 KiB | ROST MRR | ROST avg bytes | Grep+read top-5 recall | Grep MRR | Grep avg bytes |
|---|---|---|---|---|---|---|---|
| django | subject | 0.756 | 0.625 | 15,150 | 0.237 | 0.271 | 718,952 |
| django | identifiers removed | 0.477 | 0.350 | 12,242 | 0.202 | 0.212 | 578,364 |
| vuejs/core | subject | 0.667 | 0.524 | 9,523 | 0.347 | 0.426 | 410,359 |
| vuejs/core | identifiers removed | 0.597 | 0.452 | 8,417 | 0.342 | 0.427 | 393,614 |
| ripgrep | subject | 0.712 | 0.450 | 5,002 | 0.456 | 0.359 | 458,330 |
| ripgrep | identifiers removed | 0.631 | 0.371 | 4,181 | 0.367 | 0.307 | 439,816 |

**The method is workable and fast.** Each run takes seconds. **The numbers must not be quoted as ROST's quality**, because of known biases:

1. **Future leakage.** The index is the HEAD tree, not each commit's parent. Definitions introduced by a commit are visible when its subject is evaluated. This favours the lexical prototype. M10 must check out each parent (or use `git show <parent>:<path>`).
2. **Weak baseline.** Real agents use `Grep -n` and read ranges, not top-5 whole files, so the byte gap here (about 40–60×) greatly overstates what ROST saves in practice. The baseline needs a range-reading variant.
3. **Subjects name identifiers.** Removing identifier-like words drops django recall from 0.76 to 0.48. Lexical matching depends on the agent supplying good terms, as ADR-0002 expects.
4. **Approximate output-size model.** The prototype has no real JSON output, excerpts or graph signal.

## Decisions taken from the spikes

See the updated ADRs: 0005 (accepted, with own query files), 0007 (rmcp recommended, final at P2), 0009 (accepted), 0011 (accepted: clap). Also ARCHITECTURE §10 (parallel walk, `std::thread::scope`, lazy query compile) and RESOURCE_BUDGET §4.3 (rayon and `windows-sys` rejected for MVP).

## Addendum — S2 on the L corpus (rust-lang/rust 6dd44153)

65,296 tracked files; 40,406 source files parsed (125.9 MiB) with the MVP grammars. Results: `results/s2-L.txt` and the session log.

| Run | Walk | Parse (8 threads) | Total | Peak working set |
|---|---|---|---|---|
| First run after clone (cold OS cache, Defender on, and a concurrent `du` over the same tree from the clone job; cause not isolated) | 1.0 s seq | **47.6 s** | **48.7 s** | 132 MiB |
| Second run (warm OS cache) | 1.3 s seq | 7.9 s | 9.3 s | 122 MiB |
| Warm, 12 threads | 1.3 s seq | 6.6 s | 8.1 s | 152 MiB |
| Parallel walk only | 0.17–0.19 s | — | — | 11–12 MiB |

- **Warm**: an L-class repository fits the provisional 10 s target only barely. That is far too slow for an interactive agent call that re-parses every time.
- **First run**: 5× slower again. Likely first-read I/O and Defender scanning, but a concurrent `du` over the tree overlapped this run, so the cause is not isolated. The conclusion below rests on the warm number alone.
- **Conclusion**: on L repositories, the per-file cache from ADR-0004 is required, not optional. `context` also needs a way to avoid parsing every file, such as lexical pre-filtering of candidate files by path and name terms before parsing. The trigger in ADR-0004 is effectively met for the L class. It still has to be confirmed for the M class with the real implementation.
- Memory stays modest (under 160 MiB) even here.
