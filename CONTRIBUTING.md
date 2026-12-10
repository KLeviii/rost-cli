# Contributing to ROST

Thank you for your interest. ROST is in its **design phase**: the most useful contributions right now are reviews of the documents in [`docs/`](docs/), especially the review decisions and remaining open items in [ROADMAP.md §6](docs/ROADMAP.md#6-architecture-review-questions).

## Ground rules

- Be respectful; see [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md).
- Discuss significant changes in an issue first. Architectural changes need an ADR in [`docs/DECISIONS/`](docs/DECISIONS/). Accepted ADRs are not edited; a new ADR supersedes them.
- Keep ROST small. A new dependency or feature must name the requirement it serves and its measured cost (binary size, build time, runtime). See [RESOURCE_BUDGET.md](docs/RESOURCE_BUDGET.md).
- Do not describe heuristics as "understanding". ROST is deterministic software ([ADR-0002](docs/DECISIONS/0002-deterministic-core-no-ai.md)).
- Do not copy code from projects with incompatible licenses (for example GPL-licensed code). When you adapt permissively licensed material, such as Tree-sitter query files, keep the attribution and add it to the third-party notices.

## Development

The toolchain is pinned in `rust-toolchain.toml` (currently 1.100.1); rustup installs it on first use. The minimum supported Rust version is 1.90 (`rust-version` in `Cargo.toml`) and is checked in CI.

Windows 11 with the **MSVC** toolchain (`x86_64-pc-windows-msvc`) is the primary platform. If your rustup host is `-gnu`, build with `--target x86_64-pc-windows-msvc`. Tree-sitter grammars (from M5 onwards) need a C compiler: Visual Studio Build Tools on Windows.

Checks, all run in CI ([`.github/workflows/ci.yml`](.github/workflows/ci.yml)) on Windows, Linux and macOS:

```text
cargo fmt --all --check
cargo clippy --locked --all-targets --all-features   # with RUSTFLAGS="-D warnings"
cargo test --locked --all-features
cargo +1.90 check --locked --all-targets --all-features
cargo deny check                                     # policy in deny.toml
```

Golden outputs live in `tests/golden/` and are validated against `schemas/`. After an intended output change, regenerate them with `ROST_BLESS=1 cargo test --test golden` and review the diff. Module dependency rules are enforced by `tests/architecture.rs`.

The crate is published as `rost-cli`; the library and the binary are both named `rost` ([ADR-0013](docs/DECISIONS/0013-project-and-crate-name.md)). The `spikes/` directory is a separate, unpublished Cargo workspace.

Changes to output must update the golden files and, if the change is breaking, the schema version ([ADR-0010](docs/DECISIONS/0010-versioned-deterministic-json-output.md)).

## Licensing of contributions

ROST is dual-licensed under MIT OR Apache-2.0. Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in ROST by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions. No CLA is required.
