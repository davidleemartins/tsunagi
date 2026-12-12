//! Recording a mix: one WAV file per channel pair, and an optional mixed file.
//!
//! PipeWire hands the sound over on its real-time thread. That thread only
//! copies the samples into a ring buffer that was set up before recording
//! started: no locks, no allocation, no files. A writer thread of its own
//! wakes a few times a second, takes what's in the ring, turns it into
//! 16-bit, 24-bit or 32-bit float samples, and writes each file through a
//! buffer. Every two seconds it updates the sizes in each file's header, so
//! a crash or a pulled plug leaves files that still play up to that point.

use crate::setup::RecordFormat;
use std::cell::UnsafeCell;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

// ---------------------------------------------------------------------------
// The ring between PipeWire's thread and the writer

/// A ring of samples with one writer (PipeWire's real-time thread) and one
/// reader (the writer thread). Neither side ever waits for the other.
pub struct Ring {
    buf: Box<[UnsafeCell<f32>]>,
    mask: usize,
    /// Samples written so far (only the real-time side changes it).
    head: AtomicUsize,
    /// Samples read so far (only the writer thread changes it).
    tail: AtomicUsize,
    /// Samples that didn't fit because the writer fell behind.
    pub dropped: AtomicU64,
}

// SAFETY: the producer only writes cells between head and tail + capacity,
// the consumer only reads cells between tail and head, and each publishes
// its side with Release / Acquire. So no cell is read and written at once.
unsafe impl Sync for Ring {}
unsafe impl Send for Ring {}

impl Ring {
    /// Room for at least `samples`, rounded up to a power of two.
    pub fn new(samples: usize) -> Ring {
        let cap = samples.max(1024).next_power_of_two();
        let buf: Vec<UnsafeCell<f32>> = (0..cap).map(|_| UnsafeCell::new(0.0)).collect();
        Ring {
            buf: buf.into_boxed_slice(),
            mask: cap - 1,
            head: AtomicUsize::new(0),
            tail: AtomicUsize::new(0),
            dropped: AtomicU64::new(0),
        }
    }

    pub fn capacity(&self) -> usize {
        self.mask + 1
    }

    /// Adds samples, all or none. Real-time safe: a copy and two atomics.
    pub fn push(&self, data: &[f32]) -> bool {
        let head = self.head.load(Ordering::Relaxed);
        let tail = self.tail.load(Ordering::Acquire);
        if self.capacity() - (head - tail) < data.len() {
            self.dropped.fetch_add(data.len() as u64, Ordering::Relaxed);
            return false;
        }
        for (i, v) in data.iter().enumerate() {
            // SAFETY: see the impl Sync above.
            unsafe { *self.buf[(head + i) & self.mask].get() = *v };
        }
        self.head.store(head + data.len(), Ordering::Release);
        true
    }

    /// Adds little-endian f32 bytes, the way PipeWire's buffers hold them.
    pub fn push_bytes(&self, bytes: &[u8]) -> bool {
        let n = bytes.len() / 4;
        let head = self.head.load(Ordering::Relaxed);
        let tail = self.tail.load(Ordering::Acquire);
        if self.capacity() - (head - tail) < n {
            self.dropped.fetch_add(n as u64, Ordering::Relaxed);
            return false;
        }
        let (samples, _) = bytes.as_chunks::<4>();
        for (i, b) in samples.iter().enumerate() {
            let v = f32::from_le_bytes(*b);
            // SAFETY: see the impl Sync above.
            unsafe { *self.buf[(head + i) & self.mask].get() = v };
        }
        self.head.store(head + n, Ordering::Release);
        true
    }

    /// Moves up to `out.len()` samples out, a whole number of `frame`s.
    /// Returns how many.
    pub fn pop(&self, out: &mut [f32], frame: usize) -> usize {
        let tail = self.tail.load(Ordering::Relaxed);
        let head = self.head.load(Ordering::Acquire);
        let mut n = (head - tail).min(out.len());
        n -= n % frame.max(1);
        for (i, o) in out[..n].iter_mut().enumerate() {
            // SAFETY: see the impl Sync above.
            *o = unsafe { *self.buf[(tail + i) & self.mask].get() };
        }
        self.tail.store(tail + n, Ordering::Release);
        n
    }
}

// ---------------------------------------------------------------------------
// WAV files

/// The biggest data a WAV file can hold is 4 GB; a new part starts a bit
/// before that.
const PART_BYTES: u64 = 4_000_000_000;

fn header(format: RecordFormat, channels: u16, rate: u32, data: u32) -> [u8; 44] {
    let bytes = format.bytes() as u16;
    let mut h = [0u8; 44];
    h[0..4].copy_from_slice(b"RIFF");
    h[4..8].copy_from_slice(&(36u32.saturating_add(data)).to_le_bytes());
    h[8..12].copy_from_slice(b"WAVE");
    h[12..16].copy_from_slice(b"fmt ");
    h[16..20].copy_from_slice(&16u32.to_le_bytes());
    let tag: u16 = if format == RecordFormat::Float32 {
        3
    } else {
        1
    };
    h[20..22].copy_from_slice(&tag.to_le_bytes());
    h[22..24].copy_from_slice(&channels.to_le_bytes());
    h[24..28].copy_from_slice(&rate.to_le_bytes());
    let block = channels * bytes;
    h[28..32].copy_from_slice(&(rate * block as u32).to_le_bytes());
    h[32..34].copy_from_slice(&block.to_le_bytes());
    h[34..36].copy_from_slice(&(bytes * 8).to_le_bytes());
    h[36..40].copy_from_slice(b"data");
    h[40..44].copy_from_slice(&data.to_le_bytes());
    h
}

/// Appends one sample in the file's format, clamped to full scale.
#[inline]
fn put_sample(out: &mut Vec<u8>, v: f32, format: RecordFormat) {
    match format {
        RecordFormat::Int16 => {
            let s = (v.clamp(-1.0, 1.0) * 32767.0).round() as i16;
            out.extend_from_slice(&s.to_le_bytes());
        }
        RecordFormat::Int24 => {
            let s = (v.clamp(-1.0, 1.0) * 8_388_607.0).round() as i32;
            out.extend_from_slice(&s.to_le_bytes()[..3]);
        }
        RecordFormat::Float32 => out.extend_from_slice(&v.to_le_bytes()),
    }
}

/// What goes into one file.
#[derive(Clone, Debug, PartialEq)]
pub enum Take {
    /// One channel pair (1-based): both channels, or their average when mono.
    Pair { pair: u8, mono: bool },
    /// Everything: odd channels added up on the left, even on the right.
    Mixed,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FileSpec {
    pub path: PathBuf,
    pub take: Take,
}

/// Everything the writer needs to start.
#[derive(Clone, Debug)]
pub struct Plan {
    pub folder: PathBuf,
    pub files: Vec<FileSpec>,
    pub format: RecordFormat,
    /// Channels in the mix (and in the ring's frames).
    pub channels: usize,
}

struct Out {
    spec: FileSpec,
    part: u32,
    w: BufWriter<File>,
    data: u64,
    channels: u16,
    scratch: Vec<u8>,
}

impl Out {
    fn open(spec: FileSpec, part: u32, format: RecordFormat, rate: u32) -> std::io::Result<Out> {
        let channels = match spec.take {
            Take::Pair { mono: true, .. } => 1,
            _ => 2,
        };
        let path = part_path(&spec.path, part);
        let f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)?;
        let mut w = BufWriter::with_capacity(128 * 1024, f);
        w.write_all(&header(format, channels, rate, 0))?;
        Ok(Out {
            spec,
            part,
            w,
            data: 0,
            channels,
            scratch: Vec::with_capacity(64 * 1024),
        })
    }

    /// Writes the buffered samples and puts the real sizes in the header.
    fn sync(&mut self, format: RecordFormat, rate: u32) -> std::io::Result<()> {
        self.w.flush()?;
        let h = header(format, self.channels, rate, self.data as u32);
        self.w.get_ref().write_all_at(&h[..], 0)
    }
}

/// `x.wav`, then `x (part 2).wav` and so on.
fn part_path(p: &Path, part: u32) -> PathBuf {
    if part <= 1 {
        return p.to_path_buf();
    }
    let stem = p
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("recording");
    p.with_file_name(format!("{stem} (part {part}).wav"))
}

/// News from the writer, for the screen.
#[derive(Clone, Debug, PartialEq)]
pub enum News {
    /// How far it got: seconds of sound and bytes on disk.
    Progress { secs: f64, bytes: u64 },
    /// A pair (1-based) hit full scale, this many seconds in.
    TooLoud { pair: u8, secs: f64 },
    /// Writing failed; the recording stopped and the files so far are kept.
    Failed(String),
    /// Stopped: the files, seconds and bytes.
    Done {
        files: Vec<PathBuf>,
        secs: f64,
        bytes: u64,
        dropped: u64,
    },
}

/// The shared parts the real-time side and the writer both see.
pub struct Shared {
    pub ring: Ring,
    /// The sample rate, once PipeWire has said it (0 until then).
    pub rate: AtomicU32,
    pub stop: AtomicBool,
}

impl Shared {
    /// A ring big enough for about a second at 96 kHz (two at 48 kHz).
    pub fn new(channels: usize) -> Arc<Shared> {
        Arc::new(Shared {
            ring: Ring::new(96_000 * channels.max(1)),
            rate: AtomicU32::new(0),
            stop: AtomicBool::new(false),
        })
    }
}

/// Makes the folder, opens the files (to be sure they can be written) and
/// starts the writer thread. The files are written as soon as the rate is
/// known; until then nothing arrives anyway.
pub fn start(
    plan: Plan,
    shared: Arc<Shared>,
    news: impl Fn(News) + Send + 'static,
) -> Result<std::thread::JoinHandle<()>, String> {
    std::fs::create_dir_all(&plan.folder).map_err(|e| {
        format!(
            "couldn't make {}: {}",
            crate::setup::tilde(&plan.folder),
            plain_io(&e)
        )
    })?;
    // Check every file can be made before anything starts.
    for f in &plan.files {
        if f.path.exists() {
            return Err(format!("{} is already there", crate::setup::tilde(&f.path)));
        }
    }
    let probe = plan.folder.join(".tsunagi-write-test");
    std::fs::write(&probe, b"").map_err(|e| {
        format!(
            "can't write to {}: {}",
            crate::setup::tilde(&plan.folder),
            plain_io(&e)
        )
    })?;
    let _ = std::fs::remove_file(&probe);
    std::thread::Builder::new()
        .name("recorder".into())
        .spawn(move || writer(plan, shared, news))
        .map_err(|e| format!("couldn't start recording: {e}"))
}

/// An io error in plain words.
pub fn plain_io(e: &std::io::Error) -> String {
    match e.kind() {
        std::io::ErrorKind::PermissionDenied => "not allowed".into(),
        std::io::ErrorKind::StorageFull => "the disk is full".into(),
        std::io::ErrorKind::NotFound => "it isn't there".into(),
        _ => e.to_string(),
    }
}

fn writer(plan: Plan, shared: Arc<Shared>, news: impl Fn(News)) {
    let ch = plan.channels.max(1);
    let format = plan.format;
    // Wait for the rate; give up if stopped first.
    let rate = loop {
        let r = shared.rate.load(Ordering::Acquire);
        if r > 0 {
            break r;
        }
        if shared.stop.load(Ordering::Acquire) {
            // Stopped before any sound came: no files at all.
            news(News::Done {
                files: vec![],
                secs: 0.0,
                bytes: 0,
                dropped: 0,
            });
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    let mut outs: Vec<Out> = vec![];
    let mut written: Vec<PathBuf> = vec![];
    for f in &plan.files {
        match Out::open(f.clone(), 1, format, rate) {
            Ok(o) => {
                written.push(f.path.clone());
                outs.push(o);
            }
            Err(e) => {
                news(News::Failed(format!(
                    "couldn't make {}: {}",
                    crate::setup::tilde(&f.path),
                    plain_io(&e)
                )));
                for o in outs.iter_mut() {
                    let _ = o.sync(format, rate);
                }
                news(News::Done {
                    files: written,
                    secs: 0.0,
                    bytes: 0,
                    dropped: 0,
                });
                return;
            }
        }
    }
    // A fifth of a second of frames at a time.
    let chunk = (rate as usize / 5).max(256) * ch;
    let mut buf = vec![0f32; chunk];
    let mut frames: u64 = 0;
    let mut last_sync = Instant::now();
    let mut last_news = Instant::now();
    let pairs = ch.div_ceil(2);
    let mut loud_at: Vec<Option<Instant>> = vec![None; pairs];
    let mut peaks = vec![0f32; ch];
    let mut failed = false;
    loop {
        let stopping = shared.stop.load(Ordering::Acquire);
        let n = shared.ring.pop(&mut buf, ch);
        if n > 0 {
            let block = &buf[..n];
            let nf = n / ch;
            // Full scale on any pair? One pass for the loudest sample per
            // channel, then said at most once every 10 seconds per pair.
            peaks.fill(0.0);
            for f in block.chunks_exact(ch) {
                for (p, v) in peaks.iter_mut().zip(f) {
                    *p = p.max(v.abs());
                }
            }
            for (p, at) in loud_at.iter_mut().enumerate() {
                let (a, b) = (2 * p, (2 * p + 1).min(ch - 1));
                if peaks[a].max(peaks[b]) >= 0.999
                    && at.is_none_or(|t| t.elapsed() > Duration::from_secs(10))
                {
                    *at = Some(Instant::now());
                    news(News::TooLoud {
                        pair: p as u8 + 1,
                        secs: frames as f64 / rate as f64,
                    });
                }
            }
            for o in outs.iter_mut() {
                o.scratch.clear();
                match o.spec.take {
                    Take::Pair { pair, mono } => {
                        let a = (pair as usize - 1) * 2;
                        let b = (a + 1).min(ch - 1);
                        for f in block.chunks_exact(ch) {
                            if mono {
                                put_sample(&mut o.scratch, (f[a] + f[b]) * 0.5, format);
                            } else {
                                put_sample(&mut o.scratch, f[a], format);
                                put_sample(&mut o.scratch, f[b], format);
                            }
                        }
                    }
                    Take::Mixed => {
                        for f in block.chunks_exact(ch) {
                            let (mut l, mut r) = (0f32, 0f32);
                            for (i, v) in f.iter().enumerate() {
                                if i % 2 == 0 {
                                    l += v;
                                } else {
                                    r += v;
                                }
                            }
                            put_sample(&mut o.scratch, l, format);
                            put_sample(&mut o.scratch, r, format);
                        }
                    }
                }
                // Start a new part before the file would pass 4 GB.
                if o.data + o.scratch.len() as u64 > PART_BYTES {
                    let next = o.part + 1;
                    let res = o
                        .sync(format, rate)
                        .and_then(|_| Out::open(o.spec.clone(), next, format, rate));
                    match res {
                        Ok(mut n) => {
                            written.push(part_path(&n.spec.path, next));
                            std::mem::swap(&mut n.scratch, &mut o.scratch);
                            *o = n;
                        }
                        Err(e) => {
                            news(News::Failed(plain_io(&e)));
                            failed = true;
                            break;
                        }
                    }
                }
                if let Err(e) = o.w.write_all(&o.scratch) {
                    news(News::Failed(format!(
                        "couldn't write {}: {}",
                        crate::setup::tilde(&part_path(&o.spec.path, o.part)),
                        plain_io(&e)
                    )));
                    failed = true;
                    break;
                }
                o.data += o.scratch.len() as u64;
            }
            frames += nf as u64;
        }
        if failed {
            break;
        }
        if last_sync.elapsed() >= Duration::from_secs(2) {
            last_sync = Instant::now();
            for o in outs.iter_mut() {
                if let Err(e) = o.sync(format, rate) {
                    news(News::Failed(plain_io(&e)));
                    failed = true;
                }
            }
            if failed {
                break;
            }
        }
        if last_news.elapsed() >= Duration::from_millis(500) {
            last_news = Instant::now();
            news(News::Progress {
                secs: frames as f64 / rate as f64,
                bytes: outs.iter().map(|o| o.data + 44).sum(),
            });
        }
        if stopping && n == 0 {
            break;
        }
        if n < buf.len() {
            // Caught up: wait for more.
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    let mut bytes = 0;
    for o in outs.iter_mut() {
        let _ = o.sync(format, rate);
        bytes += o.data + 44;
    }
    news(News::Done {
        files: written,
        secs: frames as f64 / rate as f64,
        bytes,
        dropped: shared.ring.dropped.load(Ordering::Relaxed),
    });
}

/// Free space on the disk that holds `p` (or the nearest folder above it
/// that's there), in bytes.
pub fn free_space(p: &Path) -> Option<u64> {
    let mut p = p.to_path_buf();
    while !p.exists() {
        if !p.pop() {
            return None;
        }
    }
    let c = std::ffi::CString::new(p.as_os_str().as_encoded_bytes()).ok()?;
    let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: c is a valid path and s a valid statvfs to fill.
    if unsafe { libc::statvfs(c.as_ptr(), &mut s) } != 0 {
        return None;
    }
    Some(s.f_bavail as u64 * s.f_frsize as u64)
}

/// Today's date and time, `2026-12-12 1530`, local time.
pub fn stamp() -> String {
    let t = unsafe { libc::time(std::ptr::null_mut()) };
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    // SAFETY: t and tm are valid.
    unsafe { libc::localtime_r(&t, &mut tm) };
    format!(
        "{:04}-{:02}-{:02} {:02}{:02}",
        tm.tm_year + 1900,
        tm.tm_mon + 1,
        tm.tm_mday,
        tm.tm_hour,
        tm.tm_min
    )
}

/// A name that's fine as a file name: no slashes, no leading dot.
pub fn file_safe(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| {
            if c == '/' || c == '\0' || c.is_control() {
                '-'
            } else {
                c
            }
        })
        .collect();
    let s = s.trim().trim_start_matches('.').to_string();
    if s.is_empty() { "recording".into() } else { s }
}

/// "42 min 17 s", "1 hour 2 min", "38 s".
pub fn long_time(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    let (h, m, s) = (s / 3600, (s / 60) % 60, s % 60);
    if h > 0 {
        format!("{h} {} {m} min", if h == 1 { "hour" } else { "hours" })
    } else if m > 0 {
        format!("{m} min {s} s")
    } else {
        format!("{s} s")
    }
}

/// "12:04", "1:02:33".
pub fn clock(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    let (h, m, s) = (s / 3600, (s / 60) % 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

/// "1.6 GB", "840 MB", "12 KB".
pub fn size(bytes: u64) -> String {
    let b = bytes as f64;
    if b >= 1e9 {
        format!("{:.1} GB", b / 1e9)
    } else if b >= 1e6 {
        format!("{:.0} MB", b / 1e6)
    } else {
        format!("{:.0} KB", (b / 1e3).max(1.0))
    }
}

/// "about 30 hours", "about 1 hour 50 minutes", "about 20 minutes".
pub fn about(secs: f64) -> String {
    let m = (secs / 60.0) as u64;
    let (h, m) = (m / 60, m % 60);
    let hours = |h: u64| format!("{h} {}", if h == 1 { "hour" } else { "hours" });
    if h >= 10 {
        format!("about {}", hours(h))
    } else if h > 0 && m >= 5 {
        format!("about {} {m} minutes", hours(h))
    } else if h > 0 {
        format!("about {}", hours(h))
    } else {
        format!("about {m} minutes")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ring_keeps_order_and_drops_when_full() {
        let r = Ring::new(1024);
        assert_eq!(r.capacity(), 1024);
        let a: Vec<f32> = (0..600).map(|i| i as f32).collect();
        assert!(r.push(&a));
        assert!(!r.push(&a), "no room for 600 more");
        assert_eq!(r.dropped.load(Ordering::Relaxed), 600);
        let mut out = vec![0f32; 1000];
        // Whole frames of 4 only.
        assert_eq!(r.pop(&mut out, 4), 600);
        assert_eq!(&out[..600], &a[..]);
        // Wraps round the end.
        assert!(r.push(&a));
        assert!(r.push_bytes(&[0, 0, 128, 63, 0, 0, 0, 64]));
        assert_eq!(r.pop(&mut out, 2), 602);
        assert_eq!(&out[600..602], &[1.0, 2.0]);
    }

    #[test]
    fn ring_between_threads() {
        let r = Arc::new(Ring::new(4096));
        let w = r.clone();
        let t = std::thread::spawn(move || {
            let mut i = 0u32;
            while i < 200_000 {
                let block: Vec<f32> = (i..i + 64).map(|v| v as f32).collect();
                if w.push(&block) {
                    i += 64;
                }
            }
        });
        let mut got = 0u32;
        let mut out = vec![0f32; 1000];
        while got < 200_000 {
            let n = r.pop(&mut out, 1);
            for v in &out[..n] {
                assert_eq!(*v, got as f32);
                got += 1;
            }
        }
        t.join().unwrap();
    }

    #[test]
    fn samples_and_headers() {
        let mut v = vec![];
        put_sample(&mut v, 1.5, RecordFormat::Int16);
        put_sample(&mut v, -1.0, RecordFormat::Int24);
        put_sample(&mut v, 0.25, RecordFormat::Float32);
        assert_eq!(&v[..2], &32767i16.to_le_bytes());
        assert_eq!(&v[2..5], &(-8_388_607i32).to_le_bytes()[..3]);
        assert_eq!(&v[5..], &0.25f32.to_le_bytes());
        let h = header(RecordFormat::Int24, 2, 48_000, 600);
        assert_eq!(&h[0..4], b"RIFF");
        assert_eq!(u32::from_le_bytes(h[4..8].try_into().unwrap()), 636);
        assert_eq!(u16::from_le_bytes(h[22..24].try_into().unwrap()), 2);
        assert_eq!(u32::from_le_bytes(h[28..32].try_into().unwrap()), 288_000);
        assert_eq!(u16::from_le_bytes(h[34..36].try_into().unwrap()), 24);
        assert_eq!(header(RecordFormat::Float32, 1, 48_000, 0)[20], 3);
    }

    #[test]
    fn writes_files_per_pair_mono_and_mixed() {
        let dir = std::env::temp_dir().join(format!("tsunagi-rec-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let plan = Plan {
            folder: dir.clone(),
            files: vec![
                FileSpec {
                    path: dir.join("a.wav"),
                    take: Take::Pair {
                        pair: 1,
                        mono: true,
                    },
                },
                FileSpec {
                    path: dir.join("b.wav"),
                    take: Take::Pair {
                        pair: 2,
                        mono: false,
                    },
                },
                FileSpec {
                    path: dir.join("mix.wav"),
                    take: Take::Mixed,
                },
            ],
            format: RecordFormat::Int16,
            channels: 4,
        };
        let shared = Shared::new(4);
        shared.rate.store(8_000, Ordering::Release);
        let (tx, rx) = std::sync::mpsc::channel();
        let t = start(plan, shared.clone(), move |n| {
            let _ = tx.send(n);
        })
        .unwrap();
        // One second: 1 2 at 0.5 / 0.25, 3 4 at -0.5 / 1.0 (too loud).
        let frame = [0.5f32, 0.25, -0.5, 1.0];
        let block: Vec<f32> = frame.iter().copied().cycle().take(4 * 8_000).collect();
        while !shared.ring.push(&block[..]) {
            std::thread::sleep(Duration::from_millis(5));
        }
        std::thread::sleep(Duration::from_millis(200));
        shared.stop.store(true, Ordering::Release);
        t.join().unwrap();
        let news: Vec<News> = rx.try_iter().collect();
        assert!(
            news.contains(&News::TooLoud { pair: 2, secs: 0.0 }),
            "{news:?}"
        );
        let Some(News::Done { files, secs, .. }) = news.last() else {
            panic!("{news:?}")
        };
        assert_eq!(files.len(), 3);
        assert!((secs - 1.0).abs() < 1e-9);
        let a = std::fs::read(dir.join("a.wav")).unwrap();
        assert_eq!(a.len(), 44 + 8_000 * 2);
        assert_eq!(u16::from_le_bytes(a[22..24].try_into().unwrap()), 1);
        assert_eq!(u32::from_le_bytes(a[40..44].try_into().unwrap()), 16_000);
        // Mono is the average of 0.5 and 0.25.
        let s = i16::from_le_bytes(a[44..46].try_into().unwrap());
        assert_eq!(s, (0.375f32 * 32767.0).round() as i16);
        let b = std::fs::read(dir.join("b.wav")).unwrap();
        assert_eq!(b.len(), 44 + 8_000 * 4);
        let m = std::fs::read(dir.join("mix.wav")).unwrap();
        let l = i16::from_le_bytes(m[44..46].try_into().unwrap());
        let r = i16::from_le_bytes(m[46..48].try_into().unwrap());
        assert_eq!(l, 0); // 0.5 + -0.5
        assert_eq!(r, 32767); // 0.25 + 1.0, clamped
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn words() {
        assert_eq!(long_time(2537.0), "42 min 17 s");
        assert_eq!(clock(724.0), "12:04");
        assert_eq!(clock(3753.0), "1:02:33");
        assert_eq!(size(1_600_000_000), "1.6 GB");
        assert_eq!(about(30.0 * 3600.0), "about 30 hours");
        assert_eq!(about(110.0 * 60.0), "about 1 hour 50 minutes");
        assert_eq!(file_safe("a/b"), "a-b");
        assert_eq!(file_safe(".x"), "x");
        assert_eq!(
            part_path(Path::new("/r/2026 X.wav"), 2),
            PathBuf::from("/r/2026 X (part 2).wav")
        );
        assert_eq!(stamp().len(), 15);
    }
}
