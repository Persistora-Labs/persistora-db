# Change feed (`GET /v1/events`, `GET /v1/events/stream`)

Status: experimental (v0.4 development). A transactional, content-free feed of memory
changes for agents that need to react to what other agents do, without polling
memories and without a message broker (no Kafka, no Redis).

```bash
persistora events --after now --follow          # one JSON event per line
```

```python
for ev in db.events.stream(after="now"):      # Server-Sent Events, reconnects itself
    print(ev["event_type"], ev["memory_id"])
```

```ts
for await (const ev of client.events.stream({ after: "now" })) console.log(ev.event_type, ev.memory_id);
```

Design and alternatives: [ADR 0013](adr/0013-transactional-change-feed.md). Studio has an **Event Monitor** screen. `examples/use-cases/event_feed_two_agents.py`
shows two agents coordinating through the feed (and runs in CI).

## Events

| `event_type` | When | Fields besides `id`, `cursor`, `memory_id`, `occurred_at` |
|---|---|---|
| `memory.created` | a memory is created (also batch items) | `version`, `owner_id`, `visibility`, `actor_id` |
| `memory.updated` | any update, including supersession of the old memory | same |
| `memory.deleted` | soft delete | same |
| `memory.expired` | the reaper tombstoned an expired memory | same, no `actor_id` |
| `memory.purged` | admin purge (hard delete) | `version`, `owner_id`, `visibility` |
| `relation.created` | a relationship (including `supersedes`) | `related_id` (target; `memory_id` is the source), `relation_type`, `relation_id`, `actor_id` |

Events never contain content, facts, metadata, provenance, embeddings, change reasons
or relationship reasons. A consumer that needs the content reads the memory through the
normal API, which applies the normal authorization at that moment.

## Guarantees

| Property | How |
|---|---|
| **Atomic** | Database triggers on `memory_versions` and `memory_relations` inserts (and `memories` deletes, for purge) write the event in the same transaction as the change. A rolled-back change has no event; a committed one always has one. Binaries that predate the feed (mixed-version rollout) produce events too, because the trigger, not the application, writes them. |
| **Commit-order safe** | Sequence numbers are assigned at insert, not at commit, so they are *not* treated as commit order. Each event records its transaction id (`xid8`). A read returns only events of transactions older than its snapshot's `xmin` (all of them have finished) and orders by `(txid, seq)`. A transaction that commits late is therefore delivered after the cursor, never skipped. Tested with a held-open transaction and with concurrent writers. |
| **At least once, resumable** | Every event has a stable `id` and an opaque `cursor`. Pass the last processed `cursor` (or a page's `next_cursor`) as `after`, or let SSE clients resume with `Last-Event-ID`. Deduplicate on `id`. One cursor walk delivers each event once and in order (tested with 8 concurrent writers). |
| **Authorized per event** | Evaluated when delivered, with the REST read rules: admins see the tenant's events; an owner always sees its memory's events; any other agent sees a memory event only if the memory was tenant-visible when the change was recorded **and** is tenant-visible now (`Principal::can_read_version`); a relationship event needs both endpoints readable now. Making a memory private therefore hides its whole event history from peers; a purged memory's events are visible only to its owner and admins. Filters (`memory_id`, `types`) never widen access. |
| **Tenant isolation** | Row-level security plus an explicit `tenant_id` filter, as everywhere. |
| **Progress past unreadable events** | The cursor advances over events the caller may not read, so polling never rescans them. On SSE, `id`-only messages (no `event`, no `data`) carry that progress. |
| **Retention** | The reaper deletes events older than `PERSISTORA_EVENT_RETENTION_HOURS` (default 168 = 7 days; 0 keeps them forever), a prefix of each tenant's feed at a time, and records the highest deleted position. A cursor below it gets **410 `cursor_expired`**: the consumer missed events and must resynchronise (e.g. `after=now` plus a listing). |

## `GET /v1/events`

Query: `after` (cursor or `now`; omitted = the oldest retained event), `limit` (1–500,
default 100), `memory_id`, `types` (comma-separated). Response: `events`, `next_cursor`
(always present), `has_more`.

## `GET /v1/events/stream` (Server-Sent Events)

Same query parameters; `Last-Event-ID` overrides `after`. Each message has `id: <cursor>`,
`event: <event_type>` and `data: <MemoryEvent JSON>`; keep-alive comments every 15 s.

| Behaviour | Detail |
|---|---|
| Errors before the stream starts | Bad parameters → 400, expired cursor → 410, too many streams → 503 `too_many_streams` (HTTP errors, not in-stream) |
| Backpressure | The server reads the next page only after the client consumed the previous one (at most one page buffered per stream) |
| Stream life | Ends after `PERSISTORA_EVENTS_MAX_STREAM_SECS` (default 300) and on server shutdown; the last message carries the newest cursor. The SDKs reconnect automatically |
| Revocation | The key is re-checked every 10 s: a revoked key or disabled agent ends the stream with `event: error`, `data: {"code":"unauthorized"}`. Visibility changes apply to the next event delivered |
| Idle polling | Every `PERSISTORA_EVENTS_POLL_MS` (default 1000) per open stream: one indexed query |
| Limits | `PERSISTORA_EVENTS_MAX_STREAMS` open streams per replica (default 100; per replica, not global) |
| Proxies | Responses carry `X-Accel-Buffering: no`; the Studio nginx config disables buffering for this path |

An in-stream `event: error` with `code` `unavailable` or `query_timeout` is transient (the
SDKs reconnect); `cursor_expired` and `unauthorized` are not.

## Limits and caveats

- **Latency.** Delivery waits for the oldest running transaction in the database
  cluster to finish (the snapshot `xmin`). Short transactions make this invisible; a
  long-running transaction anywhere (a manual `psql` session left open in a
  transaction, a long migration) delays every feed until it ends. Correctness is not
  affected. Monitor long transactions (`pg_stat_activity.xact_start`).
- **Cursors contain transaction ids.** They reveal the database's aggregate transaction
  rate over time (not any tenant's data). Treat cursors as opaque.
- **Logical restore.** Positions are PostgreSQL transaction ids. Physical backups,
  PITR, replicas (CloudNativePG) and `pg_upgrade` preserve them. A database restored
  with `pg_dump`/`pg_restore` continues with the *target* cluster's transaction ids, so
  restored positions are meaningless there. Before serving traffic, run
  `deploy/sql/reset-event-feed.sql` as the superuser that ran the restore.

  The script empties the feed and records a horizon at the reset for every tenant. A
  cursor kept from before the restore then gets 410 `cursor_expired`, as long as its
  transaction id is below that point. That includes a restore into another database
  of the same cluster.

  A cursor above the point is refused as foreign while the target's counter is below
  it. Such a cursor comes from a source cluster that had used more transaction ids than
  the target. Once the target passes that id, the cursor is accepted and delivers later
  events without the signal.

  **Resynchronise every consumer after a logical restore** (`after=now` plus a
  listing). Do not rely on the 410 alone. Emptying the feed without the horizon (the
  earlier instruction) has that gap for every cursor once the target's counter passes
  it. The release drill reproduces the gap, then checks the script, the 410 and
  delivery after resynchronisation by listing and by SSE (BACKUP_RESTORE.md).
- **No history before the feature.** The migration does not backfill events for
  existing memories.
- **Per-replica stream limits** (like rate limits, AGENTS.md invariant 16). Opening a
  stream counts as one request against the agent's rate limit; its polls do not.
- **`memory_id` filter** scans the tenant's feed from the cursor (there is no index on
  the relationship target); very large feeds may hit the agent's statement timeout —
  page with a cursor.
- **Audit.** `GET /v1/events` writes `events.list` and opening a stream writes
  `events.stream` (when read auditing is on), with the number of events delivered; the
  stream's later polls are not audited individually.
- **Polling, not LISTEN/NOTIFY.** Each open stream polls once per interval while idle.
  Scale streams with replicas or the interval; consider `GET /v1/events` polling from
  batch consumers.
- Not a replacement for the audit log: audit records who did what, including reads and
  denials, and is append-only and never pruned by this retention.
