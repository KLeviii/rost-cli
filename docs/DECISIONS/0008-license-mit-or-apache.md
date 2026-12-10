# ADR-0008: Dual license, MIT OR Apache-2.0

- Status: Proposed
- Date: 2026-12-09
- Deciders: ROST maintainers

## Context
ROST is open source from day one. Its dependencies are mostly MIT, Apache-2.0, Unlicense OR MIT, or CC0-licensed. Contributors and downstream packagers in the Rust ecosystem expect the dual license. We want maximum reuse, including in companies, and Apache-2.0's explicit patent grant.

## Options considered
1. **MIT OR Apache-2.0.** The Rust ecosystem convention: compatible with GPLv2 projects (through MIT) and offers a patent grant (through Apache-2.0).
2. **MIT only.** Simplest, but no explicit patent grant.
3. **Apache-2.0 only.** Patent grant, but incompatible with GPLv2-only projects.
4. **GPL-3.0.** Keeps derivatives open, but limits adoption and conflicts with the goal of being a ubiquitous utility.

## Decision
We will license ROST as `MIT OR Apache-2.0`, with `LICENSE-MIT` and `LICENSE-APACHE` files, and contributions accepted under the same terms (inbound = outbound, stated in CONTRIBUTING.md; no CLA). Dependencies must use licenses on the `cargo-deny` allow-list. GPL-licensed code (for example Serena's application code or Universal Ctags) is never copied or linked.

## Consequences
- Positive: maximum compatibility; familiar to Rust contributors.
- Negative: must keep the dependency license policy enforced in CI; Tree-sitter query files adapted from grammar repositories need attribution notices.
- Follow-up: `deny.toml` with the allow-list (MIT, Apache-2.0, Apache-2.0 WITH LLVM-exception, BSD-2/3-Clause, ISC, Unicode-3.0, Unlicense, CC0-1.0, Zlib, BSL-1.0 after review); `THIRD_PARTY_NOTICES.md` generated at release.

## Reversibility
One-way in practice: relicensing needs every contributor's consent.
