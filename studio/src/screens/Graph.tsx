import type { Memory, RelationType } from "@persistora-labs/sdk";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Background, Controls, type Edge, MarkerType, type Node, ReactFlow } from "@xyflow/react";
import { type FormEvent, useMemo, useState } from "react";
import { Link, useNavigate, useParams } from "react-router";
import { Badge, Button, Card, Empty, ErrorNotice, Field, Input, Loading, Mono, PageHeader, Select } from "../components/ui";
import { fmtFact, shortId } from "../lib/format";
import { useClient } from "../lib/session";
import { useTheme } from "../lib/theme";

const TYPES: RelationType[] = ["supersedes", "contradicts", "supports", "derived_from", "related_to", "duplicate_of"];
const COLORS: Record<RelationType, string> = {
  supersedes: "#d97706",
  contradicts: "#dc2626",
  supports: "#059669",
  derived_from: "#7c3aed",
  related_to: "#64748b",
  duplicate_of: "#0284c7",
};

/** Deterministic radial layout: the root in the centre, each depth on its own ring. */
function layout(root: Memory | undefined, nodes: Array<{ memory: Memory; depth: number }>): Node[] {
  const out: Node[] = [];
  const label = (m: Memory) => (
    <div className="max-w-44 text-left">
      <div className="truncate text-[11px] font-semibold">{m.fact ? `${m.fact.attribute} = ${m.fact.value}` : m.memory_type}</div>
      <div className="line-clamp-2 text-[10px] opacity-80">{m.content}</div>
    </div>
  );
  const style = (isRoot: boolean) => ({
    width: 200,
    borderRadius: 8,
    border: isRoot ? "2px solid #4f46e5" : "1px solid #a1a1aa",
    padding: 6,
  });
  if (root) out.push({ id: root.id, position: { x: 0, y: 0 }, data: { label: label(root) }, style: style(true) });
  const byDepth = new Map<number, Memory[]>();
  for (const n of nodes) byDepth.set(n.depth, [...(byDepth.get(n.depth) ?? []), n.memory]);
  for (const [depth, ms] of byDepth) {
    const r = 260 * depth;
    ms.sort((a, b) => a.id.localeCompare(b.id)).forEach((m, i) => {
      const angle = (2 * Math.PI * i) / ms.length - Math.PI / 2;
      out.push({ id: m.id, position: { x: r * Math.cos(angle), y: r * Math.sin(angle) }, data: { label: label(m) }, style: style(false) });
    });
  }
  return out;
}

export function Graph() {
  const { client, canWrite } = useClient();
  const { id: rootId } = useParams();
  const navigate = useNavigate();
  const [theme] = useTheme();
  const [depth, setDepth] = useState(2);
  const [types, setTypes] = useState<RelationType[]>([]);
  const [focus, setFocus] = useState<string | null>(null);

  const recent = useQuery({ queryKey: ["memories", "graph-picker"], queryFn: ({ signal }) => client.memories.list({ limit: 50 }, { signal }) });
  const root = useQuery({ queryKey: ["memory", rootId], enabled: Boolean(rootId), queryFn: ({ signal }) => client.memories.get(String(rootId), {}, { signal }) });
  const graph = useQuery({
    queryKey: ["graph", rootId, depth, types],
    enabled: Boolean(rootId),
    queryFn: ({ signal }) => client.memories.relationships(String(rootId), { depth, types: types.length ? types : undefined, limit: 100 }, { signal }),
  });

  const { nodes, edges } = useMemo(() => {
    const nodes = layout(root.data, graph.data?.nodes ?? []);
    const edges: Edge[] = (graph.data?.edges ?? []).map((e) => ({
      id: e.id,
      source: e.source_id,
      target: e.target_id,
      label: e.relation_type,
      style: { stroke: COLORS[e.relation_type], strokeWidth: 2 },
      labelStyle: { fontSize: 10 },
      markerEnd: { type: MarkerType.ArrowClosed, color: COLORS[e.relation_type] },
    }));
    return { nodes, edges };
  }, [root.data, graph.data]);

  const all = new Map<string, Memory>([...(graph.data?.nodes ?? []).map((n) => [n.memory.id, n.memory] as const), ...(root.data ? [[root.data.id, root.data] as const] : [])]);
  const focused = focus ? all.get(focus) : root.data;

  return (
    <>
      <PageHeader
        title="Memory Graph"
        description="Typed relationships around one memory, up to three hops. The server checks readability at every hop: memories this agent cannot read are neither shown nor traversed, and no count reveals them."
      />
      <Card>
        <div className="flex flex-wrap items-end gap-3">
          <div className="min-w-64 flex-1">
            <Field label="Root memory">
              {(id) => (
                <Select id={id} value={rootId ?? ""} onChange={(e) => e.target.value && navigate(`/graph/${e.target.value}`)}>
                  <option value="">Choose a recent memory…</option>
                  {rootId && !recent.data?.memories.some((m) => m.id === rootId) && <option value={rootId}>{shortId(rootId)}</option>}
                  {recent.data?.memories.map((m) => (
                    <option key={m.id} value={m.id}>
                      {shortId(m.id)} · {(m.fact ? fmtFact(m.fact) : m.content).slice(0, 70)}
                    </option>
                  ))}
                </Select>
              )}
            </Field>
          </div>
          <Field label="Depth">
            {(id) => (
              <Select id={id} value={depth} onChange={(e) => setDepth(Number(e.target.value))}>
                <option value={1}>1 hop</option>
                <option value={2}>2 hops</option>
                <option value={3}>3 hops</option>
              </Select>
            )}
          </Field>
          <fieldset className="flex flex-wrap gap-2 text-sm">
            <legend className="text-xs font-medium text-zinc-700 dark:text-zinc-300">Relation types (none = all)</legend>
            {TYPES.map((t) => (
              <label key={t} className="flex items-center gap-1">
                <input type="checkbox" checked={types.includes(t)} onChange={(e) => setTypes(e.target.checked ? [...types, t] : types.filter((x) => x !== t))} />
                <span style={{ color: COLORS[t] }} aria-hidden="true">
                  ●
                </span>
                {t}
              </label>
            ))}
          </fieldset>
        </div>
      </Card>
      <div className="mt-4 grid grid-cols-1 gap-4 xl:grid-cols-[minmax(0,3fr)_minmax(0,1fr)]">
        <Card>
          {!rootId && <Empty>Choose a root memory.</Empty>}
          <ErrorNotice error={root.error ?? graph.error} />
          {rootId && (graph.isPending || root.isPending) && <Loading label="Loading graph" />}
          {graph.data && root.data && (
            <>
              <p className="mb-2 text-xs text-zinc-600 dark:text-zinc-400" data-testid="graph-summary">
                {graph.data.nodes.length} related memories · {graph.data.edges.length} relationships{graph.data.truncated ? " · truncated by the limit" : ""}. Click a node to
                inspect it; double-click to make it the root.
              </p>
              <div className="h-[34rem] rounded border border-zinc-200 dark:border-zinc-800" data-testid="graph-canvas">
                <ReactFlow
                  nodes={nodes}
                  edges={edges}
                  forceColorMode={theme}
                  fitView
                  nodesConnectable={false}
                  onNodeClick={(_e, n) => setFocus(n.id)}
                  onNodeDoubleClick={(_e, n) => navigate(`/graph/${n.id}`)}
                  proOptions={{ hideAttribution: false }}
                >
                  <Background />
                  <Controls showInteractive={false} />
                </ReactFlow>
              </div>
            </>
          )}
        </Card>
        <div className="space-y-4">
          {focused && (
            <Card title="Selected">
              <div className="flex flex-wrap gap-1">
                <Badge tone="indigo">{focused.memory_type}</Badge>
                <Badge>{focused.visibility}</Badge>
              </div>
              <p className="mt-2 text-sm">{focused.content}</p>
              {focused.fact && <p className="mt-2 text-xs">Fact: {fmtFact(focused.fact)}</p>}
              <p className="mt-2 text-xs">
                <Link className="underline" to={`/memories/${focused.id}`}>
                  Open {shortId(focused.id)}
                </Link>
              </p>
            </Card>
          )}
          {rootId && canWrite && <RelateForm source={rootId} candidates={[...all.values()].filter((m) => m.id !== rootId)} />}
        </div>
      </div>
    </>
  );
}

function RelateForm({ source, candidates }: { source: string; candidates: Memory[] }) {
  const { client } = useClient();
  const qc = useQueryClient();
  const relate = useMutation({
    mutationFn: (v: { target: string; type: RelationType; reason?: string }) => client.memories.relate(source, { target_id: v.target, relation_type: v.type, reason: v.reason }),
    onSuccess: () => void qc.invalidateQueries({ queryKey: ["graph"] }),
  });
  function submit(e: FormEvent<HTMLFormElement>) {
    e.preventDefault();
    const f = new FormData(e.currentTarget);
    const reason = String(f.get("reason") ?? "").trim();
    relate.mutate({ target: String(f.get("target")).trim(), type: f.get("type") as RelationType, reason: reason || undefined });
  }
  return (
    <Card title="Add a relationship from the root">
      <form onSubmit={submit} className="space-y-2">
        <Field label="Target memory id" hint={candidates.length ? "The full id; memories in this graph are suggested as you type." : undefined}>
          {(id) => <Input id={id} name="target" required list="graph-candidates" className="font-mono" />}
        </Field>
        <datalist id="graph-candidates">
          {candidates.map((m) => (
            <option key={m.id} value={m.id}>
              {m.content.slice(0, 60)}
            </option>
          ))}
        </datalist>
        <Field label="Type" hint="Supersession is a separate, transactional action (Conflict Resolution).">
          {(id) => (
            <Select id={id} name="type" defaultValue="related_to">
              {TYPES.filter((t) => t !== "supersedes").map((t) => (
                <option key={t}>{t}</option>
              ))}
            </Select>
          )}
        </Field>
        <Field label="Reason (optional)">{(id) => <Input id={id} name="reason" maxLength={1024} />}</Field>
        <ErrorNotice error={relate.error} />
        {relate.data && (
          <p role="status" className="text-xs">
            {relate.data.created ? "Relationship recorded." : "It already existed."} <Mono>{shortId(relate.data.relation.id)}</Mono>
          </p>
        )}
        <Button type="submit" disabled={relate.isPending}>
          Add relationship
        </Button>
      </form>
    </Card>
  );
}
