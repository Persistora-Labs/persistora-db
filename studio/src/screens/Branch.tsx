import type { BranchChange, BranchCompareResponse, BranchMemory, MemoryType, MergeBranchResponse, MergeState } from "@persistora-labs/sdk";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { type FormEvent, useState } from "react";
import { Link, useNavigate, useParams } from "react-router";
import { Badge, Button, Card, Confirm, Dialog, Empty, ErrorNotice, Field, Input, Loading, Mono, PageHeader, ScrollRegion, Select, Textarea } from "../components/ui";
import { fmtFact, fmtTime, shortId } from "../lib/format";
import { useClient } from "../lib/session";

const TYPES: MemoryType[] = ["semantic", "episodic", "procedural", "working"];
const ORIGIN_TONE = { base: "neutral", overridden: "amber", added: "green" } as const;
const KIND_TONE = { add: "green", override: "amber", hide: "red" } as const;
const STATE_TONE: Record<MergeState, "green" | "sky" | "red" | "amber" | "neutral" | "indigo"> = {
  ready: "green",
  rebasable: "sky",
  conflict: "red",
  stale: "amber",
  unavailable: "neutral",
  applied: "indigo",
};
const STATE_HELP: Record<MergeState, string> = {
  ready: "Memory is unchanged since the snapshot: the change applies as made.",
  rebasable: "Memory changed since the snapshot, but not in the fields this branch changed: only the branch's fields are written.",
  conflict: "A field changed in both the branch and memory, to different values. Not approvable: revise the branch.",
  stale: "The memory changed since the snapshot, so hiding it would delete newer knowledge. Not approvable.",
  unavailable: "The memory is gone or no longer readable by this agent.",
  applied: "Already merged.",
};

/** A field value from the comparison, as plain text (rendered as text, never as HTML). */
function show(v: unknown): string {
  if (v == null) return "—";
  if (typeof v === "string") return v;
  if (typeof v === "object" && v && "entity" in v && "attribute" in v && "value" in v) return fmtFact(v as { entity: string; attribute: string; value: string });
  return JSON.stringify(v);
}

/**
 * One branch: its view (captured memories with the branch's changes applied), the
 * changes themselves, and a three-way comparison with explicit, token-checked merge.
 * Writes here change only the branch until "Merge…" is confirmed.
 */
export function BranchScreen() {
  const { id = "" } = useParams();
  const { client, agent, canWrite } = useClient();
  const qc = useQueryClient();
  const navigate = useNavigate();
  const branch = useQuery({ queryKey: ["branch", id], queryFn: ({ signal }) => client.branches.get(id, { signal }) });
  const view = useQuery({ queryKey: ["branch", id, "memories"], queryFn: ({ signal }) => client.branches.memories(id, { limit: 100 }, { signal }) });
  const changes = useQuery({ queryKey: ["branch", id, "changes"], queryFn: ({ signal }) => client.branches.changes(id, { signal }) });
  const [comparison, setComparison] = useState<BranchCompareResponse | null>(null);
  const [approved, setApproved] = useState<Set<string>>(new Set());
  const [merged, setMerged] = useState<MergeBranchResponse | null>(null);
  const [confirmMerge, setConfirmMerge] = useState(false);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [toRevert, setToRevert] = useState<BranchChange | null>(null);
  const [editing, setEditing] = useState<BranchMemory | null>(null);

  const mine = canWrite && branch.data?.created_by === agent.id;
  const refresh = () => {
    setComparison(null);
    setApproved(new Set());
    void qc.invalidateQueries({ queryKey: ["branch", id] });
    void qc.invalidateQueries({ queryKey: ["branches"] });
  };

  const write = useMutation({
    mutationFn: (body: Parameters<typeof client.branches.writeChange>[1]) => client.branches.writeChange(id, body),
    onSuccess: () => {
      setEditing(null);
      refresh();
    },
  });
  const revert = useMutation({
    mutationFn: (c: BranchChange) => client.branches.revertChange(id, c.id),
    onSuccess: () => {
      setToRevert(null);
      refresh();
    },
  });
  const compare = useMutation({
    mutationFn: () => client.branches.compare(id),
    onSuccess: (r) => {
      setComparison(r);
      setApproved(new Set());
      setMerged(null);
    },
  });
  const items = (comparison?.entries ?? []).filter((e) => e.token && approved.has(e.change_id)).map((e) => ({ change_id: e.change_id, token: e.token as string }));
  const merge = useMutation({
    mutationFn: () => client.branches.merge(id, { items }),
    onSuccess: (r) => {
      setMerged(r);
      setConfirmMerge(false);
      refresh();
      void qc.invalidateQueries({ queryKey: ["memories"] });
    },
  });
  const remove = useMutation({
    mutationFn: () => client.branches.delete(id),
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: ["branches"] });
      void navigate("/snapshots");
    },
  });

  function submitAdd(e: FormEvent<HTMLFormElement>) {
    e.preventDefault();
    const form = e.currentTarget;
    const f = new FormData(form);
    const entity = String(f.get("entity") ?? "").trim();
    const attribute = String(f.get("attribute") ?? "").trim();
    const value = String(f.get("value") ?? "").trim();
    write.mutate(
      {
        kind: "add",
        memory: {
          memory_type: String(f.get("memory_type")) as MemoryType,
          content: String(f.get("content") ?? ""),
          fact: entity && attribute && value ? { entity, attribute, value } : undefined,
        },
      },
      { onSuccess: () => form.reset() },
    );
  }

  if (branch.isPending) return <Loading label="Loading branch" />;
  if (branch.error) return <ErrorNotice error={branch.error} />;
  const b = branch.data;

  return (
    <>
      <PageHeader
        title={`Branch ${b.name}`}
        description="A private workspace on a snapshot. Changes here never reach authoritative memory until you compare and merge selected changes; every read re-checks this agent's rights now."
        actions={
          <>
            <Link className="self-center text-sm underline" to="/snapshots">
              All snapshots & branches
            </Link>
            {mine && (
              <Button variant="danger" onClick={() => setConfirmDelete(true)}>
                Delete branch…
              </Button>
            )}
          </>
        }
      />
      <p className="mb-4 text-xs text-zinc-600 dark:text-zinc-400" data-testid="branch-summary">
        Snapshot <Mono title={b.snapshot_id}>{shortId(b.snapshot_id)}</Mono> · +{b.changes.added} added · {b.changes.overridden} overridden · {b.changes.hidden} hidden ·{" "}
        {b.changes.applied} merged · {Math.ceil(b.stored_bytes / 1024)} KiB stored · updated {fmtTime(b.updated_at)}
        {!mine && " · read-only for this agent"}
      </p>

      <div className="grid grid-cols-1 gap-4 lg:grid-cols-2">
        <Card title="Branch view">
          <ErrorNotice error={view.error ?? write.error} />
          {view.isPending && <Loading label="Loading branch memories" />}
          {view.data && view.data.items.length === 0 && <Empty>No memories in this branch that this agent can read.</Empty>}
          {view.data && view.data.items.length > 0 && (
            <ul className="space-y-2 text-sm" data-testid="branch-memories">
              {view.data.items.map((it) => (
                <li key={it.memory.id} className="rounded border border-zinc-100 p-2 dark:border-zinc-800" data-testid="branch-memory">
                  <div className="flex flex-wrap items-center gap-2 text-xs">
                    <Badge tone={ORIGIN_TONE[it.origin]}>{it.origin}</Badge>
                    <Mono title={it.memory.id}>{shortId(it.memory.id)}</Mono>
                    <span>{it.memory.memory_type}</span>
                    {it.memory.fact && <span className="text-zinc-600 dark:text-zinc-400">{fmtFact(it.memory.fact)}</span>}
                    {mine && it.origin !== "added" && (
                      <span className="ml-auto flex gap-1">
                        <Button onClick={() => setEditing(it)}>Override…</Button>
                        <Button onClick={() => write.mutate({ kind: "hide", memory_id: it.memory.id })} disabled={write.isPending}>
                          Hide
                        </Button>
                      </span>
                    )}
                  </div>
                  <p className="mt-1 line-clamp-3 whitespace-pre-wrap">{it.memory.content}</p>
                </li>
              ))}
            </ul>
          )}
          {view.data?.next_cursor && <p className="mt-2 text-xs text-zinc-600 dark:text-zinc-400">Showing the first 100.</p>}
        </Card>

        <div className="space-y-4">
          {mine && (
            <Card title="Add a memory in this branch">
              <form onSubmit={submitAdd} className="grid gap-3 sm:grid-cols-3" aria-label="Add branch memory">
                <Field label="Type">
                  {(fid) => (
                    <Select id={fid} name="memory_type" defaultValue="semantic">
                      {TYPES.map((t) => (
                        <option key={t}>{t}</option>
                      ))}
                    </Select>
                  )}
                </Field>
                <div className="sm:col-span-2">
                  <Field label="Content">{(fid) => <Textarea id={fid} name="content" required rows={2} />}</Field>
                </div>
                <Field label="Fact entity (optional)">{(fid) => <Input id={fid} name="entity" />}</Field>
                <Field label="Fact attribute">{(fid) => <Input id={fid} name="attribute" />}</Field>
                <Field label="Fact value">{(fid) => <Input id={fid} name="value" />}</Field>
                <div className="sm:col-span-3">
                  <Button type="submit" variant="primary" disabled={write.isPending}>
                    Add to branch
                  </Button>
                </div>
              </form>
            </Card>
          )}

          <Card title="Changes">
            <ErrorNotice error={changes.error} />
            {changes.isPending && <Loading label="Loading changes" />}
            {changes.data && changes.data.changes.length === 0 && <Empty>No changes yet.</Empty>}
            {changes.data && changes.data.changes.length > 0 && (
              <ul className="space-y-1 text-sm" data-testid="branch-changes">
                {changes.data.changes.map((c) => (
                  <li key={c.id} className="flex flex-wrap items-center gap-2" data-testid="branch-change">
                    <Badge tone={KIND_TONE[c.kind]}>{c.kind}</Badge>
                    <Mono title={c.memory_id ?? c.id}>{shortId(c.memory_id ?? c.id)}</Mono>
                    {c.base_version != null && <span className="text-xs">from v{c.base_version}</span>}
                    <span className="text-xs">rev {c.revision}</span>
                    {c.applied ? (
                      <Badge tone="indigo">merged as v{c.applied.version}</Badge>
                    ) : (
                      mine && (
                        <Button className="ml-auto" onClick={() => setToRevert(c)}>
                          Revert…
                        </Button>
                      )
                    )}
                  </li>
                ))}
              </ul>
            )}
          </Card>
        </div>
      </div>

      <Card
        title="Compare & merge"
        className="mt-4"
        actions={
          <Button variant="primary" onClick={() => compare.mutate()} disabled={compare.isPending}>
            {compare.isPending ? "Comparing…" : "Compare with memory"}
          </Button>
        }
      >
        <ErrorNotice error={compare.error} />
        {!comparison && <Empty>Compare each change three ways: the snapshot version, this branch and current memory. Comparing changes nothing.</Empty>}
        {comparison && (
          <p className="mb-2 text-xs text-zinc-600 dark:text-zinc-400" data-testid="compare-summary">
            {comparison.entries.length} change{comparison.entries.length === 1 ? "" : "s"} compared at {fmtTime(comparison.reference_time)} · nothing merged
          </p>
        )}
        {comparison && comparison.entries.length > 0 && (
          <ScrollRegion label="Comparison">
            <table className="w-full text-left text-xs" data-testid="compare-list">
              <thead>
                <tr>
                  <th className="py-1 pr-3">Approve</th>
                  <th className="py-1 pr-3">Change</th>
                  <th className="py-1 pr-3">State</th>
                  <th className="py-1 pr-3">Fields (snapshot → branch · current)</th>
                </tr>
              </thead>
              <tbody>
                {comparison.entries.map((e) => (
                  <tr key={e.change_id} className="border-t border-zinc-100 align-top dark:border-zinc-900" data-testid="compare-row">
                    <td className="py-1 pr-3">
                      {e.token && mine ? (
                        <input
                          type="checkbox"
                          aria-label={`Approve ${e.kind} ${shortId(e.memory_id ?? e.change_id)}`}
                          checked={approved.has(e.change_id)}
                          onChange={(ev) =>
                            setApproved((old) => {
                              const next = new Set(old);
                              if (ev.target.checked) next.add(e.change_id);
                              else next.delete(e.change_id);
                              return next;
                            })
                          }
                        />
                      ) : (
                        "—"
                      )}
                    </td>
                    <td className="py-1 pr-3">
                      <Badge tone={KIND_TONE[e.kind]}>{e.kind}</Badge> → {e.action}{" "}
                      {e.memory_id && (
                        <Link className="underline" to={`/memories/${e.memory_id}`} title={e.memory_id}>
                          {shortId(e.memory_id)}
                        </Link>
                      )}
                      {e.base_version != null && <> v{e.base_version}</>}
                      {e.current_version != null && e.current_version !== e.base_version && <> (now v{e.current_version})</>}
                    </td>
                    <td className="py-1 pr-3">
                      <Badge tone={STATE_TONE[e.state]} title={STATE_HELP[e.state]}>
                        {e.state}
                      </Badge>
                      {e.fact_conflicts.length > 0 && (
                        <div className="mt-1" title="Readable memories with the same fact entity and attribute but another value. Merging does not supersede them.">
                          contradicts {e.fact_conflicts.length} live memor{e.fact_conflicts.length === 1 ? "y" : "ies"}
                        </div>
                      )}
                    </td>
                    <td className="py-1 pr-3">
                      {e.fields.length === 0 ? (
                        <span className="text-zinc-600 dark:text-zinc-400">{e.kind === "add" ? "new memory" : e.kind === "hide" ? "delete on merge" : "—"}</span>
                      ) : (
                        <ul className="space-y-1">
                          {e.fields.map((f) => (
                            <li key={f.field}>
                              <strong>{f.field}</strong>{" "}
                              <Badge tone={f.status === "conflict" ? "red" : f.status === "both_same" ? "neutral" : "sky"}>{f.status.replace("_", " ")}</Badge>
                              <div className="line-clamp-2 whitespace-pre-wrap">
                                {show(f.base)} → <span className="font-medium">{show(f.branch)}</span>
                                {f.status !== "branch_only" && <> · now {show(f.current)}</>}
                              </div>
                            </li>
                          ))}
                        </ul>
                      )}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </ScrollRegion>
        )}
        {comparison && mine && (
          <div className="mt-3 flex flex-wrap items-center gap-2">
            <span className="text-xs text-zinc-600 dark:text-zinc-400">{items.length} approved (max 100 per merge)</span>
            <Button
              variant="danger"
              onClick={() => {
                merge.reset();
                setConfirmMerge(true);
              }} disabled={items.length === 0 || items.length > 100 || merge.isPending}>
              Merge approved…
            </Button>
          </div>
        )}
        {merged && (
          <div className="mt-3 text-xs" data-testid="merge-result">
            <p className="mb-1 font-medium">Merged {merged.applied.length} change{merged.applied.length === 1 ? "" : "s"} into memory</p>
            <ul className="space-y-1">
              {merged.applied.map((a) => (
                <li key={a.change_id}>
                  <Badge tone="indigo">{a.action}</Badge>{" "}
                  <Link className="underline" to={`/memories/${a.memory_id}`} title={a.memory_id}>
                    {shortId(a.memory_id)}
                  </Link>{" "}
                  version {a.version}
                </li>
              ))}
            </ul>
          </div>
        )}
      </Card>

      <OverrideDialog
        item={editing}
        pending={write.isPending}
        error={write.error}
        onClose={() => setEditing(null)}
        onSave={(changes) => editing && write.mutate({ kind: "override", memory_id: editing.memory.id, changes })}
      />
      <Confirm
        open={confirmMerge}
        onOpenChange={setConfirmMerge}
        title={`Merge ${items.length} approved change${items.length === 1 ? "" : "s"} into memory?`}
        body={
          <>
            <p>
              The server re-checks every approved change in one transaction. If memory or the branch moved since this comparison, nothing is merged and you must compare
              again. Otherwise each change becomes a new, audited memory version recorded as this agent: additions create memories, overrides update only the branch's
              fields, hides soft-delete (history is kept).
            </p>
            <p>This changes authoritative memory for every agent that can read it.</p>
          </>
        }
        confirmLabel="Merge"
        danger
        pending={merge.isPending}
        error={merge.error}
        onConfirm={() => merge.mutate()}
      />
      <Confirm
        open={toRevert !== null}
        onOpenChange={(o) => !o && setToRevert(null)}
        title="Revert this change?"
        body={<p>Removes the {toRevert?.kind} change from the branch. Authoritative memory is not touched; this branch work cannot be recovered.</p>}
        confirmLabel="Revert change"
        danger
        pending={revert.isPending}
        error={revert.error}
        onConfirm={() => toRevert && revert.mutate(toRevert)}
      />
      <Confirm
        open={confirmDelete}
        onOpenChange={setConfirmDelete}
        title="Delete this branch?"
        body={<p>Discards the branch and its unmerged changes. Authoritative memory is not touched; merged changes stay merged.</p>}
        confirmLabel="Delete branch"
        danger
        pending={remove.isPending}
        error={remove.error}
        onConfirm={() => remove.mutate()}
      />
    </>
  );
}

function OverrideDialog({
  item,
  pending,
  error,
  onClose,
  onSave,
}: {
  item: BranchMemory | null;
  pending: boolean;
  error: unknown;
  onClose: () => void;
  onSave: (changes: { content?: string; importance?: number }) => void;
}) {
  function submit(e: FormEvent<HTMLFormElement>) {
    e.preventDefault();
    if (!item) return;
    const f = new FormData(e.currentTarget);
    const content = String(f.get("content") ?? "");
    const imp = String(f.get("importance") ?? "").trim();
    const changes: { content?: string; importance?: number } = {};
    if (content !== item.memory.content) changes.content = content;
    if (imp !== "" && Number(imp) !== item.memory.importance) changes.importance = Number(imp);
    onSave(changes);
  }
  return (
    <Dialog open={item !== null} onOpenChange={(o) => !o && onClose()} title="Override in this branch" description="Only this branch changes. Unchanged fields stay inherited from the snapshot.">
      {item && (
        <form onSubmit={submit} className="space-y-3" aria-label="Override branch memory">
          <Field label="Content">{(id) => <Textarea id={id} name="content" rows={4} defaultValue={item.memory.content} required />}</Field>
          <Field label="Importance (0–1)">{(id) => <Input id={id} name="importance" type="number" step="0.05" min={0} max={1} defaultValue={item.memory.importance} />}</Field>
          <ErrorNotice error={error} />
          <div className="flex justify-end gap-2">
            <Button onClick={onClose}>Cancel</Button>
            <Button type="submit" variant="primary" disabled={pending}>
              Save override
            </Button>
          </div>
        </form>
      )}
    </Dialog>
  );
}
