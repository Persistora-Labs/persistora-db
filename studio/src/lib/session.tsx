// The Studio session: one agent API key, held only inside a PersistoraClient instance in
// this module's React state. It is never written to localStorage, sessionStorage,
// IndexedDB, cookies, the URL or logs (see docs/STUDIO.md, threat model). Reloading
// the page, locking, an idle timeout or a 401 from the server all discard it. A key
// issued by rotating the signed-in agent's own keys is the one exception that outlives
// the session: it is held here, in React state only, until the lock screen has shown it
// once and it is used or dismissed.
import { type Agent, PersistoraApiError, PersistoraClient } from "@persistora-labs/sdk";
import { useQueryClient } from "@tanstack/react-query";
import { createContext, type ReactNode, useCallback, useContext, useEffect, useMemo, useRef, useState } from "react";

/** Lock after this much inactivity (no pointer or keyboard input). */
export const IDLE_LOCK_MS = 15 * 60 * 1000;

export type LockReason = "signed_out" | "idle" | "rejected" | "rotated";

interface Session {
  client: PersistoraClient;
  agent: Agent;
}

interface SessionApi {
  session: Session | null;
  lockReason: LockReason | null;
  /** A new key for the agent that was signed in, issued by rotating its own keys. */
  rotatedKey: string | null;
  signIn(apiKey: string): Promise<void>;
  lock(reason?: LockReason): void;
  /** The signed-in agent's keys were just rotated (its old keys are revoked): lock, and
   * keep `apiKey` for the lock screen to show once. */
  lockWithNewKey(apiKey: string): void;
  dismissRotatedKey(): void;
}

const Ctx = createContext<SessionApi | null>(null);

export function SessionProvider({ children }: { children: ReactNode }) {
  const queryClient = useQueryClient();
  const [session, setSession] = useState<Session | null>(null);
  const [lockReason, setLockReason] = useState<LockReason | null>(null);
  const [rotatedKey, setRotatedKey] = useState<string | null>(null);
  const idleTimer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);

  const lock = useCallback(
    (reason: LockReason = "signed_out") => {
      setSession(null);
      setLockReason(reason);
      // Drop every cached response: memory content must not outlive the session.
      queryClient.clear();
    },
    [queryClient],
  );

  const signIn = useCallback(async (apiKey: string) => {
    const client = new PersistoraClient({ baseUrl: "", apiKey: apiKey.trim(), timeoutMs: 15_000 });
    const agent = await client.agents.me();
    setSession({ client, agent });
    setLockReason(null);
    setRotatedKey(null);
  }, []);

  // Lock at once, before any request can go out with the revoked key: a refetch would
  // get 401 and lock anyway, unmounting the dialog that showed the only copy of the key.
  const lockWithNewKey = useCallback(
    (apiKey: string) => {
      setRotatedKey(apiKey);
      lock("rotated");
    },
    [lock],
  );
  const dismissRotatedKey = useCallback(() => setRotatedKey(null), []);

  // Idle lock.
  useEffect(() => {
    if (!session) return;
    const reset = () => {
      clearTimeout(idleTimer.current);
      idleTimer.current = setTimeout(() => lock("idle"), IDLE_LOCK_MS);
    };
    reset();
    const events = ["pointerdown", "keydown", "wheel", "touchstart"] as const;
    for (const e of events) window.addEventListener(e, reset, { passive: true });
    return () => {
      clearTimeout(idleTimer.current);
      for (const e of events) window.removeEventListener(e, reset);
    };
  }, [session, lock]);

  // A 401 on any request means the key was revoked or the agent disabled: lock.
  useEffect(() => {
    if (!session) return;
    const onError = (error: unknown) => {
      if (error instanceof PersistoraApiError && error.status === 401) lock("rejected");
    };
    const unsubQ = queryClient.getQueryCache().subscribe((ev) => {
      if (ev.type === "updated" && ev.action.type === "error") onError(ev.action.error);
    });
    const unsubM = queryClient.getMutationCache().subscribe((ev) => {
      if (ev.type === "updated" && ev.action.type === "error") onError(ev.action.error);
    });
    return () => {
      unsubQ();
      unsubM();
    };
  }, [session, queryClient, lock]);

  const value = useMemo(
    () => ({ session, lockReason, rotatedKey, signIn, lock, lockWithNewKey, dismissRotatedKey }),
    [session, lockReason, rotatedKey, signIn, lock, lockWithNewKey, dismissRotatedKey],
  );
  return <Ctx.Provider value={value}>{children}</Ctx.Provider>;
}

export function useSession(): SessionApi {
  const v = useContext(Ctx);
  if (!v) throw new Error("useSession outside SessionProvider");
  return v;
}

/** The signed-in session; only call below the sign-in gate. */
export function useClient(): { client: PersistoraClient; agent: Agent; isAdmin: boolean; canWrite: boolean } {
  const { session } = useSession();
  if (!session) throw new Error("no session");
  const role = session.agent.role;
  return { client: session.client, agent: session.agent, isAdmin: role === "admin", canWrite: role !== "reader" };
}
