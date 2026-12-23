//! Dauerhafte Einstellungen in `%APPDATA%\Aegis\settings.json`.

use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

use serde::{Deserialize, Serialize};

/// Zeit ohne Eingabe, nach der Aegis sperrt. Es gibt nur die Stufen aus [`LockAfter::CHOICES`]: Steht in
/// `settings.json` etwas anderes, gilt der Standard. So kann ein kaputter oder veränderter Wert das
/// Sperren weder abschalten noch beliebig hinauszögern.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(from = "serde_json::Value", into = "u8")]
pub struct LockAfter(u8);

impl LockAfter {
    pub const CHOICES: [Self; 5] = [Self(1), Self(3), Self(5), Self(7), Self(10)];

    pub fn minutes(self) -> u8 {
        self.0
    }

    pub fn duration(self) -> Duration {
        Duration::from_secs(60 * u64::from(self.0))
    }

    /// „1 Minute“ oder „5 Minuten“.
    pub fn text(self) -> String {
        format!("{} Minute{}", self.0, if self.0 == 1 { "" } else { "n" })
    }
}

impl Default for LockAfter {
    fn default() -> Self {
        Self(5)
    }
}

impl From<serde_json::Value> for LockAfter {
    fn from(value: serde_json::Value) -> Self {
        let known = |choice: &Self| value.as_u64() == Some(u64::from(choice.0));
        Self::CHOICES.into_iter().find(known).unwrap_or_default()
    }
}

impl From<LockAfter> for u8 {
    fn from(value: LockAfter) -> Self {
        value.0
    }
}

/// Einstellungen, die den Neustart überdauern.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Persisted {
    /// Beim Start im Hintergrund nach Updates suchen.
    pub check_updates_on_start: bool,
    /// Tresor nach 5 falschen Master-Passwörtern hintereinander löschen.
    pub delete_vault_after_failures: bool,
    /// Zeit ohne Eingabe bis zum automatischen Sperren.
    #[serde(rename = "auto_lock_minutes")]
    pub lock_after: LockAfter,
}

impl Default for Persisted {
    fn default() -> Self {
        Self { check_updates_on_start: true, delete_vault_after_failures: false, lock_after: LockAfter::default() }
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
        let off = Persisted {
            check_updates_on_start: false,
            delete_vault_after_failures: true,
            lock_after: LockAfter::CHOICES[0],
        };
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

    #[test]
    fn only_the_offered_lock_times_are_accepted() {
        let path = temp_dir("lock-after").join("settings.json");
        let minutes = |value: &str| {
            // Die anderen Einstellungen in der Datei gelten trotzdem weiter.
            let text = format!(r#"{{"delete_vault_after_failures":true,"auto_lock_minutes":{value}}}"#);
            fs::write(&path, text).unwrap();
            let read = load(&path);
            assert!(read.delete_vault_after_failures, "{value}");
            read.lock_after.minutes()
        };
        for good in [1, 3, 5, 7, 10] {
            assert_eq!(minutes(&good.to_string()), good);
        }
        for bad in ["0", "2", "11", "60", "-1", "257", "18446744073709551615", "1e300", "3.5", "null", "false", "[]"] {
            assert_eq!(minutes(bad), 5, "{bad}");
        }
        assert_eq!(minutes(r#""10""#), 5, "Text statt Zahl");
        fs::write(&path, r#"{"check_updates_on_start":false}"#).unwrap();
        assert_eq!(load(&path).lock_after.minutes(), 5, "Datei von v0.3.9 oder älter");
    }
}
