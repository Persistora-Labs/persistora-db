import type { Fact, Memory } from "@persistora-labs/sdk";

/**
 * Short form of an id for display. Ids are UUIDv7, whose leading digits are a timestamp
 * (identical for records created in the same moment), so show the random tail instead.
 */
export const shortId = (id: string | null | undefined): string => (id ? `…${id.replace(/-/g, "").slice(-8)}` : "—");

export function fmtTime(iso: string | null | undefined): string {
  if (!iso) return "—";
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso;
  return d.toLocaleString(undefined, { dateStyle: "medium", timeStyle: "medium" });
}

export function fmtRelative(iso: string | null | undefined, now = Date.now()): string {
  if (!iso) return "—";
  const s = Math.round((new Date(iso).getTime() - now) / 1000);
  const abs = Math.abs(s);
  const rtf = new Intl.RelativeTimeFormat(undefined, { numeric: "auto" });
  if (abs < 60) return rtf.format(s, "second");
  if (abs < 3600) return rtf.format(Math.round(s / 60), "minute");
  if (abs < 86_400) return rtf.format(Math.round(s / 3600), "hour");
  return rtf.format(Math.round(s / 86_400), "day");
}

export const fmtFact = (f: Fact | null | undefined): string => (f ? `${f.entity} · ${f.attribute} = ${f.value}` : "");

export const fmtNum = (n: number | null | undefined): string => (n == null ? "—" : n.toLocaleString());

/** Validity as stated by the memory (valid time), not when it was recorded. */
export function validityState(m: Pick<Memory, "valid_from" | "valid_to">, at = Date.now()): "current" | "future" | "ended" {
  if (new Date(m.valid_from).getTime() > at) return "future";
  if (m.valid_to && new Date(m.valid_to).getTime() <= at) return "ended";
  return "current";
}

/** `datetime-local` input value <-> ISO string (local time zone). */
export function toLocalInput(iso: string): string {
  const d = new Date(iso);
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}T${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`;
}

export function fromLocalInput(v: string): string | undefined {
  if (!v) return undefined;
  const d = new Date(v);
  return Number.isNaN(d.getTime()) ? undefined : d.toISOString();
}

/**
 * Split `text` at `[start, end)` counted in Unicode scalar values (code points), as the
 * server reports segment and excerpt offsets. JavaScript strings index UTF-16 code
 * units, so slicing them directly would cut astral characters (emoji, some CJK) in half
 * and shift every later offset. Out-of-range offsets are clamped.
 */
export function splitByCodePoints(text: string, start: number, end: number): [string, string, string] {
  const cps = Array.from(text);
  const s = Math.max(0, Math.min(start, cps.length));
  const e = Math.max(s, Math.min(end, cps.length));
  return [cps.slice(0, s).join(""), cps.slice(s, e).join(""), cps.slice(e).join("")];
}
