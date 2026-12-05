// Every screen fits a phone-width viewport without the page scrolling sideways, and every
// screen gets a full-page desktop screenshot (kept as a CI artifact).
//
// Regression: below the xl/lg breakpoints the page layouts were `grid` with no column
// template, so the single implicit `auto` track grew to the min-content width of wide
// tables (Security & Audit was 1,200px wide at 390px, Agents 412px) instead of letting
// the table's own scroll region scroll. Found by the 2026-12-04 pre-release E2E audit.
import { type Page, expect, test } from "@playwright/test";
import { createMemory, keys } from "./api";
import { nav, shot, signIn } from "./helpers";

const SCREENS = ["Dashboard", "Memory Explorer", "Batch Import", "Temporal Intelligence", "Conflict Resolution", "Consolidation", "Lifecycle", "Snapshots & Branches", "Context Playground", "Memory Graph", "SQL Playground", "Agents", "Event Monitor", "Security & Audit"];

async function horizontalOverflow(page: Page): Promise<number> {
  return page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
}

test("no screen scrolls sideways at 390px", async ({ page }) => {
  const k = keys();
  // Wide rows in the audit table and the agents table.
  await createMemory(k.admin, { memory_type: "semantic", content: "responsive layout probe" });
  await page.setViewportSize({ width: 390, height: 844 });
  await signIn(page, k.admin);
  const overflowing: string[] = [];
  for (const s of SCREENS) {
    await nav(page, s);
    await page.waitForLoadState("networkidle");
    const px = await horizontalOverflow(page);
    if (px > 1) overflowing.push(`${s}: ${px}px`);
  }
  expect(overflowing).toEqual([]);
});

test("full-page screenshot of every screen (desktop)", async ({ page }) => {
  await signIn(page, keys().admin);
  for (const [i, s] of SCREENS.entries()) {
    await nav(page, s);
    await page.waitForLoadState("networkidle");
    await shot(page, `screen-${String(i + 1).padStart(2, "0")}-${s.toLowerCase().replace(/[^a-z]+/g, "-")}`);
  }
});
