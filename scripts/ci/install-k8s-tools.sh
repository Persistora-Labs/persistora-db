#!/usr/bin/env bash
# Installs pinned, checksum-verified Kubernetes tooling for CI (linux/amd64):
# helm, kind, kubeconform, helm-unittest. Bump versions AND checksums together.
set -euo pipefail
HELM_VERSION=v3.22.1
HELM_SHA256=896cf63684a42a723d61c980369d6e588330927deb13676ca0d85006dd6da0ea
KIND_VERSION=v0.33.0
KIND_SHA256=aee6151561422756b764a4ae28e7f44cda5af5a9eead3cc9985112b1de8d8e0d
KUBECONFORM_VERSION=v0.8.0
KUBECONFORM_SHA256=9bc2bffbf71f261128533edaf912153948b7ff238f9a531ae6d34466ec287883
UNITTEST_VERSION=1.3.0
UNITTEST_SHA256=086174ce86e866266a70d1144764a8eac7dc04b9825141df09df0900773b040a

BIN="${BIN:-$HOME/.local/bin}"
mkdir -p "$BIN"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
fetch() { # fetch URL FILE SHA256
  curl -fsSL --retry 3 -o "$TMP/$2" "$1"
  echo "$3  $TMP/$2" | sha256sum -c -
}

fetch "https://get.helm.sh/helm-$HELM_VERSION-linux-amd64.tar.gz" helm.tgz "$HELM_SHA256"
tar -xzf "$TMP/helm.tgz" -C "$TMP" linux-amd64/helm
install -m 0755 "$TMP/linux-amd64/helm" "$BIN/helm"

fetch "https://github.com/kubernetes-sigs/kind/releases/download/$KIND_VERSION/kind-linux-amd64" kind "$KIND_SHA256"
install -m 0755 "$TMP/kind" "$BIN/kind"

fetch "https://github.com/yannh/kubeconform/releases/download/$KUBECONFORM_VERSION/kubeconform-linux-amd64.tar.gz" kc.tgz "$KUBECONFORM_SHA256"
tar -xzf "$TMP/kc.tgz" -C "$TMP" kubeconform
install -m 0755 "$TMP/kubeconform" "$BIN/kubeconform"

fetch "https://github.com/helm-unittest/helm-unittest/releases/download/v$UNITTEST_VERSION/helm-unittest-linux-amd64-$UNITTEST_VERSION.tgz" ut.tgz "$UNITTEST_SHA256"
mkdir -p "$TMP/ut"
tar -xzf "$TMP/ut.tgz" -C "$TMP/ut"
plugin_dir="$(dirname "$(find "$TMP/ut" -name plugin.yaml | head -1)")"
dest="$("$BIN/helm" env HELM_PLUGINS)/helm-unittest"
rm -rf "$dest"; mkdir -p "$dest"
cp -R "$plugin_dir"/. "$dest"/

echo "$BIN" >> "${GITHUB_PATH:-/dev/null}"
"$BIN/helm" version --short
"$BIN/kind" version
"$BIN/kubeconform" -v
"$BIN/helm" unittest --help >/dev/null && echo "helm-unittest $UNITTEST_VERSION"
