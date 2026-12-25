//! Interface language of the texts that come from Rust. English unless the settings say "ru".
use std::sync::atomic::{AtomicBool, Ordering};

// tests are written against the Russian texts
static RU: AtomicBool = AtomicBool::new(cfg!(test));

pub fn set(lang: &str) {
    if !cfg!(test) {
        RU.store(lang == "ru", Ordering::Relaxed);
    }
}

pub fn ru() -> bool {
    RU.load(Ordering::Relaxed)
}

pub fn l10n(en: &'static str, ru_text: &'static str) -> &'static str {
    if ru() { ru_text } else { en }
}

/// `format!` in the interface language.
macro_rules! tr {
    ($en:literal, $ru:literal $(, $arg:expr)* $(,)?) => {
        if $crate::lang::ru() { format!($ru $(, $arg)*) } else { format!($en $(, $arg)*) }
    };
}
