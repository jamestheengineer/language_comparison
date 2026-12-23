#!/bin/bash
# Bootstraps Rattle in a sandbox.
# Only toolchains/rattle-src, ~/.cargo and ~/.rustup are writable; ~/.ssh and ~/.gnupg are hidden.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
src=$root/toolchains/rattle-src
echo "starting $(date -Is)"
hide=(); for d in .ssh .gnupg .aws .config/gh .claude; do [ -d "$HOME/$d" ] && hide+=(--tmpfs "$HOME/$d"); done
exec nice -n 10 bwrap --die-with-parent --unshare-pid --ro-bind / / --dev /dev --proc /proc --tmpfs /tmp \
  "${hide[@]}" --bind "$src" "$src" --bind "$HOME/.cargo" "$HOME/.cargo" --bind "$HOME/.rustup" "$HOME/.rustup" \
  --chdir "$src/rattle" bash -euc '
    (cd ../antt && rustup target add x86_64-unknown-linux-musl)
    time ./bootstrap.sh
    date -Is'
