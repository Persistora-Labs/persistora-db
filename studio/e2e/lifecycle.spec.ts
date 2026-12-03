// Lifecycle against the real API: a policy (created by the admin) produces an
// explained recommendation; "Dry run" changes nothing; "Apply…" asks for confirmation
// and then changes only the selected memory, through a new version.
import { expect, test } from "@playwright/test";
import { call, createMemory, keys, type Memory } from "./api";
import { nav, signIn } from "./helpers";

const run = Date.now();

test("preview explains, dry run changes nothing, apply needs confirmation", async ({ page }) => {
  const k = keys();
  await call(k.admin, "POST", "/v1/lifecycle/policies", {
    name: `e2e-demote-${run}`,
    action: "lower_importance",
    importance_factor: 0.5,
    match: { unchanged_for_hours: 0, memory_types: ["procedural"], max_importance: 0.013 },
  });
  const m = await createMemory(k.billing, {
    memory_type: "procedural",
    content: `lcmarker${run} rarely used runbook`,
    importance: 0.012,
    visibility: "private",
  });

  await signIn(page, k.billing);
  await nav(page, "Lifecycle");
  await page.getByRole("button", { name: "Run preview" }).click();
  const row = page.getByTestId("recommendation-row").filter({ has: page.locator(`a[title="${m.id}"]`) });
  await expect(row).toHaveCount(1);
  await expect(row).toContainText("importance 0.012 <= 0.013 (max_importance)");
  await expect(page.getByTestId("recommendation-list")).not.toContainText(`lcmarker${run}`);

  await row.getByRole("checkbox").check();
  await page.getByRole("button", { name: "Dry run" }).click();
  await expect(page.getByTestId("apply-result")).toContainText("would_apply");
  const unchanged = await call<Memory & { importance: number }>(k.billing, "GET", `/v1/memories/${m.id}`);
  expect([unchanged.version, unchanged.importance]).toEqual([1, 0.012]);

  await page.getByRole("button", { name: "Apply…" }).click();
  const dialog = page.getByRole("dialog");
  await expect(dialog).toContainText("re-checked on the server");
  await dialog.getByRole("button", { name: "Apply" }).click();
  await expect(page.getByTestId("apply-result")).toContainText("applied");
  const after = await call<Memory & { importance: number }>(k.billing, "GET", `/v1/memories/${m.id}`);
  expect([after.version, after.importance]).toEqual([2, 0.006]);
});
