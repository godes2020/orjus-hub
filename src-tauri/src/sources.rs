//! Finds sessions on disk, keeps their metadata, reads chats. Read only.
//! Only *.jsonl, *.jsonl.zst, sessions/<pid>.json and worker *.log files are ever opened.
use crate::lang::l10n;
use crate::files::{lines, unzstd, Source};
use crate::parse::{self, Message, Meta};
use serde::Serialize;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

const HEAD: u64 = 256 * 1024;
const UNPACK_CAP: usize = 96 * 1024 * 1024;
/// A file written this recently counts as a running session.
const FRESH_SECS: i64 = 90;

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Format {
    #[default]
    Claude,
    Codex,
    WorkerLog,
    OpenCode,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct Session {
    pub id: String,
    /// which program's account it belongs to: decides how to read and continue it
    pub provider: String,
    /// rail filters it belongs to; the first one gives the logo
    pub groups: Vec<String>,
    pub via: &'static str,
    pub context: u64,
    pub window: u64,
    /// where the window comes from: "log", "docs", "opencode" or empty
    pub window_from: &'static str,
    pub title: String,
    pub project: String,
    pub cwd: String,
    pub model: String,
    pub modified: i64,
    pub size: u64,
    /// "busy", "open" or "done"
    pub state: &'static str,
    pub subagent: bool,
    /// a running program holds this session
    pub live: bool,
    #[serde(skip)]
    pub path: PathBuf,
    #[serde(skip)]
    pub format: Format,
}

/// What one provider has on disk and what of it is in the list.
#[derive(Serialize, Clone, Default, Debug)]
pub struct Found {
    pub files: usize,
    pub listed: usize,
    /// no words and no model: nothing to show
    pub empty: usize,
    pub failed: Vec<String>,
}

#[derive(Default)]
pub struct Store {
    pub report: Mutex<std::collections::BTreeMap<String, Found>>,
    /// files read and files to read, for the first long scan
    pub progress: (AtomicUsize, AtomicUsize),
    /// path -> (size, modified, metadata)
    cache: Mutex<HashMap<PathBuf, (u64, i64, Meta)>>,
    index: Mutex<HashMap<String, Session>>,
    unpacked: Mutex<Option<(PathBuf, u64, Arc<Vec<u8>>)>>,
}

pub fn home() -> PathBuf {
    PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default())
}

/// Every Claude Code config folder: the main one, extra accounts (~/.claude-*) and the gateway worker.
pub fn claude_roots() -> Vec<(String, PathBuf)> {
    let h = home();
    let mut roots = vec![("claude".to_string(), h.join(".claude"))];
    let settings = crate::settings::load();
    let key = |p: &Path| p.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_lowercase();
    let added: Vec<_> = settings.providers.iter().filter(|p| p.kind == "claude").collect();
    // folders named in the settings keep their own id and do not shift the numbering
    let taken: Vec<String> = added.iter().map(|p| key(Path::new(&p.value))).chain(settings.hidden.iter().map(|h| key(Path::new(h)))).collect();
    let mut extra: Vec<PathBuf> = entries(&h)
        .into_iter()
        .filter(|p| p.join("projects").is_dir() && p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(".claude-")))
        .collect();
    extra.sort();
    // the first extra account is "claude2", the next "claude3", and so on
    roots.extend(extra.into_iter().enumerate().map(|(i, p)| (format!("claude{}", i + 2), p)).filter(|(_, p)| !taken.contains(&key(p))));
    for p in added {
        roots.push((p.id.clone(), PathBuf::from(&p.value)));
    }
    let worker = h.join(".claude").join("freecc").join("worker-config");
    if worker.is_dir() {
        roots.push(("free".to_string(), worker));
    }
    roots
}

/// The gateway's transcripts name only the model; OpenRouter's free models end in ":free".
pub fn gateway_group(model: &str) -> &'static str {
    if model.is_empty() || model.starts_with("claude") {
        "free"
    } else if model.ends_with(":free") {
        "openrouter"
    } else {
        "nvidia"
    }
}

pub fn unix(t: SystemTime) -> i64 {
    t.duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

fn entries(dir: &Path) -> Vec<PathBuf> {
    fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect()
}

fn walk(dir: &Path, depth: u32, out: &mut Vec<PathBuf>) {
    for p in entries(dir) {
        if p.is_dir() {
            if depth > 0 {
                walk(&p, depth - 1, out);
            }
        } else {
            out.push(p);
        }
    }
}

pub fn project_name(cwd: &str) -> String {
    let parts: Vec<&str> = cwd.split(['\\', '/']).filter(|p| !p.is_empty()).collect();
    match parts.as_slice() {
        [] => l10n("unknown", "неизвестно").into(),
        p if cwd.contains("scratch-workspaces") => tr!("scratch {}", "черновик {}", p[p.len() - 1].trim_start_matches("scratch-")),
        p => p[p.len() - 1].to_string(),
    }
}

/// Live Claude sessions: sessionId -> (status, title) for processes that still run.
fn claude_live(root: &Path, alive: &dyn Fn(u32) -> bool) -> HashMap<String, (&'static str, String)> {
    let mut map = HashMap::new();
    for p in entries(&root.join("sessions")) {
        if p.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let Ok(text) = fs::read_to_string(&p) else { continue };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else { continue };
        let pid = v["pid"].as_u64().unwrap_or(0) as u32;
        let Some(id) = v["sessionId"].as_str() else { continue };
        if !alive(pid) {
            continue;
        }
        let state = if v["status"].as_str() == Some("idle") { "open" } else { "busy" };
        map.insert(id.to_string(), (state, parse::title_from(v["name"].as_str().unwrap_or(""))));
    }
    map
}

impl Store {
    fn bytes(&self, s: &Session) -> std::io::Result<Source> {
        if s.path.extension().and_then(|e| e.to_str()) != Some("zst") {
            return Source::open(&s.path);
        }
        let mut slot = self.unpacked.lock().unwrap();
        if let Some((path, size, data)) = slot.as_ref() {
            if *path == s.path && *size == s.size {
                return Ok(Source::Memory(data.clone()));
            }
        }
        let data = Arc::new(unzstd(fs::File::open(&s.path)?, UNPACK_CAP)?);
        *slot = Some((s.path.clone(), s.size, data.clone()));
        Ok(Source::Memory(data))
    }

    fn read_meta(path: &Path, format: Format) -> std::io::Result<Meta> {
        let mut meta = Meta::default();
        let packed = path.extension().and_then(|e| e.to_str()) == Some("zst");
        let mut src = if packed {
            Source::Memory(Arc::new(unzstd(fs::File::open(path)?, UNPACK_CAP)?))
        } else {
            Source::open(path)?
        };
        if format == Format::WorkerLog {
            return Ok(parse::worker_log(&String::from_utf8_lossy(&src.head(HEAD)?)).0);
        }
        let feed = if format == Format::Claude { parse::claude_meta } else { parse::codex_meta };
        let head = src.head(HEAD)?;
        lines(&head).for_each(|l| feed(&l, &mut meta));
        if src.len() > HEAD {
            let tail = src.before_sized(src.len(), HEAD)?;
            lines(&tail.data).for_each(|l| feed(&l, &mut meta));
        }
        Ok(meta)
    }

    fn meta(&self, path: &Path, format: Format, size: u64, modified: i64) -> Meta {
        if let Some((s, m, meta)) = self.cache.lock().unwrap().get(path) {
            if *s == size && *m == modified {
                return meta.clone();
            }
        }
        let meta = Self::read_meta(path, format).unwrap_or_else(|_| Meta { failed: true, ..Meta::default() });
        self.cache.lock().unwrap().insert(path.to_path_buf(), (size, modified, meta.clone()));
        meta
    }

    pub(crate) fn found(&self) -> Vec<(String, PathBuf, Format)> {
        let mut out = Vec::new();
        for (provider, root) in claude_roots() {
            // chats lie in the project folder, subagents of a chat one level deeper
            for project in entries(&root.join("projects")) {
                for p in entries(&project) {
                    if p.extension().and_then(|e| e.to_str()) == Some("jsonl") {
                        out.push((provider.clone(), p, Format::Claude));
                    } else if p.is_dir() {
                        let mut deeper = Vec::new();
                        walk(&p.join("subagents"), 3, &mut deeper);
                        out.extend(deeper.into_iter().filter(|f| f.extension().and_then(|e| e.to_str()) == Some("jsonl")).map(|f| (provider.clone(), f, Format::Claude)));
                    }
                }
            }
        }
        let h = home();
        let mut codex_homes = vec![("codex".to_string(), h.join(".codex"))];
        codex_homes.extend(crate::settings::load().providers.into_iter().filter(|p| p.kind == "codex").map(|p| (p.id, PathBuf::from(p.value))));
        for (provider, root) in codex_homes {
            let mut codex = Vec::new();
            for dir in ["sessions", "archived_sessions"] {
                walk(&root.join(dir), 4, &mut codex);
            }
            for p in codex {
                let name = p.to_string_lossy();
                if name.ends_with(".jsonl") || name.ends_with(".jsonl.zst") {
                    out.push((provider.clone(), p, Format::Codex));
                }
            }
        }
        for p in entries(&h.join(".claude/skills/codex-worker/logs")) {
            if p.extension().and_then(|e| e.to_str()) == Some("log") {
                out.push(("codex".to_string(), p, Format::WorkerLog));
            }
        }
        out
    }

    /// Codex titles given by the app: id -> name.
    fn codex_titles() -> HashMap<String, String> {
        let text = fs::read_to_string(home().join(".codex/session_index.jsonl")).unwrap_or_default();
        text.lines()
            .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
            .filter_map(|v| Some((v["id"].as_str()?.to_string(), parse::title_from(v["thread_name"].as_str()?))))
            .collect()
    }

    pub fn list(&self, alive: &dyn Fn(u32) -> bool) -> Vec<Session> {
        let now = unix(SystemTime::now());
        let mut live = HashMap::new();
        for (_, root) in claude_roots() {
            live.extend(claude_live(&root, alive));
        }
        let titles = Self::codex_titles();
        let mut out = Vec::new();
        let found = self.found();
        self.progress.0.store(0, Ordering::Relaxed);
        self.progress.1.store(found.len(), Ordering::Relaxed);
        let mut report: std::collections::BTreeMap<String, Found> = Default::default();
        // metadata of new or changed files is read on a few threads
        std::thread::scope(|scope| {
            for lane in 0..4 {
                let found = &found;
                scope.spawn(move || {
                    for (_, path, format) in found.iter().skip(lane).step_by(4) {
                        if let Ok(info) = fs::metadata(path) {
                            self.meta(path, *format, info.len(), info.modified().map(unix).unwrap_or(0));
                        }
                        self.progress.0.fetch_add(1, Ordering::Relaxed);
                    }
                });
            }
        });
        for (provider, path, format) in found {
            let count = report.entry(provider.clone()).or_default();
            count.files += 1;
            let Ok(info) = fs::metadata(&path) else {
                count.failed.push(path.to_string_lossy().into_owned());
                continue;
            };
            let modified = info.modified().map(unix).unwrap_or(0);
            let size = info.len();
            let meta = self.meta(&path, format, size, modified);
            if meta.failed {
                count.failed.push(path.to_string_lossy().into_owned());
                continue;
            }
            let file = path.file_name().unwrap_or_default().to_string_lossy().to_string();
            let stem = file.split('.').next().unwrap_or("").to_string();
            let raw = if format == Format::Claude || meta.id.is_empty() { stem.clone() } else { meta.id.clone() };
            // empty shells (no words, no model) are noise
            if meta.title.is_empty() && meta.custom_title.is_empty() && meta.model.is_empty() {
                count.empty += 1;
                continue;
            }
            count.listed += 1;
            let running = live.get(&raw);
            let state = match running {
                Some((state, _)) => *state,
                None if now - modified < FRESH_SECS => "busy",
                None => "done",
            };
            let title = [
                running.map(|(_, t)| t.clone()).unwrap_or_default(),
                meta.custom_title.clone(),
                titles.get(&raw).cloned().unwrap_or_default(),
                meta.title.clone(),
            ]
            .into_iter()
            .find(|t| !t.is_empty())
            .unwrap_or_else(|| l10n("Untitled", "Без названия").into());
            let group = if provider == "free" { gateway_group(&meta.model).to_string() } else { provider.clone() };
            out.push(Session {
                id: format!("{provider}:{}:{stem}", if format == Format::WorkerLog { "log" } else { "s" }),
                groups: vec![group],
                via: if provider == "free" { "background" } else { meta.via },
                context: meta.context,
                window: meta.window,
                window_from: if meta.window > 0 { "log" } else { "" },
                provider,
                title,
                project: project_name(&meta.cwd),
                cwd: meta.cwd,
                model: meta.model,
                modified,
                size,
                state,
                subagent: meta.sidechain || path.parent().is_some_and(|d| d.ancestors().any(|a| a.ends_with("subagents"))),
                live: running.is_some(),
                path,
                format,
            });
        }
        let rows = crate::opencode::list();
        if crate::opencode::db_path().is_file() {
            let total = crate::opencode::count();
            report.insert("opencode".into(), Found { files: total.unwrap_or(0), listed: rows.len(), empty: 0, failed: total.is_none().then(|| crate::opencode::db_path().to_string_lossy().into_owned()).into_iter().collect() });
        }
        for row in rows {
            let mut groups = vec!["opencode".to_string()];
            if matches!(row.provider.as_str(), "openrouter" | "nvidia") {
                groups.push(row.provider.clone());
            }
            out.push(Session {
                id: format!("opencode:s:{}", row.id),
                provider: "opencode".into(),
                groups,
                via: "",
                context: row.context,
                title: if row.title.is_empty() { l10n("Untitled", "Без названия").into() } else { row.title },
                project: project_name(&row.cwd),
                cwd: row.cwd,
                model: if row.model.is_empty() { String::new() } else { format!("{}/{}", row.provider, row.model) },
                modified: row.modified,
                state: if row.busy && now - row.modified < 600 { "busy" } else { "done" },
                subagent: row.subagent,
                live: row.busy && now - row.modified < 600,
                path: crate::opencode::db_path(),
                format: Format::OpenCode,
                window: 0,
                window_from: "",
                size: 0,
            });
        }
        // logs that do not name the window get it from the model
        for s in out.iter_mut().filter(|s| s.window == 0) {
            if let Some((window, from)) = crate::catalog::window(&s.model) {
                // more in the context than the table allows: a long-context version answered
                s.window = window.max(if s.context > window { 1_000_000 } else { 0 });
                s.window_from = from;
            }
        }
        // the user's own model-based providers add a filter, not a new source
        for p in crate::settings::load().providers.iter().filter(|p| p.kind == "model") {
            let needle = p.value.to_lowercase();
            for s in out.iter_mut().filter(|s| s.model.to_lowercase().contains(&needle)) {
                s.groups.push(p.id.clone());
            }
        }
        *self.report.lock().unwrap() = report;
        out.sort_by(|a, b| b.modified.cmp(&a.modified));
        *self.index.lock().unwrap() = out.iter().map(|s| (s.id.clone(), s.clone())).collect();
        out
    }

    pub fn session(&self, id: &str) -> Result<Session, String> {
        self.index.lock().unwrap().get(id).cloned().ok_or_else(|| l10n("Session not found", "Сессия не найдена").into())
    }

    /// `after` = follow new lines; otherwise the page that ends at `before` (or at the end of file).
    pub fn chat(&self, id: &str, before: Option<u64>, after: Option<u64>) -> Result<Page, String> {
        let mut s = self.session(id)?;
        if s.format == Format::OpenCode {
            let raw = s.id.rsplit(':').next().unwrap_or("");
            let (messages, start, end) = crate::opencode::chat(raw, before)?;
            // a growing answer changes in place, so any change replaces the newest page
            if after == Some(end) {
                return Ok(Page { messages: Vec::new(), start, end, reset: false });
            }
            return Ok(Page { messages, start, end, reset: true });
        }
        s.size = fs::metadata(&s.path).map_err(|e| e.to_string())?.len();
        let mut src = self.bytes(&s).map_err(|e| tr!("Cannot read: {e}", "Не читается: {e}"))?;
        if s.format == Format::WorkerLog {
            // worker logs are small and re-read whole
            let size = src.len();
            if after == Some(size) {
                return Ok(Page { messages: Vec::new(), start: 0, end: size, reset: false });
            }
            let text = String::from_utf8_lossy(&src.head(8_000_000).map_err(|e| e.to_string())?).into_owned();
            return Ok(Page { messages: parse::worker_log(&text).1, start: 0, end: size, reset: true });
        }
        let feed = if s.format == Format::Claude { parse::claude_line } else { parse::codex_line };
        let reset = after.is_some_and(|a| a > src.len());
        let chunk = match after.filter(|_| !reset) {
            Some(a) => src.after(a),
            None => {
                let end = before.unwrap_or(src.len());
                src.before(end)
            }
        }
        .map_err(|e| tr!("Cannot read: {e}", "Не читается: {e}"))?;
        let mut messages = Vec::new();
        lines(&chunk.data).for_each(|l| feed(&l, &mut messages));
        Ok(Page { messages, start: chunk.start, end: chunk.end, reset })
    }
}

#[derive(Serialize)]
pub struct Page {
    pub messages: Vec<Message>,
    pub start: u64,
    pub end: u64,
    /// true: replace what is on screen
    pub reset: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_names() {
        assert_eq!(project_name("C:\\Users\\a\\Documents\\OrjusWeb"), "OrjusWeb");
        assert_eq!(project_name("C:\\x\\scratch-workspaces\\y\\scratch-2026-01-01-ab"), "черновик 2026-01-01-ab");
        assert_eq!(project_name(""), "неизвестно");
    }

    /// Runs on the real files of this PC; prints counts only.
    #[test]
    #[ignore]
    fn real_data() {
        let store = Store::default();
        let t = std::time::Instant::now();
        let list = store.list(&|_| false);
        println!("sessions {} in {:?}", list.len(), t.elapsed());
        for (p, f) in store.report.lock().unwrap().iter() {
            println!("{p}: files {} listed {} empty {} failed {}", f.files, f.listed, f.empty, f.failed.len());
            assert_eq!(f.files, f.listed + f.empty + f.failed.len(), "every file is accounted for");
        }
        for p in ["claude", "claude2", "codex", "free", "opencode"] {
            let of: Vec<_> = list.iter().filter(|s| s.provider == p).collect();
            println!("{p}: {} (no model {}, untitled {})", of.len(), of.iter().filter(|s| s.model.is_empty()).count(), of.iter().filter(|s| s.title == "Без названия").count());
            let biggest = of.iter().max_by_key(|s| s.size);
            let packed = of.iter().find(|s| s.path.extension().is_some_and(|e| e == "zst"));
            let log = of.iter().find(|s| s.format == Format::WorkerLog);
            for s in [biggest, packed, log].into_iter().flatten() {
                let t = std::time::Instant::now();
                let page = store.chat(&s.id, None, None).unwrap();
                println!("  {} MB -> {} messages in {:?}", s.size / 1_000_000, page.messages.len(), t.elapsed());
            }
        }
        let t = std::time::Instant::now();
        store.list(&|_| false);
        println!("cached rescan {:?}", t.elapsed());
    }
}
