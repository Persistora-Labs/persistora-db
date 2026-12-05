import type { Memory } from "@persistora-labs/sdk";
import { useQuery } from "@tanstack/react-query";
import { type FormEvent, useState } from "react";
import { Link, useParams } from "react-router";
import { Badge, Button, Card, Empty, ErrorNotice, Field, Input, Loading, Mono, PageHeader } from "../components/ui";
import { fmtTime, fromLocalInput, shortId, toLocalInput, validityState } from "../lib/format";
import { useClient } from "../lib/session";
import { ValidityBadge } from "./Memories";

/** Horizontal valid-time bars for the memories stating one entity/attribute. */
function FactTimeline({ items, validAt, matches, now }: { items: Memory[]; validAt: number; matches: Set<string>; now: number }) {
  if (items.length === 0) return <Empty>No readable memories state this fact.</Empty>;
  const start = Math.min(...items.map((m) => new Date(m.valid_from).getTime()), validAt);
  const end = Math.max(now, validAt, ...items.map((m) => (m.valid_to ? new Date(m.valid_to).getTime() : now)));
  const span = Math.max(1, end - start);
  const pos = (t: number) => `${((t - start) / span) * 100}%`;
  return (
    <div className="space-y-2" data-testid="fact-timeline">
      {items.map((m) => {
        const from = new Date(m.valid_from).getTime();
        const to = m.valid_to ? new Date(m.valid_to).getTime() : end;
        const hit = matches.has(m.id);
        return (
          <div key={m.id} className="grid grid-cols-[minmax(8rem,12rem)_1fr] items-center gap-3 text-sm">
            <Link to={`/memories/${m.id}`} className="truncate underline" title={m.content}>
              {m.fact?.value}
            </Link>
            <div className="relative h-6 rounded bg-zinc-100 dark:bg-zinc-800">
              <div
                className={hit ? "absolute top-0 h-6 rounded bg-emerald-500" : validityState(m, now) === "ended" ? "absolute top-0 h-6 rounded bg-zinc-400 dark:bg-zinc-600" : "absolute top-0 h-6 rounded bg-indigo-500"}
                style={{ left: pos(from), width: `max(4px, calc(${pos(to)} - ${pos(from)}))` }}
                aria-label={`${m.fact?.value}: valid ${fmtTime(m.valid_from)} to ${m.valid_to ? fmtTime(m.valid_to) : "open"}${hit ? ", valid at the selected time" : ""}`}
                role="img"
              />
              <div className="absolute top-[-2px] h-7 w-0.5 bg-red-600" style={{ left: pos(validAt) }} aria-hidden="true" />
            </div>
          </div>
        );
      })}
      <p className="text-xs text-zinc-600 dark:text-zinc-400">
        Bars show valid time (when each value was true). The red line is the selected time; green marks what the server returned as valid then.
      </p>
    </div>
  );
}

export function Temporal() {
  const { client } = useClient();
  const { id: routeId } = useParams();
  const [entity, setEntity] = useState("");
  const [attribute, setAttribute] = useState("");
  const [fact, setFact] = useState<{ entity: string; attribute: string } | null>(null);
  // The exact instant (ms precision); the input shows it to the second. Truncating "now"
  // to whole seconds would ask about a moment before a statement recorded <1 s ago.
  const [validAt, setValidAt] = useState(() => new Date().toISOString());

  const memory = useQuery({
    queryKey: ["memory", routeId],
    enabled: Boolean(routeId),
    queryFn: ({ signal }) => client.memories.get(String(routeId), {}, { signal }),
  });
  // Default the fact view to the selected memory's fact.
  const activeFact = fact ?? (memory.data?.fact ? { entity: memory.data.fact.entity, attribute: memory.data.fact.attribute } : null);

  const statements = useQuery({
    queryKey: ["fact-statements", activeFact],
    enabled: Boolean(activeFact),
    queryFn: async ({ signal }) => {
      const out: Memory[] = [];
      const f = activeFact ?? { entity: "", attribute: "" };
      for await (const m of client.memories.iterate({ hasFact: true, factEntity: f.entity, factAttribute: f.attribute, pageSize: 100 }, { signal })) {
        out.push(m);
        if (out.length >= 200) break;
      }
      return out.sort((a, b) => a.valid_from.localeCompare(b.valid_from));
    },
  });
  const validThen = useQuery({
    queryKey: ["valid-at", activeFact, validAt],
    enabled: Boolean(activeFact),
    queryFn: ({ signal }) =>
      client.memories.search({ limit: 20, filters: { entity: activeFact?.entity, attribute: activeFact?.attribute, valid_at: validAt } }, { signal }),
  });

  function onFact(e: FormEvent) {
    e.preventDefault();
    if (entity.trim() && attribute.trim()) setFact({ entity: entity.trim(), attribute: attribute.trim() });
  }

  return (
    <>
      <PageHeader
        title="Temporal Intelligence"
        description={
          <>
            Two clocks: <strong>valid time</strong> (when a statement was true in the world) and <strong>transaction time</strong> (when Persistora
            recorded it). Supersession ends validity without deleting anything; history is append-only.
          </>
        }
      />
      <div className="grid grid-cols-1 gap-4 xl:grid-cols-2">
        <Card title="Fact over time (valid time)">
          <form onSubmit={onFact} className="mb-4 grid grid-cols-[1fr_1fr_auto] items-end gap-2">
            <Field label="Entity">{(id) => <Input id={id} value={entity} onChange={(e) => setEntity(e.target.value)} placeholder={activeFact?.entity ?? "customer:acme"} />}</Field>
            <Field label="Attribute">
              {(id) => <Input id={id} value={attribute} onChange={(e) => setAttribute(e.target.value)} placeholder={activeFact?.attribute ?? "billing_preference"} />}
            </Field>
            <Button type="submit">Show</Button>
          </form>
          <div className="mb-4 max-w-xs">
            <Field label="What was valid at">{(id) => <Input id={id} type="datetime-local" step={1} value={toLocalInput(validAt)} onChange={(e) => setValidAt(fromLocalInput(e.target.value) ?? new Date().toISOString())} />}</Field>
          </div>
          {!activeFact && <Empty>Choose an entity and attribute, or open a memory with a fact.</Empty>}
          {activeFact && (
            <>
              <p className="mb-3 text-sm">
                <Mono>{activeFact.entity}</Mono> · <Mono>{activeFact.attribute}</Mono>
              </p>
              <ErrorNotice error={statements.error ?? validThen.error} />
              {statements.isPending ? (
                <Loading />
              ) : (
                <FactTimeline items={statements.data ?? []} now={statements.dataUpdatedAt} validAt={new Date(validAt).getTime()} matches={new Set(validThen.data?.results.map((r) => r.memory.id) ?? [])} />
              )}
              <div className="mt-4 text-sm" data-testid="valid-at-answer">
                <span className="font-medium">Server answer for {fmtTime(validAt)}: </span>
                {validThen.data
                  ? validThen.data.results.length === 0
                    ? "no readable statement was valid then."
                    : validThen.data.results.map((r) => r.memory.fact?.value).join(", ")
                  : "…"}
              </div>
            </>
          )}
        </Card>
        <Card title="One memory over transaction time">
          {!routeId && <Empty>Open a memory (Memory Explorer → Timeline) to inspect its recorded history and read it as of a past time.</Empty>}
          {routeId && <AsOf id={routeId} />}
        </Card>
      </div>
    </>
  );
}

function AsOf({ id }: { id: string }) {
  const { client } = useClient();
  const versions = useQuery({ queryKey: ["versions", id], queryFn: ({ signal }) => client.memories.listVersions(id, { limit: 100 }, { signal }) });
  // Exact ISO instant (a version's recorded_at keeps its microseconds; the input shows seconds).
  const [asOf, setAsOf] = useState<string | undefined>(undefined);
  const read = useQuery({
    queryKey: ["as-of", id, asOf],
    enabled: Boolean(asOf),
    retry: false,
    queryFn: ({ signal }) => client.memories.get(id, { asOf }, { signal }),
  });
  if (versions.isPending) return <Loading />;
  if (versions.error) return <ErrorNotice error={versions.error} />;
  const vs = versions.data.versions;
  return (
    <div className="space-y-4">
      <p className="text-sm">
        Memory <Mono>{shortId(id)}</Mono> · {vs.length} readable versions
      </p>
      <ol className="relative ml-2 border-l border-zinc-300 dark:border-zinc-700" data-testid="tx-timeline">
        {vs.map((v) => (
          <li key={v.version} className="mb-3 ml-4">
            <span className="absolute -left-1.5 mt-1.5 h-3 w-3 rounded-full bg-indigo-500" aria-hidden="true" />
            <div className="flex flex-wrap items-center gap-2 text-sm">
              <strong>v{v.version}</strong>
              <Badge>{v.change_kind}</Badge>
              <ValidityBadge m={v.memory} />
              <Button variant="ghost" className="px-1 py-0 text-xs underline" onClick={() => setAsOf(v.recorded_at)}>
                read as of {fmtTime(v.recorded_at)}
              </Button>
            </div>
            <p className="text-xs text-zinc-600 dark:text-zinc-400">
              valid {fmtTime(v.memory.valid_from)} → {v.memory.valid_to ? fmtTime(v.memory.valid_to) : "open"}
              {v.change_reason ? ` · ${v.change_reason}` : ""}
            </p>
          </li>
        ))}
      </ol>
      <div className="max-w-xs">
        <Field label="Read as of (transaction time)">{(fid) => <Input id={fid} type="datetime-local" step={1} value={asOf ? toLocalInput(asOf) : ""} onChange={(e) => setAsOf(fromLocalInput(e.target.value))} />}</Field>
      </div>
      {asOf && (
        <div className="rounded-md border border-zinc-200 p-3 text-sm dark:border-zinc-800" data-testid="as-of-result">
          {read.isPending ? (
            <Loading />
          ) : read.error ? (
            <ErrorNotice error={read.error} />
          ) : (
            read.data && (
              <>
                <p className="mb-1 text-xs text-zinc-600 dark:text-zinc-400">
                  As recorded at {fmtTime(asOf)}: version {read.data.version}
                </p>
                <p className="whitespace-pre-wrap">{read.data.content}</p>
              </>
            )
          )}
        </div>
      )}
    </div>
  );
}
