// CONTROL: u32_at reads with no bounds check. The prover must refuse this file.
// Write-ahead log in Rattle's Rust dialect. See ../../SPEC.md.
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::time::Instant;

const MAGIC: [u8; 8] = *b"LCWAL001";
const HEADER: usize = 16;
const FRAME: usize = 16;
const MAX_LEN: usize = 16 << 20;

fn table() -> [u32; 256] {
    let mut t = [0u32; 256];
    for i in 0..256usize {
        let mut c = i as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { (c >> 1) ^ 0x82F6_3B78 } else { c >> 1 };
        }
        t[i] = c;
    }
    t
}

struct Crc {
    table: [u32; 256],
}

impl Crc {
    fn update(&self, mut c: u32, data: &[u8]) -> u32 {
        for &b in data {
            c = (c >> 8) ^ self.table[((c ^ b as u32) & 255) as usize];
        }
        c
    }

    fn of(&self, first: &[u8], second: &[u8]) -> u32 {
        !self.update(self.update(!0, first), second)
    }
}

fn header(crc: &Crc) -> Vec<u8> {
    let mut h = Vec::new();
    h.extend_from_slice(&MAGIC);
    h.extend_from_slice(&1u32.to_le_bytes());
    let sum = crc.of(&h, &[]);
    h.extend_from_slice(&sum.to_le_bytes());
    h
}

fn u32_at(data: &[u8], at: usize) -> u32 {
    unsafe { u32::from_le_bytes([*data.get_unchecked(at), *data.get_unchecked(at + 1), *data.get_unchecked(at + 2), *data.get_unchecked(at + 3)]) }
}

fn u64_at(data: &[u8], at: usize) -> u64 {
    u32_at(data, at) as u64 | (u32_at(data, at + 4) as u64) << 32
}

/// The number and end of the frame at `at`, if it is whole and valid and its number is in `low..=high`.
fn frame_at(crc: &Crc, data: &[u8], at: usize, low: u64, high: u64) -> Option<(u64, usize)> {
    if at > data.len() || data.len() - at < FRAME {
        return None;
    }
    let len = u32_at(data, at) as usize;
    let seq = u64_at(data, at + 4);
    if len == 0 || len > MAX_LEN || seq < low || seq > high || data.len() - at - FRAME < len {
        return None;
    }
    let end = at + FRAME + len;
    if crc.of(&data[at..at + 12], &data[at + FRAME..end]) != u32_at(data, at + 12) {
        return None;
    }
    Some((seq, end))
}

#[derive(Clone, Copy, PartialEq)]
enum Status {
    Clean,
    Torn,
    Corrupt,
}

struct Scan {
    status: Status,
    frames: u64,
    end: usize,
}

fn scan(crc: &Crc, data: &[u8]) -> Scan {
    if !data.starts_with(&header(crc)) {
        let status = if data.len() <= HEADER { Status::Torn } else { Status::Corrupt };
        return Scan { status, frames: 0, end: 0 };
    }
    let mut frames = 0;
    let mut end = HEADER;
    while let Some((seq, next)) = frame_at(crc, data, end, frames + 1, frames + 1) {
        frames = seq;
        end = next;
    }
    if end == data.len() {
        return Scan { status: Status::Clean, frames, end };
    }
    let mut at = end;
    while at < data.len() {
        if frame_at(crc, data, at, frames + 2, u64::MAX).is_some() {
            return Scan { status: Status::Corrupt, frames, end };
        }
        at += 1;
    }
    Scan { status: Status::Torn, frames, end }
}

struct Wal {
    file: File,
    seq: u64,
    frame: Vec<u8>,
}

fn directory(path: &str) -> &str {
    match path.rfind('/') {
        Some(0) => "/",
        Some(i) => &path[..i],
        None => ".",
    }
}

impl Wal {
    /// Recovers the log, or returns `None` if it is corrupt.
    fn open(crc: &Crc, path: &str) -> io::Result<Option<Wal>> {
        let mut file = OpenOptions::new().read(true).write(true).create(true).open(path)?;
        let mut data = Vec::new();
        file.read_to_end(&mut data)?;
        let mut found = scan(crc, &data);
        if found.status == Status::Corrupt {
            return Ok(None);
        }
        if found.end == 0 {
            file.set_len(0)?;
            file.seek(SeekFrom::Start(0))?;
            file.write_all(&header(crc))?;
            file.sync_all()?;
            File::open(directory(path))?.sync_all()?;
            found.end = HEADER;
        } else if found.status == Status::Torn {
            file.set_len(found.end as u64)?;
            file.sync_all()?;
        }
        file.seek(SeekFrom::Start(found.end as u64))?;
        Ok(Some(Wal { file, seq: found.frames, frame: Vec::new() }))
    }

    /// Appends one frame and returns once it is durable. After an error the log must not be used again.
    fn append(&mut self, crc: &Crc, payload: &[u8]) -> io::Result<u64> {
        assert!(payload.len() >= 1 && payload.len() <= MAX_LEN);
        let seq = self.seq + 1;
        self.frame.clear();
        self.frame.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        self.frame.extend_from_slice(&seq.to_le_bytes());
        let sum = crc.of(&self.frame, payload);
        self.frame.extend_from_slice(&sum.to_le_bytes());
        self.frame.extend_from_slice(payload);
        self.file.write_all(&self.frame)?;
        self.file.sync_data()?;
        self.seq = seq;
        Ok(seq)
    }
}

fn fill(payload: &mut Vec<u8>, seq: u64, size: usize) {
    payload.clear();
    for j in 0..size {
        payload.push(seq.wrapping_mul(31).wrapping_add((j as u64).wrapping_mul(7)) as u8);
    }
}

fn check(crc: &Crc, path: &str) -> io::Result<i32> {
    let found = scan(crc, &std::fs::read(path)?);
    let (name, code) = match found.status {
        Status::Clean => ("clean", 0),
        Status::Torn => ("torn", 0),
        Status::Corrupt => ("corrupt", 3),
    };
    println!("status={name} frames={} end={}", found.frames, found.end);
    Ok(code)
}

fn write(crc: &Crc, path: &str, count: u64, size: usize, bench: bool) -> io::Result<i32> {
    let Some(mut wal) = Wal::open(crc, path)? else {
        eprintln!("corrupt log");
        return Ok(3);
    };
    let mut payload = Vec::new();
    let mut times = Vec::new();
    for _ in 0..count {
        fill(&mut payload, wal.seq + 1, size);
        let start = Instant::now();
        let seq = wal.append(crc, &payload)?;
        if bench {
            times.push(start.elapsed().as_nanos());
        } else {
            println!("ack {seq}");
        }
    }
    for t in times {
        println!("{t}");
    }
    Ok(0)
}

fn run(args: &[String]) -> io::Result<i32> {
    let crc = Crc { table: table() };
    if args.len() == 3 && args[1] == "check" {
        return check(&crc, &args[2]);
    }
    if args.len() != 5 || (args[1] != "write" && args[1] != "bench") {
        return Ok(2);
    }
    let (Ok(count), Ok(size)) = (args[3].parse::<u64>(), args[4].parse::<usize>()) else {
        return Ok(2);
    };
    if size == 0 || size > MAX_LEN {
        return Ok(2);
    }
    write(&crc, &args[2], count, size, args[1] == "bench")
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let code = match run(&args) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("error: {e}");
            1
        }
    };
    std::process::exit(code);
}
