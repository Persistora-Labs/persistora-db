// Phase 7 capabilities in Studio, against the real API: batch import (atomic and
// partial), segments with source offsets, segment retrieval with diagnostics, excerpt
// context, and consolidation proposals approved explicitly. What the UI shows is checked
// against what the server returns.
import { expect, test } from "@playwright/test";
import { API, call, createMemory, keys } from "./api";
import { nav, signIn } from "./helpers";

const run = Date.now();

test("atomic import writes nothing when one record is invalid; partial import writes the rest", async ({ page }) => {
  const k = keys();
  await signIn(page, k.support);
  await nav(page, "Batch Import");
  const good = (n: number) => JSON.stringify({ memory_type: "semantic", content: `Imported fact ${n} (${run})`, visibility: "private" });
  // confidence 7 is outside 0..=1: the server refuses this record.
  const bad = JSON.stringify({ memory_type: "semantic", content: `Bad record (${run})`, confidence: 7 });
  await page.getByLabel("JSONL records").fill([good(1), bad, good(2)].join("\n"));
  await expect(page.getByTestId("import-summary")).toContainText("3 records parsed");

  // Atomic (default): rejected, nothing written.
  await page.getByRole("button", { name: "Import 3 records" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Import", exact: true }).click();
  await expect(page.getByTestId("import-outcome")).toContainText("rejected: nothing written");
  const rows = page.getByTestId("import-results").locator("tbody tr");
  await expect(rows).toHaveCount(3);
  await expect(rows.nth(1)).toContainText("error");
  const listed = await call<{ memories: Array<{ content: string }> }>(k.support, "GET", "/v1/memories?limit=100");
  expect(listed.memories.some((m) => m.content.includes(`(${run})`))).toBe(false);

  // Partial: the two valid records are written, the invalid one is reported on line 2.
  await page.getByLabel(/^Partial/).check();
  await page.getByRole("button", { name: "Import 3 records" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Import", exact: true }).click();
  await expect(page.getByTestId("import-outcome")).toContainText("committed");
  await expect(page.getByTestId("import-outcome")).toContainText("created 2");
  await expect(rows.nth(1).locator("td").first()).toHaveText("2");
  await expect(rows.nth(1)).toContainText("error");
  const after = await call<{ memories: Array<{ content: string }> }>(k.support, "GET", "/v1/memories?limit=100");
  expect(after.memories.filter((m) => m.content.includes(`(${run})`)).map((m) => m.content).sort()).toEqual([
    `Imported fact 1 (${run})`,
    `Imported fact 2 (${run})`,
  ]);
});

test("malformed JSONL lines are caught before any request is sent", async ({ page }) => {
  const k = keys();
  await signIn(page, k.support);
  await nav(page, "Batch Import");
  await page.getByLabel("JSONL records").fill('{"memory_type":"semantic","content":"ok"}\n{oops');
  await expect(page.getByTestId("line-errors")).toContainText("Line 2");
  await expect(page.getByRole("button", { name: /^Import \d+ record/ })).toBeDisabled();
});

test("a reader cannot import", async ({ page }) => {
  await signIn(page, keys().auditor);
  await nav(page, "Batch Import");
  await expect(page.getByText(/reader role/)).toBeVisible();
});

test("segments: explorer offsets, segment retrieval with diagnostics, excerpt context", async ({ page }) => {
  const k = keys();
  const content = [
    `Agent: Welcome to support, how can I help? (${run})`,
    "User: My parcel to Lisbon is late.",
    `Agent: The courier zephyrquill${run} confirms delivery on Friday.`,
    "User: Thanks, that works.",
  ].join("\n");
  const m = await createMemory(k.support, {
    memory_type: "episodic",
    content,
    visibility: "private",
    segmentation: { strategy: "turn", max_tokens: 16 },
  });
  const segs = await call<{ segments: Array<{ seq: number; start_char: number; end_char: number; content: string }> }>(k.support, "GET", `/v1/memories/${m.id}/segments`);
  expect(segs.segments.length).toBeGreaterThan(1);

  await signIn(page, k.support, `/memories/${m.id}`);
  const list = page.getByTestId("segment-list");
  await expect(list.locator("li")).toHaveCount(segs.segments.length);
  const target = segs.segments.find((s) => s.content.includes(`zephyrquill${run}`));
  if (!target) throw new Error("no segment holds the marker");
  await list.getByRole("button", { name: new RegExp(`^#${target.seq} `) }).click();
  // The marked span is exactly the server's [start_char, end_char).
  await expect(page.getByTestId("segment-in-parent").locator("mark")).toHaveText(Array.from(content).slice(target.start_char, target.end_char).join(""));

  // Segment retrieval returns the excerpt, not the whole memory.
  await signIn(page, k.support, "/memories");
  await page.getByText("Retrieval options").click();
  await page.getByLabel("Retrieve").selectOption("segment");
  await page.getByLabel("Search (keyword + vector, explainable ranking)").fill(`zephyrquill${run}`);
  await page.getByRole("button", { name: "Search" }).click();
  await expect(page.getByTestId("segment-hit").first()).toContainText(`zephyrquill${run}`);
  await expect(page.getByTestId("segment-hit").first()).not.toContainText("Lisbon");
  await expect(page.getByTestId("retrieval-diagnostics")).toContainText("path");

  // Excerpt context.
  await nav(page, "Context Playground");
  await page.getByLabel("Query").fill(`zephyrquill${run}`);
  await page.getByLabel("Units").selectOption("segment");
  await page.getByRole("button", { name: "Compile context" }).click();
  await expect(page.getByTestId("compiled-context")).toContainText(`zephyrquill${run}`);
  await expect(page.getByTestId("context-excerpt").first()).toContainText("segment");
});

test("search with BM25 keyword ranking", async ({ page }) => {
  const k = keys();
  await createMemory(k.support, { memory_type: "semantic", content: `Quarterly marmalade${run} audit is due in March.` });
  await signIn(page, k.support, "/memories");
  await page.getByText("Retrieval options").click();
  await page.getByLabel("Keyword ranking").selectOption("bm25");
  await page.getByLabel("Search (keyword + vector, explainable ranking)").fill(`marmalade${run}`);
  await page.getByRole("button", { name: "Search" }).click();
  await expect(page.getByTestId("memory-list")).toContainText(`marmalade${run}`);
});

test("consolidation: proposals are read-only until an authorized agent approves one", async ({ page }) => {
  const k = keys();
  const fact = { entity: `customer:dup${run}`, attribute: "plan", value: "annual" };
  const a = await createMemory(k.support, { memory_type: "semantic", content: `Plan is annual (${run}) A`, visibility: "tenant", fact });
  const b = await createMemory(k.support, { memory_type: "semantic", content: `Plan is annual (${run}) B`, visibility: "tenant", fact });

  // The reader sees the proposal but may not approve it.
  await signIn(page, k.auditor, "/consolidation");
  await page.getByLabel("Entity (optional)").fill(fact.entity);
  await page.getByRole("button", { name: "Find proposals" }).click();
  await expect(page.getByTestId("consolidation-fact")).toContainText(fact.entity);
  await expect(page.getByRole("button", { name: "Approve…" })).toHaveCount(0);
  await expect(page.getByText("needs the owner or an admin")).toBeVisible();

  // The owner approves; the server records the duplicate_of edge.
  await signIn(page, k.support, "/consolidation");
  await page.getByLabel("Entity (optional)").fill(fact.entity);
  await page.getByRole("button", { name: "Find proposals" }).click();
  await page.getByRole("button", { name: "Approve…" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Approve" }).click();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  const g = await call<{ edges: Array<{ source_id: string; target_id: string; relation_type: string }> }>(k.support, "GET", `/v1/memories/${b.id}/relationships`);
  expect(g.edges).toContainEqual(expect.objectContaining({ source_id: b.id, target_id: a.id, relation_type: "duplicate_of" }));
  // Both memories are still there.
  for (const id of [a.id, b.id]) {
    const r = await fetch(`${API}/v1/memories/${id}`, { headers: { authorization: `Bearer ${k.support}` } });
    expect(r.status).toBe(200);
  }
});
