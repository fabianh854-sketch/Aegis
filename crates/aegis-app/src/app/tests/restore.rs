//! Ältere und unbekannte Tresordateien, Backups und ein zweites Fenster.

use aegis_core::AegisError;

use super::*;
use crate::app::status::NOT_REMEMBERED;

#[test]
fn older_file_is_refused_with_master_and_with_pin() {
    let (mut app, ctx, copy) = with_copy("old-file");
    fs::copy(&copy, vault_path(&app)).unwrap();
    pin(&mut app, &ctx, "482915");
    assert!(app.session.is_none());
    assert!(app
        .status
        .text
        .starts_with("Diese Tresordatei ist veraltet und wird nicht angenommen.\nStand der Datei: "));
    assert_eq!(app.pin_guard.failures(), 0, "die PIN war richtig");
    for _ in 0..6 {
        master(&mut app, &ctx, MASTER);
        assert!(app.session.is_none() && app.gate.is_none());
        assert!(app.status.text.starts_with("Diese Tresordatei ist veraltet"), "{}", app.status.text);
    }
    assert_eq!(app.master_attempts.count(), 0, "das Passwort war richtig");
}

/// Sonst könnte eine vertauschte Datei Wartezeiten auslösen oder bis zum Löschen des Tresors führen.
#[test]
fn too_large_file_is_reported_and_costs_no_attempt() {
    let (mut app, ctx, copy) = with_copy("too-large");
    for path in [&copy, &vault_path(&app)] {
        fs::OpenOptions::new().write(true).open(path).unwrap().set_len(64 * 1024 * 1024 + 1).unwrap();
    }
    pin(&mut app, &ctx, "482915");
    assert!(app.session.is_none());
    assert!(app.status.text.starts_with("Die Datei ist größer als 64 MB"), "{}", app.status.text);
    assert_eq!(app.pin_guard.failures(), 0, "die PIN war richtig");
    master(&mut app, &ctx, MASTER);
    assert!(app.session.is_none());
    assert!(app.status.text.starts_with("Die Datei ist größer als 64 MB"), "{}", app.status.text);
    check_backup_at(&mut app, &ctx, &copy, (MASTER, "482915"), Instant::now());
    assert!(app.status.text.starts_with("Die Datei ist größer als 64 MB"), "{}", app.status.text);
    assert_eq!((app.master_attempts.count(), app.restore_attempts.count()), (0, 0), "das Passwort war richtig");
}

#[test]
fn restore_shows_the_stand_before_anything_is_replaced() {
    let (mut app, ctx, copy) = with_copy("restore");
    let before = fs::read(vault_path(&app)).unwrap();
    let now = Instant::now();
    check_backup_at(&mut app, &ctx, &copy, (MASTER, "482915"), now);
    let Some(Gate::Backup { stand, .. }) = &app.gate else { panic!("{}", app.status.text) };
    assert!(stand.starts_with("Stand: ") && stand.ends_with(" · 1 Eintrag"), "{stand}");
    assert!(app.unlock_form.password.is_empty() && app.unlock_form.pin.is_empty());
    assert_eq!(fs::read(vault_path(&app)).unwrap(), before);

    // Abbrechen lässt alles, wie es war.
    app.close_gate(&ctx);
    master(&mut app, &ctx, MASTER);
    assert_eq!(titles(&app), ["Alt", "Neu"]);
    app.lock(&ctx);

    check_backup_at(&mut app, &ctx, &copy, (MASTER, "482915"), now);
    app.restore_backup(&ctx, now);
    settle(&mut app, &ctx);
    assert_eq!((titles(&app), app.status.text.as_str()), (vec!["Alt".to_string()], "Backup wiederhergestellt"));
    // Danach normal weiter: speichern, sperren, PIN, Neustart.
    save_entry(&mut app, "Danach");
    app.lock(&ctx);
    pin(&mut app, &ctx, "482915");
    assert_eq!(titles(&app), ["Alt", "Danach"]);
    let mut app = app_at(app.files.clone());
    master(&mut app, &ctx, MASTER);
    assert_eq!(titles(&app), ["Alt", "Danach"]);
}

#[test]
fn restore_without_or_with_wrong_pin_does_nothing() {
    let (mut app, ctx, copy) = with_copy("restore-pin");
    let mut now = Instant::now();
    check_backup_at(&mut app, &ctx, &copy, (MASTER, ""), now);
    assert_eq!(app.status.text, "Bitte auch die PIN eingeben");
    assert_eq!(app.restore_attempts.count(), 0);
    for left in ["4 Versuche", "3 Versuche", "2 Versuche", "1 Versuch"] {
        check_backup_at(&mut app, &ctx, &copy, (MASTER, "000000"), now);
        assert_eq!(app.status.text, format!("Falsche PIN – noch {left}, dann 60 Sekunden Wartezeit"));
    }
    check_backup_at(&mut app, &ctx, &copy, (MASTER, "000000"), now);
    assert_eq!(app.status.text, "Falsche PIN");
    assert_eq!(app.master_attempts.count(), 0, "das Master-Passwort war richtig");

    // Die Wartezeit gilt auch für die richtige PIN und nach einem Neustart.
    let mut app = app_at(app.files.clone());
    check_backup_at(&mut app, &ctx, &copy, (MASTER, "482915"), now);
    assert!(matches!(app.gate, Some(Gate::Form(_))));
    now += Duration::from_secs(61);
    check_backup_at(&mut app, &ctx, &copy, (MASTER, "482915"), now);
    assert!(matches!(app.gate, Some(Gate::Backup { .. })), "{}", app.status.text);
}

/// Das Wiederherstellen darf kein zweiter Weg sein, das Master-Passwort zu raten.
#[test]
fn guesses_at_a_copy_count_like_guesses_at_the_vault() {
    let (mut app, ctx, copy) = with_copy("restore-guess");
    let now = Instant::now();
    for _ in 0..5 {
        check_backup_at(&mut app, &ctx, &copy, ("falsch", "482915"), now);
    }
    assert_eq!(app.status.text, "5 falsche Master-Passwörter");
    app.close_gate(&ctx);
    master_at(&mut app, &ctx, MASTER, now);
    assert!(app.session.is_none(), "die Wartezeit gilt auch im Sperrbildschirm");

    let (mut app, ctx, copy) = with_copy("restore-guess-delete");
    app.persisted.delete_vault_after_failures = true;
    for _ in 0..5 {
        check_backup_at(&mut app, &ctx, &copy, ("falsch", "482915"), now);
    }
    assert!(!vault_path(&app).exists(), "wie im Sperrbildschirm, wenn das Löschen eingeschaltet ist");
    assert!(app.gate.is_none());
}

/// Ein Backup mit fremdem Passwort oder eine falsche PIN dürfen den Tresor nie löschen.
#[test]
fn failures_at_another_backup_never_delete_the_vault() {
    let (mut other, other_ctx) = ready("restore-foreign-source");
    save_entry(&mut other, "Anderer Tresor");
    let (mut app, ctx, copy) = with_copy("restore-foreign");
    app.persisted.delete_vault_after_failures = true;
    let mut now = Instant::now();
    for n in 0..12 {
        now += app.restore_attempts.waiting(now).unwrap_or_default();
        let (source, login) =
            if n % 2 == 0 { (vault_path(&other), ("falsch", "482915")) } else { (copy.clone(), (MASTER, "000000")) };
        check_backup_at(&mut app, &ctx, &source, login, now);
    }
    assert_eq!((app.restore_attempts.count(), app.master_attempts.count()), (12, 0));
    assert!(vault_path(&app).exists());
    app.close_gate(&ctx);
    master_at(&mut app, &ctx, MASTER, now);
    assert_eq!(titles(&app), ["Alt", "Neu"]);
    drop(other_ctx);
}

/// Das richtige Master-Passwort zählt auch an einem beschädigten Backup nicht als falsch.
#[test]
fn damaged_backup_never_deletes_the_vault() {
    let (mut app, ctx, copy) = with_copy("restore-damaged");
    app.persisted.delete_vault_after_failures = true;
    let automatic = aegis_core::automatic_backup(&vault_path(&app)).unwrap();
    for path in [&copy, &automatic] {
        let mut data = fs::read(path).unwrap();
        *data.last_mut().unwrap() ^= 1;
        fs::write(path, data).unwrap();
    }
    let now = Instant::now();
    for source in [&copy, &automatic] {
        for _ in 0..6 {
            check_backup_at(&mut app, &ctx, source, (MASTER, "482915"), now);
            assert_eq!(app.status.text, AegisError::BackupDamaged.to_string());
        }
    }
    assert_eq!((app.master_attempts.count(), app.restore_attempts.count()), (0, 0), "das Passwort war richtig");

    // Falsche Passwörter zählen weiter, und das richtige dazwischen setzt den Zähler nicht zurück.
    for _ in 0..4 {
        check_backup_at(&mut app, &ctx, &copy, ("falsch", "482915"), now);
    }
    check_backup_at(&mut app, &ctx, &copy, (MASTER, "482915"), now);
    assert_eq!(app.master_attempts.count(), 4);
    assert!(vault_path(&app).exists());
    check_backup_at(&mut app, &ctx, &copy, ("falsch", "482915"), now);
    assert!(!vault_path(&app).exists(), "fünf falsche Passwörter löschen den Tresor wie bisher");
}

/// Neuer PC oder gelöschter Stand: Rückfrage, und ohne PIN geht nichts auf.
#[test]
fn unknown_vault_opens_only_after_confirmation_with_pin() {
    let (mut app, ctx, _) = with_copy("unknown");
    let files = app.files.clone().unwrap();
    fs::remove_file(&files.state).unwrap();
    pin(&mut app, &ctx, "482915");
    assert!(app.session.is_none());
    assert!(app.status.text.contains("bitte mit dem Master-Passwort entsperren"), "{}", app.status.text);

    master(&mut app, &ctx, MASTER);
    assert!(app.session.is_none() && matches!(app.gate, Some(Gate::Unconfirmed { .. })));
    assert_eq!(app.master_attempts.count(), 0);
    let now = Instant::now();
    app.confirm_vault(&ctx, now);
    assert_eq!(app.status.text, "Bitte auch die PIN eingeben");
    *app.unlock_form.pin = "000000".into();
    app.confirm_vault(&ctx, now);
    assert!(app.session.is_none() && app.status.text.starts_with("Falsche PIN – noch 4 Versuche"));

    app.close_gate(&ctx); // „Nein, nicht öffnen“
    assert!(!files.state.exists(), "ohne Bestätigung wird nichts gemerkt");
    master(&mut app, &ctx, MASTER);
    *app.unlock_form.pin = "482915".into();
    app.confirm_vault(&ctx, now);
    settle(&mut app, &ctx);
    assert_eq!(titles(&app), ["Alt", "Neu"]);
    assert!(app.session.as_ref().unwrap().is_remembered() && files.state.exists());
    assert!(app.gate.is_none() && app.unlock_form.pin.is_empty());
    assert_eq!(app.restore_attempts.count(), 0);
}

#[test]
fn vault_of_v0_3_6_needs_one_click_after_the_update() {
    let (mut app, ctx) = app("update");
    let file = include_bytes!("../../../../aegis-core/tests/fixtures/vault-v0.3.6.bin");
    fs::write(vault_path(&app), file).unwrap();
    master(&mut app, &ctx, MASTER);
    let Some(Gate::Unconfirmed { stand, .. }) = &app.gate else { panic!("{}", app.status.text) };
    assert!(stand.starts_with("Laut Windows zuletzt geändert: ") && stand.ends_with(" · 2 Einträge"), "{stand}");
    app.confirm_vault(&ctx, Instant::now());
    settle(&mut app, &ctx);
    assert_eq!(titles(&app), ["GitHub", "Bank"]);
    assert_eq!(app.status.text, "");
    let mut app = app_at(app.files.clone());
    master(&mut app, &ctx, MASTER);
    assert_eq!(titles(&app), ["GitHub", "Bank"], "beim zweiten Mal ohne Rückfrage");
}

#[test]
fn import_on_a_new_pc_needs_the_pin_too() {
    let (_, _, copy) = with_copy("import-source");
    let (mut app, ctx) = app("import");
    let now = Instant::now();
    check_backup_at(&mut app, &ctx, &copy, (MASTER, ""), now);
    assert_eq!(app.status.text, "Bitte auch die PIN eingeben");
    check_backup_at(&mut app, &ctx, &copy, (MASTER, "482915"), now);
    app.restore_backup(&ctx, now);
    settle(&mut app, &ctx);
    assert_eq!(titles(&app), ["Alt"]);
}

#[test]
fn unconfirmed_vault_is_dropped_after_five_minutes_and_on_lock() {
    let (mut app, ctx, copy) = with_copy("gate-idle");
    let now = Instant::now();
    check_backup_at(&mut app, &ctx, &copy, (MASTER, "482915"), now);
    app.last_activity = now;
    frame(&mut app, &ctx, now + AUTO_LOCK_AFTER - Duration::from_secs(1), vec![]);
    assert!(app.gate.is_some());
    frame(&mut app, &ctx, now + AUTO_LOCK_AFTER, vec![egui::Event::PointerMoved(egui::pos2(9.0, 9.0))]);
    assert!(app.gate.is_none());
    check_backup_at(&mut app, &ctx, &copy, (MASTER, "482915"), now);
    app.lock(&ctx);
    assert!(app.gate.is_none());
}

/// Eine kürzere Zeit gilt auch hier, eine längere nicht: Zum Bestätigen reichen fünf Minuten.
#[test]
fn unconfirmed_vault_follows_only_a_shorter_lock_time() {
    let (mut app, ctx, copy) = with_copy("gate-lock-time");
    let now = Instant::now();
    for (choice, minutes) in [(0, 1), (4, 5)] {
        app.persisted.lock_after = settings::LockAfter::CHOICES[choice];
        check_backup_at(&mut app, &ctx, &copy, (MASTER, "482915"), now);
        app.last_activity = now;
        let due = now + Duration::from_secs(60 * minutes);
        frame(&mut app, &ctx, due - Duration::from_secs(1), vec![]);
        assert!(app.gate.is_some());
        frame(&mut app, &ctx, due, vec![]);
        assert!(app.gate.is_none());
        let unit = if minutes == 1 { "Minute" } else { "Minuten" };
        assert_eq!(app.status.text, format!("Nach {minutes} {unit} ohne Bestätigung abgebrochen"));
    }
}

#[test]
fn damaged_vault_comes_back_from_the_automatic_backup() {
    let (mut app, ctx, _) = with_copy("damaged");
    let path = vault_path(&app);
    let mut data = fs::read(&path).unwrap();
    data[20] ^= 1;
    fs::write(&path, data).unwrap();
    master(&mut app, &ctx, MASTER);
    assert!(app.status.text.contains("beschädigt"), "{}", app.status.text);
    let now = Instant::now();
    app.open_restore(&ctx); // wählt die automatische Sicherung selbst
    *app.unlock_form.password = MASTER.into();
    *app.unlock_form.pin = "482915".into();
    app.check_backup(ctx.clone(), now);
    settle(&mut app, &ctx);
    app.restore_backup(&ctx, now);
    settle(&mut app, &ctx);
    assert_eq!(titles(&app), ["Alt"]);
}

#[test]
fn second_window_is_told_instead_of_overwriting() {
    let (mut first, ctx) = ready("two-windows");
    let mut second = app_at(first.files.clone());
    master(&mut second, &ctx, MASTER);
    save_entry(&mut first, "Aus Fenster 1");
    second.open_editor(None);
    second.editor.as_mut().unwrap().entry.title = "Aus Fenster 2".into();
    second.save_editor();
    assert!(second.status.error && second.status.text.contains("anderen Aegis-Fenster"), "{}", second.status.text);
    assert!(second.editor.is_some(), "die Eingabe bleibt stehen");
    let mut third = app_at(first.files.clone());
    master(&mut third, &ctx, MASTER);
    assert_eq!(titles(&third), ["Aus Fenster 1"]);
}

#[test]
fn failing_to_remember_is_reported() {
    let (mut app, ctx) = ready("not-remembered");
    let state = app.files.clone().unwrap().state;
    fs::remove_file(&state).unwrap();
    fs::create_dir(&state).unwrap(); // Ordner statt Datei: Schreiben scheitert
    app.open_editor(None);
    app.editor.as_mut().unwrap().entry.title = "A".into();
    app.save_editor();
    assert_eq!(app.status.text, format!("Gespeichert. {NOT_REMEMBERED}"));
    assert!(app.status.error && app.editor.is_none());
    drop(ctx);
}

#[test]
fn restore_screens_draw_without_panic() {
    let (mut app, ctx, copy) = with_copy("draw-restore");
    let now = Instant::now();
    app.open_restore(&ctx);
    frame(&mut app, &ctx, now, vec![]);
    check_backup_at(&mut app, &ctx, &copy, (MASTER, "482915"), now);
    frame(&mut app, &ctx, now, vec![]);
    app.close_gate(&ctx);
    fs::remove_file(&app.files.as_ref().unwrap().state).unwrap();
    app.unlock_form.use_master = true;
    master_at(&mut app, &ctx, MASTER, now);
    assert!(matches!(app.gate, Some(Gate::Unconfirmed { .. })));
    for _ in 0..6 {
        *app.unlock_form.pin = "000000".into();
        frame(&mut app, &ctx, now, vec![]);
        app.confirm_vault(&ctx, now);
    }
    frame(&mut app, &ctx, now, vec![]);
    assert_eq!(app.restore_attempts.count(), 5, "während der Wartezeit zählt nichts");
}
