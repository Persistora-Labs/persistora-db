// The Studio part of the canonical quickstart (docs/QUICKSTART.md §3–§4), step by step,
// as a first-time evaluator does it: a brand-new tenant, the evaluator's own structured
// fact typed into the form, a conflicting fact from a second agent, a writer who may not
// resolve it, the tenant admin who does, then the timeline and the audit log. Plus the
// first-run screens at phone width. Runs against a real server; its own tenant.
import { type Page, expect, test } from "@playwright/test";
import { API } from "./api";
import { nav, signIn } from "./helpers";

interface Fresh {
  admin: string;
  support: string;
  billing: string;
  auditor: string;
}

let fresh: Fresh;

test.beforeAll(async () => {
  const op = process.env.PERSISTORA_TEST_ADMIN_TOKEN;
  if (!op) throw new Error("PERSISTORA_TEST_ADMIN_TOKEN is required");
  const post = async (key: string, path: string, body: unknown) => {
    const r = await fetch(`${API}${path}`, {
      method: "POST",
      headers: { authorization: `Bearer ${key}`, "content-type": "application/json" },
      body: JSON.stringify(body),
    });
    if (!r.ok) throw new Error(`POST ${path}: HTTP ${r.status}`);
    return (await r.json()) as { api_key: string };
  };
  const admin = (await post(op, "/v1/admin/tenants", { name: `onboarding-e2e-${Date.now()}` })).api_key;
  const agent = async (name: string, role: string) => (await post(admin, "/v1/agents", { name, role })).api_key;
  fresh = { admin, support: await agent("support-agent", "writer"), billing: await agent("billing-agent", "writer"), auditor: await agent("auditor", "reader") };
});

async function lock(page: Page) {
  await page.getByRole("button", { name: "Lock" }).click();
  await expect(page.getByLabel("Agent API key")).toBeVisible();
}

async function newFact(page: Page, content: string, value: string) {
  await page.getByRole("button", { name: "New memory" }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByLabel("Visibility").selectOption("tenant");
  await dialog.getByLabel("Content").fill(content);
  await dialog.getByLabel("Entity").fill("customer:globex");
  await dialog.getByLabel("Attribute").fill("support_tier");
  await dialog.getByLabel("Value").fill(value);
  await dialog.getByRole("button", { name: "Create memory" }).click();
  await expect(dialog).toBeHidden();
  await expect(page.getByTestId("memory-detail")).toContainText(`customer:globex`);
  await expect(page.getByTestId("memory-detail")).toContainText(value);
}

test("first run: a fact, a conflict, an authorized correction, history and audit", async ({ page }) => {
  test.setTimeout(180_000);

  // §3 A wrong key is refused with a readable message; the printed key signs in.
  await page.goto("/");
  await page.getByLabel("Agent API key").fill(`cvx_${"0".repeat(64)}`);
  await page.getByRole("button", { name: "Sign in" }).click();
  await expect(page.getByRole("alert")).toContainText("The key was not accepted");
  await signIn(page, fresh.support);
  await expect(page.getByTestId("whoami")).toContainText("support-agent (writer)");

  // A new tenant: empty states say what to do next, not "no match".
  await nav(page, "Memory Explorer");
  await expect(page.getByText("No memories this agent can read yet. Create one with New memory")).toBeVisible();
  await nav(page, "Conflict Resolution");
  await expect(page.getByText("No open conflicts among the facts this agent can read.")).toBeVisible();

  // §4.1 The support agent stores a structured fact. A partial fact is refused first.
  await nav(page, "Memory Explorer");
  await page.getByRole("button", { name: "New memory" }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByLabel("Content").fill("Globex is on the standard support tier.");
  await dialog.getByLabel("Entity").fill("customer:globex");
  await dialog.getByRole("button", { name: "Create memory" }).click();
  await expect(dialog.getByRole("alert")).toContainText("missing: attribute, value");
  await dialog.getByRole("button", { name: "Cancel" }).click();
  await newFact(page, "Globex is on the standard support tier.", "standard");
  await expect(page.getByTestId("memory-version")).toHaveText("1");

  // §4.2 The billing agent retrieves it, then records a conflicting value.
  await lock(page);
  await signIn(page, fresh.billing);
  await nav(page, "Memory Explorer");
  await page.getByLabel("Fact entity").fill("customer:globex");
  await expect(page.getByTestId("memory-list")).toContainText("Globex is on the standard support tier.");
  await newFact(page, "Globex upgraded to the premium support tier.", "premium");

  // §4.3 The conflict is reported; this writer does not own the older statement.
  await nav(page, "Conflict Resolution");
  await page.getByTestId("conflict-groups").getByRole("button", { name: /customer:globex/ }).click();
  const assessment = page.getByTestId("assessments").locator("li").first();
  await expect(assessment).toContainText("contradiction");
  await expect(assessment.getByRole("button", { name: /^Supersede/ })).toBeDisabled();
  await expect(assessment.getByTestId("supersede-not-allowed")).toContainText("Only the agent that owns");

  // §4.4 The tenant admin supersedes it, behind a confirmation.
  await lock(page);
  await signIn(page, fresh.admin);
  await nav(page, "Conflict Resolution");
  await page.getByTestId("conflict-groups").getByRole("button", { name: /customer:globex/ }).click();
  const adminView = page.getByTestId("assessments").locator("li").first();
  await adminView.getByRole("button", { name: /^Supersede/ }).click();
  await expect(page.getByRole("dialog")).toContainText("Nothing is deleted");
  await page.getByRole("dialog").getByRole("button", { name: "Supersede" }).click();
  await expect(page.getByTestId("resolution-done")).toBeVisible();
  await nav(page, "Conflict Resolution");
  await expect(page.getByText("No open conflicts among the facts this agent can read.")).toBeVisible();

  // §4.5 Current state, history and audit.
  await nav(page, "Memory Explorer");
  await page.getByLabel("Fact entity").fill("customer:globex");
  await page.getByTestId("memory-list").getByRole("link", { name: /premium support tier/ }).first().click();
  await page.getByTestId("memory-detail").getByRole("link", { name: "Timeline" }).click();
  await expect(page.getByTestId("valid-at-answer")).toContainText("premium");
  await expect(page.getByTestId("valid-at-answer")).not.toContainText("standard");
  await nav(page, "Memory Explorer");
  await page.getByLabel("Fact entity").fill("customer:globex");
  await page.getByTestId("memory-list").getByRole("link", { name: /standard support tier/ }).first().click();
  await expect(page.getByTestId("memory-version")).toHaveText("2");
  await expect(page.getByTestId("version-list")).toContainText("superseded by");
  await nav(page, "Security & Audit");
  await page.getByLabel("Action").fill("memory.supersede");
  await page.getByRole("button", { name: "Filter" }).click();
  await expect(page.getByTestId("audit-table")).toContainText("memory.supersede");
  await expect(page.getByTestId("audit-table")).toContainText("success");
});

test("first-run screens fit a phone (390px): sign-in, empty explorer, new-memory dialog", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  const overflow = () => page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
  await page.goto("/");
  await expect(page.getByLabel("Agent API key")).toBeVisible();
  expect(await overflow()).toBeLessThanOrEqual(1);
  await signIn(page, fresh.auditor);
  await nav(page, "Memory Explorer");
  await expect(page.getByText("read-only role")).toBeVisible();
  expect(await overflow()).toBeLessThanOrEqual(1);
  await page.getByRole("button", { name: "Lock" }).click();
  await signIn(page, fresh.support);
  await nav(page, "Memory Explorer");
  await page.getByRole("button", { name: "New memory" }).click();
  const dialog = page.getByRole("dialog");
  for (const label of ["Content", "Entity", "Attribute", "Value"]) {
    const box = await dialog.getByLabel(label).boundingBox();
    expect(box, label).not.toBeNull();
    expect(box!.x, `${label} starts on screen`).toBeGreaterThanOrEqual(0);
    expect(box!.x + box!.width, `${label} ends on screen`).toBeLessThanOrEqual(390);
  }
  expect(await overflow()).toBeLessThanOrEqual(1);
  // Keyboard: Escape closes the dialog and focus returns to the page.
  await page.keyboard.press("Escape");
  await expect(dialog).toBeHidden();
});
