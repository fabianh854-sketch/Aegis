//! Probe (kein App-Code): Was bleibt nach SetClipboardData/GetClipboardData im eigenen Prozess liegen,
//! und welcher Weg räumt es zuverlässig weg? Bauen: rustc -O zwischenablage_probe.rs, dann ohne Argumente
//! starten. Überschreibt die Zwischenablage. Keine Abhängigkeiten.
#![allow(non_snake_case, clippy::missing_safety_doc)]
use std::ffi::c_void;
use std::process::Command;
type H = *mut c_void;

#[repr(C)]
struct Mbi { base: usize, alloc: usize, aprot: u32, part: u16, size: usize, state: u32, prot: u32, ty: u32 }
#[repr(C)]
struct Entry { data: H, cb: u32, over: u8, region: u8, flags: u16, rest: [usize; 3] }

#[link(name = "kernel32")]
extern "system" {
    fn GlobalAlloc(f: u32, n: usize) -> H;
    fn GlobalLock(h: H) -> *mut u16;
    fn GlobalUnlock(h: H) -> i32;
    fn GlobalFree(h: H) -> H;
    fn GlobalSize(h: H) -> usize;
    fn GetProcessHeap() -> H;
    fn HeapWalk(h: H, e: *mut Entry) -> i32;
    fn VirtualQuery(a: *const c_void, m: *mut Mbi, n: usize) -> usize;
    fn GetCurrentProcess() -> H;
    fn ReadProcessMemory(p: H, a: *const c_void, b: *mut c_void, n: usize, r: *mut usize) -> i32;
}
#[link(name = "user32")]
extern "system" {
    fn OpenClipboard(w: H) -> i32;
    fn CloseClipboard() -> i32;
    fn EmptyClipboard() -> i32;
    fn SetClipboardData(f: u32, h: H) -> H;
    fn GetClipboardData(f: u32) -> H;
}

const TEXT: u32 = 13;
const GHND: u32 = 0x42;
const N: usize = 16;
/// "Geheim-Probe-77x", mit 0x5A verschleiert, damit die Suche nicht sich selbst findet.
const HIDDEN: [u8; N] = [0x1D, 0x3F, 0x32, 0x3F, 0x33, 0x37, 0x77, 0x0A, 0x28, 0x35, 0x38, 0x3F, 0x77, 0x6D, 0x6D, 0x22];
#[inline(always)]
fn ch(i: usize) -> u16 { (unsafe { std::ptr::read_volatile(&HIDDEN[i]) } ^ 0x5A) as u16 }

unsafe fn open() { while OpenClipboard(std::ptr::null_mut()) == 0 { std::thread::sleep(std::time::Duration::from_millis(5)); } }

/// Legt den Text wie clipboard-win ab. Gibt Handle und Adresse zurück. Zwischenablage muss offen sein.
unsafe fn set(bytes: usize) -> (H, usize) {
    let h = GlobalAlloc(GHND, bytes);
    let p = GlobalLock(h);
    for i in 0..N { p.add(i).write_volatile(ch(i)); }
    GlobalUnlock(h);
    EmptyClipboard();
    assert!(!SetClipboardData(TEXT, h).is_null());
    (h, p as usize)
}
/// Liest wie clipboard-win. Gibt zurück: stimmt der Text, Handle, Adresse.
unsafe fn get() -> (bool, H, usize) {
    let h = GetClipboardData(TEXT);
    if h.is_null() { return (false, h, 0); }
    let p = GlobalLock(h);
    let ok = GlobalSize(h) >= 2 * N && (0..N).all(|i| p.add(i).read_volatile() == ch(i));
    GlobalUnlock(h);
    (ok, h, p as usize)
}
/// Zustand der Adresse: noch lesbar, Text noch da, laut Heap belegt oder frei.
unsafe fn state(a: usize) -> &'static str {
    if a == 0 { return "-"; }
    let mut b = [0u16; N]; let mut r = 0;
    if ReadProcessMemory(GetCurrentProcess(), a as _, b.as_mut_ptr() as _, 2 * N, &mut r) == 0 { return "nicht mehr eingeblendet"; }
    let text = (0..N).all(|i| b[i] == ch(i));
    let part = (4..N).all(|i| b[i] == ch(i));
    b.fill(0);
    let mut e: Entry = std::mem::zeroed(); let mut busy = None;
    while HeapWalk(GetProcessHeap(), &mut e) != 0 {
        let s = e.data as usize;
        if a >= s && a < s + (e.cb as usize).max(1) && e.flags & 3 == 0 { busy = Some(e.flags & 4 != 0); }
    }
    match (text, part, busy) {
        (true, _, Some(true)) => "TEXT DA, Block belegt", (true, _, Some(false)) => "TEXT DA, Block frei", (true, _, None) => "TEXT DA, Block unbekannt",
        (_, true, Some(true)) => "TEXTREST, belegt", (_, true, _) => "TEXTREST, frei/unbekannt",
        (_, _, Some(true)) => "weg, Block belegt", (_, _, Some(false)) => "weg, Block frei", _ => "weg, Block unbekannt",
    }
}
/// Durchsucht den ganzen eigenen beschreibbaren Speicher nach dem Text als UTF-16.
unsafe fn scan() -> Vec<usize> {
    let mut hits = Vec::with_capacity(64); let mut a = 0usize; let mut m: Mbi = std::mem::zeroed();
    while VirtualQuery(a as _, &mut m, std::mem::size_of::<Mbi>()) != 0 {
        if m.state == 0x1000 && matches!(m.prot, 0x04 | 0x08 | 0x40) {
            let end = m.base + m.size - 2 * N; let mut p = m.base;
            while p <= end {
                if std::ptr::read_volatile(p as *const u16) == ch(0) && (1..N).all(|i| std::ptr::read_volatile((p + 2 * i) as *const u16) == ch(i)) { hits.push(p); }
                p += 2;
            }
        }
        a = m.base + m.size;
    }
    hits
}
/// Holt genau den freigegebenen Block über normales GlobalAlloc zurück und nullt ihn. Gibt Versuche zurück.
unsafe fn reclaim(a: usize, bytes: usize) -> Option<usize> {
    let mut held = [std::ptr::null_mut::<c_void>(); 4096]; let mut found = None; let mut n = 0;
    while n < held.len() {
        let h = GlobalAlloc(GHND, bytes); // GHND nullt
        if h.is_null() { break; }
        held[n] = h; n += 1;
        let p = GlobalLock(h) as usize; GlobalUnlock(h);
        if p == a { found = Some(n); break; }
    }
    for h in &held[..n] { GlobalFree(*h); }
    found
}
fn outside() -> String {
    let o = Command::new(std::env::current_exe().unwrap()).arg("lesen").output().unwrap();
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

unsafe fn run(kind: &str) {
    let small = 2 * (N + 1); let big = 2 << 20;
    let bytes = if kind == "gross" { big } else { small };
    let mut log: Vec<String> = Vec::with_capacity(32);
    if kind == "helfer" {
        let s = Command::new(std::env::current_exe().unwrap()).arg("setzen").status().unwrap();
        log.push(format!("Helfer beendet: {s}, anderer Prozess liest: {}, eigener Speicher: {:x?}", outside(), scan()));
        println!("{}", log.join("\n   ")); return;
    }
    open();
    let (h, a) = set(bytes);
    let s1 = state(a);
    if kind == "nullen" { let p = GlobalLock(h); if !p.is_null() { for i in 0..N { p.add(i).write_volatile(0); } GlobalUnlock(h); } }
    let (ok0, h0, a0) = if kind == "nullen" { get() } else { (false, std::ptr::null_mut(), 0) };
    CloseClipboard();
    let s2 = state(a);
    log.push(format!("nach Set: {s1} | nach Close: {s2}"));
    if kind == "nullen" { log.push(format!("gleich danach selbst gelesen: Text {ok0}, gleiches Handle {}, gleiche Adresse {}", h0 == h, a0 == a)); }
    if kind == "zurueckholen" { let r = reclaim(a, bytes); log.push(format!("zurückgeholt nach {r:?} Versuchen, jetzt: {}", state(a))); }
    log.push(format!("Suche nach Close: {:x?} (Block {a:x})", scan()));
    log.push(format!("anderer Prozess liest: {}", outside()));
    open(); let (ok, h2, a2) = get(); let s3 = state(a2); CloseClipboard(); let s4 = state(a2);
    log.push(format!("selbst gelesen: Text {ok}, gleiches Handle {}, gleiche Adresse {}, Leseblock offen: {s3} | nach Close: {s4}", h2 == h, a2 == a));
    open(); EmptyClipboard(); CloseClipboard();
    log.push(format!("nach Leeren: Setzblock: {} | Leseblock: {}", state(a), state(a2)));
    if kind == "zurueckholen" {
        let r = (reclaim(a, bytes), reclaim(a2, bytes));
        log.push(format!("zurückgeholt nach {r:?} Versuchen: Setzblock: {} | Leseblock: {}", state(a), state(a2)));
    }
    log.push(format!("Suche am Ende: {:x?}", scan()));
    println!("{}", log.join("\n   "));
}

fn main() {
    let arg = std::env::args().nth(1).unwrap_or_default();
    unsafe {
        match arg.as_str() {
            "" => {
                for kind in ["wie-heute", "zurueckholen", "gross", "nullen", "helfer"] {
                    for i in 1..=6 {
                        let o = Command::new(std::env::current_exe().unwrap()).arg(kind).output().unwrap();
                        println!("== {kind} {i} ({})\n   {}{}", o.status, String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
                    }
                }
            }
            "lesen" => { open(); let r = get(); CloseClipboard(); println!("{}", if r.0 { "Text richtig" } else { "NICHTS/FALSCH" }); }
            "setzen" => { open(); set(2 * (N + 1)); CloseClipboard(); }
            kind => run(kind),
        }
    }
}
