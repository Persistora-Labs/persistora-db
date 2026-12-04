/** Base class of every error thrown by the SDK. `code` is stable and machine-readable. */
export class PersistoraError extends Error {
  /** Server error code (e.g. `not_found`, `version_conflict`) or an SDK code
   * (`timeout`, `aborted`, `network_error`, `invalid_response`). */
  readonly code: string;
  /** HTTP status, when the server answered. */
  readonly status: number | undefined;
  /** The server's request id (`x-request-id`), useful in bug reports and audit lookups. */
  readonly requestId: string | undefined;

  constructor(message: string, code: string, status?: number, requestId?: string, options?: { cause?: unknown }) {
    super(message, options);
    this.name = "PersistoraError";
    this.code = code;
    this.status = status;
    this.requestId = requestId;
  }
}

/** The server answered with an error status (4xx/5xx) and an `ErrorBody`. */
export class PersistoraApiError extends PersistoraError {
  /** The parsed JSON error body (e.g. per-item results of a rejected batch), if any. */
  readonly body?: unknown;

  constructor(status: number, code: string, message: string, requestId?: string, body?: unknown) {
    super(message, code, status, requestId);
    this.name = "PersistoraApiError";
    this.body = body;
  }

  /** 404: the resource does not exist OR the caller may not read it (never distinguished). */
  get isNotFound(): boolean {
    return this.status === 404;
  }
  /** 409: a conflict the caller can resolve (version, idempotency, supersession). */
  get isConflict(): boolean {
    return this.status === 409;
  }
}

/** The request did not complete within its timeout. Not retried automatically. */
export class PersistoraTimeoutError extends PersistoraError {
  constructor(timeoutMs: number) {
    super(`request timed out after ${timeoutMs} ms`, "timeout");
    this.name = "PersistoraTimeoutError";
  }
}

/** The caller aborted the request through its `AbortSignal`. */
export class PersistoraAbortError extends PersistoraError {
  constructor(cause?: unknown) {
    super("request aborted", "aborted", undefined, undefined, { cause });
    this.name = "PersistoraAbortError";
  }
}

/** No HTTP response (DNS, connection refused, TLS failure, CORS rejection in browsers). */
export class PersistoraNetworkError extends PersistoraError {
  constructor(cause: unknown) {
    super(`network error: ${cause instanceof Error ? cause.message : String(cause)}`, "network_error", undefined, undefined, {
      cause,
    });
    this.name = "PersistoraNetworkError";
  }
}
