#!/bin/bash
# Runs Bazel in wal/rattle in a sandbox: only the project folder is writable, and
# Bazel's home and caches stay in toolchains/bazel-home. Usage: rattle-bazel.sh build //:wal
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
home=$root/toolchains/bazel-home
hide=(); for d in .ssh .gnupg .aws .config/gh .claude; do [ -d "$HOME/$d" ] && hide+=(--tmpfs "$HOME/$d"); done
exec nice -n 10 bwrap --die-with-parent --unshare-pid --ro-bind / / --dev /dev --proc /proc --tmpfs /tmp \
  "${hide[@]}" --bind "$root" "$root" --setenv HOME "$home" --setenv XDG_CACHE_HOME "$home/.cache" \
  --chdir "$root/wal/rattle" "$root/toolchains/bazelisk/bazel" --batch "$@"
