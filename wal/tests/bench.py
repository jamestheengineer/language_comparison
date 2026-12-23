#!/usr/bin/env python3
"""Compares `wal` programs. Usage: bench.py [--quick] NAME=PROGRAM..  Run it on an idle machine on mains power."""
import os, statistics, subprocess, sys, tempfile, time

quick = "--quick" in sys.argv
programs = dict(a.split("=", 1) for a in sys.argv[1:] if "=" in a)
programs = {n: os.path.abspath(p) for n, p in programs.items()}
ROUNDS, COMMITS, MIB = (1, 50, 8) if quick else (int(os.environ.get("ROUNDS", 7)), int(os.environ.get("COMMITS", 200)), 256)
here = os.path.dirname(os.path.abspath(__file__))


def run(*args):
    return subprocess.run(["taskset", "-c", "0", *map(str, args)], capture_output=True, text=True, check=True).stdout


with tempfile.TemporaryDirectory(dir=os.environ.get("WAL_DIR", os.path.join(here, "..", ".."))) as d:
    log = os.path.join(d, "log")
    for size in (128, 4096, 65536):
        times = {n: [] for n in programs}
        for r in range(ROUNDS):
            for name in sorted(programs, key=lambda n: hash((n, r))):  # Alternate the order.
                if os.path.exists(log):
                    os.remove(log)
                times[name] += map(int, run(programs[name], "bench", log, COMMITS, size).split())
        for name, t in times.items():
            q = statistics.quantiles(t, n=1000)
            print(f"commit {size:>6} B  {name:<8} p50 {q[499]/1e3:9.1f} us  p99 {q[989]/1e3:9.1f} us")
    for size in (128, 65536):
        # Build the log on tmpfs, where syncs are free, so this times checksums and parsing.
        with tempfile.TemporaryDirectory(dir="/dev/shm") as shm:
            log2 = os.path.join(shm, "log")
            run(next(iter(programs.values())), "bench", log2, (MIB << 20) // (size + 16), size)
            for name, program in programs.items():
                best = []
                for _ in range(ROUNDS):
                    start = time.perf_counter()
                    run(program, "check", log2)
                    best.append(time.perf_counter() - start)
                print(f"scan   {size:>6} B  {name:<8} {os.path.getsize(log2)/min(best)/2**30:6.2f} GiB/s")
