#!/usr/bin/env bash
# Every shipped artifact carries the same release version:
#   Cargo workspace = Helm chart version = chart appVersion
#   = TypeScript SDK and Studio package.json (same SemVer string, when present)
#   = Python SDK (PEP 440 spelling: 0.3.0-alpha.1 -> 0.3.0a1, -beta.N -> bN, -rc.N -> rcN).
# Prints the version on success; exits non-zero naming the first mismatch.
set -euo pipefail
cd "$(dirname "$0")/.."

crate=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
chart=$(sed -n 's/^version: *//p' charts/persistora-db/Chart.yaml)
app=$(sed -n 's/^appVersion: *"\{0,1\}\([^"]*\)"\{0,1\}/\1/p' charts/persistora-db/Chart.yaml)
py=$(sed -n 's/^version = "\(.*\)"/\1/p' sdk/python/pyproject.toml | head -1)
py_init=$(sed -n 's/^__version__ = "\(.*\)"/\1/p' sdk/python/persistora/__init__.py)

fail() { echo "version mismatch: $*" >&2; exit 1; }
[ -n "$crate" ] || fail "no version in Cargo.toml"
echo "$crate" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+(-(alpha|beta|rc)\.[0-9]+)?$' \
  || fail "Cargo version $crate is not X.Y.Z or X.Y.Z-{alpha,beta,rc}.N"
[ "$chart" = "$crate" ] || fail "Chart.yaml version $chart != Cargo $crate"
[ "$app" = "$crate" ] || fail "Chart.yaml appVersion $app != Cargo $crate"

pep440=$(echo "$crate" | sed -E 's/-alpha\./a/; s/-beta\./b/; s/-rc\./rc/')
[ "$py" = "$pep440" ] || fail "sdk/python/pyproject.toml $py != $pep440"
[ "$py_init" = "$pep440" ] || fail "sdk/python/persistora/__init__.py $py_init != $pep440"

for pkg in sdk/typescript/package.json studio/package.json; do
  if [ -f "$pkg" ]; then
    v=$(python3 -c 'import json,sys;print(json.load(open(sys.argv[1]))["version"])' "$pkg")
    [ "$v" = "$crate" ] || fail "$pkg $v != $crate"
  fi
done
echo "$crate"
