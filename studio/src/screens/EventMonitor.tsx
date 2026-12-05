import { type MemoryEvent, PersistoraApiError } from "@persistora-labs/sdk";
import { useEffect, useRef, useState } from "react";
import { Link } from "react-router";
import {
  Badge,
  Button,
  Card,
  Empty,
  ErrorNotice,
  Mono,
  PageHeader,
  ScrollRegion,
} from "../components/ui";
import { fmtTime, shortId } from "../lib/format";
import { useClient, useSession } from "../lib/session";

const TYPES = [
  "memory.created",
  "memory.updated",
  "memory.deleted",
  "memory.expired",
  "memory.purged",
  "relation.created",
] as const;
/** Events kept on screen (newest first); older ones drop off. */
const MAX_EVENTS = 200;

type Status = "paused" | "live" | "ended";

const TONE: Record<
  string,
  "neutral" | "green" | "amber" | "red" | "indigo" | "sky"
> = {
  "memory.created": "green",
  "memory.updated": "sky",
  "memory.deleted": "amber",
  "memory.expired": "amber",
  "memory.purged": "red",
  "relation.created": "indigo",
};

/**
 * Live view of the change feed (`GET /v1/events/stream`). Events are content-free and
 * authorized per event by the server; Studio only shows what arrives. Nothing is
 * stored: the list lives in this component and is gone on lock or navigation.
 */
export function EventMonitor() {
  const { client } = useClient();
  const { lock } = useSession();
  const [status, setStatus] = useState<Status>("paused");
  const [from, setFrom] = useState<"now" | "beginning">("now");
  const [types, setTypes] = useState<string[]>([]);
  const [events, setEvents] = useState<MemoryEvent[]>([]);
  const [error, setError] = useState<unknown>(null);
  const [delivered, setDelivered] = useState(0);
  const [shownCursor, setShownCursor] = useState<string | undefined>(undefined);
  // Resume position and dedup set survive pause/resume (the feed is at-least-once).
  const cursor = useRef<string | undefined>(undefined);
  const seen = useRef(new Set<number>());

  useEffect(() => {
    if (status !== "live") return;
    const ctrl = new AbortController();
    const after = cursor.current ?? (from === "now" ? "now" : undefined);
    (async () => {
      try {
        const stream = client.events.stream(
          { after, types: types.length ? types : undefined },
          { signal: ctrl.signal },
        );
        for await (const ev of stream) {
          cursor.current = ev.cursor;
          setShownCursor(ev.cursor);
          if (seen.current.has(ev.id)) continue;
          if (seen.current.size > 10_000) seen.current.clear();
          seen.current.add(ev.id);
          setDelivered((n) => n + 1);
          setEvents((old) => [ev, ...old].slice(0, MAX_EVENTS));
        }
        if (!ctrl.signal.aborted) setStatus("ended");
      } catch (e) {
        if (ctrl.signal.aborted) return;
        // The stream re-checks the key: a 401 means it was revoked or the agent disabled,
        // and like every other 401 it locks the session (docs/STUDIO.md).
        if (e instanceof PersistoraApiError && e.status === 401) {
          lock("rejected");
          return;
        }
        setError(e);
        setStatus("ended");
      }
    })();
    return () => ctrl.abort();
  }, [status, client, from, types, lock]);

  function reset() {
    cursor.current = undefined;
    seen.current.clear();
    setEvents([]);
    setDelivered(0);
    setShownCursor(undefined);
    setError(null);
  }

  const editable = status !== "live";

  return (
    <>
      <PageHeader
        title="Event Monitor"
        description="Live change feed: one event per committed memory change or relationship, in commit-safe order. Events carry identifiers, version, visibility and relation type only — never content — and the server shows each one only if this agent may read it. Nothing here is stored; the list is cleared on lock."
      />
      <div className="space-y-4">
        <Card>
          <div className="flex flex-wrap items-end gap-4">
            <fieldset className="text-sm" disabled={!editable}>
              <legend className="mb-1 font-medium">Start</legend>
              <label className="mr-3">
                <input
                  type="radio"
                  name="from"
                  checked={from === "now"}
                  onChange={() => setFrom("now")}
                />{" "}
                New events only
              </label>
              <label>
                <input
                  type="radio"
                  name="from"
                  checked={from === "beginning"}
                  onChange={() => setFrom("beginning")}
                />{" "}
                Oldest retained
              </label>
            </fieldset>
            <fieldset className="text-sm" disabled={!editable}>
              <legend className="mb-1 font-medium">Types (none = all)</legend>
              <div className="flex flex-wrap gap-x-3">
                {TYPES.map((t) => (
                  <label key={t}>
                    <input
                      type="checkbox"
                      checked={types.includes(t)}
                      onChange={(e) =>
                        setTypes((old) =>
                          e.target.checked
                            ? [...old, t]
                            : old.filter((x) => x !== t),
                        )
                      }
                    />{" "}
                    {t}
                  </label>
                ))}
              </div>
            </fieldset>
            <div className="flex gap-2">
              {status === "live" ? (
                <Button onClick={() => setStatus("paused")}>Pause</Button>
              ) : (
                <Button
                  variant="primary"
                  onClick={() => {
                    setError(null);
                    setStatus("live");
                  }}
                >
                  {shownCursor ? "Resume" : "Start"}
                </Button>
              )}
              <Button onClick={reset} disabled={status === "live"}>
                Clear
              </Button>
            </div>
          </div>
          <p
            className="mt-3 text-xs text-zinc-600 dark:text-zinc-400"
            data-testid="event-status"
            aria-live="polite"
          >
            {status === "live"
              ? "Live"
              : status === "ended"
                ? "Stream ended"
                : "Paused"}{" "}
            · {delivered} delivered
            {shownCursor ? (
              <>
                {" "}
                · cursor <Mono>{shownCursor}</Mono>
              </>
            ) : null}
          </p>
        </Card>
        <ErrorNotice error={error} />
        {events.length === 0 ? (
          <Empty>
            {status === "live"
              ? "Waiting for changes…"
              : "Start the monitor to watch changes as they commit."}
          </Empty>
        ) : (
          <Card title="Events (newest first)">
            <ScrollRegion label="Events">
              <table
                className="w-full text-left text-xs"
                data-testid="event-list"
              >
                <thead>
                  <tr>
                    <th className="py-1 pr-3">Occurred</th>
                    <th className="py-1 pr-3">Type</th>
                    <th className="py-1 pr-3">Memory</th>
                    <th className="py-1 pr-3">Version</th>
                    <th className="py-1 pr-3">Visibility</th>
                    <th className="py-1 pr-3">By</th>
                    <th className="py-1 pr-3">Relation</th>
                  </tr>
                </thead>
                <tbody>
                  {events.map((e) => (
                    <tr
                      key={e.id}
                      className="border-t border-zinc-100 align-top dark:border-zinc-900"
                      data-testid="event-row"
                    >
                      <td className="py-1 pr-3 whitespace-nowrap">
                        {fmtTime(e.occurred_at)}
                      </td>
                      <td className="py-1 pr-3">
                        <Badge tone={TONE[e.event_type] ?? "neutral"}>
                          {e.event_type}
                        </Badge>
                      </td>
                      <td className="py-1 pr-3">
                        {e.event_type === "memory.purged" ? (
                          <Mono title={e.memory_id}>
                            {shortId(e.memory_id)}
                          </Mono>
                        ) : (
                          <Link
                            className="underline"
                            to={`/memories/${e.memory_id}`}
                            title={e.memory_id}
                          >
                            {shortId(e.memory_id)}
                          </Link>
                        )}
                      </td>
                      <td className="py-1 pr-3">{e.version ?? "—"}</td>
                      <td className="py-1 pr-3">{e.visibility ?? "—"}</td>
                      <td className="py-1 pr-3">
                        {e.actor_id ? (
                          <Mono title={e.actor_id}>{shortId(e.actor_id)}</Mono>
                        ) : (
                          "system"
                        )}
                      </td>
                      <td className="py-1 pr-3">
                        {e.related_id ? (
                          <>
                            {e.relation_type} →{" "}
                            <Link
                              className="underline"
                              to={`/memories/${e.related_id}`}
                              title={e.related_id}
                            >
                              {shortId(e.related_id)}
                            </Link>
                          </>
                        ) : (
                          "—"
                        )}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </ScrollRegion>
          </Card>
        )}
      </div>
    </>
  );
}
