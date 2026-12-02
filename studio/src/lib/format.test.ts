import { describe, expect, it } from "vitest";
import { fmtFact, fromLocalInput, shortId, toLocalInput, validityState } from "./format";

describe("format", () => {
  it("shortens ids and renders missing ones as a dash", () => {
    expect(shortId("0123456789abcdef")).toBe("01234567");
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
