//! OpenCode keeps sessions in SQLite. Only the three session tables are ever queried:
//! the same file holds credentials.
use crate::lang::l10n;
use crate::parse::{self, Message};
use rusqlite::{Connection, OpenFlags};
use serde_json::Value;
use std::path::PathBuf;

pub struct Row {
    pub id: String,
    pub title: String,
    pub cwd: String,
    pub provider: String,
    pub model: String,
    pub modified: i64,
    pub busy: bool,
    pub subagent: bool,
    pub context: u64,
}

pub fn db_path() -> PathBuf {
    crate::sources::home().join(".local/share/opencode/opencode.db")
}

fn open() -> rusqlite::Result<Connection> {
    let c = Connection::open_with_flags(db_path(), OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    c.busy_timeout(std::time::Duration::from_millis(500))?;
    Ok(c)
}

fn json(text: Option<String>) -> Value {
    text.and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null)
}

/// Sessions in the database, archived ones not counted; None when it cannot be read.
pub fn count() -> Option<usize> {
    let c = open().ok()?;
    c.query_row("select count(*) from session_v2 where time_archived is null", [], |r| r.get::<_, i64>(0)).ok().map(|n| n as usize)
}

pub struct Spent {
    pub id: String,
    pub time: i64,
    pub provider: String,
    pub new: u64,
    pub cache: u64,
}

/// Tokens of every answer since `from` (seconds).
pub fn spent(from: i64) -> Vec<Spent> {
    if !db_path().is_file() {
        return Vec::new();
    }
    let run = || -> rusqlite::Result<Vec<Spent>> {
        let c = open()?;
        let mut q = c.prepare("select id, time_created, data from session_message where type = 'assistant' and time_created >= ?1")?;
        let rows = q.query_map([from * 1000], |r| {
            let data = json(r.get(2)?);
            let n = |v: &Value| v.as_u64().unwrap_or(0);
            let t = &data["tokens"];
            Ok(Spent {
                id: r.get(0)?,
                time: r.get::<_, i64>(1)? / 1000,
                provider: data["model"]["providerID"].as_str().unwrap_or("").into(),
                new: n(&t["input"]) + n(&t["output"]) + n(&t["reasoning"]) + n(&t["cache"]["write"]),
                cache: n(&t["cache"]["read"]),
            })
        })?;
        rows.collect()
    };
    run().unwrap_or_default()
}

pub fn list() -> Vec<Row> {
    if !db_path().is_file() {
        return Vec::new();
    }
    let run = || -> rusqlite::Result<Vec<Row>> {
        let c = open()?;
        let mut last = c.prepare("select data from session_message where session_id = ?1 and type = 'assistant' order by seq desc limit 1")?;
        let mut q = c.prepare(
            "select id, title, directory, model, time_updated, time_busy, time_idle, parent_id from session_v2 where time_archived is null",
        )?;
        let rows = q.query_map([], |r| {
            let model = json(r.get(3)?);
            let (busy, idle): (Option<i64>, Option<i64>) = (r.get(5)?, r.get(6)?);
            Ok(Row {
                id: r.get(0)?,
                title: parse::title_from(&r.get::<_, Option<String>>(1)?.unwrap_or_default()),
                cwd: r.get::<_, Option<String>>(2)?.unwrap_or_default(),
                provider: model["providerID"].as_str().unwrap_or("").into(),
                model: model["id"].as_str().unwrap_or("").into(),
                modified: r.get::<_, i64>(4)? / 1000,
                busy: busy.is_some_and(|b| b > idle.unwrap_or(0)),
                subagent: r.get::<_, Option<String>>(7)?.is_some(),
                context: 0,
            })
        })?;
        let mut out: Vec<Row> = rows.collect::<rusqlite::Result<_>>()?;
        for row in &mut out {
            let data = json(last.query_row([&row.id], |r| r.get(0)).ok());
            let t = &data["tokens"];
            row.context = [&t["input"], &t["output"], &t["cache"]["read"]].iter().filter_map(|v| v.as_u64()).sum();
            if row.model.is_empty() {
                row.provider = data["model"]["providerID"].as_str().unwrap_or("").into();
                row.model = data["model"]["id"].as_str().unwrap_or("").into();
            }
        }
        Ok(out)
    };
    run().unwrap_or_default()
}

/// One part of an answer: text, reasoning or a tool call with its result.
fn part(v: &Value, model: &str, out: &mut Vec<Message>) {
    let text = v["text"].as_str().unwrap_or("");
    match v["type"].as_str().unwrap_or("") {
        "text" if !text.trim().is_empty() => out.push(parse::msg("assistant", text, "", model, "")),
        "reasoning" if !text.trim().is_empty() => out.push(parse::msg("thinking", text, l10n("Thinking", "Размышления"), "", "")),
        "tool" => {
            let name = v["tool"].as_str().or(v["name"].as_str()).unwrap_or("tool");
            let state = &v["state"];
            out.push(parse::msg("tool", &state.get("input").map(parse::pretty).unwrap_or_default(), name, "", ""));
            let result = state["content"]
                .as_array()
                .map(|a| a.iter().filter_map(|b| b["text"].as_str()).collect::<Vec<_>>().join("\n"))
                .filter(|t| !t.is_empty())
                .or_else(|| state["output"].as_str().map(str::to_string))
                .or_else(|| state["error"]["message"].as_str().map(str::to_string));
            if let Some(result) = result {
                let label = if state["status"].as_str() == Some("error") { l10n("Error", "Ошибка") } else { l10n("Result", "Результат") };
                out.push(parse::msg("result", &result, label, "", ""));
            }
        }
        _ => {}
    }
}

pub fn message(kind: &str, data: &Value, parts: &[Value], out: &mut Vec<Message>) {
    match kind {
        "user" => out.push(parse::msg("user", data["text"].as_str().unwrap_or(""), "", "", "")),
        "assistant" => {
            let model = data["model"]["id"].as_str().unwrap_or("");
            let inline = data["content"].as_array().map(Vec::as_slice).unwrap_or(&[]);
            let list = if parts.is_empty() { inline } else { parts };
            list.iter().for_each(|p| part(p, model, out));
            if let Some(error) = data["error"]["message"].as_str() {
                out.push(parse::msg("note", error, "", "", ""));
            }
        }
        _ => {}
    }
}

/// Messages of one session. `before` is a sequence number for older pages.
/// Returns (messages, first seq or 0 when nothing is older, time of last change).
pub fn chat(id: &str, before: Option<u64>) -> Result<(Vec<Message>, u64, u64), String> {
    let run = || -> rusqlite::Result<(Vec<Message>, u64, u64)> {
        let c = open()?;
        let updated: i64 = c.query_row("select time_updated from session_v2 where id = ?1", [id], |r| r.get(0))?;
        let mut q = c.prepare("select id, type, data, seq from session_message where session_id = ?1 and seq < ?2 order by seq desc limit 100")?;
        let mut rows: Vec<(String, String, String, i64)> = q
            .query_map(rusqlite::params![id, before.map(|b| b as i64).unwrap_or(i64::MAX)], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
            .collect::<rusqlite::Result<_>>()?;
        rows.reverse();
        let first = rows.first().map(|r| r.3).unwrap_or(0);
        let older: bool = c.query_row("select exists(select 1 from session_message where session_id = ?1 and seq < ?2)", rusqlite::params![id, first], |r| r.get(0))?;
        let mut parts = c.prepare("select data from session_part where message_id = ?1 order by ordinal")?;
        let mut out = Vec::new();
        for (mid, kind, data, _) in rows {
            let list: Vec<Value> = parts.query_map([&mid], |r| r.get::<_, String>(0))?.filter_map(|d| serde_json::from_str(&d.ok()?).ok()).collect();
            message(&kind, &json(Some(data)), &list, &mut out);
        }
        Ok((out, if older { first as u64 } else { 0 }, updated as u64))
    };
    run().map_err(|e| tr!("Cannot read the OpenCode database: {e}", "База OpenCode не читается: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json as j;

    #[test]
    fn user_answer_tool_and_error() {
        let mut out = Vec::new();
        message("user", &j!({"text":"привет"}), &[], &mut out);
        let parts = [
            j!({"type":"reasoning","text":"думаю"}),
            j!({"type":"tool","tool":"bash","state":{"status":"error","input":{"command":"ls"},"error":{"message":"нет"}}}),
            j!({"type":"text","text":"готово"}),
        ];
        message("assistant", &j!({"model":{"id":"m"},"content":[],"error":{"message":"лимит"}}), &parts, &mut out);
        message("idle", &j!({}), &[], &mut out);
        assert_eq!(out.iter().map(|m| m.role).collect::<Vec<_>>(), ["user", "thinking", "tool", "result", "assistant", "note"]);
        assert_eq!((out[3].name.as_str(), out[4].model.as_str()), ("Ошибка", "m"));
    }
}
