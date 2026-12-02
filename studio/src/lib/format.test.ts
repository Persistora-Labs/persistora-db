import { describe, expect, it } from "vitest";
import { fmtFact, fromLocalInput, shortId, toLocalInput, validityState } from "./format";

describe("format", () => {
  it("shortens ids to their random tail and renders missing ones as a dash", () => {
    // Two UUIDv7 ids from the same millisecond share their prefix, not their tail.
    expect(shortId("01a238cf-b975-71b4-89a6-c9e825df7cef")).toBe("…25df7cef");
    expect(shortId("01a238cf-b975-71b4-8f00-0123456789ab")).toBe("…456789ab");
    expect(shortId(null)).toBe("—");
  });

  it("renders facts", () => {
    expect(fmtFact({ entity: "customer:acme", attribute: "billing_plan", value: "annual" })).toBe("customer:acme · billing_plan = annual");
    expect(fmtFact(null)).toBe("");
  });

  it("classifies validity at a reference time (valid_to is exclusive)", () => {
    const at = Date.parse("2026-06-01T00:00:00Z");
    expect(validityState({ valid_from: "2026-01-01T00:00:00Z", valid_to: null }, at)).toBe("current");
    expect(validityState({ valid_from: "2026-07-01T00:00:00Z", valid_to: null }, at)).toBe("future");
    expect(validityState({ valid_from: "2026-01-01T00:00:00Z", valid_to: "2026-06-01T00:00:00Z" }, at)).toBe("ended");
    expect(validityState({ valid_from: "2026-01-01T00:00:00Z", valid_to: "2026-06-01T00:00:01Z" }, at)).toBe("current");
  });

  it("round-trips datetime-local values to the second", () => {
    const iso = "2026-03-04T05:06:07.000Z";
    expect(fromLocalInput(toLocalInput(iso))).toBe(iso);
    expect(fromLocalInput("")).toBeUndefined();
    expect(fromLocalInput("not a date")).toBeUndefined();
  });
});
