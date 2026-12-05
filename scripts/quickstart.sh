#!/usr/bin/env bash
# Quickstart (docs/QUICKSTART.md): generate secrets, start PostgreSQL + Persistora + Studio with
# Docker Compose, wait until ready, and seed a demo tenant.
#
#   bash scripts/quickstart.sh            # first run creates .env with random secrets
#   bash scripts/quickstart.sh --no-seed  # start only
#
# Requirements: Docker with Compose v2, python3. Everything binds to 127.0.0.1.
# Secrets are generated locally into .env (mode 600, git-ignored); nothing is sent anywhere.
set -euo pipefail
cd "$(dirname "$0")/.."

seed=1
[[ "${1:-}" == "--no-seed" ]] && seed=0
start=$(date +%s)
say() { printf '\n==> %s\n' "$*"; }

command -v docker >/dev/null || { echo "Docker is required" >&2; exit 1; }
docker compose version >/dev/null || { echo "Docker Compose v2 is required" >&2; exit 1; }
command -v python3 >/dev/null || { echo "python3 is required" >&2; exit 1; }

if [[ ! -f .env ]]; then
  say "Generating .env with random secrets"
  umask 077
  python3 - <<'PY'
import re, secrets
text = open(".env.example", encoding="utf-8").read()
for key in ("POSTGRES_PASSWORD", "PERSISTORA_DB_PASSWORD", "PERSISTORA_OWNER_DB_PASSWORD", "PERSISTORA_ADMIN_TOKEN"):
    text = re.sub(rf"^{key}=.*$", f"{key}={secrets.token_urlsafe(32)}", text, flags=re.M)
with open(".env", "w", encoding="utf-8") as f:
    f.write(text)
PY
else
  say "Using the existing .env"
  if grep -q 'change-me' .env; then echo ".env still contains change-me values; replace them first" >&2; exit 1; fi
fi

# Read only what we need from .env, without executing it.
# A .env from before the rebrand uses COGNIVEX_* names; they still work (docs/REBRANDING.md).
env_value() {
  local v
  v=$(sed -n "s/^$1=//p" .env | tail -1)
  [[ -n "$v" || "$1" != PERSISTORA_* ]] || v=$(sed -n "s/^COGNIVEX_${1#PERSISTORA_}=//p" .env | tail -1)
  printf '%s
' "$v"
}
# Before the rebrand the Compose project was `cognivex`, so its data lives in the volume
# `cognivex_pgdata`. The project is now `persistora` (volume `persistora_pgdata`). Starting
# it without a decision would leave the old data behind and start on an empty database,
# so stop and ask, unless the project name was chosen explicitly (docs/REBRANDING.md §3.1).
project=${COMPOSE_PROJECT_NAME:-$(sed -n 's/^COMPOSE_PROJECT_NAME=//p' .env | tail -1)}
if [[ -z "$project" ]] && docker volume inspect cognivex_pgdata >/dev/null 2>&1 \
   && ! docker volume inspect persistora_pgdata >/dev/null 2>&1; then
  cat >&2 <<'EOF'
Found data from a Cognivex DB install (Docker volume `cognivex_pgdata`) and no Persistora
volume. The Compose project is now named `persistora`, so starting it would use a new,
empty database. Nothing has been started or changed. Choose one, then run this again:

  Keep using the existing data (recommended):
    docker compose -p cognivex down --remove-orphans   # stops the old containers; keeps the volume
    echo 'COMPOSE_PROJECT_NAME=cognivex' >> .env

  Start a new, empty Persistora database and leave the old volume alone:
    docker compose -p cognivex down --remove-orphans   # frees the ports; keeps the volume
    echo 'COMPOSE_PROJECT_NAME=persistora' >> .env

Details: docs/REBRANDING.md §3.1
EOF
  exit 1
fi

api_port=$(env_value PERSISTORA_PORT); api_port=${api_port:-8080}
studio_port=$(env_value PERSISTORA_STUDIO_PORT); studio_port=${studio_port:-3000}

# Build identity: the images' revision label and the server's startup log name this
# commit ("-dirty" when tracked files differ from it) instead of "unknown".
if [[ -z "${PERSISTORA_GIT_COMMIT:-}" ]] && git rev-parse --git-dir >/dev/null 2>&1; then
  PERSISTORA_GIT_COMMIT=$(git describe --always --dirty --abbrev=40 --match 'no-tags^')
  export PERSISTORA_GIT_COMMIT
fi
say "Building and starting PostgreSQL, Persistora and Studio from ${PERSISTORA_GIT_COMMIT:-an unknown commit} (first build takes a few minutes)"
docker compose up -d --build

say "Waiting for the API to be ready"
for _ in $(seq 1 120); do
  if curl -fsS "http://127.0.0.1:${api_port}/ready" >/dev/null 2>&1; then break; fi
  sleep 1
done
curl -fsS "http://127.0.0.1:${api_port}/ready" >/dev/null || { docker compose logs --tail 80; echo "API not ready" >&2; exit 1; }
for _ in $(seq 1 30); do
  if curl -fsS "http://127.0.0.1:${studio_port}/healthz" >/dev/null 2>&1; then break; fi
  sleep 1
done
curl -fsS "http://127.0.0.1:${studio_port}/ready" >/dev/null || { docker compose logs --tail 80 studio; echo "Studio not ready" >&2; exit 1; }

if (( seed )); then
  say "Seeding a demo tenant"
  PERSISTORA_URL="http://127.0.0.1:${api_port}" PERSISTORA_ADMIN_TOKEN="$(env_value PERSISTORA_ADMIN_TOKEN)" python3 scripts/seed-demo.py
fi

say "Ready in $(( $(date +%s) - start ))s"
cat <<EOF
  API     http://127.0.0.1:${api_port}   (docs/api/README.md)
  Studio  http://127.0.0.1:${studio_port}   sign in with one of the agent keys above
  Stop    docker compose down        (add -v to delete the data volume)
EOF
