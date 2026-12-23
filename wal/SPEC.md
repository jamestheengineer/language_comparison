# Write-ahead log: shared spec

All integers are little-endian. Checksums are CRC-32C (Castagnoli).

## File
- Header, 16 bytes: `"LCWAL001"`, `u32` version = 1, `u32` CRC of the first 12 bytes.
- Then frames: `u32` len, `u64` seq, `u32` CRC of (len, seq, payload), then `len` payload bytes.
- `seq` starts at 1 and rises by 1. `len` is 1 to 16 MiB.

A frame is one commit. The writer syncs each frame before it writes the next, so a later valid frame proves
that every earlier one had been synced.

## Recovery
Read frames until the end of the file or the first bad frame, at offset E, where sequence number S was expected.
- **clean**: the last frame ends exactly at the end of the file.
- **corrupt**: a valid frame with seq > S starts at E or at any byte offset after it. Acknowledged data is damaged.
  Refuse to open and change nothing.
- **torn**: anything else. Truncate to E and sync before appending.

Damage to the *final* frame can't be told apart from a torn write, so it is reported as torn. A payload that
embeds a valid later frame can make a torn tail look corrupt. That errs on the side of refusing.

A file of 16 bytes or fewer without a valid header is an unfinished creation (torn, E = 0), so it is initialized
again. A longer file with a bad header is corrupt.

## Durability
- Creating: write the header, `fsync` the file, `fsync` its directory.
- Appending: write the frame, `fdatasync`, and only then acknowledge.
- If a write or sync fails, stop at once with exit code 1. Never retry a failed sync, and never acknowledge.

## Commands
- `wal write FILE COUNT SIZE`: recover, append COUNT frames, print `ack SEQ` after each sync (unbuffered).
- `wal check FILE`: read only. Print `status=clean|torn|corrupt frames=N end=E`.
- `wal bench FILE COUNT SIZE`: like `write`, but print each commit's latency in ns, one per line, at the end.

Byte j of the payload of frame S is `(S * 31 + j * 7) mod 256`.
Exit codes: 0 success (clean or torn), 1 I/O error, 2 usage, 3 corrupt.
