//! `aegis-updater.exe`: einziges Programm von Aegis mit Netzwerkzugriff (nur über curl.exe).
//!
//! `--check` prüft auf Updates, schreibt `update.json` und erneuert eine veraltete Deinstallation;
//! `--download` lädt ein Update und prüft es, während Aegis weiterläuft. Exit-Code 0: vollständig da;
//! `--install --wait-pid <pid>` installiert das geladene Update und startet Aegis neu.
//!
//! Große Dateien lädt der Updater nur, solange Aegis läuft: Installer und Deinstallation könnten ihn sonst
//! nicht ersetzen, und nach dem Schließen soll nichts unbemerkt weiterladen.
#![windows_subsystem = "windows"]

mod fetch;
mod github;
mod install;
#[cfg(test)]
mod testutil;
mod uninstaller;

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use aegis_update::{
    installed, instance,
    instance::{Claim, InstanceLock, Role},
    is_outdated_uninstaller, now, staging_dir, status_path, write_status, Decision, KeySet, Manifest, UpdateError,
    UpdateStatus, APP_EXE,
};

use crate::{
    fetch::{Curl, Fetch},
    github::{check_releases, Checked, ReleaseRef},
    install::{cleanup_old, download_verified, is_complete, replace_files, restore_missing},
};

/// Befehl von der Kommandozeile.
#[derive(Debug, PartialEq)]
enum Command {
    Check,
    Download,
    Install { wait_pid: u32 },
}

fn parse_args(args: &[String]) -> Option<Command> {
    match args {
        [c] if c == "--check" => Some(Command::Check),
        [d] if d == "--download" => Some(Command::Download),
        [i, w, pid] if i == "--install" && w == "--wait-pid" => {
            pid.parse().ok().map(|wait_pid| Command::Install { wait_pid })
        }
        _ => None,
    }
}

/// Bildet die Entscheidung auf die Statusdatei ab.
fn status_from(decision: &Decision, checked_at: u64) -> UpdateStatus {
    match decision {
        Decision::UpToDate => UpdateStatus::None { checked_at },
        Decision::Available { manifest, security } => {
            UpdateStatus::Available { checked_at, version: manifest.version, security: *security }
        }
        Decision::Stale { version, expired_at } => {
            UpdateStatus::Stale { checked_at, version: *version, expired_at: *expired_at }
        }
        Decision::Rejected { version, reason } => {
            UpdateStatus::Rejected { checked_at, version: *version, reason: reason.clone() }
        }
        Decision::Unconfirmed => UpdateStatus::Unconfirmed { checked_at },
    }
}

/// `during_install`: Fehler bei `--install`; die App zeigt ihn nach dem Neustart an.
fn error_status(e: &UpdateError, during_install: bool) -> UpdateStatus {
    UpdateStatus::Error { checked_at: now(), message: e.to_string(), during_install }
}

/// Schreibt den Status; ohne Konsole gibt es niemanden, dem ein Fehler hier zu melden wäre.
fn save_status(status: &UpdateStatus) {
    if let Some(path) = status_path() {
        let _ = write_status(&path, status);
    }
}

/// Ordner von `aegis-updater.exe`: einziges Ziel eines Updates.
fn target_dir() -> Result<PathBuf, UpdateError> {
    let exe = std::env::current_exe().map_err(|e| UpdateError::Io(e.to_string()))?;
    exe.parent().map(Path::to_path_buf).ok_or_else(|| UpdateError::Io("Programmordner unbekannt".into()))
}

/// Meldet das Ende von Aegis. Lief beim Start keins, oder lässt sich die Sperre nicht benutzen, dann nie.
fn aegis_closed(lock: Option<PathBuf>) -> impl Fn() -> bool {
    let lock = lock.filter(|path| instance::is_taken_by_anyone(path));
    move || lock.as_deref().is_some_and(|path| !instance::is_taken_by_anyone(path))
}

fn run_check(fetch: &dyn Fetch, stopped: &dyn Fn() -> bool) {
    let target = target_dir();
    if let Ok(target) = &target {
        cleanup_old(target);
    }
    match check_releases(fetch, installed(), &KeySet::BUILT_IN, now()) {
        Ok(checked) => {
            // Zuerst das Ergebnis: Aegis wartet darauf und soll vom Rest nichts merken.
            save_status(&status_from(&checked.decision, now()));
            if let Ok(target) = &target {
                // Ein Fehler ist hier nicht zu melden: Bis es klappt, warnt Aegis vor der alten Deinstallation.
                let _ = uninstaller::renew(fetch, target, &checked, installed(), &is_outdated_uninstaller);
            }
        }
        Err(_) if stopped() => {} // Aegis ist zu: niemand wartet mehr
        Err(e) => save_status(&error_status(&e, false)),
    }
}

/// Ergebnis von `--download` und `--install`.
#[derive(Debug, PartialEq)]
enum Outcome {
    /// Dateien geladen oder ersetzt.
    Done,
    /// Kein (gültiges) Update mehr verfügbar; Status der erneuten Prüfung.
    NotAvailable(UpdateStatus),
}

/// Prüft erneut, denn `update.json` ist nicht vertrauenswürdig. `Err` innen: kein Update.
fn find_update(fetch: &dyn Fetch, keys: &KeySet) -> Result<Result<(ReleaseRef, Manifest), UpdateStatus>, UpdateError> {
    let Checked { decision, releases, .. } = check_releases(fetch, installed(), keys, now())?;
    let Decision::Available { manifest, .. } = decision else {
        return Ok(Err(status_from(&decision, now())));
    };
    let release = releases.into_iter().find(|r| r.tag == manifest.version).ok_or(UpdateError::WrongVersion)?;
    Ok(Ok((release, manifest)))
}

/// Lädt das Update nach `staging`.
fn download(fetch: &dyn Fetch, staging: &Path, keys: &KeySet) -> Result<Outcome, UpdateError> {
    match find_update(fetch, keys)? {
        Ok((release, manifest)) => download_verified(fetch, &release, &manifest, staging).map(|()| Outcome::Done),
        Err(status) => Ok(Outcome::NotAvailable(status)),
    }
}

/// Setzt das geladene Update ein. Lädt nie selbst eine große Datei: Aegis ist dabei geschlossen, und bei
/// langsamem Netz käme so lange niemand an seine Passwörter.
fn install(fetch: &dyn Fetch, staging: &Path, target: &Path, keys: &KeySet) -> Result<Outcome, UpdateError> {
    cleanup_old(target);
    let (_, manifest) = match find_update(fetch, keys)? {
        Ok(update) => update,
        Err(status) => return Ok(Outcome::NotAvailable(status)),
    };
    if !is_complete(staging, &manifest) {
        return Err(UpdateError::Io(
            "Das Update ist nicht vollständig geladen. Bitte noch einmal aktualisieren.".into(),
        ));
    }
    replace_files(staging, target, &manifest)?;
    let _ = std::fs::remove_dir_all(staging); // Aufräumen; die Installation ist abgeschlossen
    Ok(Outcome::Done)
}

fn staging() -> Result<PathBuf, UpdateError> {
    staging_dir().ok_or_else(|| UpdateError::Io("LOCALAPPDATA fehlt".into()))
}

/// `true`: Das Update liegt geprüft bereit. Sonst steht der Grund in `update.json`.
fn run_download(fetch: &dyn Fetch, stopped: &dyn Fn() -> bool) -> bool {
    /// So lange braucht ein Updater höchstens, um das Ende eines gerade geschlossenen Aegis zu bemerken.
    const PATIENCE: Duration = Duration::from_secs(5);
    let result = staging().and_then(|staging| {
        // Zwei zugleich schrieben sonst in denselben Ordner.
        let lock = instance::claim_within(&staging.with_extension("lock"), Role::Update, PATIENCE);
        if matches!(lock, Claim::Taken(_)) {
            return Err(UpdateError::Io("Das Update wird schon geladen.".into()));
        }
        download(fetch, &staging, &KeySet::BUILT_IN)
    });
    if result == Ok(Outcome::Done) {
        return true;
    }
    if !stopped() {
        save_status(&outcome_status(&result, now()));
    }
    false
}

/// Startet `aegis.exe` aus dem Zielordner.
fn start_aegis(target: &Path) {
    let _ = std::process::Command::new(target.join(APP_EXE)).current_dir(target).spawn();
}

/// Status nach `--download` und `--install`. Die App erkennt daran, dass der Klick nichts installiert hat.
fn outcome_status(result: &Result<Outcome, UpdateError>, at: u64) -> UpdateStatus {
    match result {
        Ok(Outcome::Done) => UpdateStatus::None { checked_at: at },
        Ok(Outcome::NotAvailable(status)) => UpdateStatus::NotInstalled { found: Box::new(status.clone()) },
        Err(e) => UpdateStatus::Error { checked_at: at, message: e.to_string(), during_install: true },
    }
}

/// Aegis läuft nach der Wartezeit noch: nichts ersetzen, kein zweites Fenster starten.
#[derive(Debug, PartialEq)]
struct StillRunning;

/// Wartet auf das Ende von Aegis und hält dann die Sperre, damit es während des Updates niemand startet.
/// `None`: Die Sperre lässt sich hier nicht anlegen; das Update läuft trotzdem.
fn wait_until_alone(wait_pid: u32, lock: Option<&Path>) -> Result<Option<InstanceLock>, StillRunning> {
    const PATIENCE: Duration = Duration::from_secs(2);
    if !wait::for_exit(wait_pid) {
        return Err(StillRunning);
    }
    match lock.map(|path| instance::claim_within(path, Role::Update, PATIENCE)) {
        Some(Claim::Mine(lock)) => Ok(Some(lock)),
        Some(Claim::Taken(_)) => Err(StillRunning),
        Some(Claim::Unavailable) | None => Ok(None),
    }
}

/// So lange dürfen Release-Liste und Manifeste bei `--install` insgesamt brauchen, denn so lange ist Aegis zu.
/// Danach startet es unverändert wieder, und das geladene Update bleibt liegen.
const CLOSED_FOR: Duration = Duration::from_secs(3 * 60);

fn run_install(wait_pid: u32) {
    let target = match target_dir() {
        Ok(t) => t,
        Err(e) => return save_status(&error_status(&e, true)),
    };
    let Ok(lock) = wait_until_alone(wait_pid, instance::lock_path().as_deref()) else {
        return save_status(&UpdateStatus::Error {
            checked_at: now(),
            message: "Aegis wurde nicht rechtzeitig beendet.".into(),
            during_install: true,
        });
    };
    // Aegis ist zu, und der Updater hält die Sperre selbst: Hier gibt es kein Ende von Aegis zu bemerken.
    let fetch = Curl::new(&|| false).within(CLOSED_FOR);
    let result = staging().and_then(|staging| install(&fetch, &staging, &target, &KeySet::BUILT_IN));
    save_status(&outcome_status(&result, now()));
    // Nach einem Abbruch mitten im Ersetzen fehlt aegis.exe womöglich: alte Datei zurückholen.
    restore_missing(&target);
    drop(lock); // sonst hielte das neue Aegis das Update für noch nicht fertig
    start_aegis(&target);
}

/// Warten auf das Ende des Aegis-Prozesses.
mod wait {
    /// Höchstens 60 s; existiert der Prozess nicht (mehr), geht es sofort weiter.
    /// `false`: Der Prozess läuft nach der Wartezeit noch.
    #[cfg(windows)]
    pub fn for_exit(pid: u32) -> bool {
        use windows_sys::Win32::{
            Foundation::{CloseHandle, WAIT_OBJECT_0},
            System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE},
        };
        const TIMEOUT_MS: u32 = 60_000;
        // SAFETY: Reine Win32-Aufrufe mit geprüftem Handle, das genau einmal geschlossen wird.
        unsafe {
            let handle = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
            if handle.is_null() {
                return true; // Prozess gibt es nicht mehr
            }
            let result = WaitForSingleObject(handle, TIMEOUT_MS);
            CloseHandle(handle);
            result == WAIT_OBJECT_0
        }
    }

    #[cfg(not(windows))]
    pub fn for_exit(_pid: u32) -> bool {
        true
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let closed = aegis_closed(instance::lock_path());
    match parse_args(&args) {
        Some(Command::Check) => run_check(&Curl::new(&closed), &closed),
        Some(Command::Download) => {
            if !run_download(&Curl::new(&closed), &closed) {
                std::process::exit(1);
            }
        }
        Some(Command::Install { wait_pid }) => run_install(wait_pid),
        None => std::process::exit(2),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn parse_args_accepts_only_known_commands() {
        assert_eq!(parse_args(&args(&["--check"])), Some(Command::Check));
        assert_eq!(parse_args(&args(&["--download"])), Some(Command::Download));
        assert_eq!(parse_args(&args(&["--install", "--wait-pid", "1234"])), Some(Command::Install { wait_pid: 1234 }));
        for bad in [
            &[][..],
            &["--install"],
            &["--install", "--wait-pid"],
            &["--install", "--wait-pid", "abc"],
            &["--install", "--wait-pid", "-1"],
            &["--check", "--extra"],
            &["--download", "https://evil.example"],
            &["--wait-pid", "1", "--install"],
            &["https://evil.example"],
        ] {
            assert_eq!(parse_args(&args(bad)), None, "{bad:?}");
        }
    }

    #[test]
    fn wait_returns_at_once_for_missing_or_ended_process() {
        // Windows-PIDs sind Vielfache von 4: diese gibt es nie.
        let start = std::time::Instant::now();
        assert!(wait::for_exit(u32::MAX - 2));
        let mut child =
            std::process::Command::new(std::env::current_exe().unwrap()).arg("--unbekannt").spawn().unwrap();
        let pid = child.id();
        assert!(wait::for_exit(pid));
        let _ = child.wait();
        assert!(start.elapsed() < std::time::Duration::from_secs(30));
    }

    #[cfg(windows)]
    #[test]
    fn update_holds_the_lock_unless_aegis_was_started_again() {
        const NO_PROCESS: u32 = u32::MAX - 2;
        let dir = std::env::temp_dir().join(format!("aegis-updater-alone-{}", std::process::id()));
        let path = dir.join(instance::LOCK_NAME);
        let lock = wait_until_alone(NO_PROCESS, Some(&path)).unwrap();
        assert!(lock.is_some());
        assert!(matches!(instance::claim(&path, Role::App), Claim::Taken(Some(o)) if o.role == Role::Update));
        drop(lock);
        let Claim::Mine(_aegis) = instance::claim(&path, Role::App) else { panic!("wieder frei") };
        assert_eq!(wait_until_alone(NO_PROCESS, Some(&path)).unwrap_err(), StillRunning);
        assert!(wait_until_alone(NO_PROCESS, None).unwrap().is_none());
    }

    #[test]
    fn only_the_download_step_loads_program_files() {
        let (key, mut fetch, root) = (Key::new(), FakeFetch::default(), temp_dir("schritte"));
        // `find_update` nimmt die echte Uhrzeit: ein Manifest, das jetzt gilt.
        let mut manifest = test_manifest("99.0.0");
        manifest.issued_at = now() - 1;
        manifest.expires_at = manifest.issued_at + aegis_update::VALIDITY_SECS;
        let entry = publish_manifest(&mut fetch, &key, "v99.0.0", &manifest);
        set_releases(&mut fetch, vec![entry]);
        let public = key.public();
        let (main, staging, target) = ([public.as_str()], root.join("update"), root.join("ziel"));
        let keys = KeySet { main: &main, serial: 0, recovery: &[] };
        std::fs::create_dir_all(&target).unwrap();
        std::fs::write(target.join(APP_EXE), b"alt").unwrap();

        // Ohne geladenes Update bleibt alles beim Alten, statt bei geschlossenem Aegis lange zu laden.
        let counting = CountingFetch::new(&fetch);
        let early = install(&counting, &staging, &target, &keys);
        assert!(early.unwrap_err().to_string().contains("nicht vollständig geladen"));
        assert!(counting.requested(APP_EXE).is_empty());
        assert_eq!(std::fs::read(target.join(APP_EXE)).unwrap(), b"alt");

        assert_eq!(download(&counting, &staging, &keys), Ok(Outcome::Done));
        assert_eq!(std::fs::read(target.join(APP_EXE)).unwrap(), b"alt", "Laden ersetzt noch nichts");
        assert_eq!(install(&counting, &staging, &target, &keys), Ok(Outcome::Done));
        assert_eq!(std::fs::read(target.join(APP_EXE)).unwrap(), APP);
        assert_eq!(counting.requested(APP_EXE).len(), 1, "nur einmal geladen");
        assert!(!staging.exists());
    }

    #[cfg(windows)]
    #[test]
    fn closing_aegis_is_noticed() {
        let path = temp_dir("geschlossen").join(instance::LOCK_NAME);
        assert!(!aegis_closed(Some(path.clone()))(), "ohne Aegis gestartet: nie abbrechen");
        assert!(!aegis_closed(None)());
        let Claim::Mine(aegis) = instance::claim(&path, Role::App) else { panic!("frei") };
        let closed = aegis_closed(Some(path));
        assert!(!closed());
        drop(aegis);
        assert!(closed());
    }

    #[test]
    fn install_without_update_is_marked_with_what_was_found() {
        let found = UpdateStatus::Unconfirmed { checked_at: 7 };
        assert_eq!(
            outcome_status(&Ok(Outcome::NotAvailable(found.clone())), 8),
            UpdateStatus::NotInstalled { found: Box::new(found) }
        );
        // Nach einem gelungenen Update gibt es nichts zu melden.
        assert_eq!(outcome_status(&Ok(Outcome::Done), 8), UpdateStatus::None { checked_at: 8 });
    }

    #[test]
    fn status_maps_decisions() {
        assert_eq!(status_from(&Decision::UpToDate, 7), UpdateStatus::None { checked_at: 7 });
        assert_eq!(
            status_from(&Decision::Available { manifest: test_manifest("0.2.0"), security: true }, 7),
            UpdateStatus::Available { checked_at: 7, version: v("0.2.0"), security: true }
        );
        assert_eq!(
            status_from(&Decision::Stale { version: v("0.2.0"), expired_at: 5 }, 7),
            UpdateStatus::Stale { checked_at: 7, version: v("0.2.0"), expired_at: 5 }
        );
        assert_eq!(
            status_from(&Decision::Rejected { version: v("0.2.0"), reason: "Signatur".into() }, 7),
            UpdateStatus::Rejected { checked_at: 7, version: v("0.2.0"), reason: "Signatur".into() }
        );
        assert_eq!(status_from(&Decision::Unconfirmed, 7), UpdateStatus::Unconfirmed { checked_at: 7 });
    }
}
