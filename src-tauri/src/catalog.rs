//! What is known about each model: exact name, context window, longest answer, price.
//! Claude comes from Anthropic's published table, the rest from the programs on this PC.
use serde::Serialize;
use serde_json::Value;
use std::sync::Mutex;

#[derive(Serialize, Clone, Default, Debug)]
pub struct Info {
    pub id: String,
    pub name: String,
    pub efforts: Vec<String>,
    /// tokens, 0 when unknown
    pub window: u64,
    pub output: u64,
    /// dollars per million tokens, None when unknown
    pub price_in: Option<f64>,
    pub price_out: Option<f64>,
    /// the price grows for long requests
    pub price_from: bool,
}

/// Anthropic's "All models" table, read 2026-12-26: id, name, window and longest answer in thousands, $ in, $ out.
const CLAUDE: &[(&str, &str, u64, u64, f64, f64)] = &[
    ("claude-fable-5-2", "Claude Fable 5.2", 1000, 128, 8.0, 40.0),
    ("claude-opus-5-6", "Claude Opus 5.6", 1000, 128, 4.0, 20.0),
    ("claude-sonnet-5-6", "Claude Sonnet 5.6", 1000, 128, 2.0, 10.0),
    ("claude-haiku-5-5", "Claude Haiku 5.5", 1000, 128, 0.1, 0.5),
    ("claude-fable-5-1", "Claude Fable 5.1", 1000, 128, 10.0, 50.0),
    ("claude-opus-5-5", "Claude Opus 5.5", 1000, 128, 4.0, 20.0),
    ("claude-sonnet-5-5", "Claude Sonnet 5.5", 1000, 128, 2.0, 10.0),
    ("claude-fable-5", "Claude Fable 5", 1000, 128, 10.0, 50.0),
    ("claude-opus-5", "Claude Opus 5", 1000, 128, 5.0, 25.0),
    ("claude-sonnet-5", "Claude Sonnet 5", 1000, 128, 2.0, 10.0),
    ("claude-opus-4-8", "Claude Opus 4.8", 1000, 128, 5.0, 25.0),
    ("claude-opus-4-7", "Claude Opus 4.7", 1000, 128, 5.0, 25.0),
    ("claude-opus-4-6", "Claude Opus 4.6", 1000, 128, 5.0, 25.0),
    ("claude-sonnet-4-6", "Claude Sonnet 4.6", 1000, 128, 3.0, 15.0),
    ("claude-opus-4-5", "Claude Opus 4.5", 200, 64, 5.0, 25.0),
    ("claude-haiku-4-5", "Claude Haiku 4.5", 200, 64, 1.0, 5.0),
];

pub fn claude() -> Vec<Info> {
    CLAUDE
        .iter()
        .map(|&(id, name, window, output, price_in, price_out)| Info {
            id: id.into(),
            name: name.into(),
            efforts: if id == "claude-haiku-4-5" { Vec::new() } else { ["low", "medium", "high", "xhigh", "max"].map(String::from).to_vec() },
            window: window * 1000,
            output: output * 1000,
            price_in: Some(price_in),
            price_out: Some(price_out),
            price_from: id == "claude-haiku-5-5",
        })
        .collect()
}

/// The exact table row for a model id from a log, which may carry a date: claude-haiku-4-5-20251001.
fn claude_window(model: &str) -> Option<u64> {
    if model.ends_with("[1m]") {
        return Some(1_000_000);
    }
    CLAUDE
        .iter()
        .filter(|(id, ..)| model.strip_prefix(id).is_some_and(|rest| rest.is_empty() || (rest.len() == 9 && rest.starts_with('-') && rest[1..].bytes().all(|b| b.is_ascii_digit()))))
        .map(|&(_, _, window, ..)| window * 1000)
        .next()
}

static OPENCODE: Mutex<Vec<Info>> = Mutex::new(Vec::new());

/// Only names and numbers are taken: the same answer carries provider settings with keys.
fn read_models(answer: &str) -> Vec<Info> {
    let Ok(v) = serde_json::from_str::<Value>(answer) else { return Vec::new() };
    v["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|m| m["enabled"] != false)
        .filter_map(|m| {
            let id = format!("{}/{}", m["providerID"].as_str()?, m["id"].as_str()?);
            Some(Info {
                name: m["name"].as_str().unwrap_or(&id).chars().take(80).collect(),
                efforts: m["variants"].as_array().into_iter().flatten().filter_map(|x| x["id"].as_str().map(String::from)).collect(),
                window: m["limit"]["context"].as_u64().unwrap_or(0),
                output: m["limit"]["output"].as_u64().unwrap_or(0),
                price_in: m["cost"][0]["input"].as_f64(),
                price_out: m["cost"][0]["output"].as_f64(),
                price_from: false,
                id,
            })
        })
        .filter(|m| crate::send::model_ok(&m.id))
        .collect()
}

/// Asks the local OpenCode service what models are connected. Slow, so never on the UI thread.
pub fn refresh() {
    for _ in 0..2 {
        let answer = crate::send::cli("opencode", "opencode").args(["api", "get", "/api/model"]).stdin(std::process::Stdio::null()).output();
        let found = answer.map(|o| read_models(&String::from_utf8_lossy(&o.stdout))).unwrap_or_default();
        if !found.is_empty() {
            *OPENCODE.lock().unwrap() = found;
            return;
        }
        // a service that was just started answers with an empty list at first
        std::thread::sleep(std::time::Duration::from_secs(3));
    }
}

pub fn opencode() -> Vec<Info> {
    if OPENCODE.lock().unwrap().is_empty() {
        refresh();
    }
    OPENCODE.lock().unwrap().clone()
}

/// Window of the model that answered, and where the number comes from.
pub fn window(model: &str) -> Option<(u64, &'static str)> {
    let model = model.split('#').next().unwrap_or("");
    let bare = model.strip_prefix("anthropic/").unwrap_or(model);
    if let Some(w) = claude_window(bare) {
        return Some((w, "docs"));
    }
    // the free gateway spells providers its own way
    let key = model.replace("nvidia_nim/", "nvidia/").replace("open_router/", "openrouter/");
    let known = OPENCODE.lock().unwrap();
    known.iter().find(|m| m.id == key).or_else(|| known.iter().find(|m| m.id.split_once('/').is_some_and(|(_, id)| id == key))).map(|m| m.window).filter(|w| *w > 0).map(|w| (w, "opencode"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows() {
        assert_eq!(window("claude-opus-5-6"), Some((1_000_000, "docs")));
        assert_eq!(window("claude-opus-5"), Some((1_000_000, "docs")));
        assert_eq!(window("claude-haiku-4-5-20251001"), Some((200_000, "docs")));
        assert_eq!(window("claude-opus-4-5[1m]"), Some((1_000_000, "docs")));
        assert_eq!(window("claude-opus-9"), None);
    }

    #[test]
    fn models_without_settings() {
        let found = read_models(r#"{"data":[{"id":"m","providerID":"p","name":"M","enabled":true,"settings":{"apiKey":"secret"},"limit":{"context":5,"output":2},"cost":[{"input":1,"output":2}],"variants":[{"id":"low"}]},{"id":"off","providerID":"p","enabled":false}]}"#);
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].id.as_str(), found[0].window, found[0].efforts.clone()), ("p/m", 5, vec!["low".to_string()]));
        assert!(!serde_json::to_string(&found).unwrap().contains("secret"));
    }
}
