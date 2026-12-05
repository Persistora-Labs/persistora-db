// First-run onboarding defects found by the Phase 4 rehearsal (docs/QUICKSTART.md):
// - when Studio's proxy cannot reach the API (it answers 502/503/504 with its own HTML
//   page, or nothing answers at all), sign-in showed the proxy's raw HTML as the error;
//   it must say what is wrong and what to check, and keep the server's status visible;
// - a structured fact with one or two of entity/attribute/value filled in was silently
//   dropped, so the memory was created WITHOUT a fact and conflict detection never saw
//   it. Nothing may be sent until the fact is complete or empty.
// The API is a fetch stub. Keys are synthetic.
import { type Agent, type Memory, PersistoraApiError, PersistoraNetworkError, PersistoraTimeoutError } from "@persistora-labs/sdk";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { MemoryRouter } from "react-router";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { App } from "../App";
import { errorMessage } from "../components/ui";
import { SessionProvider } from "../lib/session";

const KEY = "test-key-not-a-real-credential";
const AGENT = "01a238cf-b975-71b4-89a6-000000000001";
const TENANT = "01a238cf-b975-71b4-89a6-0000000000aa";
const M1 = "01a238cf-b975-71b4-89a6-0000000000b1";
const NOW = new Date().toISOString();

const ME: Agent = {
  id: AGENT,
  tenant_id: TENANT,
  name: "support-agent",
  role: "writer",
  rate_limit_per_minute: 600,
  query_timeout_ms: 5000,
  disabled: false,
  created_at: NOW,
};

// What nginx answers when the upstream API is down (the body is HTML, not an ErrorBody).
// The rehearsal saw 504 (the stopped container's address no longer answered); 502 is
// the answer when the connection is refused.
const proxyPage = (status: number, text: string) =>
  `<html>\r\n<head><title>${status} ${text}</title></head>\r\n<body>\r\n<center><h1>${status} ${text}</h1></center>\r\n<hr><center>nginx</center>\r\n</body>\r\n</html>\r\n`;

function respond(status: number, text: string, contentType = "application/json"): Response {
  return {
    ok: status >= 200 && status < 300,
    status,
    statusText: String(status),
    headers: new Headers({ "content-type": contentType }),
    text: async () => text,
  } as unknown as Response;
}
const json = (status: number, body: unknown) => respond(status, JSON.stringify(body));

let mode: "ok" | "proxy_502" | "proxy_504" | "unreachable";
let created: unknown[];
let unexpected: string[];

const fetchStub = vi.fn(async (input: string, init?: RequestInit) => {
  const url = new URL(input);
  const method = init?.method ?? "GET";
  if (mode === "unreachable") throw new TypeError("Failed to fetch");
  if (mode === "proxy_502") return respond(502, proxyPage(502, "Bad Gateway"), "text/html");
  if (mode === "proxy_504") return respond(504, proxyPage(504, "Gateway Time-out"), "text/html");
  if (method === "GET" && url.pathname === "/v1/agents/me") return json(200, ME);
  if (method === "GET" && url.pathname === "/v1/memories") return json(200, { memories: [], next_cursor: null });
  if (method === "POST" && url.pathname === "/v1/memories") {
    const req = JSON.parse(String(init?.body)) as Record<string, unknown>;
    created.push(req);
    const memory = {
      id: M1,
      tenant_id: TENANT,
      agent_id: AGENT,
      memory_type: req.memory_type,
      content: req.content,
      metadata: {},
      provenance: {},
      confidence: 1,
      importance: 0.5,
      visibility: req.visibility,
      valid_from: NOW,
      valid_to: null,
      created_at: NOW,
      updated_at: NOW,
      version: 1,
      fact: req.fact ?? null,
    } as unknown as Memory;
    return json(201, { memory, status: "created" });
  }
  if (method === "GET" && url.pathname === `/v1/memories/${M1}`) return json(404, { error: { code: "not_found", message: "not found" } });
  if (method === "GET" && url.pathname.startsWith(`/v1/memories/${M1}/`)) return json(404, { error: { code: "not_found", message: "not found" } });
  unexpected.push(`${method} ${url.pathname}`);
  return json(404, { error: { code: "not_found", message: "not found" } });
});

beforeEach(() => {
  mode = "ok";
  created = [];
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
}

function submitKey() {
  fireEvent.change(screen.getByLabelText("Agent API key"), { target: { value: KEY } });
  fireEvent.click(screen.getByRole("button", { name: "Sign in" }));
}

describe("sign-in when the API cannot be reached", () => {
  for (const [m, status, text] of [["proxy_502", 502, "Bad Gateway"], ["proxy_504", 504, "Gateway Time-out"]] as const) {
    it(`explains a proxy error page (${status}) instead of showing its HTML`, async () => {
      mode = m;
      renderAt("/");
      submitKey();
      const alert = await screen.findByRole("alert", {}, { timeout: 10_000 });
      expect(alert.textContent).toContain("Studio could not reach the Persistora API");
      expect(alert.textContent).toContain(`HTTP ${status}`);
      expect(alert.textContent).not.toContain("<html");
      expect(alert.textContent).not.toContain(text);
      expect(screen.queryByTestId("whoami")).toBeNull();
    }, 15_000);
  }

  it("explains when nothing answers at all", async () => {
    mode = "unreachable";
    renderAt("/");
    submitKey();
    const alert = await screen.findByRole("alert", {}, { timeout: 10_000 });
    expect(alert.textContent).toContain("No answer from Studio's server");
    expect(screen.queryByTestId("whoami")).toBeNull();
  }, 15_000);
});

describe("new memory: a structured fact is complete or absent, never dropped", () => {
  async function openNewMemory() {
    renderAt("/memories");
    submitKey();
    await screen.findByTestId("whoami");
    fireEvent.click(await screen.findByRole("button", { name: "New memory" }));
    return screen.findByRole("dialog");
  }

  it("refuses a partial fact and sends nothing", async () => {
    const dialog = await openNewMemory();
    fireEvent.change(within(dialog).getByLabelText("Content"), { target: { value: "Globex is on the premium support tier." } });
    fireEvent.change(within(dialog).getByLabelText("Entity"), { target: { value: "customer:globex" } });
    fireEvent.change(within(dialog).getByLabelText("Attribute"), { target: { value: "support_tier" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Create memory" }));
    const alert = await within(dialog).findByRole("alert");
    expect(alert.textContent).toContain("entity, attribute and value");
    expect(within(dialog).getByLabelText("Value").getAttribute("aria-invalid")).toBe("true");
    expect(created).toEqual([]);
    expect(screen.getByRole("dialog")).toBeTruthy();
  });

  it("sends a complete fact", async () => {
    const dialog = await openNewMemory();
    fireEvent.change(within(dialog).getByLabelText("Content"), { target: { value: "Globex is on the premium support tier." } });
    fireEvent.change(within(dialog).getByLabelText("Entity"), { target: { value: "customer:globex" } });
    fireEvent.change(within(dialog).getByLabelText("Attribute"), { target: { value: "support_tier" } });
    fireEvent.change(within(dialog).getByLabelText("Value"), { target: { value: "premium" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Create memory" }));
    await waitFor(() => expect(created).toHaveLength(1));
    expect(created[0]).toMatchObject({ fact: { entity: "customer:globex", attribute: "support_tier", value: "premium" } });
  });
});

describe("errorMessage", () => {
  it("keeps the server's own message and explains everything else", () => {
    expect(errorMessage(new PersistoraApiError(503, "unavailable", "database unavailable"))).toBe("database unavailable");
    expect(errorMessage(new PersistoraApiError(409, "version_conflict", "expected version 1, found 2"))).toBe("expected version 1, found 2");
    expect(errorMessage(new PersistoraApiError(413, "http_413", "<html>413</html>"))).not.toContain("<html");
    // Studio signs in with a 15 s per-request timeout; with the API container stopped the
    // proxy waits longer than that, so this is what an evaluator sees first.
    expect(errorMessage(new PersistoraTimeoutError(15_000))).toContain("No answer in time");
    expect(errorMessage(new PersistoraNetworkError(new TypeError("Failed to fetch")))).toContain("No answer from Studio's server");
    expect(errorMessage(null)).toBe("Unexpected error");
  });
});
