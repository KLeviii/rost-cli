---
name: rost
description: Repository facts for this project via the local `rost` CLI. Use before reading or searching files to find the code relevant to a task, outline a file, find where a function or type is defined and used, or summarise the current git changes and what they affect.
---

`rost` answers with compact JSON (field `schema` names the document type). Run it from the project root. It never prints secrets, never reads files outside the project and never changes anything.

## Which command

- **Start of a task, unfamiliar project:** `rost inspect` (languages, manifests, frameworks, entry points, test layout).
- **Find code for a task:** `rost context --query "<identifiers and keywords>"`
  - rost matches terms lexically and does not interpret sentences. Put in concrete identifiers (`saveWorkOrder`), file-name words and domain terms, including synonyms you expect in the code.
  - Add `--symbol <Name>` for names you already know and `--path "src/billing/**"` to stay in an area.
  - Working on uncommitted changes: add `--changed` (changed files and their neighbours rank higher).
  - Each item has `reasons` (`[signal, value, weight]`), `lines` and usually an `excerpt`. Read only the returned line ranges you still need.
- **Outline a file instead of reading it:** `rost symbols --file <path>`
- **Definitions and uses of a name:** `rost symbols --name <Identifier>` (add `--include-source` for the lines). References are matched by name, not by type.
- **What changed and what it touches:** `rost changes` (changed definitions, linked tests, dependents); `rost changes --staged` before a commit; `rost changes --last 5` for recent history.

## Reading the output

- `truncated: true` or `omitted > 0`: there was more. Narrow the query, add `--path`, or lower `--max-results`. Do not raise `--max-bytes` above 28000.
- `unparsed` lists files that contain a name but could not be parsed (for example Go): search those as text.
- `--format text` gives one line per item when you only need an overview.
- Exit code 2 is a usage error, 3 means git is unavailable (`rost changes` only), 4 means the output did not fit `--strict-limits`. Errors are JSON with `code` and `message`.
