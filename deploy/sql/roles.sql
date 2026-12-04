-- Persistora database roles (least privilege). Run ONCE as a superuser (or a role with
-- CREATEROLE) in the target database BEFORE the first migration:
--
--   psql -v ON_ERROR_STOP=1 -v owner_pw="$OWNER_PW" -v app_pw="$APP_PW" \
--        -d cognivex -f deploy/sql/roles.sql
--
-- cognivex_owner  Runs migrations (`persistora-server migrate`); owns every table.
--                 Never used by the running server.
-- cognivex        Runtime role used by `persistora-server serve`: DML only. It does not
--                 own tables, so it cannot ALTER them, disable row-level security or
--                 drop policies, and it cannot create objects.
--
-- Neither role is SUPERUSER or BYPASSRLS (the server refuses to start otherwise).
-- No maintenance role is needed: background jobs run inside tenant-scoped transactions.

CREATE ROLE cognivex_owner LOGIN PASSWORD :'owner_pw'
    NOSUPERUSER NOCREATEDB NOCREATEROLE NOBYPASSRLS;
CREATE ROLE cognivex LOGIN PASSWORD :'app_pw'
    NOSUPERUSER NOCREATEDB NOCREATEROLE NOBYPASSRLS;

CREATE EXTENSION IF NOT EXISTS vector;

GRANT CONNECT ON DATABASE cognivex TO cognivex_owner, cognivex;
GRANT USAGE, CREATE ON SCHEMA public TO cognivex_owner;
GRANT USAGE ON SCHEMA public TO cognivex;

-- Everything the owner creates (now and in future migrations) is usable by the runtime
-- role for DML only. Migration 20261202000002 narrows audit_events to INSERT/SELECT.
ALTER DEFAULT PRIVILEGES FOR ROLE cognivex_owner IN SCHEMA public
    GRANT SELECT, INSERT, UPDATE, DELETE ON TABLES TO cognivex;
ALTER DEFAULT PRIVILEGES FOR ROLE cognivex_owner IN SCHEMA public
    GRANT USAGE, SELECT ON SEQUENCES TO cognivex;
