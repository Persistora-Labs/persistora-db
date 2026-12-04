import { API } from "./api";

/** Creates a fresh tenant with an admin, two writers and a reader for this run. */
export default async function globalSetup() {
  const op = process.env.PERSISTORA_TEST_ADMIN_TOKEN;
  if (!op) throw new Error("PERSISTORA_TEST_ADMIN_TOKEN is required for Studio e2e tests");
  const ready = await fetch(`${API}/ready`);
  if (!ready.ok) throw new Error(`server not ready at ${API}`);
  const t = await fetch(`${API}/v1/admin/tenants`, {
    method: "POST",
    headers: { authorization: `Bearer ${op}`, "content-type": "application/json" },
    body: JSON.stringify({ name: `studio-e2e-${Date.now()}`, admin_agent_name: "studio-admin" }),
  });
  if (!t.ok) throw new Error(`create tenant: HTTP ${t.status}`);
  const { api_key: admin } = (await t.json()) as { api_key: string };
  const agent = async (name: string, role: string) => {
    const r = await fetch(`${API}/v1/agents`, {
      method: "POST",
      headers: { authorization: `Bearer ${admin}`, "content-type": "application/json" },
      body: JSON.stringify({ name, role }),
    });
    if (!r.ok) throw new Error(`create agent ${name}: HTTP ${r.status}`);
    return ((await r.json()) as { api_key: string }).api_key;
  };
  const keys = {
    admin,
    support: await agent("support-agent", "writer"),
    billing: await agent("billing-agent", "writer"),
    auditor: await agent("auditor", "reader"),
  };
  // Workers inherit the environment of the process that ran global setup.
  process.env.CVX_E2E_KEYS = JSON.stringify(keys);
}
