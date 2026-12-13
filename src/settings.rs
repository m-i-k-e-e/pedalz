//! Tiny key=value settings file in $XDG_CONFIG_HOME/pedalz/settings.conf (no dependencies).
//! The program used to be called mt2pedal: if ~/.config/pedalz does not exist yet and ~/.config/mt2pedal does, its files are COPIED over once (the old folder is left alone).
use std::collections::BTreeMap;
use std::path::PathBuf;

fn path_of(file: &str) -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    static MIGRATE: std::sync::Once = std::sync::Once::new();
    MIGRATE.call_once(|| migrate_legacy(&base));
    Some(base.join("pedalz").join(file))
}

/// Copy the plain files (settings.conf, presets.conf) of the old `mt2pedal` folder into a new `pedalz` folder, only if the new one does not exist.
/// Never moves or deletes anything. (The neural models are not copied: `nam::search_dirs` still looks in the old folder.)
pub fn migrate_legacy(base: &std::path::Path) {
    let (old, new) = (base.join("mt2pedal"), base.join("pedalz"));
    if new.exists() || !old.is_dir() { return; }
    if std::fs::create_dir_all(&new).is_err() { return; }
    let Ok(rd) = std::fs::read_dir(&old) else { return };
    for e in rd.flatten() {
        if e.file_type().map_or(false, |t| t.is_file()) { let _ = std::fs::copy(e.path(), new.join(e.file_name())); }
    }
}
fn path() -> Option<PathBuf> { path_of("settings.conf") }

/// Whole-file helpers for other config files in the same folder (e.g. presets.conf). Writes are atomic (temp + rename).
pub fn read_file(file: &str) -> String { path_of(file).and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default() }
pub fn write_file(file: &str, text: &str) -> bool {
    let Some(p) = path_of(file) else { return false };
    if let Some(dir) = p.parent() { let _ = std::fs::create_dir_all(dir); }
    let tmp = p.with_extension("tmp");
    std::fs::write(&tmp, text).is_ok() && std::fs::rename(&tmp, &p).is_ok()
}

pub fn load() -> BTreeMap<String, String> {
    let mut m = BTreeMap::new();
    if let Some(text) = path().and_then(|p| std::fs::read_to_string(p).ok()) {
        for line in text.lines() {
            if let Some((k, v)) = line.split_once('=') { m.insert(k.trim().to_string(), v.trim().to_string()); }
        }
    }
    m
}

pub fn save(m: &BTreeMap<String, String>) {
    let Some(p) = path() else { return };
    if let Some(dir) = p.parent() { let _ = std::fs::create_dir_all(dir); }
    let text: String = m.iter().map(|(k, v)| format!("{k}={v}\n")).collect();
    let _ = std::fs::write(p, text);
}
