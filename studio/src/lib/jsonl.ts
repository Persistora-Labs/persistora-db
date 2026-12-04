// Client-side parsing of a JSONL batch import. Nothing here talks to the server: it only
// turns text into request objects and reports which lines could not be parsed, so a
// malformed file is caught before any request is sent. The server still validates every
// record (and is the only authority on what is accepted).
import type { CreateMemoryRequest } from "@persistora-labs/sdk";

/** The server's default `max_batch_items`. A deployment may configure fewer, in which case
 * the server rejects the request with a clear error. */
export const MAX_IMPORT_RECORDS = 500;

export interface ParsedLine {
  /** 1-based line number in the input. */
  line: number;
  record: CreateMemoryRequest;
}

export interface LineError {
  line: number;
  message: string;
}

export interface ParsedImport {
  records: ParsedLine[];
  errors: LineError[];
}

/** Parse JSONL: one JSON object per non-blank line. Blank lines are skipped. */
export function parseJsonl(text: string): ParsedImport {
  const records: ParsedLine[] = [];
  const errors: LineError[] = [];
  const lines = text.split(/\r?\n/);
  lines.forEach((raw, i) => {
    const line = i + 1;
    if (raw.trim() === "") return;
    let v: unknown;
    try {
      v = JSON.parse(raw);
    } catch (e) {
      errors.push({ line, message: `invalid JSON: ${e instanceof Error ? e.message : String(e)}` });
      return;
    }
    if (typeof v !== "object" || v === null || Array.isArray(v)) {
      errors.push({ line, message: "each line must be one JSON object" });
      return;
    }
    const o = v as Record<string, unknown>;
    if (typeof o.content !== "string" || typeof o.memory_type !== "string") {
      errors.push({ line, message: "needs string fields `memory_type` and `content`" });
      return;
    }
    records.push({ line, record: o as unknown as CreateMemoryRequest });
  });
  if (records.length > MAX_IMPORT_RECORDS) {
    errors.push({ line: records[MAX_IMPORT_RECORDS]?.line ?? 0, message: `at most ${MAX_IMPORT_RECORDS} records per import (one request, one transaction)` });
  }
  return { records, errors };
}
