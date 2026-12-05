import type {
  CreateMemoryRequest,
  Granularity,
  KeywordRanking,
  Memory,
  MemoryType,
  RetrievalDiagnostics,
  SegmentMatch,
  UpdateMemoryRequest,
  VectorStrategy,
  Visibility,
} from "@persistora-labs/sdk";
import { useInfiniteQuery, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { type FormEvent, useState } from "react";
import { Link, useNavigate, useParams } from "react-router";
import { Badge, Button, Card, Confirm, Dialog, Empty, ErrorNotice, Field, Input, Loading, Mono, PageHeader, Select, Textarea, cx } from "../components/ui";
import { fmtFact, fmtRelative, fmtTime, fromLocalInput, shortId, splitByCodePoints, validityState } from "../lib/format";
import { useClient } from "../lib/session";

const TYPES: MemoryType[] = ["episodic", "semantic", "procedural", "working"];

export function ValidityBadge({ m }: { m: Pick<Memory, "valid_from" | "valid_to"> }) {
  const s = validityState(m);
  return s === "current" ? <Badge tone="green">valid now</Badge> : s === "ended" ? <Badge tone="amber">no longer valid</Badge> : <Badge tone="sky">valid in future</Badge>;
}

export function MemoryBadges({ m }: { m: Memory }) {
  return (
    <span className="flex flex-wrap gap-1">
      <Badge tone="indigo">{m.memory_type}</Badge>
      <Badge tone={m.visibility === "private" ? "neutral" : "sky"}>{m.visibility}</Badge>
      <ValidityBadge m={m} />
      {m.fact && <Badge tone="amber">fact</Badge>}
    </span>
  );
}

export function Memories() {
  const { client, canWrite } = useClient();
  const { id: selected } = useParams();
  const navigate = useNavigate();
  const [type, setType] = useState<MemoryType | "">("");
  const [factOnly, setFactOnly] = useState(false);
  const [entity, setEntity] = useState("");
  const [query, setQuery] = useState("");
  const [submittedQuery, setSubmittedQuery] = useState("");
  const [creating, setCreating] = useState(false);
  const [keywordRanking, setKeywordRanking] = useState<KeywordRanking>("cover_density");
  const [granularity, setGranularity] = useState<Granularity>("memory");
  const [vectorStrategy, setVectorStrategy] = useState<VectorStrategy>("auto");

  const listParams = {
    memoryType: type || undefined,
    hasFact: factOnly || entity ? true : undefined,
    factEntity: entity.trim() || undefined,
  };
  const list = useInfiniteQuery({
    queryKey: ["memories", listParams],
    enabled: !submittedQuery,
    initialPageParam: undefined as string | undefined,
    queryFn: ({ pageParam, signal }) => client.memories.list({ ...listParams, limit: 25, cursor: pageParam }, { signal }),
    getNextPageParam: (last) => last.next_cursor ?? undefined,
  });
  const search = useQuery({
    queryKey: ["search", submittedQuery, listParams, keywordRanking, granularity, vectorStrategy],
    enabled: Boolean(submittedQuery),
    queryFn: ({ signal }) =>
      client.memories.search(
        {
          query: submittedQuery,
          limit: 25,
          filters: { memory_types: type ? [type] : undefined, entity: entity.trim() || undefined },
          // Segment retrieval ranks keywords with cover density only (the server refuses bm25).
          keyword_ranking: granularity === "segment" ? undefined : keywordRanking,
          granularity,
          vector_strategy: vectorStrategy,
        },
        { signal },
      ),
  });

  const rows: Array<{ memory: Memory; score?: number; segment?: SegmentMatch | null }> = submittedQuery
    ? (search.data?.results ?? []).map((h) => ({ memory: h.memory, score: h.score, segment: h.segment }))
    : (list.data?.pages.flatMap((p) => p.memories) ?? []).map((memory) => ({ memory }));

  function onSearch(e: FormEvent) {
    e.preventDefault();
    setSubmittedQuery(query.trim());
  }

  return (
    <>
      <PageHeader
        title="Memory Explorer"
        description="Browse, search and edit the memories this agent may read. Every change creates a new version; deletes are soft and keep history."
        actions={
          canWrite ? (
            <Button variant="primary" onClick={() => setCreating(true)}>
              New memory
            </Button>
          ) : (
            <Badge>read-only role</Badge>
          )
        }
      />
      <div className="grid grid-cols-1 gap-4 lg:grid-cols-[minmax(0,2fr)_minmax(0,3fr)]">
        <div className="space-y-3">
          <Card>
            <form onSubmit={onSearch} className="grid grid-cols-1 gap-3 sm:grid-cols-2">
              <div className="sm:col-span-2">
                <Field label="Search (keyword + vector, explainable ranking)">
                  {(id) => (
                    <div className="flex gap-2">
                      <Input id={id} value={query} onChange={(e) => setQuery(e.target.value)} placeholder="e.g. billing preference" />
                      <Button type="submit">Search</Button>
                      {submittedQuery && (
                        <Button
                          onClick={() => {
                            setQuery("");
                            setSubmittedQuery("");
                          }}
                        >
                          Clear
                        </Button>
                      )}
                    </div>
                  )}
                </Field>
              </div>
              <Field label="Type">
                {(id) => (
                  <Select id={id} value={type} onChange={(e) => setType(e.target.value as MemoryType | "")}>
                    <option value="">All types</option>
                    {TYPES.map((t) => (
                      <option key={t}>{t}</option>
                    ))}
                  </Select>
                )}
              </Field>
              <Field label="Fact entity">
                {(id) => <Input id={id} value={entity} onChange={(e) => setEntity(e.target.value)} placeholder="customer:acme" />}
              </Field>
              <label className="flex items-center gap-2 text-sm">
                <input
                  type="checkbox"
                  checked={factOnly}
                  disabled={Boolean(submittedQuery)}
                  onChange={(e) => setFactOnly(e.target.checked)}
                />{" "}
                Only memories with a structured fact{submittedQuery ? " (list mode only; clear the search to use it)" : ""}
              </label>
              <details className="text-sm sm:col-span-2">
                <summary className="cursor-pointer">Retrieval options</summary>
                <div className="mt-2 grid grid-cols-1 gap-3 sm:grid-cols-3">
                  <Field label="Retrieve">
                    {(id) => (
                      <Select id={id} value={granularity} onChange={(e) => setGranularity(e.target.value as Granularity)}>
                        <option value="memory">whole memories</option>
                        <option value="segment">segments (excerpts)</option>
                      </Select>
                    )}
                  </Field>
                  <Field label="Keyword ranking" hint={granularity === "segment" ? "Segments use cover density." : undefined}>
                    {(id) => (
                      <Select id={id} value={granularity === "segment" ? "cover_density" : keywordRanking} disabled={granularity === "segment"} onChange={(e) => setKeywordRanking(e.target.value as KeywordRanking)}>
                        <option value="cover_density">cover density (default)</option>
                        <option value="bm25">BM25 (over readable memories only)</option>
                      </Select>
                    )}
                  </Field>
                  <Field label="Vector strategy">
                    {(id) => (
                      <Select id={id} value={vectorStrategy} onChange={(e) => setVectorStrategy(e.target.value as VectorStrategy)}>
                        <option value="auto">auto</option>
                        <option value="exact">exact</option>
                        <option value="approximate">approximate (HNSW)</option>
                      </Select>
                    )}
                  </Field>
                </div>
              </details>
            </form>
          </Card>
          <ErrorNotice error={submittedQuery ? search.error : list.error} />
          {(submittedQuery ? search.isPending : list.isPending) && <Loading label="Loading memories" />}
          {submittedQuery && search.data && (
            <p className="text-xs text-zinc-600 dark:text-zinc-400">
              {search.data.results.length} results in {search.data.took_ms} ms · candidates: keyword {search.data.keyword_candidates}, vector{" "}
              {search.data.vector_candidates}, filter {search.data.filter_candidates}
            </p>
          )}
          {submittedQuery && search.data?.retrieval && <Diagnostics d={search.data.retrieval} />}
          <ul className="space-y-2" aria-label="Memories" data-testid="memory-list">
            {rows.map(({ memory: m, score, segment }) => (
              <li key={segment ? `${m.id}:${segment.id}` : m.id}>
                <Link
                  to={`/memories/${m.id}`}
                  aria-current={m.id === selected ? "true" : undefined}
                  className={cx(
                    "block rounded-lg border p-3 text-sm hover:border-indigo-400",
                    m.id === selected ? "border-indigo-500 bg-indigo-50 dark:bg-indigo-950/40" : "border-zinc-200 bg-white dark:border-zinc-800 dark:bg-zinc-900",
                  )}
                >
                  <div className="mb-1 flex items-center justify-between gap-2">
                    <MemoryBadges m={m} />
                    {score !== undefined && <Mono title="ranking score">{score.toFixed(3)}</Mono>}
                  </div>
                  {segment ? (
                    <>
                      <p className="line-clamp-3" data-testid="segment-hit">
                        {segment.content}
                      </p>
                      <p className="mt-1 text-xs text-zinc-600 dark:text-zinc-400">
                        segment #{segment.seq} · chars {segment.start_char}–{segment.end_char} · ≈{segment.approx_tokens} tokens · of memory {shortId(m.id)}
                      </p>
                    </>
                  ) : (
                    <p className="line-clamp-2">{m.content}</p>
                  )}
                  <p className="mt-1 text-xs text-zinc-600 dark:text-zinc-400">
                    {fmtFact(m.fact) || `v${m.version}`} · {fmtRelative(m.created_at)} · owner <Mono>{shortId(m.agent_id)}</Mono>
                  </p>
                </Link>
              </li>
            ))}
          </ul>
          {!submittedQuery && list.hasNextPage && (
            <Button onClick={() => list.fetchNextPage()} disabled={list.isFetchingNextPage}>
              {list.isFetchingNextPage ? "Loading…" : "Load more"}
            </Button>
          )}
          {rows.length === 0 &&
            !(submittedQuery ? search.isPending : list.isPending) &&
            (submittedQuery || type || entity.trim() || factOnly ? (
              <Empty>No memories match.</Empty>
            ) : (
              <Empty>
                {canWrite
                  ? "No memories this agent can read yet. Create one with New memory, or let an agent write through the API."
                  : "No memories this agent can read yet. A reader sees memories shared with the tenant and its own."}
              </Empty>
            ))}
        </div>
        <div>{selected ? <MemoryDetail id={selected} onDeleted={() => navigate("/memories")} /> : <Empty>Select a memory to see its details and history.</Empty>}</div>
      </div>
      {creating && <CreateMemoryDialog onClose={() => setCreating(false)} onCreated={(m) => navigate(`/memories/${m.id}`)} />}
    </>
  );
}

function MemoryDetail({ id, onDeleted }: { id: string; onDeleted: () => void }) {
  const { client, agent, isAdmin } = useClient();
  const qc = useQueryClient();
  const [editing, setEditing] = useState(false);
  const [deleting, setDeleting] = useState(false);
  const mem = useQuery({ queryKey: ["memory", id], queryFn: ({ signal }) => client.memories.get(id, {}, { signal }) });
  const versions = useQuery({ queryKey: ["versions", id], queryFn: ({ signal }) => client.memories.listVersions(id, { limit: 100 }, { signal }) });
  const del = useMutation({
    mutationFn: () => client.memories.delete(id),
    onSuccess: () => {
      void qc.invalidateQueries();
      onDeleted();
    },
  });

  if (mem.isPending) return <Loading label="Loading memory" />;
  if (mem.error) return <ErrorNotice error={mem.error} />;
  const m = mem.data;
  const canModify = isAdmin || (agent.role === "writer" && m.agent_id === agent.id);
  return (
    <div className="space-y-4" data-testid="memory-detail">
      <Card
        title={<span className="flex items-center gap-2">Memory <Mono>{m.id}</Mono></span>}
        actions={
          <>
            <Link className="rounded-md px-2 py-1 text-sm underline" to={`/temporal/${m.id}`}>
              Timeline
            </Link>
            <Link className="rounded-md px-2 py-1 text-sm underline" to={`/graph/${m.id}`}>
              Graph
            </Link>
            {canModify && <Button onClick={() => setEditing(true)}>Edit</Button>}
            {canModify && (
              <Button variant="danger" onClick={() => setDeleting(true)}>
                Delete
              </Button>
            )}
          </>
        }
      >
        <MemoryBadges m={m} />
        <p className="mt-3 text-sm whitespace-pre-wrap" data-testid="memory-content">
          {m.content}
        </p>
        {m.fact && (
          <p className="mt-3 rounded-md bg-amber-50 p-2 text-sm dark:bg-amber-950/40">
            <span className="font-medium">Fact:</span> {fmtFact(m.fact)}
          </p>
        )}
        <dl className="mt-4 grid grid-cols-[9rem_1fr] gap-x-3 gap-y-1 text-sm">
          <dt className="text-zinc-600 dark:text-zinc-400">Version</dt>
          <dd data-testid="memory-version">{m.version}</dd>
          <dt className="text-zinc-600 dark:text-zinc-400">Owner agent</dt>
          <dd><Mono>{m.agent_id}</Mono>{m.agent_id === agent.id ? " (you)" : ""}</dd>
          <dt className="text-zinc-600 dark:text-zinc-400">Valid</dt>
          <dd>
            {fmtTime(m.valid_from)} → {m.valid_to ? fmtTime(m.valid_to) : "open"}
          </dd>
          <dt className="text-zinc-600 dark:text-zinc-400">Recorded</dt>
          <dd>{fmtTime(m.created_at)} (updated {fmtTime(m.updated_at)})</dd>
          <dt className="text-zinc-600 dark:text-zinc-400">Confidence / importance</dt>
          <dd>
            {m.confidence.toFixed(2)} / {m.importance.toFixed(2)}
          </dd>
          <dt className="text-zinc-600 dark:text-zinc-400">Source</dt>
          <dd>{m.source ?? "—"}</dd>
          <dt className="text-zinc-600 dark:text-zinc-400">Embedding</dt>
          <dd>{m.embedding_model ? `${m.embedding_model} (${m.embedding_dim} dims)` : "none"}</dd>
          <dt className="text-zinc-600 dark:text-zinc-400">Expires</dt>
          <dd>{m.expires_at ? fmtTime(m.expires_at) : "never"}</dd>
        </dl>
        {(Object.keys(m.metadata ?? {}).length > 0 || Object.keys(m.provenance ?? {}).length > 0) && (
          <details className="mt-3 text-sm">
            <summary className="cursor-pointer">Metadata and provenance</summary>
            <pre tabIndex={0} aria-label="Metadata and provenance" className="mt-2 overflow-x-auto rounded bg-zinc-100 p-2 text-xs dark:bg-zinc-950">{JSON.stringify({ metadata: m.metadata, provenance: m.provenance }, null, 2)}</pre>
          </details>
        )}
      </Card>
      <Card title="Version history (append-only)">
        <ErrorNotice error={versions.error} />
        <ol className="space-y-2" data-testid="version-list">
          {versions.data?.versions.map((v) => (
            <li key={v.version} className="rounded-md border border-zinc-200 p-2 text-sm dark:border-zinc-800">
              <div className="flex flex-wrap items-center gap-2">
                <strong>v{v.version}</strong>
                <Badge tone={v.change_kind === "create" ? "green" : v.change_kind === "update" ? "indigo" : "red"}>{v.change_kind}</Badge>
                <span className="text-xs text-zinc-600 dark:text-zinc-400">
                  recorded {fmtTime(v.recorded_at)}
                  {v.superseded_at ? ` · replaced ${fmtTime(v.superseded_at)}` : " · current"}
                </span>
              </div>
              {v.change_reason && <p className="mt-1 text-xs">Reason: {v.change_reason}</p>}
              <p className="mt-1 line-clamp-2 text-xs text-zinc-700 dark:text-zinc-300">{v.memory.content}</p>
            </li>
          ))}
        </ol>
        {versions.data && versions.data.next_after_version != null && (
          <p className="mt-2 text-xs text-zinc-600 dark:text-zinc-400">Showing the first 100 versions.</p>
        )}
      </Card>
      <Segments m={m} />
      {editing && <EditMemoryDialog m={m} onClose={() => setEditing(false)} />}
      <Confirm
        open={deleting}
        onOpenChange={setDeleting}
        title="Delete this memory?"
        body={
          <p>
            This is a <strong>soft delete</strong>: the memory stops being returned, and its full version history is kept and audited. Purging
            history is an admin operation not offered in Studio.
          </p>
        }
        confirmLabel="Delete memory"
        danger
        pending={del.isPending}
        error={del.error}
        onConfirm={() => del.mutate()}
      />
    </div>
  );
}

/** How the vector channel ran (counts cover only what this agent may read). */
function Diagnostics({ d }: { d: RetrievalDiagnostics }) {
  return (
    <p className="text-xs text-zinc-600 dark:text-zinc-400" data-testid="retrieval-diagnostics">
      vector: strategy <Mono>{d.vector_strategy}</Mono> · path <Mono>{d.vector_path}</Mono> · reason <Mono>{d.reason}</Mono>
      {d.estimated_candidates != null && <> · ≈{d.estimated_candidates > d.exact_threshold ? `>${d.exact_threshold}` : d.estimated_candidates} readable candidates</>} · exact threshold{" "}
      {d.exact_threshold}
      {d.ef_search != null && <> · ef_search {d.ef_search}</>}
    </p>
  );
}

/**
 * The current segments of a segmented memory, with their source offsets. Selecting a
 * segment marks its span inside the parent content. Offsets are code points.
 */
function Segments({ m }: { m: Memory }) {
  const { client } = useClient();
  const [selected, setSelected] = useState<number | null>(null);
  const seg = useQuery({ queryKey: ["segments", m.id, m.version], queryFn: ({ signal }) => client.memories.listSegments(m.id, { signal }) });
  if (seg.isPending) return <Loading label="Loading segments" />;
  if (seg.error) return <ErrorNotice error={seg.error} />;
  const r = seg.data;
  if (!r.segmentation && r.segments.length === 0) return null;
  const chosen = r.segments.find((s) => s.seq === selected);
  const [before, mid, after] = chosen ? splitByCodePoints(m.content, chosen.start_char, chosen.end_char) : [m.content, "", ""];
  return (
    <Card title={`Segments (${r.segments.length})`}>
      <p className="text-xs text-zinc-600 dark:text-zinc-400">
        {r.segmentation ? (
          <>
            strategy <Mono>{r.segmentation.strategy}</Mono> · max {r.segmentation.max_tokens ?? 256} tokens · overlap {r.segmentation.overlap_tokens ?? 0}
          </>
        ) : (
          "no segmentation configured"
        )}
        {" · "}
        {r.current ? "cut from the current content" : "stale: cut from older content, never retrieved"}. Segments are derived: they inherit this memory's access, validity and lifecycle.
      </p>
      <ol className="mt-2 space-y-1" data-testid="segment-list">
        {r.segments.map((s) => (
          <li key={s.id}>
            <button
              type="button"
              aria-pressed={selected === s.seq}
              onClick={() => setSelected(selected === s.seq ? null : s.seq)}
              className={cx(
                "w-full rounded border p-2 text-left text-xs",
                selected === s.seq ? "border-indigo-500 bg-indigo-50 dark:bg-indigo-950/40" : "border-zinc-200 dark:border-zinc-800",
              )}
            >
              <span className="font-medium">#{s.seq}</span> · chars {s.start_char}–{s.end_char} · ≈{s.approx_tokens} tokens
              {s.embedding_model ? ` · ${s.embedding_model} (${s.embedding_dim})` : ""}
              <span className="mt-1 line-clamp-2 block text-zinc-700 dark:text-zinc-300">{s.content}</span>
            </button>
          </li>
        ))}
      </ol>
      {chosen && (
        <div className="mt-3">
          <p className="text-xs font-medium">Segment #{chosen.seq} in the parent content</p>
          <p className="mt-1 max-h-64 overflow-auto rounded bg-zinc-100 p-2 text-xs whitespace-pre-wrap dark:bg-zinc-950" data-testid="segment-in-parent">
            {before}
            <mark className="bg-amber-200 dark:bg-amber-700 dark:text-white">{mid}</mark>
            {after}
          </p>
        </div>
      )}
    </Card>
  );
}

function num(v: FormDataEntryValue | null): number | undefined {
  if (v === null || v === "") return undefined;
  const n = Number(v);
  return Number.isFinite(n) ? n : undefined;
}

function str(v: FormDataEntryValue | null): string | undefined {
  const s = typeof v === "string" ? v.trim() : "";
  return s ? s : undefined;
}

function CreateMemoryDialog({ onClose, onCreated }: { onClose: () => void; onCreated: (m: Memory) => void }) {
  const { client } = useClient();
  const qc = useQueryClient();
  // Which fact fields are missing when the fact was only partly filled in (never dropped
  // silently: a memory without its fact is invisible to conflict detection).
  const [factMissing, setFactMissing] = useState<string[]>([]);
  const create = useMutation({
    mutationFn: (req: CreateMemoryRequest) => client.memories.create(req),
    onSuccess: (r) => {
      void qc.invalidateQueries();
      onCreated(r.memory);
      onClose();
    },
  });
  function submit(e: FormEvent<HTMLFormElement>) {
    e.preventDefault();
    const f = new FormData(e.currentTarget);
    const entity = str(f.get("entity"));
    const attribute = str(f.get("attribute"));
    const value = str(f.get("value"));
    const parts = { entity, attribute, value };
    const filled = Object.values(parts).filter(Boolean).length;
    const missing = filled > 0 && filled < 3 ? Object.keys(parts).filter((k) => !parts[k as keyof typeof parts]) : [];
    setFactMissing(missing);
    if (missing.length > 0) return;
    create.mutate({
      memory_type: (f.get("memory_type") as MemoryType) ?? "semantic",
      content: String(f.get("content") ?? ""),
      visibility: (f.get("visibility") as Visibility) ?? "private",
      source: str(f.get("source")),
      importance: num(f.get("importance")),
      confidence: num(f.get("confidence")),
      valid_from: fromLocalInput(String(f.get("valid_from") ?? "")),
      fact: entity && attribute && value ? { entity, attribute, value } : undefined,
      // A Studio form submission is a deliberate create; never deduplicate silently.
      deduplicate: false,
    });
  }
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title="New memory" description="Created as the signed-in agent. Identity always comes from the key, never from the form.">
      <form onSubmit={submit} className="grid grid-cols-2 gap-3">
        <Field label="Type">
          {(id) => (
            <Select id={id} name="memory_type" defaultValue="semantic">
              {TYPES.map((t) => (
                <option key={t}>{t}</option>
              ))}
            </Select>
          )}
        </Field>
        <Field label="Visibility">
          {(id) => (
            <Select id={id} name="visibility" defaultValue="private">
              <option value="private">private (owner and admins)</option>
              <option value="tenant">tenant (every agent of the tenant)</option>
            </Select>
          )}
        </Field>
        <div className="col-span-2">
          <Field label="Content">{(id) => <Textarea id={id} name="content" rows={4} required maxLength={65536} />}</Field>
        </div>
        <fieldset className="col-span-2 grid grid-cols-1 gap-2 rounded-md border border-zinc-200 p-2 sm:grid-cols-3 dark:border-zinc-800">
          <legend className="px-1 text-xs font-medium">Structured fact (optional; all three fields enable conflict detection)</legend>
          <Field label="Entity">
            {(id) => <Input id={id} name="entity" placeholder="customer:acme" aria-invalid={factMissing.includes("entity") || undefined} />}
          </Field>
          <Field label="Attribute">
            {(id) => <Input id={id} name="attribute" placeholder="billing_plan" aria-invalid={factMissing.includes("attribute") || undefined} />}
          </Field>
          <Field label="Value">
            {(id) => <Input id={id} name="value" placeholder="annual" aria-invalid={factMissing.includes("value") || undefined} />}
          </Field>
          {factMissing.length > 0 && (
            <p role="alert" className="text-xs text-red-800 sm:col-span-3 dark:text-red-200">
              A structured fact needs its entity, attribute and value (missing: {factMissing.join(", ")}). Fill in all three, or leave all
              three empty to store the memory without a fact. Nothing was saved.
            </p>
          )}
        </fieldset>
        <Field label="Source">{(id) => <Input id={id} name="source" placeholder="crm-sync" />}</Field>
        <Field label="Valid from (default: now)">{(id) => <Input id={id} name="valid_from" type="datetime-local" step={1} />}</Field>
        <Field label="Importance (0–1)">{(id) => <Input id={id} name="importance" type="number" min={0} max={1} step={0.05} />}</Field>
        <Field label="Confidence (0–1)">{(id) => <Input id={id} name="confidence" type="number" min={0} max={1} step={0.05} />}</Field>
        <div className="col-span-2">
          <ErrorNotice error={create.error} />
        </div>
        <div className="col-span-2 flex justify-end gap-2">
          <Button onClick={onClose}>Cancel</Button>
          <Button type="submit" variant="primary" disabled={create.isPending}>
            {create.isPending ? "Creating…" : "Create memory"}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}

function EditMemoryDialog({ m, onClose }: { m: Memory; onClose: () => void }) {
  const { client } = useClient();
  const qc = useQueryClient();
  const update = useMutation({
    mutationFn: (patch: UpdateMemoryRequest) => client.memories.update(m.id, patch),
    onSuccess: () => {
      void qc.invalidateQueries();
      onClose();
    },
  });
  function submit(e: FormEvent<HTMLFormElement>) {
    e.preventDefault();
    const f = new FormData(e.currentTarget);
    const patch: UpdateMemoryRequest = { expected_version: m.version, change_reason: str(f.get("change_reason")) };
    const content = String(f.get("content") ?? "");
    if (content !== m.content) patch.content = content;
    const vis = f.get("visibility") as Visibility;
    if (vis !== m.visibility) patch.visibility = vis;
    const imp = num(f.get("importance"));
    if (imp !== undefined && imp !== m.importance) patch.importance = imp;
    const conf = num(f.get("confidence"));
    if (conf !== undefined && conf !== m.confidence) patch.confidence = conf;
    update.mutate(patch);
  }
  return (
    <Dialog
      open
      onOpenChange={(o) => !o && onClose()}
      title={`Edit memory (version ${m.version})`}
      description="Saved with optimistic concurrency: if someone changed it meanwhile, the server refuses with version_conflict and nothing is overwritten."
    >
      <form onSubmit={submit} className="grid grid-cols-2 gap-3">
        <div className="col-span-2">
          <Field label="Content">{(id) => <Textarea id={id} name="content" rows={4} defaultValue={m.content} required />}</Field>
        </div>
        <Field label="Visibility">
          {(id) => (
            <Select id={id} name="visibility" defaultValue={m.visibility}>
              <option value="private">private</option>
              <option value="tenant">tenant</option>
            </Select>
          )}
        </Field>
        <Field label="Change reason (kept in history)">{(id) => <Input id={id} name="change_reason" placeholder="corrected by operator" />}</Field>
        <Field label="Importance">{(id) => <Input id={id} name="importance" type="number" min={0} max={1} step={0.05} defaultValue={m.importance} />}</Field>
        <Field label="Confidence">{(id) => <Input id={id} name="confidence" type="number" min={0} max={1} step={0.05} defaultValue={m.confidence} />}</Field>
        <div className="col-span-2">
          <ErrorNotice error={update.error} />
        </div>
        <div className="col-span-2 flex justify-end gap-2">
          <Button onClick={onClose}>Cancel</Button>
          <Button type="submit" variant="primary" disabled={update.isPending}>
            {update.isPending ? "Saving…" : "Save new version"}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}
