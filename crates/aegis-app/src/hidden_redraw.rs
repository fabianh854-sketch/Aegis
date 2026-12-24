//! Ersetzt das letzte Bild eines minimierten Fensters.
//!
//! Von einem minimierten Fenster behält Windows das letzte Bild und zeigt es in der Taskleiste, bei Alt+Tab
//! und Win+Tab und kurz beim Wiederherstellen, auch wenn Aegis inzwischen gesperrt hat. Neu wird es nur,
//! wenn das Fenster nicht minimiert ist. Aegis holt es deshalb nach dem Sperren unsichtbar zurück, zeichnet
//! den Sperrbildschirm und minimiert es wieder ([`HiddenRedraw`]).
//!
//! Ist der Bildschirm aus, übernimmt Windows das neue Bild nicht in die Vorschau. Dort steht deshalb nur das
//! Symbol von Aegis, bis das Fenster wieder offen ist ([`CoveredPreview`]).

use windows_sys::Win32::{
    Foundation::{BOOL, HWND, S_OK},
    Graphics::Dwm::{
        DwmFlush, DwmSetWindowAttribute, DWMWA_CLOAK, DWMWA_FORCE_ICONIC_REPRESENTATION,
        DWMWA_TRANSITIONS_FORCEDISABLED, DWMWINDOWATTRIBUTE,
    },
    UI::WindowsAndMessaging::{GetForegroundWindow, IsIconic, ShowWindow, SW_SHOWMINNOACTIVE, SW_SHOWNOACTIVATE},
};

/// Windows zeigt als Vorschau nur das Symbol, nicht das letzte Bild.
pub struct CoveredPreview {
    window: HWND,
}

impl CoveredPreview {
    /// `None`, wenn das Hauptfenster nicht minimiert ist.
    pub fn start() -> Option<Self> {
        Self::of(main_window()?)
    }

    fn of(window: HWND) -> Option<Self> {
        (is_minimized(window) && set(window, DWMWA_FORCE_ICONIC_REPRESENTATION, true)).then_some(Self { window })
    }

    /// Zeigt die Vorschau wieder, sobald das Fenster offen ist. `false`: Es ist noch minimiert.
    pub fn uncover_if_open(&self) -> bool {
        !is_minimized(self.window) && set(self.window, DWMWA_FORCE_ICONIC_REPRESENTATION, false)
    }
}

/// Das Fenster ist zurückgeholt, aber nicht zu sehen. Beim Verwerfen wird es wieder minimiert.
pub struct HiddenRedraw {
    window: HWND,
    /// Gibt es sonst kein Fenster, hat auch ein minimiertes noch den Fokus.
    had_focus: bool,
}

impl HiddenRedraw {
    /// `None`, wenn das Hauptfenster nicht minimiert ist oder sich nicht verbergen lässt.
    pub fn start() -> Option<Self> {
        Self::of(main_window()?)
    }

    fn of(window: HWND) -> Option<Self> {
        // SAFETY: Reine Win32-Aufrufe mit dem eigenen Fenster.
        let had_focus = unsafe {
            if !is_minimized(window) || !set(window, DWMWA_CLOAK, true) {
                return None;
            }
            set(window, DWMWA_TRANSITIONS_FORCEDISABLED, true);
            let had_focus = GetForegroundWindow() == window;
            // Ohne Fokus: Der Nutzer arbeitet gerade in einem anderen Programm.
            ShowWindow(window, SW_SHOWNOACTIVATE);
            had_focus
        };
        Some(Self { window, had_focus })
    }
}

impl Drop for HiddenRedraw {
    fn drop(&mut self) {
        // SAFETY: Wie oben; ein inzwischen geschlossenes Fenster ergibt nur einen Fehlercode.
        unsafe {
            // Erst danach hat Windows das neue Bild übernommen.
            DwmFlush();
            // Hat der Nutzer Aegis gerade selbst nach vorn geholt, bleibt es offen.
            if self.had_focus || GetForegroundWindow() != self.window {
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
            CreateWindowExW, DestroyWindow, WS_EX_TOOLWINDOW, WS_OVERLAPPEDWINDOW, WS_VISIBLE,
        },
    };

    #[test]
    fn minimized_window_comes_back_and_is_minimized_again() {
        let (none, style) = (std::ptr::null_mut(), WS_OVERLAPPEDWINDOW | WS_VISIBLE);
        // SAFETY: Eingebaute Fensterklasse, keine Zeiger außer den festen Texten. Mit WS_EX_TOOLWINDOW hält es
        // der Test in `single_instance` nicht für das Hauptfenster.
        let window = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW,
                w!("STATIC"),
                w!(""),
                style,
                0,
                0,
                200,
                200,
                none,
                none,
                none,
                std::ptr::null(),
            )
        };
        assert!(!window.is_null());
        assert!(HiddenRedraw::of(window).is_none(), "ein sichtbares Fenster bleibt, wie es ist");
        assert!(CoveredPreview::of(window).is_none());
        assert!(!is_minimized(window));

        // SAFETY: Eigenes Fenster dieses Threads, auch unten.
        unsafe { ShowWindow(window, SW_SHOWMINNOACTIVE) };
        let preview = CoveredPreview::of(window).unwrap();
        let redraw = HiddenRedraw::of(window).unwrap();
        assert!(!is_minimized(window), "nur so nimmt Windows ein neues Bild an");
        drop(redraw);
        assert!(is_minimized(window));

        assert!(!preview.uncover_if_open(), "minimiert bleibt die Vorschau verdeckt");
        unsafe { ShowWindow(window, SW_SHOWNOACTIVATE) };
        assert!(preview.uncover_if_open());
        unsafe { DestroyWindow(window) };
    }

    #[link(name = "user32")]
    extern "system" {
        fn SetWindowsHookExW(id: i32, f: unsafe extern "system" fn(i32, usize, isize) -> isize, m: *mut core::ffi::c_void, t: u32) -> *mut core::ffi::c_void;
        fn UnhookWindowsHookEx(h: *mut core::ffi::c_void) -> i32;
        fn SetForegroundWindow(h: HWND) -> i32;
        fn GetActiveWindow() -> HWND;
        fn GetWindowPlacement(h: HWND, p: *mut [u32; 11]) -> i32;
        fn SetWindowPlacement(h: HWND, p: *const [u32; 11]) -> i32;
        fn PeekMessageW(m: *mut [usize; 8], h: HWND, a: u32, b: u32, r: u32) -> i32;
        fn DispatchMessageW(m: *const [usize; 8]) -> isize;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentThreadId() -> u32;
    }
    unsafe extern "system" fn cbt(code: i32, _: usize, _: isize) -> isize {
        isize::from(code == 5) // HCBT_ACTIVATE
    }
    fn pump() {
        let mut m = [0usize; 8];
        unsafe { while PeekMessageW(&mut m, std::ptr::null_mut(), 0, 0, 1) != 0 { DispatchMessageW(&m); } }
    }
    /// Nur für den Probelauf: Welcher Weg holt das Fenster zurück, ohne den Fokus zu nehmen?
    #[test]
    fn spur() {
        let fg = || unsafe { GetForegroundWindow() } as usize;
        for art in ["wie-jetzt", "ohne-cloak", "haken", "placement", "zurueckgeben"] {
            let (none, style) = (std::ptr::null_mut(), WS_OVERLAPPEDWINDOW | WS_VISIBLE);
            let w = unsafe {
                CreateWindowExW(WS_EX_TOOLWINDOW, w!("STATIC"), w!(""), style, 0, 0, 200, 200, none, none, none, std::ptr::null())
            };
            pump();
            unsafe { ShowWindow(w, 6) }; // wie der Knopf Minimieren: Windows aktiviert das naechste Fenster
            for _ in 0..30 { pump(); std::thread::sleep(std::time::Duration::from_millis(10)); }
            let (before, act) = (fg(), unsafe { GetActiveWindow() } as usize);
            let me = w as usize;
            unsafe {
                if art != "ohne-cloak" { set(w, DWMWA_CLOAK, true); }
                match art {
                    "haken" => {
                        let h = SetWindowsHookExW(5, cbt, none, GetCurrentThreadId());
                        assert!(!h.is_null());
                        ShowWindow(w, SW_SHOWNOACTIVATE);
                        UnhookWindowsHookEx(h);
                    }
                    "placement" => {
                        let mut p = [0u32; 11];
                        p[0] = 44;
                        GetWindowPlacement(w, &mut p);
                        p[2] = 4;
                        SetWindowPlacement(w, &p);
                    }
                    _ => { ShowWindow(w, SW_SHOWNOACTIVATE); }
                }
            }
            let (back, open) = (fg(), !is_minimized(w));
            if art == "zurueckgeben" && back == me { unsafe { SetForegroundWindow(before as HWND) }; }
            for _ in 0..5 { pump(); std::thread::sleep(std::time::Duration::from_millis(10)); }
            let later = fg();
            unsafe { ShowWindow(w, SW_SHOWMINNOACTIVE) };
            for _ in 0..5 { pump(); std::thread::sleep(std::time::Duration::from_millis(10)); }
            let n = |x: usize| if x == me { "ICH" } else if x == 0 { "keins" } else if x == before { "ANDERES" } else { "?" };
            println!("SPUR {art}: vorher={} aktiv={} zurueck={} offen={open} spaeter={} ende={} minimiert={}", n(before), n(act), n(back), n(later), n(fg()), is_minimized(w));
            unsafe { DestroyWindow(w) };
            pump();
        }
    }
}
