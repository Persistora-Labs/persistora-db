#!/usr/bin/env bash
# Release-scope evidence: shows what a release candidate ships compared with the reviewed
# baseline, and fails if it adds API paths or database migrations the baseline does not
# have (e.g. v0.4 experimental features in v0.3.0-alpha.1). Read-only; run it on the
# exact candidate before tagging and attach its output to the release PR.
#
#   bash scripts/ci/release-scope.sh BASE CANDIDATE
#   bash scripts/ci/release-scope.sh 79906f08a4717d48dc562e9c119846f0203e3a0e <R>
#
# BASE is the reviewed feature baseline; CANDIDATE is the commit to tag. Both must be
# full SHAs or refs that exist locally (git fetch first).
set -euo pipefail

base=${1:?usage: release-scope.sh BASE CANDIDATE}
cand=${2:?usage: release-scope.sh BASE CANDIDATE}
git rev-parse --verify --quiet "$base^{commit}" > /dev/null || { echo "unknown commit: $base" >&2; exit 1; }
git rev-parse --verify --quiet "$cand^{commit}" > /dev/null || { echo "unknown commit: $cand" >&2; exit 1; }

failures=0
paths() { git show "$1:docs/api/openapi.json" | grep -o -E '"/(v1|health|ready)[^"]*": *\{' | sed 's/: *{//' | sort -u; }
migrations() { git ls-tree --name-only "$1" migrations/ | sed 's#^migrations/##' | sort; }

echo "base      $(git rev-parse "$base")"
echo "candidate $(git rev-parse "$cand")"
if git merge-base --is-ancestor "$base" "$cand"; then
  echo "ancestry  base is an ancestor of the candidate"
else
  echo "ancestry  base is NOT an ancestor of the candidate"
  failures=$((failures + 1))
fi

added=$(comm -13 <(paths "$base") <(paths "$cand"))
removed=$(comm -23 <(paths "$base") <(paths "$cand"))
if [[ -n "$added" ]]; then echo "FAIL: API paths added:"; sed 's/^/  /' <<< "$added"; failures=$((failures + 1)); else echo "ok:   no API paths added"; fi
if [[ -n "$removed" ]]; then echo "FAIL: API paths removed:"; sed 's/^/  /' <<< "$removed"; failures=$((failures + 1)); else echo "ok:   no API paths removed"; fi

added=$(comm -13 <(migrations "$base") <(migrations "$cand"))
if [[ -n "$added" ]]; then echo "FAIL: migrations added:"; sed 's/^/  /' <<< "$added"; failures=$((failures + 1)); else echo "ok:   no migrations added"; fi
changed=$(git diff --name-only "$base" "$cand" -- migrations/ | grep -v -x -F -f <(sed 's#^#migrations/#' <<< "$added") || true)
if [[ -n "$changed" ]]; then echo "FAIL: applied migrations edited (invariant 14):"; sed 's/^/  /' <<< "$changed"; failures=$((failures + 1)); else echo "ok:   no applied migration edited"; fi

echo
echo "files changed (rename-aware), for review:"
git diff -M --stat=120 "$base" "$cand" | tail -1
git diff -M --name-status "$base" "$cand" | cut -f1 | cut -c1 | sort | uniq -c | sed 's/^/  /'

if (( failures > 0 )); then
  echo "release scope check failed ($failures)" >&2
  exit 1
fi
echo "release scope check passed"
