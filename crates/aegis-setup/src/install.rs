//! Installieren und Deinstallieren: Programmdateien, Verknüpfungen und der Eintrag unter „Apps“.
//!
//! Installiert wird pro Benutzer (Standard: `%LOCALAPPDATA%\Programs\Aegis`), ohne Adminrechte.
//! Nur so kann der Updater später `aegis.exe` ersetzen, ohne eine UAC-Abfrage auszulösen.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use aegis_update::{instance, Version, APP_EXE, UNINSTALL_KEY, UPDATER_EXE};

use crate::payload::Payload;

const DISPLAY_NAME: &str = "Aegis";
const PUBLISHER: &str = "Aegis";
const REPO_URL: &str = "https://github.com/fabianh854-sketch/Aegis";
const SHELL_FOLDERS_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders";
const SHORTCUT: &str = "Aegis.lnk";
pub const UNINSTALLER: &str = "uninstall.exe";
/// Auch ein Aegis aus einem anderen Ordner (z. B. das Zip) zählt: Es benutzt denselben Tresor.
const RUNNING: &str = "Aegis läuft gerade. Bitte Aegis schließen und erneut versuchen.";
/// Alles, was im Programmordner von Aegis stammt. Nur diese Dateien (und ihre `.new`/`.old`-Reste
/// vom Updater) löscht die Deinstallation; der Ordner selbst nur, wenn er danach leer ist.
const OWN_FILES: [&str; 3] = [APP_EXE, UPDATER_EXE, UNINSTALLER];

/// Orte, an denen Aegis etwas ablegt. In Tests zeigen sie in einen Temp-Ordner.
#[derive(Debug, Clone)]
pub struct Places {
    pub default_dir: PathBuf,
    pub start_menu: PathBuf,
    pub desktop: PathBuf,
    /// `%LOCALAPPDATA%\Aegis`: Zwischenablage des Updaters (`update`), gemerkter Stand und Zusatznummer des Tresors.
    pub local_data: PathBuf,
    /// `%APPDATA%\Aegis`: Tresor, Einstellungen, Update-Status.
    pub roaming_data: PathBuf,
}

impl Places {
    pub fn current() -> Result<Places, String> {
        let env_dir = |name: &str| {
            std::env::var_os(name)
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
                .ok_or_else(|| format!("Umgebungsvariable {name} fehlt"))
        };
        let local = env_dir("LOCALAPPDATA")?;
        let roaming = env_dir("APPDATA")?;
        let desktop = desktop_dir().unwrap_or(env_dir("USERPROFILE")?.join("Desktop"));
        Ok(Places {
            default_dir: local.join("Programs").join("Aegis"),
            start_menu: roaming.join(r"Microsoft\Windows\Start Menu\Programs"),
            desktop,
            local_data: local.join("Aegis"),
            roaming_data: roaming.join("Aegis"),
        })
    }
}

/// Was installiert werden soll.
#[derive(Debug, Clone)]
pub struct Options {
    pub dir: PathBuf,
    pub start_menu: bool,
    pub desktop: bool,
}

/// Schritte der Installation, für die Fortschrittsanzeige.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Step {
    Files,
    Shortcuts,
    Register,
}

/// Bereits installierte Version laut Eintrag unter „Apps“.
#[derive(Debug, Clone)]
pub struct Existing {
    pub dir: PathBuf,
    pub version: String,
}

pub fn find_existing() -> Option<Existing> {
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};
    let key = RegKey::predef(HKEY_CURRENT_USER).open_subkey(UNINSTALL_KEY).ok()?;
    let dir: String = key.get_value("InstallLocation").ok()?;
    let version: String = key.get_value("DisplayVersion").unwrap_or_default();
    Some(Existing { dir: PathBuf::from(dir), version })
}

/// Warum dieser Installer die vorhandene Version nicht ersetzen darf; `None`, wenn nichts dagegen
/// spricht. Wie beim Updater gibt es kein Downgrade: Es brächte geschlossene Sicherheitslücken zurück.
/// Fehlt das Programm im eingetragenen Ordner, wird nichts Neueres ersetzt.
pub fn downgrade_problem(existing: &Existing, new: Version) -> Option<String> {
    let installed: Version = existing.version.parse().ok()?;
    (installed > new && existing.dir.join(APP_EXE).is_file()).then(|| {
        format!(
            "Installiert ist bereits Aegis v{installed}. Dieser Installer enthält die ältere Version v{new} \
             und könnte geschlossene Sicherheitslücken zurückbringen. Bitte den neuesten Installer \
             von der Release-Seite verwenden."
        )
    })
}

/// Installiert oder aktualisiert. `register`: Eintrag unter „Apps“ schreiben (in Tests aus).
/// `setup_exe` wird als Deinstallationsprogramm in den Programmordner kopiert.
pub fn install(
    payload: &Payload,
    opts: &Options,
    places: &Places,
    setup_exe: &Path,
    register: bool,
    progress: &mut dyn FnMut(Step),
) -> Result<(), String> {
    if !opts.dir.is_absolute() {
        return Err("Bitte einen vollständigen Zielordner angeben, z. B. C:\\Programme\\Aegis.".into());
    }

    refuse_while_running(places)?;

    progress(Step::Files);
    fs::create_dir_all(&opts.dir).map_err(|e| format!("Zielordner konnte nicht angelegt werden: {e}"))?;
    let uninstaller = fs::read(setup_exe).map_err(|e| format!("Installer konnte nicht gelesen werden: {e}"))?;
    replace_files(&opts.dir, &[(APP_EXE, payload.app), (UPDATER_EXE, payload.updater), (UNINSTALLER, &uninstaller)])?;

    progress(Step::Shortcuts);
    let app = opts.dir.join(APP_EXE);
    for (wanted, folder) in [(opts.start_menu, &places.start_menu), (opts.desktop, &places.desktop)] {
        let link = folder.join(SHORTCUT);
        if wanted {
            create_shortcut(&app, &link)?;
        } else {
            remove_if_exists(&link)?; // abgewählt: eine Verknüpfung aus einer früheren Installation entfernen
        }
    }

    progress(Step::Register);
    if register {
        register_app(payload, &opts.dir)?;
    }
    Ok(())
}

/// Läuft Aegis oder gerade ein Update, bleibt alles, wie es ist.
fn refuse_while_running(places: &Places) -> Result<(), String> {
    let running = instance::is_taken_by_anyone(&places.local_data.join(instance::LOCK_NAME));
    if running {
        Err(RUNNING.into())
    } else {
        Ok(())
    }
}

/// Schreibt erst alle Dateien als `.new`, sichert die alten als `.old` und ersetzt sie dann. Läuft
/// Aegis gerade, scheitert schon das erste Ersetzen. Jede Störung stellt den alten Stand wieder her,
/// damit nie Programmdateien aus zwei Versionen nebeneinander liegen.
fn replace_files(dir: &Path, files: &[(&str, &[u8])]) -> Result<(), String> {
    let staged: Vec<Staged> = files.iter().map(|(name, _)| Staged::new(dir, name)).collect();
    let result = write_and_swap(&staged, files);
    // Bei Erfolg wie bei Fehlern nichts liegen lassen. Eine `.old`, die sich nicht zurückspielen ließ,
    // bleibt: Sie ist die einzige Kopie der alten Datei.
    for file in &staged {
        let _ = fs::remove_file(&file.new);
        if file.target.exists() && !matches!(&result, Err((_, kept)) if kept.contains(&file.old)) {
            let _ = fs::remove_file(&file.old);
        }
    }
    result.map_err(|(problem, _)| problem)
}

/// Pfade einer Programmdatei während des Ersetzens.
struct Staged {
    new: PathBuf,
    old: PathBuf,
    target: PathBuf,
}

impl Staged {
    fn new(dir: &Path, name: &str) -> Self {
        Self { new: dir.join(format!("{name}.new")), old: dir.join(format!("{name}.old")), target: dir.join(name) }
    }
}

/// Fehler: die Meldung und alle `.old`-Dateien, die sich nicht zurückspielen ließen.
fn write_and_swap(staged: &[Staged], files: &[(&str, &[u8])]) -> Result<(), (String, Vec<PathBuf>)> {
    for (file, (name, data)) in staged.iter().zip(files) {
        fs::write(&file.new, data).map_err(|e| (format!("{name} konnte nicht geschrieben werden: {e}"), Vec::new()))?;
    }
    // Kopieren statt umbenennen: Eine laufende .exe ließe sich umbenennen, und Aegis liefe unbemerkt weiter.
    let mut had_old = Vec::with_capacity(staged.len());
    for (file, (name, _)) in staged.iter().zip(files) {
        match fs::copy(&file.target, &file.old) {
            Ok(_) => had_old.push(true),
            Err(e) if e.kind() == io::ErrorKind::NotFound => had_old.push(false),
            Err(e) => return Err((format!("{name} konnte nicht gesichert werden: {e}"), Vec::new())),
        }
    }
    for (done, file) in staged.iter().enumerate() {
        let Err(e) = fs::rename(&file.new, &file.target) else { continue };
        let mut problem = if is_in_use(&e) {
            RUNNING.to_string()
        } else {
            format!("{} konnte nicht ersetzt werden: {e}", file.target.display())
        };
        let mut kept = Vec::new();
        for (file, had_old) in staged[..done].iter().zip(&had_old).rev() {
            let restored = if *had_old { fs::rename(&file.old, &file.target) } else { fs::remove_file(&file.target) };
            if let Err(e) = restored {
                problem.push_str(&format!(" {} konnte nicht wiederhergestellt werden: {e}", file.target.display()));
                if *had_old {
                    kept.push(file.old.clone());
                }
            }
        }
        return Err((problem, kept));
    }
    Ok(())
}

/// Windows meldet eine gerade laufende .exe als „Zugriff verweigert“ oder „wird verwendet“.
fn is_in_use(e: &io::Error) -> bool {
    matches!(e.raw_os_error(), Some(5) | Some(32)) || e.kind() == io::ErrorKind::PermissionDenied
}

fn create_shortcut(target: &Path, link: &Path) -> Result<(), String> {
    if let Some(parent) = link.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Ordner für Verknüpfung fehlt: {e}"))?;
    }
    let mut shortcut = mslnk::ShellLink::new(target).map_err(|e| format!("Verknüpfung: {e:?}"))?;
    shortcut.set_name(Some("Aegis – lokaler Passwort-Tresor".into()));
    shortcut.create_lnk(link).map_err(|e| format!("Verknüpfung {} konnte nicht angelegt werden: {e:?}", link.display()))
}

fn register_app(payload: &Payload, dir: &Path) -> Result<(), String> {
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};
    let err = |e: io::Error| format!("Eintrag unter „Apps“ konnte nicht geschrieben werden: {e}");
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(UNINSTALL_KEY).map_err(err)?;
    let dir_text = dir.display().to_string();
    let app = dir.join(APP_EXE).display().to_string();
    let uninstall = format!("\"{}\" --uninstall", dir.join(UNINSTALLER).display());
    let strings = [
        ("DisplayName", DISPLAY_NAME.to_string()),
        ("DisplayVersion", payload.version.to_string()),
        ("Publisher", PUBLISHER.to_string()),
        ("DisplayIcon", format!("{app},0")),
        ("InstallLocation", dir_text),
        ("UninstallString", uninstall),
        ("URLInfoAbout", REPO_URL.to_string()),
        ("HelpLink", format!("{REPO_URL}#readme")),
    ];
    for (name, value) in &strings {
        key.set_value(name, value).map_err(err)?;
    }
    key.set_value("EstimatedSize", &payload.size_kib()).map_err(err)?;
    key.set_value("NoModify", &1u32).map_err(err)?;
    key.set_value("NoRepair", &1u32).map_err(err)?;
    Ok(())
}

/// Desktop-Ordner laut Windows (kann z. B. nach OneDrive umgeleitet sein).
fn desktop_dir() -> Option<PathBuf> {
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};
    let key = RegKey::predef(HKEY_CURRENT_USER).open_subkey(SHELL_FOLDERS_KEY).ok()?;
    let raw: String = key.get_value("Desktop").ok()?;
    Some(PathBuf::from(expand_env(&raw)))
}

/// Ersetzt `%NAME%` durch die Umgebungsvariable (für REG_EXPAND_SZ-Werte). Unbekannte bleiben stehen.
fn expand_env(raw: &str) -> String {
    let mut out = String::new();
    let mut rest = raw;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('%') {
            Some(end) => {
                let name = &after[..end];
                match std::env::var(name) {
                    Ok(value) if !name.is_empty() => out.push_str(&value),
                    _ => out.push_str(&rest[start..start + end + 2]),
                }
                rest = &after[end + 1..];
            }
            None => {
                out.push_str(&rest[start..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

/// Entfernt Aegis. `remove_data` löscht zusätzlich Tresor, Einstellungen (`%APPDATA%\Aegis`),
/// den gemerkten Stand und die Zusatznummer (`%LOCALAPPDATA%\Aegis`).
pub fn uninstall(dir: &Path, places: &Places, remove_data: bool, unregister: bool) -> Result<(), String> {
    refuse_while_running(places)?;
    // Zuerst aegis.exe: Läuft Aegis (bis v0.4.0 ohne Sperre) noch, bricht die Deinstallation ab, bevor sich etwas ändert.
    for name in OWN_FILES {
        for file in [name.to_string(), format!("{name}.new"), format!("{name}.old")] {
            remove_if_exists(&dir.join(&file)).map_err(|e| {
                if file == APP_EXE && e.contains("Zugriff") {
                    RUNNING.to_string()
                } else {
                    e
                }
            })?;
        }
    }
    let _ = fs::remove_dir(dir); // nur wenn leer: fremde Dateien im Ordner bleiben unangetastet

    for folder in [&places.start_menu, &places.desktop] {
        remove_if_exists(&folder.join(SHORTCUT))?;
    }
    if remove_data {
        remove_dir_if_exists(&places.local_data)?;
        remove_dir_if_exists(&places.roaming_data)?;
    } else {
        // Bleibt der Tresor, bleiben auch gemerkter Stand (`vault-state.dat`) und Zusatznummer (`vault-key.dat`):
        // Sonst könnte Aegis nach einer Neuinstallation eine ältere Tresordatei nicht mehr erkennen,
        // und ein Tresor mit Zusatznummer ginge nur noch mit dem Notfallcode auf.
        remove_dir_if_exists(&places.local_data.join("update"))?;
        let _ = fs::remove_dir(&places.local_data); // nur wenn leer
    }
    if unregister {
        use winreg::{enums::HKEY_CURRENT_USER, RegKey};
        match RegKey::predef(HKEY_CURRENT_USER).delete_subkey_all(UNINSTALL_KEY) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => {
                return Err(format!("Eintrag unter „Apps“ konnte nicht entfernt werden: {e}"))
            }
            _ => {}
        }
    }
    Ok(())
}

fn remove_if_exists(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => {
            let what = if is_in_use(&e) { "Zugriff verweigert" } else { "Fehler" };
            Err(format!("{} konnte nicht gelöscht werden ({what}: {e})", path.display()))
        }
        _ => Ok(()),
    }
}

fn remove_dir_if_exists(path: &Path) -> Result<(), String> {
    match fs::remove_dir_all(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => {
            Err(format!("{} konnte nicht gelöscht werden: {e}", path.display()))
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("aegis-setup-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn places(root: &Path) -> Places {
        Places {
            default_dir: root.join("Programs").join("Aegis"),
            start_menu: root.join("StartMenu"),
            desktop: root.join("Desktop"),
            local_data: root.join("Local").join("Aegis"),
            roaming_data: root.join("Roaming").join("Aegis"),
        }
    }

    fn payload() -> Payload {
        Payload { version: "1.2.3".parse().unwrap(), app: b"app-v1", updater: b"updater-v1" }
    }

    fn run(root: &Path, opts: &Options) -> Result<Vec<Step>, String> {
        let setup = root.join("setup.exe");
        fs::write(&setup, b"setup").unwrap();
        let mut steps = Vec::new();
        install(&payload(), opts, &places(root), &setup, false, &mut |s| steps.push(s))?;
        Ok(steps)
    }

    #[test]
    fn install_writes_files_and_shortcuts() {
        let root = temp("install");
        let p = places(&root);
        let opts = Options { dir: p.default_dir.clone(), start_menu: true, desktop: true };
        assert_eq!(run(&root, &opts).unwrap(), vec![Step::Files, Step::Shortcuts, Step::Register]);
        assert_eq!(fs::read(p.default_dir.join("aegis.exe")).unwrap(), b"app-v1");
        assert_eq!(fs::read(p.default_dir.join("aegis-updater.exe")).unwrap(), b"updater-v1");
        assert_eq!(fs::read(p.default_dir.join(UNINSTALLER)).unwrap(), b"setup");
        assert!(p.start_menu.join(SHORTCUT).is_file());
        assert!(p.desktop.join(SHORTCUT).is_file());
        // Keine .new-Reste.
        let names: Vec<_> = fs::read_dir(&p.default_dir).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(names.len(), 3, "{names:?}");
    }

    #[test]
    fn reinstall_without_desktop_removes_old_shortcut() {
        let root = temp("reinstall");
        let p = places(&root);
        run(&root, &Options { dir: p.default_dir.clone(), start_menu: true, desktop: true }).unwrap();
        run(&root, &Options { dir: p.default_dir.clone(), start_menu: true, desktop: false }).unwrap();
        assert!(p.start_menu.join(SHORTCUT).is_file());
        assert!(!p.desktop.join(SHORTCUT).exists());
    }

    #[test]
    fn older_installer_never_replaces_a_newer_version() {
        let dir = temp("downgrade");
        fs::write(dir.join("aegis.exe"), b"neu").unwrap();
        let existing = |version: &str| Existing { dir: dir.clone(), version: version.into() };
        let new: Version = "0.3.9".parse().unwrap();
        let problem = downgrade_problem(&existing("0.3.10"), new).unwrap();
        assert!(problem.contains("v0.3.10") && problem.contains("v0.3.9"), "{problem}");
        for allowed in ["0.3.9", "0.3.8", "", "unbekannt"] {
            assert_eq!(downgrade_problem(&existing(allowed), new), None, "{allowed:?}");
        }
        // Programm von Hand gelöscht, nur der Eintrag unter „Apps“ ist noch da.
        fs::remove_file(dir.join("aegis.exe")).unwrap();
        assert_eq!(downgrade_problem(&existing("0.3.10"), new), None);
    }

    fn file_names(dir: &Path) -> Vec<String> {
        let mut names: Vec<_> =
            fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        names
    }

    #[test]
    fn update_leaves_no_backup_files() {
        let dir = temp("no-leftovers");
        replace_files(&dir, &[("aegis.exe", b"alt"), ("aegis-updater.exe", b"alt")]).unwrap();
        replace_files(&dir, &[("aegis.exe", b"neu"), ("aegis-updater.exe", b"neu")]).unwrap();
        assert_eq!(fs::read(dir.join("aegis.exe")).unwrap(), b"neu");
        assert_eq!(file_names(&dir), ["aegis-updater.exe", "aegis.exe"]);
    }

    /// Die zweite Datei ist gesperrt: Die schon ersetzte erste und die neu dazugekommene müssen zurück.
    #[cfg(windows)]
    #[test]
    fn failed_update_restores_every_file() {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_SHARE_READ: u32 = 1;
        let dir = temp("rollback");
        fs::write(dir.join("aegis.exe"), b"alt").unwrap();
        fs::write(dir.join("aegis-updater.exe"), b"alt").unwrap();
        // Lesbar, aber nicht ersetzbar, wie eine laufende .exe.
        let lock =
            fs::OpenOptions::new().read(true).share_mode(FILE_SHARE_READ).open(dir.join("aegis-updater.exe")).unwrap();
        let files: [(&str, &[u8]); 3] = [("aegis.exe", b"neu"), (UNINSTALLER, b"neu"), ("aegis-updater.exe", b"neu")];
        let problem = replace_files(&dir, &files).unwrap_err();
        drop(lock);
        assert!(problem.contains("Aegis läuft gerade"), "{problem}");
        assert_eq!(fs::read(dir.join("aegis.exe")).unwrap(), b"alt");
        assert_eq!(fs::read(dir.join("aegis-updater.exe")).unwrap(), b"alt");
        assert_eq!(file_names(&dir), ["aegis-updater.exe", "aegis.exe"]);
    }

    #[test]
    fn relative_target_is_refused() {
        let root = temp("relative");
        let err = run(&root, &Options { dir: "Aegis".into(), start_menu: false, desktop: false }).unwrap_err();
        assert!(err.contains("vollständigen Zielordner"), "{err}");
    }

    #[test]
    fn uninstall_keeps_vault_unless_asked_and_foreign_files() {
        let root = temp("uninstall");
        let p = places(&root);
        run(&root, &Options { dir: p.default_dir.clone(), start_menu: true, desktop: true }).unwrap();
        fs::create_dir_all(&p.roaming_data).unwrap();
        fs::write(p.roaming_data.join("vault.aegis"), b"geheim").unwrap();
        fs::create_dir_all(p.local_data.join("update")).unwrap();
        fs::write(p.local_data.join("vault-state.dat"), b"stand").unwrap();
        fs::write(p.local_data.join("vault-key.dat"), b"zusatznummer").unwrap();
        fs::write(p.default_dir.join("aegis.exe.old"), b"alt").unwrap();

        uninstall(&p.default_dir, &p, false, false).unwrap();
        assert!(!p.default_dir.exists(), "leerer Programmordner wird entfernt");
        assert!(!p.start_menu.join(SHORTCUT).exists() && !p.desktop.join(SHORTCUT).exists());
        assert!(!p.local_data.join("update").exists());
        assert!(p.roaming_data.join("vault.aegis").is_file(), "Tresor bleibt ohne ausdrückliche Wahl");
        assert!(p.local_data.join("vault-state.dat").is_file(), "und mit ihm sein gemerkter Stand");
        assert!(p.local_data.join("vault-key.dat").is_file(), "und seine Zusatznummer, sonst ginge er nicht mehr auf");

        uninstall(&p.default_dir, &p, true, false).unwrap();
        assert!(!p.roaming_data.exists() && !p.local_data.exists(), "mit Wahl wird der Tresor gelöscht");
    }

    #[cfg(windows)]
    #[test]
    fn nothing_changes_while_aegis_runs_from_another_folder() {
        let root = temp("running");
        let p = places(&root);
        let opts = Options { dir: p.default_dir.clone(), start_menu: true, desktop: false };
        run(&root, &opts).unwrap();
        fs::write(p.default_dir.join("aegis.exe"), b"bisher").unwrap();
        fs::create_dir_all(&p.roaming_data).unwrap();
        fs::write(p.roaming_data.join("vault.aegis"), b"geheim").unwrap();

        let lock = instance::claim(&p.local_data.join(instance::LOCK_NAME), instance::Role::App);
        assert_eq!(run(&root, &opts).unwrap_err(), RUNNING);
        assert_eq!(uninstall(&p.default_dir, &p, true, false).unwrap_err(), RUNNING);
        assert_eq!(fs::read(p.default_dir.join("aegis.exe")).unwrap(), b"bisher");
        assert!(p.roaming_data.join("vault.aegis").is_file() && p.start_menu.join(SHORTCUT).is_file());

        drop(lock);
        uninstall(&p.default_dir, &p, true, false).unwrap();
        assert!(!p.default_dir.exists() && !p.local_data.exists());
    }

    #[test]
    fn uninstall_never_deletes_foreign_files() {
        let root = temp("foreign");
        let dir = root.join("Eigener Ordner");
        let p = places(&root);
        run(&root, &Options { dir: dir.clone(), start_menu: false, desktop: false }).unwrap();
        fs::write(dir.join("notizen.txt"), b"meins").unwrap();
        uninstall(&dir, &p, false, false).unwrap();
        assert_eq!(fs::read(dir.join("notizen.txt")).unwrap(), b"meins");
        assert!(!dir.join("aegis.exe").exists());
    }

    #[test]
    fn env_expansion() {
        std::env::set_var("AEGIS_SETUP_TEST_VAR", r"C:\Nutzer");
        assert_eq!(expand_env(r"%AEGIS_SETUP_TEST_VAR%\Desktop"), r"C:\Nutzer\Desktop");
        assert_eq!(expand_env(r"%GIBT_ES_NICHT_123%\x"), r"%GIBT_ES_NICHT_123%\x");
        assert_eq!(expand_env("100%"), "100%");
        assert_eq!(expand_env("ohne"), "ohne");
    }
}
