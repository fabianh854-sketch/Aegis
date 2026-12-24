//! Ablauftests: treiben die App wie die Bildschirme, mit echtem Tresor im Temp-Ordner.

use std::fs;

use aegis_core::AegisError;
use eframe::egui::Pos2;

use super::{
    entries::COPIED_FOR,
    extra_key::{Panel, Plan, OLD_UNINSTALLER},
    pin::PinProof,
    update_check::UpdatePoll,
    *,
};

/// Standard, solange nichts anderes gewählt ist.
const AUTO_LOCK_AFTER: Duration = Duration::from_secs(5 * 60);
const MASTER: &str = "Test-Master-2026!";
const NEW_MASTER: &str = "Neues-Master-2026!";

fn app(name: &str) -> (AegisApp, egui::Context) {
    let dir = std::env::temp_dir().join(format!("aegis-app-flow-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let local = dir.join("Stand");
    let files = VaultFiles {
        vault: dir.join("vault.aegis"),
        state: local.join("vault-state.dat"),
        key: local.join("vault-key.dat"),
    };
    (app_at(Ok(files)), egui::Context::default())
}

/// Frisch gestartete App für diesen Tresor, mit schnellem Argon2.
fn app_at(files: Result<VaultFiles, String>) -> AegisApp {
    let kdf = KdfParams { m_cost: 8, t_cost: 1, p_cost: 1 };
    let mut app = AegisApp { files, kdf, ..AegisApp::default() };
    app.load_master_attempts();
    app.check_extra_key();
    app
}

/// Wartet wie die Oberfläche, bis kein Hintergrund-Job mehr läuft.
fn settle(app: &mut AegisApp, ctx: &egui::Context) {
    settle_at(app, ctx, Instant::now());
}

fn settle_at(app: &mut AegisApp, ctx: &egui::Context, now: Instant) {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        app.poll_unlock_tasks(ctx, now);
        app.poll_extra_key(ctx, now);
        if app.pending.is_none() && app.pin_wrap.is_none() && app.extra_key.task.is_none() {
            return;
        }
        assert!(Instant::now() < deadline, "Hintergrund-Job wurde nicht fertig");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn master(app: &mut AegisApp, ctx: &egui::Context, password: &str) {
    master_at(app, ctx, password, Instant::now());
}

fn master_at(app: &mut AegisApp, ctx: &egui::Context, password: &str, now: Instant) {
    let first = app.files.as_ref().is_ok_and(|f| !f.vault.exists());
    *app.password = password.into();
    *app.confirm = password.into();
    app.unlock(first, ctx.clone(), now);
    settle_at(app, ctx, now);
}

fn pin(app: &mut AegisApp, ctx: &egui::Context, value: &str) {
    pin_at(app, ctx, value, Instant::now());
}

fn pin_at(app: &mut AegisApp, ctx: &egui::Context, value: &str, now: Instant) {
    *app.pin = value.into();
    app.unlock_with_pin(ctx.clone(), now);
    settle_at(app, ctx, now);
}

/// `current: None` = Ersteinrichtung, `Some` = Ändern in den Einstellungen.
fn set_pin(app: &mut AegisApp, ctx: &egui::Context, current: Option<&str>, new: &str) {
    *app.current_pin = current.unwrap_or_default().into();
    *app.new_pin = new.into();
    *app.new_pin_confirm = new.into();
    let proof = if current.is_some() { PinProof::CurrentPin } else { PinProof::FirstSetup };
    app.save_pin(ctx, proof, Instant::now());
    settle(app, ctx);
}

/// Neuer Tresor mit PIN 482915, offen.
fn ready(name: &str) -> (AegisApp, egui::Context) {
    let (mut app, ctx) = app(name);
    master(&mut app, &ctx, MASTER);
    set_pin(&mut app, &ctx, None, "482915");
    assert!(app.pin_lock.is_some());
    (app, ctx)
}

#[test]
fn first_start_then_pin_setup_then_pin_unlock() {
    let (mut app, ctx) = app("first");
    master(&mut app, &ctx, MASTER);
    assert!(app.session.is_some());
    assert!(app.needs_pin(), "nach dem Anlegen muss zuerst eine PIN festgelegt werden");
    assert!(app.pin_lock.is_none());

    // Zu einfache und ungleiche PINs werden abgelehnt, der Tresor bleibt ohne PIN.
    set_pin(&mut app, &ctx, None, "123456");
    assert_eq!(app.status, "Diese PIN ist zu leicht zu erraten (Zahlenfolge)");
    *app.new_pin = "482915".into();
    *app.new_pin_confirm = "482916".into();
    app.save_pin(&ctx, PinProof::FirstSetup, Instant::now());
    assert_eq!(app.status, "Die PINs stimmen nicht überein");
    assert!(app.needs_pin());

    set_pin(&mut app, &ctx, None, "482915");
    assert!(!app.needs_pin());
    assert_eq!(app.status, "PIN festgelegt");
    assert!(app.new_pin.is_empty() && app.new_pin_confirm.is_empty(), "PIN-Felder geleert");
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
    assert!(app.pin.is_empty(), "PIN-Feld geleert");
}

#[test]
fn wrong_pins_count_down_wait_and_finally_need_the_master() {
    let (mut app, ctx) = ready("wrong");
    app.lock(&ctx);
    let mut now = Instant::now();
    for left in ["4 Versuche", "3 Versuche", "2 Versuche", "1 Versuch"] {
        pin_at(&mut app, &ctx, "000000", now);
        assert_eq!(app.status, format!("Falsche PIN – noch {left}, dann 60 Sekunden Wartezeit"));
        assert!(app.pin.is_empty(), "falsche PIN wird aus dem Feld gelöscht");
    }
    pin_at(&mut app, &ctx, "000000", now);
    assert_eq!(app.status, "5 falsche PINs");
    // Während der Wartezeit hilft auch die richtige PIN nicht und nichts wird gezählt.
    pin_at(&mut app, &ctx, "482915", now + Duration::from_secs(59));
    assert!(app.session.is_none() && app.pin_guard.failures() == 5);

    for _ in 5..40 {
        now += app.pin_guard.waiting(now).unwrap_or_default();
        app.master_entered = Some(MasterEntered::new(now, SystemTime::now())); // 8 Stunden hier ausklammern
        pin_at(&mut app, &ctx, "000000", now);
    }
    assert!(app.pin_lock.is_none(), "nach der letzten Stufe keine PIN mehr");
    assert_eq!(app.status, "Zu viele falsche PINs – bitte mit dem Master-Passwort entsperren");
    pin_at(&mut app, &ctx, "482915", now);
    assert!(app.session.is_none());

    master_at(&mut app, &ctx, MASTER, now);
    assert!(app.session.is_some());
    assert!(app.pin_lock.is_some(), "nach dem Master-Passwort gilt die PIN wieder");
    assert_eq!(app.status, "Vor dem Entsperren: 40 falsche PINs");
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
    assert_eq!(app.status, "Nach 8 Stunden ist wieder das Master-Passwort nötig");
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

#[test]
fn wrong_masters_wait_even_after_a_restart() {
    let (mut app, ctx) = ready("master-wait");
    app.lock(&ctx);
    let files = app.files.clone();
    let now = Instant::now();
    master_at(&mut app, &ctx, "falsch", now);
    assert_eq!(app.status, "Falsches Master-Passwort – noch 4 Versuche, dann 60 Sekunden Wartezeit");
    assert!(app.password.is_empty(), "ein zweites Enter darf keinen Versuch verbrauchen");
    for _ in 0..4 {
        master_at(&mut app, &ctx, "falsch", now);
    }
    assert_eq!(app.status, "5 falsche Master-Passwörter");

    let mut app = app_at(files);
    let now = Instant::now();
    master_at(&mut app, &ctx, MASTER, now);
    assert!(app.session.is_none(), "die Wartezeit gilt auch nach dem Neustart");
    master_at(&mut app, &ctx, MASTER, now + Duration::from_secs(61));
    assert!(app.session.is_some());
    assert_eq!(app.status, "Vor dem Entsperren: 5 falsche Master-Passwörter");
    assert_eq!(app.master_attempts.count(), 0);
}

#[test]
fn missing_vault_file_is_no_failed_attempt() {
    let (mut app, ctx) = ready("master-io");
    app.lock(&ctx);
    fs::remove_file(&app.files.as_ref().unwrap().vault).unwrap();
    *app.password = MASTER.into();
    app.unlock(false, ctx.clone(), Instant::now());
    settle(&mut app, &ctx);
    assert!(app.status_error);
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
        assert_eq!(app.status, format!("Falsches Master-Passwort – noch {left}, dann wird der Tresor gelöscht"));
        assert!(path.exists());
    }
    master(&mut app, &ctx, "falsch");
    assert!(!path.exists() && !backup.exists());
    assert_eq!(app.status, "Der Tresor wurde nach 5 falschen Master-Passwörtern gelöscht");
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
fn lock_overwrites_the_search_text() {
    let (mut app, ctx) = ready("search");
    app.search = "Bank".into();
    app.lock(&ctx);
    assert!(app.search.is_empty());
    // `zeroize` nullt den Puffer; `clear` ließe den Text im Speicher stehen.
    let start = app.search.as_ptr();
    // SAFETY: Der Puffer gehört `app.search` und war mit 4 Bytes gefüllt, also initialisiert.
    assert_eq!(unsafe { std::slice::from_raw_parts(start, 4) }, [0; 4]);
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
    assert_eq!(app.status, "Vor dem Entsperren: 1 falsche PIN");
    assert_eq!(app.pin_guard.failures(), 0);
}

#[test]
fn forgot_pin_unlocks_with_master() {
    let (mut app, ctx) = ready("forgot");
    app.lock(&ctx);
    app.use_master = true; // „PIN vergessen?“
    master(&mut app, &ctx, "falsches-passwort");
    assert!(app.session.is_none());
    assert!(app.status_error);
    master(&mut app, &ctx, MASTER);
    assert!(app.session.is_some());
    assert!(!app.use_master);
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
        assert_eq!(app.status, "Eine PIN hat 6 bis 12 Ziffern", "{wrong:?}");
    }
    set_pin(&mut app, &ctx, Some("111222"), "123456");
    assert_eq!(app.status, "Diese PIN ist zu leicht zu erraten (Zahlenfolge)");
    assert_eq!(app.pin_guard.failures(), 0, "Tippfehler kosten keinen Versuch");
    for (wrong, left) in [("111222", 4), ("4829150", 3)] {
        set_pin(&mut app, &ctx, Some(wrong), "739164");
        assert_eq!(app.status, format!("Aktuelle PIN ist falsch – noch {left} Versuche, dann 60 Sekunden Wartezeit"));
    }
    assert!(app.current_pin.is_empty());

    set_pin(&mut app, &ctx, Some("482915"), "739164");
    assert_eq!(app.status, "PIN geändert");
    assert_eq!(app.pin_guard.failures(), 0, "nach der richtigen PIN von vorn zählen");
    assert_eq!(app.session.as_ref().unwrap().vault().pin.as_deref(), Some("739164"));

    app.lock(&ctx);
    pin(&mut app, &ctx, "482915");
    assert!(app.session.is_none(), "alte PIN gilt nicht mehr");
    pin(&mut app, &ctx, "739164");
    assert!(app.session.is_some(), "neue PIN entsperrt");
}

fn change_pin_at(app: &mut AegisApp, ctx: &egui::Context, current: &str, now: Instant) {
    *app.current_pin = current.into();
    *app.new_pin = "739164".into();
    *app.new_pin_confirm = "739164".into();
    app.save_pin(ctx, PinProof::CurrentPin, now);
    settle_at(app, ctx, now);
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
    assert_eq!(app.status, "Falsche PIN – noch 1 Versuch, dann 60 Sekunden Wartezeit");
    master_at(&mut app, &ctx, MASTER, now);
    assert_eq!(app.pin_guard.failures(), 0);

    for _ in 0..5 {
        change_pin_at(&mut app, &ctx, "000000", now);
    }
    assert_eq!(app.status, "5 falsche PINs");
    change_pin_at(&mut app, &ctx, "482915", now);
    assert_eq!(app.status, "Nächster Versuch in 1:00", "auch die richtige PIN muss warten");
    app.lock(&ctx);
    pin_at(&mut app, &ctx, "482915", now + Duration::from_secs(59));
    assert!(app.session.is_none(), "die Wartezeit gilt auch im Sperrbildschirm");
    pin_at(&mut app, &ctx, "482915", now + Duration::from_secs(61));
    assert!(app.session.is_some());
    change_pin_at(&mut app, &ctx, "482915", now + Duration::from_secs(61));
    assert_eq!(app.status, "PIN geändert");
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
    assert_eq!(app.status, blocked);
    assert!(app.pin_lock.is_none(), "auch im Sperrbildschirm keine PIN mehr");
    assert!(vault_path(&app).exists(), "falsche PINs löschen nie den Tresor");
    now += Duration::from_secs(48 * 3600);
    change_pin_at(&mut app, &ctx, "482915", now);
    assert_eq!(app.status, blocked, "die richtige PIN hilft nicht mehr");
    assert_eq!(app.pin_guard.failures(), 40);

    forgotten_pin(&mut app, &ctx, MASTER, "739164", now);
    assert_eq!(app.status, "PIN geändert");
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
    assert_eq!(app.status, "PIN geändert");
    app.lock(&ctx);
    frame(&mut app, &ctx, Instant::now(), vec![]);
    type_text(&mut app, &ctx, "739164208517");
    assert!(app.pending.is_none(), "beim Tippen startet nichts");
    press(&mut app, &ctx, egui::Key::Enter);
    settle(&mut app, &ctx);
    assert!(app.session.is_some(), "{}", app.status);
}

/// Fügt `text` in das Feld mit dieser Id ein, wie mit Strg+V.
fn paste(app: &mut AegisApp, ctx: &egui::Context, id: &str, text: &str) {
    ctx.memory_mut(|m| m.request_focus(egui::Id::new(id)));
    frame(app, ctx, Instant::now(), vec![]);
    frame(app, ctx, Instant::now(), vec![egui::Event::Paste(text.into())]);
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
    assert_eq!(app.status, "Die PIN muss aus 6 bis 12 Ziffern bestehen");
    assert!(app.needs_pin());

    app.new_pin.clear();
    app.new_pin_confirm.clear();
    for id in ["new_pin", "new_pin_confirm"] {
        paste(&mut app, &ctx, id, " 4829 1573 9164 ");
    }
    app.save_pin(&ctx, PinProof::FirstSetup, Instant::now());
    settle(&mut app, &ctx);
    assert_eq!(app.session.as_ref().unwrap().vault().pin.as_deref(), Some("482915739164"));
    assert_eq!(text_edit_states(&ctx), 0, "kein Rest im Undo-Verlauf");

    app.nav = Nav::Settings;
    app.show_pin_form = true;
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
    paste(&mut app, &ctx, "unlock_pin", "7391 6420 8517");
    press(&mut app, &ctx, egui::Key::Enter);
    settle(&mut app, &ctx);
    assert!(app.session.is_some(), "{}", app.status);
}

/// Eine PIN mit falscher Länge kann nicht stimmen und kostet deshalb nirgends einen Versuch.
#[test]
fn too_long_pin_is_refused_without_an_attempt() {
    let long = "4829 1573 9164 5";
    let (mut app, ctx, copy) = with_copy("long-paste");
    theme::install_fonts(&ctx);
    paste(&mut app, &ctx, "unlock_pin", long);
    press(&mut app, &ctx, egui::Key::Enter);
    assert_eq!(app.status, "Eine PIN hat 6 bis 12 Ziffern");
    assert!(app.pending.is_none());
    assert_eq!(app.pin_guard.failures(), 0);

    check_backup_at(&mut app, &ctx, &copy, (MASTER, "4829157391645"), Instant::now());
    assert_eq!(app.status, "Eine PIN hat 6 bis 12 Ziffern");
    assert_eq!((app.master_attempts.count(), app.restore_attempts.count()), (0, 0));
    app.close_gate(&ctx);

    fs::remove_file(&app.files.as_ref().unwrap().state).unwrap();
    app.pin_lock = None;
    master(&mut app, &ctx, MASTER);
    assert!(matches!(app.gate, Some(Gate::Unconfirmed { .. })));
    paste(&mut app, &ctx, "unlock_pin", long);
    app.confirm_vault(&ctx, Instant::now());
    assert_eq!(app.status, "Eine PIN hat 6 bis 12 Ziffern");
    assert_eq!(app.restore_attempts.count(), 0);
    app.pin.clear();
    paste(&mut app, &ctx, "unlock_pin", "4829 15");
    app.confirm_vault(&ctx, Instant::now());
    assert!(app.session.is_some(), "{}", app.status);
}

#[test]
fn too_short_pin_costs_no_attempt_and_keeps_the_field_ready() {
    let (mut app, ctx) = ready_to_draw("short-pin");
    app.lock(&ctx);
    frame(&mut app, &ctx, Instant::now(), vec![]);
    type_text(&mut app, &ctx, "48291");
    press(&mut app, &ctx, egui::Key::Enter);
    assert_eq!(app.status, "Eine PIN hat 6 bis 12 Ziffern");
    assert!(app.pending.is_none());
    assert_eq!(app.pin_guard.failures(), 0);
    frame(&mut app, &ctx, Instant::now(), vec![]);
    type_text(&mut app, &ctx, "5");
    press(&mut app, &ctx, egui::Key::Enter);
    settle(&mut app, &ctx);
    assert!(app.session.is_some(), "{}", app.status);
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
fn guessable_master_password_creates_no_vault() {
    let (mut app, ctx) = app("schwach-anlegen");
    master(&mut app, &ctx, "123456789012");
    assert!(app.session.is_none());
    assert!(!app.files.as_ref().unwrap().vault.exists());
    assert_eq!(app.status, unlock::GUESSABLE_MASTER);
}

#[test]
fn guessable_new_master_password_changes_nothing() {
    let (mut app, ctx) = ready("schwach-aendern");
    *app.current_master = MASTER.into();
    *app.new_master = "Passwort1234".into();
    *app.new_master_confirm = "Passwort1234".into();
    app.change_master(&ctx, Instant::now());
    assert_eq!(app.status, unlock::GUESSABLE_MASTER);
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
    assert!(app.session.is_some(), "{}", app.status);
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
fn lock_clears_all_secret_fields() {
    let (mut app, ctx) = ready("clear");
    *app.current_pin = "4829".into();
    *app.new_pin = "73".into();
    *app.current_master = "abc".into();
    app.show_pin_form = true;
    app.lock(&ctx);
    assert!(app.current_pin.is_empty() && app.new_pin.is_empty() && app.current_master.is_empty());
    assert!(!app.show_pin_form);
}

/// Ein Durchlauf der ganzen Oberfläche mit diesen Eingaben, wie ihn eframe auslöst.
fn frame(app: &mut AegisApp, ctx: &egui::Context, now: Instant, events: Vec<egui::Event>) -> egui::PlatformOutput {
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(880.0, 560.0))),
        events,
        ..Default::default()
    };
    ctx.enable_accesskit();
    let output = ctx.run(input, |ctx| app.frame(ctx, now)).platform_output;
    // Zeigt der Fokus auf ein Feld, das es in diesem Bild nicht gibt, stürzt die App ab, sobald ein
    // Vorleseprogramm mitliest.
    let update = output.accesskit_update.as_ref().unwrap();
    assert!(update.nodes.iter().any(|(id, _)| *id == update.focus), "Fokus auf einem Feld, das nicht da ist");
    output
}

/// Offener Tresor mit Schriften, bereit zum Zeichnen. Ohne Bewegungen: Jeder Durchlauf zeigt gleich
/// das Ergebnis.
fn ready_to_draw(name: &str) -> (AegisApp, egui::Context) {
    let (app, ctx) = ready_to_animate(name);
    ctx.style_mut(|s| s.animation_time = 0.0);
    (app, ctx)
}

/// Wie [`ready_to_draw`], mit Bewegungen wie in der echten App.
fn ready_to_animate(name: &str) -> (AegisApp, egui::Context) {
    let (app, ctx) = ready(name);
    theme::install_fonts(&ctx);
    theme::apply(&ctx);
    (app, ctx)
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
    assert_eq!(app.status, "Automatisch gesperrt");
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

/// Klickt in den Einstellungen auf eine Zeit bis zum automatischen Sperren, ohne sie zu übernehmen.
fn pick_lock_time(app: &mut AegisApp, ctx: &egui::Context, minutes: &str) {
    app.nav = Nav::Settings;
    let choice = place(&drawn(app, ctx), minutes).center();
    click(app, ctx, choice);
}

fn choose_lock_time(app: &mut AegisApp, ctx: &egui::Context, minutes: &str) {
    pick_lock_time(app, ctx, minutes);
    let apply = place(&drawn(app, ctx), "Übernehmen").center();
    click(app, ctx, apply);
}

#[test]
fn lock_time_counts_only_after_apply() {
    let (mut app, ctx) = ready_to_draw("autolock-apply");
    app.settings_path = Some(vault_path(&app).with_file_name("settings.json"));
    let offered = |app: &mut AegisApp| drawn_texts(app, &ctx).iter().any(|t| t == "Übernehmen");
    app.nav = Nav::Settings;
    assert!(!offered(&mut app), "ohne Änderung gibt es nichts zu übernehmen");

    // Auch mit offener Seitenleiste ist neben dem Hinweis Platz für den Knopf.
    app.sidebar_open = true;
    pick_lock_time(&mut app, &ctx, "10");
    let shapes = drawn(&mut app, &ctx);
    let hint = place(&shapes, "Nach 5 Minuten Inaktivität");
    assert!(hint.right() + 20.0 < place(&shapes, "Übernehmen").left(), "der Hinweis nennt weiter die geltende Zeit");
    assert_eq!(app.persisted.lock_after.minutes(), 5);
    assert!(!app.settings_path.as_ref().unwrap().exists(), "noch nichts gespeichert");

    // Zurück auf die geltende Zeit, andere Seite, Sperren und Ausschalten verwerfen die Wahl.
    pick_lock_time(&mut app, &ctx, "5");
    assert!(!offered(&mut app));
    let discards: [fn(&mut AegisApp, &egui::Context); 3] = [
        |app, ctx| {
            app.nav = Nav::Generator;
            drawn(app, ctx);
        },
        |app, ctx| {
            app.lock(ctx);
            pin(app, ctx, "482915");
        },
        |app, ctx| {
            app.settings.auto_lock = false;
            drawn(app, ctx);
            app.settings.auto_lock = true;
        },
    ];
    for (k, discard) in discards.into_iter().enumerate() {
        pick_lock_time(&mut app, &ctx, "10");
        assert!(offered(&mut app), "{k}");
        discard(&mut app, &ctx);
        app.nav = Nav::Settings;
        assert!(!offered(&mut app), "{k}: verworfene Wahl steht noch da");
    }

    choose_lock_time(&mut app, &ctx, "10");
    assert_eq!(app.persisted.lock_after.minutes(), 10);
    assert_eq!(app.status, "Sperrt jetzt nach 10 Minuten");
    assert!(!offered(&mut app));
}

#[test]
fn lock_time_that_cannot_be_saved_is_reported() {
    let (mut app, ctx) = ready_to_draw("autolock-unsaved");
    choose_lock_time(&mut app, &ctx, "1");
    assert_eq!(app.status_short, "Einstellung nicht gespeichert");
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

/// Ein minimiertes Fenster bekommt keine Eingaben: Aegis muss sich rechtzeitig selbst wecken.
#[test]
fn next_frame_is_never_later_than_the_lock() {
    let (mut app, ctx) = ready_to_draw("autolock-wake");
    choose_lock_time(&mut app, &ctx, "1");
    app.status.clear();
    let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(880.0, 560.0)));
    let now = app.last_activity + Duration::from_secs(57);
    let out = ctx.run(egui::RawInput { screen_rect, ..Default::default() }, |ctx| app.frame(ctx, now));
    let delay = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
    assert!(app.session.is_some());
    assert!(delay <= Duration::from_secs(3), "nächstes Bild erst nach {delay:?}");
}

#[test]
fn lock_time_cannot_be_chosen_while_auto_lock_is_off() {
    let (mut app, ctx) = ready_to_draw("autolock-time-off");
    app.settings.auto_lock = false;
    pick_lock_time(&mut app, &ctx, "10");
    assert_eq!(app.persisted.lock_after.minutes(), 5);
    assert!(!drawn_texts(&mut app, &ctx).iter().any(|t| t == "Übernehmen"));
}

/// Beide Schalter sind nach jedem Start wieder an. Das steht dort, wo man sie ausschaltet.
#[test]
fn settings_say_that_switching_off_ends_with_the_next_start() {
    let (mut app, ctx) = ready_to_draw("switch-hints");
    assert!(app.settings.auto_lock && app.settings.clear_clipboard, "nach dem Start sind beide an");
    app.nav = Nav::Settings;
    let hint = "Ausschalten gilt nur bis zum nächsten Start";
    let hints = |app: &mut AegisApp| drawn_texts(app, &ctx).iter().filter(|t| *t == hint).count();
    assert_eq!(hints(&mut app), 1, "Zwischenablage; beim Sperren steht die Zeit");

    app.settings.auto_lock = false;
    assert_eq!(hints(&mut app), 2);
    assert!(!has(&drawn_texts(&mut app, &ctx), "Nach 5 Minuten Inaktivität"), "ausgeschaltet gilt keine Zeit");

    // Auch mit offener Seitenleiste ist neben der Zeitauswahl Platz.
    app.sidebar_open = true;
    let shapes = drawn(&mut app, &ctx);
    let (full, visible) = visible_text(&shapes, hint)[0];
    assert_eq!(full, visible);
    assert!(full.height() < 20.0, "der Hinweis bleibt einzeilig");
    assert!(full.right() + 40.0 < place(&shapes, "1").left(), "{full:?}");
}

fn text_edit_states(ctx: &egui::Context) -> usize {
    ctx.data(|d| d.count::<egui::widgets::text_edit::TextEditState>())
}

/// Tippt `text` in das fokussierte Feld, ein Zeichen je Durchlauf.
fn type_text(app: &mut AegisApp, ctx: &egui::Context, text: &str) {
    for c in text.chars() {
        frame(app, ctx, Instant::now(), vec![egui::Event::Text(c.to_string())]);
    }
}

/// Neuer Eintrag, dessen Passwort eingetippt wurde.
fn typed_password(name: &str) -> (AegisApp, egui::Context) {
    let (mut app, ctx) = ready_to_draw(name);
    app.open_editor(None);
    app.editor.as_mut().unwrap().entry.title = "Bank".into();
    frame(&mut app, &ctx, Instant::now(), vec![]);
    ctx.memory_mut(|m| m.request_focus(egui::Id::new("entry_password")));
    frame(&mut app, &ctx, Instant::now(), vec![]);
    type_text(&mut app, &ctx, "Bank-Geheim-1");
    assert_eq!(app.editor.as_ref().unwrap().entry.password, "Bank-Geheim-1");
    assert!(text_edit_states(&ctx) > 0, "egui merkt sich den Verlauf des Felds");
    (app, ctx)
}

#[test]
fn lock_forgets_typed_text_and_generated_password() {
    let (mut app, ctx) = typed_password("lock-undo");
    let generated = app.gen_password.to_string();
    app.lock(&ctx);
    assert_eq!(text_edit_states(&ctx), 0, "Undo-Verlauf mit Klartext bleibt nach dem Sperren");
    assert_ne!(*app.gen_password, generated);
    assert!(!app.gen_password.is_empty(), "der Generator zeigt danach ein neues Passwort");
}

/// Sonst holt Strg+Z im nächsten Eintrag das Passwort des vorigen zurück.
#[test]
fn closing_an_entry_forgets_its_typed_text() {
    let (mut app, ctx) = typed_password("close-undo");
    app.save_editor();
    assert!(app.editor.is_none());
    frame(&mut app, &ctx, Instant::now(), vec![]);
    let id = egui::Id::new("entry_password");
    let state = ctx.data_mut(|d| d.get_temp::<egui::widgets::text_edit::TextEditState>(id));
    assert!(state.is_none(), "Verlauf des Passwortfelds ist noch da");
}

/// Alle Zustände der Sperrbildschirme und die Warnung lassen sich zeichnen.
#[test]
fn new_screens_draw_without_panic() {
    let (mut app, ctx) = ready_to_draw("draw");
    let now = Instant::now();
    app.nav = Nav::Settings;
    app.confirm_delete_vault = true;
    frame(&mut app, &ctx, now, vec![]);
    app.lock(&ctx);
    for _ in 0..5 {
        pin_at(&mut app, &ctx, "000000", now);
    }
    frame(&mut app, &ctx, now, vec![]);
    app.use_master = true;
    for _ in 0..5 {
        master_at(&mut app, &ctx, "falsch", now);
    }
    frame(&mut app, &ctx, now, vec![]);
}

/// Zwischenablage im Speicher; `content` bleibt für den Test sichtbar.
#[derive(Clone, Default)]
struct MemoryClipboard {
    content: std::rc::Rc<std::cell::RefCell<Option<String>>>,
}

impl Backend for MemoryClipboard {
    fn set_secret(&mut self, text: &str) -> Result<(), ()> {
        *self.content.borrow_mut() = Some(text.to_string());
        Ok(())
    }
    fn read(&mut self) -> Option<String> {
        Some(self.content.borrow().clone().unwrap_or_default())
    }
    fn clear(&mut self) -> bool {
        *self.content.borrow_mut() = None;
        true
    }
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
    ctx.memory_mut(|m| m.request_focus(egui::Id::new("entry_password")));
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

#[test]
fn ctrl_c_and_ctrl_x_on_a_shown_password_use_the_protected_clipboard() {
    for (name, event) in [("ctrl-c", egui::Event::Copy), ("ctrl-x", egui::Event::Cut)] {
        let (mut app, ctx, clipboard) = revealed_password(name);
        let out = frame(&mut app, &ctx, Instant::now(), vec![event]);
        assert_eq!(out.copied_text, "", "{name}: nichts über die normale Zwischenablage");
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
    app.current_master = Zeroizing::new("Pruef-Tresor-2026!".into());
    app.code = Zeroizing::new("0123".into());
    app.extra_key.typed = Zeroizing::new("0123".into());
    app.open_editor(None);
    let locked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| app.lock(&ctx)));
    assert!(locked.is_err(), "das Leeren wurde versucht");
    assert!(app.session.is_none() && app.editor.is_none() && app.current_master.is_empty());
    assert!(app.code.is_empty() && app.extra_key.typed.is_empty(), "Notfallcode");
}

#[test]
fn generated_password_cannot_be_selected_and_copied() {
    let (mut app, ctx) = ready_to_draw("generator-copy");
    app.nav = Nav::Generator;
    let secret = app.gen_password.to_string();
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
        assert_ne!(out.copied_text, secret, "Passwort bei y = {y} kopiert");
    }
    assert_eq!(*app.gen_password, secret, "kein Klick hat ein neues Passwort erzeugt");
}

/// Rechteck jedes gezeichneten Textes, der `text` enthält, auf das Sichtbare beschnitten.
fn visible_text(shapes: &[egui::epaint::ClippedShape], text: &str) -> Vec<(Rect, Rect)> {
    let mut found = Vec::new();
    for clipped in shapes {
        if let egui::Shape::Text(shape) = &clipped.shape {
            if shape.galley.text().contains(text) {
                let full = shape.visual_bounding_rect();
                found.push((full, full.intersect(clipped.clip_rect)));
            }
        }
    }
    found
}

#[test]
fn generator_shows_every_option_without_cutting_it_off() {
    let (mut app, ctx) = ready_to_draw("generator-layout");
    app.nav = Nav::Generator;
    app.gen_opts.length = 32;
    app.regenerate();
    for sidebar_open in [false, true] {
        app.sidebar_open = sidebar_open;
        let window = Rect::from_min_size(Pos2::ZERO, egui::vec2(880.0, 560.0));
        let mut shapes = Vec::new();
        for _ in 0..2 {
            let input = egui::RawInput { screen_rect: Some(window), ..Default::default() };
            shapes = ctx.run(input, |ctx| app.frame(ctx, Instant::now())).shapes;
        }
        // Von oben nach unten: Passwort, Knöpfe, Länge, dann die übrigen Einstellungen.
        let password = app.gen_password.to_string();
        let order = [&password, "Kopieren", "Länge", "Großbuchstaben", "Symbole", "Mehrdeutige Zeichen ausschließen"];
        let mut above = 0.0;
        for text in order {
            let found = visible_text(&shapes, text);
            let [(full, visible)] = found[..] else { panic!("„{text}“ {} mal gezeichnet", found.len()) };
            assert_eq!(full, visible, "„{text}“ ist abgeschnitten (Seitenleiste offen: {sidebar_open})");
            assert!(window.shrink(16.0).contains_rect(full), "„{text}“ ragt aus dem Fenster: {full:?}");
            assert!(full.top() >= above, "„{text}“ steht nicht unter dem vorigen Element");
            above = full.bottom();
        }
    }
}

/// Klickt wie mit der Maus: hinfahren, drücken, loslassen.
fn click(app: &mut AegisApp, ctx: &egui::Context, pos: Pos2) {
    let (button, modifiers) = (egui::PointerButton::Primary, egui::Modifiers::NONE);
    frame(app, ctx, Instant::now(), vec![egui::Event::PointerMoved(pos)]);
    for pressed in [true, false] {
        frame(app, ctx, Instant::now(), vec![egui::Event::PointerButton { pos, button, pressed, modifiers }]);
    }
    frame(app, ctx, Instant::now(), vec![]);
}

fn press(app: &mut AegisApp, ctx: &egui::Context, key: egui::Key) {
    let modifiers = egui::Modifiers::NONE;
    let event = egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers };
    frame(app, ctx, Instant::now(), vec![event]);
    frame(app, ctx, Instant::now(), vec![]);
}

const NEW_ENTRY_BUTTON: Pos2 = egui::pos2(830.0, 86.0);
const SEARCH_BUTTON: Pos2 = egui::pos2(784.0, 86.0);
const BACK_BUTTON: Pos2 = egui::pos2(50.0, 86.0);
const EMPTY_SPOT: Pos2 = egui::pos2(400.0, 500.0);

#[test]
fn search_opens_on_click_and_closes_when_it_is_not_needed() {
    let (mut app, ctx) = ready_to_draw("search-toggle");
    save_entry(&mut app, "Bank");
    frame(&mut app, &ctx, Instant::now(), vec![]);
    assert!(!app.search_open, "am Anfang ist nur die Lupe da");

    // Aufgeklappt kann man sofort tippen.
    click(&mut app, &ctx, SEARCH_BUTTON);
    type_text(&mut app, &ctx, "ban");
    assert_eq!(app.search, "ban");
    // Mit Suchtext bleibt das Feld offen, sonst wäre der Filter unsichtbar.
    click(&mut app, &ctx, EMPTY_SPOT);
    assert!(app.search_open);
    // Das Kreuz am rechten Rand des Feldes leert die Suche.
    click(&mut app, &ctx, egui::pos2(786.0, 86.0));
    assert!(!app.search_open && app.search.is_empty());

    // Esc schließt, ein Klick daneben bei leerem Feld auch.
    click(&mut app, &ctx, SEARCH_BUTTON);
    type_text(&mut app, &ctx, "x");
    press(&mut app, &ctx, egui::Key::Escape);
    assert!(!app.search_open && app.search.is_empty());
    click(&mut app, &ctx, SEARCH_BUTTON);
    assert!(app.search_open);
    click(&mut app, &ctx, EMPTY_SPOT);
    assert!(!app.search_open);

    click(&mut app, &ctx, SEARCH_BUTTON);
    app.lock(&ctx);
    assert!(!app.search_open, "nach dem Sperren wieder zu");
}

/// Stern und „Details“ der ersten Zeile und „Favoriten“ in der eingeklappten Seitenleiste.
const FIRST_STAR: Pos2 = egui::pos2(776.0, 150.0);
const FIRST_DETAILS: Pos2 = egui::pos2(816.0, 150.0);
const FAVORITES_NAV: Pos2 = egui::pos2(28.0, 170.0);

fn favorites(app: &AegisApp) -> Vec<bool> {
    app.session.as_ref().expect("offen").vault().entries.iter().map(|e| e.favorite).collect()
}

#[test]
fn star_marks_favorites_and_survives_a_restart() {
    let (mut app, ctx) = ready_to_draw("favorites");
    save_entry(&mut app, "Bank");
    save_entry(&mut app, "GitHub");
    click(&mut app, &ctx, FAVORITES_NAV);
    let shown = drawn_texts(&mut app, &ctx);
    assert!(shown.iter().any(|t| t.starts_with("Noch keine Favoriten")), "{shown:?}");

    app.nav = Nav::Entries;
    click(&mut app, &ctx, FIRST_STAR);
    assert_eq!(favorites(&app), [true, false]);
    assert_eq!(app.status, "Zu Favoriten hinzugefügt");
    assert!(app.editor.is_none(), "der Stern öffnet den Eintrag nicht");

    let mut app = app_at(app.files.clone());
    master(&mut app, &ctx, MASTER);
    assert_eq!(favorites(&app), [true, false]);

    click(&mut app, &ctx, FAVORITES_NAV);
    let shown = drawn_texts(&mut app, &ctx);
    assert!(shown.iter().any(|t| t == "Bank") && !shown.iter().any(|t| t == "GitHub"), "{shown:?}");
    click(&mut app, &ctx, FIRST_STAR);
    assert_eq!(favorites(&app), [false, false]);
    assert_eq!(app.status, "Aus Favoriten entfernt");
}

/// In den Favoriten hat eine Zeile eine andere Nummer als im Tresor.
#[test]
fn favorites_open_and_unmark_the_right_entry() {
    let (mut app, ctx) = ready_to_draw("favorites-index");
    save_entry(&mut app, "Bank");
    app.nav = Nav::Favorites;
    save_entry(&mut app, "GitHub");
    assert_eq!(favorites(&app), [false, true], "unter „Favoriten“ angelegt ist gleich ein Favorit");

    click(&mut app, &ctx, FIRST_DETAILS);
    let editor = app.editor.as_mut().expect("Eintrag offen");
    assert_eq!(editor.entry.title, "GitHub");
    editor.entry.username = "fabelwesen".into();
    app.save_editor();
    assert_eq!(favorites(&app), [false, true], "Bearbeiten behält den Stern");

    click(&mut app, &ctx, FIRST_STAR);
    assert_eq!(favorites(&app), [false, false]);
}

/// Auch ein sehr langer Titel darf Stern und „Details“ nicht verdecken oder hinausschieben.
#[test]
fn long_titles_leave_room_for_the_star() {
    let (mut app, ctx) = ready_to_draw("favorites-long");
    save_entry(&mut app, &"Sehr langer Titel ".repeat(12));
    app.sidebar_open = true;
    click(&mut app, &ctx, FIRST_STAR);
    assert_eq!(favorites(&app), [true]);
    click(&mut app, &ctx, FIRST_DETAILS);
    assert!(app.editor.is_some());
}

#[test]
fn a_title_without_a_username_is_centered_in_its_row() {
    let (mut app, ctx) = ready_to_draw("title-centered");
    save_entry(&mut app, "Tresorfach");
    app.editor = None;
    drawn_texts(&mut app, &ctx);
    let title = text_center(&mut app, &ctx, "Tresorfach");
    // Der Buchstabe im Kästchen daneben steht genau in der Mitte des Felds.
    let row_center = 126.0 + 62.0 / 2.0;
    assert!((title.y - row_center).abs() < 2.0, "Titel bei {}, Mitte bei {row_center}", title.y);
}

#[test]
fn icon_buttons_have_a_name_for_screen_readers() {
    let (mut app, ctx) = ready_to_draw("icon-names");
    ctx.enable_accesskit();
    save_entry(&mut app, "Bank");
    let names = |app: &mut AegisApp| -> Vec<String> {
        let update = frame(app, &ctx, Instant::now(), vec![]).accesskit_update.unwrap();
        update.nodes.iter().filter_map(|(_, node)| node.name().map(str::to_owned)).collect()
    };
    let list = names(&mut app);
    for name in ["Suchen", "Neuer Eintrag", "Zu Favoriten hinzufügen", "Details"] {
        assert!(list.iter().any(|n| n == name), "{name} fehlt in {list:?}");
    }
    app.open_editor(Some(0));
    let editor = names(&mut app);
    for name in ["Zurück", "Anzeigen", "Benutzername kopieren", "Passwort kopieren"] {
        assert!(editor.iter().any(|n| n == name), "{name} fehlt in {editor:?}");
    }
    (app.editor, app.nav) = (None, Nav::Settings);
    let settings = names(&mut app);
    for name in ["Nach 1 Minute sperren", "Nach 10 Minuten sperren"] {
        assert!(settings.iter().any(|n| n == name), "{name} fehlt in {settings:?}");
    }
}

#[test]
fn text_buttons_light_up_under_the_mouse() {
    let (mut app, ctx) = ready_to_draw("text-hover");
    save_entry(&mut app, "Bank");
    app.open_editor(Some(0));
    // Anzahl der Flächen in dieser Farbe und Ort der Beschriftung.
    let areas = |app: &mut AegisApp, text: &str, color: egui::Color32, events: Vec<egui::Event>| {
        let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(880.0, 560.0)));
        let input = egui::RawInput { screen_rect, events, ..Default::default() };
        let shapes = ctx.run(input, |ctx| app.frame(ctx, Instant::now())).shapes;
        let fill = color.gamma_multiply(0.22);
        let count = shapes.iter().filter(|s| matches!(&s.shape, egui::Shape::Rect(r) if r.fill == fill)).count();
        (count, visible_text(&shapes, text)[0].0)
    };
    let (text, color) = ("Löschen", theme::DANGER);
    areas(&mut app, text, color, vec![]);
    let (count, label) = areas(&mut app, text, color, vec![]);
    assert_eq!(count, 0, "ohne Maus nur Text");
    // Auch der Rand der Fläche neben dem Text zählt schon.
    let edge = label.right_center() + egui::vec2(6.0, 0.0);
    areas(&mut app, text, color, vec![egui::Event::PointerMoved(edge)]);
    assert_eq!(areas(&mut app, text, color, vec![]).0, 1);

    click(&mut app, &ctx, edge);
    assert!(app.editor.is_some(), "der erste Klick auf „Löschen“ fragt nur nach");
    click(&mut app, &ctx, edge);
    assert!(app.editor.is_none() && titles(&app).is_empty(), "der zweite löscht");
}

#[test]
fn eye_shows_and_hides_the_password() {
    let (mut app, ctx) = ready_to_draw("eye");
    app.open_editor(None);
    app.editor.as_mut().unwrap().entry.password = "Sehr-Geheim-7".into();
    // Rechts im Passwortfeld.
    let eye = egui::pos2(773.0, 268.0);
    for shown in [true, false] {
        click(&mut app, &ctx, eye);
        assert_eq!(app.editor.as_ref().unwrap().reveal, shown);
    }
}

/// Die Knöpfe neben Benutzername und Passwort: so groß, wie die Felder hoch sind, und rechts bündig.
fn copy_buttons(app: &mut AegisApp, ctx: &egui::Context) -> [Rect; 2] {
    let mut buttons: Vec<Rect> = Vec::new();
    for s in drawn(app, ctx) {
        if let egui::Shape::Rect(r) = &s.shape {
            if (r.rect.size() - egui::Vec2::splat(theme::FIELD_HEIGHT)).length() < 1.0 {
                buttons.push(r.rect);
            }
        }
    }
    buttons.sort_by(|a, b| a.top().total_cmp(&b.top()));
    let [username, password] = buttons[..] else { panic!("{buttons:?}") };
    assert!((username.right() - password.right()).abs() < 1.0, "{username:?} {password:?}");
    [username, password]
}

/// Nach dem Kopieren wird das Symbol weich zu einem grünen Haken und von selbst wieder zurück.
#[test]
fn copy_icon_turns_into_a_green_check_and_back() {
    let (mut app, ctx) = ready_to_animate("copy-check");
    app.clipboard = ClipboardGuard::new(Box::new(MemoryClipboard::default()));
    app.open_editor(None);
    let entry = &mut app.editor.as_mut().unwrap().entry;
    (entry.username, entry.password) = ("max.muster".into(), "Sehr-Geheim-7".into());
    play(&mut app, &ctx, 0.5);
    let [username, password] = copy_buttons(&mut app, &ctx);
    // Farben der Linien im Knopf.
    let lines = |app: &mut AegisApp, button: Rect| -> Vec<egui::Color32> {
        let shapes = drawn(app, &ctx);
        let colors = shapes.iter().filter_map(|s| match &s.shape {
            egui::Shape::Path(p) if button.contains_rect(s.shape.visual_bounding_rect()) => match p.stroke.color {
                egui::epaint::ColorMode::Solid(color) => Some(color),
                egui::epaint::ColorMode::UV(_) => None,
            },
            _ => None,
        });
        colors.collect()
    };
    assert_eq!(lines(&mut app, password), [theme::TEXT]);

    click(&mut app, &ctx, username.center());
    let start = lines(&mut app, username);
    assert!(!start.contains(&theme::ACCENT), "nicht schlagartig grün: {start:?}");
    play(&mut app, &ctx, 0.5);
    assert_eq!(lines(&mut app, username), [theme::ACCENT]);
    assert_eq!(lines(&mut app, password), [theme::TEXT], "nur der gedrückte Knopf");

    // Jetzt liegt das Passwort in der Zwischenablage, also gilt nur noch dessen Haken.
    click(&mut app, &ctx, password.center());
    play(&mut app, &ctx, 0.5);
    assert_eq!(lines(&mut app, username), [theme::TEXT]);
    assert_eq!(lines(&mut app, password), [theme::ACCENT]);
    play(&mut app, &ctx, COPIED_FOR);
    assert_eq!(lines(&mut app, password), [theme::TEXT], "von selbst zurück");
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

/// Alle Texte im Fenster.
fn drawn_texts(app: &mut AegisApp, ctx: &egui::Context) -> Vec<String> {
    texts_at(app, ctx, 560.0)
}

/// Wie [`drawn_texts`] in einem Fenster dieser Höhe, damit auch der untere Teil langer Seiten zu sehen ist.
fn texts_at(app: &mut AegisApp, ctx: &egui::Context, height: f32) -> Vec<String> {
    let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(880.0, height)));
    let input = egui::RawInput { screen_rect, ..Default::default() };
    all_texts(&ctx.run(input, |ctx| app.frame(ctx, Instant::now())).shapes)
}

fn all_texts(shapes: &[egui::epaint::ClippedShape]) -> Vec<String> {
    let texts = shapes.iter().filter_map(|s| match &s.shape {
        egui::Shape::Text(t) => Some(t.galley.text().to_owned()),
        _ => None,
    });
    texts.collect()
}

/// Mitte des Update-Symbols, eingeklappt über „Sperren“ und im Sperrbildschirm unten links.
const UPDATE_SYMBOL: Pos2 = egui::pos2(28.0, 468.0);
const UPDATE_SYMBOL_LOCKED: Pos2 = egui::pos2(28.0, 514.0);

fn has(texts: &[String], text: &str) -> bool {
    texts.iter().any(|t| t == text)
}

fn text_center(app: &mut AegisApp, ctx: &egui::Context, text: &str) -> Pos2 {
    let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(880.0, 560.0)));
    let input = egui::RawInput { screen_rect, ..Default::default() };
    let shapes = ctx.run(input, |ctx| app.frame(ctx, Instant::now())).shapes;
    let (rect, _) = *visible_text(&shapes, text).first().unwrap_or_else(|| panic!("„{text}“ fehlt"));
    rect.center()
}

#[test]
fn update_check_is_announced_only_once() {
    let (mut app, ctx) = ready_to_draw("update-once");
    let count = |texts: &[String], text: &str| texts.iter().filter(|t| *t == text).count();
    let search = |app: &mut AegisApp| {
        app.set_status(updates::CHECKING_NOTICE, false);
        app.update_poll = Some(UpdatePoll::start(1, true));
    };

    // Wie der Klick auf „Jetzt suchen“: Das Symbol dreht sich nur, der Text steht in der Titelleiste.
    search(&mut app);
    let texts = drawn_texts(&mut app, &ctx);
    assert_eq!(count(&texts, updates::CHECKING_NOTICE), 1, "{texts:?}");
    app.finish_check(UpdateStatus::None { checked_at: 1 }, true);
    let texts = drawn_texts(&mut app, &ctx);
    assert_eq!(count(&texts, updates::NO_UPDATE_NOTICE), 1, "{texts:?}");
    assert!(!app.update_open, "die Antwort steht schon da");

    // Zwischendurch gesperrt: Beim Formular des Sperrbildschirms reicht das Symbol.
    search(&mut app);
    app.lock(&ctx);
    app.finish_check(UpdateStatus::None { checked_at: 1 }, true);
    let texts = drawn_texts(&mut app, &ctx);
    assert_eq!(count(&texts, updates::NO_UPDATE_NOTICE), 0, "{texts:?}");
    let (mut app, ctx) = ready_to_draw("update-once-open");

    // Update gefunden oder Status unbestätigt: „Suche nach Updates…“ bleibt nicht daneben stehen, und die
    // Karte zeigt das Ergebnis der ausdrücklichen Suche von selbst.
    let version = "9.9.9".parse().unwrap();
    for (status, title) in [
        (UpdateStatus::Available { checked_at: 1, version, security: false }, "Update verfügbar"),
        (UpdateStatus::Unconfirmed { checked_at: 1 }, "Update-Status nicht bestätigt"),
    ] {
        search(&mut app);
        app.finish_check(status, true);
        drawn_texts(&mut app, &ctx); // im ersten Durchlauf misst egui die Karte nur
        let texts = drawn_texts(&mut app, &ctx);
        assert_eq!(count(&texts, updates::CHECKING_NOTICE), 0, "{texts:?}");
        assert_eq!(count(&texts, title), 1, "{texts:?}");
        app.update_open = false;
    }
}

/// Aegis nach dem Neustart durch „Aktualisieren“: gesperrt und ohne Prüfung beim Start.
fn restarted_without_update(name: &str, found: UpdateStatus) -> (AegisApp, egui::Context, Instant) {
    let (app, ctx) = ready_to_animate(name);
    let mut app = app_at(app.files.clone());
    let start = Instant::now();
    app.report_nothing_installed(found);
    (app, ctx, start)
}

#[test]
fn a_click_on_update_that_installs_nothing_is_answered_at_the_symbol() {
    let (mut app, ctx, start) = restarted_without_update("nothing-current", UpdateStatus::None { checked_at: 1 });
    let line = |app: &mut AegisApp, now| {
        let texts = placed_texts(app, &ctx, now).into_iter();
        texts.filter(|(t, _)| t == "Kein Update installiert: Aegis ist aktuell").map(|(_, rect)| rect).next()
    };
    let ms = Duration::from_millis;
    let mut last = line(&mut app, start + STATUS_VISIBLE_FOR - ms(100)).expect("steht neben dem Symbol");
    assert!(last.left() > UPDATE_SYMBOL_LOCKED.x + SYMBOL_SIZE / 2.0, "{last:?}");
    assert!((last.center().y - UPDATE_SYMBOL_LOCKED.y).abs() < 1.0, "auf seiner Höhe: {last:?}");
    assert!(app.status.is_empty(), "beim Formular steht nichts");

    // Danach gleitet sie hinein wie die Meldungen in der Titelleiste.
    let until = start + STATUS_VISIBLE_FOR;
    for k in 1..9 {
        let rect = line(&mut app, until + ms(45 * k)).expect("noch unterwegs");
        assert!(rect.width() < last.width(), "wird immer kleiner: {rect:?}");
        let distance = |r: Rect| r.center().distance(UPDATE_SYMBOL_LOCKED);
        assert!(distance(rect) < distance(last), "kommt näher: {rect:?}");
        last = rect;
    }
    assert_eq!(line(&mut app, until + ms(600)), None);
    assert_eq!(line(&mut app, until + ms(700)), None, "kommt nicht wieder");
    master(&mut app, &ctx, MASTER);
    assert!(app.messages.texts().is_empty(), "gelesen und erledigt");
}

#[test]
fn an_open_or_rejected_update_stays_in_the_list_after_unlocking() {
    let version = "9.9.9".parse().unwrap();
    for (name, found, short, part) in [
        (
            "nothing-open",
            UpdateStatus::Unconfirmed { checked_at: 1 },
            "Kein Update installiert: Update-Status nicht bestätigt",
            "Ob es ein Update gibt, ist offen",
        ),
        (
            "nothing-bad",
            UpdateStatus::Rejected { checked_at: 1, version, reason: "Signatur".into() },
            "Kein Update installiert: Update nicht verifiziert",
            "v9.9.9",
        ),
    ] {
        let (mut app, ctx, start) = restarted_without_update(name, found);
        let shown = placed_texts(&mut app, &ctx, start + ERROR_VISIBLE_FOR - Duration::from_millis(100));
        assert!(shown.iter().any(|(t, _)| t == short), "{shown:?}");
        assert!(app.error_at.is_none(), "das Passwortfeld wackelt nur nach einer falschen Eingabe");
        // Entsperrt steht nichts mehr daneben, die Erklärung ist in der Liste.
        master(&mut app, &ctx, MASTER);
        assert!(!has(&drawn_texts(&mut app, &ctx), short));
        assert!(app.messages.texts().iter().any(|t| t.contains(part)), "{:?}", app.messages.texts());
    }
}

#[test]
fn update_symbol_only_shows_the_update_and_the_card_installs_it() {
    let (mut app, ctx) = ready_to_draw("update-symbol");
    let version = "9.9.9".parse().unwrap();
    app.finish_check(UpdateStatus::Available { checked_at: 1, version, security: false }, false);
    assert!(!has(&drawn_texts(&mut app, &ctx), "Update verfügbar"), "beim Start öffnet sich nichts von selbst");
    app.status.clear();

    click(&mut app, &ctx, UPDATE_SYMBOL);
    let texts = drawn_texts(&mut app, &ctx);
    assert!(has(&texts, "Update verfügbar") && has(&texts, "v9.9.9"), "{texts:?}");
    assert!(app.status.is_empty() && app.session.is_some(), "der Klick auf das Symbol installiert nichts");

    // „Später“ schließt die Karte, das Update bleibt über das Symbol erreichbar.
    let later = text_center(&mut app, &ctx, "Später");
    click(&mut app, &ctx, later);
    assert!(app.update_dismissed && !app.update_open);
    click(&mut app, &ctx, UPDATE_SYMBOL);
    assert!(!has(&drawn_texts(&mut app, &ctx), "Später"));

    // Der Test hat keinen Updater: Der Versuch, ihn zu starten, zeigt sich an der Meldung.
    let install = text_center(&mut app, &ctx, "Jetzt aktualisieren");
    click(&mut app, &ctx, install);
    assert!(app.status.starts_with("Updater konnte nicht gestartet werden"), "{}", app.status);
}

#[test]
fn update_card_closes_by_click_escape_and_lock() {
    let (mut app, ctx) = ready_to_draw("update-card");
    app.finish_check(UpdateStatus::None { checked_at: 1 }, false);
    let title = "Aegis ist aktuell";
    click(&mut app, &ctx, UPDATE_SYMBOL);
    assert!(has(&drawn_texts(&mut app, &ctx), title));
    click(&mut app, &ctx, UPDATE_SYMBOL);
    assert!(!has(&drawn_texts(&mut app, &ctx), title), "zweiter Klick auf das Symbol");
    click(&mut app, &ctx, UPDATE_SYMBOL);
    press(&mut app, &ctx, egui::Key::Escape);
    assert!(!has(&drawn_texts(&mut app, &ctx), title), "Escape");
    click(&mut app, &ctx, UPDATE_SYMBOL);
    click(&mut app, &ctx, egui::pos2(500.0, 86.0));
    assert!(!has(&drawn_texts(&mut app, &ctx), title), "Klick daneben");

    click(&mut app, &ctx, UPDATE_SYMBOL);
    app.lock(&ctx);
    assert!(!has(&drawn_texts(&mut app, &ctx), title), "Sperren");

    // Im Sperrbildschirm steht das Symbol in der Ecke, im geöffneten Eintrag nirgends.
    click(&mut app, &ctx, UPDATE_SYMBOL_LOCKED);
    assert!(has(&drawn_texts(&mut app, &ctx), title));
    let (mut app, ctx) = ready_to_draw("update-card-entry");
    app.open_editor(None);
    drawn_texts(&mut app, &ctx);
    for pos in [UPDATE_SYMBOL, UPDATE_SYMBOL_LOCKED] {
        click(&mut app, &ctx, pos);
        assert!(!app.update_open);
    }
}

#[test]
fn back_arrow_never_discards_changes() {
    let (mut app, ctx) = ready_to_draw("back-arrow");
    click(&mut app, &ctx, NEW_ENTRY_BUTTON);
    assert!(app.editor.is_some());
    click(&mut app, &ctx, BACK_BUTTON);
    assert!(app.editor.is_none(), "ohne Änderungen geht es sofort zurück");

    click(&mut app, &ctx, NEW_ENTRY_BUTTON);
    app.editor.as_mut().unwrap().entry.password = "Neu-1".into();
    click(&mut app, &ctx, BACK_BUTTON);
    click(&mut app, &ctx, BACK_BUTTON);
    assert_eq!(app.editor.as_ref().expect("Eintrag bleibt offen").entry.password, "Neu-1");
    // Links neben „Speichern“ steht jetzt der Knopf zum Verwerfen.
    click(&mut app, &ctx, egui::pos2(660.0, 86.0));
    assert!(app.editor.is_none());
}

#[test]
fn sidebar_starts_collapsed() {
    assert!(!AegisApp::default().sidebar_open);
}

#[test]
fn app_starts_without_pin_lock() {
    // Nach dem Start gibt es keine PIN-Sperre: zuerst ist immer das Master-Passwort nötig.
    let app = AegisApp::default();
    assert!(app.pin_lock.is_none() && app.session.is_none());
}

fn vault_path(app: &AegisApp) -> PathBuf {
    app.files.as_ref().unwrap().vault.clone()
}

fn save_entry(app: &mut AegisApp, title: &str) {
    app.open_editor(None);
    app.editor.as_mut().unwrap().entry.title = title.into();
    app.save_editor();
    assert_eq!(app.status, "Gespeichert");
}

/// Gesperrter Tresor mit „Alt“ und „Neu“; dazu eine Kopie von vor „Neu“ an einem anderen Ort.
fn with_copy(name: &str) -> (AegisApp, egui::Context, PathBuf) {
    let (mut app, ctx) = ready_to_draw(name);
    save_entry(&mut app, "Alt");
    let copy = vault_path(&app).with_file_name("kopie.aegis");
    fs::copy(vault_path(&app), &copy).unwrap();
    save_entry(&mut app, "Neu");
    app.lock(&ctx);
    (app, ctx, copy)
}

fn titles(app: &AegisApp) -> Vec<String> {
    app.session.as_ref().expect("offen").vault().entries.iter().map(|e| e.title.clone()).collect()
}

fn check_backup_at(
    app: &mut AegisApp,
    ctx: &egui::Context,
    source: &std::path::Path,
    login: (&str, &str),
    now: Instant,
) {
    if !matches!(app.gate, Some(Gate::Form(_))) {
        app.open_restore(ctx);
    }
    app.choose_backup(source.to_path_buf());
    *app.password = login.0.into();
    *app.pin = login.1.into();
    app.check_backup(ctx.clone(), now);
    settle_at(app, ctx, now);
}

#[test]
fn older_file_is_refused_with_master_and_with_pin() {
    let (mut app, ctx, copy) = with_copy("old-file");
    fs::copy(&copy, vault_path(&app)).unwrap();
    pin(&mut app, &ctx, "482915");
    assert!(app.session.is_none());
    assert!(app.status.starts_with("Diese Tresordatei ist veraltet und wird nicht angenommen.\nStand der Datei: "));
    assert_eq!(app.pin_guard.failures(), 0, "die PIN war richtig");
    for _ in 0..6 {
        master(&mut app, &ctx, MASTER);
        assert!(app.session.is_none() && app.gate.is_none());
        assert!(app.status.starts_with("Diese Tresordatei ist veraltet"), "{}", app.status);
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
    assert!(app.status.starts_with("Die Datei ist größer als 64 MB"), "{}", app.status);
    assert_eq!(app.pin_guard.failures(), 0, "die PIN war richtig");
    master(&mut app, &ctx, MASTER);
    assert!(app.session.is_none());
    assert!(app.status.starts_with("Die Datei ist größer als 64 MB"), "{}", app.status);
    check_backup_at(&mut app, &ctx, &copy, (MASTER, "482915"), Instant::now());
    assert!(app.status.starts_with("Die Datei ist größer als 64 MB"), "{}", app.status);
    assert_eq!((app.master_attempts.count(), app.restore_attempts.count()), (0, 0), "das Passwort war richtig");
}

#[test]
fn restore_shows_the_stand_before_anything_is_replaced() {
    let (mut app, ctx, copy) = with_copy("restore");
    let before = fs::read(vault_path(&app)).unwrap();
    let now = Instant::now();
    check_backup_at(&mut app, &ctx, &copy, (MASTER, "482915"), now);
    let Some(Gate::Backup { stand, .. }) = &app.gate else { panic!("{}", app.status) };
    assert!(stand.starts_with("Stand: ") && stand.ends_with(" · 1 Eintrag"), "{stand}");
    assert!(app.password.is_empty() && app.pin.is_empty());
    assert_eq!(fs::read(vault_path(&app)).unwrap(), before);

    // Abbrechen lässt alles, wie es war.
    app.close_gate(&ctx);
    master(&mut app, &ctx, MASTER);
    assert_eq!(titles(&app), ["Alt", "Neu"]);
    app.lock(&ctx);

    check_backup_at(&mut app, &ctx, &copy, (MASTER, "482915"), now);
    app.restore_backup(&ctx, now);
    settle(&mut app, &ctx);
    assert_eq!((titles(&app), app.status.as_str()), (vec!["Alt".to_string()], "Backup wiederhergestellt"));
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
    assert_eq!(app.status, "Bitte auch die PIN eingeben");
    assert_eq!(app.restore_attempts.count(), 0);
    for left in ["4 Versuche", "3 Versuche", "2 Versuche", "1 Versuch"] {
        check_backup_at(&mut app, &ctx, &copy, (MASTER, "000000"), now);
        assert_eq!(app.status, format!("Falsche PIN – noch {left}, dann 60 Sekunden Wartezeit"));
    }
    check_backup_at(&mut app, &ctx, &copy, (MASTER, "000000"), now);
    assert_eq!(app.status, "Falsche PIN");
    assert_eq!(app.master_attempts.count(), 0, "das Master-Passwort war richtig");

    // Die Wartezeit gilt auch für die richtige PIN und nach einem Neustart.
    let mut app = app_at(app.files.clone());
    check_backup_at(&mut app, &ctx, &copy, (MASTER, "482915"), now);
    assert!(matches!(app.gate, Some(Gate::Form(_))));
    now += Duration::from_secs(61);
    check_backup_at(&mut app, &ctx, &copy, (MASTER, "482915"), now);
    assert!(matches!(app.gate, Some(Gate::Backup { .. })), "{}", app.status);
}

/// Das Wiederherstellen darf kein zweiter Weg sein, das Master-Passwort zu raten.
#[test]
fn guesses_at_a_copy_count_like_guesses_at_the_vault() {
    let (mut app, ctx, copy) = with_copy("restore-guess");
    let now = Instant::now();
    for _ in 0..5 {
        check_backup_at(&mut app, &ctx, &copy, ("falsch", "482915"), now);
    }
    assert_eq!(app.status, "5 falsche Master-Passwörter");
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
            assert_eq!(app.status, AegisError::BackupDamaged.to_string());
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
    assert!(app.status.contains("bitte mit dem Master-Passwort entsperren"), "{}", app.status);

    master(&mut app, &ctx, MASTER);
    assert!(app.session.is_none() && matches!(app.gate, Some(Gate::Unconfirmed { .. })));
    assert_eq!(app.master_attempts.count(), 0);
    let now = Instant::now();
    app.confirm_vault(&ctx, now);
    assert_eq!(app.status, "Bitte auch die PIN eingeben");
    *app.pin = "000000".into();
    app.confirm_vault(&ctx, now);
    assert!(app.session.is_none() && app.status.starts_with("Falsche PIN – noch 4 Versuche"));

    app.close_gate(&ctx); // „Nein, nicht öffnen“
    assert!(!files.is_known());
    master(&mut app, &ctx, MASTER);
    *app.pin = "482915".into();
    app.confirm_vault(&ctx, now);
    settle(&mut app, &ctx);
    assert_eq!(titles(&app), ["Alt", "Neu"]);
    assert!(files.is_known() && app.gate.is_none() && app.pin.is_empty());
    assert_eq!(app.restore_attempts.count(), 0);
}

#[test]
fn vault_of_v0_3_6_needs_one_click_after_the_update() {
    let (mut app, ctx) = app("update");
    let file = include_bytes!("../../../aegis-core/tests/fixtures/vault-v0.3.6.bin");
    fs::write(vault_path(&app), file).unwrap();
    master(&mut app, &ctx, MASTER);
    let Some(Gate::Unconfirmed { stand, .. }) = &app.gate else { panic!("{}", app.status) };
    assert!(stand.starts_with("Laut Windows zuletzt geändert: ") && stand.ends_with(" · 2 Einträge"), "{stand}");
    app.confirm_vault(&ctx, Instant::now());
    settle(&mut app, &ctx);
    assert_eq!(titles(&app), ["GitHub", "Bank"]);
    assert_eq!(app.status, "");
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
    assert_eq!(app.status, "Bitte auch die PIN eingeben");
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
        assert_eq!(app.status, format!("Nach {minutes} {unit} ohne Bestätigung abgebrochen"));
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
    assert!(app.status.contains("beschädigt"), "{}", app.status);
    let now = Instant::now();
    app.open_restore(&ctx); // wählt die automatische Sicherung selbst
    *app.password = MASTER.into();
    *app.pin = "482915".into();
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
    assert!(second.status_error && second.status.contains("anderen Aegis-Fenster"), "{}", second.status);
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
    assert_eq!(app.status, format!("Gespeichert. {NOT_REMEMBERED}"));
    assert!(app.status_error && app.editor.is_none());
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
    app.use_master = true;
    master_at(&mut app, &ctx, MASTER, now);
    assert!(matches!(app.gate, Some(Gate::Unconfirmed { .. })));
    for _ in 0..6 {
        *app.pin = "000000".into();
        frame(&mut app, &ctx, now, vec![]);
        app.confirm_vault(&ctx, now);
    }
    frame(&mut app, &ctx, now, vec![]);
    assert_eq!(app.restore_attempts.count(), 5, "während der Wartezeit zählt nichts");
}

fn forgotten_pin(app: &mut AegisApp, ctx: &egui::Context, password: &str, new: &str, now: Instant) {
    *app.pin_master = password.into();
    *app.new_pin = new.into();
    *app.new_pin_confirm = new.into();
    app.save_pin(ctx, PinProof::Master, now);
    settle(app, ctx);
}

#[test]
fn forgotten_pin_is_replaced_with_the_master_password() {
    let (mut app, ctx) = ready("pin-forgotten");
    let now = Instant::now();
    forgotten_pin(&mut app, &ctx, MASTER, "123456", now);
    assert!(app.status.starts_with("Diese PIN ist zu leicht zu erraten"));
    assert_eq!(app.restore_attempts.count(), 0);
    forgotten_pin(&mut app, &ctx, MASTER, "739164", now);
    assert_eq!(app.status, "PIN geändert");
    assert!(app.pin_master.is_empty() && app.new_pin.is_empty());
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
    assert_eq!((app.status.as_str(), app.restore_attempts.count()), ("Bitte das Master-Passwort eingeben", 0));
    forgotten_pin(&mut app, &ctx, "falsch", "739164", now);
    assert_eq!(app.status, "Falsches Master-Passwort – noch 4 Versuche, dann 60 Sekunden Wartezeit");
    for _ in 0..4 {
        forgotten_pin(&mut app, &ctx, "falsch", "739164", now);
    }
    forgotten_pin(&mut app, &ctx, MASTER, "739164", now);
    assert_eq!(app.status, "Nächster Versuch in 1:00");
    assert_eq!(app.session.as_ref().unwrap().vault().pin.as_deref(), Some("482915"));
    assert_eq!(app.master_attempts.count(), 0);
    assert!(vault_path(&app).exists(), "hier wird nie der Tresor gelöscht");
    forgotten_pin(&mut app, &ctx, MASTER, "739164", now + Duration::from_secs(61));
    assert_eq!(app.status, "PIN geändert");
}

fn change_master(app: &mut AegisApp, ctx: &egui::Context, current: &str, new: &str, now: Instant) {
    *app.current_master = current.into();
    *app.new_master = new.into();
    *app.new_master_confirm = new.into();
    app.change_master(ctx, now);
    settle(app, ctx);
}

#[test]
fn changing_the_master_waits_after_five_wrong_passwords() {
    let (mut app, ctx) = ready("change-master-wrong");
    app.persisted.delete_vault_after_failures = true;
    let now = Instant::now();
    change_master(&mut app, &ctx, "", NEW_MASTER, now);
    change_master(&mut app, &ctx, "falsch", "zu kurz", now);
    assert_eq!((app.status.as_str(), app.restore_attempts.count()), ("Mindestens 12 Zeichen", 0));

    for left in ["4 Versuche", "3 Versuche", "2 Versuche", "1 Versuch"] {
        change_master(&mut app, &ctx, "falsch", NEW_MASTER, now);
        assert_eq!(app.status, format!("Falsches Master-Passwort – noch {left}, dann 60 Sekunden Wartezeit"));
        assert!(app.current_master.is_empty(), "ein zweiter Klick darf keinen Versuch verbrauchen");
    }
    change_master(&mut app, &ctx, "falsch", NEW_MASTER, now);
    change_master(&mut app, &ctx, MASTER, NEW_MASTER, now);
    assert_eq!(app.status, "Nächster Versuch in 1:00", "auch das richtige Passwort muss warten");
    assert_eq!(app.restore_attempts.count(), 5, "während der Wartezeit zählt nichts");
    assert!(app.session.as_ref().unwrap().check_master(MASTER.as_bytes()).is_ok());
    assert_eq!(app.master_attempts.count(), 0);
    assert!(vault_path(&app).exists(), "hier wird nie der Tresor gelöscht");

    change_master(&mut app, &ctx, MASTER, NEW_MASTER, now + Duration::from_secs(61));
    assert_eq!(app.status, "Master-Passwort geändert");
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
    assert_eq!(app.status, "Nächster Versuch in 1:00");

    let mut app = app_at(app.files.clone());
    master(&mut app, &ctx, MASTER);
    assert!(app.session.is_some(), "Entsperren bleibt möglich");
    change_master(&mut app, &ctx, MASTER, NEW_MASTER, Instant::now());
    assert!(app.status.starts_with("Nächster Versuch in "), "{}", app.status);
}

/// Liegt es nicht am Passwort, kostet es keinen Versuch.
#[test]
fn failed_save_while_changing_the_master_is_no_attempt() {
    let (mut app, ctx) = ready("change-master-io");
    let vault = vault_path(&app);
    fs::remove_file(&vault).unwrap();
    fs::create_dir(&vault).unwrap(); // Ordner statt Datei: Schreiben scheitert
    change_master(&mut app, &ctx, MASTER, NEW_MASTER, Instant::now());
    assert!(app.status.starts_with("Speichern fehlgeschlagen"), "{}", app.status);
    assert_eq!(app.restore_attempts.count(), 0);
}

#[test]
fn settings_show_the_wait_instead_of_the_save_button() {
    let (mut app, ctx) = ready_to_draw("change-master-notice");
    app.nav = Nav::Settings;
    let waits = |texts: &[String]| texts.iter().any(|t| t.starts_with("Nächster Versuch in "));
    app.show_master_form = true;
    let texts = texts_at(&mut app, &ctx, 1200.0);
    assert!(has(&texts, "Speichern") && !waits(&texts), "{texts:?}");
    for _ in 0..5 {
        change_master(&mut app, &ctx, "falsch", NEW_MASTER, Instant::now());
    }
    let texts = texts_at(&mut app, &ctx, 1200.0);
    assert!(!has(&texts, "Speichern") && waits(&texts), "{texts:?}");

    // „PIN vergessen?“ zählt mit, die aktuelle PIN ist davon nicht betroffen.
    (app.show_master_form, app.show_pin_form) = (false, true);
    let texts = texts_at(&mut app, &ctx, 1200.0);
    assert!(has(&texts, "Speichern") && !waits(&texts), "{texts:?}");
    app.pin_forgotten = true;
    let texts = texts_at(&mut app, &ctx, 1200.0);
    assert!(!has(&texts, "Speichern") && waits(&texts), "{texts:?}");
}

#[test]
fn settings_show_the_wait_for_the_current_pin() {
    let (mut app, ctx) = ready_to_draw("change-pin-notice");
    (app.nav, app.show_pin_form) = (Nav::Settings, true);
    for _ in 0..5 {
        change_pin_at(&mut app, &ctx, "000000", Instant::now());
    }
    let waits = |texts: &[String]| texts.iter().any(|t| t.starts_with("Nächster Versuch in "));
    let texts = texts_at(&mut app, &ctx, 1200.0);
    assert!(!has(&texts, "Speichern") && waits(&texts), "{texts:?}");
    // Mit dem Master-Passwort geht es sofort weiter.
    app.pin_forgotten = true;
    let texts = texts_at(&mut app, &ctx, 1200.0);
    assert!(has(&texts, "Speichern") && !waits(&texts), "{texts:?}");
}

#[test]
fn lock_clears_the_forgotten_pin_form() {
    let (mut app, ctx) = ready_to_draw("pin-forgotten-lock");
    app.nav = Nav::Settings;
    (app.show_pin_form, app.pin_forgotten) = (true, true);
    *app.pin_master = "abc".into();
    frame(&mut app, &ctx, Instant::now(), vec![]);
    app.lock(&ctx);
    assert!(app.pin_master.is_empty() && !app.pin_forgotten);
}

/// Zeichnet `seconds` lang mit 60 Bildern je Sekunde und gibt alle dabei sichtbaren Texte zurück.
fn play(app: &mut AegisApp, ctx: &egui::Context, seconds: f64) -> Vec<String> {
    (0..(seconds * 60.0) as usize).flat_map(|_| drawn_texts(app, ctx)).collect()
}

/// Entscheidend für die Sicherheit: Eine laufende Bewegung darf nichts aus dem Tresor länger zeigen.
#[test]
fn locking_during_an_animation_hides_everything_at_once() {
    let secrets = ["Bank", "GitHub", "fabelwesen", "Sehr-Geheim-7"];
    let hidden = |texts: &[String]| !texts.iter().any(|t| secrets.iter().any(|s| t.contains(s)));
    type Step = (&'static str, fn(&mut AegisApp));
    let steps: [Step; 6] = [
        ("page", |app| app.nav = Nav::Favorites),
        ("search", |app| app.search = "git".into()),
        ("search-close", |app| (app.search, app.search_open) = (String::new(), false)),
        ("entry", |app| app.open_editor(Some(0))),
        ("form", |app| (app.nav, app.show_pin_form) = (Nav::Settings, true)),
        ("status", |app| app.set_saved_status("Gespeichert")),
    ];
    for (name, step) in steps {
        for automatic in [false, true] {
            let (mut app, ctx) = ready_to_animate(&format!("lock-animated-{name}-{automatic}"));
            save_entry(&mut app, "Bank");
            save_entry(&mut app, "GitHub");
            let mut vault = app.session.as_ref().unwrap().vault().clone();
            for entry in &mut vault.entries {
                (entry.username, entry.password) = ("fabelwesen".into(), "Sehr-Geheim-7".into());
                entry.favorite = true;
            }
            assert!(app.commit(vault));
            app.open_search();
            let shown = play(&mut app, &ctx, 0.5);
            assert!(!hidden(&shown), "{name}: vorher sind die Einträge zu sehen");
            step(&mut app);
            play(&mut app, &ctx, 0.07);

            let texts = if automatic {
                let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(880.0, 560.0)));
                let later = Instant::now() + AUTO_LOCK_AFTER;
                let input = egui::RawInput { screen_rect, ..Default::default() };
                let out = ctx.run(input, |ctx| app.frame(ctx, later));
                all_texts(&out.shapes)
            } else {
                app.lock(&ctx);
                drawn_texts(&mut app, &ctx)
            };
            assert!(app.session.is_none());
            assert!(hidden(&texts), "{name}: {texts:?}");
            let texts = play(&mut app, &ctx, 0.5);
            assert!(hidden(&texts), "{name}: {texts:?}");
            assert!(texts.iter().any(|t| t == "Tresor entsperren"), "{name}: {texts:?}");
            assert_eq!(text_edit_states(&ctx), 1, "{name}: nur das leere PIN-Feld");
        }
    }
}

/// Nach jeder Bewegung ist Ruhe: kein ständiges Neuzeichnen, das Akku und Prozessor kostet.
#[test]
fn every_page_comes_to_rest() {
    let (mut app, ctx) = ready_to_animate("rest");
    save_entry(&mut app, "Bank");
    for nav in [Nav::Entries, Nav::Favorites, Nav::Generator, Nav::Settings] {
        app.nav = nav;
        app.sidebar_open = !app.sidebar_open;
        app.set_status("Fehler", true); // bleibt stehen
        play(&mut app, &ctx, 0.3);
        std::thread::sleep(Duration::from_millis(250)); // Meldungen blenden nach der echten Uhr ein
        play(&mut app, &ctx, 0.3);
        let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(880.0, 560.0)));
        let out = ctx.run(egui::RawInput { screen_rect, ..Default::default() }, |ctx| app.frame(ctx, Instant::now()));
        let delay = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
        assert!(delay >= Duration::from_secs(5), "Seite {}: nächstes Bild schon nach {delay:?}", nav as u8);
    }
}

/// Bewegungen dürfen nie bremsen: Ein Knopf der neuen Seite reagiert schon im ersten Bild.
#[test]
fn a_new_page_can_be_used_while_it_moves_in() {
    let (mut app, ctx) = ready_to_animate("use-early");
    save_entry(&mut app, "Bank");
    play(&mut app, &ctx, 0.5);
    click(&mut app, &ctx, FIRST_DETAILS);
    assert!(app.editor.is_some());
    click(&mut app, &ctx, BACK_BUTTON);
    assert!(app.editor.is_none());
    click(&mut app, &ctx, SEARCH_BUTTON);
    type_text(&mut app, &ctx, "ban");
    assert_eq!(app.search, "ban", "tippen geht, während das Suchfeld noch aufgeht");
}

/// Beim Suchen klappt eine unpassende Zeile zu und nimmt dabei keine Klicks mehr an.
/// Die Griffe aller sichtbaren Scrollbalken.
fn scroll_bars(app: &mut AegisApp, ctx: &egui::Context) -> usize {
    let is_bar = |r: Rect| (r.width() - 4.0).abs() < 0.1 && r.height() > 30.0;
    let shapes = drawn(app, ctx);
    shapes.iter().filter(|s| matches!(&s.shape, egui::Shape::Rect(r) if is_bar(r.rect) && r.fill.a() > 0)).count()
}

#[test]
fn six_entries_fit_and_the_seventh_brings_the_scroll_bar() {
    let (mut app, ctx) = ready_to_draw("scroll-bar");
    for n in 1..=7 {
        save_entry(&mut app, &format!("Eintrag {n}"));
        assert_eq!(scroll_bars(&mut app, &ctx), usize::from(n > 6), "bei {n} Einträgen");
    }
}

/// Rollt die Liste um `notches` Rasten des Mausrads nach unten und lässt sie auslaufen.
fn wheel_down(app: &mut AegisApp, ctx: &egui::Context, notches: usize) {
    let wheel = egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Line,
        delta: egui::vec2(0.0, -1.0),
        modifiers: egui::Modifiers::NONE,
    };
    for _ in 0..notches {
        let events = vec![egui::Event::PointerMoved(egui::pos2(400.0, 300.0)), wheel.clone()];
        let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(880.0, 560.0)));
        let input = egui::RawInput { screen_rect, events, ..Default::default() };
        let _ = ctx.run(input, |ctx| app.frame(ctx, Instant::now()));
    }
    play(app, ctx, 1.0);
}

#[test]
fn list_never_rests_on_a_cut_off_entry() {
    let (mut app, ctx) = ready_to_draw("whole-rows");
    for n in 1..=9 {
        save_entry(&mut app, &format!("Eintrag {n}"));
    }
    // Drei Rasten bis ans Ende, danach geht es nicht weiter.
    for (notches, first) in [(0, 1), (1, 2), (1, 3), (1, 4), (1, 4)] {
        wheel_down(&mut app, &ctx, notches);
        let shapes = drawn(&mut app, &ctx);
        let mut whole = 0;
        for s in &shapes {
            let egui::Shape::Rect(field) = &s.shape else { continue };
            if field.rect.width() < 700.0 || !(60.0..64.0).contains(&field.rect.height()) {
                continue;
            }
            // Der Rahmen ragt einen halben Pixel über das Rechteck hinaus.
            let shown = field.rect.expand(0.5).intersect(s.clip_rect);
            assert!(
                shown.height() <= 0.0 || shown.height() > 61.9,
                "ab {first}: {:?} in {:?}",
                field.rect,
                s.clip_rect
            );
            whole += usize::from(shown.height() > 0.0);
        }
        assert_eq!(whole, 6, "ab {first}");
        let top = place(&shapes, &format!("Eintrag {first}")).top();
        assert!((125.0..150.0).contains(&top), "Eintrag {first} steht oben: {top}");
    }
}

/// Rollt wie ein Touchpad ohne Rasten und gibt danach die Lage von `text` in jedem weiteren Bild zurück.
fn touchpad(app: &mut AegisApp, ctx: &egui::Context, steps: usize, text: &str) -> Vec<f32> {
    let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(880.0, 560.0)));
    let frame = |app: &mut AegisApp, events| {
        let input = egui::RawInput { screen_rect, events, ..Default::default() };
        ctx.run(input, |ctx| app.frame(ctx, Instant::now())).shapes
    };
    for _ in 0..steps {
        let wheel = egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -5.0),
            modifiers: egui::Modifiers::NONE,
        };
        frame(app, vec![egui::Event::PointerMoved(egui::pos2(400.0, 300.0)), wheel]);
    }
    (0..75).map(|_| place(&frame(app, vec![]), text).top()).collect()
}

#[test]
fn mouse_wheel_rolls_softly_from_entry_to_entry() {
    let (mut app, ctx) = ready_to_animate("wheel");
    for n in 1..=12 {
        save_entry(&mut app, &format!("Eintrag {n}"));
    }
    play(&mut app, &ctx, 1.0);
    let start = place(&drawn(&mut app, &ctx), "Eintrag 5").top();
    // Schnell hintereinander gedreht zählt jede Raste.
    wheel_down(&mut app, &ctx, 3);
    let end = place(&drawn(&mut app, &ctx), "Eintrag 5").top();
    assert!((start - end - 3.0 * 68.0).abs() < 0.1, "{start} {end}");

    let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(880.0, 560.0)));
    let wheel = egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Line,
        delta: egui::vec2(0.0, 1.0),
        modifiers: egui::Modifiers::NONE,
    };
    let mut events = vec![wheel];
    let way: Vec<f32> = (0..45)
        .map(|_| {
            let input = egui::RawInput { screen_rect, events: std::mem::take(&mut events), ..Default::default() };
            place(&ctx.run(input, |ctx| app.frame(ctx, Instant::now())).shapes, "Eintrag 7").top()
        })
        .collect();
    assert!((way[44] - way[0] - 68.0).abs() < 0.1, "{way:?}");
    assert!(way.windows(2).all(|w| w[1] >= w[0] - 0.01 && w[1] - w[0] < 8.0), "gleitet ohne Sprung: {way:?}");
}

/// Dreht das Mausrad an `at` einmal um `notches` Rasten nach unten und gibt die Lage von `text` in jedem
/// Bild der nächsten Sekunde zurück.
fn wheel_way(app: &mut AegisApp, ctx: &egui::Context, at: Pos2, notches: f32, text: &str) -> Vec<f32> {
    let wheel = egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Line,
        delta: egui::vec2(0.0, -notches),
        modifiers: egui::Modifiers::NONE,
    };
    let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(880.0, 560.0)));
    let mut events = vec![egui::Event::PointerMoved(at), wheel];
    (0..60)
        .map(|_| {
            let input = egui::RawInput { screen_rect, events: std::mem::take(&mut events), ..Default::default() };
            place(&ctx.run(input, |ctx| app.frame(ctx, Instant::now())).shapes, text).top()
        })
        .collect()
}

/// Rollt ohne Sprung um `distance` nach oben: läuft sanft an, wird nie ruckartig und läuft sanft aus.
fn assert_glides(way: &[f32], distance: f32) {
    let steps: Vec<f32> = way.windows(2).map(|w| w[0] - w[1]).collect();
    let fastest = steps.iter().copied().fold(0.0, f32::max);
    assert!((way[0] - way[way.len() - 1] - distance).abs() < 0.1, "{way:?}");
    assert!(steps.iter().all(|s| *s >= -0.01) && fastest < distance / 8.0, "ohne Sprung: {steps:?}");
    assert!(steps[0] < fastest / 2.0, "läuft sanft an: {steps:?}");
}

const PAGE_MIDDLE: Pos2 = egui::pos2(400.0, 300.0);

#[test]
fn settings_roll_as_softly_as_the_entries() {
    let (mut app, ctx) = ready_to_animate("wheel-settings");
    app.nav = Nav::Settings;
    play(&mut app, &ctx, 1.0);
    let way = wheel_way(&mut app, &ctx, PAGE_MIDDLE, 1.0, "Updates");
    assert_glides(&way, 68.0);
    // Die Zeilen sind verschieden hoch, deshalb rastet hier nichts ein.
    let part = wheel_way(&mut app, &ctx, PAGE_MIDDLE, 0.25, "Updates");
    assert_glides(&part, 17.0);
}

#[test]
fn favorites_roll_softly_and_keep_their_own_place() {
    let (mut app, ctx) = ready_to_animate("wheel-favorites");
    for n in 1..=12 {
        save_entry(&mut app, &format!("Eintrag {n}"));
    }
    let mut vault = app.session.as_ref().unwrap().vault().clone();
    vault.entries.iter_mut().for_each(|e| e.favorite = true);
    assert!(app.commit(vault));
    play(&mut app, &ctx, 1.0);
    let top = place(&drawn(&mut app, &ctx), "Eintrag 5").top();
    wheel_down(&mut app, &ctx, 3);

    app.nav = Nav::Favorites;
    play(&mut app, &ctx, 1.0);
    let favorites = place(&drawn(&mut app, &ctx), "Eintrag 5").top();
    assert!((favorites - top).abs() < 0.1, "Favoriten beginnen oben, nicht dort, wo „Einträge“ steht");
    assert_glides(&wheel_way(&mut app, &ctx, PAGE_MIDDLE, 1.0, "Eintrag 5"), 68.0);

    app.nav = Nav::Entries;
    play(&mut app, &ctx, 1.0);
    let entries = place(&drawn(&mut app, &ctx), "Eintrag 5").top();
    assert!((top - entries - 3.0 * 68.0).abs() < 0.1, "„Einträge“ steht noch, wo es war");
}

#[test]
fn messages_roll_softly_and_the_page_behind_them_stays() {
    let (mut app, ctx) = ready_to_animate("wheel-messages");
    for n in 1..=9 {
        save_entry(&mut app, &format!("Eintrag {n}"));
    }
    for n in 1..=12 {
        app.warn("Kurz", format!("Meldung {n}"));
    }
    click(&mut app, &ctx, egui::pos2(798.0, 20.0)); // Ausrufezeichen in der Titelleiste
    play(&mut app, &ctx, 1.0);
    let entry = place(&drawn(&mut app, &ctx), "Eintrag 5").top();
    let over_messages = egui::pos2(700.0, 300.0);
    assert_glides(&wheel_way(&mut app, &ctx, over_messages, 1.0, "Meldung 9"), 68.0);
    assert_eq!(place(&drawn(&mut app, &ctx), "Eintrag 5").top(), entry);
}

#[test]
fn list_glides_softly_onto_whole_entries() {
    let (mut app, ctx) = ready_to_animate("settle");
    for n in 1..=9 {
        save_entry(&mut app, &format!("Eintrag {n}"));
    }
    play(&mut app, &ctx, 1.0);
    let start = place(&drawn(&mut app, &ctx), "Eintrag 5").top();
    // 45 px sind näher am zweiten Feld, 20 px näher am ersten: Es geht zum jeweils nächsten.
    for (steps, moved) in [(9, 68.0), (4, 68.0), (12, 136.0)] {
        let way = touchpad(&mut app, &ctx, steps, "Eintrag 5");
        let end = *way.last().unwrap();
        assert!((start - moved - end).abs() < 0.1, "{steps} Schritte: {way:?}");
        let jump = way.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
        assert!(jump > 0.1 && jump < 2.0, "weich statt gesprungen: {jump}");
        assert_eq!(way[0], way[3], "erst nach einer kurzen Pause");
    }
    // Danach ist Ruhe: kein ständiges Neuzeichnen.
    app.status.clear(); // „Gespeichert“ blendet nach der echten Uhr ein
    play(&mut app, &ctx, 0.1);
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(880.0, 560.0))),
        ..Default::default()
    };
    let out = ctx.run(input, |ctx| app.frame(ctx, Instant::now()));
    let delay = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
    assert!(delay >= Duration::from_secs(5), "nächstes Bild schon nach {delay:?}");
}

#[test]
fn filtered_rows_fold_away_and_come_back() {
    let (mut app, ctx) = ready_to_animate("rows");
    save_entry(&mut app, "Bank");
    save_entry(&mut app, "GitHub");
    play(&mut app, &ctx, 0.5);
    let has = |texts: &[String], text: &str| texts.iter().any(|t| t == text);
    app.open_search();
    play(&mut app, &ctx, 0.5);
    app.search = "git".into();
    play(&mut app, &ctx, 0.05);
    assert!(has(&drawn_texts(&mut app, &ctx), "Bank"), "klappt noch zu");
    click(&mut app, &ctx, egui::pos2(816.0, 125.0));
    assert!(app.editor.is_none(), "die zuklappende Zeile lässt sich nicht öffnen");
    play(&mut app, &ctx, 0.5);
    let texts = drawn_texts(&mut app, &ctx);
    assert!(has(&texts, "GitHub") && !has(&texts, "Bank"), "{texts:?}");
    app.search.clear();
    play(&mut app, &ctx, 0.5);
    assert!(has(&drawn_texts(&mut app, &ctx), "Bank"));

    // Auf einer anderen Seite steht die Liste sofort richtig da.
    app.nav = Nav::Favorites;
    assert!(!has(&drawn_texts(&mut app, &ctx), "Bank"));
}

/// Was beim Zuklappen noch getippt wird, landet nicht in den geleerten Passwortfeldern.
#[test]
fn closing_form_takes_no_more_input() {
    let (mut app, ctx) = ready_to_animate("form-close");
    app.nav = Nav::Settings;
    app.show_master_form = true;
    play(&mut app, &ctx, 0.5);
    ctx.memory_mut(|m| m.request_focus(egui::Id::new("current_master")));
    play(&mut app, &ctx, 0.05);
    type_text(&mut app, &ctx, "ab");
    assert_eq!(*app.current_master, "ab");
    app.show_master_form = false;
    app.current_master.zeroize();
    type_text(&mut app, &ctx, "cd");
    assert!(app.current_master.is_empty());
}

/// Alles, was nach dem Einschwingen im Fenster gezeichnet ist.
fn drawn(app: &mut AegisApp, ctx: &egui::Context) -> Vec<egui::epaint::ClippedShape> {
    let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(880.0, 560.0)));
    let mut shapes = Vec::new();
    for _ in 0..2 {
        let input = egui::RawInput { screen_rect, ..Default::default() };
        shapes = ctx.run(input, |ctx| app.frame(ctx, Instant::now())).shapes;
    }
    shapes
}

/// Zeile eines Textes, der genau einmal und unbeschnitten zu sehen sein muss. Anders als bei
/// [`visible_text`] zählt die ganze Zeilenhöhe, damit Texte mit und ohne Unterlängen vergleichbar sind.
fn place(shapes: &[egui::epaint::ClippedShape], text: &str) -> Rect {
    let found = shapes.iter().filter_map(|s| match &s.shape {
        egui::Shape::Text(t) if t.galley.text() == text => {
            assert!(s.clip_rect.contains_rect(t.visual_bounding_rect()), "„{text}“ ist abgeschnitten");
            Some(t.galley.rect.translate(t.pos.to_vec2()))
        }
        _ => None,
    });
    let found: Vec<Rect> = found.collect();
    let [line] = found[..] else { panic!("„{text}“ {} mal gezeichnet", found.len()) };
    line
}

#[test]
fn the_encryption_card_is_as_flat_as_its_icon() {
    let (mut app, ctx) = ready_to_draw("encryption-card");
    app.nav = Nav::Settings;
    // Höher als das echte Fenster, damit die ganze Seite ohne Scrollen zu sehen ist.
    let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(880.0, 1000.0)));
    let mut shapes = Vec::new();
    for _ in 0..2 {
        let input = egui::RawInput { screen_rect, ..Default::default() };
        shapes = ctx.run(input, |ctx| app.frame(ctx, Instant::now())).shapes;
    }
    let texts = ["Dein Tresor ist verschlüsselt", "vault.aegis · v1", "Argon2id", "XChaCha20-Poly1305"];
    let [title, file, kdf, cipher] = texts.map(|text| place(&shapes, text));
    let card = shapes.iter().find_map(|s| match &s.shape {
        egui::Shape::Rect(r) if r.fill == theme::SURFACE && r.rect.contains_rect(title) => Some(r.rect),
        _ => None,
    });
    let card = card.expect("Karte");
    assert_eq!(card.height(), 72.0, "Symbol mit 40 px und zweimal 16 px Rand");
    assert!((title.top() - card.top() - (card.bottom() - file.bottom())).abs() < 1.5, "{title:?} {file:?} {card:?}");
    for tag in [kdf, cipher] {
        assert!((tag.center().y - card.center().y).abs() < 1.0, "{tag:?} {card:?}");
        let border = tag.expand2(egui::vec2(10.0, (26.0 - tag.height()) / 2.0));
        let drawn = shapes.iter().any(|s| match &s.shape {
            egui::Shape::Rect(r) => r.rect.min.distance(border.min) < 1.0 && r.rect.max.distance(border.max) < 1.0,
            _ => false,
        });
        assert!(drawn, "Rahmen {border:?}");
    }
    // 16 px Rand der Karte und 10 px im Schild.
    assert!((card.right() - cipher.right() - 26.0).abs() < 1.0 && kdf.right() < cipher.left(), "{kdf:?} {cipher:?}");
}

/// Findet die Prüfung genau beim Klick auf „Überspringen“ ein Update, darf es nicht starten.
#[test]
fn a_late_click_on_skip_never_starts_the_update() {
    for security in [false, true] {
        let (mut app, ctx) = ready_to_draw(&format!("splash-{security}"));
        app.lock(&ctx);
        app.splash = Some(Splash { shown_at: Instant::now() });
        app.update_poll = Some(UpdatePoll::start(aegis_update::now(), false));
        let searching = drawn(&mut app, &ctx);
        let skip = place(&searching, "Überspringen");
        let mouse = |app: &mut AegisApp, pressed| {
            let (pos, button, modifiers) = (skip.center(), egui::PointerButton::Primary, egui::Modifiers::NONE);
            let events =
                vec![egui::Event::PointerMoved(pos), egui::Event::PointerButton { pos, button, pressed, modifiers }];
            frame(app, &ctx, Instant::now(), events);
        };
        mouse(&mut app, true); // gedrückt, solange noch gesucht wird

        app.update_poll = None;
        app.update_status =
            Some(UpdateStatus::Available { checked_at: 1, version: "9.9.9".parse().unwrap(), security });
        let offer = drawn(&mut app, &ctx);
        let later = place(&offer, "Später").center();
        assert!(later.distance(skip.center()) < 1.0, "„Später“ bei {later:?}, „Überspringen“ bei {skip:?}");
        let install = place(&offer, "Jetzt aktualisieren").expand2(egui::vec2(100.0, 12.0));
        assert!(!install.intersects(skip), "„Jetzt aktualisieren“ {install:?} liegt auf „Überspringen“ {skip:?}");
        // Version unter dem Schild (die in der Titelleiste steht in jeder Ansicht).
        let version = |shapes| visible_text(shapes, "v0.").iter().map(|(r, _)| r.center().y).fold(0.0, f32::max);
        assert_eq!(version(&searching), version(&offer), "Schild und Name bleiben stehen");

        mouse(&mut app, false);
        frame(&mut app, &ctx, Instant::now(), vec![]);
        // Ohne Updater endet jeder Versuch zu aktualisieren mit einer Fehlermeldung.
        assert_eq!(app.status, "", "Loslassen hat das Update gestartet");
        if app.splash.is_some() {
            click(&mut app, &ctx, skip.center());
        }
        assert!(app.splash.is_none() && app.status.is_empty());
    }
}

#[test]
fn headings_stay_in_place_when_the_page_changes() {
    let (mut app, ctx, copy) = with_copy("headings");
    let mut lock_screens = Vec::new();
    let mut note = |app: &mut AegisApp, title: &str| lock_screens.push(place(&drawn(app, &ctx), title).center());
    note(&mut app, "Tresor entsperren"); // PIN
    app.use_master = true;
    note(&mut app, "Tresor entsperren");
    let now = Instant::now();
    check_backup_at(&mut app, &ctx, &copy, (MASTER, "482915"), now);
    note(&mut app, "Dieses Backup nehmen?");
    app.close_gate(&ctx);
    pin(&mut app, &ctx, "482915");
    assert!(lock_screens.iter().all(|c| c.distance(lock_screens[0]) < 1.0), "{lock_screens:?}");

    let mut pages = Vec::new();
    for (nav, title) in [
        (Nav::Entries, "Einträge"),
        (Nav::Favorites, "Favoriten"),
        (Nav::Generator, "Passwortgenerator"),
        (Nav::Settings, "Einstellungen"),
    ] {
        app.nav = nav;
        pages.push(place(&drawn(&mut app, &ctx), title));
    }
    app.open_editor(None);
    pages.push(place(&drawn(&mut app, &ctx), "Neuer Eintrag"));
    assert!(pages.iter().all(|r| r.center().y == pages[0].center().y), "{pages:?}");
}

/// Das längste Formular samt der längsten Meldung passt ins Fenster.
#[test]
fn restore_form_leaves_room_for_the_message() {
    let (mut app, ctx, _) = with_copy("restore-room");
    app.open_restore(&ctx);
    let wrong = "Falsches Master-Passwort oder beschädigte Datei – noch 4 Versuche, dann 60 Sekunden Wartezeit";
    for text in [wrong, &AegisError::BackupDamaged.to_string()] {
        app.set_status(text, true);
        let message = place(&drawn(&mut app, &ctx), text);
        assert!(message.bottom() <= 552.0, "{message:?}");
    }
}

/// Texte auf einem Sperrbildschirm, die nicht auf der Mitte des Fensters stehen. Geprüft wird jede Zeile
/// einzeln: Ein umbrochener Absatz kann als Ganzes mittig sein, obwohl seine Zeilen links beginnen.
/// Mittige Texte haben höchstens zwei Zeilen, ohne ein einzelnes kurzes Wort am Ende.
fn off_center(app: &mut AegisApp, ctx: &egui::Context) -> Vec<String> {
    let mut off = Vec::new();
    for shape in drawn(app, ctx) {
        let egui::Shape::Text(t) = &shape.shape else { continue };
        if t.pos.y < TITLE_BAR_HEIGHT || t.galley.text().is_empty() {
            continue;
        }
        let text = t.galley.text().to_owned();
        let rect = t.visual_bounding_rect();
        assert!(rect.bottom() <= 552.0 && shape.clip_rect.contains_rect(rect), "„{text}“ ist abgeschnitten");
        if t.galley.rows.iter().any(|row| (t.pos.x + row.rect.center().x - 440.0).abs() > 3.0) {
            off.push(text);
            continue;
        }
        let widths: Vec<f32> = t.galley.rows.iter().map(|row| row.rect.width()).collect();
        assert!(widths.len() <= 2 && widths[widths.len() - 1] > widths[0] / 2.0, "„{text}“: {widths:?}");
    }
    off
}

/// Zwei Zeilen trennen sich dort, wo der Satz ohnehin eine Pause hat.
#[test]
fn lock_texts_break_after_punctuation() {
    let (mut app, ctx) = ready_to_draw("break");
    app.lock(&ctx);
    app.use_master = true;
    app.set_status("Falsches Master-Passwort – noch 4 Versuche, dann 60 Sekunden Wartezeit", true);
    let mut first_lines = Vec::new();
    for shape in drawn(&mut app, &ctx) {
        match &shape.shape {
            egui::Shape::Text(t) if t.galley.rows.len() == 2 => {
                first_lines.push(t.galley.rows[0].text().trim_end().to_owned())
            }
            _ => {}
        }
    }
    assert_eq!(first_lines, ["Dein Master-Passwort öffnet den Tresor.", "Falsches Master-Passwort – noch 4 Versuche,"]);
}

/// Alles auf den Sperrbildschirmen steht mittig unter der Überschrift. Links beginnen nur die Namen der
/// Felder und längere Texte in ihrer Karte.
#[test]
fn lock_screens_are_centered_except_for_field_labels_and_cards() {
    let wrong = "Falsches Master-Passwort oder beschädigte Datei – noch 4 Versuche, dann 60 Sekunden Wartezeit";
    let (mut first, ctx) = app("center-first");
    theme::install_fonts(&ctx);
    assert_eq!(off_center(&mut first, &ctx), ["Master-Passwort (mind. 12 Zeichen)", "Passwort bestätigen"]);
    master(&mut first, &ctx, MASTER);
    assert!(first.needs_pin());
    assert_eq!(off_center(&mut first, &ctx), ["PIN (6 bis 12 Ziffern)", "PIN bestätigen"]);

    let (mut app, ctx, copy) = with_copy("center");
    app.set_status("Falsche PIN – noch 4 Versuche, dann 60 Sekunden Wartezeit", true);
    assert_eq!(off_center(&mut app, &ctx), ["PIN"]);
    app.use_master = true;
    app.set_status(wrong, true);
    assert_eq!(off_center(&mut app, &ctx), ["Master-Passwort"]);

    app.open_restore(&ctx);
    for message in [wrong, &AegisError::BackupDamaged.to_string()] {
        app.set_status(message, true);
        assert_eq!(off_center(&mut app, &ctx), ["Master-Passwort", "PIN"]);
    }
    check_backup_at(&mut app, &ctx, &copy, (MASTER, "482915"), Instant::now());
    let card = off_center(&mut app, &ctx);
    assert!(matches!(&card[..], [stand, text] if stand.starts_with("Stand: ") && text.starts_with("Dein jetziger")));
    app.close_gate(&ctx);

    // Eine Meldung mit mehreren Zeilen steht als Ganzes links in einer Karte.
    let current = fs::read(vault_path(&app)).unwrap();
    fs::copy(&copy, vault_path(&app)).unwrap();
    pin(&mut app, &ctx, "482915");
    let refused = off_center(&mut app, &ctx);
    assert!(refused.iter().any(|t| t.contains("Letzter Stand hier")), "{refused:?}");
    fs::write(vault_path(&app), current).unwrap();

    // Ohne gemerkten Stand fragt Aegis nach, ob das der richtige Tresor ist.
    fs::remove_file(&app.files.as_ref().unwrap().state).unwrap();
    app.pin_lock = None;
    master(&mut app, &ctx, MASTER);
    assert!(matches!(app.gate, Some(Gate::Unconfirmed { .. })));
    app.set_status("Falsche PIN – noch 4 Versuche, dann 60 Sekunden Wartezeit", true);
    let card = off_center(&mut app, &ctx);
    assert!(matches!(&card[..], [stand, _, pin] if stand.starts_with("Stand: ") && pin == "PIN"), "{card:?}");
}

// ---- Meldungen ------------------------------------------------------------

/// Das Ausrufezeichen links neben „Minimieren“.
const MESSAGES_MARK: Pos2 = egui::pos2(798.0, 20.0);

/// Alle Texte mit ihrem Platz zur Zeit `now`.
fn placed_texts(app: &mut AegisApp, ctx: &egui::Context, now: Instant) -> Vec<(String, Rect)> {
    let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(880.0, 560.0)));
    let out = ctx.run(egui::RawInput { screen_rect, ..Default::default() }, |ctx| app.frame(ctx, now));
    let texts = out.shapes.iter().filter_map(|s| match &s.shape {
        egui::Shape::Text(t) => Some((t.galley.text().to_owned(), t.galley.rect.translate(t.pos.to_vec2()))),
        _ => None,
    });
    texts.collect()
}

const LONG: &str = "Einstellung konnte nicht gespeichert werden: Zugriff verweigert (os error 5)";

#[test]
fn the_line_is_short_and_the_list_shows_the_whole_message_with_its_time() {
    let (mut app, ctx) = ready_to_draw("messages-list");
    frame(&mut app, &ctx, Instant::now(), vec![]);
    app.messages.lock();
    app.warn("Einstellung nicht gespeichert", LONG);
    let texts = drawn_texts(&mut app, &ctx);
    assert!(texts.iter().any(|t| t == "Einstellung nicht gespeichert") && !texts.iter().any(|t| t == LONG));

    click(&mut app, &ctx, MESSAGES_MARK);
    assert!(app.messages.is_open());
    let texts = drawn_texts(&mut app, &ctx);
    assert!(texts.iter().any(|t| t == LONG), "{texts:?}");
    let stamp = |t: &String| t.contains(".20") && t.ends_with(" Uhr");
    assert!(texts.iter().any(stamp), "mit Datum und Uhrzeit: {texts:?}");
    assert!(!texts.iter().any(|t| t == "Einstellung nicht gespeichert"), "steht jetzt in der Liste");

    // Ein Klick daneben, die Escape-Taste und das Symbol selbst schließen sie wieder.
    click(&mut app, &ctx, EMPTY_SPOT);
    assert!(!app.messages.is_open());
    click(&mut app, &ctx, MESSAGES_MARK);
    press(&mut app, &ctx, egui::Key::Escape);
    assert!(!app.messages.is_open());
    click(&mut app, &ctx, MESSAGES_MARK);
    click(&mut app, &ctx, MESSAGES_MARK);
    assert!(!app.messages.is_open());
    assert_eq!(app.messages.texts(), [LONG], "Schließen löscht nichts");
}

#[test]
fn clear_all_empties_the_list() {
    let (mut app, ctx) = ready_to_draw("messages-clear");
    app.warn("Kurz", LONG);
    click(&mut app, &ctx, MESSAGES_MARK);
    let texts = placed_texts(&mut app, &ctx, Instant::now());
    let (_, clear) = texts.iter().find(|(t, _)| t == "Alle löschen").expect("Knopf");
    click(&mut app, &ctx, clear.center());
    assert!(!app.messages.is_open() && app.messages.texts().is_empty());
    click(&mut app, &ctx, MESSAGES_MARK);
    assert!(drawn_texts(&mut app, &ctx).iter().any(|t| t == "Keine Meldungen"));
}

#[test]
fn a_message_glides_into_the_mark() {
    let (mut app, ctx) = ready_to_animate("messages-glide");
    play(&mut app, &ctx, 0.5);
    app.messages.lock();
    app.warn("Kurz gesagt", LONG);
    let until = app.status_until;
    let line = |app: &mut AegisApp, now| {
        placed_texts(app, &ctx, now).into_iter().find(|(t, _)| t == "Kurz gesagt").map(|(_, rect)| rect)
    };
    let ms = Duration::from_millis;
    let mut last = line(&mut app, until - ms(10)).expect("steht in der Zeile");
    for k in 1..10 {
        let rect = line(&mut app, until + ms(45 * k)).expect("noch unterwegs");
        assert!(rect.width() < last.width(), "wird immer kleiner: {rect:?}");
        assert!(rect.center().distance(MESSAGES_MARK) < last.center().distance(MESSAGES_MARK), "kommt näher: {rect:?}");
        last = rect;
    }
    assert!(last.center().distance(MESSAGES_MARK) < 6.0, "{last:?}");
    assert_eq!(line(&mut app, until + ms(600)), None);
    assert_eq!(app.messages.texts(), [LONG]);
}

#[test]
fn locking_hides_the_list_at_once_and_keeps_only_important_messages() {
    let (mut app, ctx) = ready_to_animate("messages-lock");
    play(&mut app, &ctx, 0.3);
    app.messages.lock();
    app.warn("Kurz", LONG);
    app.set_status("Gespeichert", false);
    click(&mut app, &ctx, MESSAGES_MARK);
    assert!(play(&mut app, &ctx, 0.5).iter().any(|t| t == LONG));

    app.lock(&ctx);
    let hidden = |texts: Vec<String>| !texts.iter().any(|t| t == LONG || t == "Meldungen" || t == "Gespeichert");
    assert!(hidden(drawn_texts(&mut app, &ctx)), "sofort weg");
    click(&mut app, &ctx, MESSAGES_MARK);
    assert!(hidden(play(&mut app, &ctx, 0.5)), "im Sperrbildschirm gibt es das Symbol nicht");

    pin(&mut app, &ctx, "482915");
    assert!(app.session.is_some() && !app.messages.is_open());
    assert_eq!(app.messages.texts(), [LONG]);
}

#[test]
fn wrong_inputs_stay_in_the_list_after_the_next_message() {
    let (mut app, ctx) = ready("messages-wrong-pin");
    app.lock(&ctx);
    pin(&mut app, &ctx, "000000");
    pin(&mut app, &ctx, "482915");
    save_entry(&mut app, "A");
    assert_eq!(app.messages.texts(), ["Gespeichert", "Vor dem Entsperren: 1 falsche PIN"]);
}

#[test]
fn many_messages_stay_inside_the_window() {
    let (mut app, ctx) = ready_to_draw("messages-many");
    for k in 0..30 {
        app.warn("Kurz", format!("Meldung {k}: {LONG}"));
    }
    click(&mut app, &ctx, MESSAGES_MARK);
    let screen = Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(880.0, 560.0)));
    let out =
        ctx.run(egui::RawInput { screen_rect: screen, ..Default::default() }, |ctx| app.frame(ctx, Instant::now()));
    let card = out.shapes.iter().find_map(|s| match &s.shape {
        egui::Shape::Vec(shapes) => shapes.iter().find_map(|s| match s {
            egui::Shape::Rect(r) if r.rect.width() == 400.0 && r.fill == theme::SURFACE => Some(r.rect),
            _ => None,
        }),
        egui::Shape::Rect(r) if (r.rect.width() - 400.0).abs() < 3.0 && r.fill == theme::SURFACE => Some(r.rect),
        _ => None,
    });
    let card = card.expect("Karte der Liste");
    assert!(card.bottom() <= 548.0 && card.bottom() > 500.0 && card.right() <= 880.0, "{card:?}");
}

/// Trägt das Master-Passwort (und für `Show` die PIN) ein und wartet auf den Hintergrund-Job.
fn prepare(app: &mut AegisApp, ctx: &egui::Context, plan: Plan, master: &str, pin: &str) {
    prepare_at(app, ctx, plan, master, pin, Instant::now());
}

fn prepare_at(app: &mut AegisApp, ctx: &egui::Context, plan: Plan, master: &str, pin: &str, now: Instant) {
    app.extra_key.panel = Panel::Password(plan);
    *app.extra_key.master = master.into();
    *app.extra_key.pin = pin.into();
    app.prepare_extra_key(ctx, plan, now);
    settle_at(app, ctx, now);
}

/// Schaltet die Zusatznummer ein oder wechselt sie und gibt den Notfallcode zurück.
fn new_code(app: &mut AegisApp, ctx: &egui::Context, plan: Plan) -> String {
    prepare(app, ctx, plan, MASTER, "");
    let Panel::WriteDown(plan, switch) = std::mem::take(&mut app.extra_key.panel) else { panic!("{}", app.status) };
    let code = switch.code().unwrap().to_string();
    app.extra_key.panel = Panel::TypeBack(plan, switch);
    *app.extra_key.typed = code.to_lowercase();
    app.finish_extra_key(ctx);
    assert!(matches!(app.extra_key.panel, Panel::Done(_)), "{}", app.status);
    settle(app, ctx);
    code
}

/// Tresor mit Zusatznummer und dem Eintrag „Bank“, offen, samt Notfallcode.
fn with_extra_key(name: &str) -> (AegisApp, egui::Context, String) {
    let (mut app, ctx) = ready(name);
    save_entry(&mut app, "Bank");
    let code = new_code(&mut app, &ctx, Plan::TurnOn);
    (app, ctx, code)
}

#[test]
fn extra_key_is_switched_on_only_after_typing_the_code() {
    let (mut app, ctx) = ready("extra-on");
    prepare(&mut app, &ctx, Plan::TurnOn, "", "");
    assert_eq!(app.status, "Bitte das Master-Passwort eingeben");
    prepare(&mut app, &ctx, Plan::TurnOn, "falsch", "");
    assert_eq!(app.status, "Falsches Master-Passwort – noch 4 Versuche, dann 60 Sekunden Wartezeit");
    assert!(app.extra_key.master.is_empty());

    prepare(&mut app, &ctx, Plan::TurnOn, MASTER, "");
    assert_eq!(app.restore_attempts.count(), 0, "richtig: von vorn zählen");
    let Panel::WriteDown(plan, switch) = std::mem::take(&mut app.extra_key.panel) else { panic!("{}", app.status) };
    let code = switch.code().unwrap().to_string();
    app.extra_key.panel = Panel::TypeBack(plan, switch);
    let wrong = format!("{}{}", &code[..31], if code.ends_with('7') { '8' } else { '7' });
    for typed in ["", &code[..4], &wrong] {
        *app.extra_key.typed = typed.into();
        app.finish_extra_key(&ctx);
        assert_eq!(app.status, "Der Notfallcode stimmt so nicht. Bitte prüfe ihn auf Vertipper");
        assert!(matches!(app.extra_key.panel, Panel::TypeBack(..)));
        assert_eq!(app.session.as_ref().unwrap().extra_key_start(), None);
    }
    *app.extra_key.typed = code.clone();
    app.finish_extra_key(&ctx);
    assert_eq!(app.status, "Zusatznummer eingeschaltet");
    assert!(app.extra_key.typed.is_empty());
    settle(&mut app, &ctx);

    // PIN und Master-Passwort reichen auf diesem PC wie bisher.
    app.lock(&ctx);
    assert_eq!(app.code_start, None);
    pin(&mut app, &ctx, "482915");
    assert_eq!(app.session.as_ref().unwrap().extra_key_start().as_deref(), Some(&code[..4]));
    app.lock(&ctx);
    master(&mut app, &ctx, MASTER);
    assert!(app.session.is_some());
}

#[test]
fn code_can_be_shown_renewed_and_switched_off() {
    let (mut app, ctx, code) = with_extra_key("extra-manage");
    for pin in ["", "48291"] {
        prepare(&mut app, &ctx, Plan::Show, MASTER, pin);
        assert_eq!(app.status, "Eine PIN hat 6 bis 12 Ziffern");
        assert_eq!((app.restore_attempts.count(), app.pin_guard.failures()), (0, 0));
    }
    prepare(&mut app, &ctx, Plan::Show, MASTER, "000000");
    assert_eq!(app.status, "Falsche PIN – noch 4 Versuche, dann 60 Sekunden Wartezeit");
    prepare(&mut app, &ctx, Plan::Show, MASTER, "482915");
    let Panel::Code(shown) = &app.extra_key.panel else { panic!("{}", app.status) };
    assert_eq!(shown.as_str(), code);

    let renewed = new_code(&mut app, &ctx, Plan::Renew);
    assert_eq!(app.status, "Notfallcode gewechselt");
    assert_ne!(renewed, code);

    prepare(&mut app, &ctx, Plan::TurnOff, MASTER, "");
    assert_eq!(app.status, "Zusatznummer ausgeschaltet");
    assert!(matches!(app.extra_key.panel, Panel::Done(Plan::TurnOff)));
    assert!(!app.files.as_ref().unwrap().key.exists());
    app.lock(&ctx);
    pin(&mut app, &ctx, "482915");
    assert_eq!(titles(&app), ["Bank"], "die PIN gilt auch nach dem Wechsel");
}

/// Sonst gäbe „Notfallcode anzeigen“ zusätzliche Versuche, die PIN zu raten.
#[test]
fn wrong_pins_for_the_code_count_with_all_others() {
    let (mut app, ctx, _) = with_extra_key("extra-pin-shared");
    let mut now = Instant::now();
    for _ in 0..3 {
        prepare_at(&mut app, &ctx, Plan::Show, MASTER, "000000", now);
    }
    assert_eq!((app.pin_guard.failures(), app.restore_attempts.count()), (3, 0), "das Master-Passwort war richtig");
    change_pin_at(&mut app, &ctx, "000000", now);
    assert_eq!(app.status, "Aktuelle PIN ist falsch – noch 1 Versuch, dann 60 Sekunden Wartezeit");
    prepare_at(&mut app, &ctx, Plan::Show, MASTER, "000000", now);
    prepare_at(&mut app, &ctx, Plan::Show, MASTER, "482915", now);
    assert_eq!(app.status, "Nächster Versuch in 1:00", "auch die richtige PIN muss warten");
    now += Duration::from_secs(61);
    prepare_at(&mut app, &ctx, Plan::Show, MASTER, "482915", now);
    assert!(matches!(app.extra_key.panel, Panel::Code(_)), "{}", app.status);
    assert_eq!(app.pin_guard.failures(), 0);

    for _ in 0..40 {
        now += app.pin_guard.waiting(now).unwrap_or_default();
        prepare_at(&mut app, &ctx, Plan::Show, MASTER, "000000", now);
    }
    assert!(app.pin_guard.blocked() && app.pin_lock.is_none());
    prepare_at(&mut app, &ctx, Plan::Show, MASTER, "482915", now);
    assert_eq!(app.status, "Zu viele falsche PINs – bitte „PIN vergessen?“ wählen");
    // Umschalten braucht keine PIN, nur das Master-Passwort. Danach gilt auch die PIN wieder.
    new_code(&mut app, &ctx, Plan::Renew);
    assert_eq!(app.pin_guard.failures(), 0);
    app.lock(&ctx);
    pin(&mut app, &ctx, "482915");
    assert!(app.session.is_some());
}

/// Der vorbereitete Schlüssel gehört noch zum alten Master-Passwort.
#[test]
fn changing_the_master_discards_a_prepared_code() {
    let (mut app, ctx) = ready("extra-stale");
    prepare(&mut app, &ctx, Plan::TurnOn, MASTER, "");
    assert!(matches!(app.extra_key.panel, Panel::WriteDown(..)));
    change_master(&mut app, &ctx, MASTER, NEW_MASTER, Instant::now());
    assert_eq!(app.status, "Master-Passwort geändert");
    assert!(matches!(app.extra_key.panel, Panel::Closed));
}

/// Während der Wartezeit steht die Restzeit an der Stelle des Knopfs, wie in den anderen Formularen.
#[test]
fn waiting_replaces_the_button_of_the_extra_key() {
    let (mut app, ctx) = ready_to_draw("extra-wait");
    app.nav = Nav::Settings;
    let now = Instant::now();
    for _ in 0..5 {
        prepare_at(&mut app, &ctx, Plan::TurnOn, "falsch", "", now);
    }
    assert_eq!(app.extra_key_waiting(Plan::TurnOn, now), Some(Duration::from_secs(60)));
    assert_eq!(app.extra_key_waiting(Plan::Show, now), Some(Duration::from_secs(60)));
    app.restore_attempts = MasterAttempts::default();
    for _ in 0..5 {
        app.pin_guard.fail(now);
    }
    assert_eq!(app.extra_key_waiting(Plan::TurnOn, now), None, "ohne PIN keine Wartezeit der PIN");
    assert_eq!(app.extra_key_waiting(Plan::Show, now), Some(Duration::from_secs(60)));
}

/// Sperren und das Verlassen der Einstellungen lassen vom Notfallcode nichts zurück.
#[test]
fn code_is_forgotten_when_leaving_or_locking() {
    let (mut app, ctx, _) = with_extra_key("extra-forget");
    theme::install_fonts(&ctx);
    theme::apply(&ctx);
    app.nav = Nav::Settings;
    let leave: [fn(&mut AegisApp, &egui::Context); 2] = [|app, _| app.nav = Nav::Entries, |app, ctx| app.lock(ctx)];
    for leave in leave {
        prepare(&mut app, &ctx, Plan::Show, MASTER, "482915");
        assert!(matches!(app.extra_key.panel, Panel::Code(_)));
        *app.extra_key.typed = "NF6Y".into();
        frame(&mut app, &ctx, Instant::now(), vec![]);
        assert!(matches!(app.extra_key.panel, Panel::Code(_)), "in den Einstellungen bleibt er stehen");
        leave(&mut app, &ctx);
        frame(&mut app, &ctx, Instant::now(), vec![]);
        assert!(matches!(app.extra_key.panel, Panel::Closed) && app.extra_key.typed.is_empty());
        app.nav = Nav::Settings;
    }
    // Auch ein Ergebnis, das erst nach dem Sperren fertig wird, kommt nicht mehr an.
    pin(&mut app, &ctx, "482915");
    app.extra_key.panel = Panel::Password(Plan::Show);
    *app.extra_key.master = MASTER.into();
    *app.extra_key.pin = "482915".into();
    app.prepare_extra_key(&ctx, Plan::Show, Instant::now());
    app.lock(&ctx);
    settle(&mut app, &ctx);
    assert!(app.extra_key.task.is_none() && matches!(app.extra_key.panel, Panel::Closed));
}

/// Mit Vorleseprogramm vom Aufschreiben zum Abtippen: Das Feld bekommt den Fokus erst, wenn es da ist.
#[test]
fn code_field_gets_the_focus_once_it_is_shown() {
    let (mut app, ctx) = ready_to_draw("extra-focus");
    app.nav = Nav::Settings;
    prepare(&mut app, &ctx, Plan::TurnOn, MASTER, "");
    let press = |app: &mut AegisApp, name: &str| {
        frame(app, &ctx, Instant::now(), vec![]);
        let update = frame(app, &ctx, Instant::now(), vec![]).accesskit_update.unwrap();
        let target = update.nodes.iter().find(|(_, node)| node.name() == Some(name)).unwrap().0;
        let action = egui::accesskit::Action::Default;
        let request = egui::accesskit::ActionRequest { action, target, data: None };
        frame(app, &ctx, Instant::now(), vec![egui::Event::AccessKitActionRequest(request)]);
        frame(app, &ctx, Instant::now(), vec![]);
    };
    let focused = || ctx.memory(|m| m.has_focus(egui::Id::new("extra_key_code")));
    press(&mut app, "Ich habe ihn aufgeschrieben");
    assert!(matches!(app.extra_key.panel, Panel::TypeBack(..)) && focused());
    press(&mut app, "Code noch einmal zeigen");
    assert!(matches!(app.extra_key.panel, Panel::WriteDown(..)) && !focused());
    press(&mut app, "Ich habe ihn aufgeschrieben");
    assert!(focused());
}

/// Windows legt für mitlesende Programme eigene Kopien aller Texte an, die Aegis nicht löschen kann. Der
/// Notfallcode darf deshalb nirgends dabei sein.
#[test]
fn code_is_never_handed_to_other_programs() {
    let (mut app, ctx) = ready_to_draw("extra-screen-reader");
    let texts = |app: &mut AegisApp| -> String {
        let update = frame(app, &ctx, Instant::now(), vec![]).accesskit_update.unwrap();
        let nodes = update.nodes.iter().map(|(_, node)| format!("{:?} {:?}\n", node.name(), node.value()));
        nodes.collect()
    };
    let check = |texts: &str, code: &str, hint: &str| {
        for group in code.as_bytes().chunks(4).skip(1) {
            let group = std::str::from_utf8(group).unwrap();
            assert!(!texts.contains(group), "{group} steht in {texts}");
        }
        assert!(texts.contains(hint), "{hint} fehlt in {texts}");
    };
    const NOT_READ: &str = "wird aus Sicherheitsgründen nicht vorgelesen";

    app.nav = Nav::Settings;
    prepare(&mut app, &ctx, Plan::TurnOn, MASTER, "");
    let Panel::WriteDown(_, switch) = &app.extra_key.panel else { panic!("{}", app.status) };
    let code = switch.code().unwrap().to_string();
    check(&texts(&mut app), &code, NOT_READ);
    let Panel::WriteDown(plan, switch) = std::mem::take(&mut app.extra_key.panel) else { unreachable!() };
    app.extra_key.panel = Panel::TypeBack(plan, switch);
    *app.extra_key.typed = super::secret_fields::grouped_code(&code).to_string();
    check(&texts(&mut app), &code, "•••• •••• •••• ••••");
    app.finish_extra_key(&ctx);
    settle(&mut app, &ctx);
    prepare(&mut app, &ctx, Plan::Show, MASTER, "482915");
    assert!(matches!(app.extra_key.panel, Panel::Code(_)), "{}", app.status);
    check(&texts(&mut app), &code, NOT_READ);

    let files = app.files.clone().unwrap();
    drop(app);
    fs::remove_file(&files.key).unwrap();
    let mut app = app_at(Ok(files));
    *app.code = super::secret_fields::grouped_code(&code).to_string();
    check(&texts(&mut app), &code, "•••• •••• •••• ••••");
}

/// Fehlt die Nummer, darf das nie als falsches Master-Passwort zählen, auch nicht mit eingeschaltetem Löschen.
#[test]
fn missing_number_asks_for_the_code_and_never_counts_as_a_failure() {
    let (app, ctx, code) = with_extra_key("extra-lost");
    let files = app.files.clone().unwrap();
    drop(app);
    fs::remove_file(&files.key).unwrap();
    let mut app = app_at(Ok(files.clone()));
    app.persisted.delete_vault_after_failures = true;
    assert_eq!(app.code_start.as_deref(), Some(&code[..4]));
    let other = {
        let (_, _, other) = with_extra_key("extra-lost-other");
        other
    };
    let swapped = format!("{}{}", &code[1..2], &code[..1]) + &code[2..];
    for _ in 0..3 {
        for typed in ["", "ABCD", swapped.as_str(), &other] {
            *app.code = typed.into();
            master(&mut app, &ctx, MASTER);
            assert!(app.session.is_none() && app.status_error, "{typed}: {}", app.status);
            assert_eq!(app.master_attempts.count(), 0, "{typed}: {}", app.status);
        }
    }
    assert!(app.status.ends_with(&format!("Sie braucht den Code, der mit {} beginnt", &code[..4])), "{}", app.status);
    assert!(files.vault.exists());

    // Richtiger Code, falsches Passwort: ein echter Fehlversuch.
    *app.code = code.clone();
    master(&mut app, &ctx, "falsch");
    assert_eq!(app.master_attempts.count(), 1);
    master(&mut app, &ctx, MASTER);
    assert_eq!(titles(&app), ["Bank"], "{}", app.status);
    assert!(app.code.is_empty());
    app.lock(&ctx);
    app.pin_lock = None;
    assert_eq!(app.code_start, None, "die Nummer ist wieder gespeichert");
    master(&mut app, &ctx, MASTER);
    assert!(app.session.is_some());
}

/// Verschwindet die Nummer im laufenden Betrieb, zeigt der erste Versuch das Feld und kostet nichts.
#[test]
fn number_lost_while_locked_brings_up_the_field() {
    let (mut app, ctx, code) = with_extra_key("extra-late");
    app.lock(&ctx);
    app.use_master = true;
    fs::write(&app.files.as_ref().unwrap().key, "kaputt").unwrap();
    master(&mut app, &ctx, MASTER);
    assert_eq!(app.code_start.as_deref(), Some(&code[..4]));
    assert_eq!((app.master_attempts.count(), app.password.as_str()), (0, MASTER), "das Passwort bleibt stehen");
}

#[test]
fn backup_on_a_new_pc_needs_the_code() {
    let (old, _, code) = with_extra_key("extra-old-pc");
    let source = vault_path(&old);
    let (mut app, ctx) = app("extra-new-pc");
    assert_eq!(app.code_start, None);
    let now = Instant::now();
    check_backup_at(&mut app, &ctx, &source, (MASTER, "482915"), now);
    assert_eq!(app.status, format!("Bitte auch den Notfallcode eingeben, der mit {} beginnt", &code[..4]));
    *app.code = code.clone();
    app.check_backup(ctx.clone(), now);
    settle(&mut app, &ctx);
    assert!(matches!(app.gate, Some(Gate::Backup { .. })), "{}", app.status);
    assert!(app.code.is_empty());
    app.restore_backup(&ctx, now);
    settle(&mut app, &ctx);
    assert_eq!(titles(&app), ["Bank"]);
    assert_eq!(app.session.as_ref().unwrap().extra_key_start().as_deref(), Some(&code[..4]));
}

/// Ein Backup ohne Zusatznummer schaltet sie aus, wenn sie auf diesem PC fehlt. Das steht vor dem Bestätigen da.
#[test]
fn restoring_warns_before_the_number_is_lost() {
    for lost in [false, true] {
        let (mut app, ctx) = ready_to_draw("extra-restore-off");
        let copy = vault_path(&app).with_file_name("kopie.aegis");
        fs::copy(vault_path(&app), &copy).unwrap();
        new_code(&mut app, &ctx, Plan::TurnOn);
        app.lock(&ctx);
        if lost {
            fs::write(&app.files.as_ref().unwrap().key, "kaputt").unwrap();
        }
        let now = Instant::now();
        check_backup_at(&mut app, &ctx, &copy, (MASTER, "482915"), now);
        assert!(matches!(app.gate, Some(Gate::Backup { .. })), "{}", app.status);
        let texts = drawn_texts(&mut app, &ctx).join(" ").replace('\n', " ");
        assert_eq!(texts.contains("Die Zusatznummer ist danach aus"), lost, "{texts}");
        let cancel = place(&drawn(&mut app, &ctx), "Abbrechen");
        assert!(cancel.bottom() <= 552.0, "passt nicht ins Fenster: {cancel:?}");
        app.restore_backup(&ctx, now);
        settle(&mut app, &ctx);
        assert_eq!(app.session.as_ref().unwrap().extra_key_start().is_none(), lost);
    }
}

#[test]
fn vault_without_its_number_is_refused_like_an_outdated_one() {
    let (mut app, ctx) = ready("extra-downgrade");
    let plain = fs::read(vault_path(&app)).unwrap();
    new_code(&mut app, &ctx, Plan::TurnOn);
    app.lock(&ctx);
    app.pin_lock = None;
    fs::write(vault_path(&app), plain).unwrap();
    master(&mut app, &ctx, MASTER);
    assert!(app.session.is_none() && app.status.contains("ohne Zusatznummer gespeichert"), "{}", app.status);
    assert_eq!(app.master_attempts.count(), 0);
}

#[test]
fn deleting_after_failures_removes_the_number_too() {
    let (mut app, ctx, _) = with_extra_key("extra-destroy");
    app.persisted.delete_vault_after_failures = true;
    app.lock(&ctx);
    app.use_master = true;
    for _ in 0..5 {
        master(&mut app, &ctx, "falsch");
    }
    let files = app.files.clone().unwrap();
    assert!(!files.vault.exists() && !files.key.exists());
}

/// Tippt `text` in das Feld für den Notfallcode, samt Kopieren, Ausschneiden und Einfügen.
#[test]
fn code_field_groups_the_input_and_keeps_it_out_of_the_clipboard() {
    let ctx = egui::Context::default();
    let mut text = Zeroizing::new(String::new());
    let id = "test_code";
    let mut frame = |events: Vec<egui::Event>, paste: bool| {
        ctx.memory_mut(|m| m.request_focus(Id::new(id)));
        let input = egui::RawInput { events, ..Default::default() };
        let mut enter = false;
        let out = ctx.run(input, |ctx| {
            egui::CentralPanel::default()
                .show(ctx, |ui| enter = super::secret_fields::code_field(ui, true, &mut text, id, paste));
        });
        assert_eq!(out.platform_output.copied_text, "");
        (text.to_string(), enter)
    };
    let press = |key, modifiers| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers };
    frame(vec![], false);
    for c in "nf6yo".chars() {
        frame(vec![egui::Event::Text(c.into())], false);
    }
    assert_eq!(frame(vec![], false).0, "NF6Y 0");
    assert_eq!(frame(vec![egui::Event::Text("r".into())], false).0, "NF6Y 0R", "der Cursor bleibt am Ende");
    let all = press(egui::Key::A, egui::Modifiers::COMMAND);
    assert_eq!(frame(vec![all.clone(), egui::Event::Copy, egui::Event::Cut], false).0, "NF6Y 0R");
    assert_eq!(frame(vec![all.clone(), egui::Event::Paste("ABCD".into())], false).0, "NF6Y 0R");
    assert_eq!(frame(vec![all, egui::Event::Paste("abcd-efgh".into())], true).0, "ABCD EFGH");
    let (after, enter) = frame(vec![press(egui::Key::Enter, egui::Modifiers::NONE)], false);
    assert!(enter && after == "ABCD EFGH");
}

/// Wer Aegis mit einem alten Installer eingerichtet hat, verlöre die Nummer beim Deinstallieren.
#[test]
fn old_uninstaller_is_pointed_out_before_switching_the_extra_key_on() {
    let (mut app, ctx) = ready_to_draw("extra-old-uninstaller");
    app.nav = Nav::Settings;
    let old: [fn() -> bool; 2] = [|| false, || true];
    for uninstaller_is_old in old {
        app.uninstaller_is_old = uninstaller_is_old;
        texts_at(&mut app, &ctx, 1400.0);
        let button = text_center(&mut app, &ctx, "Einschalten");
        click(&mut app, &ctx, button);
        assert!(matches!(app.extra_key.panel, Panel::Password(Plan::TurnOn)));
        assert_eq!(has(&texts_at(&mut app, &ctx, 1400.0), OLD_UNINSTALLER), uninstaller_is_old());
        app.close_extra_key(&ctx);
    }
    // Nur eine Warnung: Einschalten geht trotzdem.
    new_code(&mut app, &ctx, Plan::TurnOn);
}

/// Mit v0.4.5 ließ sich die Nummer schon ohne Warnung einschalten: Sie kommt dann nach dem Master-Passwort.
#[test]
fn old_uninstaller_is_reported_while_the_extra_key_is_on() {
    let warned = |app: &AegisApp| app.messages.texts().contains(&OLD_UNINSTALLER);
    let (app, ctx, _) = with_extra_key("extra-old-uninstaller-on");
    let files = app.files.clone();
    drop(app);
    let mut app = app_at(files);
    app.uninstaller_is_old = || true;
    master(&mut app, &ctx, MASTER);
    assert!(app.session.is_some() && warned(&app));
    // Wer die Meldung gelöscht hat, bekommt sie nicht bei jeder PIN wieder.
    app.messages = Messages::default();
    app.lock(&ctx);
    pin(&mut app, &ctx, "482915");
    assert!(app.session.is_some() && !warned(&app));
    // Inzwischen vom Updater erneuert.
    app.uninstaller_is_old = || false;
    app.lock(&ctx);
    master(&mut app, &ctx, MASTER);
    assert!(app.session.is_some() && !warned(&app));

    let (mut app, ctx) = ready("extra-old-uninstaller-off");
    app.uninstaller_is_old = || true;
    app.lock(&ctx);
    master(&mut app, &ctx, MASTER);
    assert!(app.session.is_some() && !warned(&app), "ohne Zusatznummer geht nichts verloren");
}
