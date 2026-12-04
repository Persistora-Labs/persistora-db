import { describe, expect, it } from "vitest";
import {
  CognivexAbortError,
  CognivexApiError,
  CognivexClient,
  CognivexError,
  CognivexNetworkError,
  CognivexTimeoutError,
  PersistoraAbortError,
  PersistoraApiError,
  PersistoraClient,
  PersistoraError,
  PersistoraNetworkError,
  PersistoraTimeoutError,
} from "../../src/index.js";

describe("deprecated Cognivex* aliases", () => {
  it("are the Persistora* classes", () => {
    expect(CognivexClient).toBe(PersistoraClient);
    expect(CognivexError).toBe(PersistoraError);
    expect(CognivexApiError).toBe(PersistoraApiError);
    expect(CognivexTimeoutError).toBe(PersistoraTimeoutError);
    expect(CognivexAbortError).toBe(PersistoraAbortError);
    expect(CognivexNetworkError).toBe(PersistoraNetworkError);
  });

  it("construct a working client", () => {
    const c: CognivexClient = new CognivexClient({ baseUrl: "http://127.0.0.1:9" });
    expect(c).toBeInstanceOf(PersistoraClient);
  });
});
