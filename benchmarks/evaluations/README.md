# Memory evaluations

Two kinds of evaluation, kept apart on purpose:

| Kind | Script | Data | What it measures | What it does not measure |
|---|---|---|---|---|
| **Synthetic, labelled** | `run_evals.py` | `datasets/*.json` (in this repo, Apache-2.0) | Deterministic behaviour: conflict classification, point-in-time answers, access control, context packing, provenance | Real-world AI memory quality |
| **Public datasets, retrieval only** | `public_retrieval.py` | LoCoMo, LongMemEval (downloaded at run time) | Whether the evidence a question needs is retrieved (recall@k, hit@k) and packed into a compiled context | Answer accuracy: there is no LLM reader or judge, so results are **not comparable** with published end-to-end QA scores |

Nothing here calls an LLM. Every number comes from a run: CI uploads the
`evaluation-results` artifact (`evals.json`, `locomo-retrieval.json`), and
[docs/BENCHMARKS.md](../../docs/BENCHMARKS.md) records what was observed.

## Synthetic fixtures (`datasets/`)

| File | Category in the Phase 5 brief | Cases |
|---|---|---|
| `conflicts.json` | contradictions, changed preferences, outdated information, duplicates, temporal changes, multi-agent | 20 statements with a human-labelled **semantic** truth. Five are tagged `limitation`: synonym attributes, multi-valued attributes, value synonyms, entity aliases. Structured-fact matching is expected to get these wrong, and they are reported separately rather than hidden. |
| `temporal.json` | temporal reasoning, outdated information | 4 value chains (2 closed by supersession through the API), 16 point-in-time questions |
| `access.json` | unauthorized access | 5 memories, 2 tenants, 5 callers. Every surface (search with each vector strategy, list, get, conflicts, context, relationships) is checked against the readable set |
| `context.json` | compression, provenance, duplicates, outdated information | Context at a 400-token budget vs. concatenating search results until the same required facts are covered |

Metrics reported in `evals.json`:

- **conflicts**:
  - per-class precision, recall and F1, plus accuracy, for well-formed facts, for known limitations, and for all cases;
  - `llm_calls` (always 0);
  - `regressions`, the well-formed cases that now disagree with the label.
- **temporal**: accuracy of point-in-time answers, plus every failure.
- **access**: `leaks`, which must be 0, and their details.
- **context**:
  - required facts covered;
  - outdated or duplicate statements packed;
  - approximate tokens;
  - `token_savings_at_equal_coverage` vs. the search-concatenation baseline;
  - provenance completeness.

`--strict` (used in CI) fails on:
- any leak;
- any regression in a non-`limitation` case;
- any temporal failure;
- a context that packs an outdated or duplicate statement, or exceeds its budget;
- required-fact coverage below the fixture's floor. The floor is all required facts,
  unless the fixture records a measured `known_limitation`.

`context.json` records one such limitation. At 400 tokens, 2 of the 3 required facts
are packed: verbose filler outranks a short fact on keyword relevance. The per-line
metadata and the untrusted-data header also make this context larger than plain
concatenation (371 vs 237 approximate tokens), so this fixture shows **no** token
savings. The floor may only be raised.

Dividing the keyword rank by memory length (`ts_rank_cd` flag 2) packs all three facts
here, but lowered LoCoMo retrieval recall@10 from 0.588 to 0.386 (CI runs 47016302750
and 47028718557, same data and embedder): very short dialogue turns that share one
word with the question then outrank the evidence. It was reverted; the floor stays 2.
Separately, deduplication now keeps the earliest copy of identical content, so a later
re-import no longer displaces the labelled original.

## Public datasets

| Dataset | Source (pinned) | License | Handling |
|---|---|---|---|
| LoCoMo | `snap-research/locomo` @ `cbfbc1d`, `data/locomo10.json`, sha256 `79fa87e9…` | CC BY-NC 4.0 (non-commercial) | Downloaded at run time to `--data-dir`, checksum-verified, **never committed**. Results files contain ids and metrics only. |
| LongMemEval (S, cleaned) | `xiaowu0162/longmemeval-cleaned` @ `98d7416`, `longmemeval_s_cleaned.json` (277 MB) | MIT | Downloaded at run time; use `--limit`. Abstention questions (`*_abs`) are skipped because they have no evidence. |

Mapping:

- **LoCoMo**: every dialogue turn becomes one episodic memory; the evidence ids are `dia_id`s. Categories are reported by the dataset's numeric `category` field.
- **LongMemEval**: every haystack session becomes one memory (clipped to 60 KB); the evidence ids are `answer_session_ids`; categories are `question_type`.

Each conversation or question uses a fresh tenant.

```bash
PERSISTORA_URL=http://127.0.0.1:8080 PERSISTORA_ADMIN_TOKEN=... \
  python benchmarks/evaluations/run_evals.py --strict --out evals.json
PERSISTORA_URL=... PERSISTORA_ADMIN_TOKEN=... \
  python benchmarks/evaluations/public_retrieval.py locomo --out locomo.json
PERSISTORA_URL=... PERSISTORA_ADMIN_TOKEN=... \
  python benchmarks/evaluations/public_retrieval.py longmemeval --limit 50 --out lme.json
```

The server's embedding provider matters. With the default `hash` provider the vector
channel is a lexical baseline, so the run measures keyword plus hashed-token retrieval,
not semantic recall. Configure a real embedding provider (docs/AI_PROVIDER_MODEL.md)
and pass `--embedding-provider <provider/model>`, because it is part of the result (the
server does not report it).

### Segments and answer turns (LongMemEval)

A whole LongMemEval session is longer than a typical context budget, and context never
truncates a memory, so whole-memory context coverage is 0 there. With
`--segmentation turn:256:0` every memory is stored with segmentation (ADR 0010). The
`segments` configurations then appear:

- search with `granularity: segment`: memories ranked at their best segment, each memory
  counted once;
- context with `granularity: segment`: excerpts of the retrieved segments.

For LongMemEval the harness also reports **`answer_turn_coverage`**: the share of the
turns marked `has_answer` in the evidence sessions that the context holds in full. A
whole-memory item holds all its turns; an excerpt holds a turn only if its span contains
the turn. This is stricter than session-level `coverage`, which counts an evidence
session as covered when any part of it is packed.

### Semantic profile (`.github/workflows/semantic-evals.yml`)

Manual workflow. On one runner and the same data, it runs:

1. the CI profile: no embedding provider;
2. a local open-weights embedding model (default `nomic-embed-text:v1.5`, 768-d) served by a
   pinned Ollama container through the server's OpenAI-compatible provider.

No hosted AI service or key is needed. The model digest is recorded as the embedding
model version. Results are retrieval-only and shared-runner. They are reported whether
or not they favour Persistora.
