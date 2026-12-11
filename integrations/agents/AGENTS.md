<!-- Snippet for AGENTS.md, CLAUDE.md or a similar instruction file. Copy what you need. -->

## Repository facts: `rost`

This project has the `rost` CLI. Prefer it over broad file reads and repeated searches:

- `rost context --query "<identifiers and keywords>" [--symbol Name] [--path "dir/**"] [--changed]`: ranked files and definitions for a task, with reasons and line ranges. The query is matched lexically: use identifiers and domain words, not sentences.
- `rost symbols --file <path>`: outline of a file with line ranges.
- `rost symbols --name <Identifier>`: definitions, then references (by name).
- `rost changes`: changed files, changed definitions, linked tests and dependents; `--staged`, `--last N`.
- `rost inspect`: languages, manifests, frameworks, entry points, test layout.

Output is JSON within a byte budget. If `truncated` is true, narrow the request instead of raising `--max-bytes`.
