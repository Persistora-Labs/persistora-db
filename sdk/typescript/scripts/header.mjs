// Prepends a "generated" banner to the openapi-typescript output and normalizes line
// endings, so the drift check is byte-for-byte across platforms.
import { readFileSync, writeFileSync } from "node:fs";

const path = process.argv[2];
const body = readFileSync(path, "utf8").replace(/\r\n/g, "\n");
const banner =
  "// GENERATED from docs/api/openapi.json by `npm run generate` (openapi-typescript).\n" +
  "// Do not edit by hand: change the server's wire types, regenerate the OpenAPI document,\n" +
  "// then run `npm run generate`. CI fails if this file is out of date.\n\n";
writeFileSync(path, body.startsWith("// GENERATED") ? body : banner + body);
