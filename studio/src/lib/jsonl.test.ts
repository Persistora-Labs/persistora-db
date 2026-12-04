import { describe, expect, it } from "vitest";
import { MAX_IMPORT_RECORDS, parseJsonl } from "./jsonl";
import { splitByCodePoints } from "./format";

describe("parseJsonl", () => {
  it("keeps line numbers, skips blank lines and reports bad lines", () => {
    const text = [
      '{"memory_type":"semantic","content":"a"}',
      "",
      "{not json",
      "[1,2]",
      '{"memory_type":"episodic"}',
      '{"memory_type":"episodic","content":"b","visibility":"tenant"}\r',
    ].join("\n");
    const r = parseJsonl(text);
    expect(r.records.map((x) => [x.line, x.record.content])).toEqual([
      [1, "a"],
      [6, "b"],
    ]);
    expect(r.errors.map((e) => e.line)).toEqual([3, 4, 5]);
  });

  it("refuses more records than one batch holds", () => {
    const line = '{"memory_type":"semantic","content":"x"}';
    const r = parseJsonl(Array(MAX_IMPORT_RECORDS + 1).fill(line).join("\n"));
    expect(r.errors).toHaveLength(1);
    expect(r.errors[0]?.line).toBe(MAX_IMPORT_RECORDS + 1);
  });
});

describe("splitByCodePoints", () => {
  it("counts code points, not UTF-16 units", () => {
    // "😀" is one code point but two UTF-16 units.
    expect(splitByCodePoints("😀ab😀cd", 1, 4)).toEqual(["😀", "ab😀", "cd"]);
  });
  it("clamps out-of-range offsets", () => {
    expect(splitByCodePoints("abc", 2, 99)).toEqual(["ab", "c", ""]);
    expect(splitByCodePoints("abc", 5, 1)).toEqual(["abc", "", ""]);
  });
});
