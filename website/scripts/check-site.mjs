// Post-build checks for the static site in dist/ (no network access needed):
//  1. every required page exists;
//  2. the homepage carries the exact headline and supporting message;
//  3. every internal link, image and stylesheet/script reference resolves to a built file
//     (and every #fragment on the same site exists);
//  4. no page loads third-party resources (scripts, styles, fonts, images, frames);
//  5. no placeholder text (lorem ipsum, TODO/TBD markers) is published;
//  6. every page has a title, a meta description and a canonical URL; images have alt text.
// Exits non-zero with a list of problems.
import { existsSync, readFileSync, readdirSync, statSync } from "node:fs";
import { join, relative, resolve, sep } from "node:path";

const dist = resolve(process.cwd(), "dist");
const rawBase = process.env.PERSISTORA_BASE ?? "/persistora-db";
const base = rawBase === "" || rawBase === "/" ? "/" : `/${rawBase.replace(/^\/+|\/+$/g, "")}/`;

const REQUIRED = [
  "", // home
  "why/",
  "features/",
  "architecture/",
  "quickstart/",
  "docker/",
  "kubernetes/",
  "studio/",
  "python-sdk/",
  "typescript-sdk/",
  "mcp/",
  "api/",
  "benchmarks/",
  "security/",
  "comparisons/",
  "roadmap/",
  "contributing/",
  "design-partners/",
  "demo/",
  "docs/",
];
const HEADLINE = "Persistora DB";
const TAGLINE = "The database for autonomous intelligence.";
const MESSAGE =
  "Persistent, governed and temporally aware memory infrastructure for AI agents.";

const problems = [];
const fail = (msg) => problems.push(msg);

if (!existsSync(dist)) {
  console.error("dist/ not found: run the build first");
  process.exit(1);
}

function walk(dir) {
  return readdirSync(dir).flatMap((name) => {
    const p = join(dir, name);
    return statSync(p).isDirectory() ? walk(p) : [p];
  });
}
const files = walk(dist);
const htmlFiles = files.filter((f) => f.endsWith(".html"));

for (const route of REQUIRED) {
  if (!existsSync(join(dist, route, "index.html"))) fail(`missing page: ${base}${route}`);
}
for (const extra of ["robots.txt", "sitemap-index.xml", "404.html", "favicon.svg"]) {
  if (!existsSync(join(dist, extra))) fail(`missing file: ${extra}`);
}

const home = existsSync(join(dist, "index.html")) ? readFileSync(join(dist, "index.html"), "utf8") : "";
if (!home.includes(HEADLINE)) fail("homepage: headline missing or changed");
if (!home.includes(TAGLINE)) fail("homepage: tagline missing or changed");
if (!home.includes(MESSAGE)) fail("homepage: supporting message missing or changed");
for (const action of ["Get started", "View GitHub repository", "Explore documentation", "See product demo"]) {
  if (!home.includes(action)) fail(`homepage: action "${action}" missing`);
}

/** Map a URL path on this site to a file in dist/, or null if it is outside the base. */
function fileFor(pathname) {
  if (!pathname.startsWith(base)) return null;
  let p = decodeURIComponent(pathname.slice(base.length));
  if (p === "" || p.endsWith("/")) p += "index.html";
  return join(dist, ...p.split("/"));
}

const idCache = new Map();
function idsOf(file) {
  if (!idCache.has(file)) {
    const html = readFileSync(file, "utf8");
    idCache.set(file, new Set([...html.matchAll(/\sid="([^"]+)"/g)].map((m) => m[1])));
  }
  return idCache.get(file);
}

const PLACEHOLDER = /lorem ipsum|\blorem\b|\bipsum\b|\bTODO\b|\bTBD\b|\bFIXME\b|\bXXX\b/i;
const THIRD_PARTY_TAG =
  /<(script|img|iframe|source|video|audio)\b[^>]*\ssrc="(https?:)?\/\/|<link\b[^>]*rel="(stylesheet|preload|modulepreload|icon)"[^>]*href="(https?:)?\/\/|@import\s+url\((["'])?(https?:)?\/\//gi;

for (const file of htmlFiles) {
  const rel = relative(dist, file).split(sep).join("/");
  const html = readFileSync(file, "utf8");
  const pageUrl = new URL(base + rel.replace(/index\.html$/, ""), "https://site.invalid");

  if (!/<title>[^<]+<\/title>/.test(html)) fail(`${rel}: no <title>`);
  if (!/<meta name="description" content="[^"]+"/.test(html)) fail(`${rel}: no meta description`);
  if (rel !== "404.html" && !/<link rel="canonical" href="https?:\/\/[^"]+"/.test(html)) fail(`${rel}: no canonical URL`);
  if (!/<html[^>]*\slang="/.test(html)) fail(`${rel}: <html> without lang`);

  for (const m of html.matchAll(/<img\b[^>]*>/g)) {
    if (!/\salt="[^"]*"/.test(m[0])) fail(`${rel}: <img> without alt: ${m[0].slice(0, 80)}`);
  }

  const text = html
    .replace(/<script[\s\S]*?<\/script>/g, "")
    .replace(/<style[\s\S]*?<\/style>/g, "")
    .replace(/<[^>]+>/g, " ");
  const ph = text.match(PLACEHOLDER);
  if (ph) fail(`${rel}: placeholder text "${ph[0]}"`);

  for (const m of html.matchAll(THIRD_PARTY_TAG)) fail(`${rel}: third-party resource: ${m[0].slice(0, 100)}`);

  for (const m of html.matchAll(/\s(?:href|src)="([^"]+)"/g)) {
    const raw = m[1].replace(/&amp;/g, "&");
    if (/^(mailto:|tel:|data:|javascript:)/i.test(raw)) continue;
    if (/^(https?:)?\/\//i.test(raw)) continue; // external links are not fetched here
    const url = new URL(raw, pageUrl);
    const target = fileFor(url.pathname);
    if (target === null) {
      fail(`${rel}: link outside the base path: ${raw}`);
      continue;
    }
    if (!existsSync(target)) {
      fail(`${rel}: broken link: ${raw}`);
      continue;
    }
    if (url.hash && url.hash.length > 1 && target.endsWith(".html")) {
      const id = decodeURIComponent(url.hash.slice(1));
      if (!idsOf(target).has(id)) fail(`${rel}: missing anchor: ${raw}`);
    }
  }
}

if (problems.length > 0) {
  console.error(`check-site: ${problems.length} problem(s)`);
  for (const p of problems) console.error(`  - ${p}`);
  process.exit(1);
}
console.log(
  `check-site: ${htmlFiles.length} HTML pages under base ${base}: required pages present, internal links and anchors resolve, no third-party resources, no placeholder text`,
);
