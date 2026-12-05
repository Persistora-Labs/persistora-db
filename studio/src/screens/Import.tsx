import type { BatchCreateMemoriesResponse } from "@persistora-labs/sdk";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { type ChangeEvent, useMemo, useState } from "react";
import { Link } from "react-router";
import { Badge, Button, Card, Confirm, Empty, ErrorNotice, Field, Mono, PageHeader, ScrollRegion, Textarea } from "../components/ui";
import { shortId } from "../lib/format";
import { MAX_IMPORT_RECORDS, type ParsedLine, parseJsonl } from "../lib/jsonl";
import { useClient } from "../lib/session";

const EXAMPLE = [
  '{"memory_type":"semantic","content":"Acme is billed annually.","visibility":"tenant","fact":{"entity":"customer:acme","attribute":"billing_plan","value":"annual"},"idempotency_key":"acme-billing-1"}',
  '{"memory_type":"procedural","content":"Escalate payment disputes to finance within 24 hours.","visibility":"tenant"}',
  '{"memory_type":"episodic","content":"Agent: How can I help?\\nUser: I need an invoice copy.","segmentation":{"strategy":"turn","max_tokens":64}}',
].join("\n");

/**
 * JSONL batch import over `POST /v1/memories/batch`: one request, one transaction. In
 * atomic mode any invalid record rejects the whole batch (nothing is written); in partial
 * mode valid records are written and each failed record is reported. Records are
 * validated by the server; the browser only checks that each line is a JSON object.
 */
export function Import() {
  const { client, canWrite } = useClient();
  const qc = useQueryClient();
  const [text, setText] = useState("");
  const [atomic, setAtomic] = useState(true);
  const [confirming, setConfirming] = useState(false);
  const [sent, setSent] = useState<ParsedLine[]>([]);
  const parsed = useMemo(() => parseJsonl(text), [text]);

  const run = useMutation({
    mutationFn: (lines: ParsedLine[]) => client.memories.createBatch({ memories: lines.map((l) => l.record), atomic }),
    onSuccess: () => {
      void qc.invalidateQueries();
      setConfirming(false);
    },
  });

  async function onFile(e: ChangeEvent<HTMLInputElement>) {
    const f = e.target.files?.[0];
    if (!f) return;
    // Read locally; the file never leaves the browser except as the batch request.
    setText(await f.text());
    run.reset();
  }

  if (!canWrite) {
    return (
      <>
        <PageHeader title="Batch Import" />
        <Empty>This agent has the reader role: importing memories needs the writer or admin role.</Empty>
      </>
    );
  }

  const blocked = parsed.records.length === 0 || parsed.errors.length > 0;
  return (
    <>
      <PageHeader
        title="Batch Import"
        description={`Import up to ${MAX_IMPORT_RECORDS} memories from JSONL (one CreateMemoryRequest per line) in one request and one transaction. Memories are created as the signed-in agent.`}
      />
      <div className="grid grid-cols-1 gap-4 xl:grid-cols-[minmax(0,2fr)_minmax(0,3fr)]">
        <Card title="Records">
          <div className="space-y-3">
            <Field label="JSONL file">{(id) => <input id={id} type="file" accept=".jsonl,.ndjson,.json,.txt,application/x-ndjson" onChange={onFile} className="text-sm" />}</Field>
            <Field label="JSONL records" hint="Each line: memory_type, content, and any other create fields (fact, visibility, segmentation, idempotency_key…). Identity always comes from the key.">
              {(id) => (
                <Textarea
                  id={id}
                  rows={10}
                  value={text}
                  onChange={(e) => {
                    setText(e.target.value);
                    run.reset();
                  }}
                  className="font-mono text-xs"
                  spellCheck={false}
                />
              )}
            </Field>
            <Button onClick={() => setText(EXAMPLE)}>Insert example</Button>
            <fieldset className="space-y-1 rounded-md border border-zinc-200 p-2 text-sm dark:border-zinc-800">
              <legend className="px-1 text-xs font-medium">Mode</legend>
              <label className="flex items-start gap-2">
                <input type="radio" name="mode" checked={atomic} onChange={() => setAtomic(true)} />
                <span>
                  <strong>Atomic</strong>: all records or none. One invalid record rejects the batch and nothing is written.
                </span>
              </label>
              <label className="flex items-start gap-2">
                <input type="radio" name="mode" checked={!atomic} onChange={() => setAtomic(false)} />
                <span>
                  <strong>Partial</strong>: valid records are written; each invalid record is reported and skipped.
                </span>
              </label>
            </fieldset>
            <p className="text-sm" data-testid="import-summary">
              {parsed.records.length} record{parsed.records.length === 1 ? "" : "s"} parsed
              {parsed.errors.length > 0 ? ` · ${parsed.errors.length} line error${parsed.errors.length === 1 ? "" : "s"}` : ""}
            </p>
            {parsed.errors.length > 0 && (
              <ul className="space-y-1 text-sm text-red-800 dark:text-red-300" aria-label="Line errors" data-testid="line-errors">
                {parsed.errors.map((e) => (
                  <li key={`${e.line}:${e.message}`}>
                    Line {e.line}: {e.message}
                  </li>
                ))}
              </ul>
            )}
            <Button
              variant="primary"
              disabled={blocked || run.isPending}
              onClick={() => {
                run.reset();
                setConfirming(true);
              }}
            >
              Import {parsed.records.length} record{parsed.records.length === 1 ? "" : "s"}
            </Button>
          </div>
        </Card>
        <div className="space-y-4">
          <ErrorNotice error={run.error} />
          {!run.data && !run.error && <Empty>Results appear here, one row per record, with the server's error code for each record it refused.</Empty>}
          {run.data && <Results r={run.data} lines={sent} />}
        </div>
      </div>
      <Confirm
        open={confirming}
        onOpenChange={setConfirming}
        title={`Import ${parsed.records.length} records?`}
        body={
          <p>
            {atomic
              ? "Atomic: every record is written in one transaction, or none is if any record is invalid."
              : "Partial: valid records are written in one transaction; invalid ones are reported and skipped."}{" "}
            Each written memory gets a version and an audit event. Imports are not undone automatically.
          </p>
        }
        confirmLabel="Import"
        pending={run.isPending}
        error={run.error}
        onConfirm={() => {
          setSent(parsed.records);
          run.mutate(parsed.records);
        }}
      />
    </>
  );
}

function Results({ r, lines }: { r: BatchCreateMemoriesResponse; lines: ParsedLine[] }) {
  return (
    <>
      <Card title="Outcome">
        <div className="flex flex-wrap items-center gap-2 text-sm" data-testid="import-outcome">
          <Badge tone={r.committed ? "green" : "red"}>{r.committed ? "committed" : "rejected: nothing written"}</Badge>
          <Badge>{r.atomic ? "atomic" : "partial"}</Badge>
          <span>
            created {r.created} · replays {r.idempotent_replays} · deduplicated {r.deduplicated} · failed {r.failed}
          </span>
        </div>
        {r.error && (
          <p className="mt-2 text-sm">
            <Mono>{r.error.code}</Mono>: {r.error.message}
          </p>
        )}
      </Card>
      <Card title="Per record">
        <ScrollRegion label="Per-record results">
          <table className="w-full text-left text-sm" data-testid="import-results">
            <thead className="text-xs text-zinc-600 dark:text-zinc-400">
              <tr>
                <th className="py-1 pr-3">Line</th>
                <th className="py-1 pr-3">Status</th>
                <th className="py-1 pr-3">Memory</th>
                <th className="py-1">Error</th>
              </tr>
            </thead>
            <tbody>
              {r.results.map((it) => (
                <tr key={it.index} className="border-t border-zinc-200 align-top dark:border-zinc-800">
                  <td className="py-1 pr-3 tabular-nums">{lines[it.index]?.line ?? it.index + 1}</td>
                  <td className="py-1 pr-3">
                    {it.error ? <Badge tone="red">error</Badge> : it.status ? <Badge tone={it.status === "created" ? "green" : "neutral"}>{it.status}</Badge> : <Badge>not written</Badge>}
                  </td>
                  <td className="py-1 pr-3">
                    {it.id && r.committed ? (
                      <Link className="underline" to={`/memories/${it.id}`}>
                        {shortId(it.id)}
                      </Link>
                    ) : (
                      "—"
                    )}
                  </td>
                  <td className="py-1">
                    {it.error ? (
                      <>
                        <Mono>{it.error.code}</Mono> {it.error.message}
                      </>
                    ) : (
                      ""
                    )}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </ScrollRegion>
      </Card>
    </>
  );
}
