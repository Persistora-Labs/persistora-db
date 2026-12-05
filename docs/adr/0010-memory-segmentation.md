# ADR 0010: Memory segmentation as derived, parent-authorized rows

- Status: proposed (Phase 7, `feat/memory-segmentation`)
- Date: 2026-12-03

## Context

Long memories (conversations, documents) retrieve poorly as one unit. A single
embedding blurs many topics. Keyword ranking favours long texts. Context packing must
include or omit the whole memory. LongMemEval-style data (multi-session chat
histories) needs retrieval at turn level. The invariants still apply:
- identity comes from credentials;
- reads are tenant-scoped with RLS and explicit filters;
- unreadable resources return 404;
- every mutation writes a version row and an audit event;
- content is data;
- context never truncates a memory;
- older binaries must stay correct during a rolling update.

## Decision

1. **The memory stays the unit of truth.** A create request may add `segmentation`
   (`sentence`, `paragraph` or `turn`; `max_tokens` 16..2048, default 256;
   `overlap_tokens` up to `max_tokens/2`). The memory is stored whole and versioned as
   before. Segments are derived rows in `memory_segments`: offsets, text, approximate
   tokens, the configuration, an optional embedding, and the digest of the content they
   were cut from.
2. **Pure, deterministic cutting.** `persistora_core::segmentation::segment` is a pure
   function of `(content, config)`.
   - Units cover the text exactly.
   - Long units are split at whitespace.
   - Packing is greedy.
   - Overlap reuses whole trailing units and always progresses.

   Offsets are in Unicode scalar values. Property tests cover coverage, monotonicity,
   the token bound and determinism.
3. **No authorization state on segments.** Every read joins the parent and applies the
   parent's predicates: tenant, liveness, expiry, visibility, request filters and
   valid time. Inheritance therefore holds by construction: a visibility change,
   delete, expiry or supersession takes effect at once, with nothing to invalidate.
   Purge cascades through a composite `(tenant_id, memory_id)` foreign key. The table
   has FORCEd RLS like `memories`. The runtime role cannot UPDATE or TRUNCATE it:
   segments are replaced, never edited.
4. **Staleness by exact digest, maintained by the database.** `memories.content_sha256`
   is set by a trigger on every insert and every update that sets `content`, so it is
   right for every writer, including binaries that predate segments. Readers only use
   segments whose `parent_content_sha256` matches. `content_hash` was rejected because
   it normalizes whitespace for deduplication, and a whitespace-only edit would shift
   offsets unnoticed. This binary re-cuts segments in the same transaction as a content
   update, with the stored configuration.
5. **Opt-in retrieval granularity.**
   - `granularity: "segment"` on search runs keyword (cover density) and vector channels
     over segments of readable parents. They use the same fusion and a total order.
     Hits carry the parent memory and the segment.
   - Context compilation with `granularity: "segment"` merges the retrieved spans of
     each memory that overlap or touch into excerpts. Overlapping text appears once.
     `items[].excerpt` gives the offsets and segment ids.
   - Amendment (2026-12-05, Phase 1): spans are merged best first and only while the
     excerpt would fit `max_tokens` on its own; otherwise an overlapping span is dropped
     and a touching one stays a separate excerpt. Before, a long memory whose segments
     were all retrieved became one excerpt as long as the memory and was always omitted.
   - This is the single documented exception to "whole memories only": an excerpt is
     a contiguous span of the current content made of whole segments.
6. **No mandatory model.** Segment embeddings come from the server's provider. Without
   one, segments are keyword-retrievable only. Audit events record segment counts and
   ids, never segment text.

## Consequences

- Storage grows with the segment text (a second copy of segmented content plus
  optional embeddings). Segmentation is opt-in per memory.
- History (`as_of`) stays memory-level: segments have no versions, and segment
  retrieval rejects `as_of`. BM25 over segments is not implemented (rejected with 400).
- After an older binary changes the content, a memory has no current segments until
  this binary next changes its content. `GET /v1/memories/{id}/segments` reports
  `current: false`.
- Segment retrieval has no per-replica candidate caches. Each vector decision is a fresh
  bounded estimate over the caller's own readable segments.
