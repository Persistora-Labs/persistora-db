import type { Snapshot, SnapshotDiffResponse } from "@persistora-labs/sdk";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { type FormEvent, useState } from "react";
import { Link, useNavigate } from "react-router";
import { Badge, Button, Card, Confirm, Empty, ErrorNotice, Field, Input, Loading, Mono, PageHeader, ScrollRegion } from "../components/ui";
import { fmtNum, fmtTime, shortId } from "../lib/format";
import { useClient } from "../lib/session";

const DIFF_TONE = { removed: "red", changed: "amber", added: "green" } as const;

/**
 * Snapshots and branches. A snapshot is a durable set of immutable memory versions,
 * authorized per item when read. A branch is a private, writable copy-on-write overlay
 * on a snapshot. Nothing on this screen changes authoritative memory: merges happen on
 * the branch screen, one approved change at a time.
 */
export function Snapshots() {
  const { client, canWrite } = useClient();
  const qc = useQueryClient();
  const navigate = useNavigate();
  const snapshots = useQuery({ queryKey: ["snapshots"], queryFn: ({ signal }) => client.snapshots.list({ signal }) });
  const branches = useQuery({ queryKey: ["branches"], queryFn: ({ signal }) => client.branches.list({ signal }) });
  const [selected, setSelected] = useState<Snapshot | null>(null);
  const [diff, setDiff] = useState<SnapshotDiffResponse | null>(null);
  const [toDelete, setToDelete] = useState<Snapshot | null>(null);

  const create = useMutation({
    mutationFn: (req: { name: string; description?: string; shared: boolean; entity?: string }) =>
      client.snapshots.create({
        name: req.name,
        description: req.description,
        visibility: req.shared ? "tenant" : undefined,
        filters: req.entity ? { entity: req.entity } : undefined,
      }),
    onSuccess: (s) => {
      setSelected(s);
      setDiff(null);
      void qc.invalidateQueries({ queryKey: ["snapshots"] });
    },
  });
  const loadDiff = useMutation({ mutationFn: (id: string) => client.snapshots.diff(id, { limit: 200 }), onSuccess: setDiff });
  const remove = useMutation({
    mutationFn: (s: Snapshot) => client.snapshots.delete(s.id),
    onSuccess: () => {
      setToDelete(null);
      setSelected(null);
      setDiff(null);
      void qc.invalidateQueries({ queryKey: ["snapshots"] });
    },
  });
  const branch = useMutation({
    mutationFn: (req: { snapshot_id: string; name: string; description?: string }) => client.branches.create(req),
    onSuccess: (b) => {
      void qc.invalidateQueries({ queryKey: ["branches"] });
      void navigate(`/branches/${b.id}`);
    },
  });

  function submitSnapshot(e: FormEvent<HTMLFormElement>) {
    e.preventDefault();
    const f = new FormData(e.currentTarget);
    const text = (k: string) => String(f.get(k) ?? "").trim() || undefined;
    create.mutate({ name: text("name") ?? "", description: text("description"), shared: f.get("shared") === "on", entity: text("entity") });
  }

  function submitBranch(e: FormEvent<HTMLFormElement>) {
    e.preventDefault();
    if (!selected) return;
    const f = new FormData(e.currentTarget);
    const description = String(f.get("description") ?? "").trim() || undefined;
    branch.mutate({ snapshot_id: selected.id, name: String(f.get("name") ?? "").trim(), description });
  }

  const branchesOf = (id: string) => branches.data?.branches.filter((b) => b.snapshot_id === id) ?? [];

  return (
    <>
      <PageHeader
        title="Snapshots & Branches"
        description="A snapshot records which memory versions this agent could read at one moment; every read re-checks each item now, so a snapshot never restores revoked access, and purge always wins. A branch is a private workspace on a snapshot: add, change or hide memories without touching authoritative memory, then compare and merge selected changes explicitly."
      />
      <div className="grid grid-cols-1 gap-4 lg:grid-cols-2">
        <Card title="Snapshots">
          <ErrorNotice error={snapshots.error} />
          {snapshots.isPending && <Loading label="Loading snapshots" />}
          {snapshots.data && snapshots.data.snapshots.length === 0 && <Empty>No snapshots yet.</Empty>}
          {snapshots.data && snapshots.data.snapshots.length > 0 && (
            <ul className="space-y-1 text-sm" data-testid="snapshot-list">
              {snapshots.data.snapshots.map((s) => (
                <li key={s.id}>
                  <button
                    type="button"
                    onClick={() => {
                      setSelected(s);
                      setDiff(null);
                    }}
                    aria-pressed={selected?.id === s.id}
                    className={`w-full rounded-md px-2 py-1.5 text-left hover:bg-zinc-100 dark:hover:bg-zinc-800 ${selected?.id === s.id ? "bg-indigo-50 dark:bg-indigo-950" : ""}`}
                  >
                    <strong>{s.name}</strong> {s.visibility === "tenant" && <Badge tone="sky">shared</Badge>}{" "}
                    <span className="text-xs text-zinc-600 dark:text-zinc-400">
                      {fmtNum(s.readable_count)} readable · {fmtTime(s.created_at)}
                    </span>
                  </button>
                </li>
              ))}
            </ul>
          )}
        </Card>
        {canWrite && (
          <Card title="New snapshot">
            <form onSubmit={submitSnapshot} className="grid gap-3 sm:grid-cols-2" aria-label="New snapshot">
              <Field label="Name">{(id) => <Input id={id} name="name" required pattern="[A-Za-z0-9_.\-]{1,128}" placeholder="before-pricing-change" />}</Field>
              <Field label="Only facts about entity (optional)">{(id) => <Input id={id} name="entity" placeholder="customer:acme" />}</Field>
              <Field label="Description (optional)">{(id) => <Input id={id} name="description" />}</Field>
              <label className="flex items-center gap-2 self-end text-sm">
                <input type="checkbox" name="shared" /> Let the tenant open it (items stay filtered per reader)
              </label>
              <div className="sm:col-span-2">
                <Button type="submit" variant="primary" disabled={create.isPending}>
                  Capture snapshot
                </Button>
              </div>
            </form>
            <ErrorNotice error={create.error} />
          </Card>
        )}
      </div>

      {selected && (
        <Card title={`Snapshot ${selected.name}`} className="mt-4">
          <dl className="grid grid-cols-2 gap-x-4 gap-y-1 text-sm sm:grid-cols-4" data-testid="snapshot-detail">
            <dt className="text-zinc-600 dark:text-zinc-400">Captured</dt>
            <dd>{fmtTime(selected.created_at)}</dd>
            <dt className="text-zinc-600 dark:text-zinc-400">Readable now</dt>
            <dd>{fmtNum(selected.readable_count)}</dd>
            {selected.captured_count != null && (
              <>
                <dt className="text-zinc-600 dark:text-zinc-400">Captured items</dt>
                <dd>{fmtNum(selected.captured_count)}</dd>
                <dt className="text-zinc-600 dark:text-zinc-400">Purged since</dt>
                <dd>{fmtNum(selected.purged_count)}</dd>
              </>
            )}
            <dt className="text-zinc-600 dark:text-zinc-400">Id</dt>
            <dd>
              <Mono title={selected.id}>{shortId(selected.id)}</Mono>
            </dd>
          </dl>
          <div className="mt-3 flex flex-wrap gap-2">
            <Button onClick={() => loadDiff.mutate(selected.id)} disabled={loadDiff.isPending}>
              Compare with now
            </Button>
            <Button variant="danger" onClick={() => setToDelete(selected)}>
              Delete snapshot…
            </Button>
          </div>
          <ErrorNotice error={loadDiff.error} />
          {diff && (
            <div className="mt-3" data-testid="snapshot-diff">
              <p className="mb-1 text-xs text-zinc-600 dark:text-zinc-400">
                {diff.entries.length} difference{diff.entries.length === 1 ? "" : "s"} at {fmtTime(diff.reference_time)}
                {diff.truncated ? " · more exist" : ""} · content-free
              </p>
              {diff.entries.length === 0 ? (
                <Empty>Authoritative memory matches the snapshot.</Empty>
              ) : (
                <ScrollRegion label="Snapshot differences">
                  <ul className="space-y-1 text-xs">
                    {diff.entries.map((d) => (
                      <li key={`${d.kind}:${d.memory_id}`}>
                        <Badge tone={DIFF_TONE[d.kind]}>{d.kind}</Badge>{" "}
                        <Link className="underline" to={`/memories/${d.memory_id}`} title={d.memory_id}>
                          {shortId(d.memory_id)}
                        </Link>{" "}
                        {d.snapshot_version != null && <>v{d.snapshot_version} → </>}
                        {d.current_version != null ? `v${d.current_version}` : "gone"}
                      </li>
                    ))}
                  </ul>
                </ScrollRegion>
              )}
            </div>
          )}

          <h3 className="mt-4 mb-2 text-sm font-semibold">Branches of this snapshot</h3>
          {branchesOf(selected.id).length === 0 ? (
            <p className="text-sm text-zinc-600 dark:text-zinc-400">None of your branches use this snapshot.</p>
          ) : (
            <ul className="space-y-1 text-sm" data-testid="snapshot-branches">
              {branchesOf(selected.id).map((b) => (
                <li key={b.id}>
                  <Link className="underline" to={`/branches/${b.id}`}>
                    {b.name}
                  </Link>
                </li>
              ))}
            </ul>
          )}
          {canWrite && (
            <form onSubmit={submitBranch} className="mt-3 flex flex-wrap items-end gap-3" aria-label="New branch">
              <Field label="New branch name">{(id) => <Input id={id} name="name" required pattern="[A-Za-z0-9_.\-]{1,128}" placeholder="pricing-trial" />}</Field>
              <Field label="Description (optional)">{(id) => <Input id={id} name="description" />}</Field>
              <Button type="submit" variant="primary" disabled={branch.isPending}>
                Create branch
              </Button>
            </form>
          )}
          <ErrorNotice error={branch.error} />
        </Card>
      )}

      <Card title="Your branches" className="mt-4">
        <ErrorNotice error={branches.error} />
        {branches.isPending && <Loading label="Loading branches" />}
        {branches.data && branches.data.branches.length === 0 && <Empty>No branches yet. Select a snapshot to branch it.</Empty>}
        {branches.data && branches.data.branches.length > 0 && (
          <ScrollRegion label="Branches">
            <table className="w-full text-left text-sm" data-testid="branch-list">
              <thead>
                <tr className="text-xs">
                  <th className="py-1 pr-3">Branch</th>
                  <th className="py-1 pr-3">Changes</th>
                  <th className="py-1 pr-3">Updated</th>
                </tr>
              </thead>
              <tbody>
                {branches.data.branches.map((b) => (
                  <tr key={b.id} className="border-t border-zinc-100 dark:border-zinc-900">
                    <td className="py-1 pr-3">
                      <Link className="underline" to={`/branches/${b.id}`}>
                        {b.name}
                      </Link>
                    </td>
                    <td className="py-1 pr-3 text-xs">
                      +{b.changes.added} · ~{b.changes.overridden} · −{b.changes.hidden} · {b.changes.applied} merged
                    </td>
                    <td className="py-1 pr-3 text-xs">{fmtTime(b.updated_at)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </ScrollRegion>
        )}
      </Card>

      <Confirm
        open={toDelete !== null}
        onOpenChange={(o) => !o && setToDelete(null)}
        title="Delete this snapshot?"
        body={
          toDelete && (
            <p>
              Deletes the snapshot <strong>{toDelete.name}</strong>. Memories are never touched. A snapshot that branches still use cannot be deleted: delete those branches
              first.
            </p>
          )
        }
        confirmLabel="Delete snapshot"
        danger
        pending={remove.isPending}
        error={remove.error}
        onConfirm={() => toDelete && remove.mutate(toDelete)}
      />
    </>
  );
}
