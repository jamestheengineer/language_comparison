#!/bin/bash
# Builds the log and runs the shared tests. Usage: test.sh [rust] [blood] [rattle]  (default: all three)
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
gcc -O2 -o wal/tests/failsync wal/tests/failsync.c

rust() {
  cargo build --release --quiet --manifest-path wal/rust/Cargo.toml
  python3 wal/tests/run.py wal/rust/target/release/wal
}

blood() {
  export BLOOD_TOOLCHAIN_AUTO=0 PATH=$root/toolchains/blood/bin:$PATH
  (cd wal/blood && mkdir -p target && command blood build wal.main --release -o target/wal_release && command blood test --show-output)
  python3 wal/tests/run.py wal/blood/target/wal_release
}

rattle() {
  scripts/rattle-bazel.sh build //:wal_o3
  python3 wal/tests/run.py wal/rattle/bazel-bin/wal_o3
  # The control reads without bounds checks, so the prover has to refuse it, and for that reason.
  mkdir -p logs
  if scripts/rattle-bazel.sh build //control:bad > logs/control.log 2>&1; then
    echo "FAIL the prover accepted the unsafe control"; return 1
  fi
  grep -q '`u32_at` has goals' logs/control.log || { cat logs/control.log; return 1; }
  echo "ok   the prover refused the unsafe control"
}

[ $# -gt 0 ] || set -- rust blood rattle
for it; do
  case $it in rust | blood | rattle) echo "== $it"; "$it" ;; *) echo "unknown language: $it" >&2; exit 2 ;; esac
done
