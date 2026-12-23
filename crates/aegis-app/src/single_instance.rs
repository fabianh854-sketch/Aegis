//! Ein zweiter Start öffnet kein zweites Aegis, sondern holt das offene Fenster nach vorn.
//!
//! Das laufende Aegis merkt davon nichts außer dem Klick: Es nimmt keine Befehle entgegen und bleibt
//! gesperrt, wenn es gesperrt war.

use std::time::Duration;

use aegis_update::instance::{self, Claim, InstanceLock, Owner, Role, RETRY_EVERY};

/// Nach dem ersten Start dauert es einen Moment, bis das Fenster da ist.
const WINDOW_PATIENCE: Duration = Duration::from_secs(10);
/// Eine gerade freigegebene Datei ist kurz nicht zu öffnen.
const FILE_PATIENCE: Duration = Duration::from_secs(1);

/// Was dieser Start tun soll.
#[derive(Debug)]
pub enum Start {
    /// `None`: Die Sperre lässt sich hier nicht anlegen. Aegis startet dann ungeschützt, statt den Nutzer
    /// auszusperren; `Session` verhindert weiterhin, dass zwei Fenster einander überschreiben.
    Run(Option<InstanceLock>),
    /// Das offene Fenster ist vorn.
    Shown,
    /// Der Updater ersetzt gerade die Programmdateien und startet Aegis danach selbst.
    Updating,
    /// Es läuft schon ein Aegis, aber ohne erreichbares Fenster.
    NoWindow,
}

/// Vor allem anderen aufrufen: Bis dahin darf Aegis weder Dateien lesen noch schreiben.
pub fn start() -> Start {
    let Some(path) = instance::lock_path() else { return Start::Run(None) };
    decide(|| instance::claim(&path, Role::App), window::show, || std::thread::sleep(RETRY_EVERY))
}

fn decide(mut claim: impl FnMut() -> Claim, mut show: impl FnMut(u32) -> bool, mut pause: impl FnMut()) -> Start {
    let mut waited = Duration::ZERO;
    while waited < WINDOW_PATIENCE {
        match claim() {
            Claim::Mine(lock) => return Start::Run(Some(lock)),
            Claim::Taken(Some(Owner { role: Role::Update, .. })) => return Start::Updating,
            Claim::Taken(Some(Owner { role: Role::App, pid })) if show(pid) => return Start::Shown,
            Claim::Unavailable if waited >= FILE_PATIENCE => return Start::Run(None),
            Claim::Taken(_) | Claim::Unavailable => {}
        }
        pause();
        waited += RETRY_EVERY;
    }
    Start::NoWindow
}

/// Sagt, warum sich kein Fenster öffnet.
pub fn explain(text: &str) {
    rfd::MessageDialog::new().set_level(rfd::MessageLevel::Info).set_title("Aegis").set_description(text).show();
}

mod window {
    /// Holt das Fenster des Prozesses `pid` nach vorn, auch aus der Taskleiste. `false`: Es gibt (noch) keins.
    #[cfg(windows)]
    pub fn show(pid: u32) -> bool {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GetLastActivePopup, IsIconic, SetForegroundWindow, ShowWindowAsync, SW_RESTORE,
        };
        let Some(window) = find(pid) else { return false };
        // SAFETY: Reine Win32-Aufrufe; ein inzwischen geschlossenes Fenster ergibt nur einen Fehlercode.
        unsafe {
            if IsIconic(window) != 0 {
                ShowWindowAsync(window, SW_RESTORE);
            }
            // Ist gerade „Datei wählen…“ offen, gehört dieser Dialog nach vorn.
            SetForegroundWindow(GetLastActivePopup(window));
        }
        true
    }

    /// Sichtbares Hauptfenster des Prozesses. Es zählt der Prozess, nicht der Titel: Den kann jedes
    /// Programm nachahmen.
    #[cfg(windows)]
    fn find(pid: u32) -> Option<windows_sys::Win32::Foundation::HWND> {
        use windows_sys::Win32::{
            Foundation::{BOOL, HWND, LPARAM},
            UI::WindowsAndMessaging::{EnumWindows, GetWindow, GetWindowThreadProcessId, IsWindowVisible, GW_OWNER},
        };
        struct Search {
            pid: u32,
            found: Option<HWND>,
        }
        unsafe extern "system" fn visit(window: HWND, search: LPARAM) -> BOOL {
            // SAFETY: `search` zeigt auf `Search` unten; EnumWindows ruft nur währenddessen auf.
            let search = unsafe { &mut *(search as *mut Search) };
            let mut pid = 0;
            // SAFETY: Win32-Aufrufe mit dem Fenster, das Windows gerade übergeben hat.
            let is_main = unsafe {
                GetWindowThreadProcessId(window, &mut pid);
                pid == search.pid && IsWindowVisible(window) != 0 && GetWindow(window, GW_OWNER).is_null()
            };
            if is_main {
                search.found = Some(window);
            }
            BOOL::from(!is_main) // 0 beendet die Suche
        }
        let mut search = Search { pid, found: None };
        // SAFETY: `search` lebt länger als der Aufruf, und niemand sonst greift darauf zu.
        unsafe { EnumWindows(Some(visit), &mut search as *mut Search as LPARAM) };
        search.found
    }

    #[cfg(not(windows))]
    pub fn show(_pid: u32) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    const APP: Claim = Claim::Taken(Some(Owner { role: Role::App, pid: 8 }));

    fn no_window(_: u32) -> bool {
        false
    }

    #[test]
    fn second_start_shows_the_window_once_it_exists() {
        let tries = Cell::new(0);
        let show = |pid| {
            assert_eq!(pid, 8);
            tries.set(tries.get() + 1);
            tries.get() == 3
        };
        assert!(matches!(decide(|| APP, show, || {}), Start::Shown));
        assert_eq!(tries.get(), 3);
    }

    #[cfg(windows)]
    #[test]
    fn starts_itself_when_the_other_ends_meanwhile() {
        let path = std::env::temp_dir().join(format!("aegis-single-{}", std::process::id())).join("x.lock");
        let mut tries = 0;
        let claim = || {
            tries += 1;
            match tries {
                1 => Claim::Taken(None), // Inhalt noch nicht geschrieben
                2 => APP,
                3 => Claim::Unavailable, // Datei wird gerade gelöscht
                _ => instance::claim(&path, Role::App),
            }
        };
        assert!(matches!(decide(claim, no_window, || {}), Start::Run(Some(_))));
        assert_eq!(tries, 4);
    }

    #[test]
    fn never_opens_a_second_window_while_one_runs() {
        let waited = Cell::new(Duration::ZERO);
        let pause = || waited.set(waited.get() + RETRY_EVERY);
        assert!(matches!(decide(|| APP, no_window, pause), Start::NoWindow));
        assert_eq!(waited.get(), WINDOW_PATIENCE);
        assert!(matches!(decide(|| Claim::Taken(None), |_| true, || {}), Start::NoWindow));
    }

    #[test]
    fn update_is_named_at_once() {
        let update = || Claim::Taken(Some(Owner { role: Role::Update, pid: 8 }));
        assert!(matches!(decide(update, |_| panic!("der Updater hat kein Fenster"), || panic!()), Start::Updating));
    }

    #[test]
    fn missing_lock_file_does_not_lock_the_user_out() {
        let waited = Cell::new(Duration::ZERO);
        let pause = || waited.set(waited.get() + RETRY_EVERY);
        assert!(matches!(decide(|| Claim::Unavailable, no_window, pause), Start::Run(None)));
        assert_eq!(waited.get(), FILE_PATIENCE);
    }
}
