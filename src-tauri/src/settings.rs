//! The app's own settings, in %USERPROFILE%\.orjushub\settings.json.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
#[serde(default)]
pub struct Theme {
    pub id: String,
    pub name: String,
    /// css variable name -> #rrggbb
    pub colors: BTreeMap<String, String>,
}

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
#[serde(default)]
pub struct Provider {
    pub id: String,
    pub name: String,
    pub logo: String,
    pub color: String,
    /// "claude" or "codex": another folder with sessions; "model": sessions whose model contains `value`
    pub kind: String,
    pub value: String,
}

/// A chat that hands work out to other providers.
#[derive(Serialize, Deserialize, Clone, Default, Debug)]
#[serde(default)]
pub struct Hub {
    pub session: String,
    pub name: String,
    /// run what it asks for without a click
    pub auto: bool,
    /// let the helpers it starts change files
    pub write: bool,
    /// command blocks already carried out
    pub done: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(default)]
pub struct Threshold {
    /// refuse to send when this much (percent) of the 5-hour window is used
    pub session: Option<u8>,
    pub week: Option<u8>,
    /// refuse to continue a session whose context is at least this many tokens
    pub context: Option<u64>,
}

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
#[serde(default)]
pub struct Settings {
    pub theme: String,
    /// square corners instead of rounded ones
    pub sharp: bool,
    /// "en" (default) or "ru"
    pub lang: String,
    /// account folders taken off the list; the files stay
    pub hidden: Vec<String>,
    pub themes: Vec<Theme>,
    pub providers: Vec<Provider>,
    pub hubs: Vec<Hub>,
    /// by provider id
    pub limits: BTreeMap<String, Threshold>,
}

const COLOR_NAMES: [&str; 7] = ["bg", "panel", "card", "line", "text", "dim", "accent"];

fn id_ok(s: &str) -> bool {
    !s.is_empty() && s.len() <= 40 && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

fn color_ok(s: &str) -> bool {
    s.len() == 7 && s.starts_with('#') && s[1..].chars().all(|c| c.is_ascii_hexdigit())
}

/// Drop anything malformed: the file can be edited by hand.
pub fn sanitize(mut s: Settings) -> Settings {
    s.themes.retain_mut(|t| {
        t.colors.retain(|k, v| COLOR_NAMES.contains(&k.as_str()) && color_ok(v));
        t.name = t.name.chars().take(40).collect();
        id_ok(&t.id)
    });
    s.providers.retain_mut(|p| {
        p.name = p.name.chars().take(40).collect();
        if !color_ok(&p.color) {
            p.color = "#a78bfa".into();
        }
        id_ok(&p.id) && !p.name.trim().is_empty() && matches!(p.kind.as_str(), "claude" | "codex" | "model") && !p.value.trim().is_empty()
    });
    s.hubs.retain_mut(|h| {
        h.name = h.name.chars().take(60).collect();
        let excess = h.done.len().saturating_sub(400);
        h.done.drain(..excess);
        !h.session.is_empty() && h.session.len() < 200
    });
    if s.lang != "ru" {
        s.lang = "en".into();
    }
    s.hidden.truncate(100);
    for t in s.limits.values_mut() {
        t.session = t.session.filter(|v| (1..=100).contains(v));
        t.week = t.week.filter(|v| (1..=100).contains(v));
        t.context = t.context.filter(|v| *v > 0);
    }
    s
}

pub fn dir() -> PathBuf {
    crate::sources::home().join(".orjushub")
}

pub fn load() -> Settings {
    let text = std::fs::read_to_string(dir().join("settings.json")).unwrap_or_default();
    let settings = sanitize(serde_json::from_str(&text).unwrap_or_default());
    crate::lang::set(&settings.lang);
    settings
}

pub fn save(s: Settings) -> Result<Settings, String> {
    let s = sanitize(s);
    let text = serde_json::to_string_pretty(&s).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(dir()).and_then(|_| std::fs::write(dir().join("settings.json"), text)).map_err(|e| tr!("Could not save settings: {e}", "Настройки не сохранились: {e}"))?;
    crate::lang::set(&s.lang);
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_values_are_dropped() {
        let raw = r##"{"themes":[{"id":"a","name":"x","colors":{"bg":"#000000","bogus":"#000000","text":"url(x)"}},{"id":"Bad id"}],
            "providers":[{"id":"p","name":"P","kind":"model","value":"qwen","color":"red"},{"id":"q","name":"Q","kind":"exec","value":"x"}],
            "limits":{"codex":{"session":75,"week":0,"context":0}}}"##;
        let s = sanitize(serde_json::from_str(raw).unwrap());
        assert_eq!((s.themes.len(), s.themes[0].colors.len(), s.providers.len(), s.providers[0].color.as_str()), (1, 1, 1, "#a78bfa"));
        assert_eq!(s.limits["codex"], Threshold { session: Some(75), week: None, context: None });
    }
}
