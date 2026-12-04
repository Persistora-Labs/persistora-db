// Snapshots and writable branches against the real API:
// - a snapshot is captured from the UI and compared with now;
// - branch edits (override, add, hide) never reach authoritative memory;
// - a merge whose approved change went stale is refused as a whole (nothing applied);
// - an explicit, confirmed merge applies only approved, still-valid changes;
// - a snapshot that a branch uses cannot be deleted, and deleting the branch is confirmed.
import { expect, test } from "@playwright/test";
import { call, createMemory, keys, type Memory } from "./api";
import { nav, shot, signIn } from "./helpers";

const run = Date.now();
const entity = `customer:br${run}`;

test("branch edits stay private until an explicit, token-checked merge", async ({ page }) => {
  const k = keys();
  const plan = await createMemory(k.billing, {
    memory_type: "semantic",
    content: `brmarker${run} Acme pays monthly`,
    fact: { entity, attribute: "billing", value: "monthly" },
  });
  const region = await createMemory(k.billing, {
    memory_type: "semantic",
    content: `brmarker${run} Acme is hosted in eu-west-1`,
    fact: { entity, attribute: "region", value: "eu-west-1" },
  });

  // A comparison row by its change-kind badge (ids may contain "add" as hex).
  const row = (kind: string) => page.getByTestId("compare-row").filter({ has: page.getByText(kind, { exact: true }) });

  await signIn(page, k.billing);
  await nav(page, "Snapshots & Branches");
  const snapForm = page.getByRole("form", { name: "New snapshot" });
  await snapForm.getByLabel("Name").fill(`br-snap-${run}`);
  await snapForm.getByLabel("Only facts about entity (optional)").fill(entity);
  await snapForm.getByRole("button", { name: "Capture snapshot" }).click();
  await expect(page.getByTestId("snapshot-detail")).toContainText("2");
  await page.getByRole("button", { name: "Compare with now" }).click();
  await expect(page.getByTestId("snapshot-diff")).toContainText("Authoritative memory matches the snapshot.");

  const branchForm = page.getByRole("form", { name: "New branch" });
  await branchForm.getByLabel("New branch name").fill(`br-${run}`);
  await branchForm.getByRole("button", { name: "Create branch" }).click();
  await expect(page.getByRole("heading", { level: 1 })).toHaveText(`Branch br-${run}`);

  // Override the plan, add a memory, hide the region: all inside the branch.
  await page.getByTestId("branch-memory").filter({ hasText: "pays monthly" }).getByRole("button", { name: "Override…" }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByLabel("Content").fill(`brmarker${run} Acme pays annually`);
  await dialog.getByRole("button", { name: "Save override" }).click();
  await expect(page.getByTestId("branch-memory").filter({ hasText: "pays annually" })).toContainText("overridden");
  const add = page.getByRole("form", { name: "Add branch memory" });
  await add.getByLabel("Content").fill(`brmarker${run} Acme asked for an invoice portal`);
  await add.getByRole("button", { name: "Add to branch" }).click();
  await expect(page.getByTestId("branch-memory").filter({ hasText: "invoice portal" })).toContainText("added");
  await page.getByTestId("branch-memory").filter({ hasText: "eu-west-1" }).getByRole("button", { name: "Hide" }).click();
  await expect(page.getByTestId("branch-memory").filter({ hasText: "eu-west-1" })).toHaveCount(0);
  await expect(page.getByTestId("branch-change")).toHaveCount(3);

  // Authoritative memory is untouched.
  const before = await call<Memory>(k.billing, "GET", `/v1/memories/${plan.id}`);
  expect([before.version, before.content]).toEqual([1, plan.content]);
  const hits = await call<{ results: Array<{ memory: Memory }> }>(k.billing, "POST", "/v1/memories/search", { query: `brmarker${run} invoice portal` });
  expect(hits.results.some((h) => h.memory.content.includes("invoice portal"))).toBe(false);

  // Approve the hide, then the region changes underneath: the whole merge is refused.
  await page.getByRole("button", { name: "Compare with memory" }).click();
  await expect(page.getByTestId("compare-row")).toHaveCount(3);
  await row("hide").getByRole("checkbox").check();
  await call(k.billing, "PATCH", `/v1/memories/${region.id}`, { content: `brmarker${run} Acme moved to eu-central-1`, change_reason: "migration" });
  await page.getByRole("button", { name: "Merge approved…" }).click();
  const merge = page.getByRole("dialog");
  await expect(merge).toContainText("nothing is merged");
  await merge.getByRole("button", { name: "Merge" }).click();
  // The approved hide is stale now: the server refuses the whole merge before any change.
  await expect(merge.getByRole("alert")).toContainText("merge_not_approvable");
  await merge.getByRole("button", { name: "Cancel" }).click();
  const stillThere = await call<Memory & { deleted_at?: string | null }>(k.billing, "GET", `/v1/memories/${region.id}`);
  expect(stillThere.version).toBe(2);

  // Compare again: the hide is stale (not approvable); merge the other two.
  await page.getByRole("button", { name: "Compare with memory" }).click();
  await expect(row("hide")).toContainText("stale");
  await expect(row("hide").getByRole("checkbox")).toHaveCount(0);
  for (const kind of ["override", "add"]) {
    await row(kind).getByRole("checkbox").check();
  }
  await shot(page, "branch-compare");
  await page.getByRole("button", { name: "Merge approved…" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Merge" }).click();
  await expect(page.getByTestId("merge-result")).toContainText("Merged 2 changes");

  const after = await call<Memory>(k.billing, "GET", `/v1/memories/${plan.id}`);
  expect([after.version, after.content]).toEqual([2, `brmarker${run} Acme pays annually`]);
  const added = await call<{ results: Array<{ memory: Memory }> }>(k.billing, "POST", "/v1/memories/search", { query: `brmarker${run} invoice portal` });
  expect(added.results.some((h) => h.memory.content.includes("invoice portal"))).toBe(true);

  // The snapshot is in use, so it cannot be deleted; delete the branch (confirmed) first.
  await page.getByRole("link", { name: "All snapshots & branches" }).click();
  await page.getByTestId("snapshot-list").getByRole("button", { name: new RegExp(`br-snap-${run}`) }).click();
  await page.getByRole("button", { name: "Delete snapshot…" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Delete snapshot" }).click();
  await expect(page.getByRole("dialog").getByRole("alert")).toContainText("snapshot_has_branches");
  await page.getByRole("dialog").getByRole("button", { name: "Cancel" }).click();
  await page.getByTestId("branch-list").getByRole("link", { name: `br-${run}`, exact: true }).click();
  await page.getByRole("button", { name: "Delete branch…" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Delete branch" }).click();
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Snapshots & Branches");
  await expect(page.getByTestId("branch-list").getByRole("link", { name: `br-${run}`, exact: true })).toHaveCount(0);
});

test("a reader can open shared snapshots but cannot create branches", async ({ page }) => {
  const k = keys();
  await signIn(page, k.auditor);
  await nav(page, "Snapshots & Branches");
  await expect(page.getByRole("form", { name: "New snapshot" })).toHaveCount(0);
  const r = await fetch(`${process.env.PERSISTORA_TEST_URL ?? "http://127.0.0.1:8080"}/v1/branches`, {
    method: "POST",
    headers: { authorization: `Bearer ${k.auditor}`, "content-type": "application/json" },
    body: JSON.stringify({ snapshot_id: "00000000-0000-0000-0000-000000000000", name: "nope" }),
  });
  expect([403, 404]).toContain(r.status);
});
