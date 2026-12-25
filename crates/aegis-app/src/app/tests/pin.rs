//! PIN: festlegen, entsperren, ändern, vergessen und Fehlversuche.

use super::*;

#[test]
fn first_start_then_pin_setup_then_pin_unlock() {
    let (mut app, ctx) = app("first");
    master(&mut app, &ctx, MASTER);
    assert!(app.session.is_some());
    assert!(app.needs_pin(), "nach dem Anlegen muss zuerst eine PIN festgelegt werden");
    assert!(app.pin_lock.is_none());

    // Zu einfache und ungleiche PINs werden abgelehnt, der Tresor bleibt ohne PIN.
    set_pin(&mut app, &ctx, None, "123456");
    assert_eq!(app.status.text, "Diese PIN ist zu leicht zu erraten (Zahlenfolge)");
    *app.pin_form.new = "482915".into();
    *app.pin_form.confirm = "482916".into();
    app.save_pin(&ctx, PinProof::FirstSetup, Instant::now());
    assert_eq!(app.status.text, "Die PINs stimmen nicht überein");
    assert!(app.needs_pin());

    set_pin(&mut app, &ctx, None, "482915");
    assert!(!app.needs_pin());
    assert_eq!(app.status.text, "PIN festgelegt");
    assert!(app.pin_form.new.is_empty() && app.pin_form.confirm.is_empty(), "PIN-Felder geleert");
    assert!(app.pin_lock.is_some(), "PIN-Sperre ist vorbereitet");

    // Einen Eintrag speichern, sperren, mit PIN wieder öffnen: Eintrag ist da.
    app.open_editor(None);
    app.editor.as_mut().unwrap().entry.title = "GitHub".into();
    app.save_editor();
    app.lock(&ctx);
    assert!(app.session.is_none(), "Sperren verwirft die Sitzung");
    assert!(app.pin_lock.is_some(), "nach dem Sperren gilt die PIN");
    pin(&mut app, &ctx, "482915");
    let session = app.session.as_ref().expect("mit PIN entsperrt");
    assert_eq!(session.vault().entries[0].title, "GitHub");
    assert!(app.unlock_form.pin.is_empty(), "PIN-Feld geleert");
}

#[test]
fn wrong_pins_count_down_wait_and_finally_need_the_master() {
    let (mut app, ctx) = ready("wrong");
    app.lock(&ctx);
    let mut now = Instant::now();
    for left in ["4 Versuche", "3 Versuche", "2 Versuche", "1 Versuch"] {
        pin_at(&mut app, &ctx, "000000", now);
        assert_eq!(app.status.text, format!("Falsche PIN – noch {left}, dann 60 Sekunden Wartezeit"));
        assert!(app.unlock_form.pin.is_empty(), "falsche PIN wird aus dem Feld gelöscht");
    }
    pin_at(&mut app, &ctx, "000000", now);
    assert_eq!(app.status.text, "5 falsche PINs");
    // Während der Wartezeit hilft auch die richtige PIN nicht und nichts wird gezählt.
    pin_at(&mut app, &ctx, "482915", now + Duration::from_secs(59));
    assert!(app.session.is_none() && app.pin_guard.failures() == 5);

    for _ in 5..40 {
        now += app.pin_guard.waiting(now).unwrap_or_default();
        app.master_entered = Some(MasterEntered::new(now, SystemTime::now())); // 8 Stunden hier ausklammern
        pin_at(&mut app, &ctx, "000000", now);
    }
    assert!(app.pin_lock.is_none(), "nach der letzten Stufe keine PIN mehr");
    assert_eq!(app.status.text, "Zu viele falsche PINs – bitte mit dem Master-Passwort entsperren");
    pin_at(&mut app, &ctx, "482915", now);
    assert!(app.session.is_none());

    master_at(&mut app, &ctx, MASTER, now);
    assert!(app.session.is_some());
    assert!(app.pin_lock.is_some(), "nach dem Master-Passwort gilt die PIN wieder");
    assert_eq!(app.status.text, "Vor dem Entsperren: 40 falsche PINs");
    assert_eq!(app.pin_guard.failures(), 0);
}

#[test]
fn pin_needs_the_master_again_after_eight_hours() {
    let (mut app, ctx) = ready_to_draw("expiry");
    let start = Instant::now();
    app.lock(&ctx);
    frame(&mut app, &ctx, start + Duration::from_secs(7 * 3600), vec![]);
    assert!(app.pin_lock.is_some());
    frame(&mut app, &ctx, start + Duration::from_secs(8 * 3600), vec![]);
    assert!(app.pin_lock.is_none());
    assert_eq!(app.status.text, "Nach 8 Stunden ist wieder das Master-Passwort nötig");
}

/// Ohne gezeichneten Durchlauf (minimiertes Fenster) muss die Frist trotzdem gelten.
#[test]
fn expired_pin_is_refused_without_a_redraw() {
    let (mut app, ctx) = ready("expiry-direct");
    app.lock(&ctx);
    pin_at(&mut app, &ctx, "482915", Instant::now() + Duration::from_secs(8 * 3600));
    assert!(app.session.is_none());
}

#[test]
fn eight_hours_do_not_close_an_open_vault() {
    let (mut app, ctx) = ready_to_draw("expiry-open");
    app.settings.auto_lock = false;
    frame(&mut app, &ctx, Instant::now() + Duration::from_secs(9 * 3600), vec![]);
    assert!(app.session.is_some());
}

/// PIN aus einer älteren Version, die heute nicht mehr erlaubt ist.
#[test]
fn forbidden_old_pin_must_be_replaced() {
    let (mut app, ctx) = ready("old-pin");
    let mut vault = app.session.as_ref().unwrap().vault().clone();
    vault.pin = Some("010190".into());
    assert!(app.commit(vault));
    app.lock(&ctx);
    master(&mut app, &ctx, MASTER);
    assert!(app.needs_pin());
    assert!(app.pin_lock.is_none(), "die verbotene PIN entsperrt nichts mehr");
    set_pin(&mut app, &ctx, None, "739164");
    assert!(!app.needs_pin() && app.pin_lock.is_some());
}

#[test]
fn successful_pin_resets_failure_count() {
    let (mut app, ctx) = ready("reset");
    app.lock(&ctx);
    pin(&mut app, &ctx, "000000");
    pin(&mut app, &ctx, "482915");
    assert!(app.session.is_some());
    assert_eq!(app.status.text, "Vor dem Entsperren: 1 falsche PIN");
    assert_eq!(app.pin_guard.failures(), 0);
}

#[test]
fn forgot_pin_unlocks_with_master() {
    let (mut app, ctx) = ready("forgot");
    app.lock(&ctx);
    app.unlock_form.use_master = true; // „PIN vergessen?“
    master(&mut app, &ctx, "falsches-passwort");
    assert!(app.session.is_none());
    assert!(app.status.error);
    master(&mut app, &ctx, MASTER);
    assert!(app.session.is_some());
    assert!(!app.unlock_form.use_master);
    // Die PIN gilt danach weiter.
    app.lock(&ctx);
    pin(&mut app, &ctx, "482915");
    assert!(app.session.is_some());
}

#[test]
fn change_pin_in_settings() {
    let (mut app, ctx) = ready("change");
    for wrong in ["", "48291", "4829157391640"] {
        set_pin(&mut app, &ctx, Some(wrong), "739164");
        assert_eq!(app.status.text, "Eine PIN hat 6 bis 12 Ziffern", "{wrong:?}");
    }
    set_pin(&mut app, &ctx, Some("111222"), "123456");
    assert_eq!(app.status.text, "Diese PIN ist zu leicht zu erraten (Zahlenfolge)");
    assert_eq!(app.pin_guard.failures(), 0, "Tippfehler kosten keinen Versuch");
    for (wrong, left) in [("111222", 4), ("4829150", 3)] {
        set_pin(&mut app, &ctx, Some(wrong), "739164");
        assert_eq!(
            app.status.text,
            format!("Aktuelle PIN ist falsch – noch {left} Versuche, dann 60 Sekunden Wartezeit")
        );
    }
    assert!(app.pin_form.current.is_empty());

    set_pin(&mut app, &ctx, Some("482915"), "739164");
    assert_eq!(app.status.text, "PIN geändert");
    assert_eq!(app.pin_guard.failures(), 0, "nach der richtigen PIN von vorn zählen");
    assert_eq!(app.session.as_ref().unwrap().vault().pin.as_deref(), Some("739164"));

    app.lock(&ctx);
    pin(&mut app, &ctx, "482915");
    assert!(app.session.is_none(), "alte PIN gilt nicht mehr");
    pin(&mut app, &ctx, "739164");
    assert!(app.session.is_some(), "neue PIN entsperrt");
}

/// Sonst ließe sich die PIN bei offenem Tresor schneller raten, oder Sperren gäbe neue Versuche.
#[test]
fn wrong_pins_count_together_in_settings_and_on_the_lock_screen() {
    let (mut app, ctx) = ready("change-pin-shared");
    let now = Instant::now();
    for _ in 0..3 {
        change_pin_at(&mut app, &ctx, "000000", now);
    }
    app.lock(&ctx);
    pin_at(&mut app, &ctx, "000000", now);
    assert_eq!(app.status.text, "Falsche PIN – noch 1 Versuch, dann 60 Sekunden Wartezeit");
    master_at(&mut app, &ctx, MASTER, now);
    assert_eq!(app.pin_guard.failures(), 0);

    for _ in 0..5 {
        change_pin_at(&mut app, &ctx, "000000", now);
    }
    assert_eq!(app.status.text, "5 falsche PINs");
    change_pin_at(&mut app, &ctx, "482915", now);
    assert_eq!(app.status.text, "Nächster Versuch in 1:00", "auch die richtige PIN muss warten");
    app.lock(&ctx);
    pin_at(&mut app, &ctx, "482915", now + Duration::from_secs(59));
    assert!(app.session.is_none(), "die Wartezeit gilt auch im Sperrbildschirm");
    pin_at(&mut app, &ctx, "482915", now + Duration::from_secs(61));
    assert!(app.session.is_some());
    change_pin_at(&mut app, &ctx, "482915", now + Duration::from_secs(61));
    assert_eq!(app.status.text, "PIN geändert");
}

#[test]
fn too_many_wrong_pins_in_settings_need_the_master() {
    let (mut app, ctx) = ready("change-pin-blocked");
    app.persisted.delete_vault_after_failures = true;
    let mut now = Instant::now();
    for _ in 0..40 {
        now += app.pin_guard.waiting(now).unwrap_or_default();
        change_pin_at(&mut app, &ctx, "000000", now);
    }
    let blocked = "Zu viele falsche PINs – bitte „PIN vergessen?“ wählen";
    assert_eq!(app.status.text, blocked);
    assert!(app.pin_lock.is_none(), "auch im Sperrbildschirm keine PIN mehr");
    assert!(vault_path(&app).exists(), "falsche PINs löschen nie den Tresor");
    now += Duration::from_secs(48 * 3600);
    change_pin_at(&mut app, &ctx, "482915", now);
    assert_eq!(app.status.text, blocked, "die richtige PIN hilft nicht mehr");
    assert_eq!(app.pin_guard.failures(), 40);

    forgotten_pin(&mut app, &ctx, MASTER, "739164", now);
    assert_eq!(app.status.text, "PIN geändert");
    assert_eq!(app.pin_guard.failures(), 0);
    app.lock(&ctx);
    pin(&mut app, &ctx, "739164");
    assert!(app.session.is_some());
}

/// Wer das Master-Passwort kennt, darf danach wieder die PIN nehmen, wie nach dem Entsperren damit.
#[test]
fn changing_the_master_resets_wrong_pins() {
    let (mut app, ctx) = ready("change-master-pins");
    change_pin_at(&mut app, &ctx, "000000", Instant::now());
    change_master(&mut app, &ctx, "falsch", NEW_MASTER, Instant::now());
    assert_eq!(app.pin_guard.failures(), 1);
    change_master(&mut app, &ctx, MASTER, NEW_MASTER, Instant::now());
    assert_eq!(app.pin_guard.failures(), 0);
}

/// Die App kennt die Länge der PIN nicht. Würde sie nach sechs Ziffern von selbst entsperren, zählte jede
/// längere PIN als falsch.
#[test]
fn long_pin_is_typed_completely_and_confirmed_with_enter() {
    let (mut app, ctx) = ready_to_draw("long-pin");
    set_pin(&mut app, &ctx, Some("482915"), "739164208517");
    assert_eq!(app.status.text, "PIN geändert");
    app.lock(&ctx);
    frame(&mut app, &ctx, Instant::now(), vec![]);
    type_text(&mut app, &ctx, "739164208517");
    assert!(app.pending.is_none(), "beim Tippen startet nichts");
    press(&mut app, &ctx, egui::Key::Enter);
    settle(&mut app, &ctx);
    assert!(app.session.is_some(), "{}", app.status.text);
}

/// Eine eingefügte PIN wird nie still gekürzt: Der Nutzer wüsste sonst nicht, welche PIN gilt.
#[test]
fn pasted_pin_is_saved_completely_or_not_at_all() {
    let (mut app, ctx) = app("paste-setup");
    theme::install_fonts(&ctx);
    master(&mut app, &ctx, MASTER);
    for id in ["new_pin", "new_pin_confirm"] {
        paste(&mut app, &ctx, id, "4829 1573 9164 5");
    }
    app.save_pin(&ctx, PinProof::FirstSetup, Instant::now());
    assert_eq!(app.status.text, "Die PIN muss aus 6 bis 12 Ziffern bestehen");
    assert!(app.needs_pin());

    app.pin_form.new.clear();
    app.pin_form.confirm.clear();
    for id in ["new_pin", "new_pin_confirm"] {
        paste(&mut app, &ctx, id, " 4829 1573 9164 ");
    }
    app.save_pin(&ctx, PinProof::FirstSetup, Instant::now());
    settle(&mut app, &ctx);
    assert_eq!(app.session.as_ref().unwrap().vault().pin.as_deref(), Some("482915739164"));
    assert_eq!(text_edit_states(&ctx), 0, "kein Rest im Undo-Verlauf");

    app.nav = Nav::Settings;
    app.pin_form.open = true;
    frame(&mut app, &ctx, Instant::now(), vec![]);
    for (id, text) in
        [("current_pin", "4829 1573 9164"), ("new_pin", "7391-6420-8517"), ("new_pin_confirm", "7391-6420-8517")]
    {
        paste(&mut app, &ctx, id, text);
    }
    app.save_pin(&ctx, PinProof::CurrentPin, Instant::now());
    settle(&mut app, &ctx);
    assert_eq!(app.session.as_ref().unwrap().vault().pin.as_deref(), Some("739164208517"));

    app.lock(&ctx);
    type_into(&mut app, &ctx, "unlock_pin", "7391 6420 8517");
    press(&mut app, &ctx, egui::Key::Enter);
    settle(&mut app, &ctx);
    assert!(app.session.is_some(), "{}", app.status.text);
}

/// Eine PIN mit falscher Länge kann nicht stimmen und kostet deshalb nirgends einen Versuch.
#[test]
fn too_long_pin_is_refused_without_an_attempt() {
    let long = "4829 1573 9164 5";
    let (mut app, ctx, copy) = with_copy("long-paste");
    theme::install_fonts(&ctx);
    type_into(&mut app, &ctx, "unlock_pin", long);
    press(&mut app, &ctx, egui::Key::Enter);
    assert_eq!(app.status.text, "Eine PIN hat 6 bis 12 Ziffern");
    assert!(app.pending.is_none());
    assert_eq!(app.pin_guard.failures(), 0);

    check_backup_at(&mut app, &ctx, &copy, (MASTER, "4829157391645"), Instant::now());
    assert_eq!(app.status.text, "Eine PIN hat 6 bis 12 Ziffern");
    assert_eq!((app.master_attempts.count(), app.restore_attempts.count()), (0, 0));
    app.close_gate(&ctx);

    fs::remove_file(&app.files.as_ref().unwrap().state).unwrap();
    app.pin_lock = None;
    master(&mut app, &ctx, MASTER);
    assert!(matches!(app.gate, Some(Gate::Unconfirmed { .. })));
    type_into(&mut app, &ctx, "unlock_pin", long);
    app.confirm_vault(&ctx, Instant::now());
    assert_eq!(app.status.text, "Eine PIN hat 6 bis 12 Ziffern");
    assert_eq!(app.restore_attempts.count(), 0);
    app.unlock_form.pin.clear();
    type_into(&mut app, &ctx, "unlock_pin", "4829 15");
    app.confirm_vault(&ctx, Instant::now());
    assert!(app.session.is_some(), "{}", app.status.text);
}

#[test]
fn too_short_pin_costs_no_attempt_and_keeps_the_field_ready() {
    let (mut app, ctx) = ready_to_draw("short-pin");
    app.lock(&ctx);
    frame(&mut app, &ctx, Instant::now(), vec![]);
    type_text(&mut app, &ctx, "48291");
    press(&mut app, &ctx, egui::Key::Enter);
    assert_eq!(app.status.text, "Eine PIN hat 6 bis 12 Ziffern");
    assert!(app.pending.is_none());
    assert_eq!(app.pin_guard.failures(), 0);
    frame(&mut app, &ctx, Instant::now(), vec![]);
    type_text(&mut app, &ctx, "5");
    press(&mut app, &ctx, egui::Key::Enter);
    settle(&mut app, &ctx);
    assert!(app.session.is_some(), "{}", app.status.text);
}

#[test]
fn restart_always_asks_for_master_and_keeps_pin() {
    let (app, ctx) = ready("restart");
    let files = app.files.clone();
    drop(app);
    // „Neustart“: neue App, gleicher Tresor.
    let mut app = app_at(files);
    assert!(app.pin_lock.is_none(), "nach dem Start keine PIN-Sperre");
    pin(&mut app, &ctx, "482915");
    assert!(app.session.is_none(), "PIN allein öffnet nach dem Start nichts");
    master(&mut app, &ctx, MASTER);
    assert!(!app.needs_pin(), "PIN aus dem Tresor bleibt erhalten");
    app.lock(&ctx);
    pin(&mut app, &ctx, "482915");
    assert!(app.session.is_some());
}

#[test]
fn changed_master_password_rebuilds_pin_lock() {
    let (mut app, ctx) = ready("master");
    change_master(&mut app, &ctx, MASTER, NEW_MASTER, Instant::now());
    assert!(app.pin_lock.is_some());
    app.lock(&ctx);
    pin(&mut app, &ctx, "482915");
    assert!(app.session.is_some(), "PIN funktioniert mit dem neuen Schlüssel");
}

#[test]
fn lock_before_pin_lock_is_ready_needs_master() {
    let (mut app, ctx) = ready("early");
    app.start_pin_wrap(&ctx); // läuft noch …
    app.lock(&ctx); // … und wird beim Sperren verworfen
    assert!(app.pin_lock.is_none() && app.pin_wrap.is_none());
    settle(&mut app, &ctx);
    assert!(app.pin_lock.is_none(), "kein späteres Umspringen auf die PIN");
}

#[test]
fn forgotten_pin_is_replaced_with_the_master_password() {
    let (mut app, ctx) = ready("pin-forgotten");
    let now = Instant::now();
    forgotten_pin(&mut app, &ctx, MASTER, "123456", now);
    assert!(app.status.text.starts_with("Diese PIN ist zu leicht zu erraten"));
    assert_eq!(app.restore_attempts.count(), 0);
    forgotten_pin(&mut app, &ctx, MASTER, "739164", now);
    assert_eq!(app.status.text, "PIN geändert");
    assert!(app.pin_form.master.is_empty() && app.pin_form.new.is_empty());
    assert_eq!(app.restore_attempts.count(), 0);
    app.lock(&ctx);
    pin(&mut app, &ctx, "482915");
    assert!(app.session.is_none(), "alte PIN gilt nicht mehr");
    pin(&mut app, &ctx, "739164");
    assert!(app.session.is_some());
}

#[test]
fn forgotten_pin_needs_the_right_master_and_waits_after_five_failures() {
    let (mut app, ctx) = ready("pin-forgotten-wrong");
    app.persisted.delete_vault_after_failures = true;
    let now = Instant::now();
    forgotten_pin(&mut app, &ctx, "", "739164", now);
    assert_eq!((app.status.text.as_str(), app.restore_attempts.count()), ("Bitte das Master-Passwort eingeben", 0));
    forgotten_pin(&mut app, &ctx, "falsch", "739164", now);
    assert_eq!(app.status.text, "Falsches Master-Passwort – noch 4 Versuche, dann 60 Sekunden Wartezeit");
    for _ in 0..4 {
        forgotten_pin(&mut app, &ctx, "falsch", "739164", now);
    }
    forgotten_pin(&mut app, &ctx, MASTER, "739164", now);
    assert_eq!(app.status.text, "Nächster Versuch in 1:00");
    assert_eq!(app.session.as_ref().unwrap().vault().pin.as_deref(), Some("482915"));
    assert_eq!(app.master_attempts.count(), 0);
    assert!(vault_path(&app).exists(), "hier wird nie der Tresor gelöscht");
    forgotten_pin(&mut app, &ctx, MASTER, "739164", now + Duration::from_secs(61));
    assert_eq!(app.status.text, "PIN geändert");
}

#[test]
fn settings_show_the_wait_for_the_current_pin() {
    let (mut app, ctx) = ready_to_draw("change-pin-notice");
    (app.nav, app.pin_form.open) = (Nav::Settings, true);
    for _ in 0..5 {
        change_pin_at(&mut app, &ctx, "000000", Instant::now());
    }
    let waits = |texts: &[String]| texts.iter().any(|t| t.starts_with("Nächster Versuch in "));
    let texts = texts_at(&mut app, &ctx, 1200.0);
    assert!(!has(&texts, "Speichern") && waits(&texts), "{texts:?}");
    // Mit dem Master-Passwort geht es sofort weiter.
    app.pin_form.forgotten = true;
    let texts = texts_at(&mut app, &ctx, 1200.0);
    assert!(has(&texts, "Speichern") && !waits(&texts), "{texts:?}");
}

#[test]
fn lock_clears_the_forgotten_pin_form() {
    let (mut app, ctx) = ready_to_draw("pin-forgotten-lock");
    app.nav = Nav::Settings;
    (app.pin_form.open, app.pin_form.forgotten) = (true, true);
    *app.pin_form.master = "abc".into();
    frame(&mut app, &ctx, Instant::now(), vec![]);
    app.lock(&ctx);
    assert!(app.pin_form.master.is_empty() && !app.pin_form.forgotten);
}
