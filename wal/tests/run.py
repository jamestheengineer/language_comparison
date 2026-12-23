#!/usr/bin/env python3
"""Tests a `wal` program against SPEC.md. Usage: run.py PROGRAM [KILLS]"""
import os, random, re, resource, signal, struct, subprocess, sys, tempfile, time

HERE = os.path.dirname(os.path.abspath(__file__))
BIN = os.path.abspath(sys.argv[1])
KILLS = int(sys.argv[2]) if len(sys.argv) > 2 else 60
TABLE = []
for i in range(256):
    for _ in range(8):
        i = (i >> 1) ^ 0x82F63B78 if i & 1 else i >> 1
    TABLE.append(i)


def crc(data):
    c = 0xFFFFFFFF
    for b in data:
        c = (c >> 8) ^ TABLE[(c ^ b) & 255]
    return c ^ 0xFFFFFFFF


assert crc(b"123456789") == 0xE3069283
HEADER = b"LCWAL001" + struct.pack("<I", 1)
HEADER += struct.pack("<I", crc(HEADER))


def payload(seq, size):
    return bytes((seq * 31 + j * 7) & 255 for j in range(size))


def frame(seq, data):
    head = struct.pack("<IQ", len(data), seq)
    return head + struct.pack("<I", crc(head + data)) + data


def log(count, size):
    return HEADER + b"".join(frame(s, payload(s, size)) for s in range(1, count + 1))


def run(*args, wrap=(), **kw):
    return subprocess.run([*wrap, BIN, *map(str, args)], capture_output=True, text=True, timeout=120, **kw)


def put(data):
    with open("log", "wb") as f:
        f.write(data)


def get():
    with open("log", "rb") as f:
        return f.read()


def check(data, status, frames, end, why):
    put(data)
    r = run("check", "log")
    want = f"status={status} frames={frames} end={end}"
    assert r.stdout.strip() == want, f"{why}: wanted {want!r}, got {r.stdout!r} {r.stderr!r}"
    assert r.returncode == (3 if status == "corrupt" else 0), f"{why}: exit {r.returncode}"
    assert get() == data, f"{why}: check changed the file"


def test_bytes_match():
    for size in (1, 7, 8, 100, 4096, 70000):
        if os.path.exists("log"):
            os.remove("log")
        r = run("write", "log", 5, size)
        assert (r.returncode, r.stdout) == (0, "".join(f"ack {s}\n" for s in range(1, 6))), r
        assert get() == log(5, size), f"wrong bytes at size {size}"
        r = run("write", "log", 2, size)
        assert r.stdout == "ack 6\nack 7\n" and get() == log(7, size), "reopening"


def test_every_truncation():
    full, step = log(4, 20), 36
    for n in range(len(full) + 1):
        frames = max(0, n - 16) // step
        end = 16 + frames * step if n >= 16 else 0
        check(full[:n], "clean" if n == end and n else "torn", frames, end, f"cut to {n}")
        r = run("write", "log", 1, 20)
        assert r.returncode == 0 and get() == log(frames + 1, 20), f"recovery after a cut to {n}"


def test_every_byte_damaged():
    full, step = log(4, 20), 36
    for at in range(len(full)):
        bad = bytearray(full)
        bad[at] ^= 1 << (at % 8)
        bad = bytes(bad)
        if at < 16:
            check(bad, "corrupt", 0, 0, f"header byte {at}")
        else:
            i = (at - 16) // step
            check(bad, "corrupt" if i < 3 else "torn", i, 16 + i * step, f"byte {at}")
        if at < 16 + 3 * step:
            r = run("write", "log", 1, 20)
            assert r.returncode == 3 and get() == bad and not r.stdout, f"opened a corrupt log, byte {at}"


def test_odd_tails():
    base = log(2, 20)
    end = len(base)
    for name, tail in {
        "zeros": bytes(5000),
        "ones": b"\xff" * 5000,
        "repeated frame": frame(2, payload(2, 20)),
        "zero length": frame(3, b""),
        "huge length": struct.pack("<IQI", 0xFFFFFFFF, 3, 0) + bytes(50),
        "largest seq": struct.pack("<IQI", 20, 2**64 - 1, 0) + bytes(20),
        "noise": random.Random(1).randbytes(5000),
    }.items():
        check(base + tail, "torn", 2, end, name)
        assert run("write", "log", 1, 20).returncode == 0 and get() == log(3, 20), name
    check(base + frame(9, b"later"), "corrupt", 2, end, "gap")
    check(base + frame(2**64 - 1, b"later"), "corrupt", 2, end, "gap to the largest seq")
    check(bytes(16), "torn", 0, 0, "zeroed header")
    check(bytes(17), "corrupt", 0, 0, "zeroed header with data")
    check(b"", "torn", 0, 0, "empty")


def test_failed_sync_is_not_acknowledged():
    tool = os.path.join(HERE, "failsync")
    for start in (None, log(3, 20)):
        if start is None:
            os.remove("log")
        else:
            put(start)
        r = run("write", "log", 5, 20, wrap=[tool])
        assert r.returncode == 1 and "ack" not in r.stdout, r


def test_failed_write_is_not_acknowledged():
    def limit():
        signal.signal(signal.SIGXFSZ, signal.SIG_IGN)
        resource.setrlimit(resource.RLIMIT_FSIZE, (10000, 10000))

    os.remove("log")
    r = run("write", "log", 100, 1000, preexec_fn=limit)
    acked = r.stdout.count("ack")
    assert r.returncode == 1 and acked == 9, r
    r = run("check", "log")
    assert r.stdout.startswith("status=torn frames=9 "), r


def test_usage():
    for args in ((), ("write", "log"), ("write", "log", "x", "5"), ("write", "log", 1, 0), ("bogus", "log")):
        assert run(*args).returncode == 2, args
    assert run("check", "missing").returncode == 1


def test_kill():
    """kill -9 at random moments. This tests a process crash, not a power cut: the page cache survives."""
    rng, seq = random.Random(7), 0
    os.remove("log")
    for _ in range(KILLS):
        p = subprocess.Popen([BIN, "write", "log", "1000000", "3000"], stdout=subprocess.PIPE, text=True)
        time.sleep(rng.uniform(0.002, 0.08))
        p.kill()
        acks = [int(a) for a in re.findall(r"ack (\d+)\n", p.communicate()[0])]
        r = run("check", "log")
        assert r.returncode == 0, r
        frames = int(re.search(r"frames=(\d+)", r.stdout)[1])
        last = acks[-1] if acks else seq
        assert acks == list(range(seq + 1, seq + 1 + len(acks))) or acks[0] == seq + 1, "acks out of order"
        assert last <= frames <= last + 1, f"acknowledged {last}, recovered {frames}"
        seq = frames
    data, at = get(), 16
    for s in range(1, seq + 1):
        assert data[at + 16 : at + 3016] == payload(s, 3000), f"frame {s} has the wrong contents"
        at += 3016
    print(f"     {KILLS} kills, {seq} commits")


failed = 0
with tempfile.TemporaryDirectory(dir=os.environ.get("WAL_DIR", os.path.join(HERE, "..", ".."))) as d:
    os.chdir(d)
    for name, test in [(n, t) for n, t in globals().items() if n.startswith("test_")]:
        try:
            test()
            print("ok  ", name)
        except Exception as e:
            failed += 1
            print("FAIL", name, "-", str(e)[:400])
    os.chdir("/")
sys.exit(bool(failed))
