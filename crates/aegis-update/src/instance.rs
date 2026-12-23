//! Nur ein Aegis zur Zeit: Wer läuft oder gerade aktualisiert, hält `%LOCALAPPDATA%\Aegis\running.lock` offen.
//!
//! Eine Datei statt eines benannten Windows-Objekts: Sie gilt für alle Anmeldungen desselben Benutzers,
//! und fremde Benutzer kommen nicht an sie heran. Windows gibt sie auch nach einem Absturz sofort frei.
//! Sie enthält nur Aufgabe und Prozessnummer; Befehle nimmt ein laufendes Aegis darüber nicht entgegen.

use std::{
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

pub const LOCK_NAME: &str = "running.lock";
/// Pause zwischen zwei Versuchen, die Sperre zu bekommen.
pub const RETRY_EVERY: Duration = Duration::from_millis(50);

/// Wer die Sperre hält.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    App,
    /// Der Updater, während er lädt und die Programmdateien ersetzt.
    Update,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Owner {
    pub role: Role,
    pub pid: u32,
}

impl Owner {
    fn parse(text: &str) -> Option<Owner> {
        let (role, pid) = text.split_once(' ')?;
        let role = match role {
            "app" => Role::App,
            "update" => Role::Update,
            _ => return None,
        };
        Some(Owner { role, pid: pid.parse().ok()? })
    }

    fn encode(self) -> String {
        let role = match self.role {
            Role::App => "app",
            Role::Update => "update",
        };
        format!("{role} {}", self.pid)
    }
}

/// Die Sperre gilt, solange dieser Wert lebt.
#[must_use]
#[derive(Debug)]
pub struct InstanceLock {
    _file: File,
}

#[derive(Debug)]
pub enum Claim {
    Mine(InstanceLock),
    /// `None`: Der andere hat sich gerade erst angemeldet, oder die Datei ist nicht lesbar.
    Taken(Option<Owner>),
    /// Die Datei lässt sich nicht anlegen. Das heißt nicht, dass schon ein Aegis läuft.
    Unavailable,
}

/// `%LOCALAPPDATA%\Aegis\running.lock`
pub fn lock_path() -> Option<PathBuf> {
    crate::status::local_dir().map(|d| d.join(LOCK_NAME))
}

/// Ein Versuch, die Sperre zu bekommen.
pub fn claim(path: &Path, role: Role) -> Claim {
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir); // scheitert das, scheitert auch das Öffnen
    }
    match open_exclusive(path, true) {
        Ok(mut file) => {
            let owner = Owner { role, pid: std::process::id() };
            // Ohne Inhalt gilt die Sperre trotzdem; ein zweiter Start findet dann nur das Fenster nicht.
            let _ = file.write_all(owner.encode().as_bytes());
            Claim::Mine(InstanceLock { _file: file })
        }
        Err(e) if is_taken(&e) => Claim::Taken(fs::read_to_string(path).ok().and_then(|t| Owner::parse(&t))),
        Err(_) => Claim::Unavailable,
    }
}

/// Versucht es bis zu `patience` lang: Ein gerade beendetes Aegis gibt die Datei einen Moment später frei.
pub fn claim_within(path: &Path, role: Role, patience: Duration) -> Claim {
    let start = Instant::now();
    loop {
        let claim = claim(path, role);
        if matches!(claim, Claim::Mine(_)) || start.elapsed() >= patience {
            return claim;
        }
        std::thread::sleep(RETRY_EVERY);
    }
}

/// Läuft gerade ein Aegis oder ein Update? Legt nichts an.
pub fn is_taken_by_anyone(path: &Path) -> bool {
    matches!(open_exclusive(path, false), Err(e) if is_taken(&e))
}

/// Öffnet die Datei so, dass andere sie nur lesen können. Nach dem Schließen löscht Windows sie.
#[cfg(windows)]
fn open_exclusive(path: &Path, create: bool) -> io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_SHARE_READ: u32 = 1;
    const FILE_FLAG_DELETE_ON_CLOSE: u32 = 0x0400_0000;
    fs::OpenOptions::new()
        .write(true)
        .create(create)
        .truncate(create)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_DELETE_ON_CLOSE)
        .open(path)
}

/// Aegis läuft nur unter Windows; anderswo gibt es keine Sperre.
#[cfg(not(windows))]
fn open_exclusive(_path: &Path, _create: bool) -> io::Result<File> {
    Err(io::ErrorKind::Unsupported.into())
}

fn is_taken(e: &io::Error) -> bool {
    const ERROR_SHARING_VIOLATION: i32 = 32;
    e.raw_os_error() == Some(ERROR_SHARING_VIOLATION)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn owner_survives_the_file_and_rejects_everything_else() {
        for owner in [Owner { role: Role::App, pid: 4 }, Owner { role: Role::Update, pid: u32::MAX }] {
            assert_eq!(Owner::parse(&owner.encode()), Some(owner));
        }
        for bad in ["", "app", "app ", "app -1", "app 1 2", "app 4294967296", "cmd 4", "App 4"] {
            assert_eq!(Owner::parse(bad), None, "{bad:?}");
        }
    }

    #[cfg(windows)]
    mod lock {
        use super::*;

        fn temp_lock(name: &str) -> PathBuf {
            let dir = std::env::temp_dir().join(format!("aegis-instance-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            dir.join("Aegis").join(LOCK_NAME)
        }

        #[test]
        fn only_one_holds_it_and_the_file_goes_with_it() {
            let path = temp_lock("one");
            assert!(!is_taken_by_anyone(&path) && !path.exists(), "Nachsehen legt nichts an");
            let Claim::Mine(lock) = claim(&path, Role::App) else { panic!("frei") };
            let me = Owner { role: Role::App, pid: std::process::id() };
            assert!(matches!(claim(&path, Role::Update), Claim::Taken(Some(owner)) if owner == me));
            assert!(is_taken_by_anyone(&path));
            assert!(fs::remove_file(&path).is_err(), "niemand kann die Datei unter Aegis wegziehen");
            drop(lock);
            assert!(!path.exists() && !is_taken_by_anyone(&path));
            assert!(matches!(claim(&path, Role::Update), Claim::Mine(_)));
        }

        #[test]
        fn file_left_after_a_power_cut_does_not_block() {
            let path = temp_lock("leftover");
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, "app 1234 und ein längerer Rest").unwrap();
            let Claim::Mine(_lock) = claim(&path, Role::App) else { panic!("frei") };
            assert_eq!(fs::read_to_string(&path).unwrap(), format!("app {}", std::process::id()));
        }

        #[test]
        fn waits_for_an_ending_aegis() {
            let path = temp_lock("wait");
            let Claim::Mine(lock) = claim(&path, Role::App) else { panic!("frei") };
            assert!(matches!(claim_within(&path, Role::Update, Duration::ZERO), Claim::Taken(_)));
            let ending = std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(200));
                drop(lock);
            });
            assert!(matches!(claim_within(&path, Role::Update, Duration::from_secs(10)), Claim::Mine(_)));
            ending.join().unwrap();
        }

        #[test]
        fn unusable_folder_is_not_a_running_aegis() {
            let path = temp_lock("unusable");
            fs::create_dir_all(path.parent().unwrap().parent().unwrap()).unwrap();
            fs::write(path.parent().unwrap(), b"Datei statt Ordner").unwrap();
            assert!(matches!(claim(&path, Role::App), Claim::Unavailable));
            assert!(!is_taken_by_anyone(&path));
        }
    }
}
