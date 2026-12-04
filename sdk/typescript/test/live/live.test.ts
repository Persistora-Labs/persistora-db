// Live integration tests against a running Persistora server. Skipped unless
// PERSISTORA_TEST_URL and PERSISTORA_TEST_ADMIN_TOKEN are set (CI sets both). Each run creates
// its own tenant, so it never touches other data.
import { beforeAll, describe, expect, it } from "vitest";
import { PersistoraApiError, PersistoraClient, type Memory } from "../../src/index.js";

const URL_ = process.env.PERSISTORA_TEST_URL;
const ADMIN = process.env.PERSISTORA_TEST_ADMIN_TOKEN;
const live = Boolean(URL_ && ADMIN);

const fact = (value: string) => ({ entity: "customer:acme", attribute: "billing_preference", value });

async function status(p: Promise<unknown>): Promise<number | undefined> {
  try {
    await p;
    return undefined;
  } catch (e) {
    if (e instanceof PersistoraApiError) return e.status;
    throw e;
  }
}

describe.runIf(live)("live server", () => {
  let admin: PersistoraClient;
  let a: PersistoraClient;
  let b: PersistoraClient;
  let reader: PersistoraClient;
  let aId: string;

  beforeAll(async () => {
    const op = new PersistoraClient({ baseUrl: URL_!, adminToken: ADMIN! });
    expect(await op.ready()).toBe(true);
    const t = await op.admin.createTenant({ name: `ts-sdk-${Date.now()}-${Math.random().toString(16).slice(2, 8)}` });
    admin = op.withApiKey(t.api_key);
    const ca = await admin.agents.create({ name: "support-agent", role: "writer" });
    const cb = await admin.agents.create({ name: "billing-agent", role: "writer" });
    const cr = await admin.agents.create({ name: "auditor", role: "reader" });
    a = op.withApiKey(ca.api_key);
    b = op.withApiKey(cb.api_key);
    reader = op.withApiKey(cr.api_key);
    aId = ca.agent.id;
  });

  it("creates, reads, updates with OCC and keeps history", async () => {
    const created = await a.memories.create({
      memory_type: "semantic",
      content: "Customer Acme prefers monthly billing",
      fact: fact("monthly"),
      visibility: "tenant",
      metadata: { team: "support" },
    });
    expect(created.status).toBe("created");
    const m = created.memory;
    expect((await b.memories.get(m.id)).content).toContain("monthly");
    const up = await a.memories.update(m.id, { importance: 0.9, expected_version: 1, change_reason: "triage" });
    expect(up.version).toBe(2);
    expect(await status(a.memories.update(m.id, { importance: 0.1, expected_version: 1 }))).toBe(409);
    const versions: number[] = [];
    for await (const v of a.memories.iterateVersions(m.id, { pageSize: 1 })) versions.push(v.version);
    expect(versions).toEqual([1, 2]);
    const before = await a.memories.get(m.id, { asOf: up.updated_at ? new Date(Date.parse(up.updated_at) - 1) : undefined });
    expect(before.version).toBe(1);
  });

  it("is idempotent with an idempotency key", async () => {
    const req = { memory_type: "episodic" as const, content: "Acme called about invoice 42", idempotency_key: `ts-${Date.now()}` };
    const first = await a.memories.create(req);
    const again = await a.memories.create(req);
    expect(again.status).toBe("idempotent_replay");
    expect(again.memory.id).toBe(first.memory.id);
  });

  it("enforces authorization: private is 404 for others, readers cannot write", async () => {
    const p = (await a.memories.create({ memory_type: "semantic", content: "Private note on Acme renewal", visibility: "private" })).memory;
    expect(await status(b.memories.get(p.id))).toBe(404);
    expect(await status(reader.memories.get(p.id))).toBe(404);
    expect(await status(reader.memories.create({ memory_type: "semantic", content: "x" }))).toBe(403);
    const shared = (await a.memories.create({ memory_type: "semantic", content: "Shared Acme note", visibility: "tenant" })).memory;
    expect(await status(b.memories.update(shared.id, { content: "hijack" }))).toBe(403);
    const hits = await b.memories.search({ query: "Acme renewal", limit: 20 });
    expect(hits.results.map((h) => h.memory.id)).not.toContain(p.id);
  });

  it("detects conflicts, supersedes and compiles current context", async () => {
    const old = (await a.memories.create({
      memory_type: "semantic", content: "Acme prefers monthly billing (CRM)", fact: fact("monthly"), visibility: "tenant", deduplicate: false,
    })).memory;
    const conflicts = await b.memories.detectConflicts({ proposed: { fact: fact("annual") } });
    expect(conflicts.conflicts.some((c) => c.existing_memory_id === old.id && c.conflict_type === "contradiction")).toBe(true);
    const neu = (await b.memories.create({
      memory_type: "semantic", content: "Acme switched to annual billing", fact: fact("annual"), visibility: "tenant",
    })).memory;
    // Only the owner of the superseded memory (or an admin) may supersede it.
    expect(await status(b.memories.supersede(old.id, { superseded_by: neu.id }))).toBe(403);
    const s = await a.memories.supersede(old.id, { superseded_by: neu.id, reason: "customer changed plan" });
    expect(s.status).toBe("superseded");
    expect((await a.memories.supersede(old.id, { superseded_by: neu.id })).status).toBe("already_applied");
    const ctx = await b.context.compile({ entity: "customer:acme", max_tokens: 400 });
    const ids = ctx.items.map((i) => i.memory_id);
    expect(ids).toContain(neu.id);
    expect(ids).not.toContain(old.id);
    expect(ctx.estimated_tokens).toBeLessThanOrEqual(400);
    expect(ctx.tokens_are_approximate).toBe(true);
    const g = await b.memories.relationships(neu.id, { types: ["supersedes"] });
    expect(g.edges.some((e) => e.source_id === neu.id && e.target_id === old.id)).toBe(true);
    const rel = await b.memories.relate(neu.id, { target_id: old.id, relation_type: "related_to" });
    expect((await b.memories.relate(neu.id, { target_id: old.id, relation_type: "related_to" })).created).toBe(false);
    expect(rel.created).toBe(true);
  });

  it("governs agents: list, rotate, revoke, disable", async () => {
    const all = [];
    for await (const ag of admin.agents.iterate({ pageSize: 2 })) all.push(ag);
    expect(all.length).toBeGreaterThanOrEqual(4);
    expect(await status(a.agents.list())).toBe(403);
    const tmp = await admin.agents.create({ name: `tmp-${Date.now()}`, role: "writer" });
    const tmpClient = a.withApiKey(tmp.api_key);
    await tmpClient.agents.me();
    const rot = await admin.agents.rotateKey(tmp.agent.id, { revoke_existing: true });
    expect(await status(tmpClient.agents.me())).toBe(401);
    const rotated = a.withApiKey(rot.api_key);
    expect((await rotated.agents.me()).id).toBe(tmp.agent.id);
    await admin.agents.update(tmp.agent.id, { disabled: true });
    expect(await status(rotated.agents.me())).toBe(401);
    await admin.agents.update(tmp.agent.id, { disabled: false });
    await admin.agents.revokeKey(tmp.agent.id, rot.key.id);
    expect(await status(rotated.agents.me())).toBe(401);
    const me = await a.agents.me();
    expect(me.id).toBe(aId);
  });

  it("soft-deletes (404 afterwards) and cancels requests", async () => {
    const m: Memory = (await a.memories.create({ memory_type: "working", content: `scratch ${Date.now()}` })).memory;
    const d = await a.memories.delete(m.id);
    expect(d.purged).toBe(false);
    expect(await status(a.memories.get(m.id))).toBe(404);
    const ac = new AbortController();
    ac.abort();
    await expect(a.memories.search({ query: "x" }, { signal: ac.signal })).rejects.toMatchObject({ code: "aborted" });
  });

  it("lists, counts and audits only what each caller may read", async () => {
    const secret = `private note ${Date.now()}`;
    const p = (await a.memories.create({ memory_type: "episodic", content: secret, visibility: "private" })).memory;
    const listed: string[] = [];
    for await (const m of b.memories.iterate({ pageSize: 2 })) listed.push(m.id);
    expect(listed).not.toContain(p.id);
    const own: string[] = [];
    for await (const m of a.memories.iterate({ memoryType: "episodic" })) own.push(m.id);
    expect(own).toContain(p.id);

    const sb = await b.insights.stats();
    const sa = await a.insights.stats();
    const sAdmin = await admin.insights.stats();
    expect(sb.scope).toBe("readable");
    expect(sb.agents).toBeFalsy();
    expect(sAdmin.scope).toBe("tenant");
    // Other live tests add agents to this shared tenant: compare with the real list.
    const agents: string[] = [];
    for await (const ag of admin.agents.iterate()) agents.push(ag.id);
    expect(sAdmin.agents?.total).toBe(agents.length);
    expect(sAdmin.memories.live).toBeGreaterThanOrEqual(sa.memories.live);
    expect(sa.memories.private).toBeGreaterThanOrEqual(1);

    const page = await admin.insights.audit({ resourceId: p.id, action: "memory.create" });
    expect(page.scope).toBe("tenant");
    expect(page.events).toHaveLength(1);
    expect(page.events[0]!.agent_id).toBe(aId);
    expect(JSON.stringify(page.events)).not.toContain(secret);
    const mine = await b.insights.audit({ actor: aId });
    expect(mine.scope).toBe("own_agent");
    expect(mine.events).toHaveLength(0);
    expect(await status(b.memories.list({ cursor: "bogus" }))).toBe(400);
  });
});
