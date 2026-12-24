//! Feste Namen, die App, Updater, Installer und Signierwerkzeug teilen, und atomares Schreiben.

use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

/// Das Programm selbst.
pub const APP_EXE: &str = "aegis.exe";
/// Der Updater, im selben Ordner wie die App.
pub const UPDATER_EXE: &str = "aegis-updater.exe";
/// Deinstallation: eine Kopie des Installers im Programmordner. Nur der Installer ersetzt sie, nicht der Updater.
pub const UNINSTALLER: &str = "uninstall.exe";
/// Signiertes Manifest eines Releases.
pub const MANIFEST_NAME: &str = "aegis-manifest.json";
/// Signatur zu [`MANIFEST_NAME`].
pub const SIGNATURE_NAME: &str = "aegis-manifest.json.minisig";
/// Vom Notfallschlüssel signierter Schlüsselwechsel; liegt seit dem ersten Wechsel jedem Release bei.
pub const KEY_CHANGE_NAME: &str = "aegis-key.json";
/// Signatur zu [`KEY_CHANGE_NAME`].
pub const KEY_CHANGE_SIGNATURE_NAME: &str = "aegis-key.json.minisig";
/// HKCU: Eintrag unter „Einstellungen → Apps“. Der Installer legt ihn an, die App hält die Version aktuell.
pub const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Aegis";

/// Schreibt atomar: Temp-Datei im selben Ordner, dann umbenennen. Fehlende Ordner werden angelegt.
/// Für Einstellungen und Status; der Tresor hat in `aegis-core` sein eigenes Speichern mit Backup.
pub fn write_atomic(path: &Path, data: &[u8]) -> io::Result<()> {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)?;
    }
    let mut name = path.as_os_str().to_owned();
    name.push(format!(".{}-{}.tmp", std::process::id(), COUNTER.fetch_add(1, Ordering::Relaxed)));
    let tmp = PathBuf::from(name);

    let result = (|| -> io::Result<()> {
        let mut file = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        file.write_all(data)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, path) // unter Windows wird die Zieldatei ersetzt
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp); // Aufräumen; der eigentliche Fehler geht an den Aufrufer
    }
    result
}
