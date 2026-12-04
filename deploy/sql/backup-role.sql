-- Read-only backup role for logical backups (pg_dump). Run ONCE as a superuser:
--
--   psql -v ON_ERROR_STOP=1 -v backup_pw="$BACKUP_PW" -d cognivex -f deploy/sql/backup-role.sql
--
-- Why a separate role: every Persistora table with tenant data uses FORCE ROW LEVEL
-- SECURITY, which applies to the table owner too, and neither cognivex_owner nor the
-- runtime role has BYPASSRLS. pg_dump turns row security off and therefore REFUSES to
-- dump those tables as either role ("query would be affected by row-level security
-- policy"); with --enable-row-security it would silently dump zero rows. A backup must
-- read every tenant, so it needs BYPASSRLS, and it needs nothing else:
--
-- cognivex_backup  LOGIN, BYPASSRLS, member of pg_read_all_data (SELECT on everything).
--                  Cannot write, cannot create objects, cannot change roles. Never give
--                  its credentials to the application. Restores run as a superuser (or
--                  the managed service's admin role) because COPY into FORCE-RLS tables
--                  is refused for roles subject to RLS.
--
-- Verified by scripts/release-drills.sh (CI job "release readiness drills").

-- pg_read_all_data needs PostgreSQL 14+ (Persistora requires 15+).
CREATE ROLE cognivex_backup LOGIN PASSWORD :'backup_pw'
    NOSUPERUSER NOCREATEDB NOCREATEROLE BYPASSRLS;
GRANT pg_read_all_data TO cognivex_backup;
GRANT CONNECT ON DATABASE cognivex TO cognivex_backup;
