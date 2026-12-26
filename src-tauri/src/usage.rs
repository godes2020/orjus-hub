//! Tokens spent in the last 5 hours and 7 days, counted from the logs on this PC.
//! This is not the plan's remaining limit: it is what these programs wrote down here.
use crate::sources::{self, Format};
use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

const HOURS_5: i64 = 5 * 3600;
const WEEK: i64 = 7 * 24 * 3600;

#[derive(Serialize, Clone, Copy, Default, Debug, PartialEq)]
pub struct Sum {
    /// tokens read and written that were not served from the cache
    pub new: u64,
    /// tokens read from the cache
    pub cache: u64,
    pub answers: u64,
}

#[derive(Serialize, Clone, Copy, Default, Debug)]
pub struct Use {
    pub h5: Sum,
    pub week: Sum,
}

#[derive(Clone, Debug)]
struct Row {
    /// the same answer is copied into resumed and forked chats: one key, counted once
    key: u64,
    time: i64,
    new: u64,
    cache: u64,
    group: String,
}

#[derive(Default)]
struct FileRows {
    offset: u64,
    rows: Vec<Row>,
}

#[derive(Default, Clone)]
pub struct Cache(Arc<Mutex<HashMap<PathBuf, FileRows>>>);

fn key(parts: impl Hash) -> u64 {
    let mut h = DefaultHasher::new();
    parts.hash(&mut h);
    h.finish()
}

/// "2026-12-26T00:41:46.501Z" to seconds since 1970.
fn seconds(ts: &str) -> Option<i64> {
    let n = |from: usize, len: usize| ts.get(from..from + len)?.parse::<i64>().ok();
    let (y, m, d) = (n(0, 4)?, n(5, 2)?, n(8, 2)?);
    let y = if m <= 2 { y - 1 } else { y };
    let era = y / 400;
    let yoe = y - era * 400;
    let doy = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    let days = era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468;
    Some(days * 86_400 + n(11, 2)? * 3600 + n(14, 2)? * 60 + n(17, 2)?)
}

fn claude_row(line: &str, provider: &str) -> Option<Row> {
    if !line.contains("\"usage\"") {
        return None;
    }
    let v: Value = serde_json::from_str(line).ok()?;
    let message = &v["message"];
    let u = &message["usage"];
    let n = |k: &str| u[k].as_u64().unwrap_or(0);
    let (new, cache) = (n("input_tokens") + n("cache_creation_input_tokens") + n("output_tokens"), n("cache_read_input_tokens"));
    if new + cache == 0 {
        return None;
    }
    let group = if provider == "free" { sources::gateway_group(message["model"].as_str().unwrap_or("")) } else { provider };
    Some(Row { key: key((message["id"].as_str().or(v["uuid"].as_str())?, provider)), time: seconds(v["timestamp"].as_str()?)?, new, cache, group: group.into() })
}

fn codex_row(line: &str, provider: &str) -> Option<Row> {
    if !line.contains("\"token_count\"") {
        return None;
    }
    let v: Value = serde_json::from_str(line).ok()?;
    let info = &v["payload"]["info"];
    let u = &info["last_token_usage"];
    let n = |k: &str| u[k].as_u64().unwrap_or(0);
    let cache = n("cached_input_tokens");
    let new = n("input_tokens").saturating_sub(cache) + n("output_tokens");
    // the running total tells apart a repeat of the same record from a new answer
    let total = info["total_token_usage"]["total_tokens"].as_u64()?;
    if new + cache == 0 {
        return None;
    }
    Some(Row { key: key((provider, total, cache, new)), time: seconds(v["timestamp"].as_str()?)?, new, cache, group: provider.into() })
}

/// Reads only what was added since the last time; a half-written last line waits.
fn read_new(path: &Path, size: u64, file: &mut FileRows, row: impl Fn(&str) -> Option<Row>) {
    if size < file.offset {
        *file = FileRows::default();
    }
    let Ok(mut f) = std::fs::File::open(path) else { return };
    if f.seek(SeekFrom::Start(file.offset)).is_err() {
        return;
    }
    let mut reader = BufReader::with_capacity(1 << 16, f);
    let mut line = Vec::new();
    loop {
        line.clear();
        match reader.read_until(b'\n', &mut line) {
            Ok(read) if read > 0 && line.ends_with(b"\n") => {
                file.offset += read as u64;
                if let Some(found) = std::str::from_utf8(&line).ok().and_then(&row) {
                    file.rows.push(found);
                }
            }
            _ => return,
        }
    }
}

fn totals(rows: impl Iterator<Item = Row>, now: i64) -> HashMap<String, Use> {
    // streamed answers are written several times; the largest record is the final one
    let mut best: HashMap<u64, Row> = HashMap::new();
    for row in rows.filter(|r| r.time >= now - WEEK) {
        match best.get_mut(&row.key) {
            Some(old) if old.new + old.cache >= row.new + row.cache => {}
            Some(old) => *old = row,
            None => {
                best.insert(row.key, row);
            }
        }
    }
    let mut out: HashMap<String, Use> = HashMap::new();
    let add = |s: &mut Sum, r: &Row| {
        s.new += r.new;
        s.cache += r.cache;
        s.answers += 1;
    };
    for row in best.values() {
        let u = out.entry(row.group.clone()).or_default();
        add(&mut u.week, row);
        if row.time >= now - HOURS_5 {
            add(&mut u.h5, row);
        }
    }
    out
}

impl Cache {
    pub fn get(&self, files: Vec<(String, PathBuf, Format)>) -> HashMap<String, Use> {
        let now = sources::unix(SystemTime::now());
        let mut known = self.0.lock().unwrap();
        for (provider, path, format) in files {
            let Ok(info) = std::fs::metadata(&path) else { continue };
            if info.modified().map(sources::unix).unwrap_or(0) < now - WEEK {
                continue;
            }
            let packed = path.extension().is_some_and(|e| e == "zst");
            let file = known.entry(path.clone()).or_default();
            match format {
                Format::Claude => read_new(&path, info.len(), file, |l| claude_row(l, &provider)),
                Format::Codex if !packed => read_new(&path, info.len(), file, |l| codex_row(l, &provider)),
                _ => {}
            }
        }
        let rows = known.values().flat_map(|f| f.rows.iter().cloned());
        let opencode = crate::opencode::spent(now - WEEK).into_iter().flat_map(|s| {
            let row = |group: &str, salt: u8| Row { key: key((&s.id, salt)), time: s.time, new: s.new, cache: s.cache, group: group.into() };
            let mut out = vec![row("opencode", 0)];
            if matches!(s.provider.as_str(), "openrouter" | "nvidia") {
                out.push(row(&s.provider, 1));
            }
            out
        });
        totals(rows.chain(opencode), now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn time() {
        assert_eq!(seconds("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(seconds("2026-12-26T00:41:46.501Z"), Some(1_798_245_706));
        assert_eq!(seconds("x"), None);
    }

    #[test]
    fn repeats_count_once() {
        let line = |out: u64| format!(r#"{{"timestamp":"2026-12-26T00:00:00Z","message":{{"id":"m1","usage":{{"input_tokens":1,"output_tokens":{out},"cache_read_input_tokens":10}}}}}}"#);
        let rows: Vec<Row> = [line(2), line(5), line(5)].iter().filter_map(|l| claude_row(l, "claude")).collect();
        let now = seconds("2026-12-26T06:00:00Z").unwrap();
        let u = totals(rows.into_iter(), now)["claude"];
        assert_eq!(u.week, Sum { new: 6, cache: 10, answers: 1 });
        assert_eq!(u.h5, Sum::default());
    }
}
