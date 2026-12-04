import type { ConsolidationGroup, ConsolidationProposal, ConsolidationRequest } from "@persistora-labs/sdk";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { type FormEvent, useState } from "react";
import { Link } from "react-router";
import { Badge, Button, Card, Confirm, Empty, ErrorNotice, Field, Input, Loading, Mono, PageHeader } from "../components/ui";
import { fmtFact, fmtTime, shortId } from "../lib/format";
import { useClient } from "../lib/session";

/**
 * Read-only consolidation proposals (`POST /v1/memories/consolidation`). The server never
 * merges, deletes or overwrites anything here; applying a proposal is an explicit,
 * confirmed `duplicate_of` relationship created by the signed-in agent (audited), and
 * only when the server says this agent may (`can_apply`).
 */
export function Consolidation() {
  const { client } = useClient();
  const qc = useQueryClient();
  const [req, setReq] = useState<ConsolidationRequest>({ limit: 50 });
  const [pending, setPending] = useState<ConsolidationProposal | null>(null);
  const q = useQuery({ queryKey: ["consolidation", req], queryFn: ({ signal }) => client.memories.consolidation(req, { signal }) });
  const apply = useMutation({
    mutationFn: (p: ConsolidationProposal) =>
      client.memories.relate(p.source_id, { target_id: p.target_id, relation_type: p.relation_type, reason: "approved consolidation proposal (Studio)" }),
    onSuccess: () => {
      setPending(null);
      void qc.invalidateQueries();
    },
  });

  function submit(e: FormEvent<HTMLFormElement>) {
    e.preventDefault();
    const f = new FormData(e.currentTarget);
    const entity = String(f.get("entity") ?? "").trim();
    const attribute = String(f.get("attribute") ?? "").trim();
    setReq({ entity: entity || undefined, attribute: attribute || undefined, limit: 50 });
  }

  return (
    <>
      <PageHeader
        title="Consolidation"
        description="Readable memories that state the same structured fact with overlapping validity. These are proposals: nothing changes until an authorized agent approves one, which records a duplicate_of relationship (history and audit kept, no content removed)."
      />
      <Card>
        <form onSubmit={submit} className="grid grid-cols-1 gap-3 sm:grid-cols-[1fr_1fr_auto] sm:items-end">
          <Field label="Entity (optional)">{(id) => <Input id={id} name="entity" placeholder="customer:acme" />}</Field>
          <Field label="Attribute (optional)">{(id) => <Input id={id} name="attribute" placeholder="billing_plan" />}</Field>
          <Button type="submit">Find proposals</Button>
        </form>
      </Card>
      <div className="mt-4 space-y-4">
        <ErrorNotice error={q.error} />
        {q.isPending && <Loading label="Finding proposals" />}
        {q.data && (
          <p className="text-xs text-zinc-600 dark:text-zinc-400" data-testid="consolidation-summary">
            {q.data.groups.length} group{q.data.groups.length === 1 ? "" : "s"} · rule <Mono>{q.data.rule}</Mono> · evaluated at {fmtTime(q.data.reference_time)}
            {q.data.truncated ? " · more exist (narrow by entity or attribute)" : ""} · nothing applied
          </p>
        )}
        {q.data && q.data.groups.length === 0 && <Empty>No duplicate statements among the memories this agent can read.</Empty>}
        {q.data?.groups.map((g) => <Group key={`${g.canonical_id}`} g={g} onApply={setPending} />)}
      </div>
      <Confirm
        open={pending !== null}
        onOpenChange={(o) => !o && setPending(null)}
        title="Approve this proposal?"
        body={
          pending && (
            <p>
              Records <Mono>{shortId(pending.source_id)}</Mono> <strong>duplicate_of</strong> <Mono>{shortId(pending.target_id)}</Mono> as the signed-in agent. Both memories
              and their history stay; the relationship is append-only and audited.
            </p>
          )
        }
        confirmLabel="Approve"
        pending={apply.isPending}
        error={apply.error}
        onConfirm={() => pending && apply.mutate(pending)}
      />
    </>
  );
}

function Group({ g, onApply }: { g: ConsolidationGroup; onApply: (p: ConsolidationProposal) => void }) {
  return (
    <Card title={<span data-testid="consolidation-fact">{fmtFact(g.fact)}</span>}>
      <ul className="space-y-1 text-sm">
        {g.memories.map((m) => (
          <li key={m.id} className="flex flex-wrap items-center gap-2">
            {m.id === g.canonical_id ? <Badge tone="green">canonical</Badge> : g.already_linked.includes(m.id) ? <Badge>already linked</Badge> : <Badge tone="amber">duplicate</Badge>}
            <Link className="underline" to={`/memories/${m.id}`}>
              {shortId(m.id)}
            </Link>
            <span className="text-xs text-zinc-600 dark:text-zinc-400">
              valid {fmtTime(m.valid_from)} → {m.valid_to ? fmtTime(m.valid_to) : "open"} · owner {shortId(m.agent_id)} · confidence {m.confidence.toFixed(2)}
            </span>
          </li>
        ))}
      </ul>
      {g.proposals.length > 0 && (
        <ul className="mt-3 space-y-1 text-sm" aria-label="Proposals">
          {g.proposals.map((p) => (
            <li key={`${p.source_id}:${p.target_id}`} className="flex flex-wrap items-center gap-2">
              <Mono>{shortId(p.source_id)}</Mono> {p.relation_type} <Mono>{shortId(p.target_id)}</Mono>
              {p.can_apply ? (
                <Button onClick={() => onApply(p)}>Approve…</Button>
              ) : (
                <Badge title="Only an admin or the writer that owns the source memory may approve this">needs the owner or an admin</Badge>
              )}
            </li>
          ))}
        </ul>
      )}
    </Card>
  );
}
