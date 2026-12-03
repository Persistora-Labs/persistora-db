#!/usr/bin/env bash
# Release pre-flight, run before anything is built or published (release.yml `meta`,
# publish-packages.yml `build`). Fails closed unless:
#   1. the commit is on `main` (identical to or an ancestor of it);
#   2. the CI workflow AND the Release dry run each have a successful run on exactly
#      this commit (the dry run on a merge commit needs
#      `gh workflow run release-dry-run.yml --ref main`, docs/RELEASE_CHECKLIST.md);
#   3. every named GitHub environment exists with a required-reviewers rule and a
#      deployment branch/tag policy (otherwise GitHub would create it on first use with
#      no protection at all).
# With --report it prints the same findings and always exits 0 (release dry run, which
# also proves the read-only token can query these APIs).
#
# Usage: release-preflight.sh [--report] SHA [ENVIRONMENT...]
# Needs: gh, GH_TOKEN with contents:read + actions:read, GITHUB_REPOSITORY.
set -euo pipefail

report=0
if [ "${1:-}" = "--report" ]; then report=1; shift; fi
sha=${1:?usage: release-preflight.sh [--report] SHA [ENVIRONMENT...]}
shift
repo=${GITHUB_REPOSITORY:?GITHUB_REPOSITORY is not set}
[[ "$sha" =~ ^[0-9a-f]{40}$ ]] || { echo "not a full commit SHA: $sha" >&2; exit 1; }

failures=0
ok() { echo "ok:   $*"; }
bad() { echo "FAIL: $*"; failures=$((failures + 1)); }

# 1. On main.
status=$(gh api "repos/$repo/compare/main...$sha" --jq .status) || status="error"
case "$status" in
  identical|behind) ok "$sha is on main ($status)" ;;
  *) bad "$sha is not on main (compare status: $status)" ;;
esac

# 2. CI and the release dry run passed on this exact commit.
runs=$(gh api "repos/$repo/actions/runs?head_sha=$sha&per_page=100" \
  --jq '.workflow_runs[] | "\(.path) \(.conclusion)"') || runs="error"
for wf in .github/workflows/ci.yml .github/workflows/release-dry-run.yml; do
  if grep -qx "$wf success" <<< "$runs"; then
    ok "$wf succeeded on $sha"
  else
    bad "no successful $wf run on $sha (runs: $(grep "^$wf " <<< "$runs" | cut -d' ' -f2 | tr '\n' ' '))"
  fi
done

# 3. Protected environments.
for env in "$@"; do
  if ! e=$(gh api "repos/$repo/environments/$env" 2>&1); then
    bad "environment '$env' is missing or unreadable ($(grep -o "HTTP [0-9]*" <<< "$e" || echo "$e" | tail -1)); create it with required reviewers (docs/RELEASE_CHECKLIST.md)"
    continue
  fi
  if jq -e '[.protection_rules[]?.type] | index("required_reviewers")' <<< "$e" > /dev/null; then
    ok "environment '$env' requires a reviewer"
  else
    bad "environment '$env' has no required reviewers"
  fi
  if jq -e '.deployment_branch_policy != null' <<< "$e" > /dev/null; then
    ok "environment '$env' restricts deployment branches/tags"
  else
    bad "environment '$env' allows deployments from every branch and tag"
  fi
done

if [ "$failures" -gt 0 ]; then
  if [ "$report" = 1 ]; then
    echo "report only: $failures pre-flight finding(s) would block a release from this commit"
    exit 0
  fi
  echo "release pre-flight failed ($failures)" >&2
  exit 1
fi
echo "release pre-flight passed"
