// Reads the repository's OpenAPI document (docs/api/openapi.json, generated from the
// server code by `persistora-server openapi`) at build time and turns it into plain data
// for the API reference page. Nothing is hand-copied: the page always matches the file.
import { readFileSync } from "node:fs";
import { resolve } from "node:path";

type Json = Record<string, any>;

export interface Param {
  name: string;
  in: string;
  required: boolean;
  type: TypeRef[];
  description?: string;
}
export interface ResponseInfo {
  status: string;
  description?: string;
  type: TypeRef[];
}
export interface Operation {
  id: string;
  method: string;
  path: string;
  summary: string;
  tag: string;
  auth: string[];
  params: Param[];
  body?: { required: boolean; type: TypeRef[] };
  responses: ResponseInfo[];
}
export interface Property {
  name: string;
  required: boolean;
  type: TypeRef[];
  description?: string;
}
export interface SchemaInfo {
  name: string;
  description?: string;
  kind: string;
  enumValues?: string[];
  properties: Property[];
  variants?: TypeRef[][];
}
/** A type expression piece: plain text, or a link to a component schema. */
export type TypeRef = { text: string } | { schema: string };

export interface ApiSpec {
  title: string;
  version: string;
  openapi: string;
  description?: string;
  tags: { name: string; description?: string; operations: Operation[] }[];
  schemas: SchemaInfo[];
  operationCount: number;
  sourcePath: string;
}

const METHODS = ["get", "post", "put", "patch", "delete"];

const AUTH_LABELS: Record<string, string> = {
  api_key: "Agent API key",
  admin_token: "Operator token",
};

function refName(ref: string): string {
  return ref.replace("#/components/schemas/", "");
}

/** Render a JSON Schema as a short type expression, e.g. `string (uuid) | null`. */
export function typeOf(schema: Json | undefined): TypeRef[] {
  if (!schema) return [{ text: "—" }];
  if (schema.$ref) return [{ schema: refName(schema.$ref) }];
  const join = (parts: TypeRef[][]): TypeRef[] =>
    parts.flatMap((p, i) => (i === 0 ? p : [{ text: " | " }, ...p]));
  if (Array.isArray(schema.oneOf)) return join(schema.oneOf.map((s: Json) => typeOf(s)));
  if (Array.isArray(schema.anyOf)) return join(schema.anyOf.map((s: Json) => typeOf(s)));
  if (Array.isArray(schema.enum)) return [{ text: schema.enum.map((v: unknown) => JSON.stringify(v)).join(" | ") }];
  const types: string[] = Array.isArray(schema.type) ? schema.type : schema.type ? [schema.type] : [];
  if (types.length === 0) return [{ text: schema.additionalProperties ? "object" : "any" }];
  return join(
    types.map((t): TypeRef[] => {
      if (t === "array") return [{ text: "array of " }, ...typeOf(schema.items)];
      if (t === "object" && schema.additionalProperties && typeof schema.additionalProperties === "object") {
        return [{ text: "map of " }, ...typeOf(schema.additionalProperties)];
      }
      if (t !== "null" && schema.format) return [{ text: `${t} (${schema.format})` }];
      return [{ text: t }];
    }),
  );
}

function responseType(resp: Json): TypeRef[] {
  const content = resp.content ?? {};
  const media = content["application/json"] ?? content[Object.keys(content)[0] ?? ""];
  if (!media) return [{ text: "no body" }];
  return typeOf(media.schema);
}

export function loadSpec(): ApiSpec {
  const sourcePath =
    process.env.PERSISTORA_OPENAPI_PATH || resolve(process.cwd(), "..", "docs", "api", "openapi.json");
  const doc: Json = JSON.parse(readFileSync(sourcePath, "utf8"));

  const tagOrder: { name: string; description?: string }[] = (doc.tags ?? []).map((t: Json) => ({
    name: t.name,
    description: t.description,
  }));
  const byTag = new Map<string, Operation[]>();

  let operationCount = 0;
  for (const [path, item] of Object.entries<Json>(doc.paths ?? {})) {
    const shared: Json[] = item.parameters ?? [];
    for (const method of METHODS) {
      const op: Json | undefined = item[method];
      if (!op) continue;
      operationCount++;
      const tag = op.tags?.[0] ?? "other";
      const params: Param[] = [...shared, ...(op.parameters ?? [])].map((p: Json) => ({
        name: p.name,
        in: p.in,
        required: Boolean(p.required),
        type: typeOf(p.schema),
        description: p.description,
      }));
      const bodyMedia = op.requestBody?.content?.["application/json"];
      const auth = (op.security ?? []).flatMap((req: Json) => Object.keys(req)).map((k: string) => AUTH_LABELS[k] ?? k);
      const operation: Operation = {
        id: op.operationId ?? `${method}-${path}`,
        method: method.toUpperCase(),
        path,
        summary: op.summary ?? op.description ?? "",
        tag,
        auth,
        params,
        body: bodyMedia ? { required: Boolean(op.requestBody.required), type: typeOf(bodyMedia.schema) } : undefined,
        responses: Object.entries<Json>(op.responses ?? {}).map(([status, resp]) => ({
          status,
          description: resp.description,
          type: responseType(resp),
        })),
      };
      if (!byTag.has(tag)) byTag.set(tag, []);
      byTag.get(tag)!.push(operation);
    }
  }
  for (const name of byTag.keys()) {
    if (!tagOrder.some((t) => t.name === name)) tagOrder.push({ name });
  }

  const schemas: SchemaInfo[] = Object.entries<Json>(doc.components?.schemas ?? {})
    .sort(([a], [b]) => a.localeCompare(b))
    .map(([name, s]) => {
      const required = new Set<string>(s.required ?? []);
      const properties: Property[] = Object.entries<Json>(s.properties ?? {}).map(([pname, p]) => ({
        name: pname,
        required: required.has(pname),
        type: typeOf(p),
        description: p.description,
      }));
      const kind = Array.isArray(s.enum)
        ? "enum"
        : Array.isArray(s.oneOf)
          ? "one of"
          : Array.isArray(s.type)
            ? s.type.join(" | ")
            : (s.type ?? "schema");
      return {
        name,
        description: s.description,
        kind,
        enumValues: Array.isArray(s.enum) ? s.enum.map((v: unknown) => String(v)) : undefined,
        properties,
        variants: Array.isArray(s.oneOf) ? s.oneOf.map((v: Json) => typeOf(v)) : undefined,
      };
    });

  return {
    title: doc.info?.title ?? "API",
    version: doc.info?.version ?? "",
    openapi: doc.openapi ?? "",
    description: doc.info?.description,
    tags: tagOrder
      .map((t) => ({ ...t, operations: byTag.get(t.name) ?? [] }))
      .filter((t) => t.operations.length > 0),
    schemas,
    operationCount,
    sourcePath,
  };
}

/** Minimal, safe inline Markdown for OpenAPI descriptions: escapes HTML, then `code` and **bold**. */
export function inlineMarkdown(text: string | undefined): string {
  if (!text) return "";
  const escaped = text
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
  return escaped
    .replace(/`([^`]+)`/g, "<code>$1</code>")
    .replace(/\*\*([^*]+)\*\*/g, "<strong>$1</strong>")
    .replace(/\n/g, " ");
}

export function anchorFor(op: Operation): string {
  return `op-${op.id.replace(/[^a-zA-Z0-9_-]/g, "-")}`;
}
export function schemaAnchor(name: string): string {
  return `schema-${name}`;
}
