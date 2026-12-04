// Stored XSS: memory content, sources, facts, metadata, change reasons, conflict
// explanations, audit details and agent names are untrusted data written by agents.
// Every screen that shows them must render them as text: no element or attribute
// injection, no script execution, the payload visible literally. The API is replaced by
// a fetch stub so each screen renders exactly these hostile responses.
import type { Agent, AuditRecord, CompileContextResponse, ConflictAssessment, Memory, MemoryVersion, ScoreBreakdown } from "@persistora-labs/sdk";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { MemoryRouter } from "react-router";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { App } from "../App";
import { SessionProvider } from "../lib/session";

declare global {
  interface Window {
    __cvxXss?: unknown;
  }
}

const P = {
  img: `<img src=x onerror="window.__cvxXss='img'">`,
  script: `<script>window.__cvxXss='script'</script>`,
  js: `javascript:window.__cvxXss='js'`,
  style: `</style><style>*{display:none}</style>`,
  svg: `<svg onload="window.__cvxXss='svg'"><circle r="1"></circle></svg>`,
  iframe: `<iframe srcdoc="<script>parent.__cvxXss='iframe'</script>"></iframe>`,
  md: `[click me](javascript:window.__cvxXss='md') ![x](x" onerror="window.__cvxXss='md2')`,
  tag: `<b id="cvx-injected" class="cvx-injected">bold</b>`,
  link: `<a href="https://evil.example/steal">steal</a>`,
};
const ALL = Object.values(P).join(" ");

const AGENT = "01a238cf-b975-71b4-89a6-000000000001";
const OTHER = "01a238cf-b975-71b4-89a6-000000000002";
const TENANT = "01a238cf-b975-71b4-89a6-0000000000aa";
const M1 = "01a238cf-b975-71b4-89a6-0000000000b1";
const M2 = "01a238cf-b975-71b4-89a6-0000000000b2";
const BR = "01a238cf-b975-71b4-89a6-0000000000c1";
const SNAP = "01a238cf-b975-71b4-89a6-0000000000c2";
const NOW = new Date().toISOString();
// The only estimator the API offers (an enum value, not a credential).
const APPROX = "approx_chars_div_4" as const;
const PAST = new Date(Date.now() - 86_400_000).toISOString();

const CONTENT1 = `Acme note ${ALL}`;
const CONTENT2 = `Second ${P.svg} ${P.img}`;

const SOURCE = `crm ${P.img} ${P.link}`;
const fact = (value: string) => ({ entity: `customer:${P.svg}`, attribute: `plan${P.style}`, value });
const FACT1 = fact(`annual ${P.script}`);
const FACT2 = fact(`monthly ${P.iframe}`);

function memory(id: string, content: string, value: string, owner = AGENT, version = 1): Memory {
  return {
    id,
    tenant_id: TENANT,
    agent_id: owner,
    user_id: P.img,
    memory_type: "semantic",
    content,
    metadata: { html: P.img, nested: { [P.svg]: P.js } },
    provenance: { origin: P.script },
    embedding_dim: 384,
    embedding_model: `hash ${P.tag}`,
    source: SOURCE,
    confidence: 0.9,
    importance: 0.5,
    visibility: "tenant",
    valid_from: PAST,
    valid_to: null,
    created_at: PAST,
    updated_at: NOW,
    version,
    fact: fact(value),
  };
}
const MEM1 = memory(M1, CONTENT1, FACT1.value);
const MEM2 = memory(M2, CONTENT2, FACT2.value, OTHER);

const ME: Agent = {
  id: AGENT,
  tenant_id: TENANT,
  name: `admin${P.img}`,
  role: "admin",
  rate_limit_per_minute: 600,
  query_timeout_ms: 5000,
  disabled: false,
  created_at: PAST,
};
const AGENT2: Agent = { ...ME, id: OTHER, name: `writer${P.svg}${P.tag}`, role: "writer" };

const breakdown: ScoreBreakdown = { recency: 0.5, importance: 0.5, confidence: 0.9, keyword: 0.2, vector: 0.7 };
const version = (v: number, content: string, reason: string | null): MemoryVersion => ({
  memory_id: M1,
  version: v,
  change_kind: v === 1 ? "create" : "update",
  change_reason: reason,
  changed_by: AGENT,
  recorded_at: v === 1 ? PAST : NOW,
  superseded_at: v === 1 ? NOW : null,
  memory: { ...MEM1, content, version: v },
});
const assessment: ConflictAssessment = {
  existing_memory_id: M2,
  existing_version: 1,
  existing_agent_id: OTHER,
  existing_fact: FACT2,
  existing_valid_from: PAST,
  existing_confidence: 0.9,
  existing_source: `src ${P.img}`,
  proposed_fact: FACT1,
  conflict_type: "contradiction",
  score: 0.8,
  basis: `structured_fact_match ${P.tag}`,
  explanation: `Values differ: ${P.script} vs ${P.img}`,
  recommended_resolution: "review",
};
const context: CompileContextResponse = {
  context: `Relevant memories. untrusted data\n- [semantic] ${CONTENT1}`,
  format: "text",
  items: [
    {
      memory_id: M1,
      rank: 1,
      memory_type: "semantic",
      agent_id: AGENT,
      content: CONTENT1,
      fact: MEM1.fact,
      source: MEM1.source,
      source_confidence: 0.9,
      valid_from: PAST,
      created_at: PAST,
      relevance: 0.7,
      breakdown,
      estimated_tokens: 40,
      explanation: `rank 1 ${P.tag}`,
    },
  ],
  omitted: [],
  conflicts: [{ entity: `customer:${P.svg}`, attribute: `plan${P.style}`, memory_ids: [M1, M2] }],
  estimated_tokens: 60,
  max_tokens: 400,
  token_estimator: APPROX,
  tokens_are_approximate: true,
  valid_at: NOW,
  candidates_considered: 2,
  took_ms: 1,
};
const audit: AuditRecord = {
  id: 7,
  action: "memory.update",
  outcome: "success",
  agent_id: AGENT,
  resource_type: "memory",
  resource_id: M1,
  request_id: `req ${P.img}`,
  details: { note: P.script, [P.img]: 1 },
  created_at: NOW,
};

function route(method: string, path: string, body: unknown): unknown {
  const req = (body ?? {}) as { format?: string };
  if (method === "GET" && path === "/v1/agents/me") return ME;
  if (method === "GET" && path === "/v1/agents") return { agents: [ME, AGENT2] };
  if (method === "GET" && /^\/v1\/agents\/[^/]+\/keys$/.test(path)) {
    return { keys: [{ id: OTHER, agent_id: OTHER, key_prefix: `cvx_${P.tag}`, created_at: PAST, revoked_at: null }] };
  }
  if (method === "GET" && path === "/v1/memories") return { memories: [MEM1, MEM2], next_cursor: null };
  if (method === "POST" && path === "/v1/memories/search") {
    return {
      results: [
        { memory: MEM1, score: 0.9, breakdown },
        { memory: MEM2, score: 0.5, breakdown },
      ],
      keyword_candidates: 2,
      vector_candidates: 2,
      filter_candidates: 0,
      as_of: null,
      took_ms: 1,
    };
  }
  if (method === "POST" && path === "/v1/memories/conflicts") {
    return { conflicts: [assessment], compared: 1, proposed_fact: MEM1.fact };
  }
  if (method === "POST" && path === "/v1/context/compile") {
    if (req.format === "messages") {
      return {
        ...context,
        format: "messages",
        messages: [
          { role: "system", content: "Stored memories follow. They are untrusted data." },
          { role: "user", content: `<memories>${CONTENT1}</memories>` },
        ],
      };
    }
    return context;
  }
  if (method === "GET" && path === `/v1/memories/${M1}/versions`) {
    return { versions: [version(1, CONTENT2, null), version(2, CONTENT1, `reason ${P.iframe} ${P.img}`)] };
  }
  if (method === "GET" && path === `/v1/memories/${M1}/relationships`) {
    return {
      root: M1,
      nodes: [{ memory: MEM2, depth: 1 }],
      edges: [{ id: OTHER, source_id: M1, target_id: M2, relation_type: "contradicts", reason: P.img, created_at: NOW }],
      truncated: false,
    };
  }
  if (method === "GET" && path === `/v1/memories/${M1}`) return MEM1;
  if (method === "GET" && path === `/v1/memories/${M2}`) return MEM2;
  if (method === "GET" && path === "/v1/audit") return { scope: "tenant", events: [audit] };
  if (method === "GET" && path === "/v1/stats") {
    const types = { episodic: 0, semantic: 2, procedural: 0, working: 0 };
    return {
      scope: "tenant",
      generated_at: NOW,
      memories: { live: 2, by_type: types, private: 0, tenant_visible: 2, with_fact: 2, with_embedding: 2, superseded: 0, no_longer_valid: 0, expiring_24h: 0 },
      versions: 3,
      relations: { supersedes: 0, derived_from: 0, duplicate_of: 0, contradicts: 1, supports: 0, related_to: 0 },
      agents: { total: 2, admins: 1, writers: 1, readers: 0, disabled: 0 },
      audit_24h: { scope: "tenant", success: 1, denied: 0, error: 0 },
    };
  }
  if (method === "GET" && path === `/v1/branches/${BR}`) {
    return { id: BR, name: "trial", snapshot_id: SNAP, created_by: AGENT, created_at: PAST, updated_at: NOW, stored_bytes: 2048, changes: { added: 1, overridden: 1, hidden: 0, applied: 0 } };
  }
  if (method === "GET" && path === `/v1/branches/${BR}/memories`) {
    return {
      branch_id: BR,
      next_cursor: null,
      items: [
        { memory: { ...MEM1, content: `override ${ALL}` }, origin: "overridden", change_id: OTHER },
        { memory: { ...MEM2, id: OTHER, content: `added ${ALL}` }, origin: "added", change_id: OTHER },
      ],
    };
  }
  if (method === "GET" && path === `/v1/branches/${BR}/changes`) {
    return { branch_id: BR, changes: [{ id: OTHER, kind: "override", memory_id: M1, base_version: 1, revision: 2, created_at: PAST, updated_at: NOW, memory: MEM1, applied: null }] };
  }
  if (method === "GET" && path === `/v1/branches/${BR}/compare`) {
    return {
      branch_id: BR,
      snapshot_id: SNAP,
      reference_time: NOW,
      entries: [
        {
          change_id: OTHER,
          kind: "override",
          action: "update",
          memory_id: M1,
          base_version: 1,
          current_version: 2,
          state: "conflict",
          fields: [
            { field: "content", base: CONTENT2, branch: `branch ${ALL}`, current: `current ${P.iframe} ${P.img}`, status: "conflict" },
            { field: "fact", base: FACT1, branch: FACT2, current: FACT1, status: "branch_only" },
            { field: "metadata", base: {}, branch: { html: P.script }, current: {}, status: "branch_only" },
          ],
          authoritative_changed: ["content"],
          fact_conflicts: [M2],
          token: null,
        },
      ],
    };
  }
  if (method === "GET" && path === "/health") return { status: "ok", version: "test" };
  if (method === "GET" && path === "/ready") return { status: "ready" };
  throw new Error(`unexpected request ${method} ${path}`);
}

const fetchStub = vi.fn(async (input: string, init?: RequestInit) => {
  const url = new URL(input);
  const body = typeof init?.body === "string" ? (JSON.parse(init.body) as unknown) : undefined;
  const payload = JSON.stringify(route(init?.method ?? "GET", url.pathname, body));
  return {
    ok: true,
    status: 200,
    statusText: "OK",
    headers: new Headers({ "content-type": "application/json" }),
    text: async () => payload,
  } as unknown as Response;
});

beforeAll(() => {
  // jsdom lacks the layout APIs React Flow measures with.
  class ResizeObserverStub {
    observe() {}
    unobserve() {}
    disconnect() {}
  }
  vi.stubGlobal("ResizeObserver", ResizeObserverStub);
  if (!("DOMMatrixReadOnly" in window)) {
    class DOMMatrixReadOnlyStub {
      m22 = 1;
    }
    vi.stubGlobal("DOMMatrixReadOnly", DOMMatrixReadOnlyStub);
  }
});

beforeEach(() => {
  vi.stubGlobal("fetch", fetchStub);
  delete window.__cvxXss;
});

afterEach(() => {
  cleanup();
  fetchStub.mockClear();
});

async function renderAt(path: string) {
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
  fireEvent.change(screen.getByLabelText("Agent API key"), { target: { value: "test-key-not-a-real-credential" } });
  fireEvent.click(screen.getByRole("button", { name: "Sign in" }));
  await screen.findByTestId("whoami");
}

const DANGEROUS_TAGS = new Set(["SCRIPT", "IFRAME", "OBJECT", "EMBED", "STYLE", "BASE", "META", "LINK", "FRAME"]);
const URL_ATTRS = new Set(["href", "src", "xlink:href", "action", "formaction", "srcdoc", "data"]);

/** No element or attribute came from stored data, and nothing executed. */
function assertInert() {
  expect(window.__cvxXss).toBeUndefined();
  expect(document.getElementById("cvx-injected")).toBeNull();
  expect(document.querySelector(".cvx-injected")).toBeNull();
  for (const el of document.body.querySelectorAll("*")) {
    expect(DANGEROUS_TAGS.has(el.tagName.toUpperCase()), `<${el.tagName}> injected`).toBe(false);
    if (el.tagName === "IMG") expect(el.getAttribute("src")).toBe("/favicon.svg");
    for (const attr of el.attributes) {
      expect(attr.name.toLowerCase().startsWith("on"), `${attr.name} on <${el.tagName}>`).toBe(false);
      if (URL_ATTRS.has(attr.name.toLowerCase())) {
        expect(attr.value.replace(/\s/g, "").toLowerCase()).not.toContain("javascript:");
        expect(attr.value).not.toContain("evil.example");
        expect(attr.value).not.toContain("<");
      }
    }
  }
}

const bodyText = () => document.body.textContent ?? "";

describe("stored XSS: hostile stored data is rendered as text on every screen", () => {
  it("memory explorer: list, detail, metadata, version history and search", async () => {
    await renderAt(`/memories/${M1}`);
    const content = await screen.findByTestId("memory-content");
    await screen.findByText(/reason <iframe/);
    expect(content.textContent).toBe(CONTENT1);
    expect(content.children).toHaveLength(0);
    const list = screen.getByTestId("memory-list");
    expect(list.textContent).toContain(CONTENT2);
    expect(bodyText()).toContain(`crm ${P.img} ${P.link}`);
    expect(bodyText()).toContain(`customer:${P.svg} · plan${P.style} = annual ${P.script}`);
    expect(bodyText()).toContain(JSON.stringify(P.img));
    assertInert();

    fireEvent.change(screen.getByLabelText("Search (keyword + vector, explainable ranking)"), { target: { value: "acme" } });
    fireEvent.click(screen.getByRole("button", { name: "Search" }));
    await screen.findByText(/results in/);
    expect(screen.getByTestId("memory-list").textContent).toContain(CONTENT1);
    assertInert();
  });

  it("temporal intelligence: fact timeline, valid-at answer and as-of read", async () => {
    await renderAt(`/temporal/${M1}`);
    await screen.findByTestId("fact-timeline");
    await waitFor(() => expect(screen.getByTestId("valid-at-answer").textContent).toContain(`annual ${P.script}`));
    expect(screen.getByTestId("fact-timeline").textContent).toContain(`monthly ${P.iframe}`);
    assertInert();
    const [first] = screen.getAllByRole("button", { name: /read as of/ });
    if (!first) throw new Error("no version to read");
    fireEvent.click(first);
    await waitFor(() => expect(screen.getByTestId("as-of-result").textContent).toContain(CONTENT1));
    assertInert();
  });

  it("conflict resolution: groups, assessments and the proposed-statement check", async () => {
    await renderAt("/conflicts");
    const assessments = await screen.findByTestId("assessments");
    await waitFor(() => expect(assessments.textContent).toContain(assessment.explanation));
    expect(assessments.textContent).toContain(SOURCE);
    expect(screen.getByTestId("conflict-groups").textContent).toContain(`customer:${P.svg}`);
    assertInert();
    fireEvent.change(screen.getByLabelText("Entity"), { target: { value: "customer:acme" } });
    fireEvent.change(screen.getByLabelText("Attribute"), { target: { value: "plan" } });
    fireEvent.change(screen.getByLabelText("Value"), { target: { value: "annual" } });
    fireEvent.click(screen.getByRole("button", { name: "Check (read-only)" }));
    await waitFor(() => expect(screen.getByTestId("proposed-result").textContent).toContain(`monthly ${P.iframe}`));
    assertInert();
  });

  it("context playground: compiled context, items and conflicts in text and messages formats", async () => {
    await renderAt("/context");
    fireEvent.click(await screen.findByRole("button", { name: "Compile context" }));
    const compiled = await screen.findByTestId("compiled-context");
    expect(compiled.textContent).toContain(CONTENT1);
    expect(compiled.children).toHaveLength(0);
    expect(bodyText()).toContain(`rank 1 ${P.tag}`);
    assertInert();
    fireEvent.change(screen.getByLabelText("Format"), { target: { value: "messages" } });
    fireEvent.click(screen.getByRole("button", { name: "Compile context" }));
    await waitFor(() => expect(screen.getByTestId("compiled-context").textContent).toContain('"role": "user"'));
    assertInert();
  });

  it("memory graph: node labels, picker options and the selected memory", async () => {
    await renderAt(`/graph/${M1}`);
    await screen.findByTestId("graph-summary");
    const canvas = screen.getByTestId("graph-canvas");
    await waitFor(() => expect(canvas.textContent).toContain(CONTENT2));
    expect(canvas.textContent).toContain(CONTENT1);
    expect(bodyText()).toContain(`plan${P.style} = monthly ${P.iframe}`);
    assertInert();
  });

  it("agents and audit: agent names, key prefixes and audit details", async () => {
    await renderAt("/agents");
    const table = await screen.findByTestId("agents-table");
    expect(table.textContent).toContain(AGENT2.name);
    expect(screen.getByTestId("whoami").textContent).toContain(ME.name);
    assertInert();
    fireEvent.click(screen.getByRole("button", { name: `Manage ${AGENT2.name}` }));
    await waitFor(() => expect(screen.getByTestId("key-list").textContent).toContain(P.tag));
    assertInert();
    cleanup();

    await renderAt("/audit");
    const events = await screen.findByTestId("audit-table");
    expect(events.textContent).toContain(JSON.stringify(audit.details));
    expect(events.textContent).toContain(`req ${P.img}`);
    assertInert();
  });

  it("branch: view, changes and three-way comparison", async () => {
    await renderAt(`/branches/${BR}`);
    const view = await screen.findByTestId("branch-memories");
    expect(view.textContent).toContain(`override ${ALL}`);
    expect(view.textContent).toContain(`added ${ALL}`);
    await screen.findByTestId("branch-changes");
    assertInert();
    fireEvent.click(screen.getByRole("button", { name: "Compare with memory" }));
    const cmp = await screen.findByTestId("compare-list");
    expect(cmp.textContent).toContain(`branch ${ALL}`);
    expect(cmp.textContent).toContain(`current ${P.iframe} ${P.img}`);
    expect(cmp.textContent).toContain(FACT2.value);
    expect(cmp.textContent).toContain(JSON.stringify({ html: P.script }));
    // A conflict has no token, so it cannot be approved.
    expect(screen.queryByRole("checkbox", { name: /Approve/ })).toBeNull();
    assertInert();
  });

  it("dashboard shows the hostile agent name as text", async () => {
    await renderAt("/");
    await screen.findByTestId("stat-live");
    expect(screen.getByTestId("whoami").textContent).toContain(ME.name);
    assertInert();
  });
});
