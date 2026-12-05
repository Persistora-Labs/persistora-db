// Session handling around revoked keys (docs/STUDIO.md, threat model):
// - rotating the signed-in agent's own keys revokes the key the session holds. The new
//   key must still reach the operator exactly once, on the lock screen, and no request
//   may go out with the revoked key;
// - a 401 from the live event stream (key revoked or agent disabled while streaming)
//   locks the session like every other 401;
// - 15 minutes without input lock the session and discard the key; input restarts the clock.
// The API is a fetch stub that accepts only the keys in `valid`. Keys are synthetic.
import type { Agent } from "@persistora-labs/sdk";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { MemoryRouter } from "react-router";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { App } from "../App";
import { IDLE_LOCK_MS, SessionProvider } from "../lib/session";

const OLD = "test-old-key-not-a-real-credential";
const NEW = "test-new-key-not-a-real-credential";
const AGENT = "01a238cf-b975-71b4-89a6-000000000001";
const TENANT = "01a238cf-b975-71b4-89a6-0000000000aa";
const KEY1 = "01a238cf-b975-71b4-89a6-0000000000d1";
const KEY2 = "01a238cf-b975-71b4-89a6-0000000000d2";
const PAST = new Date(Date.now() - 86_400_000).toISOString();
const NOW = new Date().toISOString();

const ME: Agent = {
  id: AGENT,
  tenant_id: TENANT,
  name: "studio-admin",
  role: "admin",
  rate_limit_per_minute: 600,
  query_timeout_ms: 5000,
  disabled: false,
  created_at: PAST,
};

let valid: Set<string>;
/** How the event stream answers: an HTTP 401, or an SSE `error` event after the stream opened. */
let streamMode: "http_401" | "sse_unauthorized";
let calls: { method: string; path: string; key: string | null }[];
let unexpected: string[];

function json(status: number, body: unknown): Response {
  const text = JSON.stringify(body);
  return {
    ok: status >= 200 && status < 300,
    status,
    statusText: String(status),
    headers: new Headers({ "content-type": "application/json" }),
    text: async () => text,
  } as unknown as Response;
}

const UNAUTHORIZED = { error: { code: "unauthorized", message: "invalid or revoked credentials" } };

const fetchStub = vi.fn(async (input: string, init?: RequestInit) => {
  const url = new URL(input);
  const method = init?.method ?? "GET";
  const key = new Headers(init?.headers).get("authorization")?.replace(/^Bearer /, "") ?? null;
  calls.push({ method, path: url.pathname, key });
  if (url.pathname === "/health") return json(200, { status: "ok", version: "test" });
  if (url.pathname === "/ready") return json(200, { status: "ready" });
  if (!key || !valid.has(key)) return json(401, UNAUTHORIZED);

  if (method === "GET" && url.pathname === "/v1/agents/me") return json(200, ME);
  if (method === "GET" && url.pathname === "/v1/agents") return json(200, { agents: [ME] });
  if (method === "GET" && url.pathname === `/v1/agents/${AGENT}/keys`) {
    return json(200, { keys: [{ id: KEY1, agent_id: AGENT, key_prefix: "cvx_0000aaaa", created_at: PAST, revoked_at: null }] });
  }
  if (method === "POST" && url.pathname === `/v1/agents/${AGENT}/keys`) {
    // Rotation with revoke_existing: every earlier key stops working at once.
    valid = new Set([NEW]);
    return json(200, {
      api_key: NEW,
      key: { id: KEY2, agent_id: AGENT, key_prefix: "cvx_0000bbbb", created_at: NOW, revoked_at: null },
      revoked_keys: 1,
    });
  }
  if (method === "GET" && url.pathname === "/v1/events/stream") {
    if (streamMode === "http_401") return json(401, UNAUTHORIZED);
    const body = new ReadableStream<Uint8Array>({
      start(c) {
        c.enqueue(new TextEncoder().encode(`event: error\ndata: {"code":"unauthorized"}\n\n`));
        c.close();
      },
    });
    return { ok: true, status: 200, statusText: "OK", headers: new Headers({ "content-type": "text/event-stream" }), body } as unknown as Response;
  }
  unexpected.push(`${method} ${url.pathname}`);
  return json(404, { error: { code: "not_found", message: "not found" } });
});

beforeEach(() => {
  valid = new Set([OLD]);
  streamMode = "http_401";
  calls = [];
  unexpected = [];
  vi.stubGlobal("fetch", fetchStub);
});

afterEach(() => {
  cleanup();
  fetchStub.mockClear();
  expect(unexpected).toEqual([]);
});

function renderAt(path: string) {
  const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false }, mutations: { retry: false } } });
  render(
    <QueryClientProvider client={queryClient}>
      <SessionProvider>
        <MemoryRouter initialEntries={[path]}>
          <App />
        </MemoryRouter>
      </SessionProvider>
    </QueryClientProvider>,
  );
  fireEvent.change(screen.getByLabelText("Agent API key"), { target: { value: OLD } });
  fireEvent.click(screen.getByRole("button", { name: "Sign in" }));
}

async function signedInAt(path: string) {
  renderAt(path);
  await screen.findByTestId("whoami");
}

/** The key never reaches browser storage, cookies or the URL. The storage bans in
 * eslint.config.js guard writes in Studio code; these reads check that none happened. */
function assertNotPersisted(key: string) {
  // eslint-disable-next-line no-restricted-globals -- read-only check that nothing was stored
  expect(localStorage.length).toBe(0);
  // eslint-disable-next-line no-restricted-globals -- read-only check that nothing was stored
  expect(sessionStorage.length).toBe(0);
  // eslint-disable-next-line no-restricted-properties -- read-only check that no cookie was set
  expect(document.cookie).not.toContain(key);
  expect(window.location.href).not.toContain(key);
}

async function rotateOwnKeys() {
  await signedInAt("/agents");
  fireEvent.click(await screen.findByRole("button", { name: `Manage ${ME.name}` }));
  fireEvent.click(await screen.findByRole("button", { name: "Rotate" }));
  const dialog = await screen.findByRole("dialog");
  expect(dialog.textContent).toContain("lock screen shows the new key once");
  fireEvent.click(within(dialog).getByRole("button", { name: "Rotate" }));
  return screen.findByTestId("one-time-key");
}

describe("self-rotation: the revoked session key is replaced, not lost", () => {
  it("locks, shows the new key once on the lock screen, and signs in with it", async () => {
    const shown = await rotateOwnKeys();
    // Locked with the rotation reason, the sign-in form is back, and the new key is shown.
    expect(screen.getByRole("status").textContent).toContain("keys were rotated");
    expect(screen.getByLabelText("Agent API key")).toBeTruthy();
    expect((within(shown).getByLabelText("New API key") as HTMLInputElement).value).toBe(NEW);
    // Nothing went out with the revoked key after the rotation (a refetch with it would
    // get 401 and lock with "rejected", discarding the only copy of the new key).
    const rotation = calls.findIndex((c) => c.method === "POST" && c.path === `/v1/agents/${AGENT}/keys`);
    expect(rotation).toBeGreaterThan(-1);
    expect(calls.slice(rotation + 1).filter((c) => c.key === OLD)).toEqual([]);
    assertNotPersisted(NEW);

    fireEvent.click(screen.getByRole("button", { name: "Sign in with the new key" }));
    await screen.findByTestId("whoami");
    expect(calls.filter((c) => c.path === "/v1/agents/me").at(-1)?.key).toBe(NEW);
    assertNotPersisted(NEW);

    // Used once, the key is gone: locking again does not show it.
    fireEvent.click(screen.getByRole("button", { name: "Lock" }));
    await screen.findByLabelText("Agent API key");
    expect(screen.queryByTestId("one-time-key")).toBeNull();
    expect(document.body.innerHTML).not.toContain(NEW);
  });

  it("dismissing the shown key discards it", async () => {
    const shown = await rotateOwnKeys();
    fireEvent.click(within(shown).getByRole("button", { name: "Done" }));
    await waitFor(() => expect(screen.queryByTestId("one-time-key")).toBeNull());
    expect(screen.queryByRole("button", { name: "Sign in with the new key" })).toBeNull();
    expect(document.body.innerHTML).not.toContain(NEW);
    assertNotPersisted(NEW);
  });
});

describe("event monitor: a 401 from the stream locks the session", () => {
  for (const mode of ["http_401", "sse_unauthorized"] as const) {
    it(`locks with "rejected" on ${mode}`, async () => {
      streamMode = mode;
      await signedInAt("/events");
      fireEvent.click(await screen.findByRole("button", { name: "Start" }));
      await screen.findByLabelText("Agent API key");
      expect(screen.getByRole("status").textContent).toContain("The server rejected the key");
      expect(screen.queryByTestId("whoami")).toBeNull();
      expect(calls.some((c) => c.path === "/v1/events/stream")).toBe(true);
    });
  }
});

describe("idle lock: 15 minutes without input", () => {
  afterEach(() => {
    vi.useRealTimers();
  });

  it("locks and discards the key; any input restarts the clock", async () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    renderAt("/agents");
    await vi.waitFor(() => screen.getByTestId("whoami")); // advances the fake clock while it waits
    // The sign-in commit happened outside act(), so React runs its effects (which arm the
    // idle timer) on its own scheduler (setImmediate, not faked here): let it run first.
    const { setImmediate: nextMacrotask } = globalThis as unknown as { setImmediate(cb: () => void): void }; // Node's
    await act(async () => {
      for (let i = 0; i < 3; i++) await new Promise<void>((resolve) => nextMacrotask(resolve));
    });
    const advance = (ms: number) =>
      act(() => {
        vi.advanceTimersByTime(ms);
      });
    advance(IDLE_LOCK_MS - 1_000);
    expect(screen.queryByTestId("whoami")).not.toBeNull();
    fireEvent.keyDown(window, { key: "Tab" }); // input: the 15 minutes start again
    advance(IDLE_LOCK_MS - 1_000);
    expect(screen.queryByTestId("whoami")).not.toBeNull();
    advance(2_000);
    expect(screen.queryByTestId("whoami")).toBeNull();
    expect((screen.getByLabelText("Agent API key") as HTMLInputElement).value).toBe("");
    expect(screen.getByRole("status").textContent).toContain(`Locked after ${IDLE_LOCK_MS / 60_000} minutes without activity`);
    assertNotPersisted(OLD);
  });
});
