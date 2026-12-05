import type { CompileContextRequest, ContextExcerpt, ContextFormat, ContextSelection, Granularity, KeywordRanking, MemoryType, TokenEstimator } from "@persistora-labs/sdk";
import { useMutation } from "@tanstack/react-query";
import { type FormEvent, useState } from "react";
import { Link } from "react-router";
import { Badge, Button, Card, Empty, ErrorNotice, Field, Input, Mono, PageHeader, Select, Textarea } from "../components/ui";
import { fmtFact, fmtTime, fromLocalInput, shortId } from "../lib/format";
import { useClient } from "../lib/session";

export function ContextPlayground() {
  const { client } = useClient();
  const [maxTokens, setMaxTokens] = useState(400);
  const [granularity, setGranularity] = useState<Granularity>("memory");
  const compile = useMutation({ mutationFn: (req: CompileContextRequest) => client.context.compile(req) });

  function submit(e: FormEvent<HTMLFormElement>) {
    e.preventDefault();
    const f = new FormData(e.currentTarget);
    const type = String(f.get("memory_type") ?? "");
    const query = String(f.get("query") ?? "").trim();
    const entity = String(f.get("entity") ?? "").trim();
    compile.mutate({
      query: query || undefined,
      entity: entity || undefined,
      max_tokens: maxTokens,
      memory_types: type ? [type as MemoryType] : undefined,
      valid_at: fromLocalInput(String(f.get("valid_at") ?? "")),
      include_provenance: f.get("include_provenance") === "on",
      format: String(f.get("format") ?? "text") as ContextFormat,
      token_estimator: String(f.get("token_estimator") ?? "approx_chars_div_4") as TokenEstimator,
      selection: String(f.get("selection") ?? "rank") as ContextSelection,
      granularity,
      // Segment context ranks keywords with cover density only (the server refuses bm25).
      keyword_ranking: granularity === "segment" ? undefined : (String(f.get("keyword_ranking") ?? "cover_density") as KeywordRanking),
    });
  }
  const r = compile.data;
  const pct = r ? Math.min(100, Math.round((r.estimated_tokens / r.max_tokens) * 100)) : 0;

  return (
    <>
      <PageHeader
        title="Context Playground"
        description="Compile the memories this agent may read and that are valid at a given time into a prompt-ready block within a token budget. Content is never truncated: an item is a whole memory, or with segments a whole excerpt of retrieved segments. Token counts are approximate."
      />
      <div className="grid grid-cols-1 gap-4 xl:grid-cols-[minmax(0,2fr)_minmax(0,3fr)]">
        <Card title="Request">
          <form onSubmit={submit} className="space-y-3">
            <Field label="Query">{(id) => <Textarea id={id} name="query" rows={2} placeholder="How should we bill Acme?" />}</Field>
            <div className="grid grid-cols-2 gap-3">
              <Field label="Fact entity (optional)">{(id) => <Input id={id} name="entity" placeholder="customer:acme" />}</Field>
              <Field label="Memory type">
                {(id) => (
                  <Select id={id} name="memory_type" defaultValue="">
                    <option value="">All</option>
                    <option>episodic</option>
                    <option>semantic</option>
                    <option>procedural</option>
                    <option>working</option>
                  </Select>
                )}
              </Field>
              <Field label="Valid at (default: now)">{(id) => <Input id={id} name="valid_at" type="datetime-local" step={1} />}</Field>
              <label className="flex items-end gap-2 pb-1.5 text-sm">
                <input type="checkbox" name="include_provenance" /> Include provenance
              </label>
              <Field label="Format">
                {(id) => (
                  <Select id={id} name="format" defaultValue="text">
                    <option value="text">text</option>
                    <option value="json">json</option>
                    <option value="messages">messages (budget ≥ 128)</option>
                    <option value="compact">compact</option>
                  </Select>
                )}
              </Field>
              <Field label="Token estimator">
                {(id) => (
                  <Select id={id} name="token_estimator" defaultValue="approx_chars_div_4">
                    <option value="approx_chars_div_4">characters ÷ 4</option>
                    <option value="approx_utf8_bytes_div_3">UTF-8 bytes ÷ 3 (conservative)</option>
                  </Select>
                )}
              </Field>
              <Field label="Selection">
                {(id) => (
                  <Select id={id} name="selection" defaultValue="rank">
                    <option value="rank">rank order (default)</option>
                    <option value="utility">utility per token (heuristic)</option>
                  </Select>
                )}
              </Field>
              <Field label="Units">
                {(id) => (
                  <Select id={id} name="granularity" value={granularity} onChange={(e) => setGranularity(e.target.value as Granularity)}>
                    <option value="memory">whole memories</option>
                    <option value="segment">segment excerpts (needs a query)</option>
                  </Select>
                )}
              </Field>
              <Field label="Keyword ranking" hint={granularity === "segment" ? "Segments use cover density." : undefined}>
                {(id) => (
                  <Select id={id} name="keyword_ranking" defaultValue="cover_density" disabled={granularity === "segment"}>
                    <option value="cover_density">cover density (default)</option>
                    <option value="bm25">BM25</option>
                  </Select>
                )}
              </Field>
            </div>
            <Field label={`Token budget: ${maxTokens}`} hint="Approximate and model-independent; memory content is untrusted data in every format.">
              {(id) => <input id={id} type="range" min={50} max={4000} step={50} value={maxTokens} onChange={(e) => setMaxTokens(Number(e.target.value))} className="w-full" />}
            </Field>
            <Button type="submit" variant="primary" disabled={compile.isPending}>
              {compile.isPending ? "Compiling…" : "Compile context"}
            </Button>
          </form>
        </Card>
        <div className="space-y-4">
          <ErrorNotice error={compile.error} />
          {!r && !compile.error && <Empty>Compile to see which memories fit, which were left out and why.</Empty>}
          {r && (
            <>
              <Card title="Budget">
                <div className="flex items-center gap-3 text-sm" data-testid="token-usage">
                  <div className="h-3 flex-1 rounded bg-zinc-200 dark:bg-zinc-800" role="meter" aria-valuemin={0} aria-valuemax={r.max_tokens} aria-valuenow={r.estimated_tokens} aria-label="Approximate tokens used">
                    <div className="h-3 rounded bg-indigo-500" style={{ width: `${pct}%` }} />
                  </div>
                  <span className="tabular-nums">
                    ≈{r.estimated_tokens} / {r.max_tokens} tokens
                  </span>
                </div>
                <p className="mt-2 text-xs text-zinc-600 dark:text-zinc-400">
                  {r.items.length} included · {r.omitted.length} omitted · {r.candidates_considered} candidates · valid at {fmtTime(r.valid_at)} · {r.took_ms} ms ·{" "}
                  estimator <Mono>{r.token_estimator}</Mono>
                  {r.tokens_are_approximate ? " (approximate)" : ""}
                </p>
              </Card>
              {r.conflicts.length > 0 && (
                <Card title="Unresolved conflicts in this context">
                  <ul className="space-y-1 text-sm">
                    {r.conflicts.map((c) => (
                      <li key={`${c.entity}:${c.attribute}`}>
                        <Badge tone="red">conflict</Badge> <Mono>{c.entity}</Mono> · <Mono>{c.attribute}</Mono>: {c.memory_ids.map(shortId).join(", ")} —{" "}
                        <Link className="underline" to="/conflicts">
                          resolve
                        </Link>
                      </li>
                    ))}
                  </ul>
                </Card>
              )}
              <Card title="Compiled context">
                <pre tabIndex={0} aria-label="Compiled context" className="max-h-80 overflow-auto rounded bg-zinc-100 p-3 text-xs whitespace-pre-wrap dark:bg-zinc-950" data-testid="compiled-context">
                  {r.messages ? JSON.stringify(r.messages, null, 2) : r.context || "(empty)"}
                </pre>
              </Card>
              <Card title="Included, in rank order">
                <ol className="space-y-2 text-sm">
                  {r.items.map((it) => (
                    <li key={it.memory_id} className="rounded border border-zinc-200 p-2 dark:border-zinc-800">
                      <div className="flex flex-wrap items-center gap-2">
                        <strong>#{it.rank}</strong>
                        <Badge tone="indigo">{it.memory_type}</Badge>
                        <span className="text-xs">≈{it.estimated_tokens} tokens · relevance {it.relevance.toFixed(3)}</span>
                        <Link className="text-xs underline" to={`/memories/${it.memory_id}`}>
                          {shortId(it.memory_id)}
                        </Link>
                      </div>
                      {it.fact && <p className="mt-1 text-xs">Fact: {fmtFact(it.fact)}</p>}
                      {it.excerpt && <ExcerptNote e={it.excerpt} />}
                      <p className="mt-1 text-xs text-zinc-600 dark:text-zinc-400">{it.explanation}</p>
                    </li>
                  ))}
                </ol>
              </Card>
              {r.omitted.length > 0 && (
                <Card title="Omitted">
                  <ul className="space-y-1 text-sm" data-testid="omitted">
                    {r.omitted.map((o) => (
                      <li key={o.memory_id}>
                        #{o.rank} <Link className="underline" to={`/memories/${o.memory_id}`}>{shortId(o.memory_id)}</Link> ·{" "}
                        <Badge tone={o.reason === "duplicate" ? "neutral" : "amber"}>{o.reason === "duplicate" ? `duplicate of ${shortId(o.duplicate_of)}` : "over token budget"}</Badge> · ≈
                        {o.estimated_tokens} tokens
                        {o.excerpt && <ExcerptNote e={o.excerpt} />}
                      </li>
                    ))}
                  </ul>
                </Card>
              )}
            </>
          )}
        </div>
      </div>
    </>
  );
}

function ExcerptNote({ e }: { e: ContextExcerpt }) {
  return (
    <p className="mt-1 text-xs" data-testid="context-excerpt">
      <Badge tone="sky">excerpt</Badge> chars {e.start_char}–{e.end_char} of the memory · {e.segment_ids.length} segment{e.segment_ids.length === 1 ? "" : "s"} merged
    </p>
  );
}
