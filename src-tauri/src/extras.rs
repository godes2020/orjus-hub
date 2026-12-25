//! Small things around a session: its folder, and Claude Code's plugins.
use crate::lang::l10n;
use serde_json::Value;
use std::path::Path;

pub fn open_folder(cwd: &str) -> Result<(), String> {
    let path = Path::new(cwd);
    if !path.is_absolute() || !path.is_dir() {
        return Err(l10n("Folder not found", "Папка не найдена").into());
    }
    // a folder, never a file: opening a file would run it
    open::that_detached(path).map_err(|e| e.to_string())
}

fn claude_only(provider: &str) -> Result<(), String> {
    let known = provider != "free" && crate::sources::claude_roots().iter().any(|(p, _)| p == provider);
    if known { Ok(()) } else { Err(l10n("Plugins can be set up only for Claude accounts", "Плагины настраиваются только у аккаунтов Claude").into()) }
}

fn run(provider: &str, args: &[&str]) -> Result<String, String> {
    let out = crate::send::cli("claude", provider)
        .args(args)
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| tr!("claude did not start: {e}", "claude не запустился: {e}"))?;
    if !out.status.success() {
        return Err(crate::mask::mask(String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

pub fn plugins(provider: &str) -> Result<Value, String> {
    claude_only(provider)?;
    let text = run(provider, &["plugin", "list", "--json"])?;
    let list: Vec<Value> = serde_json::from_str(&text).map_err(|_| l10n("Claude did not return the plugin list", "Claude не вернул список плагинов").to_string())?;
    Ok(list.iter().map(|p| serde_json::json!({"id": p["id"], "version": p["version"], "enabled": p["enabled"]})).collect())
}

pub fn plugin_set(provider: &str, id: &str, enabled: bool) -> Result<(), String> {
    claude_only(provider)?;
    if id.is_empty() || id.len() > 100 || id.starts_with('-') || !id.chars().all(|c| c.is_ascii_alphanumeric() || "@._-".contains(c)) {
        return Err(l10n("Invalid plugin name", "Неверное имя плагина").into());
    }
    run(provider, &["plugin", if enabled { "enable" } else { "disable" }, id]).map(|_| ())
}
