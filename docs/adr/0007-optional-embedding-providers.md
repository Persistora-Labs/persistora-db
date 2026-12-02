# ADR 0007: Optional, pluggable embedding providers

- Status: Accepted
- Date: 2026-12-02

## Context

Vector search needs embeddings, but bundling a model makes the server heavy, and sending
data to a third party is not acceptable for every deployment. Tests and demos must run
offline.

## Decision

- Clients may always supply their own `embedding` + `embedding_model` (+ version).
- The server optionally embeds content and queries when the client does not:
  - `none` (default): no server-side embeddings.
  - `hash` (`cognivex-hash-v1`, default 384 dims): deterministic lexical feature hashing;
    offline, for tests/demos; **not semantic**.
  - `openai`: any OpenAI-compatible `/embeddings` endpoint (OpenAI, Ollama, vLLM, …)
    configured by URL, model and optional API key.
- Model name and version are stored with every embedding; vector search can restrict
  candidates to the query's model and only compares equal dimensions.

## Alternatives considered

- **Bundled local model (e.g. ONNX runtime):** larger image and native dependencies;
  may be added later as another provider.
- **Mandatory external provider:** breaks offline use and data-residency requirements.

## Consequences

- Retrieval quality depends on the configured/supplied model; `hash` results must not be
  presented as semantic search.
- `openai` sends memory content to the configured endpoint (operator decision, T8).
- Changing models requires re-embedding (no automated re-embedding job yet).
