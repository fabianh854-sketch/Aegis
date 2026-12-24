//! Master-Passwort: Regeln, Ändern, Fehlversuche und Löschen des Tresors.

use super::*;

#[test]
fn wrong_masters_wait_even_after_a_restart() {
    let (mut app, ctx) = ready("master-wait");
    app.lock(&ctx);
    let files = app.files.clone();
    let now = Instant::now();
    master_at(&mut app, &ctx, "falsch", now);
    assert_eq!(app.status.text, "Falsches Master-Passwort – noch 4 Versuche, dann 60 Sekunden Wartezeit");
    assert!(app.unlock_form.password.is_empty(), "ein zweites Enter darf keinen Versuch verbrauchen");
    for _ in 0..4 {
        master_at(&mut app, &ctx, "falsch", now);
    }
    assert_eq!(app.status.text, "5 falsche Master-Passwörter");

    let mut app = app_at(files);
    let now = Instant::now();
    master_at(&mut app, &ctx, MASTER, now);
    assert!(app.session.is_none(), "die Wartezeit gilt auch nach dem Neustart");
    master_at(&mut app, &ctx, MASTER, now + Duration::from_secs(61));
    assert!(app.session.is_some());
    assert_eq!(app.status.text, "Vor dem Entsperren: 5 falsche Master-Passwörter");
    assert_eq!(app.master_attempts.count(), 0);
}

/// Das Ergebnis kann kommen, während das Fenster minimiert ist und nichts gezeichnet wird. Ein Fokus auf ein
/// Feld, das es in diesem Durchlauf nicht gibt, bringt die App mit einem Vorleseprogramm zum Absturz.
#[test]
fn wrong_master_focuses_the_field_only_when_it_is_drawn() {
    let (mut app, ctx) = ready_to_draw("master-focus");
    app.lock(&ctx);
    app.pin_lock = None;
    let focused = || ctx.memory(|m| m.focused());
    master_at(&mut app, &ctx, "falsch", Instant::now());
    assert_eq!(focused(), None);
    frame(&mut app, &ctx, Instant::now(), vec![]);
    assert_eq!(focused(), Some(egui::Id::unique("unlock_password")));
}

#[test]
fn missing_vault_file_is_no_failed_attempt() {
    let (mut app, ctx) = ready("master-io");
    app.lock(&ctx);
    fs::remove_file(&app.files.as_ref().unwrap().vault).unwrap();
    *app.unlock_form.password = MASTER.into();
    app.unlock(false, ctx.clone(), Instant::now());
    settle(&mut app, &ctx);
    assert!(app.status.error);
    assert_eq!(app.master_attempts.count(), 0);
}

#[test]
fn vault_is_kept_by_default() {
    let (mut app, ctx) = ready("keep");
    assert!(!app.persisted.delete_vault_after_failures);
    app.lock(&ctx);
    let mut now = Instant::now();
    for _ in 0..12 {
        now += app.master_attempts.waiting(now).unwrap_or_default();
        master_at(&mut app, &ctx, "falsch", now);
    }
    assert!(app.files.as_ref().unwrap().vault.exists());
}

#[test]
fn fifth_wrong_master_deletes_the_vault_when_switched_on() {
    let (mut app, ctx) = ready("delete");
    let path = app.files.clone().unwrap().vault;
    let backup = path.with_extension("aegis.bak");
    assert!(backup.exists());
    app.persisted.delete_vault_after_failures = true;
    app.lock(&ctx);
    for left in ["4 Versuche", "3 Versuche", "2 Versuche", "1 Versuch"] {
        master(&mut app, &ctx, "falsch");
        assert_eq!(app.status.text, format!("Falsches Master-Passwort – noch {left}, dann wird der Tresor gelöscht"));
        assert!(path.exists());
    }
    master(&mut app, &ctx, "falsch");
    assert!(!path.exists() && !backup.exists());
    assert_eq!(app.status.text, "Der Tresor wurde nach 5 falschen Master-Passwörtern gelöscht");
    assert!(app.pin_lock.is_none());
    // Danach wie beim ersten Start: neuer Tresor, keine alten Fehlversuche.
    master(&mut app, &ctx, MASTER);
    assert!(app.session.is_some() && app.needs_pin());
}

#[test]
fn right_master_before_the_fifth_attempt_saves_the_vault() {
    let (mut app, ctx) = ready("delete-saved");
    app.persisted.delete_vault_after_failures = true;
    for _ in 0..2 {
        app.lock(&ctx);
        for _ in 0..4 {
            master(&mut app, &ctx, "falsch");
        }
        master(&mut app, &ctx, MASTER);
        assert!(app.session.is_some(), "der Zähler beginnt nach dem Entsperren neu");
    }
}

/// Wer nach einem Neustart vor dem letzten Versuch steht, muss die Folge kennen.
#[test]
fn restart_still_warns_before_the_vault_is_deleted() {
    let (mut app, ctx) = ready("delete-warn");
    app.lock(&ctx);
    for _ in 0..4 {
        master(&mut app, &ctx, "falsch");
    }
    let mut app = app_at(app.files.clone());
    assert_eq!(app.earlier_failures().unwrap(), "4 falsche Master-Passwörter seit dem letzten Entsperren");
    app.persisted.delete_vault_after_failures = true;
    assert_eq!(
        app.earlier_failures().unwrap(),
        "4 falsche Master-Passwörter seit dem letzten Entsperren – noch 1 Versuch, dann wird der Tresor gelöscht"
    );
}

/// In einem zweiten Fenster ausgeschaltet: Dann darf auch dieses nicht mehr löschen.
#[test]
fn deletion_follows_the_setting_on_disk() {
    let (mut app, ctx) = ready("delete-setting");
    let path = app.files.clone().unwrap().vault;
    let file = path.with_file_name("settings.json");
    app.settings_path = Some(file.clone());
    app.persisted.delete_vault_after_failures = true;
    settings::save(&file, &settings::Persisted::default()).unwrap();
    app.lock(&ctx);
    for _ in 0..5 {
        master(&mut app, &ctx, "falsch");
    }
    assert!(path.exists());
}

#[test]
fn guessable_master_password_creates_no_vault() {
    let (mut app, ctx) = app("schwach-anlegen");
    master(&mut app, &ctx, "123456789012");
    assert!(app.session.is_none());
    assert!(!app.files.as_ref().unwrap().vault.exists());
    assert_eq!(app.status.text, unlock::GUESSABLE_MASTER);
}

#[test]
fn guessable_new_master_password_changes_nothing() {
    let (mut app, ctx) = ready("schwach-aendern");
    *app.master_form.current = MASTER.into();
    *app.master_form.new = "Passwort1234".into();
    *app.master_form.confirm = "Passwort1234".into();
    app.change_master(&ctx, Instant::now());
    assert_eq!(app.status.text, unlock::GUESSABLE_MASTER);
    app.lock(&ctx);
    app.pin_lock = None;
    master(&mut app, &ctx, MASTER);
    assert!(app.session.is_some(), "das bisherige Passwort gilt weiter");
}

/// Tresore aus der Zeit vor der Sperrliste müssen aufgehen, auch mit einem schwachen Passwort.
#[test]
fn existing_vault_with_a_guessable_master_password_still_opens() {
    let (mut app, ctx) = app("schwach-alt");
    let files = app.files.clone().unwrap();
    drop(Session::create(&files, b"123456789012", &app.kdf).unwrap());
    master(&mut app, &ctx, "123456789012");
    assert!(app.session.is_some(), "{}", app.status.text);
}

#[test]
fn changing_the_master_waits_after_five_wrong_passwords() {
    let (mut app, ctx) = ready("change-master-wrong");
    app.persisted.delete_vault_after_failures = true;
    let now = Instant::now();
    change_master(&mut app, &ctx, "", NEW_MASTER, now);
    change_master(&mut app, &ctx, "falsch", "zu kurz", now);
    assert_eq!((app.status.text.as_str(), app.restore_attempts.count()), ("Mindestens 12 Zeichen", 0));

    for left in ["4 Versuche", "3 Versuche", "2 Versuche", "1 Versuch"] {
        change_master(&mut app, &ctx, "falsch", NEW_MASTER, now);
        assert_eq!(app.status.text, format!("Falsches Master-Passwort – noch {left}, dann 60 Sekunden Wartezeit"));
        assert!(app.master_form.current.is_empty(), "ein zweiter Klick darf keinen Versuch verbrauchen");
    }
    change_master(&mut app, &ctx, "falsch", NEW_MASTER, now);
    change_master(&mut app, &ctx, MASTER, NEW_MASTER, now);
    assert_eq!(app.status.text, "Nächster Versuch in 1:00", "auch das richtige Passwort muss warten");
    assert_eq!(app.restore_attempts.count(), 5, "während der Wartezeit zählt nichts");
    assert!(app.session.as_ref().unwrap().check_master(MASTER.as_bytes()).is_ok());
    assert_eq!(app.master_attempts.count(), 0);
    assert!(vault_path(&app).exists(), "hier wird nie der Tresor gelöscht");

    change_master(&mut app, &ctx, MASTER, NEW_MASTER, now + Duration::from_secs(61));
    assert_eq!(app.status.text, "Master-Passwort geändert");
    assert!(app.session.as_ref().unwrap().check_master(NEW_MASTER.as_bytes()).is_ok());
    assert_eq!(app.restore_attempts.count(), 0);
}

/// Sonst gäbe es an jeder Stelle eigene Versuche, oder Sperren und Neustart sparten das Warten.
#[test]
fn wrong_masters_in_an_open_vault_count_together_and_stay() {
    let (mut app, ctx) = ready("change-master-shared");
    let now = Instant::now();
    for _ in 0..3 {
        change_master(&mut app, &ctx, "falsch", NEW_MASTER, now);
    }
    app.lock(&ctx);
    pin(&mut app, &ctx, "482915");
    for _ in 0..2 {
        forgotten_pin(&mut app, &ctx, "falsch", "739164", now);
    }
    change_master(&mut app, &ctx, MASTER, NEW_MASTER, now);
    assert_eq!(app.status.text, "Nächster Versuch in 1:00");

    let mut app = app_at(app.files.clone());
    master(&mut app, &ctx, MASTER);
    assert!(app.session.is_some(), "Entsperren bleibt möglich");
    change_master(&mut app, &ctx, MASTER, NEW_MASTER, Instant::now());
    assert!(app.status.text.starts_with("Nächster Versuch in "), "{}", app.status.text);
}

/// Liegt es nicht am Passwort, kostet es keinen Versuch.
#[test]
fn failed_save_while_changing_the_master_is_no_attempt() {
    let (mut app, ctx) = ready("change-master-io");
    let vault = vault_path(&app);
    fs::remove_file(&vault).unwrap();
    fs::create_dir(&vault).unwrap(); // Ordner statt Datei: Schreiben scheitert
    change_master(&mut app, &ctx, MASTER, NEW_MASTER, Instant::now());
    assert!(app.status.text.starts_with("Speichern fehlgeschlagen"), "{}", app.status.text);
    assert_eq!(app.restore_attempts.count(), 0);
}

#[test]
fn settings_show_the_wait_instead_of_the_save_button() {
    let (mut app, ctx) = ready_to_draw("change-master-notice");
    app.nav = Nav::Settings;
    let waits = |texts: &[String]| texts.iter().any(|t| t.starts_with("Nächster Versuch in "));
    app.master_form.open = true;
    let texts = texts_at(&mut app, &ctx, 1200.0);
    assert!(has(&texts, "Speichern") && !waits(&texts), "{texts:?}");
    for _ in 0..5 {
        change_master(&mut app, &ctx, "falsch", NEW_MASTER, Instant::now());
    }
    let texts = texts_at(&mut app, &ctx, 1200.0);
    assert!(!has(&texts, "Speichern") && waits(&texts), "{texts:?}");

    // „PIN vergessen?“ zählt mit, die aktuelle PIN ist davon nicht betroffen.
    (app.master_form.open, app.pin_form.open) = (false, true);
    let texts = texts_at(&mut app, &ctx, 1200.0);
    assert!(has(&texts, "Speichern") && !waits(&texts), "{texts:?}");
    app.pin_form.forgotten = true;
    let texts = texts_at(&mut app, &ctx, 1200.0);
    assert!(!has(&texts, "Speichern") && waits(&texts), "{texts:?}");
}
