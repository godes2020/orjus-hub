//! Claude Code accounts: one config folder each. Only folder names are handled here;
//! signing in is done by the user in a terminal, the app reads no tokens.
use crate::lang::l10n;
use crate::settings::{self, Provider, Settings};
use crate::sources::{claude_roots, home};
use serde::Serialize;
use serde_json::Value;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

const NEW_CONSOLE: u32 = 0x0000_0010;

#[derive(Serialize)]
pub struct Account {
    pub id: String,
    pub path: String,
    /// the folder Claude Code uses on its own; it stays in the list
    pub main: bool,
}

/// A folder name from what the user typed: Latin letters, digits and dashes.
pub fn slug(name: &str) -> String {
    const CYRILLIC: &str = "абвгдеёжзийклмнопрстуфхцчшщъыьэюя";
    const LATIN: [&str; 33] = ["a", "b", "v", "g", "d", "e", "e", "zh", "z", "i", "y", "k", "l", "m", "n", "o", "p", "r", "s", "t", "u", "f", "h", "ts", "ch", "sh", "sch", "", "y", "", "e", "yu", "ya"];
    let mut out = String::new();
    for c in name.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if let Some(i) = CYRILLIC.chars().position(|x| x == c) {
            out.push_str(LATIN[i]);
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    out.truncate(30);
    out.trim_end_matches('-').to_string()
}

fn same(a: &Path, b: &Path) -> bool {
    let norm = |p: &Path| p.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_lowercase();
    norm(a) == norm(b)
}

pub fn list() -> Vec<Account> {
    claude_roots()
        .into_iter()
        .filter(|(id, _)| id != "free")
        .map(|(id, path)| Account { main: id == "claude", id, path: path.to_string_lossy().into_owned() })
        .collect()
}

/// Where a new account would live, or why it cannot.
fn target(s: &Settings, base: &Path, name: &str, existing: &str) -> Result<PathBuf, String> {
    if name.trim().is_empty() {
        return Err(l10n("Enter a name", "Впишите название").into());
    }
    let path = if existing.trim().is_empty() {
        let slug = slug(name);
        if slug.is_empty() {
            return Err(l10n("The name needs at least one letter or digit", "В названии нужна хотя бы одна буква или цифра").into());
        }
        let path = base.join(format!(".claude-{slug}"));
        if path.exists() {
            return Err(tr!("Folder {} already exists. Add it as an existing one or pick another name.", "Папка {} уже есть. Добавьте её как существующую или выберите другое название.", path.display()));
        }
        path
    } else {
        let path = PathBuf::from(existing.trim().trim_matches('"'));
        if !path.is_absolute() || !path.is_dir() {
            return Err(l10n("Folder not found: a full path is needed", "Папка не найдена: нужен полный путь").into());
        }
        path
    };
    if same(&path, &base.join(".claude")) || s.providers.iter().any(|p| p.kind == "claude" && same(Path::new(&p.value), &path)) {
        return Err(l10n("This account is already in the list", "Этот аккаунт уже в списке").into());
    }
    Ok(path)
}

pub fn add(name: &str, existing: &str) -> Result<Settings, String> {
    let mut s = settings::load();
    let path = target(&s, &home(), name, existing)?;
    // a folder that was taken off the list comes back
    s.hidden.retain(|h| !same(Path::new(h), &path));
    let listed = claude_roots().iter().any(|(_, p)| same(p, &path));
    if !listed {
        std::fs::create_dir_all(&path).map_err(|e| tr!("Could not create the folder: {e}", "Папка не создалась: {e}"))?;
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
        s.providers.push(Provider {
            id: format!("c-{stamp:x}"),
            name: name.trim().chars().take(40).collect(),
            logo: "claude".into(),
            color: "#d97757".into(),
            kind: "claude".into(),
            value: path.to_string_lossy().into_owned(),
        });
    }
    settings::save(s)
}

/// Takes an account off the list. Its folder and chats stay on disk.
pub fn remove(id: &str) -> Result<Settings, String> {
    let (_, path) = claude_roots().into_iter().find(|(p, _)| p == id && p != "claude" && p != "free").ok_or(l10n("This account cannot be removed", "Этот аккаунт убрать нельзя"))?;
    let mut s = settings::load();
    s.providers.retain(|p| p.id != id);
    s.hidden.push(path.to_string_lossy().into_owned());
    settings::save(s)
}

/// Puts a removed account back on the list.
pub fn show(path: &str) -> Result<Settings, String> {
    let mut s = settings::load();
    let folder = PathBuf::from(path);
    if !s.hidden.iter().any(|h| same(Path::new(h), &folder)) {
        return Err(l10n("No such account", "Нет такого аккаунта").into());
    }
    s.hidden.retain(|h| !same(Path::new(h), &folder));
    let s = settings::save(s)?;
    // a folder found on its own is back already; one that was added by hand is added again
    if claude_roots().iter().any(|(_, p)| same(p, &folder)) || !folder.is_dir() {
        return Ok(s);
    }
    let name = folder.file_name().map(|n| n.to_string_lossy().trim_start_matches(".claude-").to_string()).unwrap_or_default();
    add(&name, path)
}

fn folder_of(id: &str) -> Result<PathBuf, String> {
    claude_roots().into_iter().find(|(p, _)| p == id && p != "free").map(|(_, p)| p).ok_or_else(|| l10n("No such account", "Нет такого аккаунта").into())
}

/// A visible terminal where the user signs in.
pub fn login(id: &str) -> Result<(), String> {
    let folder = folder_of(id)?;
    let mut c = Command::new("cmd");
    c.args(["/d", "/k", "claude auth login"]).current_dir(home()).creation_flags(NEW_CONSOLE);
    for (key, _) in std::env::vars_os() {
        let k = key.to_string_lossy().to_ascii_uppercase();
        if k.starts_with("CLAUDE") || k.starts_with("ANTHROPIC") {
            c.env_remove(&key);
        }
    }
    if id != "claude" {
        c.env("CLAUDE_CONFIG_DIR", folder);
    }
    c.spawn().map(|_| ()).map_err(|e| tr!("Could not open a terminal: {e}", "Терминал не открылся: {e}"))
}

/// What the CLI says about itself; only whether it is signed in and the plan.
pub fn status(id: &str) -> Result<Value, String> {
    folder_of(id)?;
    let out = crate::send::cli("claude", id)
        .args(["auth", "status", "--json"])
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| tr!("claude did not start: {e}", "claude не запустился: {e}"))?;
    let v: Value = serde_json::from_slice(&out.stdout).map_err(|_| l10n("Claude did not answer. Is it installed?", "Claude не ответил, установлен ли он?").to_string())?;
    Ok(serde_json::json!({ "loggedIn": v["loggedIn"].as_bool().unwrap_or(false), "plan": v["subscriptionType"].as_str() }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_folders() {
        assert_eq!(slug("Работа №2"), "rabota-2");
        assert_eq!(slug("  My  Work!! "), "my-work");
        assert_eq!(slug("..\\..\\evil"), "evil");
        assert_eq!(slug("***"), "");
        let base = std::env::temp_dir().join(format!("orjus-acc-{}", std::process::id()));
        std::fs::create_dir_all(base.join(".claude-taken")).unwrap();
        let s = Settings::default();
        assert_eq!(target(&s, &base, "new one", "").unwrap(), base.join(".claude-new-one"));
        assert!(target(&s, &base, "taken", "").is_err());
        assert!(target(&s, &base, "x", "relative\\path").is_err());
        let existing = base.join(".claude-taken");
        assert_eq!(target(&s, &base, "x", &existing.to_string_lossy()).unwrap(), existing);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn added_accounts_are_saved() {
        let mut s = Settings::default();
        s.hidden.push("C:\\x".into());
        s.providers.push(Provider { id: "c-1a".into(), name: "Work".into(), logo: "claude".into(), color: "#d97757".into(), kind: "claude".into(), value: "C:\\y".into() });
        let back = settings::sanitize(serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap());
        assert_eq!((back.providers.len(), back.hidden.len()), (1, 1));
    }
}
