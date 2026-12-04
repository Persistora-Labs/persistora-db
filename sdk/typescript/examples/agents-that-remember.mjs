// Two agents share one customer memory, the customer changes their mind, and a third
// request gets only the current fact, with the history still inspectable.
//
//   PERSISTORA_URL=http://127.0.0.1:8080 PERSISTORA_ADMIN_TOKEN=... node examples/agents-that-remember.mjs
//
// Runs offline (no model, no paid service). Uses the built SDK (`npm run build`).
import { PersistoraApiError, PersistoraClient } from "../dist/index.js";

const baseUrl = process.env.PERSISTORA_URL ?? "http://127.0.0.1:8080";
const adminToken = process.env.PERSISTORA_ADMIN_TOKEN;
if (!adminToken) throw new Error("set PERSISTORA_ADMIN_TOKEN (the operator token the server was started with)");

const operator = new PersistoraClient({ baseUrl, adminToken });
const tenant = await operator.admin.createTenant({ name: `example-${Date.now()}` });
const admin = operator.withApiKey(tenant.api_key);
const support = operator.withApiKey((await admin.agents.create({ name: "support-agent", role: "writer" })).api_key);
const billing = operator.withApiKey((await admin.agents.create({ name: "billing-agent", role: "writer" })).api_key);
const outsider = operator.withApiKey((await admin.agents.create({ name: "outsider", role: "reader" })).api_key);

const pref = (value) => ({ entity: "customer:acme", attribute: "billing_preference", value });

// 1. The support agent records a preference, shared with the tenant.
const monthly = (await support.memories.create({
  memory_type: "semantic", content: "Acme prefers monthly invoices", fact: pref("monthly"),
  visibility: "tenant", source: "support-call-2026-11-30",
})).memory;
console.log("support stored:", monthly.content);

// 2. The billing agent (separate identity) retrieves it.
const found = await billing.memories.search({ query: "Acme invoices", limit: 3 });
console.log("billing found:", found.results.map((h) => h.memory.content));

// 3. New information conflicts with the stored fact.
const check = await billing.memories.detectConflicts({ proposed: { fact: pref("annual") } });
for (const c of check.conflicts) console.log(`conflict: ${c.conflict_type} -> ${c.recommended_resolution}: ${c.explanation}`);

// 4. Store the new fact; the owner of the old memory authorizes the supersession.
const annual = (await billing.memories.create({
  memory_type: "semantic", content: "Acme switched to annual invoices", fact: pref("annual"),
  visibility: "tenant", source: "billing-portal",
})).memory;
await support.memories.supersede(monthly.id, { superseded_by: annual.id, reason: "customer changed plan" });

// 5. Context for the next LLM call contains only the current fact.
const ctx = await billing.context.compile({ query: "How does Acme want to be invoiced?", max_tokens: 300 });
console.log(`context (~${ctx.estimated_tokens}/${ctx.max_tokens} tokens, ${ctx.token_estimator}):\n${ctx.context}`);

// 6. History still shows what was believed before.
for await (const v of support.memories.iterateVersions(monthly.id)) {
  console.log(`v${v.version} ${v.change_kind}: valid_to=${v.memory.valid_to ?? "open"} ${v.change_reason ?? ""}`);
}

// 7. A private memory is invisible to other agents (404, not 403: no existence leak).
const secret = (await support.memories.create({ memory_type: "semantic", content: "Acme renewal risk: high", visibility: "private" })).memory;
try {
  await outsider.memories.get(secret.id);
  throw new Error("authorization failure: private memory was readable");
} catch (e) {
  if (!(e instanceof PersistoraApiError) || e.status !== 404) throw e;
  console.log("outsider denied: 404 (as designed)");
}
