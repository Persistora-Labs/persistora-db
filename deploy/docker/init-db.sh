#!/bin/bash
# Runs once on first start of the PostgreSQL container (docker-entrypoint-initdb.d).
# Creates the least-privilege roles from deploy/sql/roles.sql: `cognivex_owner` runs
# migrations, `cognivex` serves traffic (DML only). Neither is a superuser: superusers
# bypass row-level security, so Cognivex must never connect as one.
set -euo pipefail
: "${COGNIVEX_OWNER_DB_PASSWORD:?COGNIVEX_OWNER_DB_PASSWORD must be set}"
: "${COGNIVEX_DB_PASSWORD:?COGNIVEX_DB_PASSWORD must be set}"

psql -v ON_ERROR_STOP=1 \
     -v owner_pw="$COGNIVEX_OWNER_DB_PASSWORD" -v app_pw="$COGNIVEX_DB_PASSWORD" \
     --username "$POSTGRES_USER" --dbname "$POSTGRES_DB" \
     -f /cognivex/roles.sql
