//! The task board, in .orjushub\tasks.json. The window, the command line and
//! orchestrator chats all change it through `apply`.
use crate::lang::l10n;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

const STATUSES: [&str; 4] = ["todo", "progress", "review", "done"];
const MAX_TASKS: usize = 500;

#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(default)]
pub struct Task {
    pub id: String,
    pub title: String,
    pub note: String,
    pub status: String,
    pub provider: String,
    pub model: String,
    /// session that works on it
    pub session: String,
    /// unix seconds
    pub created: u64,
}

#[derive(Deserialize, Serialize, Default, Debug, Clone)]
#[serde(default)]
pub struct Op {
    /// "add", "update" or "remove"
    pub op: String,
    pub id: String,
    pub title: Option<String>,
    pub note: Option<String>,
    pub status: Option<String>,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub session: Option<String>,
}

fn path() -> PathBuf {
    crate::settings::dir().join("tasks.json")
}

pub fn load() -> Vec<Task> {
    std::fs::read_to_string(path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn cut(s: &str, n: usize) -> String {
    s.trim().chars().take(n).collect()
}

/// Pure part: what the board looks like after the operations.
pub fn changed(mut tasks: Vec<Task>, ops: &[Op], now: u64) -> Result<Vec<Task>, String> {
    for op in ops.iter().take(100) {
        if let Some(s) = &op.status {
            if !STATUSES.contains(&s.as_str()) {
                return Err(tr!("Unknown column: {s}. Available: todo, progress, review, done", "Неизвестная колонка: {s}. Есть: todo, progress, review, done"));
            }
        }
        let fill = |t: &mut Task| {
            for (value, field, max) in [
                (&op.title, &mut t.title, 200),
                (&op.note, &mut t.note, 4000),
                (&op.status, &mut t.status, 10),
                (&op.provider, &mut t.provider, 40),
                (&op.model, &mut t.model, 100),
                (&op.session, &mut t.session, 200),
            ] {
                if let Some(v) = value {
                    *field = cut(v, max);
                }
            }
        };
        match op.op.as_str() {
            "add" => {
                if op.title.as_deref().is_none_or(|t| t.trim().is_empty()) {
                    return Err(l10n("The task has no title", "У задачи нет названия").into());
                }
                if tasks.len() >= MAX_TASKS {
                    return Err(l10n("Too many tasks: delete old ones", "Задач слишком много: удалите старые").into());
                }
                let next = tasks.iter().filter_map(|t| t.id.strip_prefix("T-")?.parse::<u64>().ok()).max().unwrap_or(0) + 1;
                let mut task = Task { id: format!("T-{next}"), status: "todo".into(), created: now, ..Default::default() };
                fill(&mut task);
                tasks.push(task);
            }
            "update" => fill(tasks.iter_mut().find(|t| t.id == op.id).ok_or_else(|| tr!("No task {}", "Нет задачи {}", op.id))?),
            "remove" => tasks.retain(|t| t.id != op.id),
            other => return Err(tr!("Unknown action: {other}", "Неизвестное действие: {other}")),
        }
    }
    Ok(tasks)
}

pub fn apply(ops: Vec<Op>) -> Result<Vec<Task>, String> {
    let now = crate::sources::unix(std::time::SystemTime::now()) as u64;
    let tasks = changed(load(), &ops, now)?;
    let text = serde_json::to_string_pretty(&tasks).map_err(|e| e.to_string())?;
    let temp = path().with_extension("tmp");
    std::fs::create_dir_all(crate::settings::dir())
        .and_then(|_| std::fs::write(&temp, text))
        .and_then(|_| std::fs::rename(&temp, path()))
        .map_err(|e| tr!("Could not save tasks: {e}", "Задачи не сохранились: {e}"))?;
    Ok(tasks)
}

/// `OrjusHub.exe task list | add <title> | move <id> <status> | remove <id>`, for agents with a shell.
pub fn cli(args: &[String]) -> Result<String, String> {
    crate::settings::load(); // for the language of the messages
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let op = |op: &str, id: &str| Op { op: op.into(), id: id.into(), ..Default::default() };
    let tasks = match words.as_slice() {
        ["list"] => load(),
        ["add", title @ ..] if !title.is_empty() => apply(vec![Op { title: Some(title.join(" ")), ..op("add", "") }])?,
        ["move", id, status] => apply(vec![Op { status: Some(status.to_string()), ..op("update", id) }])?,
        ["remove", id] => apply(vec![op("remove", id)])?,
        _ => return Err(l10n("task list | task add <title> | task move <id> todo|progress|review|done | task remove <id>", "task list | task add <название> | task move <id> todo|progress|review|done | task remove <id>").into()),
    };
    Ok(tasks.iter().map(|t| format!("{}\t{}\t{}", t.id, t.status, t.title)).collect::<Vec<_>>().join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_move_remove() {
        let add = |title: &str| Op { op: "add".into(), title: Some(title.into()), ..Default::default() };
        let t = changed(Vec::new(), &[add("a"), add("b")], 5).unwrap();
        assert_eq!((t[1].id.as_str(), t[1].status.as_str(), t[1].created), ("T-2", "todo", 5));
        let t = changed(t, &[Op { op: "update".into(), id: "T-1".into(), status: Some("done".into()), ..Default::default() }, Op { op: "remove".into(), id: "T-2".into(), ..Default::default() }], 6).unwrap();
        assert_eq!((t.len(), t[0].status.as_str(), t[0].title.as_str()), (1, "done", "a"));
        assert!(changed(t.clone(), &[add("  ")], 6).is_err());
        assert!(changed(t, &[Op { op: "update".into(), id: "T-1".into(), status: Some("x".into()), ..Default::default() }], 6).is_err());
    }
}
