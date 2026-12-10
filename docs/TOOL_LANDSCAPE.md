# ROST — Tool Landscape and Competitive Analysis

Status: draft for review · Research date: 2026-12-09

## Evidence labels

- **[V]** Verified on 2026-12-09 from an official repository, crates.io API, GitHub API or official documentation (source given).
- **[P]** Project's own claim, read from its documentation, not independently reproduced.
- **[E]** Estimate or assessment by the ROST authors.
- **[A]** Assumption that still needs checking.

GitHub star counts are a snapshot and are given only as a rough maturity signal. Where GitHub's license detection returned `NOASSERTION` or only one license, the crate manifest or license file was used instead.

Performance claims below are **not** benchmarked by ROST yet. The benchmark plan in [RESOURCE_BUDGET.md](RESOURCE_BUDGET.md) includes the tools that matter for comparison.

---

## 1. Summary matrix

Classification: **A Replace** (ROST could do it more conveniently or efficiently for agents) · **B Integrate** (consume or expose it) · **C Complement** (works alongside it) · **D Out of scope**.

| Tool | Main purpose | License | Lang | Class | ROST decision in one line |
|---|---|---|---|---|---|
| Repomix | Pack a repository into one AI-friendly file | MIT [V] | TypeScript | **C** | Packing is the opposite of selective retrieval. Point users to Repomix when they need a full pack. |
| Gitingest | Text digest of a Git repository or URL | MIT [V] | Python | **D/C** | Remote-URL digests are out of scope. Local packing is Repomix's domain. |
| code2prompt | Codebase to single prompt with templates | MIT [V] | Rust | **C** | Same category as Repomix. |
| yek | Serialize a repository into chunks, ordered by importance | MIT [V] | Rust | **C** | Same category. Its importance ordering is a coarse relative of ROST's ranking. |
| Aider repo map | Ranked symbol map inside Aider | Apache-2.0 [V] | Python | **A** (as a standalone capability) | Re-derive the published technique (tags plus personalized PageRank) in Rust, with explanations and byte budgets. Do not copy code. |
| ripmap, repo-mapper (Rust ports of the repo map idea) | Repo map generators | MIT / Apache-2.0 [V] | Rust | **C** (watch) | Very early (both under 300 downloads [V]). Study them; do not depend on them. |
| ripgrep | Regex search that honours ignore files | Unlicense OR MIT [V] | Rust | **B** | Reuse its `ignore` crate. Do not duplicate text search: Claude Code's Grep already uses ripgrep. |
| fd | Fast file finder | MIT OR Apache-2.0 [V] | Rust | **B** (library level) | Same walker family (`ignore`). No `find` command in ROST. |
| ast-grep | Structural search, lint, rewrite with patterns | MIT [V] | Rust | **C** | Complementary: precise pattern queries. ROST may suggest `sg` patterns but does not embed ast-grep. |
| tokei | Lines-of-code counter | MIT OR Apache-2.0 [V] | Rust | **D** | SLOC is low-value for agents. ROST reports file counts and bytes per language only. |
| scc | Code counter with complexity and COCOMO | MIT [V] | Go | **D** | Same as tokei. |
| Tree-sitter | Incremental parsing library and grammars | MIT [V] | C/Rust | **B** | Core parsing dependency for symbols and references. |
| Universal Ctags | Tag generator for many languages | GPL-2.0 [V] | C | **D** | GPL and an external binary. Tree-sitter tag queries cover the MVP languages. |
| Serena | MCP toolkit giving agents LSP-backed symbol tools | GPL-3.0-or-later application, MIT SolidLSP component [V] | Python | **C** | Precise, type-resolved navigation. ROST stays the light, zero-setup, ranking-oriented layer. Users who need exact references can run both. |
| Language servers (rust-analyzer, tsserver, Pyright, …) | Precise semantic analysis per language | various | various | **C** | Too heavy to start per call. Not used by ROST in the MVP. |
| Claude Context (zilliztech) | Code-search MCP using embeddings and a vector DB | MIT [V] | TypeScript | **C** (different philosophy) | Requires an embedding provider and a vector store. ROST is the deterministic local alternative. |
| ck (ck-search) | Local semantic and hybrid BM25 grep | MIT OR Apache-2.0 crate [V] | Rust | **C** | Closest Rust peer for lexical ranking. Its focus is search by embedding [V, crate description]. |
| Zoekt | Trigram-indexed code search server | Apache-2.0 [V] | Go | **D** | Server-based index. Too heavy for a per-call CLI. |
| Stack graphs (GitHub) | Name resolution via graph rules | Apache-2.0 [V], **archived** [V] | Rust | **D** | Archived. Do not depend on it. |
| Claude Code built-ins (Grep, Glob, Read) | The agent's own exploration tools | proprietary | — | **Baseline** | The workflow ROST must beat in bytes and round trips. |
| MCP Rust SDK (`rmcp`) | Official Rust MCP implementation | Apache-2.0 crate; repository is moving from MIT to Apache-2.0 [V] | Rust | **B** | Candidate for the P2 MCP adapter ([ADR-0007](DECISIONS/0007-agent-integration-surface.md)). |

### 1.1 Platform and resource profile

"Windows binary" means the latest GitHub release contains a Windows asset, checked through the GitHub releases API on 2026-12-09. Resource notes are qualitative [E] unless marked otherwise; ROST's own benchmark measures the tools that matter for comparison ([RESOURCE_BUDGET.md §6.3](RESOURCE_BUDGET.md#63-baselines)).

| Tool | Platform / Windows | Runtime needed | Process model | Resource profile |
|---|---|---|---|---|
| Repomix | Cross-platform via Node.js [V] | Node.js | Per call, or MCP session server | Node start-up plus reading every included file; output size grows with the repository [E] |
| Gitingest | Cross-platform via Python; also a hosted web service [V] | Python | Per call | Reads every included file [E] |
| code2prompt, yek | Rust binaries; installable with `cargo install` [V: crates.io] | none | Per call | Native; full read of included files [E] |
| Aider repo map | Wherever Aider runs (Python) [V] | Python + NetworkX | Inside an Aider session | Tag cache on disk inside the repository; graph built in memory [V: `repomap.py`] |
| ripgrep | Windows binary: yes (16.0.0, MSVC) [V] | none | Per call | Native, parallel, memory-light; the speed reference for walking [P] |
| fd | Windows binary: yes (v10.5.2, MSVC and GNU) [V] | none | Per call | Native, parallel walk [P] |
| ast-grep | Windows binary: yes (0.51.3, MSVC) [V] | none (also available on npm and PyPI) | Per call or LSP | Native; parses only matching languages [E] |
| tokei | No Windows asset in the latest release (v15.0.0); installable with `cargo install` [V] | none | Per call | Native, parallel [P] |
| scc | Windows binary: yes (v4.1.0) [V] | none | Per call | Native Go binary, parallel [P] |
| Tree-sitter | Library; builds on Windows with MSVC 14.52 [V: spike S1, [spikes/README.md](../spikes/README.md)] | C compiler at build time | In-process | Fast incremental parsing; grammar size adds to the binary [E] |
| Universal Ctags | Windows builds exist [A] | none | Per call | Native |
| Serena | Cross-platform via Python [V] | Python + one language server per language | MCP session server + language server processes | Highest of the set: several long-lived processes; language servers may index the project [E] |
| Claude Context | Node.js + vector DB + embedding provider [V: description] | Node.js, Milvus/Zilliz, embedding API or model | MCP session server | Index build and embedding cost; external services [E] |
| ck | Rust binary [V] | Embedding model for semantic mode | Per call, with an index | Model download for semantic mode [E] |
| Zoekt | Go binaries [V] | none | Resident server with index | Index on disk, server memory [E] |
| rmcp | Rust library | tokio | Session server | Pulls in an async runtime; 2.65 MiB stripped stand-alone [V: spike S5] |

---

## 2. Detailed analysis

### 2.1 Repomix — be careful not to copy

- **Purpose.** Packs a repository into one file (XML, Markdown, JSON or plain text) for pasting into an LLM [V: repomix.com].
- **Capabilities.**
  - Respects `.gitignore` and custom include and ignore patterns.
  - `--compress` uses Tree-sitter to keep signatures and drop bodies. The docs mark it experimental and claim about 70% token reduction [P: repomix.com/guide/mcp-server].
  - Can process remote repositories.
  - Counts tokens with an OpenAI tokenizer [A: inferred from docs; verify].
  - Runs a security check for secrets [P].
  - Runs as an MCP server (`repomix --mcp`). Its `pack_codebase` tool has a `compress` flag that defaults to false [V]. A `--sandbox` flag restricts file tools to a workspace; without it the server can read any path the user can read [V: repomix docs].
- **Performance and resources.** Node.js runtime. Invoked through `npx -y repomix --mcp` in the suggested Claude Code setup [V]. Cold-start cost is the Node startup plus package resolution [E].
- **Platform.** Cross-platform wherever Node.js runs.
- **Maturity.** About 29.8k GitHub stars, active (last push 2026-12-06) [V: GitHub API].
- **Where ROST differs.** Repomix answers "give me the repository, smaller". ROST answers "give me the 15 symbols that probably matter for these terms, and why". ROST ranks by query, enforces a byte cap and explains selections; Repomix packs everything that passes the filters.
- **Decision: C (Complement).** Do not build a packer. If a user wants a full pack, Repomix is the right tool. ROST's `symbols --file` outlines are a narrow, per-file relative of `--compress`, and they serve a different purpose (navigation rather than packing).

### 2.2 Gitingest

- **Purpose.** Prompt-friendly text digest of a Git repository. Works from a URL (replace "hub" with "ingest" in a GitHub URL) or a local directory, via CLI or Python package [V: coderamp-labs/gitingest README].
- **Capabilities.** Respects `.gitignore` by default, supports submodules, and accepts a GitHub token for private repositories [V].
- **Resources.** Python runtime; also a hosted web service [V].
- **License.** MIT [V]. About 16.3k stars, active [V].
- **Decision: D / C.** Its remote and hosted orientation conflicts with ROST's local-only principle, and local packing is covered by Repomix. No integration is planned.

### 2.3 code2prompt and yek (Rust packers)

- **code2prompt.** Rust CLI that turns a codebase into one prompt with a source tree, Handlebars templates and token counting [V: GitHub description]. MIT, about 7.8k stars [V].
- **yek.** Rust crate (`yek` 0.26.0, MIT [V: crates.io]) that serializes a repository into chunks. It orders files by Git history importance [A: from its README; verify].
- **Decision: C.** These tools show that packing in Rust is already done well. They also show that a fast Rust walk is achievable, which is a useful benchmark reference.

### 2.4 Aider repository map — be careful not to copy

- **Purpose.** Gives Aider's LLM a compact map of the most relevant definitions in the repository, within a token budget (default `map_tokens=1024`) [V: `aider/repomap.py`].
- **How it works** [V: read from `aider/repomap.py` at `main`, 2026-12-09]:
  1. **Tags.** Per-language Tree-sitter `tags.scm` queries extract definitions and references. If a file yields definitions but no references, a Pygments lexer is used to collect name tokens as a fallback.
  2. **Graph.** A NetworkX `MultiDiGraph` whose nodes are files. For each identifier that is both defined and referenced, an edge goes from each referencing file to each defining file.
     - Edge weight is a multiplier times the square root of the reference count.
     - The multiplier rises for identifiers the user mentioned and for long, multi-word identifiers (snake, kebab or camel case, at least 8 characters).
     - It falls for private names (leading `_`) and for names defined in more than 5 files.
     - It rises sharply when the referencing file is already in the chat.
  3. **Ranking.** Personalized PageRank. The personalization vector favours files in the chat, files the user mentioned, and files whose path components match mentioned identifiers. File rank is then distributed over the definitions along the outgoing edges.
  4. **Rendering.** Ranked definitions are rendered as a tree of file excerpts. A search over the number of included tags fits the result to the token budget, using the model's tokenizer (with sampling for long texts).
  5. **Caching.** Tags are cached per file, keyed by mtime, in a SQLite-backed `diskcache` directory (`.aider.tags.cache.v*`) inside the repository.
- **Resources.** Python, NetworkX, diskcache, and grammars from tree-sitter language packs [V: imports]. Runs inside a long-lived Aider session.
- **License.** Apache-2.0 [V]. About 50.4k stars; last push 2026-05-22 [V].
- **What ROST adopts.** The published technique: tag extraction, a weighted reference graph and personalized PageRank. This is an algorithm, not code, and ROST credits Aider as the inspiration in its documentation.
- **What ROST does differently.**

| Aspect | Aider repo map | ROST |
|---|---|---|
| Availability | Inside Aider only | Standalone CLI and (P2) MCP, agent-agnostic |
| Seeds | Chat files plus mentioned names | Caller-supplied query terms, symbols, paths, Git changes |
| Lexical scoring | Only as personalization | First-class signal (identifier-split term matching with IDF weighting) combined with graph rank |
| Explanation | None in output | Every item lists contributing signals and values |
| Budget | Model tokenizer, model-specific | Hard byte cap plus a disclosed token estimate |
| Output | Text map for the LLM | Versioned JSON (and text) with ranges |
| Cache location | Inside the repository | None in MVP; per-user cache directory later |
| Runtime | Python, NetworkX | Single native binary |

- **Decision: A (Replace) as a standalone capability; no code reuse.** The risk is building "Aider's repo map, but worse". Mitigation: ROST's ranking quality is measured against a reproducible benchmark ([RESOURCE_BUDGET.md §6](RESOURCE_BUDGET.md#6-context-quality-and-token-savings)), and an Aider-style configuration (graph only, no lexical signal) is one of the baselines.

### 2.5 Rust re-implementations of the repo map idea

- **ripmap** 0.1.0, MIT, "ultra-fast codebase cartography for LLMs", 59 downloads [V: crates.io].
- **repo-mapper** 0.0.1, Apache-2.0, "token-budget-respecting repository map generator", 282 downloads. Its README claims identical output to Aider when no anchors are given [V: crates.io; P: README].
- **ripvec-core** 4.1.15, MIT OR Apache-2.0: a search engine built on embeddings with a repo map module [V: crates.io description].
- **Decision: C (watch).** They confirm the idea transfers to Rust. None has the maturity, the explanation model or the agent-oriented JSON contract ROST targets. Read their code only after checking each license, and record any idea taken from them.

### 2.6 ripgrep

- **Purpose.** Recursive regex search that honours ignore files [V].
- **Capabilities.** Fast regex engine, parallel directory walk, encoding detection, binary detection, `--json` output.
- **Performance.** Widely regarded as among the fastest grep tools; the project publishes its own benchmarks [P]. Not reproduced by ROST.
- **License.** Unlicense OR MIT [V: crates.io for `ignore` and `grep-*` crates; GitHub shows only "Unlicense"]. About 71k stars [V].
- **Integration.** ROST uses the `ignore` crate (walking plus gitignore semantics, same as ripgrep). ROST does **not** expose general text search: Claude Code's Grep tool already provides it and is backed by ripgrep [A: based on Claude Code behaviour; verify against docs]. If ROST ever needs regex search inside files, the `grep-searcher` and `grep-regex` crates are the integration path (their MSRV is 1.96 [V]).
- **Decision: B (Integrate at library level).**

### 2.7 fd

- **Purpose.** User-friendly `find` replacement [V]. MIT OR Apache-2.0 [V: Cargo manifest; GitHub detects only Apache-2.0]. About 45.5k stars [V].
- **Integration.** Shares the `ignore` walking approach. Claude Code's Glob covers file finding for agents.
- **Decision: B (library-level ideas), no `rost find` command.**

### 2.8 ast-grep

- **Purpose.** Structural search, lint and rewrite using code patterns, built on Tree-sitter [V]. MIT, about 17.1k stars, active [V]. Library crate `ast-grep-core` 0.51.3 [V].
- **Relevance.** Answers precise structural questions ("all calls to X with two arguments"). ROST answers ranking questions ("what matters for these terms").
- **Decision: C.** No embedding. ROST's Skill text can tell agents to use `sg` when they need structural matching, if it is installed.

### 2.9 tokei and scc

- **tokei.** Counts lines of code, comments and blanks per language. MIT OR Apache-2.0 [V: Cargo.toml]. About 15.3k stars [V].
- **scc.** Go code counter with complexity estimates and COCOMO cost [V: description]. MIT, about 8.9k stars [V].
- **Relevance.** Line counts and cost models help humans; they rarely change an agent's next action.
- **Decision: D.** `rost inspect` reports file count and bytes per language from the same walk, which costs almost nothing. Users who want SLOC run tokei or scc.

### 2.10 Tree-sitter

- **Purpose.** Incremental parsing library with grammars for many languages [V]. Core crate `tree-sitter` 0.27.2, MIT, MSRV 1.90 [V: crates.io]. `tree-sitter-tags` 0.27.2 provides tag extraction from `tags.scm` queries [V].
- **Grammar crates** (MIT [V]): rust 0.24.2, typescript 0.23.2 (2024-11), javascript 0.25.0, python 0.25.0, java 0.23.5 (2024-12), php 0.25.2.
- **Risks.**
  - Several grammar crates are older than the core crate. Spike S1 verified that all six grammar crates load with core 0.27.2: the core accepts ABI 13–15, and the grammars are ABI 14–15 and depend on `tree-sitter-language` rather than on the core [V: [spikes/README.md](../spikes/README.md#s1--grammar-compatibility-size-tag-quality)].
  - Grammars are compiled C and add binary size: measured 6.43 MiB stripped for the MVP set, 7.82 MiB with Java and PHP [V: spike S1].
  - The C compiler requirement makes MSVC (Visual Studio Build Tools) a build dependency on Windows.
- **Decision: B (core dependency).** See [ADR-0005](DECISIONS/0005-tree-sitter-tags-for-symbols.md).

### 2.11 Universal Ctags

- GPL-2.0 [V], external C binary. Linking or bundling would impose GPL obligations, and requiring users to install it breaks zero-setup.
- **Decision: D.**

### 2.12 Serena

- **Purpose.** MCP toolkit that gives agents symbol-level retrieval and editing (`find_symbol`, `find_referencing_symbols`, `insert_after_symbol`, …) backed by language servers for 40+ languages, or by a JetBrains plugin [V: oraios/serena README].
- **Resources.** Python application plus one language server process per language, alive for the session [V/E]. Its README says that for tasks touching only a few small files it may not help [P].
- **License.** Per component: the Serena application is GPL-3.0-or-later; the SolidLSP component is MIT [V: LICENSE file]. ROST must not copy Serena application code.
- **Decision: C.** Serena is precise but heavy. ROST is fast, approximate and ranking-oriented. They fit together: ROST finds the right area cheaply, and Serena (or the agent's own tools) does precise navigation and editing.

### 2.13 Claude Context and other embedding-based retrieval

- **Claude Context** (zilliztech): code-search MCP for Claude Code that indexes code into a vector database using embeddings [V: description]. MIT, about 12.8k stars [V].
- **ck**: "semantic grep by embedding", with hybrid BM25 [V: crate description]. MIT OR Apache-2.0.
- **Assessment [E].** Embeddings help with paraphrased queries ("where do we persist orders" vs `saveWorkOrder`). In ROST's model the calling agent does the paraphrasing: it can turn intent into identifier-like terms, which the lexical index matches well. Embeddings would add a model download, an index and non-deterministic ranking across model versions.
- **Decision: C, and no embeddings in ROST core** ([ADR-0002](DECISIONS/0002-deterministic-core-no-ai.md)). This is revisited only if the benchmark shows a large recall gap that the agent's own term expansion cannot close.

### 2.14 Code search servers (Zoekt) and stack graphs

- **Zoekt.** Trigram code search, Apache-2.0, Go, server-based [V]. **D**: a resident index service conflicts with NFR-1.
- **Stack graphs.** GitHub's Rust name-resolution framework, Apache-2.0, **archived** [V]. **D**: no maintained upstream.

### 2.15 Claude Code's built-in tools — the real baseline

- Claude Code explores with Grep, Glob and Read. MCP tools are deferred by default and found through tool search: only tool names and server instructions load at session start [V: code.claude.com/docs/en/mcp].
- Claude Code warns when an MCP tool output exceeds 10,000 tokens. `MAX_MCP_OUTPUT_TOKENS` controls the maximum. Text results longer than 50,000 characters are saved to a file instead of being inlined, unless the tool declares `_meta["anthropic/maxResultSizeChars"]` (hard ceiling 500,000) [V: same page].
- **Implication.** ROST must beat a capable baseline. The comparison in [RESOURCE_BUDGET.md §6](RESOURCE_BUDGET.md#6-context-quality-and-token-savings) is against that workflow, not against packers.

### 2.16 MCP tooling for Rust

- **rmcp** 3.13.0, Apache-2.0, MSRV 1.88, repository `modelcontextprotocol/rust-sdk`, which describes itself as "the official Rust SDK for the Model Context Protocol" [V: crates.io, GitHub]. The repository is moving from MIT to Apache-2.0 [V: LICENSE]. Its stdio server transport is behind the `transport-io` feature and runs on tokio [V: docs.rs README].
- **Implication.** Using rmcp brings tokio. See [ADR-0007](DECISIONS/0007-agent-integration-surface.md) for the trade-off against a minimal synchronous JSON-RPC implementation.

---

## 3. Differentiation, restated after the "ROST is not an AI" clarification

ROST does **not** claim semantic understanding. Its differentiation is engineering, not intelligence:

1. **Query-oriented context construction.** Caller-supplied terms are matched lexically against identifiers, paths and comments, then expanded through the reference graph. The result is cut to a hard byte budget. Packers do not rank by query; Aider's map is not available standalone.
2. **Structured, explainable results.** Every item says which signals selected it. No competitor surveyed returns per-item reasons [E: based on documentation reviewed].
3. **Fast cross-file retrieval.** Name-based definition and reference joins across the whole repository in one native process, without language servers.
4. **Incremental project intelligence** (after benchmarks justify it). Per-file extraction results are cached by content fingerprint in a per-user cache.
5. **Efficient agent integration.** Few tools, compact versioned JSON, defaults sized to Claude Code's limits for tool results.
6. **Very low runtime overhead.** One native executable, no runtime, no daemon, no network.

Where ROST is **weaker** than alternatives, and says so:

- **References are name-based, not type-resolved.** Overloaded or common names produce false edges. Serena and language servers are precise.
- **No paraphrase matching.** Embedding tools find conceptually related code without shared vocabulary. ROST relies on the agent to supply good terms.
- **No whole-repository packing.** Repomix is the tool for that.

## 4. Sources

- Repomix MCP guide: https://repomix.com/guide/mcp-server
- Gitingest README: https://raw.githubusercontent.com/coderamp-labs/gitingest/main/README.md
- Aider `repomap.py`: https://github.com/Aider-AI/aider/blob/main/aider/repomap.py
- Serena: https://github.com/oraios/serena (LICENSE file read 2026-12-09)
- Claude Code MCP docs: https://code.claude.com/docs/en/mcp
- Claude Code Skills docs: https://code.claude.com/docs/en/skills
- rmcp: https://crates.io/crates/rmcp, https://docs.rs/crate/rmcp/latest
- crates.io API (`https://crates.io/api/v1/crates/<name>`) and GitHub API (`https://api.github.com/repos/<owner>/<repo>`) for licenses, versions and activity, queried 2026-12-09.
