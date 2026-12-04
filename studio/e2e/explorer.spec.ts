// Memory Explorer and Dashboard against the real API: what the UI shows is what the
// server returns (no mock data).
import { expect, test } from "@playwright/test";
import { call, keys } from "./api";
import { nav, signIn } from "./helpers";

test("dashboard numbers equal GET /v1/stats", async ({ page }) => {
  const k = keys();
  await signIn(page, k.admin);
  const s = await call<{ memories: { live: number; with_fact: number }; versions: number }>(k.admin, "GET", "/v1/stats");
  await expect(page.getByTestId("stat-live")).toHaveText(s.memories.live.toLocaleString("en-US"));
  await expect(page.getByTestId("stat-versions")).toHaveText(s.versions.toLocaleString("en-US"));
  await expect(page.getByTestId("stat-facts")).toHaveText(s.memories.with_fact.toLocaleString("en-US"));
  await expect(page.getByTestId("agent-counts")).toContainText("Total");
});

test("create, edit with optimistic concurrency, history and soft delete", async ({ page }) => {
  const k = keys();
  await signIn(page, k.support);
  await nav(page, "Memory Explorer");
  const text = `Ticket 4711: customer asked for an invoice copy (${Date.now()})`;
  await page.getByRole("button", { name: "New memory" }).click();
  const dlg = page.getByRole("dialog");
  await dlg.getByLabel("Type").selectOption("episodic");
  await dlg.getByLabel("Content").fill(text);
  await dlg.getByRole("button", { name: "Create memory" }).click();
  await expect(page.getByTestId("memory-content")).toHaveText(text);
  await expect(page.getByTestId("memory-version")).toHaveText("1");

  await page.getByRole("button", { name: "Edit" }).click();
  await page.getByRole("dialog").getByLabel("Content").fill(`${text} [resolved]`);
  await page.getByRole("dialog").getByLabel("Change reason (kept in history)").fill("ticket closed");
  await page.getByRole("dialog").getByRole("button", { name: "Save new version" }).click();
  await expect(page.getByTestId("memory-version")).toHaveText("2");
  await expect(page.getByTestId("version-list").locator("li")).toHaveCount(2);
  await expect(page.getByTestId("version-list")).toContainText("ticket closed");

  // The UI showed what the server stored.
  const id = page.url().split("/").pop()!;
  const m = await call<{ content: string; version: number }>(k.support, "GET", `/v1/memories/${id}`);
  expect(m).toMatchObject({ content: `${text} [resolved]`, version: 2 });

  await page.getByRole("button", { name: "Delete" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Delete memory" }).click();
  await expect(page).toHaveURL(/\/memories$/);
  const gone = await fetch(`${process.env.PERSISTORA_TEST_URL ?? "http://127.0.0.1:8080"}/v1/memories/${id}`, {
    headers: { authorization: `Bearer ${k.support}` },
  });
  expect(gone.status).toBe(404);
});

test("search explains its ranking", async ({ page }) => {
  const k = keys();
  await call(k.support, "POST", "/v1/memories", { memory_type: "procedural", content: "Escalate payment disputes to the finance team within 24 hours.", deduplicate: false });
  await signIn(page, k.support);
  await nav(page, "Memory Explorer");
  await page.getByLabel("Search (keyword + vector, explainable ranking)").fill("payment disputes");
  await page.getByRole("button", { name: "Search" }).click();
  await expect(page.getByTestId("memory-list")).toContainText("Escalate payment disputes");
  await expect(page.getByText(/candidates: keyword/)).toBeVisible();
});
