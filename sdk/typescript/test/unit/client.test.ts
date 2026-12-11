import { describe, expect, it, vi } from "vitest";
import {
  PersistoraAbortError,
  PersistoraApiError,
  PersistoraClient,
  PersistoraError,
  PersistoraNetworkError,
  PersistoraTimeoutError,
} from "../../src/index.js";

type Call = { url: string; init: RequestInit };

function mockFetch(...responses: Array<Response | Error | ((c: Call) => Response | Promise<Response>)>) {
  const calls: Call[] = [];
  const fn = vi.fn(async (url: string | URL | Request, init?: RequestInit) => {
    const call = { url: String(url), init: init ?? {} };
    calls.push(call);
    const next = responses.length > 1 ? responses.shift() : responses[0];
    if (next instanceof Error) throw next;
    if (typeof next === "function") return next(call);
    return (next as Response).clone();
  });
  return { fn: fn as unknown as typeof fetch, calls };
}

const json = (status: number, body: unknown, headers: Record<string, string> = {}) =>
  new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json", ...headers } });
const apiError = (status: number, code: string, message = code) =>
  json(status, { error: { code, message, request_id: "req-1" } }, { "x-request-id": "req-1" });

const KEY = "cvx_0123456789abcdef_secret";
const client = (f: typeof fetch, extra: Partial<ConstructorParameters<typeof PersistoraClient>[0]> = {}) =>
  new PersistoraClient({ baseUrl: "http://cvx.test/", apiKey: KEY, fetch: f, retryBaseDelayMs: 1, ...extra });

describe("requests", () => {
  it("sends the agent key as a bearer token and JSON bodies", async () => {
    const m = mockFetch(json(201, { status: "created", memory: { id: "m1" } }));
    const r = await client(m.fn).memories.create({ memory_type: "semantic", content: "x" });
    expect(r.status).toBe("created");
    expect(m.calls[0]!.url).toBe("http://cvx.test/v1/memories");
    const h = m.calls[0]!.init.headers as Record<string, string>;
    expect(h.authorization).toBe(`Bearer ${KEY}`);
    expect(h["content-type"]).toBe("application/json");
    expect(JSON.parse(String(m.calls[0]!.init.body))).toEqual({ memory_type: "semantic", content: "x" });
  });

  it("drops trailing slashes from the base URL, in linear time", () => {
    expect(new PersistoraClient({ baseUrl: "http://cvx.test///" }).baseUrl).toBe("http://cvx.test");
    expect(new PersistoraClient({ baseUrl: "/" }).baseUrl).toBe("");
    // A long run of "/" that does not end the string made the old /\/+$/ backtrack quadratically.
    const odd = `http://cvx.test${"/".repeat(200_000)}x`;
    const started = performance.now();
    expect(new PersistoraClient({ baseUrl: odd }).baseUrl).toBe(odd);
    expect(performance.now() - started).toBeLessThan(1000);
  });

  it("encodes path segments and query parameters", async () => {
    const m = mockFetch(json(200, { id: "a/b" }));
    await client(m.fn).memories.get("a/b", { asOf: new Date("2026-12-01T00:00:00Z"), includeEmbedding: true });
    expect(m.calls[0]!.url).toBe(
      "http://cvx.test/v1/memories/a%2Fb?as_of=2026-12-01T00%3A00%3A00.000Z&include_embedding=true",
    );
  });

  it("joins relationship types and omits absent parameters", async () => {
    const m = mockFetch(json(200, { root: "r", nodes: [], edges: [], truncated: false }));
    await client(m.fn).memories.relationships("r", { types: ["supersedes", "supports"], depth: 2 });
    expect(m.calls[0]!.url).toBe("http://cvx.test/v1/memories/r/relationships?depth=2&types=supersedes%2Csupports");
  });

  it("posts consolidation requests (read-only proposals)", async () => {
    const m = mockFetch(json(200, { groups: [], rule: "same_fact_overlapping_validity", applied: false, truncated: false, reference_time: "2026-12-02T00:00:00Z" }));
    const r = await client(m.fn).memories.consolidation({ entity: "customer:acme", limit: 10 });
    expect(m.calls[0]!.url).toBe("http://cvx.test/v1/memories/consolidation");
    expect(m.calls[0]!.init.method).toBe("POST");
    expect(JSON.parse(String(m.calls[0]!.init.body))).toEqual({ entity: "customer:acme", limit: 10 });
    expect(r.applied).toBe(false);
  });

  it("lists memories with snake_case filters and follows cursors", async () => {
    const m = mockFetch(
      json(200, { memories: [{ id: "m2" }, { id: "m1" }], next_cursor: "c1" }),
      json(200, { memories: [{ id: "m0" }], next_cursor: null }),
    );
    const ids: string[] = [];
    for await (const mem of client(m.fn).memories.iterate({ memoryType: "semantic", hasFact: true, factEntity: "customer:acme", pageSize: 2 })) {
      ids.push(mem.id);
    }
    expect(ids).toEqual(["m2", "m1", "m0"]);
    expect(m.calls[0]!.url).toBe(
      "http://cvx.test/v1/memories?limit=2&memory_type=semantic&has_fact=true&fact_entity=customer%3Aacme",
    );
    expect(m.calls[1]!.url).toContain("cursor=c1");
  });

  it("reads stats and pages the audit log by before_id", async () => {
    const m = mockFetch(
      json(200, { scope: "readable", generated_at: "2026-12-02T00:00:00Z" }),
      json(200, { scope: "tenant", events: [{ id: 9 }, { id: 8 }], next_before_id: 8 }),
      json(200, { scope: "tenant", events: [{ id: 7 }], next_before_id: null }),
    );
    const c = client(m.fn);
    expect((await c.insights.stats()).scope).toBe("readable");
    const ids: number[] = [];
    for await (const e of c.insights.iterateAudit({ outcome: "denied", pageSize: 2 })) ids.push(e.id);
    expect(ids).toEqual([9, 8, 7]);
    expect(m.calls[1]!.url).toBe("http://cvx.test/v1/audit?limit=2&outcome=denied");
    expect(m.calls[2]!.url).toBe("http://cvx.test/v1/audit?limit=2&before_id=8&outcome=denied");
  });

  it("posts SQL with bound params and maps rows to objects", async () => {
    const body = {
      table: "memories",
      columns: [
        { name: "content", type: "text" },
        { name: "confidence", type: "float" },
      ],
      rows: [["annual", 0.9]],
      row_count: 1,
      has_more: false,
      snapshot_time: "2026-12-03T00:00:00Z",
      took_ms: 1,
    };
    const m = mockFetch(json(200, body));
    const rows = await client(m.fn).query.objects("SELECT content, confidence FROM memories WHERE entity = $1", ["customer-1"]);
    expect(rows).toEqual([{ content: "annual", confidence: 0.9 }]);
    expect(m.calls[0]!.url).toBe("http://cvx.test/v1/query");
    expect(JSON.parse(String(m.calls[0]!.init.body))).toEqual({ sql: "SELECT content, confidence FROM memories WHERE entity = $1", params: ["customer-1"] });
  });

  it("applies lifecycle items as a dry run unless dryRun is false", async () => {
    const res = { dry_run: true, results: [], applied: 0, would_apply: 0, skipped: 0 };
    const m = mockFetch(json(200, res));
    const c = client(m.fn);
    const item = { policy_id: "p", memory_id: "m", expected_version: 2 };
    await c.lifecycle.apply([item]);
    expect(m.calls[0]!.url).toBe("http://cvx.test/v1/lifecycle/apply");
    expect(JSON.parse(String(m.calls[0]!.init.body))).toEqual({ items: [item], dry_run: true });
    await c.lifecycle.apply([item], { dryRun: false });
    expect(JSON.parse(String(m.calls[1]!.init.body)).dry_run).toBe(false);
  });

  it("previews lifecycle policies and manages them", async () => {
    const m = mockFetch(
      json(200, { recommendations: [], policies: 0, examined: 0, truncated: false, reference_time: "2026-12-03T00:00:00Z", applied: false }),
      new Response(null, { status: 204 }),
    );
    const c = client(m.fn);
    const r = await c.lifecycle.preview({ limit: 10 });
    expect(r.applied).toBe(false);
    expect(m.calls[0]!.url).toBe("http://cvx.test/v1/lifecycle/preview");
    await expect(c.lifecycle.deletePolicy("a/b")).resolves.toBeUndefined();
    expect(m.calls[1]!.url).toBe("http://cvx.test/v1/lifecycle/policies/a%2Fb");
    expect(m.calls[1]!.init.method).toBe("DELETE");
  });

  it("reads snapshots with escaped ids and deletes them", async () => {
    const snap = { id: "s", name: "n", description: null, visibility: "private", created_by: "a", created_at: "2026-12-03T00:00:00Z", filters: {}, captured_count: 1, purged_count: 0, readable_count: 1 };
    const m = mockFetch(
      json(201, snap),
      json(200, { snapshot_id: "s", items: [], next_cursor: null }),
      json(200, { results: [], keyword_candidates: 0, vector_candidates: 0, filter_candidates: 0, took_ms: 1 }),
      new Response(null, { status: 204 }),
    );
    const c = client(m.fn);
    const s = await c.snapshots.create({ name: "n", filters: { memory_types: ["semantic"] } });
    expect(s.captured_count).toBe(1);
    expect(m.calls[0]!.url).toBe("http://cvx.test/v1/snapshots");
    await c.snapshots.memories("a/b", { limit: 5 });
    expect(m.calls[1]!.url).toBe("http://cvx.test/v1/snapshots/a%2Fb/memories?limit=5");
    await c.snapshots.search("s", { query: "billing" });
    expect(m.calls[2]!.url).toBe("http://cvx.test/v1/snapshots/s/search");
    await expect(c.snapshots.delete("s")).resolves.toBeUndefined();
    expect(m.calls[3]!.init.method).toBe("DELETE");
  });

  it("writes branch changes and never retries a merge", async () => {
    const m = mockFetch(
      json(201, { id: "c", kind: "hide" }),
      json(200, { branch_id: "b", snapshot_id: "s", reference_time: "2026-12-04T00:00:00Z", entries: [] }),
      json(503, { error: { code: "unavailable", message: "busy", request_id: "r" } }),
      new Response(null, { status: 204 }),
    );
    const c = client(m.fn);
    await c.branches.writeChange("b/1", { kind: "hide", memory_id: "m" });
    expect(m.calls[0]!.url).toBe("http://cvx.test/v1/branches/b%2F1/changes");
    expect(JSON.parse(m.calls[0]!.init.body as string)).toEqual({ kind: "hide", memory_id: "m" });
    await c.branches.compare("b");
    expect(m.calls[1]!.url).toBe("http://cvx.test/v1/branches/b/compare");
    await expect(c.branches.merge("b", { items: [{ change_id: "c", token: "0".repeat(32) }] })).rejects.toMatchObject({ status: 503 });
    expect(m.calls).toHaveLength(3);
    await expect(c.branches.revertChange("b", "c/2")).resolves.toBeUndefined();
    expect(m.calls[3]!.url).toBe("http://cvx.test/v1/branches/b/changes/c%2F2");
  });

  it("uses the operator token only for admin calls", async () => {
    const m = mockFetch(json(201, { tenant_id: "t", api_key: "k" }));
    const c = new PersistoraClient({ baseUrl: "http://cvx.test", adminToken: "op-token-0123456789abcdef0123456789", fetch: m.fn });
    await c.admin.createTenant({ name: "acme" });
    expect((m.calls[0]!.init.headers as Record<string, string>).authorization).toBe("Bearer op-token-0123456789abcdef0123456789");
    await expect(c.agents.me()).rejects.toMatchObject({ code: "missing_credentials" });
  });

  it("refuses credentials passed as plain headers", () => {
    expect(() => new PersistoraClient({ baseUrl: "http://x", headers: { Authorization: "Bearer k" } })).toThrow(PersistoraError);
  });

  it("accepts 201 and 200 for idempotent relationship creation", async () => {
    const m = mockFetch(json(200, { created: false, relation: { id: "r" } }));
    const r = await client(m.fn).memories.relate("a", { target_id: "b", relation_type: "supports" });
    expect(r.created).toBe(false);
  });
});

describe("batch create", () => {
  const ok = {
    atomic: true,
    committed: true,
    created: 2,
    idempotent_replays: 0,
    deduplicated: 0,
    failed: 0,
    results: [
      { index: 0, status: "created", id: "m0" },
      { index: 1, status: "created", id: "m1" },
    ],
  };

  it("posts the items and returns per-item results", async () => {
    const m = mockFetch(json(201, ok));
    const r = await client(m.fn).memories.createBatch({
      memories: [
        { memory_type: "semantic", content: "a" },
        { memory_type: "semantic", content: "b" },
      ],
    });
    expect(m.calls[0]!.url).toBe("http://cvx.test/v1/memories/batch");
    expect(r.created).toBe(2);
    expect(r.results.map((x) => x.id)).toEqual(["m0", "m1"]);
  });

  it("sends segmentation and granularity and lists segments", async () => {
    const m = mockFetch(
      json(201, { status: "created", memory: { id: "m0" } }),
      json(200, { results: [] }),
      json(200, { memory_id: "m0", current: true, segments: [] }),
    );
    const c = client(m.fn);
    await c.memories.create({
      memory_type: "episodic",
      content: "User: hi\nAssistant: hello",
      segmentation: { strategy: "turn", max_tokens: 64 },
    });
    expect(JSON.parse(String(m.calls[0]!.init.body)).segmentation).toEqual({ strategy: "turn", max_tokens: 64 });
    await c.memories.search({ query: "hi", granularity: "segment" });
    expect(JSON.parse(String(m.calls[1]!.init.body)).granularity).toBe("segment");
    const l = await c.memories.listSegments("m0");
    expect(m.calls[2]!.url).toBe("http://cvx.test/v1/memories/m0/segments");
    expect(l.current).toBe(true);
  });

  it("resolves a rejected atomic batch with its per-item errors", async () => {
    const rejected = {
      ...ok,
      committed: false,
      created: 0,
      failed: 1,
      results: [{ index: 0, error: { code: "idempotency_conflict", message: "x" } }],
      error: { code: "idempotency_conflict", message: "rejected", request_id: "req-1" },
    };
    const m = mockFetch(json(409, rejected));
    const r = await client(m.fn).memories.createBatch({
      memories: [{ memory_type: "semantic", content: "a", idempotency_key: "k" }],
    });
    expect(r.committed).toBe(false);
    expect(r.results[0]!.error?.code).toBe("idempotency_conflict");
  });

  it("rejects other errors and retries only fully keyed batches", async () => {
    const m = mockFetch(apiError(400, "bad_request"));
    await expect(
      client(m.fn).memories.createBatch({ memories: [{ memory_type: "semantic", content: "a" }] }),
    ).rejects.toMatchObject({ code: "bad_request", status: 400 });
    const unkeyed = mockFetch(apiError(503, "unavailable"), json(201, ok));
    await expect(
      client(unkeyed.fn).memories.createBatch({ memories: [{ memory_type: "semantic", content: "a" }] }),
    ).rejects.toBeInstanceOf(PersistoraApiError);
    expect(unkeyed.calls).toHaveLength(1);
    const keyed = mockFetch(apiError(503, "unavailable"), json(201, ok));
    const r = await client(keyed.fn).memories.createBatch({
      memories: [{ memory_type: "semantic", content: "a", idempotency_key: "k" }],
    });
    expect(r.committed).toBe(true);
    expect(keyed.calls).toHaveLength(2);
  });
});

describe("errors", () => {
  it("maps ErrorBody to PersistoraApiError with code, status and request id", async () => {
    const m = mockFetch(apiError(409, "version_conflict", "expected version 1 but current version is 2"));
    const e = await client(m.fn)
      .memories.update("m", { content: "y", expected_version: 1 })
      .catch((x: unknown) => x);
    expect(e).toBeInstanceOf(PersistoraApiError);
    expect(e).toMatchObject({ status: 409, code: "version_conflict", requestId: "req-1" });
    expect((e as PersistoraApiError).isConflict).toBe(true);
  });

  it("keeps non-JSON error pages as http_<status>", async () => {
    const m = mockFetch(new Response("<html>bad gateway</html>", { status: 400 }));
    await expect(client(m.fn).agents.me()).rejects.toMatchObject({ code: "http_400", status: 400 });
  });

  it("reports readiness 503 as false", async () => {
    const m = mockFetch(apiError(503, "not_ready"));
    expect(await client(m.fn).ready()).toBe(false);
    expect(m.calls).toHaveLength(1);
  });

  it("wraps network failures", async () => {
    const m = mockFetch(new TypeError("fetch failed"));
    await expect(client(m.fn, { maxRetries: 0 }).health()).rejects.toBeInstanceOf(PersistoraNetworkError);
  });
});

describe("timeouts and cancellation", () => {
  const hang = (c: Call) =>
    new Promise<Response>((_, reject) => {
      c.init.signal?.addEventListener("abort", () => reject(new DOMException("aborted", "AbortError")));
    });

  it("times out and does not retry after a timeout", async () => {
    const m = mockFetch(hang);
    const e = await client(m.fn, { timeoutMs: 20 })
      .memories.search({ query: "x" })
      .catch((x: unknown) => x);
    expect(e).toBeInstanceOf(PersistoraTimeoutError);
    expect(m.calls).toHaveLength(1);
  });

  it("aborts through the caller's signal", async () => {
    const m = mockFetch(hang);
    const ac = new AbortController();
    const p = client(m.fn).agents.me({ signal: ac.signal });
    ac.abort();
    await expect(p).rejects.toBeInstanceOf(PersistoraAbortError);
  });

  it("rejects immediately with an already-aborted signal", async () => {
    const m = mockFetch(json(200, {}));
    const ac = new AbortController();
    ac.abort();
    await expect(client(m.fn).agents.me({ signal: ac.signal })).rejects.toBeInstanceOf(PersistoraAbortError);
    expect(m.calls).toHaveLength(0);
  });
});

describe("retry policy", () => {
  it("retries safe requests on 503 and network errors", async () => {
    const m = mockFetch(apiError(503, "unavailable"), new TypeError("reset"), json(200, { id: "a" }));
    const r = await client(m.fn).agents.me();
    expect(r).toEqual({ id: "a" });
    expect(m.calls).toHaveLength(3);
  });

  it("gives up after maxRetries and returns the last API error", async () => {
    const m = mockFetch(apiError(503, "unavailable"));
    await expect(client(m.fn, { maxRetries: 2 }).memories.search({ query: "q" })).rejects.toMatchObject({ status: 503 });
    expect(m.calls).toHaveLength(3);
  });

  it("never retries a non-idempotent write", async () => {
    for (const call of [
      (c: PersistoraClient) => c.memories.create({ memory_type: "semantic", content: "x" }),
      (c: PersistoraClient) => c.memories.update("m", { content: "x" }),
      (c: PersistoraClient) => c.memories.supersede("m", { superseded_by: "n" }),
      (c: PersistoraClient) => c.agents.rotateKey("a"),
      (c: PersistoraClient) => c.memories.delete("m"),
      (c: PersistoraClient) => c.lifecycle.apply([{ policy_id: "p", memory_id: "m", expected_version: 1 }], { dryRun: false }),
    ]) {
      const m = mockFetch(apiError(503, "unavailable"));
      await expect(call(client(m.fn))).rejects.toMatchObject({ status: 503 });
      expect(m.calls).toHaveLength(1);
    }
  });

  it("retries a create only when it carries an idempotency key", async () => {
    const m = mockFetch(new TypeError("reset"), json(200, { status: "idempotent_replay", memory: { id: "m" } }));
    const r = await client(m.fn).memories.create({ memory_type: "semantic", content: "x", idempotency_key: "k1" });
    expect(r.status).toBe("idempotent_replay");
    expect(m.calls).toHaveLength(2);
  });

  it("does not retry 4xx answers", async () => {
    const m = mockFetch(apiError(404, "not_found"));
    await expect(client(m.fn).memories.get("m")).rejects.toMatchObject({ code: "not_found" });
    expect(m.calls).toHaveLength(1);
  });
});

describe("pagination", () => {
  it("iterates every agent page", async () => {
    const m = mockFetch(
      json(200, { agents: [{ id: "a1" }, { id: "a2" }], next_after: "a2" }),
      json(200, { agents: [{ id: "a3" }], next_after: null }),
    );
    const ids: string[] = [];
    for await (const a of client(m.fn).agents.iterate({ pageSize: 2 })) ids.push(a.id);
    expect(ids).toEqual(["a1", "a2", "a3"]);
    expect(m.calls[1]!.url).toContain("after=a2");
  });

  it("iterates every version page", async () => {
    const m = mockFetch(
      json(200, { versions: [{ version: 1 }], next_after_version: 1 }),
      json(200, { versions: [{ version: 2 }], next_after_version: null }),
    );
    const vs: number[] = [];
    for await (const v of client(m.fn).memories.iterateVersions("m", { pageSize: 1 })) vs.push(v.version);
    expect(vs).toEqual([1, 2]);
  });
});

describe("credential hygiene", () => {
  it("never exposes keys through enumeration, JSON or inspection", () => {
    const c = new PersistoraClient({ baseUrl: "http://x", apiKey: KEY, adminToken: "op-token-0123456789abcdef0123456789" });
    const dumped = [JSON.stringify(c), JSON.stringify(Object.entries(c)), String(Object.keys(c))].join("\n");
    expect(dumped).not.toContain(KEY);
    expect(dumped).not.toContain("op-token");
    expect(c.toJSON()).toEqual({ baseUrl: "http://x", hasApiKey: true, hasAdminToken: true });
    expect(c.withApiKey("cvx_other").hasApiKey).toBe(true);
  });
});

describe("change feed", () => {
  const sse = (text: string) =>
    new Response(
      new ReadableStream({
        start(c) {
          // Split mid-message to exercise buffering across chunks.
          const enc = new TextEncoder();
          const mid = Math.floor(text.length / 2);
          c.enqueue(enc.encode(text.slice(0, mid)));
          c.enqueue(enc.encode(text.slice(mid)));
          c.close();
        },
      }),
      { status: 200, headers: { "content-type": "text/event-stream" } },
    );
  const ev = (id: number, memory: string) =>
    `id: e1.9.${id}\nevent: memory.created\ndata: ${JSON.stringify({ id, cursor: `e1.9.${id}`, event_type: "memory.created", memory_id: memory, occurred_at: "2026-12-03T00:00:00Z" })}\n\n`;

  it("lists a page with mapped query parameters", async () => {
    const m = mockFetch(json(200, { events: [], next_cursor: "e1.5.0", has_more: false }));
    const r = await client(m.fn).events.list({ after: "now", limit: 10, types: ["memory.created", "relation.created"], memoryId: "m1" });
    expect(r.next_cursor).toBe("e1.5.0");
    expect(m.calls[0]!.url).toBe(
      "http://cvx.test/v1/events?after=now&limit=10&memory_id=m1&types=memory.created%2Crelation.created",
    );
  });

  it("streams events, skips comments and checkpoints, and resumes with Last-Event-ID", async () => {
    const m = mockFetch(
      sse(`: keep-alive\n\n${ev(1, "a")}id: e1.12.0\n\n`),
      sse(ev(2, "b")),
    );
    const got: string[] = [];
    for await (const e of client(m.fn).events.stream({ after: "now" })) {
      got.push(e.memory_id);
      if (got.length === 2) break;
    }
    expect(got).toEqual(["a", "b"]);
    expect(m.calls[0]!.url).toBe("http://cvx.test/v1/events/stream?after=now");
    const h0 = m.calls[0]!.init.headers as Record<string, string>;
    expect(h0.accept).toBe("text/event-stream");
    expect(h0["last-event-id"]).toBeUndefined();
    // The checkpoint (id only) moved the resume position past the first event.
    const h1 = m.calls[1]!.init.headers as Record<string, string>;
    expect(h1["last-event-id"]).toBe("e1.12.0");
    expect(m.calls[1]!.url).toContain("after=e1.12.0");
  });

  it("throws on a terminal in-stream error and on HTTP errors", async () => {
    const m = mockFetch(sse(`event: error\ndata: {"code":"cursor_expired"}\n\n`));
    const it1 = client(m.fn).events.stream();
    await expect(it1.next()).rejects.toMatchObject({ code: "cursor_expired", status: 410 });
    const m2 = mockFetch(apiError(400, "validation_error"));
    await expect(client(m2.fn).events.stream({ after: "bogus" }).next()).rejects.toBeInstanceOf(PersistoraApiError);
  });
});
