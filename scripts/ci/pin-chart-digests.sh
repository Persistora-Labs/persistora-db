#!/usr/bin/env bash
# Pins the released image digests in the chart's default values: `image.digest` (server,
# the only two-space-indented `digest: ""`) and `studio.image.digest` (the only
# four-space-indented one). Fails unless exactly those two lines change.
#
# Usage: scripts/ci/pin-chart-digests.sh VALUES_FILE SERVER_DIGEST STUDIO_DIGEST
set -euo pipefail
values=$1 server=$2 studio=$3
for d in "$server" "$studio"; do
  [[ "$d" =~ ^sha256:[0-9a-f]{64}$ ]] || { echo "not an image digest: $d" >&2; exit 1; }
done
[ "$(grep -c '^  digest: ""$' "$values")" = 1 ] || { echo "expected one unpinned image.digest" >&2; exit 1; }
[ "$(grep -c '^    digest: ""$' "$values")" = 1 ] || { echo "expected one unpinned studio.image.digest" >&2; exit 1; }
before=$(mktemp)
cp "$values" "$before"
sed -i "s|^  digest: \"\"$|  digest: \"$server\"|; s|^    digest: \"\"$|    digest: \"$studio\"|" "$values"
[ "$(diff "$before" "$values" | grep -c '^>')" = 2 ] || { echo "digest pin changed more than two lines" >&2; exit 1; }
grep -qx "  digest: \"$server\"" "$values"
grep -qx "    digest: \"$studio\"" "$values"
echo "pinned server $server and studio $studio in $values"
