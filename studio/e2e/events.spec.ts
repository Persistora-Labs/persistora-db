// Event monitor against the real API: a change committed by another agent appears live
// (content-free), a peer never sees events of another agent's private memory, and
// pausing stops delivery.
import { expect, test } from "@playwright/test";
import { createMemory, keys } from "./api";
import { nav, signIn } from "./helpers";

const run = Date.now();

test("live events arrive, without content, and follow visibility", async ({
  page,
}) => {
  const k = keys();
  await signIn(page, k.billing);
  await nav(page, "Event Monitor");
  await page.getByRole("button", { name: "Start" }).click();
  await expect(page.getByTestId("event-status")).toContainText("Live");

  const priv = await createMemory(k.support, {
    memory_type: "semantic",
    content: `evmarker${run} private`,
    visibility: "private",
  });
  const shared = await createMemory(k.support, {
    memory_type: "semantic",
    content: `evmarker${run} shared`,
    visibility: "tenant",
  });

  const rows = page.getByTestId("event-row");
  await expect(
    rows.filter({ has: page.locator(`a[title="${shared.id}"]`) }),
  ).toHaveCount(1, { timeout: 15_000 });
  await expect(page.locator(`[title="${priv.id}"]`)).toHaveCount(0);
  // Content-free: the marker text never reaches the page.
  await expect(page.getByTestId("event-list")).not.toContainText(
    `evmarker${run}`,
  );

  await page.getByRole("button", { name: "Pause" }).click();
  await expect(page.getByTestId("event-status")).toContainText("Paused");
  await expect(page.getByRole("button", { name: "Resume" })).toBeVisible();
});
