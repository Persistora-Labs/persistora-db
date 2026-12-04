// Automated accessibility checks (axe-core, WCAG 2.1 A/AA rules) on every screen, in
// both themes. Serious and critical violations fail the test.
import AxeBuilder from "@axe-core/playwright";
import { type Page, expect, test } from "@playwright/test";
import { keys } from "./api";
import { nav, signIn } from "./helpers";

const SCREENS = ["Dashboard", "Memory Explorer", "Batch Import", "Temporal Intelligence", "Conflict Resolution", "Consolidation", "Lifecycle", "Snapshots & Branches", "Context Playground", "Memory Graph", "SQL Playground", "Agents", "Event Monitor", "Security & Audit"];

async function audit(page: Page, label: string) {
  const r = await new AxeBuilder({ page }).withTags(["wcag2a", "wcag2aa", "wcag21a", "wcag21aa"]).analyze();
  const bad = r.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
  expect(bad.map((v) => `${label}: ${v.id} (${v.impact}) ${v.nodes.map((n) => n.target.join(" ")).slice(0, 3).join(", ")}`)).toEqual([]);
}

for (const scheme of ["light", "dark"] as const) {
  test(`no serious accessibility violations (${scheme})`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: scheme });
    await page.goto("/");
    await audit(page, `sign-in/${scheme}`);
    await signIn(page, keys().admin);
    for (const s of SCREENS) {
      await nav(page, s);
      await page.waitForLoadState("networkidle");
      await audit(page, `${s}/${scheme}`);
    }
  });
}

test("keyboard: skip link and focusable navigation", async ({ page }) => {
  await signIn(page, keys().admin);
  await page.keyboard.press("Tab");
  await expect(page.getByRole("link", { name: "Skip to content" })).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(page).toHaveURL(/#main$/);
});
