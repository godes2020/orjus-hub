//! Incremental reading of big line-based logs.
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

pub const WINDOW: u64 = 1_500_000;
const MAX_WINDOW: u64 = 48_000_000;

pub struct Chunk {
    /// Offset of the first returned byte (always the start of a line).
    pub start: u64,
    /// Offset just after the last complete line.
    pub end: u64,
    pub data: Vec<u8>,
}

/// Bytes that can be read by position: a plain file or an unpacked archive.
pub enum Source {
    File(File, u64),
    Memory(std::sync::Arc<Vec<u8>>),
}

impl Source {
    pub fn open(path: &Path) -> io::Result<Source> {
        let f = File::open(path)?;
        let len = f.metadata()?.len();
        Ok(Source::File(f, len))
    }

    pub fn len(&self) -> u64 {
        match self {
            Source::File(_, len) => *len,
            Source::Memory(d) => d.len() as u64,
        }
    }

    fn range(&mut self, from: u64, to: u64) -> io::Result<Vec<u8>> {
        match self {
            Source::File(f, _) => {
                f.seek(SeekFrom::Start(from))?;
                let mut buf = Vec::with_capacity((to - from) as usize);
                f.take(to - from).read_to_end(&mut buf)?;
                Ok(buf)
            }
            Source::Memory(d) => Ok(d[from as usize..to as usize].to_vec()),
        }
    }

    /// Whole lines ending at or before `end`, about WINDOW bytes of them.
    pub fn before(&mut self, end: u64) -> io::Result<Chunk> {
        self.before_sized(end, WINDOW)
    }

    pub fn before_sized(&mut self, end: u64, window: u64) -> io::Result<Chunk> {
        let end = end.min(self.len());
        let mut size = window;
        loop {
            let from = end.saturating_sub(size);
            // one extra byte tells whether `from` is already a line start
            let probe = from.saturating_sub(1);
            let mut data = self.range(probe, end)?;
            let last = data.iter().rposition(|&b| b == b'\n').map(|i| i + 1).unwrap_or(0);
            data.truncate(last);
            let first = if from == 0 { Some(0) } else { data.iter().position(|&b| b == b'\n').map(|i| i + 1) };
            match first {
                Some(first) if first < data.len() => {
                    data.drain(..first);
                    return Ok(Chunk { start: probe + first as u64, end: probe + last as u64, data });
                }
                _ if from == 0 => return Ok(Chunk { start: 0, end: 0, data: Vec::new() }),
                // a single line longer than the window: grow, then give up and skip it
                _ if size < MAX_WINDOW => size *= 4,
                _ => return Ok(Chunk { start: from, end, data: Vec::new() }),
            }
        }
    }

    /// Whole lines appended after `from`.
    pub fn after(&mut self, from: u64) -> io::Result<Chunk> {
        let len = self.len();
        if from >= len {
            return Ok(Chunk { start: from, end: from, data: Vec::new() });
        }
        let mut size = WINDOW * 4;
        loop {
            let to = (from + size).min(len);
            let mut data = self.range(from, to)?;
            match data.iter().rposition(|&b| b == b'\n') {
                Some(i) => {
                    data.truncate(i + 1);
                    return Ok(Chunk { start: from, end: from + i as u64 + 1, data });
                }
                None if to < len && size < MAX_WINDOW => size *= 4,
                None if to < len => return Ok(Chunk { start: from, end: to, data: Vec::new() }),
                None => return Ok(Chunk { start: from, end: from, data: Vec::new() }),
            }
        }
    }

    pub fn head(&mut self, max: u64) -> io::Result<Vec<u8>> {
        let to = max.min(self.len());
        self.range(0, to)
    }
}

pub fn lines(data: &[u8]) -> impl Iterator<Item = std::borrow::Cow<'_, str>> {
    data.split(|&b| b == b'\n').filter(|l| !l.is_empty()).map(String::from_utf8_lossy)
}

/// Unpack a .zst rollout; only the last `cap` bytes are kept.
pub fn unzstd(input: impl Read, cap: usize) -> io::Result<Vec<u8>> {
    let mut decoder = ruzstd::decoding::StreamingDecoder::new(input).map_err(|e| io::Error::other(e.to_string()))?;
    let mut out = Vec::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = decoder.read(&mut buf)?;
        if n == 0 {
            return Ok(out);
        }
        out.extend_from_slice(&buf[..n]);
        if out.len() > cap * 2 {
            out.drain(..out.len() - cap);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn memory(text: String) -> Source {
        Source::Memory(Arc::new(text.into_bytes()))
    }

    #[test]
    fn pages_backwards_without_losing_or_repeating_lines() {
        let text: String = (0..200_000).map(|i| format!("line {i} {}\n", "x".repeat(20))).collect();
        let mut src = memory(text.clone());
        let mut end = src.len();
        let mut parts = Vec::new();
        loop {
            let c = src.before(end).unwrap();
            parts.push(c.data);
            if c.start == 0 {
                break;
            }
            end = c.start;
        }
        parts.reverse();
        assert!(parts.len() > 2);
        assert_eq!(parts.concat(), text.into_bytes());
    }

    #[test]
    fn tail_skips_unfinished_line() {
        let mut src = memory("a\nb\nhalf".into());
        let c = src.before(src.len()).unwrap();
        assert_eq!((c.data.as_slice(), c.end), (b"a\nb\n".as_slice(), 4));
        assert_eq!(src.after(4).unwrap().end, 4);
        let mut grown = memory("a\nb\nhalf done\n".into());
        assert_eq!(grown.after(4).unwrap().data, b"half done\n");
    }

    #[test]
    fn one_line_longer_than_window() {
        let long = "y".repeat(WINDOW as usize * 2);
        let mut src = memory(format!("a\n{long}\n"));
        let c = src.before(src.len()).unwrap();
        assert!(c.data.ends_with(b"y\n") && c.start <= 2);
    }
}
