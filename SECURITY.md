# Security Policy

## Reporting a vulnerability

Please **do not** open a public issue for security problems.

Report vulnerabilities privately through GitHub's **private vulnerability reporting** for this repository: the "Security" tab → "Report a vulnerability". Maintainers will enable it when the public repository is created.

Please include affected versions, a description, reproduction steps or a proof of concept, and the impact you expect. We aim to acknowledge reports within 7 days and to agree on a disclosure timeline with you.

## Supported versions

ROST has not been released yet. Once releases exist, only the latest minor version receives security fixes until v1.0.

## Security model (summary)

ROST is designed to run on untrusted repositories on behalf of AI agents. Its intended guarantees are:

- **No network access.** The binary contains no networking code and sends no telemetry.
- **Workspace containment.** Path arguments that resolve outside the workspace root are refused. Symbolic links, junctions and other reparse points are not followed.
- **Sensitive files are never opened.** Environment files, private keys, credential stores and similar files are excluded by name and pattern (see `docs/PRODUCT_REQUIREMENTS.md`, FR-SEC-3).
- **Read-only.** ROST never writes to, modifies or deletes files in the workspace.
- **Read-only Git.** Git is invoked only with a fixed set of read-only commands (`status`, `diff`, `log`) and with hardening flags (`--no-optional-locks`, `core.fsmonitor=false`, `core.pager=cat`, `diff.external=` and `--no-ext-diff --no-textconv` for diffs, no terminal prompts, a 10 s timeout and an output cap). Variables that would point Git at another repository or configuration (`GIT_DIR`, `GIT_WORK_TREE`, `GIT_CONFIG_PARAMETERS` and similar) are removed. Git's error text, which can contain absolute paths, is not copied into output, except for an invalid `--since` revision.

Known limitations:

- **Secret redaction in source excerpts is a safety net, not a guarantee.** Secrets embedded in ordinary source files that do not match known patterns can appear in output.
- **Repository-local Git configuration** may still influence some Git behaviour. ROST neutralises the known risky options, but it relies on the installed `git` executable. Commit subjects and changed paths from `rost changes --last` are repository data and are printed as they are (paths on the sensitive-file deny-list are left out).
- **Name-based analysis.** Results are heuristic and must not be used as a security boundary.

Reports that show a way around any of the guarantees above are in scope.
