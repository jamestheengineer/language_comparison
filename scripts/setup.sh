#!/bin/bash
# Fetches the pinned toolchains into toolchains/. Usage: setup.sh [blood] [rattle]  (default: both)
# Rattle is only cloned here; scripts/build-rattle.sh then builds it, which takes hours.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
mkdir -p "$root/toolchains" "$root/logs"
cd "$root/toolchains"

blood() {
  curl -fsSL -o blood-install.sh https://raw.githubusercontent.com/anomalyco/blood/v0.0.19/tools/install/install.sh
  sh blood-install.sh --version 0.0.19 --root "$PWD/blood"
}

rattle() {
  local commit=3237c1496bb7566637d2bacf51c67d8c984d4e56
  if [ ! -d rattle-src ]; then
    git init -q rattle-src
    git -C rattle-src remote add origin https://github.com/anthropics/rattle
  fi
  git -C rattle-src fetch -q --depth 1 origin "$commit"
  git -C rattle-src checkout -q "$commit"
  mkdir -p bazelisk bazel-home
  curl -fsSL -o bazelisk/bazel https://github.com/bazelbuild/bazelisk/releases/download/v1.31.0/bazelisk-linux-amd64
  echo "37c6c243a5a0d2cb6a16a74012c108c47ae9eb5c0455251881e66e7f393a4ce1  bazelisk/bazel" | sha256sum -c --quiet
  chmod +x bazelisk/bazel
}

[ $# -gt 0 ] || set -- blood rattle
for it; do
  case $it in blood | rattle) "$it" ;; *) echo "unknown toolchain: $it" >&2; exit 2 ;; esac
done
