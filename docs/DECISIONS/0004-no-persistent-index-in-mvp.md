# ADR-0004: No persistent index in the MVP; on-demand scanning, with a cache added only after measurement

- Status: Proposed
- Date: 2026-12-09
- Deciders: ROST maintainers

## Context
Indexing tools often keep a database (Aider caches tags in a SQLite-backed cache inside the repository). A persistent index speeds up warm runs, but it costs disk space, invalidation logic, corruption handling, multi-process locking and code size. ROST runs one process per call, with no watcher. Whether an index pays off depends on repository size and on how fast parsing is, which we have not measured.

## Options considered
1. **On-demand scan per call.** Walk with ignore rules, parse in parallel, discard. Simplest and always correct. Cost grows with repository size.
2. **Lightweight per-file cache.** Key: path + size + mtime (+ optional BLAKE3). Value: serialized symbols, stored in the per-user cache directory. Moderate complexity; a large warm-run speed-up on big repositories *(expected, not measured)*.
3. **SQLite (`rusqlite`, bundled).** Queries and transactions; adds a C build, roughly 1–2 MiB of binary *(estimate)*, and schema migrations.
4. **Embedded key-value store (`redb`).** Pure Rust and transactional; still more than a cache needs.

## Decision
We will ship v0.1 with option 1. We will build option 2 when benchmark round B0 shows that `rost context` on the M corpus exceeds its time target, **and** a prototype cuts warm wall time by at least 50%. Options 3 and 4 are reconsidered only if cross-process concurrent writes or cache queries become a measured problem.

## Consequences
- Positive: no invalidation bugs, nothing written to disk, a smaller binary, faster delivery.
- Negative: large repositories pay the full parse cost on every call. The L corpus may miss its targets in v0.1.
- Follow-up: keep `FileSymbols` serializable so a cache can be added without redesign; reserve `--no-cache`.

## Reversibility
Cheap. A cache can be added behind the same interfaces. Revisit on the trigger above.

## Spike S2 evidence (2026-12-09)
On the laptop reference machine, walking and tagging django (7,051 files, 20.6 MiB of source) takes about 1.85–2.1 s with 8 threads and a sequential walk, with a peak working set under 50 MiB. With the parallel walk (about 0.1 s instead of 0.58 s) and lazy query compilation, the M-class target (≤ 1.5 s) looks reachable but tight. Decision unchanged; the trigger stays as written. Details: [spikes/README.md](../../spikes/README.md#s2--walk-and-parse-speed).

On the L corpus (rust-lang/rust, 40,406 source files, 125.9 MiB), a full parse took 47.6 s on the first run (cold OS cache and Defender on, overlapping a concurrent `du` over the tree, so the cause is not isolated) and 7.9 s warm, with 8 threads. The warm number alone justifies the conclusion. **Consequence:** the cache is effectively required for L-class repositories. v0.1 still ships without it if the M class meets its target. Lexical pre-filtering of candidate files before parsing is added to the MVP design, because it reduces work on every repository size without any persistence.
