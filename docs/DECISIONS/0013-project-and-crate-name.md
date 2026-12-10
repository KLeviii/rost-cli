# ADR-0013: Project, binary and crate name

- Status: Proposed (crate name chosen in architecture review, 2026-12-09)
- Date: 2026-12-09
- Deciders: ROST maintainers

## Context
The product is called ROST, and the intended binary name is `rost`. On crates.io, the name `rost` is already taken by an unrelated MIT-licensed sorting library (v0.2.1, last updated 2022-02-03) [verified 2026-12-09]. A GitHub repository `rost-lang/rost` also exists (a localisation of Rust) [verified]. Package managers (winget, Scoop) have not been checked yet.

## Options considered
1. **Keep the binary `rost`; publish the crate under another name** (for example `rost-cli` or `rostkit`), with `[[bin]] name = "rost"`. `cargo install rost-cli` installs `rost`. Common practice; slight naming friction.
2. **Ask the owner of the `rost` crate to transfer the name.** Possible under crates.io policy if the owner agrees; uncertain and slow.
3. **Rename the project.** Avoids all collisions; loses the chosen name.

## Decision
We will keep the product name ROST and the binary name `rost`, and publish the crate as **`rost-cli`** (`[package] name = "rost-cli"`, `[[bin]] name = "rost"`). `rost-cli` was unregistered on crates.io on 2026-12-09 [verified]; it is not reserved until the first publish. The library target is named `rost` (`[lib] name = "rost"`), so code uses `rost::…`. We will not pursue a transfer of the `rost` crate name. winget and Scoop package IDs are checked in roadmap task M12.

## Consequences
- Positive: no blocking; the command users type remains `rost`; `cargo install rost-cli` follows a familiar pattern.
- Negative: two names to explain in documentation; search results for "rost" are noisy.

## Reversibility
Cheap until the first crates.io publish; crate names cannot be deleted after that.
