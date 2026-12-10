# ADR-0011: CLI argument parser

- Status: Accepted (2026-12-09, after spike S4)
- Date: 2026-12-09
- Deciders: ROST maintainers

## Context
The CLI has about 5 subcommands and 15 options. Help text quality matters for humans; agents mostly use the Skill text. Binary size and compile time are budgeted.

## Options considered
1. **`clap` 4 (derive).** Rich help, suggestions, shell completions, widely known. The largest compile and binary cost of the candidates *(size to be measured)*.
2. **`lexopt`.** Minimal and correct; help text and validation written by hand.
3. **`argh`** (BSD-3-Clause). Small, derive-based, but its conventions are less common (no short-flag bundling).
4. **Hand-written parser using `std::env::args_os`.** Zero dependencies, but more code and more bugs.

## Decision
We will provisionally use `clap` (derive, default features trimmed to `std`, `help`, `usage`, `error-context`, `derive`). Spike S4 measures the binary size and clean build time difference against `lexopt`. If clap adds more than 1 MiB stripped or more than 20% of clean build time, we switch to `lexopt`.

## Consequences
- Positive: good UX quickly; contributors know clap.
- Negative: compile time; some binary size.
- Follow-up: spike S4.

## Reversibility
Cheap: the parser sits only in `src/cli/`.

## Spike S4 evidence (2026-12-09)
Both parsers implemented the full v0.1 CLI surface. clap 4.6 derive (trimmed features) produced a 0.62 MiB stripped binary vs 0.18 MiB for lexopt (+0.45 MiB, below the 1 MiB threshold). A clean release build of the MVP grammars took 46 s alone and 44 s with clap in the same build, so clap adds no measurable clean-build time next to the C grammars. **We use clap.** Details: [spikes/README.md](../../spikes/README.md#s4--clap-vs-lexopt).
