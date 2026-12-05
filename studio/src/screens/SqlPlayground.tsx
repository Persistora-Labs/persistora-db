import { PersistoraApiError, type QueryResponse } from "@persistora-labs/sdk";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { type FormEvent, type KeyboardEvent, useState } from "react";
import { Badge, Button, Card, Empty, ErrorNotice, Field, Mono, PageHeader, ScrollRegion, Select, Textarea } from "../components/ui";
import { useClient } from "../lib/session";

const EXAMPLES: Array<{ label: string; sql: string }> = [
  {
    label: "Current facts about an entity",
    sql: "SELECT attribute, value, confidence, valid_from\nFROM memories\nWHERE entity = $1 AND (valid_to IS NULL OR valid_to > NOW())\nORDER BY attribute, valid_from DESC\nLIMIT 50",
  },
  { label: "Memory mix by type", sql: "SELECT memory_type, count(*) AS n, avg(confidence)\nFROM memories\nGROUP BY memory_type\nORDER BY n DESC" },
  { label: "Recent versions", sql: "SELECT memory_id, version, change_kind, recorded_at\nFROM memory_versions\nORDER BY recorded_at DESC\nLIMIT 20" },
  { label: "Relationships by type", sql: "SELECT relation_type, count(*)\nFROM memory_relationships\nGROUP BY relation_type" },
  { label: "Denied requests (audit)", sql: "SELECT created_at, agent_id, action\nFROM audit_events\nWHERE outcome = 'denied'\nORDER BY created_at DESC\nLIMIT 50" },
];

interface HistoryEntry {
  sql: string;
  params: string[];
  at: string;
  outcome: string;
}

/** Query history lives in the React Query cache: in memory only, cleared on lock. */
const HISTORY_KEY = ["sql-history"] as const;

/**
 * SQL playground over `POST /v1/query`. The server parses and checks the query and
 * returns only rows this agent may read; Studio never interprets the SQL itself.
 */
export function SqlPlayground() {
  const { client } = useClient();
  const qc = useQueryClient();
  const [sql, setSql] = useState(EXAMPLES[0]?.sql ?? "");
  const [params, setParams] = useState("");
  const history = useQuery({ queryKey: HISTORY_KEY, queryFn: () => [] as HistoryEntry[], staleTime: Infinity, gcTime: Infinity });

  const paramList = () =>
    params
      .split("\n")
      .map((p) => p.trim())
      .filter((p) => p !== "");

  const run = useMutation({
    mutationFn: (v: { sql: string; params: string[] }) => client.query.run(v.sql, v.params),
    onSettled: (data, error, v) => {
      const outcome = data ? `${data.row_count} row${data.row_count === 1 ? "" : "s"}` : error instanceof PersistoraApiError ? error.code : "error";
      qc.setQueryData<HistoryEntry[]>(HISTORY_KEY, (old = []) => [{ sql: v.sql, params: v.params, at: new Date().toISOString(), outcome }, ...old].slice(0, 25));
    },
  });

  function submit(e?: FormEvent) {
    e?.preventDefault();
    if (sql.trim()) run.mutate({ sql, params: paramList() });
  }
  function onKey(e: KeyboardEvent<HTMLTextAreaElement>) {
    if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) submit();
  }

  return (
    <>
      <PageHeader
        title="SQL Playground"
        description="Read-only SELECTs over memories, memory_versions, memory_relationships, memory_segments, agents and audit_events. The server checks every query against an allowlist and returns only rows this agent may read; values in parameters are always bound. History stays in this tab's memory and is cleared on lock."
      />
      <div className="grid grid-cols-1 gap-4 xl:grid-cols-[minmax(0,3fr)_minmax(0,1fr)]">
        <div className="space-y-4">
          <Card>
            <form onSubmit={submit} className="space-y-3">
              <Field label="Example">
                {(id) => (
                  <Select
                    id={id}
                    value=""
                    onChange={(e) => {
                      const ex = EXAMPLES.find((x) => x.label === e.target.value);
                      if (ex) setSql(ex.sql);
                    }}
                  >
                    <option value="">Insert an example…</option>
                    {EXAMPLES.map((x) => (
                      <option key={x.label}>{x.label}</option>
                    ))}
                  </Select>
                )}
              </Field>
              <Field label="SQL" hint="Ctrl+Enter runs the query. See docs/SQL.md for the supported subset.">
                {(id) => <Textarea id={id} rows={8} value={sql} onChange={(e) => setSql(e.target.value)} onKeyDown={onKey} className="font-mono text-xs" spellCheck={false} />}
              </Field>
              <Field label="Parameters ($1, $2, … one per line)">
                {(id) => <Textarea id={id} rows={2} value={params} onChange={(e) => setParams(e.target.value)} className="font-mono text-xs" spellCheck={false} />}
              </Field>
              <Button type="submit" variant="primary" disabled={run.isPending}>
                {run.isPending ? "Running…" : "Run query"}
              </Button>
            </form>
          </Card>
          <QueryErrorNotice error={run.error} sql={run.variables?.sql ?? ""} />
          {run.data && <Results r={run.data} />}
          {!run.data && !run.error && <Empty>Results appear here.</Empty>}
        </div>
        <Card title="History (this session)">
          {(history.data ?? []).length === 0 ? (
            <p className="text-sm text-zinc-600 dark:text-zinc-400">No queries yet.</p>
          ) : (
            <ol className="space-y-2" data-testid="sql-history">
              {history.data?.map((h) => (
                <li key={h.at}>
                  <button
                    type="button"
                    className="w-full rounded border border-zinc-200 p-2 text-left text-xs hover:border-indigo-400 dark:border-zinc-800"
                    onClick={() => {
                      setSql(h.sql);
                      setParams(h.params.join("\n"));
                    }}
                  >
                    <span className="line-clamp-2 font-mono">{h.sql}</span>
                    <span className="text-zinc-600 dark:text-zinc-400">{h.outcome}</span>
                  </button>
                </li>
              ))}
            </ol>
          )}
        </Card>
      </div>
    </>
  );
}

/** The server's error, plus a caret under the position it reports. */
function QueryErrorNotice({ error, sql }: { error: unknown; sql: string }) {
  if (!error) return null;
  const m = error instanceof PersistoraApiError ? /\(at byte (\d+)\)$/.exec(error.message) : null;
  const pos = m ? Number(m[1]) : null;
  let context: { line: string; col: number } | null = null;
  if (pos !== null) {
    // Byte offset → string index (the query may hold non-ASCII text).
    const bytes = new TextEncoder().encode(sql);
    const before = new TextDecoder().decode(bytes.slice(0, Math.min(pos, bytes.length)));
    const lineStart = before.lastIndexOf("\n") + 1;
    const lineEnd = sql.indexOf("\n", before.length);
    context = { line: sql.slice(lineStart, lineEnd === -1 ? undefined : lineEnd), col: before.length - lineStart };
  }
  return (
    <div className="space-y-2">
      <ErrorNotice error={error} />
      {context && (
        <pre className="overflow-x-auto rounded bg-zinc-100 p-2 text-xs dark:bg-zinc-950" data-testid="sql-error-position">
          {context.line}
          {"\n"}
          {" ".repeat(context.col)}^
        </pre>
      )}
    </div>
  );
}

function Results({ r }: { r: QueryResponse }) {
  return (
    <Card title={<span>Result from <Mono>{r.table}</Mono></span>}>
      <p className="mb-2 text-xs text-zinc-600 dark:text-zinc-400" data-testid="sql-summary">
        {r.row_count} row{r.row_count === 1 ? "" : "s"} · {r.took_ms} ms · snapshot {r.snapshot_time}
        {r.has_more && r.next_offset != null ? ` · more rows: add OFFSET ${r.next_offset}` : ""}
      </p>
      <ScrollRegion label="Query result">
        <table className="w-full text-left text-xs" data-testid="sql-results">
          <thead>
            <tr>
              {r.columns.map((c, i) => (
                <th key={`${c.name}:${i}`} className="border-b border-zinc-200 py-1 pr-3 dark:border-zinc-800">
                  {c.name} <Badge>{c.type}</Badge>
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {r.rows.map((row, i) => (
              <tr key={i} className="border-b border-zinc-100 align-top dark:border-zinc-900">
                {row.map((v, j) => (
                  <td key={j} className="max-w-md py-1 pr-3 break-words whitespace-pre-wrap">
                    {v === null ? <span className="text-zinc-500">NULL</span> : typeof v === "string" ? v : JSON.stringify(v)}
                  </td>
                ))}
              </tr>
            ))}
          </tbody>
        </table>
      </ScrollRegion>
    </Card>
  );
}
