// The credential rules of docs/STUDIO.md, checked in a real browser against a real server.
import { expect, test } from "@playwright/test";
import { keys } from "./api";
import { nav, signIn } from "./helpers";

test("the API key never reaches storage, cookies, the URL, the DOM or the console", async ({ page }) => {
  const k = keys();
  const consoleText: string[] = [];
  page.on("console", (m) => consoleText.push(m.text()));
  const requests: string[] = [];
  page.on("request", (r) => requests.push(r.url()));

  await signIn(page, k.admin);
  for (const label of ["Memory Explorer", "Agents", "Security & Audit"]) await nav(page, label);

  const state = await page.evaluate(async () => ({
    local: localStorage.length,
    session: sessionStorage.length,
    cookie: document.cookie,
    idb: (await indexedDB.databases()).length,
    html: document.documentElement.outerHTML,
    href: location.href,
  }));
  expect(state.local).toBe(0);
  expect(state.session).toBe(0);
  expect(state.cookie).toBe("");
  expect(state.idb).toBe(0);
  expect(state.html).not.toContain(k.admin);
  expect(state.href).not.toContain(k.admin);
  expect(requests.join("\n")).not.toContain(k.admin);
  expect(consoleText.join("\n")).not.toContain(k.admin);
  const cookies = await page.context().cookies();
  expect(cookies).toHaveLength(0);

  // Same-origin only: every request went to the Studio origin.
  const origin = new URL(page.url()).origin;
  for (const u of requests) expect(new URL(u).origin).toBe(origin);

  // Reload discards the session.
  await page.reload();
  await expect(page.getByLabel("Agent API key")).toBeVisible();
  await expect(page.getByLabel("Agent API key")).toHaveValue("");
});

test("lock discards the session and a bad key is refused", async ({ page }) => {
  const k = keys();
  await signIn(page, k.support);
  await page.getByRole("button", { name: "Lock" }).click();
  await expect(page.getByText("Locked. The key was discarded from memory.")).toBeVisible();
  await page.getByLabel("Agent API key").fill(`cvx_${"0".repeat(64)}`);
  await page.getByRole("button", { name: "Sign in" }).click();
  await expect(page.getByRole("alert")).toContainText("HTTP 401");
});

test("a revoked key locks the open session on its next request", async ({ page }) => {
  const k = keys();
  // A dedicated agent so the revocation does not affect other tests.
  const created = await fetch(`${process.env.PERSISTORA_TEST_URL ?? "http://127.0.0.1:8080"}/v1/agents`, {
    method: "POST",
    headers: { authorization: `Bearer ${k.admin}`, "content-type": "application/json" },
    body: JSON.stringify({ name: `temp-${Date.now()}`, role: "reader" }),
  }).then((r) => r.json() as Promise<{ agent: { id: string }; api_key: string }>);
  await signIn(page, created.api_key);
  await fetch(`${process.env.PERSISTORA_TEST_URL ?? "http://127.0.0.1:8080"}/v1/agents/${created.agent.id}`, {
    method: "PATCH",
    headers: { authorization: `Bearer ${k.admin}`, "content-type": "application/json" },
    body: JSON.stringify({ disabled: true }),
  });
  await nav(page, "Memory Explorer");
  await expect(page.getByText("The server rejected the key")).toBeVisible();
});

test("a reader cannot write or manage agents, and the server agrees", async ({ page }) => {
  const k = keys();
  await signIn(page, k.auditor);
  await nav(page, "Memory Explorer");
  await expect(page.getByRole("button", { name: "New memory" })).toHaveCount(0);
  await expect(page.getByText("read-only role")).toBeVisible();
  await nav(page, "Agents");
  await expect(page.getByText("Managing other agents requires the admin role")).toBeVisible();
  await nav(page, "Dashboard");
  await expect(page.getByText("Unavailable: agent counts require the admin role.")).toBeVisible();
});
