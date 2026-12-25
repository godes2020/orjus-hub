//! Pure parsers for every source format. No file access here.
use crate::lang::l10n;
use crate::mask::mask;
use serde::Serialize;
use serde_json::Value;

const TEXT_LIMIT: usize = 60_000;
const TOOL_LIMIT: usize = 6_000;

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Message {
    /// "user", "assistant", "tool", "result", "thinking", "note"
    pub role: &'static str,
    pub text: String,
    pub name: String,
    pub model: String,
    pub ts: String,
}

#[derive(Default, Debug, Clone)]
pub struct Meta {
    /// the file could not be read
    pub failed: bool,
    pub id: String,
    pub title: String,
    pub custom_title: String,
    pub cwd: String,
    pub model: String,
    pub started: String,
    pub last: String,
    pub sidechain: bool,
    /// "app", "terminal", "background" or empty when the log does not say
    pub via: &'static str,
    /// tokens in the context after the last answer
    pub context: u64,
    /// context window, 0 when the log does not say
    pub window: u64,
}

/// Cut to `max` characters, then mask. Cutting first keeps masking cheap on huge outputs.
pub fn clean(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        None => mask(text),
        Some((at, _)) => tr!("{}\n… cut, {} KB in total", "{}\n… обрезано, всего {} КБ", mask(&text[..at]), text.len() / 1024),
    }
}

fn s<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("")
}

/// One line, short, for list titles. Service wrappers like <system-reminder> give no title.
pub fn title_from(text: &str) -> String {
    let t = text.trim();
    if t.is_empty() || t.starts_with('<') || t.starts_with("# AGENTS.md") || t.starts_with("Caveat:") {
        return String::new();
    }
    let line: String = t.split_whitespace().take(24).collect::<Vec<_>>().join(" ");
    let masked = mask(&line);
    match masked.char_indices().nth(90) {
        Some((at, _)) => format!("{}…", &masked[..at]),
        None => masked,
    }
}

pub fn msg(role: &'static str, text: &str, name: &str, model: &str, ts: &str) -> Message {
    let max = if matches!(role, "tool" | "result" | "thinking") { TOOL_LIMIT } else { TEXT_LIMIT };
    Message { role, text: clean(text, max), name: name.into(), model: model.into(), ts: ts.into() }
}

fn blocks_text(content: &Value) -> String {
    match content {
        Value::String(t) => t.clone(),
        Value::Array(a) => a
            .iter()
            .map(|b| match s(b, "type") {
                "text" | "input_text" | "output_text" => s(b, "text").to_string(),
                "image" | "input_image" => l10n("[image]", "[картинка]").to_string(),
                "tool_reference" => tr!("[tool {}]", "[инструмент {}]", s(b, "tool_name")),
                _ => String::new(),
            })
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

pub fn pretty(v: &Value) -> String {
    match v {
        Value::String(t) => t.clone(),
        Value::Object(o) => o
            .iter()
            .map(|(k, v)| match v {
                Value::String(t) => format!("{k}: {t}"),
                other => format!("{k}: {other}"),
            })
            .collect::<Vec<_>>()
            .join("\n"),
        other => other.to_string(),
    }
}

/// Claude Code transcript line (main account, second account, free gateway worker).
pub fn claude_line(line: &str, out: &mut Vec<Message>) {
    let Ok(v) = serde_json::from_str::<Value>(line) else { return };
    let kind = s(&v, "type");
    if v.get("isSidechain").and_then(Value::as_bool) == Some(true) || v.get("isMeta").and_then(Value::as_bool) == Some(true) {
        return;
    }
    let ts = s(&v, "timestamp");
    if kind == "system" && s(&v, "subtype") == "compact_boundary" {
        out.push(msg("note", l10n("Context compacted", "Контекст сжат"), "", "", ts));
        return;
    }
    if kind != "user" && kind != "assistant" {
        return;
    }
    let Some(message) = v.get("message") else { return };
    let model = s(message, "model");
    let Some(content) = message.get("content") else { return };
    if v.get("isCompactSummary").and_then(Value::as_bool) == Some(true) {
        out.push(msg("thinking", &blocks_text(content), l10n("Summary after compaction", "Сводка после сжатия"), "", ts));
        return;
    }
    let role: &'static str = if kind == "user" { "user" } else { "assistant" };
    let blocks = match content {
        Value::String(t) => {
            push_text(out, role, t, model, ts);
            return;
        }
        Value::Array(a) => a,
        _ => return,
    };
    for b in blocks {
        match s(b, "type") {
            "text" => push_text(out, role, s(b, "text"), model, ts),
            "image" => out.push(msg(role, l10n("[image]", "[картинка]"), "", model, ts)),
            "thinking" if !s(b, "thinking").is_empty() => out.push(msg("thinking", s(b, "thinking"), l10n("Thinking", "Размышления"), model, ts)),
            "tool_use" => out.push(msg("tool", &b.get("input").map(pretty).unwrap_or_default(), s(b, "name"), model, ts)),
            "tool_result" => {
                let failed = b.get("is_error").and_then(Value::as_bool) == Some(true);
                let text = b.get("content").map(blocks_text).unwrap_or_default();
                out.push(msg("result", &text, if failed { l10n("Error", "Ошибка") } else { l10n("Result", "Результат") }, "", ts));
            }
            _ => {}
        }
    }
}

/// Text written by the harness inside a user turn is folded, not shown as the user's words.
fn push_text(out: &mut Vec<Message>, role: &'static str, text: &str, model: &str, ts: &str) {
    let t = text.trim();
    if t.is_empty() {
        return;
    }
    let service = ["<system-reminder>", "<task-notification>", "<local-command", "<command-name>", "<side-sessions-event>", "<ci-monitor-event>", "<environment_context>", "<user_instructions>", "# AGENTS.md"];
    if role == "user" && service.iter().any(|p| t.starts_with(p)) {
        out.push(msg("thinking", t, l10n("Service message", "Служебное сообщение"), "", ts));
    } else {
        out.push(msg(role, t, "", model, ts));
    }
}

pub fn claude_meta(line: &str, m: &mut Meta) {
    let Ok(v) = serde_json::from_str::<Value>(line) else { return };
    let kind = s(&v, "type");
    if kind == "custom-title" {
        m.custom_title = title_from(s(&v, "customTitle"));
        return;
    }
    if kind == "ai-title" && m.custom_title.is_empty() {
        m.custom_title = title_from(s(&v, "aiTitle"));
        return;
    }
    if kind != "user" && kind != "assistant" {
        return;
    }
    let ts = s(&v, "timestamp");
    if !ts.is_empty() {
        if m.started.is_empty() {
            m.started = ts.into();
        }
        m.last = ts.into();
    }
    if m.cwd.is_empty() {
        m.cwd = s(&v, "cwd").into();
    }
    match s(&v, "entrypoint") {
        "claude-desktop" => m.via = "app",
        "cli" => m.via = "terminal",
        "" => {}
        _ => m.via = "background",
    }
    let Some(message) = v.get("message") else { return };
    if let Some(u) = message.get("usage").filter(|_| v.get("isSidechain").and_then(Value::as_bool) != Some(true)) {
        let total: u64 = ["input_tokens", "cache_read_input_tokens", "cache_creation_input_tokens", "output_tokens"].iter().filter_map(|k| u[*k].as_u64()).sum();
        if total > 0 {
            m.context = total;
        }
    }
    let model = s(message, "model");
    if !model.is_empty() && model != "<synthetic>" {
        m.model = model.into();
    }
    if m.title.is_empty() && kind == "user" && v.get("isMeta").and_then(Value::as_bool) != Some(true) {
        match message.get("content") {
            Some(Value::String(t)) => m.title = title_from(t),
            Some(Value::Array(a)) => {
                m.title = a.iter().filter(|b| s(b, "type") == "text").map(|b| title_from(s(b, "text"))).find(|t| !t.is_empty()).unwrap_or_default()
            }
            _ => {}
        }
    }
}

/// Codex rollout line.
pub fn codex_line(line: &str, out: &mut Vec<Message>) {
    let Ok(v) = serde_json::from_str::<Value>(line) else { return };
    let ts = s(&v, "timestamp");
    let Some(p) = v.get("payload") else { return };
    match s(&v, "type") {
        "response_item" => match s(p, "type") {
            "message" => {
                let role = match s(p, "role") {
                    "user" => "user",
                    "assistant" => "assistant",
                    _ => return,
                };
                for b in p.get("content").and_then(Value::as_array).into_iter().flatten() {
                    let text = match s(b, "type") {
                        "input_image" => l10n("[image]", "[картинка]"),
                        _ => s(b, "text"),
                    };
                    push_text(out, role, text, "", ts);
                }
            }
            "reasoning" => {
                let text = p.get("summary").map(blocks_like).unwrap_or_default();
                if !text.is_empty() {
                    out.push(msg("thinking", &text, l10n("Thinking", "Размышления"), "", ts));
                }
            }
            "function_call" => out.push(msg("tool", s(p, "arguments"), s(p, "name"), "", ts)),
            "custom_tool_call" => out.push(msg("tool", s(p, "input"), s(p, "name"), "", ts)),
            "local_shell_call" => out.push(msg("tool", &p.get("action").map(pretty).unwrap_or_default(), "shell", "", ts)),
            "web_search_call" => out.push(msg("tool", &p.get("action").map(pretty).unwrap_or_default(), "web_search", "", ts)),
            "function_call_output" | "custom_tool_call_output" => {
                let text = p.get("output").map(blocks_text).unwrap_or_default();
                out.push(msg("result", &text, l10n("Result", "Результат"), "", ts));
            }
            _ => {}
        },
        "compacted" => out.push(msg("note", l10n("Context compacted", "Контекст сжат"), "", "", ts)),
        "event_msg" if s(p, "type") == "turn_aborted" => out.push(msg("note", l10n("Turn interrupted", "Ход прерван"), "", "", ts)),
        "event_msg" if s(p, "type") == "error" => out.push(msg("note", s(p, "message"), "", "", ts)),
        _ => {}
    }
}

fn blocks_like(v: &Value) -> String {
    v.as_array().map(|a| a.iter().map(|b| s(b, "text")).collect::<Vec<_>>().join("\n")).unwrap_or_default()
}

pub fn codex_meta(line: &str, m: &mut Meta) {
    let Ok(v) = serde_json::from_str::<Value>(line) else { return };
    let ts = s(&v, "timestamp");
    if !ts.is_empty() {
        if m.started.is_empty() {
            m.started = ts.into();
        }
        m.last = ts.into();
    }
    let Some(p) = v.get("payload") else { return };
    match s(&v, "type") {
        "session_meta" => {
            if m.id.is_empty() {
                m.id = s(p, "id").into();
                m.cwd = s(p, "cwd").into();
                m.sidechain = p.get("source").and_then(|x| x.get("subagent")).is_some() || s(p, "thread_source") == "subagent";
                let origin = s(p, "originator").to_ascii_lowercase();
                m.via = if origin.contains("desktop") || origin.contains("vscode") {
                    "app"
                } else if origin.contains("exec") {
                    "background"
                } else if origin.is_empty() {
                    ""
                } else {
                    "terminal"
                };
            }
        }
        "event_msg" if s(p, "type") == "token_count" => {
            if let Some(info) = p.get("info") {
                m.context = info["last_token_usage"]["total_tokens"].as_u64().unwrap_or(m.context);
                m.window = info["model_context_window"].as_u64().unwrap_or(m.window);
            }
        }
        "turn_context" => {
            if !s(p, "model").is_empty() {
                m.model = s(p, "model").into();
            }
            if m.cwd.is_empty() {
                m.cwd = s(p, "cwd").into();
            }
        }
        "response_item" if m.title.is_empty() && s(p, "type") == "message" && s(p, "role") == "user" => {
            m.title = p.get("content").and_then(Value::as_array).into_iter().flatten().map(|b| title_from(s(b, "text"))).find(|t| !t.is_empty()).unwrap_or_default();
        }
        _ => {}
    }
}

/// Plain-text log of an `--ephemeral` Codex run (codex-worker skill).
pub fn worker_log(text: &str) -> (Meta, Vec<Message>) {
    let mut m = Meta::default();
    let mut out = Vec::new();
    let mut lines = text.lines();
    for line in lines.by_ref() {
        if let Some(v) = line.strip_prefix("workdir: ") {
            m.cwd = v.trim().into();
        } else if let Some(v) = line.strip_prefix("model: ") {
            m.model = v.trim().into();
        } else if let Some(v) = line.strip_prefix("session id: ") {
            m.id = v.trim().into();
        } else if line == "user" {
            break;
        }
    }
    let mut role: &'static str = "user";
    let mut name = "";
    let mut block = String::new();
    let flush = |out: &mut Vec<Message>, role: &'static str, name: &str, block: &mut String| {
        if !block.trim().is_empty() {
            out.push(msg(role, block.trim_end(), name, "", ""));
        }
        block.clear();
    };
    for line in lines {
        let next = match line {
            "user" => Some(("user", "")),
            "codex" => Some(("assistant", "")),
            "exec" => Some(("tool", "exec")),
            "thinking" => Some(("thinking", l10n("Thinking", "Размышления"))),
            "tokens used" => Some(("note", l10n("Tokens spent", "Токенов потрачено"))),
            _ => None,
        };
        match next {
            Some((r, n)) => {
                flush(&mut out, role, name, &mut block);
                (role, name) = (r, n);
            }
            None => {
                if role == "note" && block.is_empty() {
                    block.push_str(l10n("Tokens spent: ", "Токенов потрачено: "));
                }
                block.push_str(line);
                block.push('\n');
                if role == "note" {
                    flush(&mut out, role, name, &mut block);
                    role = "assistant";
                }
            }
        }
    }
    flush(&mut out, role, name, &mut block);
    m.title = out.iter().find(|x| x.role == "user").map(|x| title_from(&x.text)).unwrap_or_default();
    (m, out)
}

/// Text of `claude -p /usage` for a subscription account.
pub fn claude_usage(text: &str) -> Vec<Limit> {
    text.lines()
        .filter_map(|line| {
            let line = line.trim();
            let (id, name) = if line.starts_with("Current session:") {
                ("session", l10n("5 hours", "5 часов").to_string())
            } else if let Some(rest) = line.strip_prefix("Current week (") {
                let which = rest.split(')').next().unwrap_or("");
                if which == "all models" {
                    ("week", l10n("Week", "Неделя").to_string())
                } else {
                    ("model", tr!("Week, {which}", "Неделя, {which}"))
                }
            } else {
                return None;
            };
            let used = line.split(':').nth(1)?.split('%').next()?.trim().parse().ok()?;
            let reset = line.split("resets ").nth(1).map(str::to_string).unwrap_or_default();
            Some(Limit { id, name, used_percent: used, resets_at: None, reset })
        })
        .collect()
}

/// `codex app-server` reply to account/rateLimits/read.
#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Limit {
    /// "session" (5 hours), "week" or "model"
    pub id: &'static str,
    pub name: String,
    pub used_percent: f64,
    /// unix seconds, when the source gives a number
    pub resets_at: Option<i64>,
    /// the source's own words, when it gives only those
    pub reset: String,
}

pub fn codex_limits(reply: &Value) -> Vec<Limit> {
    let Some(r) = reply.get("result").and_then(|r| r.get("rateLimits")) else { return Vec::new() };
    ["primary", "secondary"]
        .iter()
        .zip([("session", l10n("5 hours", "5 часов")), ("week", l10n("Week", "Неделя"))])
        .filter_map(|(key, (id, name))| {
            let w = r.get(*key)?;
            Some(Limit {
                id,
                name: name.to_string(),
                used_percent: w.get("usedPercent")?.as_f64()?,
                resets_at: w.get("resetsAt").and_then(Value::as_i64),
                reset: String::new(),
            })
        })
        .collect()
}

/// `freestats.ps1 -Cmd status -Json`, without the key fields.
pub fn free_status(text: &str) -> Option<Value> {
    let mut v: Value = serde_json::from_str(text.trim_start_matches('\u{feff}').trim()).ok()?;
    let o = v.as_object_mut()?;
    o.remove("keys");
    if let Some(or) = o.get_mut("openRouter").and_then(Value::as_object_mut) {
        or.retain(|k, _| matches!(k.as_str(), "usage" | "usage_daily" | "usage_weekly" | "usage_monthly" | "limit" | "limit_remaining" | "is_free_tier" | "error"));
    }
    mask_value(&mut v);
    Some(v)
}

/// `freestats.ps1 -Cmd history -Json`: one object or an array.
pub fn free_history(text: &str) -> Vec<Value> {
    let parsed: Value = serde_json::from_str(text.trim_start_matches('\u{feff}').trim()).unwrap_or(Value::Null);
    let mut rows = match parsed {
        Value::Array(a) => a,
        Value::Object(o) => vec![Value::Object(o)],
        _ => Vec::new(),
    };
    rows.iter_mut().for_each(mask_value);
    rows
}

pub fn mask_value(v: &mut Value) {
    match v {
        Value::String(t) => *t = mask(t),
        Value::Array(a) => a.iter_mut().for_each(mask_value),
        Value::Object(o) => o.values_mut().for_each(mask_value),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn claude(v: Value) -> Vec<Message> {
        let mut out = Vec::new();
        claude_line(&v.to_string(), &mut out);
        out
    }

    #[test]
    fn claude_messages_tools_and_service_text() {
        let a = claude(json!({"type":"assistant","timestamp":"t","message":{"model":"claude-x","content":[
            {"type":"text","text":"Привет"},{"type":"tool_use","name":"Bash","input":{"command":"ls"}}]}}));
        assert_eq!((a[0].role, a[0].text.as_str(), a[0].model.as_str()), ("assistant", "Привет", "claude-x"));
        assert_eq!((a[1].role, a[1].name.as_str(), a[1].text.as_str()), ("tool", "Bash", "command: ls"));
        let r = claude(json!({"type":"user","message":{"content":[{"type":"tool_result","is_error":true,"content":"boom"}]}}));
        assert_eq!((r[0].role, r[0].name.as_str()), ("result", "Ошибка"));
        let service = claude(json!({"type":"user","message":{"content":"<system-reminder>x</system-reminder>"}}));
        assert_eq!(service[0].role, "thinking");
        assert!(claude(json!({"type":"user","isSidechain":true,"message":{"content":"sub"}})).is_empty());
        assert!(claude(json!({"type":"attachment"})).is_empty());
        let mut none = Vec::new();
        claude_line("{broken", &mut none);
        assert!(none.is_empty());
    }

    #[test]
    fn claude_metadata_prefers_custom_title() {
        let mut m = Meta::default();
        for v in [
            json!({"type":"user","timestamp":"2026-01-01T00:00:00Z","cwd":"C:\\p","message":{"content":"Сделай приложение"}}),
            json!({"type":"assistant","timestamp":"2026-01-01T00:01:00Z","message":{"model":"claude-y","content":[]}}),
            json!({"type":"custom-title","customTitle":"Моё имя"}),
        ] {
            claude_meta(&v.to_string(), &mut m);
        }
        assert_eq!((m.title.as_str(), m.custom_title.as_str(), m.model.as_str(), m.cwd.as_str()), ("Сделай приложение", "Моё имя", "claude-y", "C:\\p"));
        assert_eq!(m.last, "2026-01-01T00:01:00Z");
    }

    #[test]
    fn codex_rollout() {
        let lines = [
            json!({"timestamp":"t0","type":"session_meta","payload":{"id":"abc","cwd":"C:\\c","source":"cli"}}),
            json!({"timestamp":"t1","type":"turn_context","payload":{"model":"gpt-z"}}),
            json!({"timestamp":"t2","type":"response_item","payload":{"type":"message","role":"developer","content":[{"type":"input_text","text":"правила"}]}}),
            json!({"timestamp":"t3","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"Почини вход"}]}}),
            json!({"timestamp":"t4","type":"response_item","payload":{"type":"custom_tool_call","name":"exec","input":"dir"}}),
            json!({"timestamp":"t5","type":"response_item","payload":{"type":"custom_tool_call_output","output":[{"type":"input_text","text":"ok"}]}}),
        ];
        let mut m = Meta::default();
        let mut out = Vec::new();
        for l in &lines {
            codex_meta(&l.to_string(), &mut m);
            codex_line(&l.to_string(), &mut out);
        }
        assert_eq!((m.id.as_str(), m.model.as_str(), m.title.as_str(), m.sidechain), ("abc", "gpt-z", "Почини вход", false));
        assert_eq!(out.iter().map(|x| x.role).collect::<Vec<_>>(), ["user", "tool", "result"]);
        assert_eq!(out[2].text, "ok");
    }

    #[test]
    fn codex_worker_log() {
        let (m, out) = worker_log("Reading...\n--------\nworkdir: C:\\w\nmodel: gpt-q\nsession id: s1\n--------\nuser\nЗадача номер один\ncodex\nГотово\nexec\nls\ntokens used\n1,234\nГотово\n");
        assert_eq!((m.id.as_str(), m.model.as_str(), m.cwd.as_str(), m.title.as_str()), ("s1", "gpt-q", "C:\\w", "Задача номер один"));
        assert_eq!(out.iter().map(|x| x.role).collect::<Vec<_>>(), ["user", "assistant", "tool", "note", "assistant"]);
    }

    #[test]
    fn limits_and_free_gateway() {
        let l = codex_limits(&json!({"id":2,"result":{"rateLimits":{"primary":{"usedPercent":12.0,"windowDurationMins":300,"resetsAt":100},"secondary":null}}}));
        assert_eq!(l, vec![Limit { id: "session", name: "5 часов".into(), used_percent: 12.0, resets_at: Some(100), reset: String::new() }]);
        let c = claude_usage("Current session: 61% used · 1h of 5h · resets Dec 26, 12am (X)\nCurrent week (all models): 17% used · resets Dec 31\nLast 24h · 9 requests\n  65%  Start fresh");
        assert_eq!(c.iter().map(|x| (x.id, x.used_percent)).collect::<Vec<_>>(), [("session", 61.0), ("week", 17.0)]);
        assert!(claude_usage("Estimated cost: $0").is_empty());
        assert!(codex_limits(&json!({"error":{}})).is_empty());
        let st = free_status("\u{feff}{\"proxyUp\":true,\"keys\":[{\"last4\":\"abcd\"}],\"openRouter\":{\"label\":\"x\",\"usage\":1}}").unwrap();
        assert!(st.get("keys").is_none() && st["openRouter"].get("label").is_none());
        assert_eq!(free_history("{\"ok\":true}").len(), 1);
        assert_eq!(free_history("[{\"ok\":true},{\"ok\":false}]").len(), 2);
    }

    #[test]
    fn long_output_is_cut_and_masked() {
        let key = format!("sk-{}", "x".repeat(30));
        let out = clean(&format!("{key} {}", "я".repeat(9000)), 6000);
        assert!(!out.contains(&key) && out.contains("обрезано"));
    }
}
