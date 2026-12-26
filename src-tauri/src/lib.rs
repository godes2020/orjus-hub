#[macro_use]
mod lang;
mod accounts;
mod attachments;
mod catalog;
mod extras;
mod files;
mod limits;
mod opencode;
mod settings;
mod mask;
mod parse;
mod send;
mod sources;
mod system;
mod tasks;
mod usage;
pub use tasks::cli as task_cli;

use crate::lang::l10n;
use serde_json::{json, Value};
use sources::{Page, Session, Store};
use std::sync::Arc;
use tauri::State;

type Shared<'a> = State<'a, Arc<Store>>;

/// Run blocking work off the UI thread.
async fn off<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn sessions(store: Shared<'_>) -> Result<Vec<Session>, String> {
    let store = store.inner().clone();
    off(move || {
        let sys = system::snapshot();
        store.list(&|pid| sys.process(sysinfo::Pid::from_u32(pid)).is_some())
    })
    .await
}

#[tauri::command]
async fn chat(store: Shared<'_>, id: String, before: Option<u64>, after: Option<u64>) -> Result<Page, String> {
    let store = store.inner().clone();
    off(move || store.chat(&id, before, after)).await?
}

#[tauri::command]
async fn processes() -> Result<Vec<system::Proc>, String> {
    off(system::processes).await
}

#[tauri::command]
async fn limits(cache: State<'_, limits::Cache>, provider: String) -> Result<limits::State, String> {
    let cache = cache.inner().clone();
    off(move || cache.get(&provider)).await
}

/// Tokens spent here in the last 5 hours and 7 days, per provider.
#[tauri::command]
async fn usage(store: Shared<'_>, cache: State<'_, usage::Cache>) -> Result<std::collections::HashMap<String, usage::Use>, String> {
    let (store, cache) = (store.inner().clone(), cache.inner().clone());
    off(move || cache.get(store.found())).await
}

/// Accounts and sources that exist on this PC.
#[tauri::command]
async fn sources_found() -> Result<Value, String> {
    off(|| {
        json!({
            "claude": sources::claude_roots().into_iter().map(|(id, _)| id).collect::<Vec<_>>(),
            "codex": sources::home().join(".codex").is_dir(),
            "opencode": opencode::db_path().is_file(),
        })
    })
    .await
}

#[tauri::command]
fn scan_report(store: Shared<'_>) -> Value {
    use std::sync::atomic::Ordering;
    let report = store.report.try_lock().map(|r| r.clone()).unwrap_or_default();
    json!({ "done": store.progress.0.load(Ordering::Relaxed), "total": store.progress.1.load(Ordering::Relaxed), "providers": report })
}

#[tauri::command]
async fn accounts_list() -> Result<Vec<accounts::Account>, String> {
    off(accounts::list).await
}

#[tauri::command]
fn account_add(name: String, existing: String) -> Result<settings::Settings, String> {
    accounts::add(&name, &existing)
}

#[tauri::command]
fn account_remove(id: String) -> Result<settings::Settings, String> {
    accounts::remove(&id)
}

#[tauri::command]
fn account_show(path: String) -> Result<settings::Settings, String> {
    accounts::show(&path)
}

#[tauri::command]
fn account_login(id: String) -> Result<(), String> {
    accounts::login(&id)
}

#[tauri::command]
async fn account_status(id: String) -> Result<Value, String> {
    off(move || accounts::status(&id)).await?
}

/// Models and thinking levels each program offers on this PC.
#[tauri::command]
async fn models() -> Result<Value, String> {
    off(system::models).await
}

/// Keeps a copy of a file the user picked, so the programs can read it.
#[tauri::command]
async fn attach_save(name: String, data: String) -> Result<String, String> {
    off(move || attachments::save(&name, &data)).await?
}

#[tauri::command]
async fn open_folder(store: Shared<'_>, id: String) -> Result<(), String> {
    let store = store.inner().clone();
    off(move || extras::open_folder(&store.session(&id)?.cwd)).await?
}

#[tauri::command]
async fn plugins(provider: String) -> Result<Value, String> {
    off(move || extras::plugins(&provider)).await?
}

#[tauri::command]
async fn plugin_set(provider: String, id: String, enabled: bool) -> Result<(), String> {
    off(move || extras::plugin_set(&provider, &id, enabled)).await?
}

#[tauri::command]
fn tasks_get() -> Vec<tasks::Task> {
    tasks::load()
}

#[tauri::command]
fn tasks_apply(ops: Vec<tasks::Op>) -> Result<Vec<tasks::Task>, String> {
    tasks::apply(ops)
}

#[tauri::command]
fn settings_get() -> settings::Settings {
    settings::load()
}

#[tauri::command]
fn settings_save(settings: settings::Settings) -> Result<settings::Settings, String> {
    settings::save(settings)
}

#[tauri::command]
async fn free_gateway() -> Result<Value, String> {
    off(|| {
        let history = system::free_history().unwrap_or_default();
        match system::free_status() {
            Ok(status) => json!({ "status": status, "history": history }),
            Err(error) => json!({ "error": error, "history": history }),
        }
    })
    .await
}

fn web_link(url: &str) -> bool {
    (url.starts_with("https://") || url.starts_with("http://")) && url.len() < 4000 && !url.chars().any(|c| c.is_control() || c == '"' || c.is_whitespace())
}

/// Sends the user's message to a session through that provider's CLI.
#[tauri::command]
async fn send(store: Shared<'_>, jobs: State<'_, send::Jobs>, cache: State<'_, limits::Cache>, id: String, text: String, write: bool, model: String, effort: String, files: Vec<String>) -> Result<String, String> {
    let (store, jobs, cache) = (store.inner().clone(), jobs.inner().clone(), cache.inner().clone());
    off(move || jobs.send(&store, &cache, &id, &text, write, &send::Tune { model, effort }, &files)).await?
}

#[tauri::command]
async fn create(jobs: State<'_, send::Jobs>, cache: State<'_, limits::Cache>, provider: String, cwd: String, model: String, effort: String, text: String, write: bool, files: Vec<String>) -> Result<String, String> {
    let (jobs, cache) = (jobs.inner().clone(), cache.inner().clone());
    off(move || jobs.create(&cache, &provider, &cwd, &send::Tune { model, effort }, &text, write, &files)).await?
}

#[tauri::command]
fn jobs(jobs: State<'_, send::Jobs>) -> std::collections::HashMap<String, send::Job> {
    jobs.all()
}

#[tauri::command]
fn stop(jobs: State<'_, send::Jobs>, id: String) {
    jobs.stop(&id)
}

/// Opens a link from a chat in the normal browser, only on click.
#[tauri::command]
fn open_link(url: String) -> Result<(), String> {
    if !web_link(&url) {
        return Err(l10n("Only http and https are opened", "Открываются только http и https").into());
    }
    open::that_detached(url).map_err(|e| e.to_string())
}

pub fn run() {
    settings::load(); // picks the language before the first message
    std::thread::spawn(catalog::refresh);
    tauri::Builder::default()
        .manage(Arc::new(Store::default()))
        .manage(send::Jobs::default())
        .manage(limits::Cache::default())
        .manage(usage::Cache::default())
        .invoke_handler(tauri::generate_handler![sessions, chat, processes, limits, usage, free_gateway, open_link, send, create, jobs, stop, sources_found, settings_get, settings_save, models, tasks_get, tasks_apply, attach_save, open_folder, plugins, plugin_set, scan_report, accounts_list, account_add, account_remove, account_show, account_login, account_status])
        // the window never leaves the bundled page
        .plugin(
            tauri::plugin::Builder::<tauri::Wry>::new("stay")
                .on_navigation(|_, url| url.scheme() == "tauri" || url.host_str() == Some("tauri.localhost"))
                .build(),
        )
        .run(tauri::generate_context!())
        .expect("Orjus Hub failed to start");
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_web_links() {
        assert!(super::web_link("https://example.com/a"));
        for bad in ["file:///c:/x", "javascript:alert(1)", "C:\\x.exe", "https://a b", "ms-settings:"] {
            assert!(!super::web_link(bad));
        }
    }
}
