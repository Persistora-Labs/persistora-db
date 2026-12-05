-- Change-feed reset after a LOGICAL restore (pg_dump / pg_restore) into a new database.
-- Run ONCE, as the superuser (or the managed service's admin role) that ran pg_restore,
-- on the restored database, BEFORE the API serves traffic:
--
--   psql -v ON_ERROR_STOP=1 -d cognivex -f deploy/sql/reset-event-feed.sql
--
-- Why: feed positions (cursors) are PostgreSQL transaction ids of the cluster that wrote
-- the events. A logical restore keeps the event rows but not the transaction-id counter,
-- so restored positions and new ones would interleave. Physical backups, PITR, replicas
-- and pg_upgrade keep transaction ids: do NOT run this after those.
--
-- What it does, in one transaction:
--   1. empties the feed (memory_events) and the retention horizons;
--   2. records, for every tenant, a horizon at this transaction. A consumer cursor below
--      it (any cursor issued by a database whose transaction counter was behind this
--      point, which includes the source cluster when the restore target is a database
--      in the SAME cluster) is answered with 410 `cursor_expired`, so the consumer
--      resynchronises (`after=now` plus a listing) instead of silently missing the
--      events between its cursor and the backup.
--
-- Limitation (docs/EVENTS.md, "Logical restore"): a cursor ABOVE this point (issued by
-- a source cluster whose counter was ahead of the target's) is refused as foreign only
-- while the target's counter is below it. Once the target has used that many
-- transactions, such a stale cursor is accepted and delivers the target's later events
-- without the resynchronisation signal. Resynchronise every consumer after a logical
-- restore; do not rely on the 410 alone.
--
-- Superuser because both tables use FORCE ROW LEVEL SECURITY: the insert covers every
-- tenant at once. Exercised by scripts/release-drills.sh (drill 5).

BEGIN;
TRUNCATE memory_events, memory_event_horizons;
INSERT INTO memory_event_horizons (tenant_id, txid, seq, pruned_at)
SELECT id, pg_current_xact_id(), 9223372036854775807, now() FROM tenants;
COMMIT;
