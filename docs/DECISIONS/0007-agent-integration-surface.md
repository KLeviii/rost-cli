# ADR-0007: CLI + Skill as the first agent integration; MCP server second, feature-gated

- Status: Proposed
- Date: 2026-12-09
- Deciders: ROST maintainers

## Context
Claude Code can use ROST through its Bash tool (guided by a Skill whose body loads only when relevant) or through an MCP server. A stdio MCP server lives for the whole client session, which is in tension with the "start, execute, terminate" principle. The official Rust SDK `rmcp` (Apache-2.0) runs its stdio transport on tokio, which conflicts with "no unnecessary async architecture". Claude Code defers MCP tool definitions by default and loads them through tool search, which reduces, but does not remove, their context cost.

## Options considered
1. **CLI + Skill first, MCP later.** No async, no long-lived process, minimal context cost; depends on the agent reaching for a shell command.
2. **MCP first, using `rmcp`.** Typed tools and no shell quoting, but it brings tokio, a session-long process, and SDK upgrade work tied to MCP spec revisions.
3. **MCP first, minimal hand-written JSON-RPC over stdio (synchronous, serde_json).** No tokio and a small binary, but we must track MCP spec revisions ourselves.
4. **CLI only.** Simplest, but excludes agents without a shell.

## Decision
We will ship the CLI and a Claude Code Skill in v0.1. In P2 we will add `rost mcp` behind the Cargo feature `mcp`. The choice between `rmcp` (option 2's library) and a minimal synchronous implementation (option 3) will be made in spike S5, by measured binary size, build time and spec coverage. If `rmcp` is chosen, tokio stays confined to `src/mcp/` with a current-thread runtime. The server does no work between requests and exits when stdin closes. It exposes at most four tools.

## Consequences
- Positive: value is proven with the cheapest integration; the core stays synchronous.
- Negative: in v0.1, agents without a shell cannot use ROST. In P2, the MCP server is a process that lives for the session, an accepted exception to "one call, one process".
- Follow-up: spike S5; test the MCP server with at least two clients.

## Reversibility
Cheap for the order of delivery; costly once MCP tool names are published (they become a public interface).

## Spike S5 evidence (2026-12-09)
| | rmcp 3.13 + tokio (current-thread) | Hand-written sync JSON-RPC |
|---|---|---|
| Stripped size | 2.65 MiB | 0.24 MiB |
| Crates (normal deps) | 84 | 14 |
| Clean build | 96 s | 15 s |
| Scripted session (initialize, tools/list, tools/call, unknown tool) | correct | correct |

rmcp rejects requests sent without `initialize` unless they carry request `_meta` with `io.modelcontextprotocol/protocolVersion` and `clientCapabilities`. This shows it already tracks newer MCP spec revisions, which a hand-written server would have to follow itself. **Recommendation:** rmcp behind the `mcp` feature, with tokio confined to `src/mcp/`. This ADR stays Proposed until a P2 end-to-end test with Claude Code and one other MCP client. Details: [spikes/README.md](../../spikes/README.md#s5--mcp-rmcp-vs-minimal-synchronous-server).
