//! Sperren: von Hand und von selbst, und was dabei aus dem Speicher und der Zwischenablage verschwindet.

use std::sync::{Arc, Mutex};

use zeroize::Zeroizing;

use super::*;
use crate::app::secret_fields::CLIPBOARD_CLEAR_AFTER;

#[test]
fn lock_overwrites_the_search_text() {
    let (mut app, ctx) = ready("search");
    app.search.text = "Bank".into();
    app.lock(&ctx);
    assert!(app.search.text.is_empty());
    // `zeroize` nullt den Puffer; `clear` ließe den Text im Speicher stehen.
    let start = app.search.text.as_ptr();
    // SAFETY: Der Puffer gehört `app.search.text` und war mit 4 Bytes gefüllt, also initialisiert.
    assert_eq!(unsafe { std::slice::from_raw_parts(start, 4) }, [0; 4]);
}

#[test]
fn lock_clears_all_secret_fields() {
    let (mut app, ctx) = ready("clear");
    *app.pin_form.current = "4829".into();
    *app.pin_form.new = "73".into();
    *app.master_form.current = "abc".into();
    app.pin_form.open = true;
    app.lock(&ctx);
    assert!(app.pin_form.current.is_empty() && app.pin_form.new.is_empty() && app.master_form.current.is_empty());
    assert!(!app.pin_form.open);
}

#[test]
fn input_after_a_long_pause_does_not_skip_auto_lock() {
    let (mut app, ctx) = ready_to_draw("autolock");
    let start = Instant::now();
    frame(&mut app, &ctx, start, vec![egui::Event::PointerMoved(egui::pos2(5.0, 5.0))]);
    // Minimiert oder Standby: kein Durchlauf, bis die Mausbewegung das Fenster weckt.
    let later = start + AUTO_LOCK_AFTER;
    frame(&mut app, &ctx, later, vec![egui::Event::PointerMoved(egui::pos2(9.0, 9.0))]);
    assert!(app.session.is_none(), "die fällige Sperre muss vor der neuen Eingabe greifen");
    assert_eq!(app.status.text, "Automatisch gesperrt");
}

#[test]
fn regular_input_keeps_the_vault_open() {
    let (mut app, ctx) = ready_to_draw("active");
    let start = Instant::now();
    for minute in 0..12 {
        let now = start + Duration::from_secs(60 * minute);
        frame(&mut app, &ctx, now, vec![egui::Event::PointerMoved(egui::pos2(minute as f32, 5.0))]);
    }
    assert!(app.session.is_some());
}

#[test]
fn auto_lock_can_be_switched_off() {
    let (mut app, ctx) = ready_to_draw("autolock-off");
    app.settings.auto_lock = false;
    let start = Instant::now();
    frame(&mut app, &ctx, start, vec![]);
    frame(&mut app, &ctx, start + AUTO_LOCK_AFTER * 10, vec![egui::Event::PointerGone]);
    assert!(app.session.is_some());
}

#[test]
fn vault_locks_after_the_chosen_time() {
    let (mut app, ctx) = ready_to_draw("autolock-time");
    app.settings_path = Some(vault_path(&app).with_file_name("settings.json"));
    for minutes in [1, 3, 5, 7, 10] {
        choose_lock_time(&mut app, &ctx, &minutes.to_string());
        let unit = if minutes == 1 { "Minute" } else { "Minuten" };
        place(&drawn(&mut app, &ctx), &format!("Nach {minutes} {unit} Inaktivität"));

        let due = app.last_activity + Duration::from_secs(60 * minutes);
        frame(&mut app, &ctx, due - Duration::from_secs(1), vec![]);
        assert!(app.session.is_some(), "{minutes}: zu früh gesperrt");
        // Auch hier zählt eine Eingabe nicht mehr, die erst nach Ablauf kommt.
        frame(&mut app, &ctx, due, vec![egui::Event::PointerMoved(egui::pos2(9.0, 9.0))]);
        assert!(app.session.is_none(), "{minutes}: nicht gesperrt");

        // Die Wahl gilt auch nach einem Neustart.
        app.persisted = settings::Persisted::default();
        app.reload_persisted();
        assert_eq!(app.persisted.lock_after.duration(), Duration::from_secs(60 * minutes));
        pin(&mut app, &ctx, "482915");
    }
}

/// Ein minimiertes oder ganz verdecktes Fenster zeichnet egui nicht, es ruft nur `advance` auf. Aegis muss
/// sich dann selbst wecken, rechtzeitig sperren und danach noch zwei Bilder verlangen: Erst dann hat egui
/// die Texte aus dem offenen Tresor vergessen.
#[test]
fn hidden_window_locks_in_time_and_lets_egui_forget_its_texts() {
    let (mut app, ctx) = ready_to_draw("autolock-hidden");
    choose_lock_time(&mut app, &ctx, "1");
    app.status.text.clear();
    let start = Instant::now();
    // Der Klick auf „Minimieren“ steht danach weiter in den Eingaben, zählt aber nur einmal.
    frame(&mut app, &ctx, start, vec![egui::Event::PointerMoved(egui::pos2(830.0, 20.0))]);

    let delay = Arc::new(Mutex::new(Duration::MAX));
    let shortest = Arc::clone(&delay);
    ctx.set_request_repaint_callback(move |info| {
        let mut shortest = shortest.lock().unwrap();
        *shortest = info.delay.min(*shortest);
    });
    let hidden = |app: &mut AegisApp, seconds| {
        *delay.lock().unwrap() = Duration::MAX;
        let now = start + Duration::from_secs(seconds);
        let out = ctx.run_logic(&egui::RawInput::default(), |ctx| app.advance(ctx, now));
        let commands: Vec<_> = out.viewport_commands.into_values().flatten().collect();
        (*delay.lock().unwrap(), commands.contains(&egui::ViewportCommand::RequestPaintWhileHidden))
    };
    let (delay, paint) = hidden(&mut app, 57);
    assert!(app.session.is_some() && !paint);
    assert!(delay <= Duration::from_secs(3), "wacht erst nach {delay:?} auf");
    assert_eq!(hidden(&mut app, 60), (Duration::ZERO, true));
    assert!(app.session.is_none(), "sperrt auch minimiert");
    assert_eq!(hidden(&mut app, 60), (Duration::ZERO, true));
    assert!(!hidden(&mut app, 60).1, "danach ist Ruhe");
}

/// Neuer Eintrag, dessen Passwort eingetippt wurde.
fn typed_password(name: &str) -> (AegisApp, egui::Context) {
    let (mut app, ctx) = ready_to_draw(name);
    app.open_editor(None);
    app.editor.as_mut().unwrap().entry.title = "Bank".into();
    frame(&mut app, &ctx, Instant::now(), vec![]);
    ctx.memory_mut(|m| m.request_focus(egui::Id::unique("entry_password")));
    frame(&mut app, &ctx, Instant::now(), vec![]);
    type_text(&mut app, &ctx, "Bank-Geheim-1");
    assert_eq!(app.editor.as_ref().unwrap().entry.password, "Bank-Geheim-1");
    assert!(text_edit_states(&ctx) > 0, "egui merkt sich den Verlauf des Felds");
    (app, ctx)
}

#[test]
fn lock_forgets_typed_text_and_generated_password() {
    let (mut app, ctx) = typed_password("lock-undo");
    let generated = app.generated.password.to_string();
    app.lock(&ctx);
    assert_eq!(text_edit_states(&ctx), 0, "Undo-Verlauf mit Klartext bleibt nach dem Sperren");
    assert_ne!(*app.generated.password, generated);
    assert!(!app.generated.password.is_empty(), "der Generator zeigt danach ein neues Passwort");
}

/// egui benutzt zum Setzen aller Texte denselben Puffer und überschreibt nur dessen Anfang. An ihn kommt man
/// von außen nicht heran; dass er weg ist, zeigt der Zwischenspeicher der Zeichen, der mit ihm neu entsteht.
#[test]
fn shown_secrets_do_not_stay_in_the_buffer_for_text() {
    let glyphs = |ctx: &egui::Context| ctx.fonts(|f| f.image().pixels().iter().filter(|p| p.a() > 0).count());
    type Hide = fn(&mut AegisApp, &egui::Context);
    let everywhere: [(&str, Hide); 4] = [
        ("Sperren", |app, ctx| app.lock(ctx)),
        ("Eintrag schließen", |app, _| app.editor = None),
        ("Notfallcode schließen", |app, ctx| app.close_extra_key(ctx)),
        ("Notfallcode im Sperrbildschirm", |app, ctx| app.close_gate(ctx)),
    ];
    for (name, hide) in everywhere {
        let (mut app, ctx) = ready_to_draw("lock-text-buffer");
        if name == "Eintrag schließen" {
            app.open_editor(None);
        }
        drawn(&mut app, &ctx);
        run_ui(&ctx, egui::RawInput::default(), |ui| {
            ui.label(egui::RichText::new(('!'..='~').collect::<String>()).size(40.0));
        });
        let before = glyphs(&ctx);
        hide(&mut app, &ctx);
        drawn(&mut app, &ctx);
        assert!(glyphs(&ctx) < before, "{name}");
    }
}

/// Sonst holt Strg+Z im nächsten Eintrag das Passwort des vorigen zurück.
#[test]
fn closing_an_entry_forgets_its_typed_text() {
    let (mut app, ctx) = typed_password("close-undo");
    app.save_editor();
    assert!(app.editor.is_none());
    frame(&mut app, &ctx, Instant::now(), vec![]);
    let id = egui::Id::unique("entry_password");
    let state = ctx.data_mut(|d| d.get_temp::<egui::widgets::text_edit::TextEditState>(id));
    assert!(state.is_none(), "Verlauf des Passwortfelds ist noch da");
}

/// Wie `ready_to_draw`, mit einem neuen Eintrag, dessen Passwort angezeigt und ganz markiert ist.
fn revealed_password(name: &str) -> (AegisApp, egui::Context, MemoryClipboard) {
    let (mut app, ctx) = ready_to_draw(name);
    let clipboard = MemoryClipboard::default();
    app.clipboard = ClipboardGuard::new(Box::new(clipboard.clone()));
    app.open_editor(None);
    let editor = app.editor.as_mut().unwrap();
    editor.entry.password = "Sehr-Geheim-7".into();
    editor.reveal = true;
    frame(&mut app, &ctx, Instant::now(), vec![]);
    ctx.memory_mut(|m| m.request_focus(egui::Id::unique("entry_password")));
    let select_all = egui::Event::Key {
        key: egui::Key::A,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::COMMAND,
    };
    frame(&mut app, &ctx, Instant::now(), vec![]);
    frame(&mut app, &ctx, Instant::now(), vec![select_all]);
    (app, ctx, clipboard)
}

/// egui soll die Zwischenablage nie selbst lesen. Aegis übersetzt die Tasten und liest sie dafür selbst.
#[test]
fn clipboard_keys_go_through_aegis() {
    use egui::{Event, Key, Modifiers};
    let (mut app, ctx, clipboard) = revealed_password("clipboard-keys");
    *clipboard.content.borrow_mut() = Some("Zeile 1\r\nZeile 2".into());
    let mut hook = |key, modifiers: Modifiers| {
        let event = Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers };
        let mut input = egui::RawInput { events: vec![event.clone()], ..Default::default() };
        eframe::App::raw_input_hook(&mut app, &ctx, &mut input);
        input.events.retain(|e| *e != event);
        input.events
    };
    let ctrl = Modifiers { ctrl: true, ..Modifiers::COMMAND };
    let paste = [Event::Paste("Zeile 1\nZeile 2".into())];
    assert_eq!(hook(Key::V, ctrl), paste);
    assert_eq!(hook(Key::Insert, Modifiers::SHIFT), paste);
    assert_eq!(hook(Key::Paste, Modifiers::NONE), paste);
    assert_eq!(hook(Key::C, ctrl), [Event::Copy]);
    assert_eq!(hook(Key::Insert, ctrl), [Event::Copy]);
    assert_eq!(hook(Key::X, ctrl), [Event::Cut]);
    assert_eq!(hook(Key::Delete, Modifiers::SHIFT), [Event::Cut]);
    // AltGr+V, Umschalt+V und V allein sind keine Befehle.
    for modifiers in [ctrl | Modifiers::ALT, Modifiers::SHIFT, Modifiers::NONE] {
        assert_eq!(hook(Key::V, modifiers), []);
    }

    // Ohne Feld, in das der Text könnte, bleibt die Zwischenablage zu.
    ctx.memory_mut(|m| m.stop_text_input());
    let event = Event::Key { key: Key::V, physical_key: None, pressed: true, repeat: false, modifiers: ctrl };
    let mut input = egui::RawInput { events: vec![event], ..Default::default() };
    eframe::App::raw_input_hook(&mut app, &ctx, &mut input);
    assert_eq!(input.events, []);
}

#[test]
fn ctrl_c_and_ctrl_x_on_a_shown_password_use_the_protected_clipboard() {
    for (name, event) in [("ctrl-c", egui::Event::Copy), ("ctrl-x", egui::Event::Cut)] {
        let (mut app, ctx, clipboard) = revealed_password(name);
        let out = frame(&mut app, &ctx, Instant::now(), vec![event]);
        assert_eq!(unprotected_copy(&out), None, "{name}: nichts über die normale Zwischenablage");
        assert_eq!(clipboard.content.borrow().as_deref(), Some("Sehr-Geheim-7"), "{name}");
        // Und wie beim Knopf „Kopieren“ nach 30 Sekunden wieder weg.
        frame(&mut app, &ctx, Instant::now() + CLIPBOARD_CLEAR_AFTER, vec![]);
        assert_eq!(*clipboard.content.borrow(), None, "{name}");
    }
}

/// Ohne automatisches Leeren bleibt der Text beim Sperren in der Zwischenablage, Aegis selbst vergisst ihn.
#[test]
fn lock_forgets_the_copied_password_even_without_clearing() {
    let (mut app, ctx) = ready_to_draw("copy-lock-keep");
    let clipboard = MemoryClipboard::default();
    app.clipboard = ClipboardGuard::new(Box::new(clipboard.clone()));
    app.settings.clear_clipboard = false;
    app.copy_secret(&ctx, "Sehr-Geheim-7");
    app.lock(&ctx);
    assert_eq!(clipboard.content.borrow().as_deref(), Some("Sehr-Geheim-7"), "Einstellung ist aus");
    // Leeren wirkt nur auf einen Wert, den Aegis noch kennt.
    app.clipboard.clear_now();
    assert_eq!(clipboard.content.borrow().as_deref(), Some("Sehr-Geheim-7"), "Aegis kennt das Passwort noch");
}

/// Mit Frist kopiert, danach das Leeren ausgeschaltet: Die Frist gilt weiter und endet spätestens beim Sperren.
#[test]
fn lock_clears_a_copy_whose_time_is_still_running() {
    let (mut app, ctx) = ready_to_draw("copy-lock-timer");
    let clipboard = MemoryClipboard::default();
    app.clipboard = ClipboardGuard::new(Box::new(clipboard.clone()));
    app.copy_secret(&ctx, "Sehr-Geheim-7");
    app.settings.clear_clipboard = false;
    app.lock(&ctx);
    assert_eq!(*clipboard.content.borrow(), None);
}

/// Das Leeren kann auf andere Programme warten. Bis dahin müssen Tresor und Felder schon gelöscht sein.
#[test]
fn lock_forgets_the_vault_before_it_clears_the_clipboard() {
    /// Bricht beim Leeren ab, damit sichtbar wird, was davor geschehen ist.
    struct Stuck;
    impl Backend for Stuck {
        fn set_secret(&mut self, _text: &str) -> Result<(), ()> {
            Ok(())
        }
        fn read(&mut self) -> Option<String> {
            panic!("hängt")
        }
        fn clear(&mut self) -> bool {
            panic!("hängt")
        }
    }
    let (mut app, ctx) = ready_to_draw("copy-lock-order");
    app.clipboard = ClipboardGuard::new(Box::new(Stuck));
    app.copy_secret(&ctx, "Sehr-Geheim-7");
    app.master_form.current = Zeroizing::new("Pruef-Tresor-2026!".into());
    app.unlock_form.code = Zeroizing::new("0123".into());
    app.extra_key.typed = Zeroizing::new("0123".into());
    app.open_editor(None);
    let locked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| app.lock(&ctx)));
    assert!(locked.is_err(), "das Leeren wurde versucht");
    assert!(app.session.is_none() && app.editor.is_none() && app.master_form.current.is_empty());
    assert!(app.unlock_form.code.is_empty() && app.extra_key.typed.is_empty(), "Notfallcode");
}

#[test]
fn generated_password_cannot_be_selected_and_copied() {
    let (mut app, ctx) = ready_to_draw("generator-copy");
    app.nav = Nav::Generator;
    let secret = app.generated.password.to_string();
    let modifiers = egui::Modifiers::NONE;
    // Dreifachklick markiert eine Textzeile; über die ganze Höhe der Passwortkarte versuchen.
    for y in (90..220).step_by(6) {
        let pos = egui::pos2(130.0, y as f32);
        frame(&mut app, &ctx, Instant::now(), vec![egui::Event::PointerMoved(pos)]);
        for pressed in [true, false, true, false, true, false] {
            let button = egui::PointerButton::Primary;
            let click = egui::Event::PointerButton { pos, button, pressed, modifiers };
            frame(&mut app, &ctx, Instant::now(), vec![click]);
        }
        let out = frame(&mut app, &ctx, Instant::now(), vec![egui::Event::Copy]);
        assert_ne!(unprotected_copy(&out), Some(secret.as_str()), "Passwort bei y = {y} kopiert");
    }
    assert_eq!(*app.generated.password, secret, "kein Klick hat ein neues Passwort erzeugt");
}

#[test]
fn copy_buttons_beside_the_fields_use_the_protected_clipboard() {
    let (mut app, ctx) = ready_to_draw("copy-buttons");
    let clipboard = MemoryClipboard::default();
    app.clipboard = ClipboardGuard::new(Box::new(clipboard.clone()));
    app.open_editor(None);
    let [username, password] = copy_buttons(&mut app, &ctx);

    // Ein leeres Feld lässt die Zwischenablage in Ruhe.
    *clipboard.content.borrow_mut() = Some("vorher".into());
    for button in [username, password] {
        click(&mut app, &ctx, button.center());
        assert_eq!(clipboard.content.borrow().as_deref(), Some("vorher"));
    }

    let entry = &mut app.editor.as_mut().unwrap().entry;
    (entry.username, entry.password) = ("max.muster".into(), "Sehr-Geheim-7".into());
    for (button, text) in [(username, "max.muster"), (password, "Sehr-Geheim-7")] {
        click(&mut app, &ctx, button.center());
        assert_eq!(clipboard.content.borrow().as_deref(), Some(text));
        frame(&mut app, &ctx, Instant::now() + CLIPBOARD_CLEAR_AFTER, vec![]);
        assert_eq!(*clipboard.content.borrow(), None, "{text} nach 30 Sekunden wieder weg");
    }
}
