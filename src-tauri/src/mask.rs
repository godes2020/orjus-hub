//! Hides anything that looks like a key or token before text leaves the backend.
use regex::Regex;
use std::borrow::Cow;
use std::sync::OnceLock;

const HIDDEN: &str = "••••[hidden]";

fn rules() -> &'static [(Regex, String)] {
    static RULES: OnceLock<Vec<(Regex, String)>> = OnceLock::new();
    RULES.get_or_init(|| {
        let whole = [
            r"-----BEGIN [A-Z ]*PRIVATE KEY-----[\s\S]*?(?:-----END [A-Z ]*PRIVATE KEY-----|$)",
            r"\bsk-[A-Za-z0-9_\-]{16,}",
            r"\b(?:nvapi|gsk|csk|hf|r8|tvly)[-_][A-Za-z0-9_\-]{20,}",
            r"\b(?:ghp|gho|ghu|ghs|ghr)_[A-Za-z0-9]{20,}",
            r"\bgithub_pat_[A-Za-z0-9_]{20,}",
            r"\bAIza[A-Za-z0-9_\-]{30,}",
            r"\bAKIA[A-Z0-9]{16}\b",
            r"\bxox[abprs]-[A-Za-z0-9\-]{10,}",
            r"\beyJ[A-Za-z0-9_\-]{8,}\.[A-Za-z0-9_\-]{8,}\.[A-Za-z0-9_\-]{8,}",
            // Discord bot token, Telegram bot token
            r"\b[MNO][A-Za-z0-9_\-]{23,27}\.[A-Za-z0-9_\-]{6}\.[A-Za-z0-9_\-]{27,}",
            r"\b\d{8,10}:AA[A-Za-z0-9_\-]{32,}",
        ];
        let mut list: Vec<(Regex, String)> = whole
            .iter()
            .map(|p| (Regex::new(p).unwrap(), HIDDEN.to_string()))
            .collect();
        // keep the label, hide the value
        let labelled = [
            r"(?i)(\b(?:bearer|basic)\s+)[A-Za-z0-9._~+/=\-]{16,}",
            r#"(?i)((?:api[_\-]?key|access[_\-]?key|secret|token|passw(?:or)?d|passwd|pwd|authorization|пароль|токен)[A-Za-z0-9_\-]*["']?\s*[:=]\s*["']?)[^\s"'`,;<>()\[\]{}$]{8,}"#,
            r"(?i)([a-z][a-z0-9+.\-]*://[^\s/:@]+:)[^\s/@]+",
        ];
        for p in labelled {
            list.push((Regex::new(p).unwrap(), format!("${{1}}{HIDDEN}")));
        }
        list
    })
}

pub fn mask(text: &str) -> String {
    let mut out = Cow::Borrowed(text);
    for (re, with) in rules() {
        if let Cow::Owned(next) = re.replace_all(&out, with.as_str()) {
            out = Cow::Owned(next);
        }
    }
    out.into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hidden(input: &str, secret: &str) {
        let out = mask(input);
        assert!(!out.contains(secret), "leaked: {out}");
        assert!(out.contains("hidden"));
    }

    #[test]
    fn hides_known_key_shapes() {
        // built at run time so the source holds no key-like literal
        let body = "a1B2c3D4e5F6g7H8i9J0k1L2m3N4o5P6";
        for prefix in ["sk-", "sk-ant-api03-", "sk-or-v1-", "nvapi-", "ghp_", "gsk_", "AIza", "github_pat_"] {
            let key = format!("{prefix}{body}");
            hidden(&format!("ключ {key} конец"), &key);
        }
        let jwt = format!("eyJ{body}.{body}.{body}");
        hidden(&jwt, &jwt);
    }

    #[test]
    fn hides_values_behind_labels() {
        hidden("Authorization: Bearer abcdefghijklmnop1234", "abcdefghijklmnop1234");
        hidden("OPENROUTER_API_KEY=qwertyuiop123456", "qwertyuiop123456");
        hidden("{\"password\": \"hunter2hunter2\"}", "hunter2hunter2");
        hidden("postgres://admin:s3cretpass@db/x", "s3cretpass");
        hidden("пароль: superparol99", "superparol99");
    }

    #[test]
    fn leaves_normal_text_alone() {
        for s in ["обычный текст", "let token_count = 5;", "max_tokens: 1000", "src/mask.rs:12", "task-force-alpha-bravo-charlie", "https://example.com/a?b=1"] {
            assert_eq!(mask(s), s);
        }
    }
}
