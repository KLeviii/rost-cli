# ADR-0002: Deterministic core with no LLM, embeddings or natural-language interpretation

- Status: Proposed
- Date: 2026-12-09
- Deciders: ROST maintainers

## Context
ROST serves AI agents, which creates a temptation to put "AI" into ROST itself: an LLM to interpret tasks, or embeddings for retrieval. The project requires local-first operation, no network, no mandatory models, deterministic and explainable results, and low resource use. The calling agent already interprets natural language well.

## Options considered
1. **Deterministic core.** Lexical retrieval, Tree-sitter symbol extraction, graph ranking, Git signals. The agent supplies terms through `--query`. Reproducible and explainable, with no model files. Weakness: no paraphrase matching.
2. **Optional local embedding model.** Better recall for queries that share no vocabulary with the code. Costs a model download (tens to hundreds of MiB), an index, results that depend on the model version, and more CPU and memory.
3. **Remote LLM or embedding API.** Violates local-first and no-network.

## Decision
We will keep the core deterministic, with no LLM, embedding model or vector store. The CLI uses `--query` (a bag of search terms), not `--task`. Documentation describes ranking as heuristic and lexical, never as "semantic understanding".

## Consequences
- Positive: identical output for identical input; per-item explanations are exact; small binary; no network.
- Negative: queries must contain terms that appear in the code. Recall is lower for conceptual queries. We depend on the agent to expand terms, and the Skill text has to teach it to.
- Follow-up: the benchmark includes a query set with identifiers removed, which measures this weakness.

## Reversibility
Costly to add later in a clean way, cheap to keep out. Revisit only if the benchmark shows a recall gap of at least 20 points at equal bytes, which agent-side term expansion cannot close, and an optional, feature-gated, offline design is possible.
