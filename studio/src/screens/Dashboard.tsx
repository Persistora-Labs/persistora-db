import { useQuery } from "@tanstack/react-query";
import { Link } from "react-router";
import { Badge, Card, ErrorNotice, Loading, PageHeader, Stat } from "../components/ui";
import { fmtNum, fmtTime } from "../lib/format";
import { useClient } from "../lib/session";

function Bar({ label, value, total }: { label: string; value: number; total: number }) {
  const pct = total > 0 ? Math.round((value / total) * 100) : 0;
  return (
    <div className="grid grid-cols-[7rem_1fr_3.5rem] items-center gap-2 text-sm">
      <span className="text-zinc-700 dark:text-zinc-300">{label}</span>
      <span className="h-2 rounded bg-zinc-200 dark:bg-zinc-800" aria-hidden="true">
        <span className="block h-2 rounded bg-indigo-500" style={{ width: `${pct}%` }} />
      </span>
      <span className="text-right tabular-nums">{fmtNum(value)}</span>
    </div>
  );
}

export function Dashboard() {
  const { client, isAdmin } = useClient();
  const stats = useQuery({ queryKey: ["stats"], queryFn: ({ signal }) => client.insights.stats({ signal }), refetchInterval: 30_000 });
  const health = useQuery({ queryKey: ["health"], queryFn: ({ signal }) => client.health({ signal }) });
  const ready = useQuery({ queryKey: ["ready"], queryFn: ({ signal }) => client.ready({ signal }) });

  const s = stats.data;
  return (
    <>
      <PageHeader
        title="Dashboard"
        description={
          <>
            Live counts from <code>GET /v1/stats</code>, computed in one database snapshot over what this agent may read
            {s ? (
              <>
                {" "}
                (scope <Badge tone="indigo">{s.scope}</Badge>, as of {fmtTime(s.generated_at)})
              </>
            ) : null}
            .
          </>
        }
      />
      <ErrorNotice error={stats.error} />
      {stats.isPending && <Loading label="Loading statistics" />}
      {s && (
        <div className="space-y-4">
          <div className="grid grid-cols-2 gap-3 lg:grid-cols-4">
            <Stat label="Live memories" value={fmtNum(s.memories.live)} testId="stat-live" hint={`${fmtNum(s.memories.private)} private · ${fmtNum(s.memories.tenant_visible)} tenant-visible`} />
            <Stat label="Versions (history)" value={fmtNum(s.versions)} testId="stat-versions" hint="Readable version rows of live memories" />
            <Stat label="Structured facts" value={fmtNum(s.memories.with_fact)} testId="stat-facts" hint={`${fmtNum(s.memories.superseded)} superseded`} />
            <Stat label="With embeddings" value={fmtNum(s.memories.with_embedding)} hint="Vectors stored with the memory" />
          </div>
          <div className="grid grid-cols-1 gap-4 lg:grid-cols-3">
            <Card title="Memories by type">
              <div className="space-y-2">
                {(["episodic", "semantic", "procedural", "working"] as const).map((t) => (
                  <Bar key={t} label={t} value={s.memories.by_type[t]} total={s.memories.live} />
                ))}
              </div>
            </Card>
            <Card title="Validity and retention">
              <dl className="grid grid-cols-[1fr_auto] gap-y-2 text-sm">
                <dt>Superseded (successor readable)</dt>
                <dd className="text-right tabular-nums">{fmtNum(s.memories.superseded)}</dd>
                <dt>No longer valid (valid_to passed)</dt>
                <dd className="text-right tabular-nums">{fmtNum(s.memories.no_longer_valid)}</dd>
                <dt>Expiring within 24 h</dt>
                <dd className="text-right tabular-nums">{fmtNum(s.memories.expiring_24h)}</dd>
              </dl>
              <p className="mt-3 text-xs text-zinc-600 dark:text-zinc-400">
                See <Link className="underline" to="/temporal">Temporal Intelligence</Link> and <Link className="underline" to="/conflicts">Conflict Resolution</Link>.
              </p>
            </Card>
            <Card title="Relationships (both ends readable)">
              <div className="space-y-2">
                {(["supersedes", "contradicts", "supports", "derived_from", "duplicate_of", "related_to"] as const).map((t) => (
                  <Bar key={t} label={t} value={s.relations[t]} total={Math.max(1, Object.values(s.relations).reduce((a, b) => a + b, 0))} />
                ))}
              </div>
            </Card>
          </div>
          <div className="grid grid-cols-1 gap-4 lg:grid-cols-3">
            <Card title="Agents">
              {s.agents ? (
                <dl className="grid grid-cols-[1fr_auto] gap-y-2 text-sm" data-testid="agent-counts">
                  <dt>Total</dt>
                  <dd className="text-right tabular-nums">{fmtNum(s.agents.total)}</dd>
                  <dt>Admins / writers / readers</dt>
                  <dd className="text-right tabular-nums">
                    {s.agents.admins} / {s.agents.writers} / {s.agents.readers}
                  </dd>
                  <dt>Disabled</dt>
                  <dd className="text-right tabular-nums">{fmtNum(s.agents.disabled)}</dd>
                </dl>
              ) : (
                <p className="text-sm text-zinc-600 dark:text-zinc-400">Unavailable: agent counts require the admin role.</p>
              )}
            </Card>
            <Card title={`Audit, last 24 h (${s.audit_24h.scope === "tenant" ? "tenant" : "this agent"})`}>
              <dl className="grid grid-cols-[1fr_auto] gap-y-2 text-sm">
                <dt>Success</dt>
                <dd className="text-right tabular-nums">{fmtNum(s.audit_24h.success)}</dd>
                <dt>Denied</dt>
                <dd className="text-right tabular-nums">{fmtNum(s.audit_24h.denied)}</dd>
                <dt>Error</dt>
                <dd className="text-right tabular-nums">{fmtNum(s.audit_24h.error)}</dd>
              </dl>
              <p className="mt-3 text-xs">
                <Link className="underline" to="/audit">Open the audit log</Link>
              </p>
            </Card>
            <Card title="Server">
              <dl className="grid grid-cols-[1fr_auto] gap-y-2 text-sm">
                <dt>Version</dt>
                <dd className="text-right font-mono text-xs">{health.data?.version ?? "—"}</dd>
                <dt>Liveness</dt>
                <dd className="text-right">{health.data ? <Badge tone="green">{health.data.status}</Badge> : "—"}</dd>
                <dt>Readiness (database + schema)</dt>
                <dd className="text-right">{ready.data === undefined ? "—" : ready.data ? <Badge tone="green">ready</Badge> : <Badge tone="red">not ready</Badge>}</dd>
              </dl>
              <p className="mt-3 text-xs text-zinc-600 dark:text-zinc-400">
                Unavailable here: request latency, throughput and pool usage. They are Prometheus metrics on{" "}
                <code>/metrics</code>, which is deliberately not exposed to browsers{isAdmin ? "; use your monitoring stack" : ""}.
              </p>
            </Card>
          </div>
        </div>
      )}
    </>
  );
}
