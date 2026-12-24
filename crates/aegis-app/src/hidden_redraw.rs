//! Ersetzt das letzte Bild eines minimierten Fensters.
//!
//! Von einem minimierten Fenster behält Windows das letzte Bild und zeigt es in der Taskleiste, bei Alt+Tab
//! und Win+Tab und kurz beim Wiederherstellen, auch wenn Aegis inzwischen gesperrt hat. Neu wird es nur,
//! wenn das Fenster nicht minimiert ist. Aegis holt es deshalb nach dem Sperren unsichtbar zurück, zeichnet
//! den Sperrbildschirm und minimiert es wieder.

use windows_sys::Win32::{
    Foundation::{BOOL, HWND, S_OK},
    Graphics::Dwm::{
        DwmFlush, DwmSetWindowAttribute, DWMWA_CLOAK, DWMWA_TRANSITIONS_FORCEDISABLED, DWMWINDOWATTRIBUTE,
    },
    UI::WindowsAndMessaging::{GetForegroundWindow, IsIconic, ShowWindow, SW_SHOWMINNOACTIVE, SW_SHOWNOACTIVATE},
};

/// Das Fenster ist zurückgeholt, aber nicht zu sehen. Beim Verwerfen wird es wieder minimiert.
pub struct HiddenRedraw {
    window: HWND,
}

impl HiddenRedraw {
    /// `None`, wenn das Hauptfenster nicht minimiert ist oder sich nicht verbergen lässt.
    pub fn start() -> Option<Self> {
        let window = crate::single_instance::window::find(std::process::id())?;
        // SAFETY: Reine Win32-Aufrufe mit dem eigenen Fenster.
        unsafe {
            if IsIconic(window) == 0 || !set(window, DWMWA_CLOAK, true) {
                return None;
            }
            set(window, DWMWA_TRANSITIONS_FORCEDISABLED, true);
            // Ohne Fokus: Der Nutzer arbeitet gerade in einem anderen Programm.
            ShowWindow(window, SW_SHOWNOACTIVATE);
        }
        Some(Self { window })
    }
}

impl Drop for HiddenRedraw {
    fn drop(&mut self) {
        // SAFETY: Wie oben; ein inzwischen geschlossenes Fenster ergibt nur einen Fehlercode.
        unsafe {
            DwmFlush(); // erst dann hat Windows das neue Bild übernommen
                        // Hat der Nutzer Aegis gerade selbst nach vorn geholt, bleibt es offen.
            if GetForegroundWindow() != self.window {
                ShowWindow(self.window, SW_SHOWMINNOACTIVE);
            }
            set(self.window, DWMWA_CLOAK, false);
            set(self.window, DWMWA_TRANSITIONS_FORCEDISABLED, false);
        }
    }
}

fn set(window: HWND, attribute: DWMWINDOWATTRIBUTE, on: bool) -> bool {
    let on = BOOL::from(on);
    // SAFETY: Beide Attribute sind ein BOOL, und `on` lebt bis nach dem Aufruf.
    unsafe { DwmSetWindowAttribute(window, attribute as u32, (&raw const on).cast(), size_of::<BOOL>() as u32) == S_OK }
}
