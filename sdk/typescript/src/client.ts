import { PersistoraAbortError, PersistoraApiError, PersistoraError, PersistoraNetworkError, PersistoraTimeoutError } from "./errors.js";
import type * as T from "./types.js";

export const VERSION = "0.4.0-alpha.1";

/** HTTP methods the SDK uses. */
type Method = "GET" | "POST" | "PATCH" | "DELETE";

export interface ClientOptions {
  /** Base URL of the Persistora API, e.g. `http://127.0.0.1:8080`, or `""` / `"/"` for
   * same-origin requests in a browser (Studio). */
  baseUrl: string;
  /** Agent API key (`cvx_…`). Held in a private field: never enumerable, serialized or logged by the SDK. */
  apiKey?: string;
  /** Operator token, only for `admin.createTenant`. Same handling as `apiKey`. */
  adminToken?: string;
  /** Per-request timeout in milliseconds (default 30 000). 0 disables it. */
  timeoutMs?: number;
  /** Automatic retries for SAFE requests only (default 2); see `RequestOptions.retry`. */
  maxRetries?: number;
  /** First retry delay in ms (exponential backoff with full jitter, default 200). */
  retryBaseDelayMs?: number;
  /** `fetch` implementation (default: the global one; Node 20+, browsers, Deno, Bun). */
  fetch?: typeof fetch;
  /** Extra headers sent with every request (never put credentials here). */
  headers?: Record<string, string>;
}

export interface RequestOptions {
  /** Cancel the request (and any pending retry). */
  signal?: AbortSignal;
  /** Override the client's timeout for this request. */
  timeoutMs?: number;
}

interface InternalRequest extends RequestOptions {
  method: Method;
  path: string;
  query?: Record<string, string | number | boolean | undefined | null>;
  body?: unknown;
  /** Credential to use (default: the agent API key). */
  auth?: "agent" | "admin" | "none";
  /** True when repeating the request cannot change state twice: GET/HEAD, read-only
   * POSTs (search, conflicts, context) and creates carrying an idempotency key. */
  retry?: boolean;
  headers?: Record<string, string>;
  /** Treat these statuses as a successful, body-less answer. */
  okStatuses?: number[];
}

const RETRY_STATUSES = new Set([429, 502, 503, 504]);

/** `s` without its trailing `/`s. A loop, not `/\/+$/`: that regex backtracks
 * quadratically on a long run of `/` that does not end the string. */
function trimTrailingSlashes(s: string): string {
  let end = s.length;
  while (end > 0 && s.charCodeAt(end - 1) === 0x2f) end--;
  return s.slice(0, end);
}

/**
 * Typed client for the Persistora REST API (`/v1`).
 *
 * - Every method accepts `{ signal, timeoutMs }` for cancellation and deadlines.
 * - Only requests that are safe to repeat are retried (network errors and 429/502/503/504),
 *   never a write without an idempotency key, never after a timeout.
 * - Errors are `PersistoraError` subclasses with a stable `code`.
 */
export class PersistoraClient {
  readonly baseUrl: string;
  readonly #apiKey: string | undefined;
  readonly #adminToken: string | undefined;
  readonly #timeoutMs: number;
  readonly #maxRetries: number;
  readonly #retryBaseDelayMs: number;
  readonly #fetch: typeof fetch;
  readonly #headers: Record<string, string>;

  readonly memories: MemoriesApi;
  readonly agents: AgentsApi;
  readonly context: ContextApi;
  readonly admin: AdminApi;
  readonly insights: InsightsApi;
  readonly query: QueryApi;
  readonly events: EventsApi;
  readonly lifecycle: LifecycleApi;
  readonly snapshots: SnapshotsApi;
  readonly branches: BranchesApi;

  constructor(options: ClientOptions) {
    this.baseUrl = trimTrailingSlashes(options.baseUrl ?? "");
    this.#apiKey = options.apiKey;
    this.#adminToken = options.adminToken;
    this.#timeoutMs = options.timeoutMs ?? 30_000;
    this.#maxRetries = Math.max(0, options.maxRetries ?? 2);
    this.#retryBaseDelayMs = options.retryBaseDelayMs ?? 200;
    const f = options.fetch ?? globalThis.fetch;
    if (typeof f !== "function") throw new PersistoraError("no fetch implementation available", "configuration");
    // Bind: browsers throw "Illegal invocation" when fetch is called with another `this`.
    this.#fetch = f.bind(globalThis);
    this.#headers = { ...(options.headers ?? {}) };
    for (const h of Object.keys(this.#headers)) {
      if (h.toLowerCase() === "authorization") {
        throw new PersistoraError("pass credentials as apiKey/adminToken, not in headers", "configuration");
      }
    }
    this.memories = new MemoriesApi(this);
    this.agents = new AgentsApi(this);
    this.context = new ContextApi(this);
    this.admin = new AdminApi(this);
    this.insights = new InsightsApi(this);
    this.query = new QueryApi(this);
    this.events = new EventsApi(this);
    this.lifecycle = new LifecycleApi(this);
    this.snapshots = new SnapshotsApi(this);
    this.branches = new BranchesApi(this);
  }

  /** A copy of this client with a different agent API key (same transport settings). */
  withApiKey(apiKey: string): PersistoraClient {
    return new PersistoraClient({ ...this.#options(), apiKey });
  }

  /** Whether an agent API key is configured (the key itself is not exposed). */
  get hasApiKey(): boolean {
    return Boolean(this.#apiKey);
  }

  /** Never serialize credentials (e.g. `JSON.stringify(client)` in a log line). */
  toJSON(): Record<string, unknown> {
    return { baseUrl: this.baseUrl, hasApiKey: this.hasApiKey, hasAdminToken: Boolean(this.#adminToken) };
  }

  /** Liveness (no database access). */
  health(opts?: RequestOptions): Promise<T.HealthResponse> {
    return this.request({ ...opts, method: "GET", path: "/health", auth: "none", retry: true });
  }

  /** Readiness: `true` when the server can reach a database with the schema it expects. */
  async ready(opts?: RequestOptions): Promise<boolean> {
    try {
      await this.request({ ...opts, method: "GET", path: "/ready", auth: "none", retry: false });
      return true;
    } catch (e) {
      if (e instanceof PersistoraApiError && e.status === 503) return false;
      throw e;
    }
  }

  #options(): ClientOptions {
    const o: ClientOptions = {
      baseUrl: this.baseUrl,
      timeoutMs: this.#timeoutMs,
      maxRetries: this.#maxRetries,
      retryBaseDelayMs: this.#retryBaseDelayMs,
      fetch: this.#fetch,
      headers: this.#headers,
    };
    if (this.#adminToken) o.adminToken = this.#adminToken;
    return o;
  }

  /** @internal Low-level request used by the API groups. */
  async request<R>(req: InternalRequest): Promise<R> {
    const attempts = req.retry ? this.#maxRetries + 1 : 1;
    let lastError: unknown;
    for (let attempt = 0; attempt < attempts; attempt++) {
      if (attempt > 0) {
        const retryAfter = lastError instanceof RetryableStatus ? lastError.retryAfterMs : undefined;
        await sleep(retryAfter ?? backoff(this.#retryBaseDelayMs, attempt), req.signal);
      }
      try {
        return await this.#once<R>(req);
      } catch (e) {
        if (e instanceof RetryableStatus) {
          lastError = e;
          if (attempt + 1 < attempts) continue;
          throw e.error;
        }
        if (e instanceof PersistoraNetworkError && attempt + 1 < attempts) {
          lastError = e;
          continue;
        }
        throw e;
      }
    }
    throw lastError instanceof RetryableStatus ? lastError.error : lastError;
  }

  /**
   * @internal Opens a streaming GET (Server-Sent Events) with the agent key. No
   * timeout applies once the response has started; cancel with `signal`. Non-2xx
   * answers throw {@link PersistoraApiError} like {@link request}.
   */
  async openStream(path: string, query: Record<string, string | number | undefined>, headers: Record<string, string>, signal?: AbortSignal): Promise<Response> {
    const url = new URL(this.baseUrl + path, this.baseUrl ? undefined : globalThis.location?.href);
    for (const [k, v] of Object.entries(query)) {
      if (v !== undefined) url.searchParams.set(k, String(v));
    }
    if (!this.#apiKey) throw new PersistoraError("this call needs an agent apiKey", "missing_credentials");
    let res: Response;
    try {
      const init: RequestInit = {
        method: "GET",
        headers: { accept: "text/event-stream", ...this.#headers, ...headers, authorization: `Bearer ${this.#apiKey}` },
        credentials: "same-origin",
        redirect: "error",
      };
      if (signal) init.signal = signal;
      res = await this.#fetch(url.toString(), init);
    } catch (e) {
      if (signal?.aborted) throw new PersistoraAbortError(signal.reason);
      throw new PersistoraNetworkError(e);
    }
    if (res.ok) return res;
    const text = await res.text().catch(() => "");
    let code = `http_${res.status}`;
    let message = text.slice(0, 500) || res.statusText;
    let body: unknown;
    try {
      body = JSON.parse(text);
      const err = (body as T.ErrorBody).error;
      if (err?.code) code = err.code;
      if (err?.message) message = err.message;
    } catch {
      // keep the raw status
    }
    throw new PersistoraApiError(res.status, code, message, res.headers.get("x-request-id") ?? undefined, body);
  }

  async #once<R>(req: InternalRequest): Promise<R> {
    const url = new URL(this.baseUrl + req.path, this.baseUrl ? undefined : globalThis.location?.href);
    for (const [k, v] of Object.entries(req.query ?? {})) {
      if (v !== undefined && v !== null) url.searchParams.set(k, String(v));
    }
    const headers: Record<string, string> = { accept: "application/json", ...this.#headers, ...(req.headers ?? {}) };
    const auth = req.auth ?? "agent";
    const credential = auth === "admin" ? this.#adminToken : auth === "agent" ? this.#apiKey : undefined;
    if (auth !== "none") {
      if (!credential) {
        throw new PersistoraError(
          auth === "admin" ? "this call needs an operator adminToken" : "this call needs an agent apiKey",
          "missing_credentials",
        );
      }
      headers.authorization = `Bearer ${credential}`;
    }
    let body: string | undefined;
    if (req.body !== undefined) {
      headers["content-type"] = "application/json";
      body = JSON.stringify(req.body);
    }

    const timeoutMs = req.timeoutMs ?? this.#timeoutMs;
    const controller = new AbortController();
    let timedOut = false;
    const timer =
      timeoutMs > 0
        ? setTimeout(() => {
            timedOut = true;
            controller.abort();
          }, timeoutMs)
        : undefined;
    const onAbort = () => controller.abort(req.signal?.reason);
    if (req.signal?.aborted) {
      clearTimeout(timer);
      throw new PersistoraAbortError(req.signal.reason);
    }
    req.signal?.addEventListener("abort", onAbort, { once: true });

    let res: Response;
    try {
      // The API never redirects; refusing redirects keeps the key from being re-sent to
      // whatever host a redirect names (the Python SDK does the same).
      const init: RequestInit = {
        method: req.method,
        headers,
        signal: controller.signal,
        credentials: "same-origin",
        redirect: "error",
      };
      if (body !== undefined) init.body = body;
      res = await this.#fetch(url.toString(), init);
    } catch (e) {
      clearTimeout(timer);
      req.signal?.removeEventListener("abort", onAbort);
      if (timedOut) throw new PersistoraTimeoutError(timeoutMs);
      if (req.signal?.aborted) throw new PersistoraAbortError(req.signal.reason);
      throw new PersistoraNetworkError(e);
    }

    try {
      const text = await res.text();
      const requestId = res.headers.get("x-request-id") ?? undefined;
      if (res.ok || req.okStatuses?.includes(res.status)) {
        if (!text) return undefined as R;
        try {
          return JSON.parse(text) as R;
        } catch (e) {
          throw new PersistoraError("server returned invalid JSON", "invalid_response", res.status, requestId, { cause: e });
        }
      }
      let code = `http_${res.status}`;
      let message = text.slice(0, 500) || res.statusText;
      let body: unknown;
      try {
        body = JSON.parse(text);
        const err = (body as T.ErrorBody).error;
        if (err?.code) code = err.code;
        if (err?.message) message = err.message;
      } catch {
        // Not an ErrorBody (e.g. a proxy error page): keep the raw status.
      }
      const error = new PersistoraApiError(res.status, code, message, requestId, body);
      if (RETRY_STATUSES.has(res.status)) throw new RetryableStatus(error, parseRetryAfter(res.headers.get("retry-after")));
      throw error;
    } catch (e) {
      if (timedOut) throw new PersistoraTimeoutError(timeoutMs);
      if (req.signal?.aborted) throw new PersistoraAbortError(req.signal.reason);
      throw e;
    } finally {
      clearTimeout(timer);
      req.signal?.removeEventListener("abort", onAbort);
    }
  }
}

class RetryableStatus extends Error {
  constructor(
    readonly error: PersistoraApiError,
    readonly retryAfterMs: number | undefined,
  ) {
    super(error.message);
  }
}

function parseRetryAfter(v: string | null): number | undefined {
  if (!v) return undefined;
  const s = Number(v);
  if (Number.isFinite(s)) return Math.min(Math.max(s, 0) * 1000, 10_000);
  return undefined;
}

function backoff(base: number, attempt: number): number {
  return Math.random() * base * 2 ** (attempt - 1);
}

function sleep(ms: number, signal?: AbortSignal): Promise<void> {
  return new Promise((resolve, reject) => {
    if (signal?.aborted) return reject(new PersistoraAbortError(signal.reason));
    const t = setTimeout(() => {
      signal?.removeEventListener("abort", onAbort);
      resolve();
    }, ms);
    const onAbort = () => {
      clearTimeout(t);
      reject(new PersistoraAbortError(signal?.reason));
    };
    signal?.addEventListener("abort", onAbort, { once: true });
  });
}

const id = (v: string) => encodeURIComponent(v);

function isBatchResponse(v: unknown): v is T.BatchCreateMemoriesResponse {
  return typeof v === "object" && v !== null && Array.isArray((v as { results?: unknown }).results);
}

/** Memory CRUD, search, history and intelligence operations. */
export class MemoriesApi {
  constructor(private readonly c: PersistoraClient) {}

  /** Create a memory. With `idempotency_key`, a retry returns the original result
   * (`status: "idempotent_replay"`), so only then is the request retried automatically. */
  create(req: T.CreateMemoryRequest, opts?: RequestOptions): Promise<T.CreateMemoryResponse> {
    return this.c.request({ ...opts, method: "POST", path: "/v1/memories", body: req, retry: Boolean(req.idempotency_key) });
  }

  /** Create up to the server's `max_batch_items` (default 500) memories in one request and
   * one transaction. Each item has the semantics of `create` (put `idempotency_key` in the
   * item). A rejected atomic batch (HTTP 400/409, nothing written) resolves with
   * `committed: false` and per-item errors; other errors reject. Retried automatically
   * only when every item has an `idempotency_key`. */
  async createBatch(req: T.BatchCreateMemoriesRequest, opts?: RequestOptions): Promise<T.BatchCreateMemoriesResponse> {
    const retry = req.memories.length > 0 && req.memories.every((m) => Boolean(m.idempotency_key));
    try {
      return await this.c.request({ ...opts, method: "POST", path: "/v1/memories/batch", body: req, retry });
    } catch (e) {
      if (e instanceof PersistoraApiError && (e.status === 400 || e.status === 409) && isBatchResponse(e.body)) {
        return e.body;
      }
      throw e;
    }
  }

  /** Current state, or the state recorded at `asOf` (transaction time). 404 if missing OR unreadable. */
  get(memoryId: string, params: { asOf?: string | Date; includeEmbedding?: boolean } = {}, opts?: RequestOptions): Promise<T.Memory> {
    return this.c.request({
      ...opts,
      method: "GET",
      path: `/v1/memories/${id(memoryId)}`,
      query: { as_of: toIso(params.asOf), include_embedding: params.includeEmbedding },
      retry: true,
    });
  }

  /** Partial update; use `expected_version` for optimistic concurrency (409 `version_conflict`). */
  update(memoryId: string, patch: T.UpdateMemoryRequest, opts?: RequestOptions): Promise<T.Memory> {
    return this.c.request({ ...opts, method: "PATCH", path: `/v1/memories/${id(memoryId)}`, body: patch });
  }

  /** Soft delete (history kept), or `purge: true` (admin role) to remove the memory and its history. */
  delete(memoryId: string, params: { purge?: boolean } = {}, opts?: RequestOptions): Promise<T.DeleteMemoryResponse> {
    return this.c.request({
      ...opts,
      method: "DELETE",
      path: `/v1/memories/${id(memoryId)}`,
      query: { purge: params.purge || undefined },
    });
  }

  /** Hybrid (keyword + vector + filters) search; read-only, so it is retried when safe. */
  search(req: T.SearchRequest, opts?: RequestOptions): Promise<T.SearchResponse> {
    return this.c.request({ ...opts, method: "POST", path: "/v1/memories/search", body: req, retry: true });
  }

  /** One page of the caller's readable, live memories, newest first. Filters only narrow
   * what the caller can already read; embeddings are omitted. */
  list(params: ListMemoriesParams = {}, opts?: RequestOptions): Promise<T.ListMemoriesResponse> {
    return this.c.request({
      ...opts,
      method: "GET",
      path: "/v1/memories",
      query: {
        limit: params.limit,
        cursor: params.cursor,
        memory_type: params.memoryType,
        owner: params.owner,
        has_fact: params.hasFact,
        fact_entity: params.factEntity,
        fact_attribute: params.factAttribute,
      },
      retry: true,
    });
  }

  /** Every readable, live memory matching `params`, page by page (newest first). */
  async *iterate(params: Omit<ListMemoriesParams, "cursor" | "limit"> & { pageSize?: number } = {}, opts?: RequestOptions): AsyncGenerator<T.Memory> {
    const { pageSize, ...filters } = params;
    let cursor: string | undefined;
    for (;;) {
      const page = await this.list({ ...filters, limit: pageSize ?? 100, cursor }, opts);
      yield* page.memories;
      if (!page.next_cursor) return;
      cursor = page.next_cursor;
    }
  }

  /**
   * The current segments of a memory stored with `segmentation`, in order (404 if the
   * memory is not readable). `current` is false when its segments were cut from older
   * content; such segments are never retrieved.
   */
  listSegments(memoryId: string, opts?: RequestOptions): Promise<T.ListSegmentsResponse> {
    return this.c.request({
      ...opts,
      method: "GET",
      path: `/v1/memories/${id(memoryId)}/segments`,
      retry: true,
    });
  }

  /** One page of the version history (ascending). */
  listVersions(
    memoryId: string,
    params: { limit?: number; afterVersion?: number } = {},
    opts?: RequestOptions,
  ): Promise<T.ListVersionsResponse> {
    return this.c.request({
      ...opts,
      method: "GET",
      path: `/v1/memories/${id(memoryId)}/versions`,
      query: { limit: params.limit, after_version: params.afterVersion },
      retry: true,
    });
  }

  /** Every version the caller may read, page by page. */
  async *iterateVersions(memoryId: string, params: { pageSize?: number } = {}, opts?: RequestOptions): AsyncGenerator<T.MemoryVersion> {
    let after: number | undefined;
    for (;;) {
      const page = await this.listVersions(memoryId, { limit: params.pageSize ?? 100, afterVersion: after }, opts);
      yield* page.versions;
      if (page.next_after_version == null) return;
      after = page.next_after_version;
    }
  }

  /** Deterministic conflict check on structured facts (read-only). */
  detectConflicts(req: T.DetectConflictsRequest, opts?: RequestOptions): Promise<T.DetectConflictsResponse> {
    return this.c.request({ ...opts, method: "POST", path: "/v1/memories/conflicts", body: req, retry: true });
  }

  /** Read-only consolidation proposals: readable memories stating the same fact with
   *  overlapping validity. Never writes; apply a proposal with `relate(source_id,
   *  { target_id, relation_type: "duplicate_of" })`. */
  consolidation(req: T.ConsolidationRequest = {}, opts?: RequestOptions): Promise<T.ConsolidationResponse> {
    return this.c.request({ ...opts, method: "POST", path: "/v1/memories/consolidation", body: req, retry: true });
  }

  /** Mark `memoryId` as superseded by `req.superseded_by` (transactional; history kept;
   * repeating it returns `status: "already_applied"`). Requires modify rights on `memoryId`. */
  supersede(memoryId: string, req: T.SupersedeRequest, opts?: RequestOptions): Promise<T.SupersedeResponse> {
    return this.c.request({ ...opts, method: "POST", path: `/v1/memories/${id(memoryId)}/supersede`, body: req });
  }

  /** Assert `memoryId --relation_type--> target_id` (idempotent; `created: false` if it existed). */
  relate(memoryId: string, req: T.CreateRelationRequest, opts?: RequestOptions): Promise<T.CreateRelationResponse> {
    return this.c.request({
      ...opts,
      method: "POST",
      path: `/v1/memories/${id(memoryId)}/relationships`,
      body: req,
      okStatuses: [200, 201],
    });
  }

  /** Bounded traversal around a memory; only memories the caller can read are returned or traversed. */
  relationships(
    memoryId: string,
    params: { depth?: number; types?: T.RelationType[]; limit?: number } = {},
    opts?: RequestOptions,
  ): Promise<T.RelationshipsResponse> {
    return this.c.request({
      ...opts,
      method: "GET",
      path: `/v1/memories/${id(memoryId)}/relationships`,
      query: { depth: params.depth, types: params.types?.join(","), limit: params.limit },
      retry: true,
    });
  }
}

/** Context compilation. */
export class ContextApi {
  constructor(private readonly c: PersistoraClient) {}

  /** Pack authorized, currently valid memories into a token budget (approximate counts). */
  compile(req: T.CompileContextRequest, opts?: RequestOptions): Promise<T.CompileContextResponse> {
    return this.c.request({ ...opts, method: "POST", path: "/v1/context/compile", body: req, retry: true });
  }
}

/** Agent identity and governance (most calls need the admin role). */
export class AgentsApi {
  constructor(private readonly c: PersistoraClient) {}

  /** The calling agent. */
  me(opts?: RequestOptions): Promise<T.Agent> {
    return this.c.request({ ...opts, method: "GET", path: "/v1/agents/me", retry: true });
  }

  /** Create an agent (admin). The returned `api_key` is shown once. Never retried. */
  create(req: T.CreateAgentRequest, opts?: RequestOptions): Promise<T.CreateAgentResponse> {
    return this.c.request({ ...opts, method: "POST", path: "/v1/agents", body: req });
  }

  /** One page of agents (admin), ordered by id. */
  list(params: { limit?: number; after?: string } = {}, opts?: RequestOptions): Promise<T.ListAgentsResponse> {
    return this.c.request({ ...opts, method: "GET", path: "/v1/agents", query: { limit: params.limit, after: params.after }, retry: true });
  }

  /** Every agent of the tenant (admin), page by page. */
  async *iterate(params: { pageSize?: number } = {}, opts?: RequestOptions): AsyncGenerator<T.Agent> {
    let after: string | undefined;
    for (;;) {
      const page = await this.list({ limit: params.pageSize ?? 100, after }, opts);
      yield* page.agents;
      if (!page.next_after) return;
      after = page.next_after;
    }
  }

  get(agentId: string, opts?: RequestOptions): Promise<T.Agent> {
    return this.c.request({ ...opts, method: "GET", path: `/v1/agents/${id(agentId)}`, retry: true });
  }

  /** Change role, limits or `disabled` (admin). The server refuses changes that would leave no usable admin. */
  update(agentId: string, req: T.UpdateAgentRequest, opts?: RequestOptions): Promise<T.Agent> {
    return this.c.request({ ...opts, method: "PATCH", path: `/v1/agents/${id(agentId)}`, body: req });
  }

  listKeys(agentId: string, opts?: RequestOptions): Promise<T.ListApiKeysResponse> {
    return this.c.request({ ...opts, method: "GET", path: `/v1/agents/${id(agentId)}/keys`, retry: true });
  }

  /** Issue a new key (shown once); by default revokes the agent's other keys. Never retried. */
  rotateKey(agentId: string, req: T.RotateApiKeyRequest = {}, opts?: RequestOptions): Promise<T.RotateApiKeyResponse> {
    return this.c.request({ ...opts, method: "POST", path: `/v1/agents/${id(agentId)}/keys`, body: req });
  }

  revokeKey(agentId: string, keyId: string, opts?: RequestOptions): Promise<T.ApiKeyInfo> {
    return this.c.request({ ...opts, method: "DELETE", path: `/v1/agents/${id(agentId)}/keys/${id(keyId)}` });
  }

  /** Bind an OIDC identity (issuer + subject) to an agent; the issuer must be configured on the server. */
  bindIdentity(agentId: string, req: T.CreateAgentIdentityRequest, opts?: RequestOptions): Promise<T.AgentIdentity> {
    return this.c.request({ ...opts, method: "POST", path: `/v1/agents/${id(agentId)}/identities`, body: req });
  }

  listIdentities(agentId: string, opts?: RequestOptions): Promise<T.ListAgentIdentitiesResponse> {
    return this.c.request({ ...opts, method: "GET", path: `/v1/agents/${id(agentId)}/identities`, retry: true });
  }

  /** Revoke an identity binding (idempotent); its tokens stop working at once. */
  revokeIdentity(agentId: string, identityId: string, opts?: RequestOptions): Promise<T.AgentIdentity> {
    return this.c.request({ ...opts, method: "DELETE", path: `/v1/agents/${id(agentId)}/identities/${id(identityId)}` });
  }
}

/** Read-only statistics and audit, limited to what the calling agent may read. */
export class InsightsApi {
  constructor(private readonly c: PersistoraClient) {}

  /** Counts over what the caller may read (tenant-wide for admins), in one snapshot. */
  stats(opts?: RequestOptions): Promise<T.StatsResponse> {
    return this.c.request({ ...opts, method: "GET", path: "/v1/stats", retry: true });
  }

  /** One page of audit events, newest first: the tenant's for admins, the caller's own otherwise. */
  audit(params: ListAuditParams = {}, opts?: RequestOptions): Promise<T.ListAuditResponse> {
    return this.c.request({
      ...opts,
      method: "GET",
      path: "/v1/audit",
      query: {
        limit: params.limit,
        before_id: params.beforeId,
        action: params.action,
        outcome: params.outcome,
        actor: params.actor,
        resource_id: params.resourceId,
      },
      retry: true,
    });
  }

  /** Every audit event matching `params`, page by page. */
  async *iterateAudit(params: Omit<ListAuditParams, "beforeId" | "limit"> & { pageSize?: number } = {}, opts?: RequestOptions): AsyncGenerator<T.AuditRecord> {
    const { pageSize, ...filters } = params;
    let beforeId: number | undefined;
    for (;;) {
      const page = await this.audit({ ...filters, limit: pageSize ?? 100, beforeId }, opts);
      yield* page.events;
      if (page.next_before_id == null) return;
      beforeId = page.next_before_id;
    }
  }
}

/** The read-only SQL interface (`POST /v1/query`, docs/SQL.md). */
export class QueryApi {
  constructor(private readonly c: PersistoraClient) {}

  /**
   * Run one `SELECT` from the documented subset over the virtual tables (`memories`,
   * `memory_versions`, `memory_relationships`, `memory_segments`, `agents`,
   * `audit_events`). Values for `$1`, `$2`, … go in `params`; never splice untrusted
   * values into `sql`. Read-only, so it is retried when safe.
   */
  run(sql: string, params: Array<string | number | boolean> = [], opts?: RequestOptions): Promise<T.QueryResponse> {
    return this.c.request({ ...opts, method: "POST", path: "/v1/query", body: { sql, params }, retry: true });
  }

  /** Like {@link run}, with each row as an object keyed by column name. */
  async objects(sql: string, params: Array<string | number | boolean> = [], opts?: RequestOptions): Promise<Array<Record<string, unknown>>> {
    const r = await this.run(sql, params, opts);
    return r.rows.map((row) => Object.fromEntries(r.columns.map((c, i) => [c.name, row[i]])));
  }
}

/**
 * Memory lifecycle (docs/LIFECYCLE.md): admin-managed policies, a read-only and
 * deterministic preview with reasons, and `apply`, which is a **dry run unless
 * `dryRun: false`** and re-checks every item under the caller's own rights.
 */
export class LifecycleApi {
  constructor(private readonly c: PersistoraClient) {}

  /** The tenant's policies (any agent may read them). */
  listPolicies(opts?: RequestOptions): Promise<T.ListLifecyclePoliciesResponse> {
    return this.c.request({ ...opts, method: "GET", path: "/v1/lifecycle/policies", retry: true });
  }

  /** Create a policy (admin role). */
  createPolicy(body: T.CreateLifecyclePolicyRequest, opts?: RequestOptions): Promise<T.LifecyclePolicy> {
    return this.c.request({ ...opts, method: "POST", path: "/v1/lifecycle/policies", body });
  }

  /** Enable or disable a policy (admin role). */
  setEnabled(policyId: string, enabled: boolean, opts?: RequestOptions): Promise<T.LifecyclePolicy> {
    return this.c.request({ ...opts, method: "PATCH", path: `/v1/lifecycle/policies/${id(policyId)}`, body: { enabled } });
  }

  /** Delete a policy (admin role). */
  async deletePolicy(policyId: string, opts?: RequestOptions): Promise<void> {
    await this.c.request<undefined>({ ...opts, method: "DELETE", path: `/v1/lifecycle/policies/${id(policyId)}` });
  }

  /** Recommendations with reasons. Read-only, so it is retried when safe. */
  preview(body: T.LifecyclePreviewRequest = {}, opts?: RequestOptions): Promise<T.LifecyclePreviewResponse> {
    return this.c.request({ ...opts, method: "POST", path: "/v1/lifecycle/preview", body, retry: true });
  }

  /**
   * Re-check and apply items (at most 100 per call). **Dry run unless
   * `dryRun: false`.** Never retried automatically: check the per-item outcomes.
   */
  apply(items: T.LifecycleApplyItem[], options: { dryRun?: boolean } = {}, opts?: RequestOptions): Promise<T.LifecycleApplyResponse> {
    return this.c.request({
      ...opts,
      method: "POST",
      path: "/v1/lifecycle/apply",
      body: { items, dry_run: options.dryRun ?? true },
    });
  }
}

/**
 * Memory snapshots (experimental, docs/SNAPSHOTS.md): durable, named sets of immutable
 * memory versions. Every read is authorized per item at read time, so a snapshot never
 * restores access that was revoked; purge always wins. Snapshots never change memory.
 */
export class SnapshotsApi {
  constructor(private readonly c: PersistoraClient) {}

  /** Capture the caller's readable live memories (writer or admin). */
  create(body: T.CreateSnapshotRequest, opts?: RequestOptions): Promise<T.Snapshot> {
    return this.c.request({ ...opts, method: "POST", path: "/v1/snapshots", body });
  }

  /** Snapshots the caller may open, newest first. */
  list(opts?: RequestOptions): Promise<T.ListSnapshotsResponse> {
    return this.c.request({ ...opts, method: "GET", path: "/v1/snapshots", retry: true });
  }

  /** Inspect one snapshot (with the number of items readable now). */
  get(snapshotId: string, opts?: RequestOptions): Promise<T.Snapshot> {
    return this.c.request({ ...opts, method: "GET", path: `/v1/snapshots/${id(snapshotId)}`, retry: true });
  }

  /** Delete a snapshot (creator or admin). Memories are untouched. */
  async delete(snapshotId: string, opts?: RequestOptions): Promise<void> {
    await this.c.request<undefined>({ ...opts, method: "DELETE", path: `/v1/snapshots/${id(snapshotId)}` });
  }

  /** One page of captured memories readable now (keyset by memory id). */
  memories(snapshotId: string, params: { limit?: number; cursor?: string } = {}, opts?: RequestOptions): Promise<T.ListSnapshotMemoriesResponse> {
    return this.c.request({
      ...opts,
      method: "GET",
      path: `/v1/snapshots/${id(snapshotId)}/memories`,
      query: { limit: params.limit, cursor: params.cursor },
      retry: true,
    });
  }

  /** One memory as captured. */
  memory(snapshotId: string, memoryId: string, opts?: RequestOptions): Promise<T.SnapshotMemory> {
    return this.c.request({ ...opts, method: "GET", path: `/v1/snapshots/${id(snapshotId)}/memories/${id(memoryId)}`, retry: true });
  }

  /** Hybrid search inside the snapshot (`as_of` and segment granularity are rejected). */
  search(snapshotId: string, body: T.SearchRequest, opts?: RequestOptions): Promise<T.SearchResponse> {
    return this.c.request({ ...opts, method: "POST", path: `/v1/snapshots/${id(snapshotId)}/search`, body, retry: true });
  }

  /** Compile context from the snapshot (`valid_at` defaults to the capture time). */
  context(snapshotId: string, body: T.CompileContextRequest, opts?: RequestOptions): Promise<T.CompileContextResponse> {
    return this.c.request({ ...opts, method: "POST", path: `/v1/snapshots/${id(snapshotId)}/context`, body, retry: true });
  }

  /** How authoritative memory differs from the snapshot (content-free). */
  diff(snapshotId: string, params: { limit?: number } = {}, opts?: RequestOptions): Promise<T.SnapshotDiffResponse> {
    return this.c.request({ ...opts, method: "GET", path: `/v1/snapshots/${id(snapshotId)}/diff`, query: { limit: params.limit }, retry: true });
  }
}

/**
 * Writable memory branches (experimental, docs/BRANCHES.md): a private copy-on-write
 * overlay on one snapshot. Branch changes never touch authoritative memory until an
 * explicit, token-checked `merge`; every read is authorized now, so a branch never
 * restores revoked access, and purge removes every change derived from the memory.
 */
export class BranchesApi {
  constructor(private readonly c: PersistoraClient) {}

  /** Create a branch of a snapshot the caller can open (writer or admin). */
  create(body: T.CreateBranchRequest, opts?: RequestOptions): Promise<T.Branch> {
    return this.c.request({ ...opts, method: "POST", path: "/v1/branches", body });
  }

  /** The caller's branches (every branch for admins), newest first. */
  list(opts?: RequestOptions): Promise<T.ListBranchesResponse> {
    return this.c.request({ ...opts, method: "GET", path: "/v1/branches", retry: true });
  }

  get(branchId: string, opts?: RequestOptions): Promise<T.Branch> {
    return this.c.request({ ...opts, method: "GET", path: `/v1/branches/${id(branchId)}`, retry: true });
  }

  /** Discard the branch and its unmerged changes. Authoritative memory is untouched. */
  async delete(branchId: string, opts?: RequestOptions): Promise<void> {
    await this.c.request<undefined>({ ...opts, method: "DELETE", path: `/v1/branches/${id(branchId)}` });
  }

  changes(branchId: string, opts?: RequestOptions): Promise<T.ListBranchChangesResponse> {
    return this.c.request({ ...opts, method: "GET", path: `/v1/branches/${id(branchId)}/changes`, retry: true });
  }

  /** Add (`kind: "add"`), override or hide. Writing again for a memory replaces its change. */
  writeChange(branchId: string, body: T.BranchChangeRequest, opts?: RequestOptions): Promise<T.BranchChange> {
    return this.c.request({ ...opts, method: "POST", path: `/v1/branches/${id(branchId)}/changes`, body });
  }

  /** Drop one unmerged change. */
  async revertChange(branchId: string, changeId: string, opts?: RequestOptions): Promise<void> {
    await this.c.request<undefined>({ ...opts, method: "DELETE", path: `/v1/branches/${id(branchId)}/changes/${id(changeId)}` });
  }

  /** One page of the branch view (captured, overridden and added memories readable now). */
  memories(branchId: string, params: { limit?: number; cursor?: string } = {}, opts?: RequestOptions): Promise<T.ListBranchMemoriesResponse> {
    return this.c.request({
      ...opts,
      method: "GET",
      path: `/v1/branches/${id(branchId)}/memories`,
      query: { limit: params.limit, cursor: params.cursor },
      retry: true,
    });
  }

  /** Hybrid search over the branch view. */
  search(branchId: string, body: T.SearchRequest, opts?: RequestOptions): Promise<T.SearchResponse> {
    return this.c.request({ ...opts, method: "POST", path: `/v1/branches/${id(branchId)}/search`, body, retry: true });
  }

  /** Compile context from the branch view. */
  context(branchId: string, body: T.CompileContextRequest, opts?: RequestOptions): Promise<T.CompileContextResponse> {
    return this.c.request({ ...opts, method: "POST", path: `/v1/branches/${id(branchId)}/context`, body, retry: true });
  }

  /** Three-way comparison: snapshot base, branch and current authoritative memory. */
  compare(branchId: string, opts?: RequestOptions): Promise<T.BranchCompareResponse> {
    return this.c.request({ ...opts, method: "GET", path: `/v1/branches/${id(branchId)}/compare`, retry: true });
  }

  /**
   * Apply approved changes in one transaction (all or nothing). Each item carries the
   * `token` from `compare`; if memory moved since, the merge fails with
   * `merge_token_mismatch` and nothing is written. Never retried automatically.
   */
  merge(branchId: string, body: T.MergeBranchRequest, opts?: RequestOptions): Promise<T.MergeBranchResponse> {
    return this.c.request({ ...opts, method: "POST", path: `/v1/branches/${id(branchId)}/merge`, body });
  }
}

/**
 * The change feed: committed, content-free events (memory created / updated / deleted
 * / expired / purged, relationship created) that this agent may read, in commit-safe
 * order, at least once. Deduplicate on `event.id`; resume with `cursor`.
 */
export class EventsApi {
  constructor(private readonly c: PersistoraClient) {}

  /** One page of events after `params.after` (a cursor, or `"now"`). */
  list(params: ListEventsParams = {}, opts?: RequestOptions): Promise<T.ListEventsResponse> {
    return this.c.request({
      ...opts,
      method: "GET",
      path: "/v1/events",
      query: eventQuery(params),
      retry: true,
    });
  }

  /**
   * Live events over Server-Sent Events, as an async iterator. The server ends each
   * stream after a while (and on shutdown); the iterator then reconnects with
   * `Last-Event-ID`, so no event is lost. Stop with `opts.signal` or by leaving the
   * `for await` loop. Throws {@link PersistoraApiError} for `cursor_expired`,
   * `unauthorized` and other non-transient errors.
   */
  async *stream(params: ListEventsParams = {}, opts: StreamOptions = {}): AsyncGenerator<T.MemoryEvent> {
    let lastId: string | undefined = params.after;
    let failures = 0;
    for (;;) {
      const headers: Record<string, string> = {};
      if (lastId && lastId !== "now") headers["last-event-id"] = lastId;
      let res: Response;
      try {
        res = await this.c.openStream("/v1/events/stream", { ...eventQuery(params), after: lastId }, headers, opts.signal);
      } catch (e) {
        if (opts.signal?.aborted) return;
        const transient = e instanceof PersistoraNetworkError || (e instanceof PersistoraApiError && (e.status === 502 || e.status === 503 || e.status === 504));
        if (!transient || ++failures > (opts.maxReconnects ?? 5)) throw e;
        await sleep(backoff(opts.reconnectDelayMs ?? 1000, failures), opts.signal).catch(() => undefined);
        continue;
      }
      failures = 0;
      for await (const msg of readSse(res, opts.signal)) {
        if (msg.id !== undefined) lastId = msg.id;
        if (msg.event === "error") {
          let code = "stream_error";
          try {
            code = (JSON.parse(msg.data) as { code?: string }).code ?? code;
          } catch {
            // keep the generic code
          }
          if (code === "unavailable" || code === "query_timeout") break;
          throw new PersistoraApiError(code === "cursor_expired" ? 410 : code === "unauthorized" ? 401 : 500, code, `event stream ended: ${code}`, undefined, undefined);
        }
        if (msg.event && msg.data) yield JSON.parse(msg.data) as T.MemoryEvent;
      }
      if (opts.signal?.aborted || opts.reconnect === false) return;
    }
  }
}

function eventQuery(p: ListEventsParams): Record<string, string | number | undefined> {
  return {
    after: p.after,
    limit: p.limit,
    memory_id: p.memoryId,
    types: p.types?.join(","),
  };
}

interface SseMessage {
  id?: string;
  event?: string;
  data: string;
}

/** Minimal `text/event-stream` parser (id, event, data; comments ignored). */
async function* readSse(res: Response, signal?: AbortSignal): AsyncGenerator<SseMessage> {
  if (!res.body) return;
  const reader = res.body.getReader();
  const decoder = new TextDecoder();
  let buf = "";
  let msg: SseMessage = { data: "" };
  let hasField = false;
  try {
    for (;;) {
      if (signal?.aborted) return;
      let chunk: ReadableStreamReadResult<Uint8Array>;
      try {
        chunk = await reader.read();
      } catch {
        return; // connection dropped or aborted: the caller reconnects or stops
      }
      if (chunk.done) return;
      buf += decoder.decode(chunk.value, { stream: true });
      let nl: number;
      while ((nl = buf.search(/\r\n|\n|\r/)) !== -1) {
        const line = buf.slice(0, nl);
        buf = buf.slice(nl + (buf.startsWith("\r\n", nl) ? 2 : 1));
        if (line === "") {
          if (hasField) yield msg;
          msg = { data: "" };
          hasField = false;
          continue;
        }
        if (line.startsWith(":")) continue;
        const colon = line.indexOf(":");
        const field = colon === -1 ? line : line.slice(0, colon);
        let value = colon === -1 ? "" : line.slice(colon + 1);
        if (value.startsWith(" ")) value = value.slice(1);
        if (field === "id") {
          msg.id = value;
          hasField = true;
        } else if (field === "event") {
          msg.event = value;
          hasField = true;
        } else if (field === "data") {
          msg.data = msg.data ? `${msg.data}\n${value}` : value;
          hasField = true;
        }
      }
    }
  } finally {
    reader.cancel().catch(() => undefined);
  }
}

/** Parameters of {@link EventsApi.list} and {@link EventsApi.stream}. */
export interface ListEventsParams {
  /** A cursor (`next_cursor`, or an event's `cursor`) or `"now"`; omitted = oldest retained. */
  after?: string;
  /** 1..=500 (default 100). */
  limit?: number;
  /** Only events about this memory. */
  memoryId?: string;
  /** Only these event types, e.g. `["memory.created", "memory.updated"]`. */
  types?: string[];
}

/** Options of {@link EventsApi.stream}. */
export interface StreamOptions {
  signal?: AbortSignal;
  /** Reconnect when the server ends the stream (default true). */
  reconnect?: boolean;
  /** Consecutive failed connection attempts before giving up (default 5). */
  maxReconnects?: number;
  /** Base delay between reconnection attempts in ms (default 1000, exponential). */
  reconnectDelayMs?: number;
}

/** Parameters of {@link MemoriesApi.list}. */
export interface ListMemoriesParams {
  /** 1..=100 (default 50). */
  limit?: number;
  /** `next_cursor` of the previous page. */
  cursor?: string;
  memoryType?: T.MemoryType;
  /** Owning agent id (still subject to visibility rules). */
  owner?: string;
  hasFact?: boolean;
  factEntity?: string;
  factAttribute?: string;
}

/** Parameters of {@link InsightsApi.audit}. */
export interface ListAuditParams {
  /** 1..=100 (default 50). */
  limit?: number;
  /** `next_before_id` of the previous page. */
  beforeId?: number;
  /** Exact action, e.g. `memory.create`. */
  action?: string;
  outcome?: T.AuditOutcome;
  /** Agent id that performed the action. */
  actor?: string;
  /** Memory or agent id the event is about. */
  resourceId?: string;
}

/** Operator endpoints (operator `adminToken`). */
export class AdminApi {
  constructor(private readonly c: PersistoraClient) {}

  /** Create a tenant and its first admin agent; the API key is returned once. Never retried. */
  createTenant(req: T.CreateTenantRequest, opts?: RequestOptions): Promise<T.CreateTenantResponse> {
    return this.c.request({ ...opts, method: "POST", path: "/v1/admin/tenants", body: req, auth: "admin" });
  }
}

function toIso(v: string | Date | undefined): string | undefined {
  if (v === undefined) return undefined;
  return v instanceof Date ? v.toISOString() : v;
}
