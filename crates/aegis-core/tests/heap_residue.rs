//! Prüft, dass beim Speichern und Laden kein Tresorinhalt in freigegebenem Speicher zurückbleibt.
//! Eigene Testdatei, weil der Allocator für das ganze Testprogramm gilt.

use std::{
    alloc::{GlobalAlloc, Layout, System},
    sync::{
        atomic::{AtomicUsize, Ordering},
        OnceLock,
    },
};

use aegis_core::{Entry, ExtraKey, KdfParams, Opened, Session, Vault, VaultFiles, ZeroizingAlloc};

/// Kommt in jedem geheimen Text des Tests vor.
const MARKER: &[u8] = b"GEHEIM-MARKER";

/// Zusatznummer und Notfallcode des Tests, sobald es sie gibt: 16 Byte und 32 Zeichen.
static EXTRA_KEY: OnceLock<([u8; 16], [u8; 32])> = OnceLock::new();

/// Zählt freigegebene Blöcke, in denen noch `MARKER`, die Zusatznummer oder der Notfallcode steht.
struct Inspector;

static LEAKS: AtomicUsize = AtomicUsize::new(0);

// SAFETY: Reicht an `System` weiter und liest vor der Freigabe nur den eigenen Block.
unsafe impl GlobalAlloc for Inspector {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // Genullt, damit das Lesen vor der Freigabe nie uninitialisierten Speicher trifft.
        System.alloc_zeroed(layout)
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        let block = std::slice::from_raw_parts(ptr, layout.size());
        let contains = |secret: &[u8]| block.windows(secret.len()).any(|w| w == secret);
        if contains(MARKER) || EXTRA_KEY.get().is_some_and(|(number, code)| contains(number) || contains(code)) {
            LEAKS.fetch_add(1, Ordering::Relaxed);
        }
        System.dealloc(ptr, layout)
    }
}

#[global_allocator]
static ALLOC: ZeroizingAlloc<Inspector> = ZeroizingAlloc(Inspector);

/// Setzt den Zähler zurück, führt `f` aus und gibt die Zahl der Funde samt Ergebnis zurück.
fn leaks_during<T>(f: impl FnOnce() -> T) -> (usize, T) {
    LEAKS.store(0, Ordering::Relaxed);
    let result = f();
    (LEAKS.load(Ordering::Relaxed), result)
}

/// Die Nummer im Notfallcode: 128 Bit nach den ersten 20.
fn number_of(code: &[u8; 32]) -> [u8; 16] {
    let bits: Vec<u8> = code
        .iter()
        .map(|c| b"0123456789ABCDEFGHJKMNPQRSTVWXYZ".iter().position(|a| a == c).unwrap() as u8)
        .flat_map(|value| (0..5).rev().map(move |bit| value >> bit & 1))
        .collect();
    std::array::from_fn(|i| bits[20 + i * 8..28 + i * 8].iter().fold(0, |byte, bit| byte << 1 | bit))
}

/// Ein einziger Test, damit nichts parallel in denselben Zähler schreibt.
#[test]
fn freed_memory_never_contains_vault_plaintext() {
    // Gegenprobe: Ohne Nullen vor der Freigabe schlägt der Zähler an.
    let (found, ()) = leaks_during(|| unsafe {
        let layout = Layout::array::<u8>(64).unwrap();
        let ptr = Inspector.alloc(layout);
        ptr.copy_from_nonoverlapping(MARKER.as_ptr(), MARKER.len());
        Inspector.dealloc(ptr, layout);
    });
    assert_eq!(found, 1, "der Zähler muss Reste erkennen");

    let path = std::env::temp_dir().join(format!("aegis_heap_residue_{}.aegis", std::process::id()));
    let files =
        VaultFiles { vault: path.clone(), state: path.with_extension("state"), key: path.with_extension("key") };
    let _ = std::fs::remove_file(&path);
    let fast = KdfParams { m_cost: 8, t_cost: 1, p_cost: 1 };
    let mut session = Session::create(&files, b"master", &fast).unwrap();

    // Viele Einträge, damit der Puffer beim Speichern wächst; Anführungszeichen und Zeilenumbrüche,
    // damit serde_json die Texte beim Laden in einem eigenen Puffer zusammensetzt.
    let mut vault = Vault::default();
    vault.pin = Some("482915".into());
    for i in 0..50 {
        vault.entries.push(Entry {
            title: format!("GEHEIM-MARKER Titel {i}"),
            username: format!("GEHEIM-MARKER Nutzer {i}"),
            password: format!("GEHEIM-MARKER \"pw\\{i}\""),
            notes: format!("Zeile 1\nGEHEIM-MARKER {i}\nZeile 3"),
            favorite: i % 2 == 0,
        });
    }

    let (saving, ()) = leaks_during(|| session.commit(vault).unwrap());
    let (closing, ()) = leaks_during(|| drop(session));
    let (loading, opened) = leaks_during(|| Session::open(&files, b"master").unwrap());
    let Opened::Ready(opened) = opened else { panic!("Stand unbekannt") };
    assert_eq!(opened.vault().entries.len(), 50);
    assert_eq!(opened.vault().entries[7].password, "GEHEIM-MARKER \"pw\\7\"");

    // Zusatznummer: einschalten, anzeigen, abtippen, speichern, neu laden, auch mit eingetipptem Code.
    let mut session = opened;
    let switch = session.extra_key_job().turn_on(b"master", &fast).unwrap();
    let code: [u8; 32] = switch.code().unwrap().as_bytes().try_into().unwrap();
    EXTRA_KEY.set((number_of(&code), code)).unwrap();
    let (switching, ()) = leaks_during(|| {
        let typed = String::from_utf8(code.to_vec()).unwrap();
        let _ = session.switch_extra_key(&switch, &typed).unwrap();
        drop(switch);
        drop(typed);
    });
    let (showing, result) = leaks_during(|| session.extra_key_job().show_code(b"master", b"482915").map(drop));
    result.unwrap();
    drop(session);
    let (opening, ()) = leaks_during(|| drop(Session::open(&files, b"master").unwrap()));
    std::fs::remove_file(&files.key).unwrap();
    let (typing, ()) = leaks_during(|| {
        let typed = String::from_utf8(code.to_vec()).unwrap();
        let number = ExtraKey::from_code(&typed).unwrap();
        drop(Session::open_with_code(&files, b"master", Some(&number)).unwrap());
    });
    assert_eq!((switching, showing, opening, typing), (0, 0, 0, 0), "Reste von Zusatznummer oder Notfallcode");

    for name in [path.clone(), path.with_extension("aegis.bak"), files.state, files.key] {
        let _ = std::fs::remove_file(name);
    }
    assert_eq!((saving, closing, loading), (0, 0, 0), "Reste beim (Speichern, Schließen, Laden)");
}
