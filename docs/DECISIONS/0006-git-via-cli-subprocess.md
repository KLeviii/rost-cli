# ADR-0006: Read Git state through the `git` executable

- Status: Proposed
- Date: 2026-12-09
- Deciders: ROST maintainers

## Context
`rost changes` and the Git signal in `context` need status, diff statistics, hunk ranges and recent commits. Git must be the authoritative source, and ROST must not reimplement it. Target users run coding agents that already depend on Git being installed.

## Options considered
1. **Subprocess `git`** with porcelain v2 and `-z` output, fixed argument lists and timeouts. Exact Git semantics (including the user's config, sparse checkouts and worktrees); no build cost. Process spawn costs a few to tens of milliseconds on Windows *(estimate)*. Repository-local config can influence behaviour (fsmonitor, pager, external diff drivers, textconv), so ROST must neutralise it.
2. **`git2` (libgit2 bindings).** In-process, but a C dependency (build complexity on Windows), and its semantics differ from Git in edge cases.
3. **`gix` (gitoxide).** Pure Rust and fast, but high compile cost, a large API, MSRV 1.95, and status and diff coverage still has to be verified against our needs.

## Decision
We will call `git` as a subprocess, with `GIT_TERMINAL_PROMPT=0`, `--no-optional-locks`, `-c core.fsmonitor=false -c core.pager=cat`, `--no-ext-diff --no-textconv` on every diff (so repository-configured diff drivers and textconv commands never run), a 10-second default timeout and output caps. Only read-only commands are allowed, and the allowed list is fixed in `src/git/`.

## Consequences
- Positive: correct and familiar semantics; no extra dependencies; small binary.
- Negative: requires Git on `PATH`; several spawns per `changes` call; must parse text output defensively.
- Follow-up: measure spawn overhead in B0; integration tests against real repositories with fixtures; document the residual risk from repository-local config in SECURITY.md.

## Reversibility
Cheap. All calls go through `src/git/`. Revisit if Git calls exceed 30% of `changes` wall time on the M corpus; `gix` is the first alternative to evaluate.
