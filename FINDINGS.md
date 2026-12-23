# Findings log

Pinned: Blood 0.0.19, Rattle 3237c149, rustc 1.99.0. The shared design is in `wal/SPEC.md`.

## 2026-12-23: write-ahead log
| | Rust | Blood | Rattle |
|---|---|---|---|
| Installed | already | seconds, prebuilt | 2 h 45 min, built from source |
| Shared suite (`wal/tests/run.py`) | pass | pass | pass (unproved, proved and O3 builds) |
| Memory safety proved | no (compiler checks) | no | yes, with no manual proof |
| Simulated power cuts | not tested | 864 cuts, 0 failures | not tested |

- The suite found a hole in our own spec: a frame that skips a number exactly where the log breaks was called torn,
  so recovery would have cut it off silently. It is now corrupt.
- Blood: the program type-checked and passed the suite on the first try. `std.sim` made the power-cut test about
  110 lines with no change to the log. With syncs dropped, the same test reports 195 failures, so it can fail.
- Rattle: ordinary Rust-style source compiled unchanged on the first try. Build with `scripts/rattle-bazel.sh build //:wal_unproved`
  (no safety guarantee) or `//:wal` (proved). Bazel and its caches stay in `toolchains/`.
- The kill test covers process crashes only. The page cache survives those.
- Rattle's memory-safety proof needed no annotations and takes seconds once the library is checked (about 4 minutes,
  once). As a control, `//control:bad` drops the bounds checks in `u32_at`, and the prover refuses it. The proof does
  not say that recovery is correct.

### First speed numbers (one run, CPU 0, mains power, btrfs, 7 rounds of 200 commits)
| | Rust | Blood | Rattle (proved, O3) |
|---|---|---|---|
| Commit, median, 128 B to 64 KiB | 3.90-3.98 ms | 3.77-4.04 ms | 3.79-4.22 ms |
| Scan, 128 B frames | 1.92 GiB/s | 1.41 GiB/s | 0.51 GiB/s |
| Scan, 64 KiB frames | 1.78 GiB/s | 1.59 GiB/s | 0.44 GiB/s |

Same Rattle source, 64 KiB frames, compiled by each compiler:
```
rattle               0.44 GiB/s
same source, rustc   0.44 GiB/s
```

## Watch for in benchmarks
- Rust uses the CPU's CRC instruction, Blood's library uses tables, and the Rattle port reads one byte at a time.
  Scan speed therefore compares libraries as much as compilers.
- This laptop has mixed cores and btrfs. Measure when it is idle and on mains power.
