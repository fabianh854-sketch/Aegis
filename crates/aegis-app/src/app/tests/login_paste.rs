//! Beim Anmelden werden PIN und Master-Passwort eingetippt; Einfügen ist dort gesperrt.

use egui::{Key, Modifiers};

use super::*;
use crate::app::restore::Gate;

const CTRL: Modifiers = Modifiers { ctrl: true, ..Modifiers::COMMAND };
/// Alle Tasten zum Einfügen. Auch der Verlauf von Windows (Win+V) schickt nur Strg+V.
const PASTE_KEYS: [(Key, Modifiers); 3] =
    [(Key::V, CTRL), (Key::Insert, Modifiers::SHIFT), (Key::Paste, Modifiers::NONE)];

/// Zwischenablage, die niemand lesen darf.
struct Sealed;

impl Backend for Sealed {
    fn set_secret(&mut self, _: &str) -> Result<(), ()> {
        Err(())
    }
    fn read(&mut self) -> Option<String> {
        panic!("Zwischenablage gelesen")
    }
    fn clear(&mut self) -> bool {
        true
    }
}

/// Versucht in diesem Feld alle Wege; die Zwischenablage bleibt zu und das Feld leer.
fn assert_typing_only(app: &mut AegisApp, ctx: &egui::Context, id: &str) {
    app.clipboard = ClipboardGuard::new(Box::new(Sealed));
    for (key, modifiers) in PASTE_KEYS {
        paste_key(app, ctx, id, key, modifiers);
        assert!(app.unlock_form.pin.is_empty() && app.unlock_form.password.is_empty(), "{id}: {key:?}");
    }
    type_into(app, ctx, id, "4");
}

#[test]
fn pin_can_only_be_typed() {
    let (mut app, ctx) = ready_to_draw("no-paste-pin");
    app.lock(&ctx);
    assert_typing_only(&mut app, &ctx, "unlock_pin");
    assert_eq!(app.unlock_form.pin.as_str(), "4");
}

#[test]
fn master_password_can_only_be_typed() {
    let (mut app, ctx) = ready_to_draw("no-paste-master");
    app.lock(&ctx);
    app.unlock_form.use_master = true;
    assert_typing_only(&mut app, &ctx, "unlock_password");
    assert_eq!(app.unlock_form.password.as_str(), "4");
}

/// Ohne gemerkten Stand gehört die PIN nach dem Master-Passwort noch zum Anmelden.
#[test]
fn pin_that_confirms_an_unknown_vault_can_only_be_typed() {
    let (mut app, ctx) = ready_to_draw("no-paste-confirm");
    app.lock(&ctx);
    fs::remove_file(&app.files.as_ref().unwrap().state).unwrap();
    app.pin_lock = None;
    master(&mut app, &ctx, MASTER);
    assert!(matches!(app.gate, Some(Gate::Unconfirmed { .. })));
    assert_typing_only(&mut app, &ctx, "unlock_pin");
}

/// Beim Anlegen des Tresors und beim Wiederherstellen eines Backups bleibt Einfügen möglich.
#[test]
fn other_forms_still_accept_pasted_text() {
    let (mut first, ctx) = app("paste-first");
    theme::install_fonts(&ctx);
    paste(&mut first, &ctx, "unlock_password", MASTER);
    paste(&mut first, &ctx, "unlock_confirm", MASTER);
    assert_eq!((first.unlock_form.password.as_str(), first.unlock_form.confirm.as_str()), (MASTER, MASTER));

    let (mut app, ctx, _) = with_copy("paste-restore");
    theme::install_fonts(&ctx);
    app.open_restore(&ctx);
    paste(&mut app, &ctx, "unlock_password", MASTER);
    paste(&mut app, &ctx, "unlock_pin", "4829 15");
    assert_eq!((app.unlock_form.password.as_str(), app.unlock_form.pin.as_str()), (MASTER, "482915"));
}
