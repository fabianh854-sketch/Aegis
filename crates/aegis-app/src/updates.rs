//! Update-Hinweis der App: liest nur die lokale Statusdatei und startet `aegis-updater.exe`.
//! Die App selbst greift nie auf das Netzwerk zu.

use std::{
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
};

use aegis_update::{is_outdated_uninstaller, UpdateStatus, UNINSTALLER, UNINSTALL_KEY, UPDATER_EXE};

/// Update-Hinweis am Symbol in der Seitenleiste und auf dem Startbildschirm.
#[derive(Debug, PartialEq)]
pub enum Banner {
    Hidden,
    Update {
        version: String,
    },
    Security {
        version: String,
    },
    Stale {
        since: u64,
    },
    /// Kein gültiges Manifest gefunden: Ob es ein Update gibt, ist offen.
    Unconfirmed,
    /// `clock`: abgelehnt, weil das Manifest „noch nicht gültig“ ist (Systemuhr geht nach).
    Rejected {
        version: String,
        clock: bool,
    },
    /// Fehler bei der letzten Installation (aus `update.json` beim Start).
    InstallFailed {
        message: String,
    },
}

/// So lange nach „Aktualisieren“ zeigt die App beim Start noch an, dass nichts installiert wurde.
pub const INSTALL_RESULT_SHOWN_FOR_SECS: u64 = 10 * 60;

/// Meldung eines Installationsfehlers, wenn er höchstens 10 Minuten alt ist.
/// Liegt `checked_at` in der Zukunft (Uhr verstellt), wird er angezeigt: lieber einmal zu viel.
pub fn install_failure(status: Option<&UpdateStatus>, now: u64) -> Option<String> {
    match status {
        Some(UpdateStatus::Error { checked_at, message, during_install: true })
            if now.saturating_sub(*checked_at) <= INSTALL_RESULT_SHOWN_FOR_SECS =>
        {
            Some(message.clone())
        }
        _ => None,
    }
}

/// „Aktualisieren“ hat höchstens 10 Minuten vorher nichts installiert: Ergebnis der erneuten Prüfung.
pub fn nothing_installed(status: Option<UpdateStatus>, now: u64) -> Option<UpdateStatus> {
    match status {
        Some(UpdateStatus::NotInstalled { found })
            if now.saturating_sub(found.checked_at()) <= INSTALL_RESULT_SHOWN_FOR_SECS =>
        {
            Some(*found)
        }
        _ => None,
    }
}

/// Ein noch nicht geschlossener Installationsfehler geht jedem anderen Hinweis vor.
pub fn select_banner(install_failure: Option<&str>, status: Option<&UpdateStatus>) -> Banner {
    match install_failure {
        Some(message) => Banner::InstallFailed { message: message.to_string() },
        None => banner_for(status),
    }
}

/// Rückmeldung beim Klick auf „Jetzt nach Updates suchen“, solange geprüft wird.
pub const CHECKING_NOTICE: &str = "Suche nach Updates…";
/// Ergebnis einer ausdrücklichen Suche ohne neuere Version.
pub const NO_UPDATE_NOTICE: &str = "Kein Update verfügbar";

/// Rückmeldung für „Jetzt nach Updates suchen“: (Text, ist Fehler).
/// `None`, wenn der Update-Hinweis das Ergebnis zeigt.
pub fn check_notice(status: &UpdateStatus) -> Option<(String, bool)> {
    match status {
        UpdateStatus::None { .. } => Some((NO_UPDATE_NOTICE.to_string(), false)),
        UpdateStatus::Error { message, .. } => Some((format!("Update-Prüfung fehlgeschlagen: {message}"), true)),
        UpdateStatus::Available { .. }
        | UpdateStatus::Stale { .. }
        | UpdateStatus::Rejected { .. }
        | UpdateStatus::Unconfirmed { .. }
        | UpdateStatus::NotInstalled { .. } => None,
    }
}

/// „Aktualisieren“ hat doch kein installierbares Update gefunden.
pub const NOTHING_INSTALLED: &str = "Kein Update installiert";

/// Kurze Fassung für die Titelleiste, wenn eine ausdrückliche Suche scheitert.
pub const CHECK_FAILED: &str = "Update-Prüfung fehlgeschlagen";

/// Rückmeldung, wenn eine manuelle Prüfung in der Wartezeit kein Ergebnis liefert.
pub const CHECK_TIMEOUT_NOTICE: &str = "Update-Prüfung fehlgeschlagen: keine Antwort vom Updater";

pub fn banner_for(status: Option<&UpdateStatus>) -> Banner {
    match status {
        Some(UpdateStatus::Available { version, security: true, .. }) => {
            Banner::Security { version: version.to_string() }
        }
        Some(UpdateStatus::Available { version, .. }) => Banner::Update { version: version.to_string() },
        Some(UpdateStatus::Stale { expired_at, .. }) => Banner::Stale { since: *expired_at },
        Some(UpdateStatus::Rejected { version, reason, .. }) => {
            Banner::Rejected { version: version.to_string(), clock: reason == aegis_update::REASON_CLOCK }
        }
        Some(UpdateStatus::Unconfirmed { .. }) => Banner::Unconfirmed,
        Some(UpdateStatus::None { .. } | UpdateStatus::Error { .. } | UpdateStatus::NotInstalled { .. }) | None => {
            Banner::Hidden
        }
    }
}

pub const UPDATE_NOTE: &str = "Aegis lädt das Update und startet danach neu.";
pub const SECURITY_NOTE: &str = "Diese Version schließt eine Sicherheitslücke. Bitte jetzt aktualisieren.";

/// Während des Ladens, auf der Karte und dem Startbildschirm.
pub const LOADING: &str = "Update wird geladen…";
pub const LOADING_CARD_NOTE: &str =
    "Bei langsamem Internet kann das dauern. Danach startet Aegis neu. Du kannst dieses \
                                     Feld schließen und weiterarbeiten, solange Aegis geöffnet bleibt.";
pub const LOADING_SPLASH_NOTE: &str = "Das kann etwas dauern, danach startet Aegis neu.";
/// Fertig geladen, während niemand darauf gewartet hat.
pub const LOADED: &str = "Update geladen";
pub const LOADED_NOTE: &str = "Zum Installieren startet Aegis kurz neu.";

/// Erklärung unter der Überschrift der Update-Karte; `None`, wenn es keinen Hinweis gibt.
pub fn banner_note(banner: &Banner) -> Option<String> {
    match banner {
        Banner::Hidden => None,
        Banner::Update { .. } => Some(UPDATE_NOTE.to_string()),
        Banner::Security { .. } => Some(SECURITY_NOTE.to_string()),
        Banner::Stale { since } => {
            let date = format_date(*since);
            Some(format!("Die letzte Bestätigung ist am {date} abgelaufen. Ob es ein Update gibt, ist offen."))
        }
        Banner::Unconfirmed => {
            Some("Es wurde kein gültiges, signiertes Manifest gefunden. Ob es ein Update gibt, ist offen.".to_string())
        }
        Banner::Rejected { version, clock: false } => {
            Some(format!("v{version} ließ sich nicht verifizieren und wurde nicht installiert."))
        }
        Banner::Rejected { version, clock: true } => {
            Some(format!("v{version} ließ sich nicht verifizieren. Bitte die Systemuhr prüfen."))
        }
        Banner::InstallFailed { message } => Some(message.clone()),
    }
}

/// Ausführlicher Text des Update-Hinweises für die Meldungen; `None`, wenn es keinen gibt.
pub fn banner_text(banner: &Banner) -> Option<String> {
    match banner {
        Banner::Hidden => None,
        Banner::Security { version } => Some(format!("Sicherheitsupdate v{version} verfügbar")),
        Banner::Update { version } => Some(format!("Neue Version v{version} verfügbar")),
        Banner::Stale { since } => Some(format!("Update-Status nicht bestätigt – seit {}", format_date(*since))),
        Banner::Unconfirmed => {
            Some("Update-Status nicht bestätigt – kein gültiges, signiertes Manifest gefunden".to_string())
        }
        Banner::Rejected { version, clock: false } => {
            Some(format!("Update v{version} konnte nicht verifiziert werden – nicht installiert"))
        }
        Banner::Rejected { version, clock: true } => {
            Some(format!("Update v{version} konnte nicht verifiziert werden – Systemuhr prüfen"))
        }
        Banner::InstallFailed { message } => Some(format!("Update fehlgeschlagen: {message}")),
    }
}

/// Unix-Sekunden als `TT.MM.JJJJ` (UTC).
pub fn format_date(unix_secs: u64) -> String {
    // Tage seit 1970-01-01 in Datum umrechnen (proleptischer gregorianischer Kalender, Algorithmus nach H. Hinnant).
    let z = (unix_secs / 86_400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097); // Tag in der 400-Jahre-Epoche
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153; // Monat ab März
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{day:02}.{month:02}.{year}")
}

/// Stammt der Status aus einer Prüfung, die nach ihrem Start lief?
/// Was `--install` hinterlässt, ist nie das Ergebnis einer Prüfung.
pub fn is_fresh(status: &UpdateStatus, started_at: u64) -> bool {
    let from_install =
        matches!(status, UpdateStatus::Error { during_install: true, .. } | UpdateStatus::NotInstalled { .. });
    !from_install && status.checked_at() >= started_at
}

/// `aegis-updater.exe` neben der laufenden `aegis.exe`, nur wenn die Datei existiert.
pub fn updater_path() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let path = exe.parent()?.join(UPDATER_EXE);
    path.is_file().then_some(path)
}

/// Startet Windows unter „Apps“ noch eine der alten Deinstallationen? Es zählt der dort eingetragene Ordner,
/// auch wenn dieses Aegis aus einem anderen läuft: Beide benutzen denselben Tresor.
pub fn uninstaller_is_old() -> bool {
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};
    let dir = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(UNINSTALL_KEY)
        .and_then(|key| key.get_value::<String, _>("InstallLocation"));
    dir.is_ok_and(|dir| is_outdated_uninstaller(&Path::new(&dir).join(UNINSTALLER)))
}

/// Hält die Version unter „Apps“ aktuell, nachdem der Updater `aegis.exe` ersetzt hat.
/// Nur wenn Aegis aus dem dort eingetragenen Ordner läuft; ohne Installer gibt es keinen Eintrag.
pub fn sync_registered_version() {
    use winreg::{
        enums::{HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE},
        RegKey,
    };
    let Ok(key) = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(UNINSTALL_KEY, KEY_READ | KEY_SET_VALUE)
    else {
        return;
    };
    let Ok(location) = key.get_value::<String, _>("InstallLocation") else { return };
    let Some(running_dir) = std::env::current_exe().ok().and_then(|exe| exe.parent().map(Path::to_path_buf)) else {
        return;
    };
    let same_dir = Path::new(&location).canonicalize().ok() == running_dir.canonicalize().ok();
    let current = env!("CARGO_PKG_VERSION");
    if same_dir && key.get_value::<String, _>("DisplayVersion").ok().as_deref() != Some(current) {
        // Fehler hier sind egal: Es geht nur um die Anzeige unter „Apps“.
        let _ = key.set_value("DisplayVersion", &current);
    }
}

/// Fragt nach einem gestarteten Updater: `None`, solange er läuft, danach ob er Erfolg gemeldet hat.
pub type Finished = Box<dyn FnMut() -> Option<bool>>;

pub fn spawn_check(updater: &Path) -> std::io::Result<Finished> {
    spawn(updater, &["--check".to_string()]).map(finished)
}

/// Lädt das Update, während Aegis weiterläuft. Endet Aegis, hört auch der Updater damit auf.
pub fn spawn_download(updater: &Path) -> std::io::Result<Finished> {
    spawn(updater, &["--download".to_string()]).map(finished)
}

fn finished(mut updater: Child) -> Finished {
    Box::new(move || match updater.try_wait() {
        Ok(status) => status.map(|s| s.success()),
        Err(_) => Some(false),
    })
}

/// `--install --wait-pid <eigene PID>`: der Updater wartet, bis diese App beendet ist.
pub fn spawn_install(updater: &Path) -> std::io::Result<()> {
    spawn(updater, &["--install".to_string(), "--wait-pid".to_string(), std::process::id().to_string()]).map(drop)
}

/// Startet den Updater direkt (keine Shell, kein PATH) und wartet nicht auf ihn.
fn spawn(updater: &Path, args: &[String]) -> std::io::Result<Child> {
    let mut command = Command::new(updater);
    command.args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW: kein Konsolenfenster
    }
    command.spawn()
}

#[cfg(test)]
mod tests {
    use super::*;
    use aegis_update::{read_status, Version};

    fn v(s: &str) -> Version {
        s.parse().unwrap()
    }

    fn available(security: bool) -> UpdateStatus {
        UpdateStatus::Available { checked_at: 10, version: v("0.1.1"), security }
    }

    #[test]
    fn banner_hidden_for_none_and_error() {
        assert_eq!(banner_for(None), Banner::Hidden);
        let none = UpdateStatus::None { checked_at: 1 };
        assert_eq!(banner_for(Some(&none)), Banner::Hidden);
        let err = UpdateStatus::Error { checked_at: 1, message: "offline".into(), during_install: false };
        assert_eq!(banner_for(Some(&err)), Banner::Hidden);
    }

    #[test]
    fn banner_tells_security_updates_from_normal_ones() {
        assert_eq!(banner_for(Some(&available(true))), Banner::Security { version: "0.1.1".into() });
        assert_eq!(banner_for(Some(&available(false))), Banner::Update { version: "0.1.1".into() });
    }

    #[test]
    fn banner_stale() {
        let s = UpdateStatus::Stale { checked_at: 5, version: v("0.1.1"), expired_at: 1_700_000_000 };
        assert_eq!(banner_for(Some(&s)), Banner::Stale { since: 1_700_000_000 });
    }

    #[test]
    fn unconfirmed_status_is_shown_and_never_reads_as_up_to_date() {
        let s = UpdateStatus::Unconfirmed { checked_at: 5 };
        assert_eq!(banner_for(Some(&s)), Banner::Unconfirmed);
        assert_eq!(check_notice(&s), None, "der Update-Hinweis zeigt es");
        assert!(banner_text(&Banner::Unconfirmed).unwrap().starts_with("Update-Status nicht bestätigt"));
    }

    #[test]
    fn banner_rejected() {
        let s = UpdateStatus::Rejected { checked_at: 5, version: v("0.1.1"), reason: "Signatur".into() };
        let expected = Banner::Rejected { version: "0.1.1".into(), clock: false };
        assert_eq!(banner_for(Some(&s)), expected);
    }

    #[test]
    fn corrupt_status_shows_nothing() {
        let dir = std::env::temp_dir().join(format!("aegis-app-updates-corrupt-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("update.json");
        std::fs::write(&path, "{ kaputt").unwrap();
        assert_eq!(banner_for(read_status(&path).as_ref()), Banner::Hidden);
    }

    #[test]
    fn banner_texts_are_german_and_exact() {
        assert_eq!(banner_text(&Banner::Hidden), None);
        assert_eq!(
            banner_text(&Banner::Security { version: "0.1.1".into() }).as_deref(),
            Some("Sicherheitsupdate v0.1.1 verfügbar")
        );
        assert_eq!(
            banner_text(&Banner::Update { version: "0.1.1".into() }).as_deref(),
            Some("Neue Version v0.1.1 verfügbar")
        );
        assert_eq!(
            banner_text(&Banner::Stale { since: 1_700_000_000 }).as_deref(),
            Some("Update-Status nicht bestätigt – seit 14.11.2023")
        );
        assert_eq!(
            banner_text(&Banner::Rejected { version: "0.1.1".into(), clock: false }).as_deref(),
            Some("Update v0.1.1 konnte nicht verifiziert werden – nicht installiert")
        );
        assert_eq!(
            banner_text(&Banner::Rejected { version: "0.1.1".into(), clock: true }).as_deref(),
            Some("Update v0.1.1 konnte nicht verifiziert werden – Systemuhr prüfen")
        );
        assert_eq!(
            banner_text(&Banner::InstallFailed { message: "Prüfsumme stimmt nicht: aegis.exe".into() }).as_deref(),
            Some("Update fehlgeschlagen: Prüfsumme stimmt nicht: aegis.exe")
        );
    }

    #[test]
    fn banner_rejected_names_clock() {
        let s =
            UpdateStatus::Rejected { checked_at: 5, version: v("0.1.1"), reason: aegis_update::REASON_CLOCK.into() };
        let expected = Banner::Rejected { version: "0.1.1".into(), clock: true };
        assert_eq!(banner_for(Some(&s)), expected);
    }

    fn install_error(checked_at: u64) -> UpdateStatus {
        UpdateStatus::Error { checked_at, message: "Hash".into(), during_install: true }
    }

    #[test]
    fn install_failure_only_for_recent_install_errors() {
        let now = 10_000;
        assert_eq!(install_failure(Some(&install_error(now)), now).as_deref(), Some("Hash"));
        assert_eq!(install_failure(Some(&install_error(now - 600)), now).as_deref(), Some("Hash"));
        assert_eq!(install_failure(Some(&install_error(now - 601)), now), None, "älter als 10 Minuten");
        let check_error = UpdateStatus::Error { checked_at: now, message: "offline".into(), during_install: false };
        assert_eq!(install_failure(Some(&check_error), now), None, "Fehler einer Prüfung bleibt still");
        assert_eq!(install_failure(Some(&UpdateStatus::None { checked_at: now }), now), None);
        assert_eq!(install_failure(Some(&available(true)), now), None);
        assert_eq!(install_failure(None, now), None);
    }

    #[test]
    fn nothing_installed_only_right_after_the_click() {
        let now = 10_000;
        let found = |checked_at| UpdateStatus::Unconfirmed { checked_at };
        let marked = |checked_at| Some(UpdateStatus::NotInstalled { found: Box::new(found(checked_at)) });
        assert_eq!(nothing_installed(marked(now), now), Some(found(now)));
        assert_eq!(nothing_installed(marked(now - 600), now), Some(found(now - 600)));
        assert_eq!(nothing_installed(marked(now - 601), now), None, "älter als 10 Minuten");
        // Eine gewöhnliche Prüfung, ein gelungenes Update und ein Fehler sind kein leerer Klick.
        for status in [found(now), UpdateStatus::None { checked_at: now }, install_error(now)] {
            assert_eq!(nothing_installed(Some(status), now), None);
        }
        assert_eq!(nothing_installed(None, now), None);
    }

    #[test]
    fn install_failure_banner_comes_first() {
        let security = available(true);
        assert_eq!(select_banner(Some("Hash"), Some(&security)), Banner::InstallFailed { message: "Hash".into() });
        // Nach „Schließen“ (kein Installationsfehler mehr) erscheint der normale Hinweis.
        assert_eq!(select_banner(None, Some(&security)), Banner::Security { version: "0.1.1".into() });
        assert_eq!(select_banner(None, None), Banner::Hidden);
    }

    #[test]
    fn manual_check_notice() {
        assert_eq!(check_notice(&UpdateStatus::None { checked_at: 1 }), Some((NO_UPDATE_NOTICE.to_string(), false)));
        let err =
            UpdateStatus::Error { checked_at: 1, message: "Netzwerkfehler: offline".into(), during_install: false };
        assert_eq!(
            check_notice(&err),
            Some(("Update-Prüfung fehlgeschlagen: Netzwerkfehler: offline".to_string(), true))
        );
        // Diese Ergebnisse zeigt der Update-Hinweis.
        assert_eq!(check_notice(&available(false)), None);
        let rejected = UpdateStatus::Rejected { checked_at: 1, version: v("0.1.1"), reason: "Signatur".into() };
        assert_eq!(check_notice(&rejected), None);
    }

    #[test]
    fn date_formatting() {
        assert_eq!(format_date(0), "01.01.1970");
        assert_eq!(format_date(86_399), "01.01.1970");
        assert_eq!(format_date(86_400), "02.01.1970");
        assert_eq!(format_date(951_782_400), "29.02.2000"); // Schaltjahr (400er-Regel)
        assert_eq!(format_date(1_700_000_000), "14.11.2023");
        assert_eq!(format_date(1_709_164_800), "29.02.2024");
        assert_eq!(format_date(1_709_251_200), "01.03.2024");
        assert_eq!(format_date(4_102_444_799), "31.12.2099");
    }

    #[test]
    fn freshness_is_checked_against_start_time() {
        let s = UpdateStatus::None { checked_at: 100 };
        assert!(!is_fresh(&s, 101));
        assert!(is_fresh(&s, 100));
        assert!(is_fresh(&s, 50));
        // Ein Installationsfehler ist nie das Ergebnis einer Prüfung.
        assert!(!is_fresh(&install_error(100), 50));
        assert!(!is_fresh(&UpdateStatus::NotInstalled { found: Box::new(s) }, 50));
    }
}
