import { type Page, expect } from "@playwright/test";
import { mkdirSync } from "node:fs";

/** Load `path` (a full page load: any previous session is gone) and sign in there. */
export async function signIn(page: Page, key: string, path = "/") {
  await page.goto(path);
  await page.getByLabel("Agent API key").fill(key);
  await page.getByRole("button", { name: "Sign in" }).click();
  await expect(page.getByTestId("whoami")).toBeVisible();
}

/** Open a memory from the Explorer list, then follow one of its links (Timeline, Graph). */
export async function openMemory(page: Page, text: RegExp, link?: "Timeline" | "Graph") {
  await nav(page, "Memory Explorer");
  await page.getByTestId("memory-list").getByRole("link", { name: text }).first().click();
  await expect(page.getByTestId("memory-detail")).toBeVisible();
  if (link) await page.getByTestId("memory-detail").getByRole("link", { name: link }).click();
}

export async function nav(page: Page, label: string) {
  await page.getByRole("navigation", { name: "Main" }).getByRole("link", { name: label }).click();
  await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
}

const SHOTS = "e2e-screenshots";
mkdirSync(SHOTS, { recursive: true });

/** Full-page screenshot kept as a CI artifact (docs/DEMO.md uses them). */
export async function shot(page: Page, name: string) {
  await page.screenshot({ path: `${SHOTS}/${name}.png`, fullPage: true });
}
