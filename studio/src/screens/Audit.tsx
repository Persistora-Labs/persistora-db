import type { AuditOutcome, AuditRecord } from "@persistora-labs/sdk";
import { useInfiniteQuery } from "@tanstack/react-query";
import { type FormEvent, useState } from "react";
import { Link } from "react-router";
import { Badge, Button, Card, Empty, ErrorNotice, Field, Input, Loading, Mono, PageHeader, Select, ScrollRegion } from "../components/ui";
import { fmtTime, shortId } from "../lib/format";
import { IDLE_LOCK_MS, useClient } from "../lib/session";

interface Filters {
  action?: string;
  outcome?: AuditOutcome;
  actor?: string;
  resourceId?: string;
}

const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

export function Audit() {
  const { client, agent, isAdmin } = useClient();
  const [filters, setFilters] = useState<Filters>({});
  const [formError, setFormError] = useState<string | null>(null);
  const audit = useInfiniteQuery({
    queryKey: ["audit", filters],
    initialPageParam: undefined as number | undefined,
    queryFn: ({ pageParam, signal }) => client.insights.audit({ ...filters, limit: 50, beforeId: pageParam }, { signal }),
    getNextPageParam: (last) => last.next_before_id ?? undefined,
  });

  function submit(e: FormEvent<HTMLFormElement>) {
    e.preventDefault();
    const f = new FormData(e.currentTarget);
    const v = (k: string) => String(f.get(k) ?? "").trim() || undefined;
    const actor = v("actor");
    const resourceId = v("resource");
    if ((actor && !UUID.test(actor)) || (resourceId && !UUID.test(resourceId))) {
      setFormError("Agent and resource filters take full ids (UUIDs).");
      return;
    }
    setFormError(null);
    setFilters({ action: v("action"), outcome: v("outcome") as AuditOutcome | undefined, actor, resourceId });
  }

  const events: AuditRecord[] = audit.data?.pages.flatMap((p) => p.events) ?? [];
  const scope = audit.data?.pages[0]?.scope;

  return (
    <>
      <PageHeader
        title="Security & Audit"
        description="Every memory mutation, governance change and denial writes an append-only audit event in the same transaction. Events contain identifiers, counts and outcome codes only, never memory content or secrets."
      />
      <div className="grid grid-cols-1 gap-4 xl:grid-cols-[minmax(0,3fr)_minmax(0,1fr)]">
        <div className="space-y-3">
          <Card>
            <form onSubmit={submit} className="grid grid-cols-2 gap-3 md:grid-cols-5">
              <Field label="Action">{(id) => <Input id={id} name="action" placeholder="memory.create" pattern="[a-z0-9_.]+" />}</Field>
              <Field label="Outcome">
                {(id) => (
                  <Select id={id} name="outcome" defaultValue="">
                    <option value="">Any</option>
                    <option value="success">success</option>
                    <option value="denied">denied</option>
                    <option value="error">error</option>
                  </Select>
                )}
              </Field>
              <Field label="Agent id">{(id) => <Input id={id} name="actor" className="font-mono" />}</Field>
              <Field label="Resource id">{(id) => <Input id={id} name="resource" className="font-mono" />}</Field>
              <div className="flex items-end">
                <Button type="submit">Filter</Button>
              </div>
            </form>
            {formError && (
              <p role="alert" className="mt-2 text-sm text-red-800 dark:text-red-200">
                {formError}
              </p>
            )}
          </Card>
          <ErrorNotice error={audit.error} />
          {audit.isPending && <Loading label="Loading audit events" />}
          {scope && (
            <p className="text-xs text-zinc-600 dark:text-zinc-400">
              Scope: <Badge tone="indigo">{scope === "tenant" ? "whole tenant (admin)" : "this agent's own events"}</Badge>
            </p>
          )}
          {audit.data && events.length === 0 && <Empty>No audit events match.</Empty>}
          {events.length > 0 && (
            <Card>
              <ScrollRegion label="Audit events table">
                <table className="w-full text-left text-sm" data-testid="audit-table">
                  <caption className="sr-only">Audit events, newest first</caption>
                  <thead className="text-xs text-zinc-600 dark:text-zinc-400">
                    <tr>
                      <th scope="col" className="py-2 pr-3">Time</th>
                      <th scope="col" className="py-2 pr-3">Action</th>
                      <th scope="col" className="py-2 pr-3">Outcome</th>
                      <th scope="col" className="py-2 pr-3">Agent</th>
                      <th scope="col" className="py-2 pr-3">Resource</th>
                      <th scope="col" className="py-2">Details</th>
                    </tr>
                  </thead>
                  <tbody>
                    {events.map((e) => (
                      <tr key={e.id} className="border-t border-zinc-200 align-top dark:border-zinc-800">
                        <td className="py-2 pr-3 whitespace-nowrap">{fmtTime(e.created_at)}</td>
                        <td className="py-2 pr-3"><Mono>{e.action}</Mono></td>
                        <td className="py-2 pr-3">
                          <Badge tone={e.outcome === "success" ? "green" : e.outcome === "denied" ? "amber" : "red"}>{e.outcome}</Badge>
                        </td>
                        <td className="py-2 pr-3"><Mono title={e.agent_id ?? undefined}>{shortId(e.agent_id)}{e.agent_id === agent.id ? " (you)" : ""}</Mono></td>
                        <td className="py-2 pr-3">
                          {e.resource_id ? (
                            e.resource_type === "memory" ? (
                              <Link className="underline" to={`/memories/${e.resource_id}`}><Mono>{shortId(e.resource_id)}</Mono></Link>
                            ) : (
                              <Mono title={e.resource_id}>{e.resource_type} {shortId(e.resource_id)}</Mono>
                            )
                          ) : (
                            <span className="text-zinc-500">—</span>
                          )}
                        </td>
                        <td className="py-2">
                          <Mono>{Object.keys(e.details ?? {}).length ? JSON.stringify(e.details) : ""}</Mono>
                          {e.request_id && <div className="text-xs text-zinc-600 dark:text-zinc-400">req {e.request_id}</div>}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </ScrollRegion>
              {audit.hasNextPage && (
                <Button className="mt-3" onClick={() => audit.fetchNextPage()} disabled={audit.isFetchingNextPage}>
                  {audit.isFetchingNextPage ? "Loading…" : "Older events"}
                </Button>
              )}
            </Card>
          )}
        </div>
        <Card title="This session">
          <ul className="space-y-2 text-sm">
            <li>
              Acting as <strong>{agent.name}</strong> ({agent.role}). Studio sees exactly what this key may read; {isAdmin ? "as an admin, that is the whole tenant." : "other agents' private memories are invisible (404), not hidden by the UI."}
            </li>
            <li>The key is held in memory only: never in browser storage, cookies, the URL or logs. Reloading the page discards it.</li>
            <li>Locks after {IDLE_LOCK_MS / 60_000} minutes without input, and immediately if the server rejects the key.</li>
            <li>Requests go to this origin only (Content-Security-Policy <Mono>connect-src &apos;self&apos;</Mono> in the container).</li>
          </ul>
          <p className="mt-3 text-xs text-zinc-600 dark:text-zinc-400">Threat model: docs/STUDIO.md.</p>
        </Card>
      </div>
    </>
  );
}
