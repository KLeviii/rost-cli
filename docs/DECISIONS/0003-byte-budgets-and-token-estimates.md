# ADR-0003: Hard byte limits, with token counts reported only as disclosed estimates

- Status: Proposed
- Date: 2026-12-09
- Deciders: ROST maintainers

## Context
Agents think in tokens, but no Claude-compatible tokenizer is available for local, offline use. Anthropic offers a token-counting API endpoint, which needs the network and describes its result as an estimate. Newer Claude models use a different tokenizer from older ones. OpenAI tokenizers (`tiktoken-rs`, `bpe-openai`) are available in Rust, but they count a different vocabulary, and each crate is about 3.5 MiB compressed.

## Options considered
1. **Byte limits plus an estimate `ceil(bytes / R)`, with R calibrated offline and the method stated in every output.** Deterministic and honest; the estimate may be off by tens of percent.
2. **Embed an OpenAI tokenizer as a proxy.** Looks precise, but counts the wrong vocabulary, and adds size.
3. **Call the Anthropic counting API.** Accurate per model, but violates no-network.
4. **Budget in tokens with no disclosure.** Misleading.

## Decision
We will enforce `--max-bytes` as the hard limit and report `est_tokens` together with `token_method`. `--budget N` (tokens) is accepted only as a convenience that converts to bytes, and the output reports the conversion. R starts at 3.5 bytes per token *(assumption)* and is calibrated offline by maintainers against the counting endpoint, recording model and date.

## Consequences
- Positive: resource control is exact; no false precision; no network in the product.
- Negative: users who think in tokens must accept an estimate. R can go stale when tokenizers change.
- Follow-up: calibration script in `benches/`; recalibrate on each minor release.

## Reversibility
Cheap. If an official offline Claude tokenizer is published with a compatible license, add it as an optional exact counter.
