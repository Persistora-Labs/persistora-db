#!/bin/bash
# Runs once on first start of the PostgreSQL container (docker-entrypoint-initdb.d).
# Creates a dedicated NON-superuser application role: superusers bypass row-level
# security, so Cognivex must never connect as one.
set -euo pipefail
: "${COGNIVEX_DB_PASSWORD:?COGNIVEX_DB_PASSWORD must be set}"

psql -v ON_ERROR_STOP=1 -v pw="$COGNIVEX_DB_PASSWORD" \
     --username "$POSTGRES_USER" --dbname "$POSTGRES_DB" <<'SQL'
CREATE ROLE cognivex LOGIN PASSWORD :'pw' NOSUPERUSER NOCREATEDB NOCREATEROLE NOBYPASSRLS;
CREATE EXTENSION IF NOT EXISTS vector;
GRANT CONNECT, TEMPORARY ON DATABASE cognivex TO cognivex;
GRANT USAGE, CREATE ON SCHEMA public TO cognivex;
SQL
