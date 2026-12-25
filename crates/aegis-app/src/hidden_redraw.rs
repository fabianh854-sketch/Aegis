//! Ersetzt das letzte Bild eines minimierten Fensters.
//!
//! Von einem minimierten Fenster behält Windows das letzte Bild und zeigt es in der Taskleiste, bei Alt+Tab
//! und Win+Tab und kurz beim Wiederherstellen, auch wenn Aegis inzwischen gesperrt hat. Neu wird es nur,
//! wenn das Fenster nicht minimiert ist. Aegis holt es deshalb nach dem Sperren unsichtbar zurück, zeichnet
//! den Sperrbildschirm und minimiert es wieder ([`HiddenRedraw`]).
//!
//! In der Vorschau steht nur das Symbol von Aegis, solange das Fenster minimiert ist, auch wenn der Tresor noch
//! offen ist ([`Preview`]). Der neue Sperrbildschirm allein reichte dort nicht: Ist der Bildschirm aus,
//! übernimmt Windows ihn nicht.

use windows_sys::Win32::{
    Foundation::{BOOL, HWND, S_OK},
    Graphics::Dwm::{
        DwmFlush, DwmSetWindowAttribute, DWMWA_CLOAK, DWMWA_FORCE_ICONIC_REPRESENTATION,
        DWMWA_TRANSITIONS_FORCEDISABLED, DWMWINDOWATTRIBUTE,
    },
    UI::WindowsAndMessaging::{
        GetForegroundWindow, IsIconic, SetForegroundWindow, ShowWindow, SW_SHOWMINNOACTIVE, SW_SHOWNOACTIVATE,
    },
};

/// Solange das Hauptfenster minimiert ist, zeigt Windows als Vorschau nur das Symbol, nicht das letzte Bild.
#[derive(Default)]
pub struct Preview {
    window: Option<HWND>,
    covered: bool,
}

impl Preview {
    /// Nach jedem Minimieren und Öffnen aufrufen, aber nicht, solange [`HiddenRedraw`] das Fenster zurückholt.
    pub fn follow_window(&mut self) {
        self.window = self.window.or_else(main_window);
        let Some(window) = self.window else { return };
        let minimized = is_minimized(window);
        if minimized != self.covered && set(window, DWMWA_FORCE_ICONIC_REPRESENTATION, minimized) {
            self.covered = minimized;
        }
    }
}

/// Das Fenster ist zurückgeholt, aber nicht zu sehen. Beim Verwerfen wird es wieder minimiert.
pub struct HiddenRedraw {
    window: HWND,
    /// Schon beim Zurückholen vorn, also nicht durch den Nutzer.
    came_with_focus: bool,
}

impl HiddenRedraw {
    /// `None`, wenn das Hauptfenster nicht minimiert ist oder sich nicht verbergen lässt.
    pub fn start() -> Option<Self> {
        Self::of(main_window()?)
    }

    fn of(window: HWND) -> Option<Self> {
        // SAFETY: Reine Win32-Aufrufe mit dem eigenen Fenster.
        let came_with_focus = unsafe {
            if !is_minimized(window) || !set(window, DWMWA_CLOAK, true) {
                return None;
            }
            set(window, DWMWA_TRANSITIONS_FORCEDISABLED, true);
            // Ohne Fokus: Der Nutzer arbeitet gerade in einem anderen Programm.
            let in_front = GetForegroundWindow();
            ShowWindow(window, SW_SHOWNOACTIVATE);
            // Gilt das Fenster innerhalb von Aegis noch als aktiv, kommt es trotzdem nach vorn.
            let came_with_focus = GetForegroundWindow() == window;
            if came_with_focus && in_front != window {
                SetForegroundWindow(in_front);
            }
            came_with_focus
        };
        Some(Self { window, came_with_focus })
    }
}

impl Drop for HiddenRedraw {
    fn drop(&mut self) {
        // SAFETY: Wie oben; ein inzwischen geschlossenes Fenster ergibt nur einen Fehlercode.
        unsafe {
            // Erst danach hat Windows das neue Bild übernommen.
            DwmFlush();
            // Hat der Nutzer Aegis gerade selbst nach vorn geholt, bleibt es offen.
            if self.came_with_focus || GetForegroundWindow() != self.window {
                ShowWindow(self.window, SW_SHOWMINNOACTIVE);
            }
            set(self.window, DWMWA_CLOAK, false);
            set(self.window, DWMWA_TRANSITIONS_FORCEDISABLED, false);
        }
    }
}

fn main_window() -> Option<HWND> {
    crate::single_instance::window::find(std::process::id())
}

fn is_minimized(window: HWND) -> bool {
    // SAFETY: Reiner Win32-Aufruf; ein inzwischen geschlossenes Fenster gilt als nicht minimiert.
    unsafe { IsIconic(window) != 0 }
}

fn set(window: HWND, attribute: DWMWINDOWATTRIBUTE, on: bool) -> bool {
    let on = BOOL::from(on);
    // SAFETY: Beide Attribute sind ein BOOL, und `on` lebt bis nach dem Aufruf.
    unsafe { DwmSetWindowAttribute(window, attribute as u32, (&raw const on).cast(), size_of::<BOOL>() as u32) == S_OK }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::{
        w,
        Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_OVERLAPPEDWINDOW, WS_VISIBLE,
        },
    };

    /// Mit WS_EX_NOACTIVATE kommt das neue Fenster nie nach vorn, gilt in seinem Thread aber als aktiv. Genau
    /// dann gibt ihm Windows beim Zurückholen den Fokus.
    #[test]
    fn minimized_window_comes_back_and_is_minimized_again() {
        for focus in [0, WS_EX_NOACTIVATE] {
            let (none, style) = (std::ptr::null_mut(), WS_OVERLAPPEDWINDOW | WS_VISIBLE);
            // Damit hält es der Test in `single_instance` nicht für das Hauptfenster.
            let ex_style = WS_EX_TOOLWINDOW | focus;
            // SAFETY: Eingebaute Fensterklasse, keine Zeiger außer den festen Texten.
            let window = unsafe {
                let (class, title, module) = (w!("STATIC"), w!(""), std::ptr::null());
                CreateWindowExW(ex_style, class, title, style, 0, 0, 200, 200, none, none, none, module)
            };
            assert!(!window.is_null());
            assert!(HiddenRedraw::of(window).is_none(), "ein sichtbares Fenster bleibt, wie es ist");
            assert!(!is_minimized(window));
            let mut preview = Preview { window: Some(window), covered: false };
            preview.follow_window();
            assert!(!preview.covered, "ein offenes Fenster zeigt seine Vorschau");

            // SAFETY: Eigenes Fenster dieses Threads, auch unten.
            unsafe { ShowWindow(window, SW_SHOWMINNOACTIVE) };
            preview.follow_window();
            assert!(preview.covered);
            let redraw = HiddenRedraw::of(window).unwrap();
            assert!(!is_minimized(window), "nur so nimmt Windows ein neues Bild an");
            drop(redraw);
            assert!(is_minimized(window));

            preview.follow_window();
            assert!(preview.covered, "minimiert bleibt die Vorschau verdeckt");
            unsafe { ShowWindow(window, SW_SHOWNOACTIVATE) };
            preview.follow_window();
            assert!(!preview.covered);
            unsafe { DestroyWindow(window) };
        }
    }
}
