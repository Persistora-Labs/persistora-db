// Stored XSS end to end: hostile memory content, sources, facts, metadata, change
// reasons and relationship reasons are written through the real API, then browsed in
// Studio (the container, with its CSP) on every screen that shows them. Nothing may
// execute (no dialog, no global marker, no CSP violation or page error), no element or
// attribute may come from stored data, and the payloads must be visible as text.
import { type Page, expect, test } from "@playwright/test";
import { API, call, createMemory, keys } from "./api";
import { nav, openMemory, signIn } from "./helpers";

const P = {
  img: `<img src=x onerror="alert('img');window.__cvxXss='img'">`,
  script: `<script>alert('script');window.__cvxXss='script'</script>`,
  js: `javascript:alert('js')`,
  style: `</style><style>*{display:none}</style>`,
  svg: `<svg onload="alert('svg')"><circle r="1"></circle></svg>`,
  iframe: `<iframe srcdoc="<script>parent.alert('iframe')</script>"></iframe>`,
  md: `[click me](javascript:alert('md')) ![x](x" onerror="alert('md2'))`,
  tag: `<b id="cvx-injected" class="cvx-injected">bold</b>`,
  link: `<a href="https://evil.example/steal">steal</a>`,
};
const ALL = Object.values(P).join(" ");

/** Structural check of the live DOM; returns every violation found. */
async function violations(page: Page): Promise<string[]> {
  return page.evaluate(() => {
    const out: string[] = [];
    const marker = (window as unknown as { __cvxXss?: unknown }).__cvxXss;
    if (marker !== undefined) out.push(`script executed: ${String(marker)}`);
    if (document.getElementById("cvx-injected") || document.querySelector(".cvx-injected")) out.push("injected element");
    const banned = new Set(["SCRIPT", "IFRAME", "OBJECT", "EMBED", "FRAME", "BASE", "STYLE", "META", "LINK"]);
    const urlAttrs = new Set(["href", "src", "xlink:href", "action", "formaction", "srcdoc", "data"]);
    for (const el of Array.from(document.body.querySelectorAll("*"))) {
      if (banned.has(el.tagName.toUpperCase())) out.push(`<${el.tagName}> in body`);
      if (el.tagName === "IMG" && el.getAttribute("src") !== "/favicon.svg") out.push(`img src=${el.getAttribute("src")}`);
      for (const a of Array.from(el.attributes)) {
        const name = a.name.toLowerCase();
        if (name.startsWith("on")) out.push(`${name} on <${el.tagName}>`);
        if (urlAttrs.has(name) && (/javascript:/i.test(a.value.replace(/\s/g, "")) || a.value.includes("evil.example") || a.value.includes("<"))) {
          out.push(`${name}=${a.value} on <${el.tagName}>`);
        }
      }
    }
    return out;
  });
}

test("stored XSS payloads are shown as text on every screen and never execute", async ({ page }) => {
  const k = keys();
  const marker = `xss${Date.now()}`;
  const dialogs: string[] = [];
  page.on("dialog", (d) => {
    dialogs.push(d.message());
    void d.dismiss();
  });
  const errors: string[] = [];
  page.on("console", (m) => {
    if (m.type() === "error") errors.push(m.text());
  });
  page.on("pageerror", (e) => errors.push(e.message));
  const inert = async (where: string) => expect(await violations(page), where).toEqual([]);

  // Agent and tenant names are identifiers: the server refuses markup in them.
  const bad = await fetch(`${API}/v1/agents`, {
    method: "POST",
    headers: { authorization: `Bearer ${k.admin}`, "content-type": "application/json" },
    body: JSON.stringify({ name: `agent${P.img}`, role: "reader" }),
  });
  expect(bad.status).toBe(400);

  const entity = `customer:${marker}${P.svg}`;
  const first = await createMemory(k.support, {
    memory_type: "semantic",
    visibility: "tenant",
    content: `${marker} first ${ALL}`,
    source: `crm ${P.img} ${P.link}`,
    fact: { entity, attribute: `plan${P.style}`, value: `annual ${P.script}` },
    metadata: { html: P.img, [P.svg]: P.js },
    provenance: { origin: P.md },
  });
  const second = await createMemory(k.billing, {
    memory_type: "semantic",
    visibility: "tenant",
    content: `${marker} second ${P.svg} ${P.tag}`,
    source: P.iframe,
    fact: { entity, attribute: `plan${P.style}`, value: `monthly ${P.iframe}` },
  });
  const edited = `${marker} first edited ${ALL}`;
  await call(k.support, "PATCH", `/v1/memories/${first.id}`, { content: edited, change_reason: `reason ${P.iframe} ${P.img}` });
  await call(k.support, "POST", `/v1/memories/${first.id}/relationships`, { target_id: second.id, relation_type: "related_to", reason: P.img });

  await signIn(page, k.admin);
  await inert("dashboard");

  // Explorer: list and detail (content, fact, source, metadata, version history).
  await openMemory(page, new RegExp(`${marker} first edited`));
  await expect(page.getByTestId("memory-content")).toHaveText(edited);
  await expect(page.getByTestId("version-list")).toContainText(`reason ${P.iframe} ${P.img}`);
  await expect(page.getByTestId("memory-detail")).toContainText(`crm ${P.img} ${P.link}`);
  await page.getByText("Metadata and provenance").click();
  await expect(page.getByLabel("Metadata and provenance")).toContainText(JSON.stringify(P.img));
  await inert("explorer detail");

  // Search results.
  await page.getByLabel("Search (keyword + vector, explainable ranking)").fill(marker);
  await page.getByRole("button", { name: "Search" }).click();
  await expect(page.getByTestId("memory-list")).toContainText(`${marker} second ${P.svg}`);
  await inert("search results");

  // Temporal: fact timeline, valid-at answer, as-of read.
  await page.getByRole("button", { name: "Clear" }).click();
  await openMemory(page, new RegExp(`${marker} first edited`), "Timeline");
  await expect(page.getByTestId("fact-timeline")).toContainText(`monthly ${P.iframe}`);
  await expect(page.getByTestId("valid-at-answer")).toContainText(`annual ${P.script}`);
  await page.getByRole("button", { name: /read as of/ }).first().click();
  await expect(page.getByTestId("as-of-result")).toContainText(`${marker} first`);
  await inert("temporal");

  // Graph: node labels and the selected memory.
  await openMemory(page, new RegExp(`${marker} first edited`), "Graph");
  await expect(page.getByTestId("graph-canvas")).toContainText(`${marker} second`);
  await inert("graph");

  // Conflicts: the group and its server-side assessment.
  await nav(page, "Conflict Resolution");
  await page.getByTestId("conflict-groups").getByRole("button", { name: new RegExp(marker) }).click();
  await expect(page.getByTestId("assessments")).toContainText(`monthly ${P.iframe}`);
  await expect(page.getByTestId("assessments")).toContainText(`annual ${P.script}`);
  await inert("conflicts");

  // Context playground: text and messages formats.
  await nav(page, "Context Playground");
  await page.getByLabel("Query").fill(marker);
  // The first memory carries every payload and is long: raise the budget so it is
  // included rather than omitted as over budget.
  await page.getByLabel(/Token budget/).fill("4000");
  await page.getByRole("button", { name: "Compile context" }).click();
  await expect(page.getByTestId("compiled-context")).toContainText(`${marker} first edited`);
  await expect(page.getByTestId("compiled-context")).toContainText(`${marker} second ${P.svg}`);
  await inert("context text");
  await page.getByLabel("Format").selectOption("messages");
  await page.getByRole("button", { name: "Compile context" }).click();
  await expect(page.getByTestId("compiled-context")).toContainText('"role": "system"');
  await inert("context messages");

  for (const label of ["Security & Audit", "Agents", "Dashboard"]) {
    await nav(page, label);
    await inert(label);
  }

  expect(dialogs, "a payload opened a dialog").toEqual([]);
  expect(errors, "console errors or page errors (CSP violations included)").toEqual([]);
});
