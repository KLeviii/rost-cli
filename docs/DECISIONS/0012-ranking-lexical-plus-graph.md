# ADR-0012: Ranking by explained fusion of lexical, graph, Git and test signals

- Status: Accepted (2026-12-10, implemented in M7 as `fused-1`)
- Date: 2026-12-09
- Deciders: ROST maintainers

## Context
`rost context` must choose a small set of files and symbols for a query. Aider's repo map shows that personalized PageRank over a definition/reference graph is effective for choosing structurally important code. Lexical matching on split identifiers matches agent-supplied terms directly. Git changes are a strong signal of current focus. Results must be deterministic and explainable.

## Options considered
1. **Weighted fusion of normalized signals** (`term.symbol`, `term.path`, `term.text`, `graph.rank` (personalized PageRank seeded by term hits and changes), `git.changed`, `test.link`). Each item lists its signal contributions.
2. **Graph only (Aider-style).** Proven for overviews; weak when the query names something that is not central.
3. **Lexical only (BM25 over identifiers).** Simple; misses callers and callees that share no terms.
4. **Learned ranking or embeddings.** Rejected by ADR-0002.

## Decision
We will implement option 1, with versioned constant weights and deterministic arithmetic (fixed iterations, sorted summation, explicit tie-breakers). Options 2 and 3 are implemented as switchable configurations (`--rank graph|lexical|fused`, hidden flag) and serve as benchmark baselines. If fusion does not beat both on MRR in the benchmark, the better single signal ships as the default.

## Consequences
- Positive: explainable; tunable with evidence; the baselines come for free.
- Negative: weight tuning risks overfitting to the benchmark corpora. Weight changes alter outputs; they are identified by the `rank_profile` field in every `context` output (for example `"rank_profile": "fused-2"`) and recorded in the changelog. They do not change the schema version, because the document shape is unchanged.
- Follow-up: hold out one corpus from tuning; record weights in the output (`rank_profile`).

## Reversibility
Cheap: the ranking sits behind `rank::rank`. Revisit when benchmark results arrive.
