// SQL playground against the real API: results equal POST /v1/query, a peer never sees
// another agent's private memory through SQL, refused statements show the server's
// error with its position, and history is in memory only.
import { expect, test } from "@playwright/test";
import { call, createMemory, keys } from "./api";
import { nav, signIn } from "./helpers";

const run = Date.now();

test("query results match the API and respect visibility", async ({ page }) => {
  const k = keys();
  const priv = await createMemory(k.support, { memory_type: "semantic", content: `sqlmarker${run} private`, visibility: "private" });
  await createMemory(k.support, { memory_type: "semantic", content: `sqlmarker${run} shared`, visibility: "tenant" });
  const sql = "SELECT id, content FROM memories WHERE content LIKE $1 ORDER BY content";

  // The owner sees both.
  await signIn(page, k.support);
  await nav(page, "SQL Playground");
  await page.getByLabel("SQL", { exact: true }).fill(sql);
  await page.getByLabel(/^Parameters/).fill(`sqlmarker${run}%`);
  await page.getByRole("button", { name: "Run query" }).click();
  await expect(page.getByTestId("sql-summary")).toContainText("2 rows");
  const api = await call<{ rows: unknown[][] }>(k.support, "POST", "/v1/query", { sql, params: [`sqlmarker${run}%`] });
  await expect(page.getByTestId("sql-results").locator("tbody tr")).toHaveCount(api.rows.length);
  await expect(page.getByTestId("sql-history")).toContainText("2 rows");

  // A peer writer sees only the shared one, even when asking for the private id.
  await signIn(page, k.billing);
  await nav(page, "SQL Playground");
  await page.getByLabel("SQL", { exact: true }).fill("SELECT id, content FROM memories WHERE id = $1");
  await page.getByLabel(/^Parameters/).fill(priv.id);
  await page.getByRole("button", { name: "Run query" }).click();
  await expect(page.getByTestId("sql-summary")).toContainText("0 rows");
  // The previous session's history is gone (new page load, new session): one entry.
  await expect(page.getByTestId("sql-history").locator("li")).toHaveCount(1);
});

test("refused statements show the server error and position", async ({ page }) => {
  const k = keys();
  await signIn(page, k.admin);
  await nav(page, "SQL Playground");
  await page.getByLabel("SQL", { exact: true }).fill("DELETE FROM memories");
  await page.getByRole("button", { name: "Run query" }).click();
  await expect(page.getByRole("alert")).toContainText("unsupported_query");
  await page.getByLabel("SQL", { exact: true }).fill("SELECT nope FROM memories");
  await page.getByRole("button", { name: "Run query" }).click();
  await expect(page.getByRole("alert")).toContainText("invalid_query");
  await expect(page.getByTestId("sql-error-position")).toContainText("^");
});
