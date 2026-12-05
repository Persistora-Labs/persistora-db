import type { ConflictAssessment, Memory } from "@persistora-labs/sdk";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { type FormEvent, useMemo, useState } from "react";
import { Link } from "react-router";
import { Badge, Button, Card, Confirm, Empty, ErrorNotice, Field, Input, Loading, Mono, PageHeader, cx } from "../components/ui";
import { fmtTime, shortId, validityState } from "../lib/format";
import { useClient } from "../lib/session";

const MAX_SCAN = 500;

interface Group {
  key: string;
  entity: string;
  attribute: string;
  current: Memory[];
  all: Memory[];
}

const RESOLUTION_TEXT: Record<ConflictAssessment["recommended_resolution"], string> = {
  supersede_existing: "Supersede the existing statement",
  skip_duplicate: "Duplicate: nothing new to store",
  keep_both: "Keep both",
  review: "Needs human review",
};

/** Pending action awaiting explicit confirmation. */
type Action =
  | { kind: "supersede"; olderId: string; newerId: string; a: ConflictAssessment }
  | { kind: "contradicts"; source: string; target: string; a: ConflictAssessment };

export function Conflicts() {
  const { client } = useClient();
  const facts = useQuery({
    queryKey: ["fact-memories"],
    queryFn: async ({ signal }) => {
      const out: Memory[] = [];
      for await (const m of client.memories.iterate({ hasFact: true, pageSize: 100 }, { signal })) {
        out.push(m);
        if (out.length >= MAX_SCAN) break;
      }
      return out;
    },
  });
  const groups = useMemo(() => {
    const by = new Map<string, Group>();
    for (const m of facts.data ?? []) {
      if (!m.fact) continue;
      const key = `${m.fact.entity.toLowerCase()}\u0000${m.fact.attribute.toLowerCase()}`;
      const g = by.get(key) ?? { key, entity: m.fact.entity, attribute: m.fact.attribute, current: [], all: [] };
      g.all.push(m);
      if (validityState(m) === "current") g.current.push(m);
      by.set(key, g);
    }
    return [...by.values()].sort((a, b) => b.current.length - a.current.length || a.key.localeCompare(b.key));
  }, [facts.data]);
  const open = groups.filter((g) => new Set(g.current.map((m) => m.fact?.value.toLowerCase())).size > 1);
  const [selected, setSelected] = useState<string | null>(null);
  // Kept here, not in the group panel: a resolved group disappears from the list.
  const [done, setDone] = useState<{ text: string; memoryId: string } | null>(null);
  const active = groups.find((g) => g.key === selected) ?? open[0] ?? null;

  return (
    <>
      <PageHeader
        title="Conflict Resolution"
        description={
          <>
            Conflicts are decided deterministically from <strong>structured facts</strong> (entity, attribute, value) and validity, never from text
            similarity. Studio only proposes; nothing changes until you confirm, and every resolution keeps full history.
          </>
        }
      />
      {done && (
        <p role="status" className="mb-4 rounded-md bg-emerald-50 p-2 text-sm text-emerald-900 dark:bg-emerald-950 dark:text-emerald-100" data-testid="resolution-done">
          {done.text} History is kept:{" "}
          <Link className="underline" to={`/temporal/${done.memoryId}`}>
            see the timeline
          </Link>
          .
        </p>
      )}
      <div className="grid grid-cols-1 gap-4 lg:grid-cols-[minmax(0,1fr)_minmax(0,2fr)]">
        <div className="space-y-3">
          <Card title={`Facts with more than one current value (${open.length})`}>
            <ErrorNotice error={facts.error} />
            {facts.isPending && <Loading label="Scanning facts" />}
            {facts.data && facts.data.length >= MAX_SCAN && (
              <p className="mb-2 text-xs text-amber-800 dark:text-amber-200">Scanned the newest {MAX_SCAN} fact memories only.</p>
            )}
            {facts.data && open.length === 0 && <Empty>No open conflicts among the facts this agent can read.</Empty>}
            <ul className="space-y-2" data-testid="conflict-groups">
              {open.map((g) => (
                <li key={g.key}>
                  <button
                    type="button"
                    onClick={() => setSelected(g.key)}
                    aria-pressed={active?.key === g.key}
                    className={cx(
                      "w-full rounded-md border p-2 text-left text-sm",
                      active?.key === g.key ? "border-indigo-500 bg-indigo-50 dark:bg-indigo-950/40" : "border-zinc-200 dark:border-zinc-800",
                    )}
                  >
                    <Mono>{g.entity}</Mono> · <Mono>{g.attribute}</Mono>
                    <span className="mt-1 flex flex-wrap gap-1">
                      {g.current.map((m) => (
                        <Badge key={m.id} tone="amber">
                          {m.fact?.value}
                        </Badge>
                      ))}
                    </span>
                  </button>
                </li>
              ))}
            </ul>
          </Card>
          <ProposedCheck />
        </div>
        <div>{active ? <GroupDetail group={active} onDone={setDone} /> : <Empty>Select a fact to review.</Empty>}</div>
      </div>
    </>
  );
}

function GroupDetail({ group, onDone }: { group: Group; onDone: (d: { text: string; memoryId: string }) => void }) {
  const { client, agent, isAdmin } = useClient();
  const qc = useQueryClient();
  const [action, setAction] = useState<Action | null>(null);
  // Assess each currently valid statement against the others (read-only).
  const assessments = useQuery({
    queryKey: ["assess", group.key, group.current.map((m) => `${m.id}:${m.version}`)],
    queryFn: async ({ signal }) => {
      const out: Array<{ subject: Memory; a: ConflictAssessment }> = [];
      const seen = new Set<string>();
      for (const subject of group.current) {
        const r = await client.memories.detectConflicts({ memory_id: subject.id }, { signal });
        for (const a of r.conflicts) {
          const pair = [subject.id, a.existing_memory_id].sort().join(":");
          if (seen.has(pair)) continue;
          seen.add(pair);
          out.push({ subject, a });
        }
      }
      return out;
    },
  });
  const run = useMutation({
    mutationFn: async (act: Action) => {
      if (act.kind === "supersede") {
        return client.memories.supersede(act.olderId, { superseded_by: act.newerId, reason: `Studio: ${act.a.explanation}`.slice(0, 1000) });
      }
      return client.memories.relate(act.source, { target_id: act.target, relation_type: "contradicts", reason: "Studio: flagged as contradiction" });
    },
    onSuccess: (_r, act) => {
      onDone(
        act.kind === "supersede"
          ? { text: `Superseded ${shortId(act.olderId)} by ${shortId(act.newerId)}.`, memoryId: act.newerId }
          : { text: "Recorded a contradicts relationship.", memoryId: act.source },
      );
      setAction(null);
      void qc.invalidateQueries();
    },
  });
  const byId = new Map(group.all.map((m) => [m.id, m]));
  const canModify = (owner: string) => isAdmin || (agent.role === "writer" && owner === agent.id);

  return (
    <Card title={<span><Mono>{group.entity}</Mono> · <Mono>{group.attribute}</Mono></span>}>
      <ErrorNotice error={assessments.error} />
      {assessments.isPending && <Loading label="Assessing" />}
      {assessments.data?.length === 0 && <Empty>The server found no conflict among these statements.</Empty>}
      <ul className="space-y-3" data-testid="assessments">
        {assessments.data?.map(({ subject, a }) => {
          const existing = byId.get(a.existing_memory_id);
          // Newer valid_from wins the supersession proposal.
          const subjectNewer = subject.valid_from >= a.existing_valid_from;
          const olderId = subjectNewer ? a.existing_memory_id : subject.id;
          const olderOwner = subjectNewer ? a.existing_agent_id : subject.agent_id;
          const newerId = subjectNewer ? subject.id : a.existing_memory_id;
          return (
            <li key={`${subject.id}:${a.existing_memory_id}`} className="rounded-md border border-zinc-200 p-3 text-sm dark:border-zinc-800">
              <div className="flex flex-wrap items-center gap-2">
                <Badge tone={a.conflict_type === "contradiction" ? "red" : a.conflict_type === "duplicate" ? "neutral" : "amber"}>{a.conflict_type.replace("_", " ")}</Badge>
                <Badge tone="indigo">{RESOLUTION_TEXT[a.recommended_resolution]}</Badge>
                <span className="text-xs text-zinc-600 dark:text-zinc-400">score {a.score.toFixed(2)}</span>
              </div>
              <div className="mt-2 grid gap-2 sm:grid-cols-2">
                <Statement label="Statement" m={subject} value={a.proposed_fact.value} />
                <Statement label="Existing" m={existing} id={a.existing_memory_id} value={a.existing_fact.value} validFrom={a.existing_valid_from} confidence={a.existing_confidence} source={a.existing_source} />
              </div>
              <p className="mt-2">{a.explanation}</p>
              <p className="mt-1 text-xs text-zinc-600 dark:text-zinc-400">Basis: {a.basis}</p>
              <div className="mt-3 flex flex-wrap gap-2">
                {a.conflict_type !== "duplicate" && (
                  <Button
                    variant={a.recommended_resolution === "supersede_existing" ? "primary" : "secondary"}
                    disabled={!canModify(olderOwner)}
                    title={canModify(olderOwner) ? undefined : "Requires modify rights on the older memory"}
                    onClick={() => setAction({ kind: "supersede", olderId, newerId, a })}
                  >
                    Supersede {shortId(olderId)} with {shortId(newerId)}
                  </Button>
                )}
                {agent.role !== "reader" && (
                  <Button onClick={() => setAction({ kind: "contradicts", source: subject.id, target: a.existing_memory_id, a })}>Mark as contradiction</Button>
                )}
              </div>
              {a.conflict_type !== "duplicate" && !canModify(olderOwner) && (
                <p className="mt-2 text-xs text-zinc-600 dark:text-zinc-400" data-testid="supersede-not-allowed">
                  Only the agent that owns <Mono>{shortId(olderId)}</Mono> or a tenant admin can supersede it. Sign in with one of those
                  keys to resolve this conflict; the server refuses anyone else (403).
                </p>
              )}
            </li>
          );
        })}
      </ul>
      <Confirm
        open={action !== null}
        onOpenChange={(o) => !o && setAction(null)}
        title={action?.kind === "supersede" ? "Supersede this statement?" : "Record a contradiction?"}
        body={
          action?.kind === "supersede" ? (
            <>
              <p>
                Memory <Mono>{action.olderId}</Mono> stops being valid when <Mono>{action.newerId}</Mono> becomes valid. In one transaction the
                server sets its <code>valid_to</code>, writes a new version, adds a <code>supersedes</code> relationship and an audit event.
              </p>
              <p>Nothing is deleted: the old value stays readable in history and in &ldquo;as of&rdquo; queries.</p>
            </>
          ) : action ? (
            <p>
              Adds a <code>contradicts</code> relationship from <Mono>{action.source}</Mono> to <Mono>{action.target}</Mono>. Both statements stay
              valid; the conflict becomes visible in the graph and in context compilation.
            </p>
          ) : null
        }
        confirmLabel={action?.kind === "supersede" ? "Supersede" : "Record contradiction"}
        pending={run.isPending}
        error={run.error}
        onConfirm={() => action && run.mutate(action)}
      />
    </Card>
  );
}

function Statement(p: { label: string; m?: Memory | undefined; id?: string; value: string; validFrom?: string; confidence?: number; source?: string | null }) {
  const id = p.m?.id ?? p.id ?? "";
  return (
    <div className="rounded bg-zinc-50 p-2 dark:bg-zinc-950">
      <div className="text-xs text-zinc-600 dark:text-zinc-400">{p.label}</div>
      <div className="font-medium">{p.value}</div>
      <div className="text-xs text-zinc-600 dark:text-zinc-400">
        <Link className="underline" to={`/memories/${id}`}>
          {shortId(id)}
        </Link>{" "}
        · valid from {fmtTime(p.m?.valid_from ?? p.validFrom)} · confidence {(p.m?.confidence ?? p.confidence ?? 0).toFixed(2)}
        {(p.m?.source ?? p.source) ? ` · ${p.m?.source ?? p.source}` : ""}
      </div>
    </div>
  );
}

function ProposedCheck() {
  const { client } = useClient();
  const check = useMutation({
    mutationFn: (fact: { entity: string; attribute: string; value: string }) => client.memories.detectConflicts({ proposed: { fact } }),
  });
  function submit(e: FormEvent<HTMLFormElement>) {
    e.preventDefault();
    const f = new FormData(e.currentTarget);
    check.mutate({ entity: String(f.get("entity")), attribute: String(f.get("attribute")), value: String(f.get("value")) });
  }
  return (
    <Card title="Check a statement before storing it">
      <form onSubmit={submit} className="grid grid-cols-3 gap-2">
        <Field label="Entity">{(id) => <Input id={id} name="entity" required />}</Field>
        <Field label="Attribute">{(id) => <Input id={id} name="attribute" required />}</Field>
        <Field label="Value">{(id) => <Input id={id} name="value" required />}</Field>
        <div className="col-span-3">
          <Button type="submit" disabled={check.isPending}>
            Check (read-only)
          </Button>
        </div>
      </form>
      <div className="mt-3">
        <ErrorNotice error={check.error} />
        {check.data && (
          <div className="text-sm" data-testid="proposed-result">
            <p className="mb-2 text-xs text-zinc-600 dark:text-zinc-400">Compared with {check.data.compared} readable statements.</p>
            {check.data.conflicts.length === 0 ? (
              <p>No conflict.</p>
            ) : (
              <ul className="space-y-1">
                {check.data.conflicts.map((a) => (
                  <li key={a.existing_memory_id}>
                    <Badge tone="amber">{a.conflict_type.replace("_", " ")}</Badge> with &ldquo;{a.existing_fact.value}&rdquo; → {RESOLUTION_TEXT[a.recommended_resolution]}
                  </li>
                ))}
              </ul>
            )}
          </div>
        )}
      </div>
    </Card>
  );
}
