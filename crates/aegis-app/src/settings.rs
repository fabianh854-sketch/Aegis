//! Dauerhafte Einstellungen in `%APPDATA%\Aegis\settings.json`.

use std::{
    fs,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

/// Einstellungen, die den Neustart überdauern.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Persisted {
    /// Beim Start im Hintergrund nach Updates suchen.
    pub check_updates_on_start: bool,
    /// Tresor nach 5 falschen Master-Passwörtern hintereinander löschen.
    pub delete_vault_after_failures: bool,
}

impl Default for Persisted {
    fn default() -> Self {
        Self { check_updates_on_start: true, delete_vault_after_failures: false }
    }
}

/// `%APPDATA%\Aegis\settings.json`
pub fn path() -> Option<PathBuf> {
    std::env::var_os("APPDATA")
        .filter(|v| !v.is_empty())
        .map(|base| PathBuf::from(base).join("Aegis").join("settings.json"))
}

/// Liest die Einstellungen; jedes Problem (fehlt, kaputt) ergibt die Standardwerte.
pub fn load(path: &Path) -> Persisted {
    fs::read(path).ok().and_then(|data| serde_json::from_slice(&data).ok()).unwrap_or_default()
}

/// Schreibt die Einstellungen atomar.
pub fn save(path: &Path, p: &Persisted) -> std::io::Result<()> {
    let data = serde_json::to_vec_pretty(p).map_err(std::io::Error::other)?;
    aegis_update::write_atomic(path, &data)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("aegis-app-settings-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn settings_default_checks_on_start() {
        assert!(Persisted::default().check_updates_on_start);
        // Fehlende Datei und fehlendes Feld ergeben ebenfalls „an“.
        let dir = temp_dir("default");
        assert!(load(&dir.join("settings.json")).check_updates_on_start);
        fs::write(dir.join("leer.json"), "{}").unwrap();
        assert!(load(&dir.join("leer.json")).check_updates_on_start);
        assert!(!load(&dir.join("leer.json")).delete_vault_after_failures, "Löschen ist nie von allein an");
    }

    #[test]
    fn settings_roundtrip_and_corrupt_falls_back() {
        let dir = temp_dir("roundtrip");
        let path = dir.join("sub").join("settings.json"); // Ordner wird angelegt
        let off = Persisted { check_updates_on_start: false, delete_vault_after_failures: true };
        save(&path, &off).unwrap();
        assert_eq!(load(&path), off);
        save(&path, &Persisted::default()).unwrap(); // überschreibt
        assert_eq!(load(&path), Persisted::default());
        // Keine Temp-Reste neben der Datei.
        let names: Vec<_> = fs::read_dir(path.parent().unwrap()).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(names.len(), 1, "{names:?}");

        fs::write(&path, "{ kaputt").unwrap();
        assert_eq!(load(&path), Persisted::default());
        fs::write(&path, r#"{"check_updates_on_start":"nein"}"#).unwrap();
        assert_eq!(load(&path), Persisted::default());
    }
}
