import type {
  CreateLifecyclePolicyRequest,
  LifecycleAction,
  LifecycleApplyItem,
  LifecycleApplyResponse,
  LifecycleMatch,
  LifecyclePolicy,
  LifecyclePreviewResponse,
  MemoryType,
} from "@persistora-labs/sdk";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { type FormEvent, useState } from "react";
import { Link } from "react-router";
import { Badge, Button, Card, Confirm, Empty, ErrorNotice, Field, Input, Loading, Mono, PageHeader, ScrollRegion, Select } from "../components/ui";
import { fmtTime, shortId } from "../lib/format";
import { useClient } from "../lib/session";

const TYPES: MemoryType[] = ["episodic", "semantic", "procedural", "working"];
const ACTION_TONE: Record<LifecycleAction, "amber" | "red" | "sky"> = { expire: "amber", delete: "red", lower_importance: "sky" };

function criteria(m: LifecycleMatch): string {
  const parts = [`unchanged ≥ ${m.unchanged_for_hours} h`];
  if (m.memory_types?.length) parts.push(`type ∈ {${m.memory_types.join(", ")}}`);
  if (m.max_importance != null) parts.push(`importance ≤ ${m.max_importance}`);
  if (m.max_confidence != null) parts.push(`confidence ≤ ${m.max_confidence}`);
  if (m.superseded != null) parts.push(m.superseded ? "superseded" : "not superseded");
  if (m.validity_ended != null) parts.push(m.validity_ended ? "validity ended" : "still valid");
  return parts.join(" · ");
}

function actionText(p: LifecyclePolicy): string {
  if (p.action === "expire") return `expire after ${p.expire_after_hours ?? 0} h`;
  if (p.action === "lower_importance") return `importance × ${p.importance_factor ?? 1}`;
  return "soft delete";
}

const key = (i: LifecycleApplyItem) => `${i.policy_id}:${i.memory_id}`;

/**
 * Memory lifecycle: policies (admins manage them), a read-only preview that explains
 * every recommendation, and apply, which re-checks each item on the server. "Dry run"
 * changes nothing; "Apply" asks for confirmation and then changes only the selected
 * memories, each through a new, audited version (history kept, nothing purged).
 */
export function Lifecycle() {
  const { client, isAdmin } = useClient();
  const qc = useQueryClient();
  const policies = useQuery({ queryKey: ["lifecycle-policies"], queryFn: ({ signal }) => client.lifecycle.listPolicies({ signal }) });
  const [preview, setPreview] = useState<LifecyclePreviewResponse | null>(null);
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [result, setResult] = useState<LifecycleApplyResponse | null>(null);
  const [confirmApply, setConfirmApply] = useState(false);
  const [toDelete, setToDelete] = useState<LifecyclePolicy | null>(null);

  const runPreview = useMutation({
    mutationFn: () => client.lifecycle.preview({ limit: 200 }),
    onSuccess: (r) => {
      setPreview(r);
      setSelected(new Set());
      setResult(null);
    },
  });
  const items: LifecycleApplyItem[] = (preview?.recommendations ?? [])
    .filter((r) => r.can_apply)
    .map((r) => ({ policy_id: r.policy_id, memory_id: r.memory_id, expected_version: r.memory_version }))
    .filter((i) => selected.has(key(i)));
  const apply = useMutation({
    mutationFn: (dryRun: boolean) => client.lifecycle.apply(items.slice(0, 100), { dryRun }),
    onSuccess: (r) => {
      setResult(r);
      setConfirmApply(false);
      if (!r.dry_run) void qc.invalidateQueries();
    },
  });
  const toggle = useMutation({
    mutationFn: (p: LifecyclePolicy) => client.lifecycle.setEnabled(p.id, !p.enabled),
    onSuccess: () => void qc.invalidateQueries({ queryKey: ["lifecycle-policies"] }),
  });
  const remove = useMutation({
    mutationFn: (p: LifecyclePolicy) => client.lifecycle.deletePolicy(p.id),
    onSuccess: () => {
      setToDelete(null);
      void qc.invalidateQueries({ queryKey: ["lifecycle-policies"] });
    },
  });

  return (
    <>
      <PageHeader
        title="Lifecycle"
        description="Policies describe which memories may be expired, soft-deleted or demoted, using structured fields only (age, type, importance, confidence, supersession, validity). Preview explains every recommendation and changes nothing. Apply re-checks each selected item on the server under this agent's rights; history and audit are always kept."
      />
      <div className="space-y-4">
        <Card title="Policies">
          <ErrorNotice error={policies.error ?? toggle.error} />
          {policies.isPending && <Loading label="Loading policies" />}
          {policies.data && policies.data.policies.length === 0 && <Empty>No lifecycle policies yet{isAdmin ? "." : " (admins create them)."}</Empty>}
          {policies.data && policies.data.policies.length > 0 && (
            <ul className="space-y-2 text-sm" data-testid="policy-list">
              {policies.data.policies.map((p) => (
                <li key={p.id} className="flex flex-wrap items-center gap-2" data-testid="policy-row">
                  <strong>{p.name}</strong>
                  <Badge tone={ACTION_TONE[p.action]}>{actionText(p)}</Badge>
                  <span className="text-xs text-zinc-600 dark:text-zinc-400">{criteria(p.match)}</span>
                  {!p.enabled && <Badge>disabled</Badge>}
                  {isAdmin && (
                    <span className="ml-auto flex gap-2">
                      <Button onClick={() => toggle.mutate(p)} disabled={toggle.isPending}>
                        {p.enabled ? "Disable" : "Enable"}
                      </Button>
                      <Button variant="danger" onClick={() => setToDelete(p)}>
                        Delete…
                      </Button>
                    </span>
                  )}
                </li>
              ))}
            </ul>
          )}
        </Card>
        {isAdmin && <NewPolicy onCreated={() => void qc.invalidateQueries({ queryKey: ["lifecycle-policies"] })} />}
        <Card
          title="Preview"
          actions={
            <Button variant="primary" onClick={() => runPreview.mutate()} disabled={runPreview.isPending}>
              {runPreview.isPending ? "Evaluating…" : "Run preview"}
            </Button>
          }
        >
          <ErrorNotice error={runPreview.error} />
          {!preview && <Empty>Run the preview to see what the enabled policies recommend for the memories this agent can read.</Empty>}
          {preview && (
            <p className="mb-2 text-xs text-zinc-600 dark:text-zinc-400" data-testid="lifecycle-summary">
              {preview.recommendations.length} recommendation{preview.recommendations.length === 1 ? "" : "s"} from {preview.policies} polic
              {preview.policies === 1 ? "y" : "ies"} · {preview.examined} examined · evaluated at {fmtTime(preview.reference_time)}
              {preview.truncated ? " · more exist" : ""} · nothing applied
            </p>
          )}
          {preview && preview.recommendations.length > 0 && (
            <ScrollRegion label="Recommendations">
              <table className="w-full text-left text-xs" data-testid="recommendation-list">
                <thead>
                  <tr>
                    <th className="py-1 pr-3">Select</th>
                    <th className="py-1 pr-3">Policy</th>
                    <th className="py-1 pr-3">Memory</th>
                    <th className="py-1 pr-3">Change</th>
                    <th className="py-1 pr-3">Why</th>
                  </tr>
                </thead>
                <tbody>
                  {preview.recommendations.map((r) => {
                    const k = `${r.policy_id}:${r.memory_id}`;
                    return (
                      <tr key={r.id} className="border-t border-zinc-100 align-top dark:border-zinc-900" data-testid="recommendation-row">
                        <td className="py-1 pr-3">
                          {r.can_apply ? (
                            <input
                              type="checkbox"
                              aria-label={`Select ${shortId(r.memory_id)} for ${r.policy_name}`}
                              checked={selected.has(k)}
                              onChange={(e) =>
                                setSelected((old) => {
                                  const next = new Set(old);
                                  if (e.target.checked) next.add(k);
                                  else next.delete(k);
                                  return next;
                                })
                              }
                            />
                          ) : (
                            <Badge title="Only the owning writer or an admin may apply this">owner/admin</Badge>
                          )}
                        </td>
                        <td className="py-1 pr-3">{r.policy_name}</td>
                        <td className="py-1 pr-3">
                          <Link className="underline" to={`/memories/${r.memory_id}`} title={r.memory_id}>
                            {shortId(r.memory_id)}
                          </Link>{" "}
                          v{r.memory_version} · {r.memory_type}
                        </td>
                        <td className="py-1 pr-3">
                          <Badge tone={ACTION_TONE[r.change.action]}>{r.change.action}</Badge>
                          {r.change.importance != null && <> → {r.change.importance}</>}
                          {r.change.expires_at && <> at {fmtTime(r.change.expires_at)}</>}
                        </td>
                        <td className="py-1 pr-3">
                          <ul className="list-disc pl-4">
                            {r.reasons.map((s) => (
                              <li key={s}>{s}</li>
                            ))}
                          </ul>
                        </td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </ScrollRegion>
          )}
          {preview && preview.recommendations.length > 0 && (
            <div className="mt-3 flex flex-wrap items-center gap-2">
              <span className="text-xs text-zinc-600 dark:text-zinc-400">{items.length} selected (max 100 per apply)</span>
              <Button onClick={() => apply.mutate(true)} disabled={items.length === 0 || apply.isPending}>
                Dry run
              </Button>
              <Button variant="danger" onClick={() => setConfirmApply(true)} disabled={items.length === 0 || apply.isPending}>
                Apply…
              </Button>
            </div>
          )}
          <ErrorNotice error={confirmApply ? null : apply.error} />
          {result && (
            <div className="mt-3 text-xs" data-testid="apply-result">
              <p className="mb-1 font-medium">
                {result.dry_run ? `Dry run: ${result.would_apply} would apply, nothing changed` : `Applied ${result.applied}`} · {result.skipped} skipped
              </p>
              <ul className="space-y-1">
                {result.results.map((x) => (
                  <li key={`${x.policy_id}:${x.memory_id}`}>
                    <Mono title={x.memory_id}>{shortId(x.memory_id)}</Mono>{" "}
                    <Badge tone={x.outcome === "applied" ? "green" : x.outcome === "would_apply" ? "sky" : "amber"}>{x.outcome}</Badge>
                    {x.version != null && <> · version {x.version}</>}
                  </li>
                ))}
              </ul>
            </div>
          )}
        </Card>
      </div>
      <Confirm
        open={confirmApply}
        onOpenChange={setConfirmApply}
        title={`Apply ${items.length} lifecycle change${items.length === 1 ? "" : "s"}?`}
        body={
          <p>
            Each selected memory is re-checked on the server (still readable, modifiable by this agent, unchanged since the preview, still matched) and then changed through
            a new version recorded as this agent, with the policy as the reason. Soft deletes and expiries keep the full history; nothing is purged.
          </p>
        }
        confirmLabel="Apply"
        danger
        pending={apply.isPending}
        error={apply.error}
        onConfirm={() => apply.mutate(false)}
      />
      <Confirm
        open={toDelete !== null}
        onOpenChange={(o) => !o && setToDelete(null)}
        title="Delete this policy?"
        body={toDelete && <p>Deletes the policy <strong>{toDelete.name}</strong>. Memories it already changed keep their versions and audit records.</p>}
        confirmLabel="Delete policy"
        danger
        pending={remove.isPending}
        error={remove.error}
        onConfirm={() => toDelete && remove.mutate(toDelete)}
      />
    </>
  );
}

function num(v: FormDataEntryValue | null): number | undefined {
  const s = String(v ?? "").trim();
  return s === "" ? undefined : Number(s);
}

function NewPolicy({ onCreated }: { onCreated: () => void }) {
  const { client } = useClient();
  const [action, setAction] = useState<LifecycleAction>("expire");
  const create = useMutation({
    mutationFn: (req: CreateLifecyclePolicyRequest) => client.lifecycle.createPolicy(req),
    onSuccess: onCreated,
  });

  function submit(e: FormEvent<HTMLFormElement>) {
    e.preventDefault();
    const f = new FormData(e.currentTarget);
    const tri = (name: string) => (f.get(name) === "yes" ? true : f.get(name) === "no" ? false : undefined);
    const types = TYPES.filter((t) => f.get(`type-${t}`) === "on");
    create.mutate({
      name: String(f.get("name") ?? "").trim(),
      action,
      match: {
        unchanged_for_hours: num(f.get("unchanged")) ?? 0,
        memory_types: types.length ? types : undefined,
        max_importance: num(f.get("max_importance")),
        max_confidence: num(f.get("max_confidence")),
        superseded: tri("superseded"),
        validity_ended: tri("validity_ended"),
      },
      expire_after_hours: action === "expire" ? (num(f.get("expire_after_hours")) ?? 24) : undefined,
      importance_factor: action === "lower_importance" ? (num(f.get("importance_factor")) ?? 0.5) : undefined,
    });
  }

  return (
    <Card title="New policy (admin)">
      <form onSubmit={submit} className="grid grid-cols-1 gap-3 sm:grid-cols-3" aria-label="New lifecycle policy">
        <Field label="Name">{(id) => <Input id={id} name="name" required placeholder="stale-working" />}</Field>
        <Field label="Action">
          {(id) => (
            <Select id={id} value={action} onChange={(e) => setAction(e.target.value as LifecycleAction)}>
              <option value="expire">expire</option>
              <option value="lower_importance">lower importance</option>
              <option value="delete">soft delete</option>
            </Select>
          )}
        </Field>
        {action === "expire" && <Field label="Expire after (hours)">{(id) => <Input id={id} name="expire_after_hours" type="number" min={0} max={8760} defaultValue={24} />}</Field>}
        {action === "lower_importance" && (
          <Field label="Importance factor (0–1)">{(id) => <Input id={id} name="importance_factor" type="number" step="0.05" min={0.05} max={0.95} defaultValue={0.5} />}</Field>
        )}
        {action === "delete" && <div />}
        <Field label="Unchanged for at least (hours)">{(id) => <Input id={id} name="unchanged" type="number" min={0} max={87600} defaultValue={72} />}</Field>
        <Field label="Max importance (optional)">{(id) => <Input id={id} name="max_importance" type="number" step="0.05" min={0} max={1} />}</Field>
        <Field label="Max confidence (optional)">{(id) => <Input id={id} name="max_confidence" type="number" step="0.05" min={0} max={1} />}</Field>
        <Field label="Superseded">
          {(id) => (
            <Select id={id} name="superseded" defaultValue="any">
              <option value="any">any</option>
              <option value="yes">only superseded</option>
              <option value="no">only not superseded</option>
            </Select>
          )}
        </Field>
        <Field label="Validity">
          {(id) => (
            <Select id={id} name="validity_ended" defaultValue="any">
              <option value="any">any</option>
              <option value="yes">validity ended</option>
              <option value="no">still valid</option>
            </Select>
          )}
        </Field>
        <fieldset className="text-sm">
          <legend className="mb-1 font-medium">Memory types (none = all)</legend>
          <div className="flex flex-wrap gap-x-3">
            {TYPES.map((t) => (
              <label key={t}>
                <input type="checkbox" name={`type-${t}`} /> {t}
              </label>
            ))}
          </div>
        </fieldset>
        <div className="sm:col-span-3 flex items-center gap-3">
          <Button type="submit" variant="primary" disabled={create.isPending}>
            Create policy
          </Button>
          <span className="text-xs text-zinc-600 dark:text-zinc-400">A policy never acts by itself: it only produces recommendations.</span>
        </div>
      </form>
      <ErrorNotice error={create.error} />
    </Card>
  );
}
