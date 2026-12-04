#!/bin/bash
# Runs once on first start of the PostgreSQL container (docker-entrypoint-initdb.d).
# Creates the least-privilege roles from deploy/sql/roles.sql: `cognivex_owner` runs
# migrations, `cognivex` serves traffic (DML only). Neither is a superuser: superusers
# bypass row-level security, so Persistora must never connect as one.
set -euo pipefail
: "${PERSISTORA_OWNER_DB_PASSWORD:?PERSISTORA_OWNER_DB_PASSWORD must be set}"
: "${PERSISTORA_DB_PASSWORD:?PERSISTORA_DB_PASSWORD must be set}"

psql -v ON_ERROR_STOP=1 \
     -v owner_pw="$PERSISTORA_OWNER_DB_PASSWORD" -v app_pw="$PERSISTORA_DB_PASSWORD" \
     --username "$POSTGRES_USER" --dbname "$POSTGRES_DB" \
     -f /persistora/roles.sql
