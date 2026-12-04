// Deprecated pre-rebrand names (Persistora DB was called Cognivex DB). They are the same
// classes as the Persistora* exports, so `instanceof` checks work with either name.
// Change imports to the Persistora* names; these aliases will be removed in a future release.
import { PersistoraClient } from "./client.js";
import {
  PersistoraAbortError,
  PersistoraApiError,
  PersistoraError,
  PersistoraNetworkError,
  PersistoraTimeoutError,
} from "./errors.js";

/** @deprecated Use {@link PersistoraClient}. */
export const CognivexClient = PersistoraClient;
/** @deprecated Use {@link PersistoraClient}. */
export type CognivexClient = PersistoraClient;
/** @deprecated Use {@link PersistoraError}. */
export const CognivexError = PersistoraError;
/** @deprecated Use {@link PersistoraError}. */
export type CognivexError = PersistoraError;
/** @deprecated Use {@link PersistoraApiError}. */
export const CognivexApiError = PersistoraApiError;
/** @deprecated Use {@link PersistoraApiError}. */
export type CognivexApiError = PersistoraApiError;
/** @deprecated Use {@link PersistoraTimeoutError}. */
export const CognivexTimeoutError = PersistoraTimeoutError;
/** @deprecated Use {@link PersistoraTimeoutError}. */
export type CognivexTimeoutError = PersistoraTimeoutError;
/** @deprecated Use {@link PersistoraAbortError}. */
export const CognivexAbortError = PersistoraAbortError;
/** @deprecated Use {@link PersistoraAbortError}. */
export type CognivexAbortError = PersistoraAbortError;
/** @deprecated Use {@link PersistoraNetworkError}. */
export const CognivexNetworkError = PersistoraNetworkError;
/** @deprecated Use {@link PersistoraNetworkError}. */
export type CognivexNetworkError = PersistoraNetworkError;
