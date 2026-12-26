//! Continues a session through the provider's own CLI. The message goes in on stdin,
//! never on a command line; every argument is fixed or a checked UUID.
use crate::lang::l10n;
use crate::attachments;
use crate::limits;
use crate::mask::mask;
use crate::settings;
use crate::sources::{claude_roots, home, Format, Session, Store};
use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

const NO_WINDOW: u32 = 0x0800_0000;
const GATEWAY_PORT: u16 = 8082;
const MAX_MESSAGE: usize = 100_000;
const WRITE_TOOLS: &str = "Read,Grep,Glob,Edit,Write,Bash";
const READ_TOOLS: &str = "Read,Grep,Glob";

#[derive(Serialize, Clone, Default, Debug)]
pub struct Job {
    pub running: bool,
    pub error: String,
    /// id of the session that receives the answer, empty until the program names it
    pub session: String,
    #[serde(skip)]
    pid: u32,
}

#[derive(Default, Clone)]
pub struct Jobs(Arc<Mutex<HashMap<String, Job>>>);

#[derive(Debug, PartialEq)]
pub struct Plan {
    pub program: &'static str,
    pub args: Vec<String>,
    /// empty when the program picks the id itself
    pub target: String,
}

pub fn is_uuid(s: &str) -> bool {
    s.len() == 36 && s.char_indices().all(|(i, c)| if matches!(i, 8 | 13 | 18 | 23) { c == '-' } else { c.is_ascii_hexdigit() })
}

fn opencode_id(s: &str) -> bool {
    s.strip_prefix("ses_").is_some_and(|r| !r.is_empty() && r.len() < 60 && r.chars().all(|c| c.is_ascii_alphanumeric()))
}

/// The model name goes on a command line, so only plain characters pass.
pub fn model_ok(m: &str) -> bool {
    m.len() <= 100 && m.chars().all(|c| c.is_ascii_alphanumeric() || "._:/-[]#".contains(c)) && !m.starts_with('-')
}

/// Which model answers and how hard it thinks; empty means "leave as it is".
#[derive(Default, Clone, Debug)]
pub struct Tune {
    pub model: String,
    pub effort: String,
}

impl Tune {
    fn check(&self) -> Result<(), String> {
        if !model_ok(&self.model) {
            return Err(l10n("The model name has characters that are not allowed", "В названии модели есть недопустимые знаки").into());
        }
        if !matches!(self.effort.as_str(), "" | "minimal" | "low" | "medium" | "high" | "xhigh" | "max" | "ultra" | "persistent" | "none") {
            return Err(l10n("Unknown thinking level", "Неизвестный уровень размышления").into());
        }
        Ok(())
    }

    fn args(&self, format: Format) -> Vec<String> {
        let mut out = Vec::new();
        match format {
            Format::Claude => {
                if !self.model.is_empty() {
                    out.extend(strs(&["--model", &self.model]));
                }
                if !self.effort.is_empty() {
                    out.extend(strs(&["--effort", &self.effort]));
                }
            }
            Format::Codex => {
                if !self.model.is_empty() {
                    out.extend(strs(&["-m", &self.model]));
                }
                if !self.effort.is_empty() {
                    out.extend(["-c".to_string(), format!("model_reasoning_effort={}", self.effort)]);
                }
            }
            // OpenCode spells the level as part of the model name
            Format::OpenCode if !self.model.is_empty() => {
                let model = self.model.split('#').next().unwrap_or("");
                let full = if self.effort.is_empty() { self.model.clone() } else { format!("{model}#{}", self.effort) };
                out.extend(["-m".to_string(), full]);
            }
            _ => {}
        }
        out
    }
}

fn strs(a: &[&str]) -> Vec<String> {
    a.iter().map(|x| x.to_string()).collect()
}

/// Held by another program: a live process, or a file written just now by someone else.
/// `own`: the recent writes are from a send of ours that has finished.
fn elsewhere(s: &Session, own: bool) -> bool {
    s.live || (s.state != "done" && !own)
}

fn claude_args(provider: &str, write: bool) -> Vec<String> {
    let mode = if write { "acceptEdits" } else { "default" };
    let mut args = strs(&["--output-format", "json", "--permission-mode", mode]);
    if provider == "free" {
        args.extend(strs(&["--allowedTools", if write { WRITE_TOOLS } else { READ_TOOLS }]));
    }
    args
}

/// A new session. `uuid` is used where we may choose the id.
pub fn plan_new(provider: &str, format: Format, tune: &Tune, write: bool, uuid: &str) -> Result<Plan, String> {
    tune.check()?;
    let tuned = tune.args(format);
    Ok(match format {
        Format::Claude => {
            let mut args = strs(&["-p", "--session-id", uuid]);
            args.extend(claude_args(provider, write));
            if provider == "free" && tune.model.is_empty() {
                args.extend(strs(&["--model", "sonnet"]));
            }
            args.extend(tuned);
            Plan { program: "claude", args, target: format!("{provider}:s:{uuid}") }
        }
        Format::Codex => {
            let sandbox = if write { "sandbox_mode=workspace-write" } else { "sandbox_mode=read-only" };
            let mut args = strs(&["exec", "--skip-git-repo-check", "--json", "-c", sandbox]);
            args.extend(tuned);
            args.push("-".into());
            Plan { program: "codex", args, target: String::new() }
        }
        Format::OpenCode => {
            let mut args = strs(&["run", "--format", "json"]);
            args.extend(tuned);
            if write {
                args.push("--auto".into());
            }
            Plan { program: "opencode", args, target: String::new() }
        }
        Format::WorkerLog => return Err(l10n("A session cannot be started here", "Здесь нельзя начать сессию").into()),
    })
}

/// Decides what to run. `fork_id` is used when the session is open elsewhere.
pub fn plan(s: &Session, tune: &Tune, write: bool, own: bool, fork_id: &str) -> Result<Plan, String> {
    tune.check()?;
    if s.format == Format::WorkerLog {
        return Err(l10n("This is a one-off run without a saved session: it cannot be continued", "Это разовый запуск без сохранённой сессии: продолжить нельзя").into());
    }
    if s.subagent {
        return Err(l10n("You cannot write to a subagent", "Субагенту написать нельзя").into());
    }
    let stem = s.id.rsplit(':').next().unwrap_or("");
    if s.format == Format::OpenCode {
        if !opencode_id(stem) {
            return Err(l10n("The session has no usable id", "У сессии нет подходящего номера").into());
        }
        let mut args = strs(&["run", "--format", "json", "-s", stem]);
        args.extend(tune.args(Format::OpenCode));
        if elsewhere(s, own) {
            return Err(l10n("OpenCode is working in this session right now. Wait for it to finish.", "OpenCode сейчас работает в этой сессии. Дождитесь конца.").into());
        }
        if write {
            args.push("--auto".into());
        }
        return Ok(Plan { program: "opencode", args, target: s.id.clone() });
    }
    // rollout-<date>-<uuid> for Codex, <uuid> for Claude
    let id = stem.get(stem.len().saturating_sub(36)..).unwrap_or("");
    if !is_uuid(id) {
        return Err(l10n("The session has no usable id", "У сессии нет подходящего номера").into());
    }
    if s.format == Format::Codex {
        if elsewhere(s, own) {
            return Err(l10n("Codex is working in this session right now. Wait for it to finish.", "Codex сейчас работает в этой сессии. Дождитесь конца.").into());
        }
        let sandbox = if write { "sandbox_mode=workspace-write" } else { "sandbox_mode=read-only" };
        let mut args = strs(&["exec", "resume", "--skip-git-repo-check", "--json", "-c", sandbox]);
        args.extend(tune.args(Format::Codex));
        args.extend(strs(&[id, "-"]));
        return Ok(Plan { program: "codex", args, target: s.id.clone() });
    }
    let mut args = strs(&["-p", "--resume", id]);
    args.extend(claude_args(&s.provider, write));
    if s.provider == "free" && tune.model.is_empty() {
        args.extend(strs(&["--model", "sonnet"]));
    }
    args.extend(tune.args(Format::Claude));
    let mut target = s.id.clone();
    if elsewhere(s, own) {
        // open in another program: writing into it would split the history
        args.extend(strs(&["--fork-session", "--session-id", fork_id]));
        target = format!("{}:s:{fork_id}", s.provider);
    }
    Ok(Plan { program: "claude", args, target })
}

/// What went wrong, from the CLI's own output.
fn failure(ok: bool, stdout: &str, stderr: &str) -> String {
    let result = serde_json::from_str::<Value>(stdout.trim()).ok();
    let said = result.as_ref().filter(|v| v["is_error"].as_bool() == Some(true)).and_then(|v| v["result"].as_str());
    let event = stdout.lines().rev().filter_map(|l| serde_json::from_str::<Value>(l).ok()).find_map(|v| v["message"].as_str().or(v["error"]["message"].as_str()).map(str::to_string));
    if ok && said.is_none() {
        return String::new();
    }
    let text = said.map(str::to_string).or(event).unwrap_or_else(|| stderr.trim().lines().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n"));
    let text = if text.is_empty() { l10n("The program failed without explanation", "Программа завершилась с ошибкой без объяснения").to_string() } else { text };
    mask(&text.chars().take(600).collect::<String>())
}

/// Adds the user's attached files to a plan. Returns the text to send.
/// Images go through the program's own flag; everything else is named by path.
fn attach(plan: &mut Plan, files: &[PathBuf], text: String) -> String {
    if files.is_empty() {
        return text;
    }
    let is_image = |p: &&PathBuf| p.extension().and_then(|e| e.to_str()).is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp"));
    match plan.program {
        "claude" => plan.args.push(format!("--add-dir={}", attachments::dir().display())),
        // Codex reads the message from stdin, so "-" must stay the last argument
        "codex" => {
            let at = plan.args.iter().position(|a| is_uuid(a)).unwrap_or(plan.args.len().saturating_sub(1));
            let flags: Vec<String> = files.iter().filter(is_image).map(|p| format!("--image={}", p.display())).collect();
            plan.args.splice(at..at, flags);
        }
        "opencode" => plan.args.extend(files.iter().map(|p| format!("--file={}", p.display()))),
        _ => {}
    }
    let list: Vec<String> = files.iter().map(|p| p.display().to_string()).collect();
    tr!("{text}\n\nAttached files (open them at these paths):\n{}", "{text}\n\nПрикреплённые файлы (открой их по этим путям):\n{}", list.join("\n"))
}

/// A provider CLI with a clean environment and pipes.
pub fn cli(program: &str, provider: &str) -> Command {
    let mut c = Command::new("cmd");
    c.args(["/d", "/c", program]);
    // a parent Claude session must not leak its settings into the child
    for (key, _) in std::env::vars_os() {
        let k = key.to_string_lossy().to_ascii_uppercase();
        if k.starts_with("CLAUDE") || k.starts_with("ANTHROPIC") {
            c.env_remove(&key);
        }
    }
    if provider != "claude" {
        if program == "claude" {
            if let Some((_, root)) = claude_roots().into_iter().find(|(p, _)| p == provider) {
                c.env("CLAUDE_CONFIG_DIR", root);
            }
        } else if program == "codex" {
            if let Some(p) = settings::load().providers.into_iter().find(|p| p.id == provider && p.kind == "codex") {
                c.env("CODEX_HOME", p.value);
            }
        }
    }
    if provider == "free" {
        c.env("ANTHROPIC_BASE_URL", format!("http://localhost:{GATEWAY_PORT}")).env("ANTHROPIC_AUTH_TOKEN", "freecc");
    }
    c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).creation_flags(NO_WINDOW);
    c
}

fn gateway_up() -> bool {
    std::net::TcpStream::connect_timeout(&([127, 0, 0, 1], GATEWAY_PORT).into(), std::time::Duration::from_millis(500)).is_ok()
}

/// The id a program prints for the session it just made.
fn announced(line: &str) -> Option<String> {
    let v: Value = serde_json::from_str(line).ok()?;
    if let Some(id) = v["thread_id"].as_str().filter(|id| is_uuid(id)) {
        return Some(format!("codex:new:{id}"));
    }
    v["sessionID"].as_str().filter(|id| opencode_id(id)).map(|id| format!("opencode:s:{id}"))
}

fn check_text(text: &str) -> Result<String, String> {
    let text = text.trim();
    if text.is_empty() || text.len() > MAX_MESSAGE {
        return Err(l10n("The message is empty or too long", "Сообщение пустое или слишком длинное").into());
    }
    Ok(text.to_string())
}

/// The user's own thresholds come before anything is started.
fn check_limits(limits: &limits::Cache, provider: &str, context: u64) -> Result<(), String> {
    let all = settings::load().limits;
    let Some(t) = all.get(provider) else { return Ok(()) };
    let state = if t.session.is_some() || t.week.is_some() { limits.get(provider) } else { limits::State::default() };
    limits::refusal(t, &state, context).map_or(Ok(()), Err)
}

impl Jobs {
    pub fn all(&self) -> HashMap<String, Job> {
        self.0.lock().unwrap().clone()
    }

    pub fn stop(&self, key: &str) {
        if let Some(job) = self.0.lock().unwrap().get(key).filter(|j| j.running) {
            let _ = Command::new("taskkill").args(["/T", "/F", "/PID", &job.pid.to_string()]).creation_flags(NO_WINDOW).output();
        }
    }

    /// Continues a session. Returns the job key, which is the id of the receiving session.
    pub fn send(&self, store: &Store, limits: &limits::Cache, id: &str, text: &str, write: bool, tune: &Tune, files: &[String]) -> Result<String, String> {
        let text = check_text(text)?;
        let files = attachments::check(files)?;
        let session = store.session(id)?;
        check_limits(limits, &session.provider, session.context)?;
        // recent writes are ours if a finished job of ours points at this session
        let tail = id.get(id.len().saturating_sub(36)..).unwrap_or(id);
        let own = self.all().iter().any(|(key, j)| !j.running && (key == id || j.session.ends_with(tail)));
        let mut plan = plan(&session, tune, write, own, &uuid::Uuid::new_v4().to_string())?;
        let text = attach(&mut plan, &files, text);
        if self.all().get(id).is_some_and(|j| j.running) {
            return Err(l10n("The answer to the previous message is not ready yet", "Ответ на прошлое сообщение ещё не готов").into());
        }
        let key = plan.target.clone();
        self.start(plan, &session.provider, Path::new(&session.cwd), key, text)
    }

    /// Starts a new session in `cwd`.
    #[allow(clippy::too_many_arguments)]
    pub fn create(&self, limits: &limits::Cache, provider: &str, cwd: &str, tune: &Tune, text: &str, write: bool, files: &[String]) -> Result<String, String> {
        let text = check_text(text)?;
        let files = attachments::check(files)?;
        let custom = settings::load().providers.into_iter().find(|p| p.id == provider);
        let format = match provider {
            "codex" => Format::Codex,
            "opencode" => Format::OpenCode,
            _ if custom.as_ref().is_some_and(|p| p.kind == "codex") => Format::Codex,
            _ if claude_roots().iter().any(|(p, _)| p == provider) => Format::Claude,
            _ => return Err(l10n("A session cannot be started for this provider", "Для этого провайдера нельзя начать сессию").into()),
        };
        check_limits(limits, provider, 0)?;
        let uuid = uuid::Uuid::new_v4().to_string();
        let mut plan = plan_new(provider, format, tune, write, &uuid)?;
        let text = attach(&mut plan, &files, text);
        let key = if plan.target.is_empty() { format!("new:{uuid}") } else { plan.target.clone() };
        self.start(plan, provider, Path::new(cwd.trim()), key, text)
    }

    fn start(&self, plan: Plan, provider: &str, cwd: &Path, key: String, text: String) -> Result<String, String> {
        if !cwd.is_absolute() || !cwd.is_dir() || cwd.starts_with(home().join(".codex")) {
            return Err(l10n("Folder not found", "Папка не найдена").into());
        }
        if provider == "free" && !gateway_up() {
            return Err(l10n("The free model gateway is off. Run: freestats.ps1 -Cmd start", "Шлюз бесплатных моделей выключен. Запустите: freestats.ps1 -Cmd start").into());
        }
        // held until the job is registered, so two sends cannot start at once
        let mut jobs = self.0.lock().unwrap();
        if jobs.get(&key).is_some_and(|j| j.running) {
            return Err(l10n("The answer to the previous message is not ready yet", "Ответ на прошлое сообщение ещё не готов").into());
        }
        let mut command = cli(plan.program, provider);
        let mut child = command.args(&plan.args).current_dir(cwd).spawn().map_err(|e| tr!("{} did not start: {e}", "{} не запустился: {e}", plan.program))?;
        jobs.insert(key.clone(), Job { running: true, error: String::new(), session: plan.target, pid: child.id() });
        drop(jobs);

        let (map, job) = (self.0.clone(), key.clone());
        std::thread::spawn(move || {
            let mut input = child.stdin.take();
            let writer = std::thread::spawn(move || input.as_mut().map(|i| i.write_all(text.as_bytes())));
            let mut err_pipe = child.stderr.take();
            let errors = std::thread::spawn(move || {
                let mut bytes = Vec::new();
                if let Some(p) = err_pipe.as_mut() {
                    let _ = p.read_to_end(&mut bytes);
                }
                String::from_utf8_lossy(&bytes).into_owned()
            });
            let mut out = String::new();
            if let Some(p) = child.stdout.take() {
                for line in BufReader::new(p).split(b'\n').map_while(Result::ok) {
                    let line = String::from_utf8_lossy(&line);
                    if let Some(id) = announced(&line) {
                        if let Some(j) = map.lock().unwrap().get_mut(&job).filter(|j| j.session.is_empty()) {
                            j.session = id;
                        }
                    }
                    out.push_str(&line);
                    out.push('\n');
                }
            }
            let ok = child.wait().map(|s| s.success()).unwrap_or(false);
            let _ = writer.join();
            let error = failure(ok, &out, &errors.join().unwrap_or_default());
            if let Some(j) = map.lock().unwrap().get_mut(&job) {
                j.running = false;
                j.error = error;
            }
        });
        Ok(key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "01a297ea-6f44-7cf0-8bd1-71026189c612";

    fn session(provider: &str, format: Format, state: &'static str) -> Session {
        Session {
            id: format!("{provider}:s:{}{ID}", if format == Format::Codex { "rollout-2026-12-21T10-24-13-" } else { "" }),
            provider: provider.into(),
            state,
            live: state == "open",
            format,
            ..Default::default()
        }
    }

    #[test]
    fn finished_session_is_continued_open_one_is_forked() {
        let done = plan(&session("claude", Format::Claude, "done"), &Tune::default(), false, false, "f").unwrap();
        assert!(done.args.windows(2).any(|w| w == ["--resume", ID]));
        assert!(!done.args.contains(&"--fork-session".into()) && done.args.contains(&"default".into()));
        let live = plan(&session("claude2", Format::Claude, "open"), &Tune::default(), true, false, "f").unwrap();
        assert!(live.args.contains(&"--fork-session".into()) && live.args.contains(&"acceptEdits".into()));
        assert_eq!(live.target, "claude2:s:f");
        // our own finished answer is not "somebody else"
        let mine = plan(&session("claude", Format::Claude, "busy"), &Tune::default(), false, true, "f").unwrap();
        assert!(!mine.args.contains(&"--fork-session".into()));
        assert!(!live.args.iter().any(|a| a.contains("dangerously") || a.contains("bypass")));
    }

    #[test]
    fn codex_and_refusals() {
        let c = plan(&session("codex", Format::Codex, "done"), &Tune::default(), false, false, "f").unwrap();
        assert_eq!((c.program, c.args[c.args.len() - 2].as_str(), c.args.last().unwrap().as_str()), ("codex", ID, "-"));
        assert!(c.args.contains(&"sandbox_mode=read-only".into()));
        assert!(plan(&session("codex", Format::Codex, "busy"), &Tune::default(), false, false, "f").is_err());
        assert!(plan(&session("codex", Format::WorkerLog, "done"), &Tune::default(), false, false, "f").is_err());
        let mut bad = session("claude", Format::Claude, "done");
        bad.id = "claude:s:x & calc".into();
        assert!(plan(&bad, &Tune::default(), false, false, "f").is_err());
    }

    #[test]
    fn new_sessions_and_model_names() {
        let c = plan_new("claude", Format::Claude, &Tune { model: "haiku".into(), effort: "low".into() }, false, "u").unwrap();
        assert_eq!(c.target, "claude:s:u");
        assert!(c.args.windows(2).any(|w| w == ["--model", "haiku"]) && c.args.windows(2).any(|w| w == ["--effort", "low"]));
        assert!(Tune { model: String::new(), effort: "x & y".into() }.check().is_err());
        assert!(plan_new("opencode", Format::OpenCode, &Tune { model: "openrouter/x:free".into(), effort: "high".into() }, true, "u").unwrap().args.contains(&"--auto".into()));
        for bad in ["a & calc", "x|y", "-c", "a b", "%PATH%", "a^b", "a\"b"] {
            assert!(plan_new("codex", Format::Codex, &Tune { model: bad.into(), effort: String::new() }, false, "u").is_err(), "{bad}");
        }
        assert_eq!(announced(&format!("{{\"type\":\"thread.started\",\"thread_id\":\"{ID}\"}}")), Some(format!("codex:new:{ID}")));
        assert_eq!(announced("{\"sessionID\":\"ses_abc1\"}"), Some("opencode:s:ses_abc1".into()));
    }

    #[test]
    fn attachments_keep_stdin_marker_last() {
        let mut p = plan(&session("codex", Format::Codex, "done"), &Tune::default(), false, false, "f").unwrap();
        let text = attach(&mut p, &[PathBuf::from("C:/x/a.png"), PathBuf::from("C:/x/b.mp4")], "hi".into());
        assert_eq!(p.args.last().map(String::as_str), Some("-"));
        assert_eq!(p.args.iter().filter(|a| a.starts_with("--image=")).count(), 1);
        assert!(text.contains("b.mp4"));
    }

    #[test]
    fn errors_are_reported_and_masked() {
        assert_eq!(failure(true, "{\"is_error\":false,\"result\":\"ok\"}", ""), "");
        assert_eq!(failure(true, "{\"is_error\":true,\"result\":\"limit\"}", ""), "limit");
        assert_eq!(failure(false, "", "a\nboom"), "a\nboom");
        assert!(failure(false, "", &format!("bad key sk-{}", "a".repeat(30))).contains("hidden"));
    }
}
