import type { Agent, CreateAgentRequest, Role, UpdateAgentRequest } from "@persistora-labs/sdk";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { type FormEvent, useState } from "react";
import { Badge, Button, Card, Confirm, Dialog, Empty, ErrorNotice, Field, Input, Loading, Mono, PageHeader, Select, ScrollRegion } from "../components/ui";
import { fmtTime, shortId } from "../lib/format";
import { useClient } from "../lib/session";

export function Agents() {
  const { client, isAdmin, agent: me } = useClient();
  const [creating, setCreating] = useState(false);
  const [selected, setSelected] = useState<string | null>(null);
  const agents = useQuery({
    queryKey: ["agents"],
    enabled: isAdmin,
    queryFn: async ({ signal }) => {
      const out: Agent[] = [];
      for await (const a of client.agents.iterate({ pageSize: 100 }, { signal })) out.push(a);
      return out;
    },
  });

  if (!isAdmin) {
    return (
      <>
        <PageHeader title="Agents" description="Agent identities, roles, budgets and API keys." />
        <Card title="Your agent">
          <AgentFacts a={me} />
          <p className="mt-3 text-sm text-zinc-600 dark:text-zinc-400">Managing other agents requires the admin role; the server refuses it for this key.</p>
        </Card>
      </>
    );
  }
  const current = agents.data?.find((a) => a.id === selected) ?? null;
  return (
    <>
      <PageHeader
        title="Agents"
        description="Every agent authenticates with its own API key; tenant and identity come only from the key. Keys are shown once, at creation or rotation, and stored by the server as hashes."
        actions={
          <Button variant="primary" onClick={() => setCreating(true)}>
            New agent
          </Button>
        }
      />
      <div className="grid grid-cols-1 gap-4 lg:grid-cols-[minmax(0,3fr)_minmax(0,2fr)]">
        <Card>
          <ErrorNotice error={agents.error} />
          {agents.isPending && <Loading label="Loading agents" />}
          {agents.data && (
            <ScrollRegion label="Agents table">
              <table className="w-full text-left text-sm" data-testid="agents-table">
                <caption className="sr-only">Agents of this tenant</caption>
                <thead className="text-xs text-zinc-600 dark:text-zinc-400">
                  <tr>
                    <th scope="col" className="py-2 pr-3">Name</th>
                    <th scope="col" className="py-2 pr-3">Role</th>
                    <th scope="col" className="py-2 pr-3">Rate / min</th>
                    <th scope="col" className="py-2 pr-3">Query budget</th>
                    <th scope="col" className="py-2 pr-3">State</th>
                    <th scope="col" className="py-2"><span className="sr-only">Actions</span></th>
                  </tr>
                </thead>
                <tbody>
                  {agents.data.map((a) => (
                    <tr key={a.id} className="border-t border-zinc-200 dark:border-zinc-800">
                      <td className="py-2 pr-3">
                        {a.name}
                        {a.id === me.id && <span className="text-xs text-zinc-600 dark:text-zinc-400"> (you)</span>}
                        <div><Mono>{shortId(a.id)}</Mono></div>
                      </td>
                      <td className="py-2 pr-3"><Badge tone={a.role === "admin" ? "indigo" : a.role === "writer" ? "sky" : "neutral"}>{a.role}</Badge></td>
                      <td className="py-2 pr-3 tabular-nums">{a.rate_limit_per_minute}</td>
                      <td className="py-2 pr-3 tabular-nums">{a.query_timeout_ms} ms</td>
                      <td className="py-2 pr-3">{a.disabled ? <Badge tone="red">disabled</Badge> : <Badge tone="green">active</Badge>}</td>
                      <td className="py-2 text-right">
                        <Button onClick={() => setSelected(a.id)} aria-label={`Manage ${a.name}`}>Manage</Button>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </ScrollRegion>
          )}
        </Card>
        <div>{current ? <AgentPanel key={current.id} a={current} isSelf={current.id === me.id} /> : <Empty>Select an agent to change its role, limits or keys.</Empty>}</div>
      </div>
      {creating && <CreateAgent onClose={() => setCreating(false)} />}
    </>
  );
}

function AgentFacts({ a }: { a: Agent }) {
  return (
    <dl className="grid grid-cols-[9rem_1fr] gap-y-1 text-sm">
      <dt className="text-zinc-600 dark:text-zinc-400">Name</dt>
      <dd>{a.name}</dd>
      <dt className="text-zinc-600 dark:text-zinc-400">Id</dt>
      <dd><Mono>{a.id}</Mono></dd>
      <dt className="text-zinc-600 dark:text-zinc-400">Role</dt>
      <dd>{a.role}</dd>
      <dt className="text-zinc-600 dark:text-zinc-400">Rate limit</dt>
      <dd>{a.rate_limit_per_minute} requests / minute (per replica)</dd>
      <dt className="text-zinc-600 dark:text-zinc-400">Query budget</dt>
      <dd>{a.query_timeout_ms} ms per statement</dd>
      <dt className="text-zinc-600 dark:text-zinc-400">Created</dt>
      <dd>{fmtTime(a.created_at)}</dd>
    </dl>
  );
}

/** A newly issued key, shown exactly once. */
function OneTimeKey({ apiKey, onDone }: { apiKey: string; onDone: () => void }) {
  const [copied, setCopied] = useState(false);
  return (
    <div className="space-y-3" data-testid="one-time-key">
      <p className="rounded-md bg-amber-50 p-3 text-sm text-amber-900 dark:bg-amber-950 dark:text-amber-100">
        Copy this key now and hand it to the agent through your secret manager. It is not stored anywhere in Studio and cannot be shown again.
      </p>
      <Input readOnly value={apiKey} aria-label="New API key" className="font-mono" onFocus={(e) => e.currentTarget.select()} />
      <div className="flex justify-end gap-2">
        <Button
          onClick={() => {
            void navigator.clipboard?.writeText(apiKey).then(() => setCopied(true));
          }}
        >
          {copied ? "Copied" : "Copy"}
        </Button>
        <Button variant="primary" onClick={onDone}>
          Done
        </Button>
      </div>
    </div>
  );
}

function CreateAgent({ onClose }: { onClose: () => void }) {
  const { client } = useClient();
  const qc = useQueryClient();
  const create = useMutation({
    mutationFn: (req: CreateAgentRequest) => client.agents.create(req),
    onSuccess: () => void qc.invalidateQueries({ queryKey: ["agents"] }),
  });
  function submit(e: FormEvent<HTMLFormElement>) {
    e.preventDefault();
    const f = new FormData(e.currentTarget);
    const rate = Number(f.get("rate"));
    const budget = Number(f.get("budget"));
    create.mutate({
      name: String(f.get("name")).trim(),
      role: f.get("role") as Role,
      rate_limit_per_minute: rate > 0 ? rate : undefined,
      query_timeout_ms: budget > 0 ? budget : undefined,
    });
  }
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title="New agent">
      {create.data ? (
        <OneTimeKey apiKey={create.data.api_key} onDone={onClose} />
      ) : (
        <form onSubmit={submit} className="grid grid-cols-2 gap-3">
          <div className="col-span-2">
            <Field label="Name" hint="Letters, digits, '_', '-', '.'">{(id) => <Input id={id} name="name" required maxLength={128} pattern="[A-Za-z0-9_.\-]+" />}</Field>
          </div>
          <Field label="Role">
            {(id) => (
              <Select id={id} name="role" defaultValue="writer">
                <option value="reader">reader (read own + tenant-visible)</option>
                <option value="writer">writer (also create/modify own)</option>
                <option value="admin">admin (whole tenant, agents)</option>
              </Select>
            )}
          </Field>
          <Field label="Rate limit / min (optional)">{(id) => <Input id={id} name="rate" type="number" min={1} />}</Field>
          <Field label="Query budget ms (optional)">{(id) => <Input id={id} name="budget" type="number" min={10} max={60000} />}</Field>
          <div className="col-span-2">
            <ErrorNotice error={create.error} />
          </div>
          <div className="col-span-2 flex justify-end gap-2">
            <Button onClick={onClose}>Cancel</Button>
            <Button type="submit" variant="primary" disabled={create.isPending}>
              Create agent
            </Button>
          </div>
        </form>
      )}
    </Dialog>
  );
}

function AgentPanel({ a, isSelf }: { a: Agent; isSelf: boolean }) {
  const { client } = useClient();
  const qc = useQueryClient();
  const [confirm, setConfirm] = useState<null | { title: string; body: string; label: string; danger?: boolean; run: () => Promise<unknown> }>(null);
  const [newKey, setNewKey] = useState<string | null>(null);
  const keys = useQuery({ queryKey: ["keys", a.id], queryFn: ({ signal }) => client.agents.listKeys(a.id, { signal }) });
  const act = useMutation({
    mutationFn: (run: () => Promise<unknown>) => run(),
    onSuccess: () => {
      setConfirm(null);
      void qc.invalidateQueries({ queryKey: ["agents"] });
      void qc.invalidateQueries({ queryKey: ["keys", a.id] });
    },
  });
  const update = (req: UpdateAgentRequest) => client.agents.update(a.id, req);

  function saveLimits(e: FormEvent<HTMLFormElement>) {
    e.preventDefault();
    const f = new FormData(e.currentTarget);
    const req: UpdateAgentRequest = {};
    const role = f.get("role") as Role;
    if (role !== a.role) req.role = role;
    const rate = Number(f.get("rate"));
    if (rate !== a.rate_limit_per_minute) req.rate_limit_per_minute = rate;
    const budget = Number(f.get("budget"));
    if (budget !== a.query_timeout_ms) req.query_timeout_ms = budget;
    if (Object.keys(req).length === 0) return;
    setConfirm({ title: `Update ${a.name}?`, body: "Takes effect on the agent's next request on every replica.", label: "Save", run: () => update(req) });
  }

  return (
    <div className="space-y-4">
      <Card title={a.name}>
        <AgentFacts a={a} />
        <form onSubmit={saveLimits} className="mt-4 grid grid-cols-3 gap-2">
          <Field label="Role">
            {(id) => (
              <Select id={id} name="role" defaultValue={a.role}>
                <option>reader</option>
                <option>writer</option>
                <option>admin</option>
              </Select>
            )}
          </Field>
          <Field label="Rate / min">{(id) => <Input id={id} name="rate" type="number" min={1} defaultValue={a.rate_limit_per_minute} />}</Field>
          <Field label="Budget ms">{(id) => <Input id={id} name="budget" type="number" min={10} max={60000} defaultValue={a.query_timeout_ms} />}</Field>
          <div className="col-span-3 flex flex-wrap justify-end gap-2">
            <Button
              variant={a.disabled ? "secondary" : "danger"}
              onClick={() =>
                setConfirm({
                  title: a.disabled ? `Enable ${a.name}?` : `Disable ${a.name}?`,
                  body: a.disabled
                    ? "Its existing keys work again."
                    : "Every key of this agent stops working on its next request, on every replica. Its memories are kept." +
                      (isSelf ? " This is your own agent: the server refuses it if no other usable admin would remain." : ""),
                  label: a.disabled ? "Enable" : "Disable",
                  danger: !a.disabled,
                  run: () => update({ disabled: !a.disabled }),
                })
              }
            >
              {a.disabled ? "Enable" : "Disable"}
            </Button>
            <Button type="submit">Save changes</Button>
          </div>
        </form>
      </Card>
      <Card
        title="API keys"
        actions={
          <Button
            onClick={() =>
              setConfirm({
                title: "Rotate keys?",
                body: "Issues a new key (shown once) and revokes the agent's other keys." + (isSelf ? " Your current Studio session uses one of them and will be locked." : ""),
                label: "Rotate",
                run: async () => {
                  const r = await client.agents.rotateKey(a.id, { revoke_existing: true });
                  setNewKey(r.api_key);
                },
              })
            }
          >
            Rotate
          </Button>
        }
      >
        <ErrorNotice error={keys.error} />
        <ul className="space-y-2 text-sm" data-testid="key-list">
          {keys.data?.keys.map((k) => (
            <li key={k.id} className="flex items-center justify-between gap-2">
              <span>
                <Mono>{k.key_prefix}…</Mono> · {fmtTime(k.created_at)} {k.revoked_at ? <Badge tone="red">revoked</Badge> : <Badge tone="green">active</Badge>}
              </span>
              {!k.revoked_at && (
                <Button
                  variant="ghost"
                  onClick={() =>
                    setConfirm({
                      title: "Revoke this key?",
                      body: `Key ${k.key_prefix}… stops working on its next request. This cannot be undone.`,
                      label: "Revoke",
                      danger: true,
                      run: () => client.agents.revokeKey(a.id, k.id),
                    })
                  }
                >
                  Revoke
                </Button>
              )}
            </li>
          ))}
        </ul>
        <p className="mt-2 text-xs text-zinc-600 dark:text-zinc-400">Only a short prefix is ever shown; the server stores key hashes.</p>
      </Card>
      <Confirm
        open={confirm !== null}
        onOpenChange={(o) => !o && setConfirm(null)}
        title={confirm?.title ?? ""}
        body={<p>{confirm?.body}</p>}
        confirmLabel={confirm?.label ?? "Confirm"}
        danger={confirm?.danger}
        pending={act.isPending}
        error={act.error}
        onConfirm={() => confirm && act.mutate(confirm.run)}
      />
      <Dialog open={newKey !== null} onOpenChange={(o) => !o && setNewKey(null)} title="New API key">
        {newKey && <OneTimeKey apiKey={newKey} onDone={() => setNewKey(null)} />}
      </Dialog>
    </div>
  );
}
