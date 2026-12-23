//! Write-ahead log, Rust baseline. See ../../SPEC.md.
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::FileExt;
use std::path::Path;
use std::time::Instant;

const MAGIC: &[u8; 8] = b"LCWAL001";
const HEADER: usize = 16;
const FRAME: usize = 16;
const MAX_LEN: usize = 16 << 20;

const fn table() -> [u32; 256] {
    let mut t = [0; 256];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 { (c >> 1) ^ 0x82F6_3B78 } else { c >> 1 };
            k += 1;
        }
        t[i] = c;
        i += 1;
    }
    t
}
static TABLE: [u32; 256] = table();

fn crc_soft(mut c: u32, data: &[u8]) -> u32 {
    for &b in data {
        c = (c >> 8) ^ TABLE[((c ^ b as u32) & 255) as usize];
    }
    c
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "sse4.2")]
fn crc_hard(c: u32, data: &[u8]) -> u32 {
    use std::arch::x86_64::{_mm_crc32_u8, _mm_crc32_u64};
    let (words, rest) = data.as_chunks::<8>();
    let c = words.iter().fold(c as u64, |c, w| _mm_crc32_u64(c, u64::from_le_bytes(*w))) as u32;
    rest.iter().fold(c, |c, &b| _mm_crc32_u8(c, b))
}

fn crc_update(c: u32, data: &[u8]) -> u32 {
    #[cfg(target_arch = "x86_64")]
    if is_x86_feature_detected!("sse4.2") {
        // SAFETY: the CPU supports SSE4.2.
        return unsafe { crc_hard(c, data) };
    }
    crc_soft(c, data)
}

fn crc32c(parts: &[&[u8]]) -> u32 {
    !parts.iter().fold(!0, |c, p| crc_update(c, p))
}

fn header() -> [u8; HEADER] {
    let mut h = [0; HEADER];
    h[..8].copy_from_slice(MAGIC);
    h[8..12].copy_from_slice(&1u32.to_le_bytes());
    let crc = crc32c(&[&h[..12]]);
    h[12..].copy_from_slice(&crc.to_le_bytes());
    h
}

/// The sequence number and end of the frame at `at`, if its length fits and `wanted` accepts its number.
fn frame_at(data: &[u8], at: usize, wanted: impl Fn(u64) -> bool) -> Option<(u64, usize)> {
    let head = data.get(at..at + FRAME)?;
    let len = u32::from_le_bytes(head[..4].try_into().unwrap()) as usize;
    let seq = u64::from_le_bytes(head[4..12].try_into().unwrap());
    if len == 0 || len > MAX_LEN || !wanted(seq) {
        return None;
    }
    let end = at + FRAME + len;
    let payload = data.get(at + FRAME..end)?;
    let crc = u32::from_le_bytes(head[12..].try_into().unwrap());
    (crc32c(&[&head[..12], payload]) == crc).then_some((seq, end))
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

fn scan(data: &[u8]) -> Scan {
    if !data.starts_with(&header()) {
        let status = if data.len() <= HEADER { Status::Torn } else { Status::Corrupt };
        return Scan { status, frames: 0, end: 0 };
    }
    let (mut frames, mut end) = (0, HEADER);
    while let Some((seq, next)) = frame_at(data, end, |s| s == frames + 1) {
        (frames, end) = (seq, next);
    }
    let status = if end == data.len() {
        Status::Clean
    } else if (end..data.len()).any(|at| frame_at(data, at, |s| s > frames + 1).is_some()) {
        Status::Corrupt
    } else {
        Status::Torn
    };
    Scan { status, frames, end }
}

struct Wal {
    file: File,
    seq: u64,
    end: u64,
    frame: Vec<u8>,
}

impl Wal {
    /// Recovers the log, or returns `None` if it is corrupt.
    fn open(path: &Path) -> io::Result<Option<Wal>> {
        let mut file = OpenOptions::new().read(true).write(true).create(true).truncate(false).open(path)?;
        let mut data = Vec::new();
        file.read_to_end(&mut data)?;
        let mut found = scan(&data);
        if found.status == Status::Corrupt {
            return Ok(None);
        }
        if found.end == 0 {
            file.set_len(0)?;
            file.write_all_at(&header(), 0)?;
            file.sync_all()?;
            let dir = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
            File::open(dir)?.sync_all()?;
            found.end = HEADER;
        } else if found.status == Status::Torn {
            file.set_len(found.end as u64)?;
            file.sync_all()?;
        }
        Ok(Some(Wal { file, seq: found.frames, end: found.end as u64, frame: Vec::new() }))
    }

    /// Appends one frame and returns once it is durable. After an error the log must not be used again.
    fn append(&mut self, payload: &[u8]) -> io::Result<u64> {
        assert!((1..=MAX_LEN).contains(&payload.len()));
        let seq = self.seq + 1;
        self.frame.clear();
        self.frame.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        self.frame.extend_from_slice(&seq.to_le_bytes());
        let crc = crc32c(&[&self.frame, payload]);
        self.frame.extend_from_slice(&crc.to_le_bytes());
        self.frame.extend_from_slice(payload);
        self.file.write_all_at(&self.frame, self.end)?;
        self.file.sync_data()?;
        self.seq = seq;
        self.end += self.frame.len() as u64;
        Ok(seq)
    }
}

fn fill(payload: &mut [u8], seq: u64) {
    for (j, b) in payload.iter_mut().enumerate() {
        *b = (seq.wrapping_mul(31)).wrapping_add(j as u64 * 7) as u8;
    }
}

fn run(args: &[&str]) -> io::Result<i32> {
    let mut out = io::stdout().lock();
    match args {
        ["check", path] => {
            let found = scan(&std::fs::read(path)?);
            let (name, code) = match found.status {
                Status::Clean => ("clean", 0),
                Status::Torn => ("torn", 0),
                Status::Corrupt => ("corrupt", 3),
            };
            writeln!(out, "status={name} frames={} end={}", found.frames, found.end)?;
            Ok(code)
        }
        [mode @ ("write" | "bench"), path, count, size] => {
            let (Ok(count), Ok(size)) = (count.parse::<u64>(), size.parse::<usize>()) else { return Ok(2) };
            if !(1..=MAX_LEN).contains(&size) {
                return Ok(2);
            }
            let Some(mut wal) = Wal::open(Path::new(path))? else {
                eprintln!("corrupt log");
                return Ok(3);
            };
            let mut payload = vec![0; size];
            let mut times = Vec::new();
            for _ in 0..count {
                fill(&mut payload, wal.seq + 1);
                let start = Instant::now();
                let seq = wal.append(&payload)?;
                if *mode == "bench" {
                    times.push(start.elapsed().as_nanos());
                } else {
                    // Standard output is line buffered, so this reaches the pipe at once.
                    writeln!(out, "ack {seq}")?;
                }
            }
            for t in times {
                writeln!(out, "{t}")?;
            }
            Ok(0)
        }
        _ => Ok(2),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let code = run(&args).unwrap_or_else(|e| {
        eprintln!("error: {e}");
        1
    });
    std::process::exit(code);
}
