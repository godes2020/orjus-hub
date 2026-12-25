//! Plan limits per provider, and the user's own thresholds.
use crate::lang::l10n;
use crate::parse::Limit;
use crate::settings::{self, Threshold};
use crate::sources::claude_roots;
use serde::Serialize;
use std::collections::HashMap;
use std::io::Write;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const KEEP: Duration = Duration::from_secs(240);

#[derive(Serialize, Clone, Default, Debug)]
pub struct State {
    pub limits: Vec<Limit>,
    pub error: String,
    /// the terminal is not signed in: nothing is broken, the app just cannot ask
    pub signin: bool,
}

#[derive(Default, Clone)]
pub struct Cache(Arc<Mutex<HashMap<String, (Instant, State)>>>);

fn fetch(provider: &str) -> State {
    let result = if provider == "codex" {
        crate::system::codex_limits()
    } else if claude_roots().iter().any(|(p, _)| p == provider) && provider != "free" {
        crate::system::claude_usage(provider)
    } else {
        Err(l10n("This provider does not report the remaining limit", "Этот провайдер не сообщает остаток лимита").into())
    };
    match result {
        Ok(limits) => State { limits, ..State::default() },
        Err(error) => State { limits: Vec::new(), signin: error == crate::system::no_signin(), error },
    }
}

/// One line per change, so the history of limits stays on this PC.
fn record(provider: &str, limits: &[Limit]) {
    let line = serde_json::json!({
        "time": crate::sources::unix(std::time::SystemTime::now()),
        "provider": provider,
        "used": limits.iter().map(|l| (l.id, l.used_percent)).collect::<HashMap<_, _>>(),
    });
    let path = settings::dir().join("limits.jsonl");
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > 5_000_000) {
        let _ = std::fs::rename(&path, path.with_extension("old.jsonl"));
    }
    let _ = std::fs::create_dir_all(settings::dir());
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "{line}");
    }
}

impl Cache {
    pub fn get(&self, provider: &str) -> State {
        let old = self.0.lock().unwrap().get(provider).cloned();
        if let Some((at, state)) = &old {
            if at.elapsed() < KEEP {
                return state.clone();
            }
        }
        let state = fetch(provider);
        let changed = old.is_none_or(|(_, o)| o.limits != state.limits);
        if changed && !state.limits.is_empty() {
            record(provider, &state.limits);
        }
        self.0.lock().unwrap().insert(provider.into(), (Instant::now(), state.clone()));
        state
    }
}

/// Why a send must not happen, or None. An unknown limit with a threshold set also stops.
pub fn refusal(t: &Threshold, state: &State, context: u64) -> Option<String> {
    if let Some(max) = t.context.filter(|max| context >= *max) {
        return Some(tr!("The session context is {context} tokens, your threshold is {max}. Start a new session or raise the threshold.", "Контекст сессии {context} токенов, ваш порог {max}. Начните новую сессию или поднимите порог."));
    }
    for (id, max, name) in [("session", t.session, l10n("5-hour", "за 5 часов")), ("week", t.week, l10n("weekly", "за неделю"))] {
        let Some(max) = max else { continue };
        match state.limits.iter().find(|l| l.id == id) {
            Some(l) if l.used_percent >= f64::from(max) => {
                return Some(tr!("The {name} limit is {:.0}% used, your threshold is {max}%. Sending is stopped.", "Лимит {name} занят на {:.0}%, ваш порог {max}%. Отправка остановлена.", l.used_percent));
            }
            Some(_) => {}
            None => return Some(tr!("Could not read the {name} limit and a threshold is set: sending is stopped. {}", "Не удалось узнать лимит {name}, а порог задан: отправка остановлена. {}", state.error)),
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;


    #[test]
    fn thresholds() {
        let state = State { limits: vec![Limit { id: "session", name: String::new(), used_percent: 75.0, resets_at: None, reset: String::new() }], ..State::default() };
        let t = |session, week, context| Threshold { session, week, context };
        assert!(refusal(&t(Some(75), None, None), &state, 0).is_some());
        assert!(refusal(&t(Some(76), None, None), &state, 0).is_none());
        assert!(refusal(&t(None, Some(90), None), &state, 0).is_some(), "unknown weekly limit must stop");
        assert!(refusal(&t(None, None, Some(1000)), &state, 1000).is_some());
        assert!(refusal(&t(None, None, None), &State::default(), 9).is_none());
    }
}
