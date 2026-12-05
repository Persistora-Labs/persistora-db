import { PersistoraApiError } from "@persistora-labs/sdk";
import { type FormEvent, useRef, useState } from "react";
import { OneTimeKey } from "../components/OneTimeKey";
import { Button, ErrorNotice, Field, Input } from "../components/ui";
import { IDLE_LOCK_MS, useSession } from "../lib/session";
import { useTheme } from "../lib/theme";

const REASONS = {
  signed_out: "Locked. The key was discarded from memory.",
  idle: `Locked after ${IDLE_LOCK_MS / 60_000} minutes without activity. The key was discarded from memory.`,
  rejected: "The server rejected the key (revoked, or the agent was disabled). Sign in again.",
  rotated: "Your agent's keys were rotated: the key this session used is revoked. Copy the new key now, then sign in with it.",
} as const;

export function SignIn() {
  const { signIn, lockReason, rotatedKey, dismissRotatedKey } = useSession();
  const [theme, setTheme] = useTheme();
  const [error, setError] = useState<unknown>(null);
  const [pending, setPending] = useState(false);
  const input = useRef<HTMLInputElement>(null);

  async function submit(e: FormEvent) {
    e.preventDefault();
    const el = input.current;
    if (!el?.value) return;
    const key = el.value;
    // Clear the field immediately: the key lives only inside the SDK client from here on.
    el.value = "";
    await attempt(key);
  }

  async function attempt(key: string) {
    setPending(true);
    setError(null);
    try {
      await signIn(key);
    } catch (err) {
      setError(err instanceof PersistoraApiError && err.status === 401 ? new PersistoraApiError(401, "unauthorized", "The key was not accepted.", err.requestId) : err);
    } finally {
      setPending(false);
    }
  }

  return (
    <main className="flex min-h-screen items-center justify-center p-4">
      <div className="w-full max-w-md rounded-xl border border-zinc-200 bg-white p-6 shadow-sm dark:border-zinc-800 dark:bg-zinc-900">
        <div className="mb-5 flex items-center gap-3">
          <img src="/favicon.svg" alt="" className="h-9 w-9" />
          <div>
            <h1 className="text-lg font-semibold">Persistora Studio</h1>
            <p className="text-sm text-zinc-600 dark:text-zinc-400">Open-source memory infrastructure for autonomous AI agents</p>
          </div>
        </div>
        {lockReason && (
          <p role="status" className="mb-4 rounded-md bg-zinc-100 p-3 text-sm text-zinc-800 dark:bg-zinc-800 dark:text-zinc-200">
            {REASONS[lockReason]}
          </p>
        )}
        {rotatedKey && (
          <div className="mb-4 space-y-2">
            <OneTimeKey apiKey={rotatedKey} onDone={dismissRotatedKey} />
            <Button variant="primary" disabled={pending} onClick={() => void attempt(rotatedKey)}>
              Sign in with the new key
            </Button>
          </div>
        )}
        <form onSubmit={submit} className="space-y-4" autoComplete="off">
          <Field
            label="Agent API key"
            hint={
              <>
                Studio acts as this agent and sees exactly what it may read. The key is kept in memory only: never in
                browser storage, cookies or the URL. Reloading or locking the page discards it.
              </>
            }
          >
            {(id) => (
              <Input
                id={id}
                ref={input}
                name="persistora-agent-key"
                type="password"
                autoComplete="off"
                spellCheck={false}
                placeholder="cvx_…"
                required
              />
            )}
          </Field>
          <ErrorNotice error={error} />
          <div className="flex items-center justify-between">
            <Button variant="ghost" onClick={() => setTheme(theme === "dark" ? "light" : "dark")}>
              {theme === "dark" ? "Light theme" : "Dark theme"}
            </Button>
            <Button type="submit" variant="primary" disabled={pending}>
              {pending ? "Checking…" : "Sign in"}
            </Button>
          </div>
        </form>
        <p className="mt-5 text-xs text-zinc-600 dark:text-zinc-400">
          Use a dedicated agent key for Studio (an admin key to manage agents). Never paste the operator token here.
        </p>
      </div>
    </main>
  );
}
