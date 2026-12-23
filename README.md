# Blood and Rattle, compared by building a database

An experiment in choosing between two new languages, [Blood](https://github.com/anomalyco/blood) and
[Rattle](https://github.com/anthropics/rattle), for a high-performance database. Rust is the baseline.

The first piece is a write-ahead log with crash recovery, written once in each language to
[one spec](wal/SPEC.md) and run against one test suite. A page cache and a B+tree may follow.

## Results so far

| | Rust | Blood 0.0.19 | Rattle `3237c149` |
|---|---|---|---|
| Install | already there | seconds | 2 h 45 min, from source |
| Shared tests | pass | pass | pass |
| Memory safety machine-proved | no | no | yes, with no manual proof |
| Simulated power cuts | not tested | 864 cuts, 0 failures | not tested |
| Median commit | 3.9-4.0 ms | 3.8-4.0 ms | 3.8-4.2 ms |
| Recovery scan, 64 KiB frames | 1.78 GiB/s | 1.59 GiB/s | 0.44 GiB/s |

- The speeds are from one run on one laptop. Commits mostly wait for the disk.
- The scans use different checksum code, so they don't rank the compilers. The Rattle source compiled with `rustc`
  scans at the same 0.44 GiB/s.
- Rattle's proof covers memory safety. **Nothing here proves that recovery is correct.**

[FINDINGS.md](FINDINGS.md) has the details and caveats. This is an experiment, so don't keep real data in it.

## Running it

You need x86-64 Linux, `gcc`, Python 3, `curl`, `git` and Rust. Rattle also needs `rustup`, `bwrap` and about 32 GiB of memory.

```sh
scripts/setup.sh blood        # into toolchains/, not your system
scripts/test.sh rust blood

scripts/setup.sh rattle
scripts/build-rattle.sh       # takes hours, and adds a Rust nightly to ~/.rustup
scripts/test.sh rattle        # the first run also checks Rattle's library
```

To compare speeds, on an idle machine on mains power:

```sh
wal/tests/bench.py rust=wal/rust/target/release/wal blood=wal/blood/target/wal_release rattle=wal/rattle/bazel-bin/wal_o3
```

## Layout

| Path | Contents |
|---|---|
| `wal/SPEC.md` | The file format, recovery rules and commands |
| `wal/rust`, `wal/blood`, `wal/rattle` | The three versions |
| `wal/rattle/control` | A deliberately unsafe copy, which the prover has to refuse |
| `wal/tests` | The shared tests and the benchmark |
| `scripts` | Setup, sandboxed Rattle builds, and tests |

## Disclosure

The code and notes were written with Claude, which is made by Anthropic. Anthropic also made Rattle.
