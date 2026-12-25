//! Beim Anmelden werden PIN und Master-Passwort eingetippt; Einfügen ist dort gesperrt.

use egui::{Key, Modifiers};

use super::*;
use crate::app::{restore::Gate, unlock::NO_PASTE};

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
        app.unlock_form.paste_refused = false;
        paste_key(app, ctx, id, key, modifiers);
        assert!(app.unlock_form.pin.is_empty() && app.unlock_form.password.is_empty(), "{id}: {key:?}");
        place(&drawn(app, ctx), NO_PASTE);
    }
    type_into(app, ctx, id, "4");
    assert!(!drawn_texts(app, ctx).iter().any(|t| t == NO_PASTE), "{id}: Hinweis verschwindet beim Tippen");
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

/// Der Hinweis verdeckt nicht, wie viele Versuche noch bleiben.
#[test]
fn the_hint_keeps_the_message_about_wrong_inputs() {
    let (mut app, ctx) = ready_to_draw("no-paste-message");
    app.lock(&ctx);
    pin(&mut app, &ctx, "000000");
    let wrong = app.status.text.clone();
    paste(&mut app, &ctx, "unlock_pin", "482915");
    let shapes = drawn(&mut app, &ctx);
    let (label, hint) = (place(&shapes, "PIN"), place(&shapes, NO_PASTE));
    assert_eq!(hint.center().y, label.center().y);
    assert!((hint.right() - 600.0).abs() < 1.0, "endet nicht am rechten Rand des Felds: {hint:?}");
    place(&shapes, &wrong);
}

/// Wer von der PIN zum Master-Passwort wechselt, hat dort noch nichts eingefügt.
#[test]
fn the_hint_is_gone_after_switching_to_the_master_password() {
    let (mut app, ctx) = ready_to_draw("no-paste-switch");
    app.lock(&ctx);
    paste(&mut app, &ctx, "unlock_pin", "482915");
    for link in ["PIN vergessen?", "Zurück zur PIN-Eingabe"] {
        app.unlock_form.paste_refused = true;
        let link = place(&drawn(&mut app, &ctx), link).center();
        click(&mut app, &ctx, link);
        assert!(!drawn_texts(&mut app, &ctx).iter().any(|t| t == NO_PASTE));
    }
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
