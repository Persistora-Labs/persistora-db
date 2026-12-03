// Fails when two files differ (used to check that generated types are up to date).
import { readFileSync, rmSync } from "node:fs";

const [fresh, committed] = process.argv.slice(2);
const a = readFileSync(fresh, "utf8");
const b = readFileSync(committed, "utf8").replace(/\r\n/g, "\n");
rmSync(fresh);
if (a !== b) {
  console.error(`${committed} is out of date with docs/api/openapi.json: run \`npm run generate\``);
  process.exit(1);
}
console.log(`${committed} matches docs/api/openapi.json`);
