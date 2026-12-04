// Fails the build if the production bundle could carry a credential: an API key or
// operator token value, or a build-time variable that might hold one.
import { readdirSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";

const dist = new URL("../dist/", import.meta.url).pathname.replace(/^\/([A-Za-z]:)/, "$1");
const files = [];
(function walk(d) {
  for (const f of readdirSync(d)) {
    const p = join(d, f);
    if (statSync(p).isDirectory()) walk(p);
    else files.push(p);
  }
})(dist);

const forbidden = [
  [/cvx_[0-9a-f]{64}/, "an agent API key"],
  [/PERSISTORA_ADMIN_TOKEN/, "the operator token variable"],
  [/VITE_[A-Z_]*(KEY|TOKEN|SECRET)/, "a build-time secret variable"],
  [/\.map$/, "a source map"],
];
// Values of secrets present in the build environment must not appear either.
const secretValues = ["PERSISTORA_ADMIN_TOKEN", "PERSISTORA_TEST_ADMIN_TOKEN", "PERSISTORA_STUDIO_TEST_KEY"]
  .map((name) => [name, process.env[name]])
  .filter(([, v]) => v && v.length >= 16);

let bad = 0;
for (const f of files) {
  const text = /\.(js|css|html|json|svg|txt|map)$/.test(f) ? readFileSync(f, "utf8") : "";
  for (const [re, what] of forbidden) {
    if (re.test(f) || re.test(text)) {
      console.error(`check-bundle: ${f} contains ${what}`);
      bad++;
    }
  }
  for (const [name, value] of secretValues) {
    if (text.includes(value)) {
      console.error(`check-bundle: ${f} contains the value of ${name}`);
      bad++;
    }
  }
}
if (bad) process.exit(1);
console.log(`check-bundle: ${files.length} files, no credentials or source maps`);
