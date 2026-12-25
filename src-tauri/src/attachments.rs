//! Files the user attached, copied into .orjushub\attachments.
use crate::lang::l10n;
use base64::Engine;
use std::path::PathBuf;

const MAX_BYTES: usize = 25 * 1024 * 1024;

pub fn dir() -> PathBuf {
    crate::settings::dir().join("attachments")
}

/// Only plain characters: the path ends up on a command line.
pub fn safe_name(name: &str) -> String {
    let cleaned: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || "._-".contains(c) { c } else { '_' }).collect();
    let tail = cleaned.len().saturating_sub(80);
    let short = cleaned[tail..].trim_start_matches('.');
    if short.is_empty() { "file".into() } else { short.into() }
}

pub fn save(name: &str, data: &str) -> Result<String, String> {
    let too_big = || l10n("The file is larger than 25 MB", "Файл больше 25 МБ").to_string();
    if data.len() > MAX_BYTES / 3 * 4 + 4 {
        return Err(too_big());
    }
    let bytes = base64::engine::general_purpose::STANDARD.decode(data).map_err(|_| l10n("Could not read the file", "Файл не прочитался").to_string())?;
    if bytes.len() > MAX_BYTES {
        return Err(too_big());
    }
    let folder = dir().join(uuid::Uuid::new_v4().simple().to_string());
    let path = folder.join(safe_name(name));
    std::fs::create_dir_all(&folder).and_then(|_| std::fs::write(&path, bytes)).map_err(|e| tr!("Could not save the file: {e}", "Файл не сохранился: {e}"))?;
    Ok(path.display().to_string())
}

/// The window may only hand back files that `save` made.
pub fn check(files: &[String]) -> Result<Vec<PathBuf>, String> {
    let root = dir();
    if files.len() > 10 {
        return Err(l10n("No more than 10 files", "Не больше 10 файлов").into());
    }
    files
        .iter()
        .map(|f| {
            let p = PathBuf::from(f);
            let inside = p.starts_with(&root) && !p.components().any(|c| c == std::path::Component::ParentDir);
            if inside && p.is_file() { Ok(p) } else { Err(l10n("Attachment not found", "Вложение не найдено").to_string()) }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_paths() {
        assert_eq!(safe_name("..\\..\\a b&c.png"), "_.._a_b_c.png");
        assert_eq!(safe_name("..."), "file");
        assert!(check(&["C:/Windows/win.ini".into()]).is_err());
        assert!(check(&[dir().join("..").join("x").display().to_string()]).is_err());
    }
}
