// "AI agents that remember correctly": the 11-step demo of docs/DEMO.md, driven through
// Studio against a real server. Agents write through the API (as an agent framework
// would); the operator reviews and resolves in Studio. Screenshots of every step are
// saved to e2e-screenshots/ (a CI artifact).
import { expect, test } from "@playwright/test";
import { call, createMemory, keys } from "./api";
import { nav, openMemory, shot, signIn } from "./helpers";

test("AI agents that remember correctly (11 steps)", async ({ page }) => {
  test.setTimeout(180_000);
  const k = keys();
  const acme = { entity: "customer:acme", attribute: "billing_plan" };

  // 1. The operator signs in with an admin agent key: the dashboard shows live counts.
  await signIn(page, k.admin);
  await expect(page.getByTestId("stat-live")).toBeVisible();
  await shot(page, "01-dashboard");

  // 2. The support agent records what the customer said (shared with the tenant).
  const monthly = await createMemory(k.support, {
    memory_type: "semantic",
    content: "Acme Corp is on the monthly billing plan (from the onboarding call).",
    visibility: "tenant",
    source: "support-call",
    fact: { ...acme, value: "monthly" },
    confidence: 0.9,
  });
  // It also keeps a private working note that no other agent can read.
  const privateNote = await createMemory(k.support, {
    memory_type: "episodic",
    content: "Private: Acme's CFO prefers phone calls on Fridays.",
    visibility: "private",
  });
  await nav(page, "Memory Explorer");
  await expect(page.getByTestId("memory-list")).toContainText("monthly billing plan");
  await shot(page, "02-support-agent-memory");

  // 3. Later, the billing agent learns the plan changed.
  const annual = await createMemory(k.billing, {
    memory_type: "semantic",
    content: "Acme Corp switched to the annual billing plan (signed renewal).",
    visibility: "tenant",
    source: "billing-system",
    fact: { ...acme, value: "annual" },
    confidence: 0.95,
  });
  await nav(page, "Dashboard");
  await nav(page, "Memory Explorer");
  await expect(page.getByTestId("memory-list")).toContainText("annual billing plan");
  await shot(page, "03-conflicting-memory");

  // 4. Before resolution, compiled context flags the conflict instead of guessing.
  await nav(page, "Context Playground");
  await page.getByLabel("Query").fill("Which billing plan is Acme on?");
  await page.getByLabel("Fact entity (optional)").fill(acme.entity);
  await page.getByRole("button", { name: "Compile context" }).click();
  await expect(page.getByText("Unresolved conflicts in this context")).toBeVisible();
  await shot(page, "04-context-flags-conflict");

  // 5. Conflict Resolution shows the deterministic assessment and its explanation.
  await nav(page, "Conflict Resolution");
  await expect(page.getByTestId("conflict-groups")).toContainText("billing_plan");
  const assessment = page.getByTestId("assessments").locator("li").first();
  await expect(assessment).toContainText("contradiction");
  await expect(assessment).toContainText("Supersede the existing statement");
  await shot(page, "05-conflict-assessment");

  // 6. The operator confirms: supersede monthly with annual (transactional, history kept).
  // The button names both memories unambiguously (ids created together share a prefix).
  const tail = (id: string) => `…${id.replace(/-/g, "").slice(-8)}`;
  const supersede = assessment.getByRole("button", { name: /^Supersede/ });
  await expect(supersede).toHaveText(`Supersede ${tail(monthly.id)} with ${tail(annual.id)}`);
  await supersede.click();
  await expect(page.getByRole("dialog")).toContainText("Nothing is deleted");
  await shot(page, "06-confirm-supersede");
  await page.getByRole("dialog").getByRole("button", { name: "Supersede" }).click();
  await expect(page.getByTestId("resolution-done")).toBeVisible();
  const after = await call<{ valid_to: string | null; version: number }>(k.admin, "GET", `/v1/memories/${monthly.id}`);
  expect(after.valid_to).toBe(annual.valid_from);
  expect(after.version).toBe(2);

  // 7. Temporal view: monthly was valid until the change, annual is valid now.
  await openMemory(page, /annual billing plan/, "Timeline");
  await expect(page.getByTestId("fact-timeline")).toBeVisible();
  await expect(page.getByTestId("valid-at-answer")).toContainText("annual");
  await shot(page, "07-fact-timeline");

  // 8. History is append-only: the old memory, read as of before the supersession.
  await openMemory(page, /monthly billing plan/, "Timeline");
  await expect(page.getByTestId("tx-timeline").locator("li")).toHaveCount(2);
  await page.getByTestId("tx-timeline").getByRole("button").first().click();
  await expect(page.getByTestId("as-of-result")).toContainText("monthly billing plan");
  await expect(page.getByTestId("as-of-result")).toContainText("version 1");
  await shot(page, "08-read-as-of");

  // 9. Compiled context now contains only the current plan, within the token budget.
  await nav(page, "Context Playground");
  await page.getByLabel("Query").fill("Which billing plan is Acme on?");
  await page.getByLabel("Fact entity (optional)").fill(acme.entity);
  await page.getByRole("button", { name: "Compile context" }).click();
  await expect(page.getByTestId("compiled-context")).toContainText("annual");
  await expect(page.getByTestId("compiled-context")).not.toContainText("monthly billing plan");
  await expect(page.getByText("Unresolved conflicts in this context")).toHaveCount(0);
  await shot(page, "09-context-current-only");

  // 10. The graph shows the supersedes relationship.
  await openMemory(page, /annual billing plan/, "Graph");
  await expect(page.getByTestId("graph-summary")).toContainText("1 related memories");
  await expect(page.getByTestId("graph-canvas")).toContainText("supersedes");
  await shot(page, "10-memory-graph");

  // 11. Audit has the supersession; a reader agent cannot see the private note at all.
  await nav(page, "Security & Audit");
  await page.getByLabel("Action").fill("memory.supersede");
  await page.getByRole("button", { name: "Filter" }).click();
  await expect(page.getByTestId("audit-table")).toContainText("memory.supersede");
  await shot(page, "11a-audit");
  await page.getByRole("button", { name: "Lock" }).click();
  // A full page load at the memory's URL, as the reader: the server answers 404.
  await signIn(page, k.auditor, `/memories/${privateNote.id}`);
  await expect(page.getByRole("alert")).toContainText("Not found, or not readable");
  await nav(page, "Memory Explorer");
  await expect(page.getByTestId("memory-list")).not.toContainText("CFO prefers phone calls");
  await shot(page, "11b-reader-isolation");
});
