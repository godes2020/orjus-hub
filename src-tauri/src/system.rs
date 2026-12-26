//! Running processes, Codex limits, free gateway state.
use crate::lang::l10n;
use crate::parse;
use crate::sources::home;
use serde::Serialize;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

const NO_WINDOW: u32 = 0x0800_0000;

#[derive(Serialize)]
pub struct Proc {
    pub kind: &'static str,
    pub name: String,
    pub count: usize,
    pub memory_mb: u64,
}

pub fn snapshot() -> System {
    let mut sys = System::new();
    sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing().with_memory().with_cmd(UpdateKind::OnlyIfNotSet));
    sys
}

/// Which provider a process belongs to. Command lines are only matched, never returned.
fn classify(name: &str, cmd: &str) -> Option<(&'static str, &'static str)> {
    let name = name.to_ascii_lowercase();
    let cmd = cmd.to_ascii_lowercase();
    match name.as_str() {
        "claude.exe" if cmd.contains("windowsapps") || cmd.contains("anthropicclaude") => Some(("claude", l10n("Claude app", "Приложение Claude"))),
        "claude.exe" => Some(("claude", "Claude Code")),
        "codex.exe" => Some(("codex", "Codex")),
        "opencode.exe" | "opencode2.exe" => Some(("opencode", "OpenCode")),
        "chatgpt.exe" => Some(("codex", l10n("ChatGPT app", "Приложение ChatGPT"))),
        "node.exe" if cmd.contains("claude-code") => Some(("claude", "Claude Code (node)")),
        "node.exe" if cmd.contains("@openai") && cmd.contains("codex") => Some(("codex", "Codex (node)")),
        "python.exe" | "uvicorn.exe" | "uv.exe" if cmd.contains("uvicorn") && cmd.contains("server:app") => Some(("free", l10n("Free model gateway", "Шлюз бесплатных моделей"))),
        _ => None,
    }
}

pub fn processes() -> Vec<Proc> {
    let sys = snapshot();
    let mut out: Vec<Proc> = Vec::new();
    for p in sys.processes().values() {
        if p.thread_kind().is_some() {
            continue;
        }
        let cmd = p.cmd().iter().map(|a| a.to_string_lossy()).collect::<Vec<_>>().join(" ");
        let Some((kind, label)) = classify(&p.name().to_string_lossy(), &cmd) else { continue };
        let mb = p.memory() / 1_048_576;
        match out.iter_mut().find(|x| x.name == label) {
            Some(x) => {
                x.count += 1;
                x.memory_mb += mb;
            }
            None => out.push(Proc { kind, name: label.into(), count: 1, memory_mb: mb }),
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// Every model each program offers on this PC, with its numbers.
pub fn models() -> Value {
    use crate::catalog::Info;
    let cache = std::fs::read_to_string(crate::sources::home().join(".codex/models_cache.json")).unwrap_or_default();
    let codex: Vec<Info> = serde_json::from_str::<Value>(&cache)
        .ok()
        .and_then(|v| v["models"].as_array().cloned())
        .unwrap_or_default()
        .iter()
        .filter(|m| m["visibility"] == "list")
        .filter_map(|m| {
            let id = m["slug"].as_str()?;
            Some(Info {
                id: id.into(),
                name: m["display_name"].as_str().unwrap_or(id).into(),
                efforts: m["supported_reasoning_levels"].as_array()?.iter().filter_map(|e| e["effort"].as_str().map(String::from)).collect(),
                window: m["context_window"].as_u64().unwrap_or(0),
                ..Info::default()
            })
        })
        .collect();
    let mut opencode = crate::catalog::opencode();
    if opencode.is_empty() {
        // the service did not answer: names only
        let mut c = crate::send::cli("opencode", "opencode");
        opencode = c
            .arg("models")
            .stdin(std::process::Stdio::null())
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).lines().map(str::trim).filter(|l| l.contains('/') && crate::send::model_ok(l)).map(|l| Info { id: l.into(), name: l.into(), ..Info::default() }).collect())
            .unwrap_or_default();
    }
    // the gateway maps these names to its free tiers
    let free: Vec<Info> = [("sonnet", "Sonnet"), ("opus", "Opus"), ("haiku", "Haiku")].iter().map(|(id, name)| Info { id: (*id).into(), name: (*name).into(), ..Info::default() }).collect();
    json!({"claude": crate::catalog::claude(), "codex": codex, "opencode": opencode, "free": free})
}

pub fn no_signin() -> &'static str {
    crate::lang::l10n("No subscription sign-in in the terminal. Run: claude auth login", "Нет входа по подписке в терминале. Выполните: claude auth login")
}

/// `claude -p /usage` prints the plan's usage without spending tokens.
pub fn claude_usage(provider: &str) -> Result<Vec<parse::Limit>, String> {
    let mut c = crate::send::cli("claude", provider);
    c.args(["-p", "--no-session-persistence"]).current_dir(std::env::temp_dir());
    let mut child = c.spawn().map_err(|e| tr!("claude did not start: {e}", "claude не запустился: {e}"))?;
    if let Some(mut input) = child.stdin.take() {
        let _ = input.write_all(b"/usage\n");
    }
    let pid = child.id().to_string();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || tx.send(child.wait_with_output()));
    let out = rx.recv_timeout(Duration::from_secs(40)).map_err(|_| {
        let _ = Command::new("taskkill").args(["/T", "/F", "/PID", &pid]).creation_flags(NO_WINDOW).output();
        l10n("Claude did not answer", "Claude не ответил").to_string()
    })?;
    let text = String::from_utf8_lossy(&out.map_err(|e| e.to_string())?.stdout).into_owned();
    let limits = parse::claude_usage(&text);
    if limits.is_empty() {
        return Err(no_signin().into());
    }
    Ok(limits)
}

/// Ask Codex itself for its limits. Never touches auth files.
pub fn codex_limits() -> Result<Vec<parse::Limit>, String> {
    let mut child = Command::new("cmd")
        .args(["/d", "/c", "codex", "app-server"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(NO_WINDOW)
        .spawn()
        .map_err(|e| tr!("Codex did not start: {e}", "Codex не запустился: {e}"))?;
    let mut input = child.stdin.take().ok_or(l10n("no stdin", "нет ввода"))?;
    let output = child.stdout.take().ok_or(l10n("no stdout", "нет вывода"))?;
    let (tx, rx) = mpsc::channel::<Value>();
    std::thread::spawn(move || {
        for line in BufReader::new(output).lines().map_while(Result::ok) {
            if let Ok(v) = serde_json::from_str::<Value>(&line) {
                if tx.send(v).is_err() {
                    break;
                }
            }
        }
    });
    let mut send = |v: Value| writeln!(input, "{v}").and_then(|_| input.flush()).map_err(|e| e.to_string());
    let result = (|| {
        send(json!({"id":1,"method":"initialize","params":{"clientInfo":{"name":"orjus-hub","version":"0.1"}}}))?;
        loop {
            let v = rx.recv_timeout(Duration::from_secs(30)).map_err(|_| l10n("Codex did not answer", "Codex не ответил").to_string())?;
            match v["id"].as_i64() {
                Some(1) => {
                    send(json!({"method":"initialized"}))?;
                    send(json!({"id":2,"method":"account/rateLimits/read"}))?;
                }
                Some(2) => {
                    let limits = parse::codex_limits(&v);
                    return if limits.is_empty() { Err(l10n("Codex returned no limits", "Codex не вернул лимиты").into()) } else { Ok(limits) };
                }
                _ => {}
            }
        }
    })();
    // the .cmd shim starts node and codex.exe: end the whole tree we created
    let _ = Command::new("taskkill").args(["/T", "/F", "/PID", &child.id().to_string()]).creation_flags(NO_WINDOW).output();
    let _ = child.wait();
    result
}

fn freestats(args: &str) -> Result<String, String> {
    let script = home().join(".claude").join("freecc").join("freestats.ps1");
    if !script.is_file() {
        return Err(l10n("freestats.ps1 not found", "freestats.ps1 не найден").into());
    }
    let quoted = script.to_string_lossy().replace('\'', "''");
    let command = format!("[Console]::OutputEncoding=[Text.Encoding]::UTF8; & '{quoted}' {args}");
    let out = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", &command])
        .creation_flags(NO_WINDOW)
        .output()
        .map_err(|e| e.to_string())?;
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

pub fn free_status() -> Result<Value, String> {
    parse::free_status(&freestats("-Cmd status -Json")?).ok_or_else(|| l10n("freestats returned no JSON", "freestats не дал JSON").into())
}

pub fn free_history() -> Result<Vec<Value>, String> {
    Ok(parse::free_history(&freestats("-Cmd history -Count 50 -Json")?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn processes_are_classified() {
        assert_eq!(classify("claude.exe", "C:\\x\\claude.exe --resume").map(|x| x.1), Some("Claude Code"));
        assert_eq!(classify("python.exe", "python -m uvicorn server:app").map(|x| x.0), Some("free"));
        assert_eq!(classify("python.exe", "python other.py"), None);
    }

    /// Calls the real Codex and freestats.
    #[test]
    #[ignore]
    fn real_services() {
        println!("codex: {:?}", codex_limits());
        println!("claude2: {:?}", claude_usage("claude2"));
        let st = free_status().unwrap();
        println!("free up={} keys_removed={}", st["proxyUp"], st.get("keys").is_none());
        println!("history rows {}", free_history().unwrap().len());
        for p in processes() {
            println!("{} x{} {} MB", p.name, p.count, p.memory_mb);
        }
    }
}
