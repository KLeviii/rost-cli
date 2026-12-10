# ADR-0001: Single Cargo package with library and binary targets

- Status: Proposed
- Date: 2026-12-09
- Deciders: ROST maintainers

## Context
ROST needs a shared core used by a CLI and, later, an MCP adapter, with no duplicated business logic. The team is small, and build time and contributor onboarding matter. Cargo workspaces with several crates give hard boundaries, but they add manifests, version coordination and publishing overhead.

## Options considered
1. **One package, `src/lib.rs` + `src/main.rs`, modules as boundaries, Cargo feature `mcp` for the adapter.** Simple and fast to build. Boundaries are enforced by convention plus a test that checks `use crate::` directions.
2. **Workspace: `rost-core`, `rost-cli`, `rost-mcp`.** Compiler-enforced boundaries; the core can be published separately. More files, more release work, and a separate crate per adapter before any adapter exists.
3. **Binary only, no library target.** Simplest, but integration tests and the future MCP adapter cannot call the core as a library.

## Decision
We will use one package with a library target and a `rost` binary target. Adapters live in `src/cli/` and `src/mcp/` (feature-gated). The core is reached only through `app::*`.

## Consequences
- Positive: one `Cargo.toml`, one version, simple CI; integration tests use the library API.
- Negative: module boundaries are not compiler-enforced, so a test must guard them. The MCP feature's dependencies (tokio) share the lockfile with the core.
- Follow-up: add a module-direction test in the first implementation slice.

## Reversibility
Cheap. Splitting modules into crates later is mechanical. Revisit when we publish the core for third parties, or when the `mcp` feature adds more than 30% to clean build time.
