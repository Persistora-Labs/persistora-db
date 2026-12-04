#!/usr/bin/env bash
# Read-only check that the repository transfer to Persistora-Labs/persistora-db kept
# everything (docs/REBRANDING.md §4). It changes nothing on GitHub or in the clone, and
# never prints a token.
#
#   bash scripts/verify-transfer.sh            # after the transfer: must print "transfer verified"
#   bash scripts/verify-transfer.sh --before   # before it: records the baseline, expects the old name
#
# Needs: gh (signed in as a repository admin, for rulesets and environments) and git.
# Exits non-zero on any failed check.
set -euo pipefail

OLD=vsakati6691/COGNIVEX
# Canonical spelling, exactly as GitHub reports it (`full_name`). GitHub matches owner and
# repository names case-insensitively, so every comparison below goes through `lower`; the
# repository id is the identity check that cannot be spoofed by a look-alike name.
NEW=Persistora-Labs/persistora-db
REPO_ID=1480315911
lower() { printf '%s' "$1" | tr '[:upper:]' '[:lower:]'; }
# Baseline recorded on 2026-12-04 before the transfer (docs/REBRANDING.md §4.0).
MIN_BRANCHES=45
MIN_PRS=39
MIN_RUNS=360
REQUIRED_CHECKS=(
  "fmt / clippy / unit tests"
  "integration (PostgreSQL + pgvector)"
  "licenses / advisories / secrets"
  "container build / SBOM / scan"
  "benchmark smoke (release build)"
)

before=0
[[ "${1:-}" == "--before" ]] && before=1
target=$NEW
(( before )) && target=$OLD

failures=0
ok() { echo "ok:   $*"; }
bad() { echo "FAIL: $*"; failures=$((failures + 1)); }

# 1. Identity: the same repository (same numeric id), under the expected name.
if info=$(gh api "repos/$target" --jq '[.id, .full_name, .default_branch, .visibility] | @tsv' 2>/dev/null); then
  IFS=$'\t' read -r id name branch visibility <<< "$info"
  [[ "$id" == "$REPO_ID" ]] && ok "repository id $id unchanged" || bad "repository id is $id, expected $REPO_ID (a new repository, not a transfer?)"
  [[ "$(lower "$name")" == "$(lower "$target")" ]] && ok "canonical name $name" || bad "canonical name is $name, expected $target"
  [[ "$branch" == main ]] && ok "default branch main" || bad "default branch is $branch"
  ok "visibility $visibility"
else
  bad "repos/$target is not readable"
fi

# 2. Old URLs redirect to the same repository (API, git).
if (( ! before )); then
  old_id=$(gh api "repos/$OLD" --jq .id 2>/dev/null || true)
  [[ "$old_id" == "$REPO_ID" ]] && ok "API redirect $OLD -> $NEW" || bad "repos/$OLD does not redirect (got '${old_id:-nothing}')"
  if git ls-remote "https://github.com/$OLD.git" refs/heads/main > /dev/null 2>&1; then
    ok "git redirect https://github.com/$OLD.git"
  else
    bad "git ls-remote https://github.com/$OLD.git failed"
  fi
fi

# 3. Branches, pull requests and Actions history are all there.
n=$(gh api --paginate "repos/$target/branches?per_page=100" --jq '.[].name' | wc -l | tr -d ' ')
(( n >= MIN_BRANCHES )) && ok "$n branches (baseline $MIN_BRANCHES)" || bad "$n branches, baseline was $MIN_BRANCHES"
for b in main phase10/unmerged-local-commits chore/persistora-rebranding feat/writable-memory-branches feat/oidc-mcp-authentication; do
  gh api "repos/$target/branches/$b" --jq .name > /dev/null 2>&1 && ok "branch $b" || bad "branch $b missing"
done
n=$(gh pr list -R "$target" --state all --limit 1000 --json number --jq length)
(( n >= MIN_PRS )) && ok "$n pull requests (baseline $MIN_PRS)" || bad "$n pull requests, baseline was $MIN_PRS"
for pr in 37 38 39; do
  gh pr view "$pr" -R "$target" --json state --jq .state > /dev/null 2>&1 && ok "PR #$pr readable" || bad "PR #$pr not readable"
done
n=$(gh api "repos/$target/actions/runs?per_page=1" --jq .total_count)
(( n >= MIN_RUNS )) && ok "$n workflow runs kept (baseline $MIN_RUNS)" || bad "$n workflow runs, baseline was $MIN_RUNS"

# 4. Protection: the CI ruleset still requires the five jobs and has no bypass actors.
rs=$(gh api "repos/$target/rulesets" --jq '.[] | select(.enforcement == "active") | .id' 2>/dev/null || true)
checks=""
for id in $rs; do
  types=$(gh api "repos/$target/rulesets/$id" --jq '.rules[].type')
  if grep -qx required_status_checks <<< "$types"; then
    checks=$(gh api "repos/$target/rulesets/$id" --jq '.rules[] | select(.type == "required_status_checks") | .parameters.required_status_checks[].context')
    bypass=$(gh api "repos/$target/rulesets/$id" --jq '(.bypass_actors // []) | length')
    [[ "$bypass" == 0 ]] && ok "ruleset $id has no bypass actors" || bad "ruleset $id has $bypass bypass actor(s)"
    for t in deletion non_fast_forward; do
      grep -qx "$t" <<< "$types" && ok "ruleset $id blocks $t" || bad "ruleset $id does not block $t"
    done
  fi
done
for c in "${REQUIRED_CHECKS[@]}"; do
  grep -qxF "$c" <<< "$checks" && ok "required check: $c" || bad "required check missing: $c"
done
owners=$(gh api "repos/$target/contents/.github/CODEOWNERS?ref=main" --jq .content 2>/dev/null | base64 -d 2>/dev/null || true)
grep -q '@vsakati6691' <<< "$owners" && ok "CODEOWNERS names @vsakati6691" || bad "CODEOWNERS missing or changed"

# 5. Actions: default token is read-only and cannot approve pull requests.
wp=$(gh api "repos/$target/actions/permissions/workflow" --jq '"\(.default_workflow_permissions) \(.can_approve_pull_request_reviews)"' 2>/dev/null || echo "unreadable")
[[ "$wp" == "read false" ]] && ok "workflow token read-only, cannot approve PRs" || bad "workflow permissions are '$wp' (expected 'read false')"

# 6. Release environments (informational before the transfer; required for a release).
for env in release pypi npm github-pages; do
  if e=$(gh api "repos/$target/environments/$env" --jq '[.protection_rules[]?.type] | index("required_reviewers") != null' 2>/dev/null); then
    [[ "$e" == true ]] && ok "environment $env requires a reviewer" || bad "environment $env has no required reviewer"
  else
    echo "todo: environment $env does not exist yet (RELEASE_CHECKLIST.md §1)"
  fi
done

# 7. This clone points at the canonical URL.
url=$(git remote get-url origin 2>/dev/null || echo none)
if (( before )); then
  ok "origin is $url"
elif [[ "$(lower "$url")" == "$(lower "https://github.com/$NEW.git")" || "$(lower "$url")" == "$(lower "git@github.com:$NEW.git")" ]]; then
  ok "origin is $url"
else
  bad "origin is $url; run: git remote set-url origin https://github.com/$NEW.git"
fi

if (( failures > 0 )); then
  echo "transfer check failed ($failures)" >&2
  exit 1
fi
(( before )) && echo "baseline verified (not transferred yet)" || echo "transfer verified"
