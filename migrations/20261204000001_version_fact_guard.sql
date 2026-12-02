-- v0.3.x: never lose structured-fact history during a mixed-version rollout.
--
-- Problem: v0.2 binaries snapshot a memory into `memory_versions` with an explicit
-- column list that predates the fact columns added in 20261203000001. While v0.2 and
-- v0.3 pods serve side by side (rolling update), an update by a v0.2 pod to a memory
-- that carries a fact records a version WITHOUT that fact: history silently says the
-- fact was absent at that version, and historical (`as_of`) reads lose it.
--
-- Fix (additive, safe for v0.2 binaries): a BEFORE INSERT trigger fills the fact
-- columns of a new version row from the `memories` row when the writer left all three
-- NULL. Every writer (v0.2 and v0.3) snapshots in the same transaction right after
-- changing the `memories` row, so the current row IS the state of the version being
-- recorded; v0.3 writers already copy the same values, so for them this is a no-op.
-- A memory without a fact keeps NULLs. The trigger runs as the invoking (runtime)
-- role under RLS with the tenant already set by `begin_scoped`, and filters the
-- tenant explicitly.
--
-- Backfill: version rows that are the CURRENT version of their memory (same version
-- number, not superseded) and are missing a fact the memory carries were necessarily
-- written by an older binary; they are repaired. Older, already-superseded rows written
-- by v0.2 cannot be reconstructed (the fact at that time is unknown) and are left as
-- they are; UPGRADES.md documents this.

CREATE OR REPLACE FUNCTION cognivex_version_fact_guard() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.fact_entity IS NULL AND NEW.fact_attribute IS NULL AND NEW.fact_value IS NULL THEN
        SELECT m.fact_entity, m.fact_attribute, m.fact_value
          INTO NEW.fact_entity, NEW.fact_attribute, NEW.fact_value
          FROM memories m
         WHERE m.id = NEW.memory_id
           AND m.tenant_id = NEW.tenant_id
           AND m.version = NEW.version;
    END IF;
    RETURN NEW;
END
$$;

CREATE TRIGGER memory_versions_fact_guard
    BEFORE INSERT ON memory_versions
    FOR EACH ROW EXECUTE FUNCTION cognivex_version_fact_guard();

-- Both tables FORCE row-level security and the migration role has no BYPASSRLS, so the
-- backfill runs tenant by tenant with the tenant set (transaction-local).
DO $$
DECLARE
    t record;
BEGIN
    FOR t IN SELECT id FROM tenants ORDER BY id LOOP
        PERFORM set_config('cognivex.tenant_id', t.id::text, true);
        UPDATE memory_versions v
           SET fact_entity = m.fact_entity,
               fact_attribute = m.fact_attribute,
               fact_value = m.fact_value
          FROM memories m
         WHERE m.id = v.memory_id
           AND m.tenant_id = t.id
           AND v.tenant_id = t.id
           AND m.version = v.version
           AND v.superseded_at IS NULL
           AND m.fact_entity IS NOT NULL
           AND v.fact_entity IS NULL;
    END LOOP;
    PERFORM set_config('cognivex.tenant_id', '', true);
END
$$;
