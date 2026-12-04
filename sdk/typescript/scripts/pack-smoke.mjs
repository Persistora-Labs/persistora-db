// Packs the SDK exactly as npm would publish it, installs the tarball into an empty
// project and imports it from plain ESM: catches missing files, broken `exports` and
// type declarations that are not shipped. Never publishes anything.
import { execFileSync } from "node:child_process";
import { mkdtempSync, readdirSync, writeFileSync, existsSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const npm = process.platform === "win32" ? "npm.cmd" : "npm";
const run = (args, cwd) =>
  execFileSync(npm, args, { cwd, stdio: ["ignore", "pipe", "inherit"], shell: process.platform === "win32" })
    .toString()
    .trim();

const pkgDir = resolve(".");
const out = mkdtempSync(join(tmpdir(), "persistora-sdk-pack-"));
try {
  run(["pack", "--pack-destination", out], pkgDir);
  const tgz = readdirSync(out).find((f) => f.endsWith(".tgz"));
  if (!tgz) throw new Error("npm pack produced no tarball");
  const listing = execFileSync("tar", ["-tzf", join(out, tgz)]).toString();
  for (const f of ["package/dist/index.js", "package/dist/index.d.ts", "package/README.md"]) {
    if (!listing.includes(f)) throw new Error(`tarball is missing ${f}`);
  }
  if (/package\/(src|test)\//.test(listing)) throw new Error("tarball ships sources or tests");
  const app = join(out, "app");
  run(["init", "-y"], out);
  execFileSync("node", ["-e", "require('fs').mkdirSync(process.argv[1])", app]);
  writeFileSync(join(app, "package.json"), JSON.stringify({ name: "smoke", type: "module", private: true }));
  run(["install", "--no-audit", "--no-fund", join(out, tgz)], app);
  writeFileSync(
    join(app, "smoke.mjs"),
    [
      'import { PersistoraClient, PersistoraError, VERSION } from "@persistora-labs/sdk";',
      'const c = new PersistoraClient({ baseUrl: "http://127.0.0.1:9", timeoutMs: 500, maxRetries: 0 });',
      'if (typeof c.memories.create !== "function") throw new Error("memories.create missing");',
      'if (!VERSION) throw new Error("VERSION missing");',
      "try { await c.health(); throw new Error('expected a network error'); }",
      "catch (e) { if (!(e instanceof PersistoraError)) throw e; }",
      'console.log("pack smoke ok", VERSION);',
    ].join("\n"),
  );
  if (!existsSync(join(app, "node_modules", "@persistora-labs", "sdk", "dist", "index.d.ts"))) {
    throw new Error("type declarations not installed");
  }
  console.log(execFileSync("node", ["smoke.mjs"], { cwd: app }).toString().trim());
} finally {
  rmSync(out, { recursive: true, force: true });
}
