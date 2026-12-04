// Minimal direct API helpers for test setup (the app itself uses @persistora-labs/sdk).
// Test credentials live in process.env for this run only; they are never written to
// files, reports or screenshots.
export const API = process.env.PERSISTORA_TEST_URL ?? "http://127.0.0.1:8080";

export async function call<T>(key: string, method: string, path: string, body?: unknown): Promise<T> {
  const r = await fetch(`${API}${path}`, {
    method,
    headers: { authorization: `Bearer ${key}`, ...(body === undefined ? {} : { "content-type": "application/json" }) },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  if (!r.ok) throw new Error(`${method} ${path}: HTTP ${r.status} ${await r.text()}`);
  return (await r.json()) as T;
}

export interface Keys {
  admin: string;
  support: string;
  billing: string;
  auditor: string;
}

export function keys(): Keys {
  const raw = process.env.CVX_E2E_KEYS;
  if (!raw) throw new Error("global setup did not run");
  return JSON.parse(raw) as Keys;
}

export interface Memory {
  id: string;
  content: string;
  version: number;
  valid_from: string;
  valid_to?: string | null;
}

export const createMemory = (key: string, body: Record<string, unknown>) =>
  call<{ memory: Memory }>(key, "POST", "/v1/memories", { deduplicate: false, ...body }).then((r) => r.memory);
