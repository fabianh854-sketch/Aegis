//! Ablauftests: treiben die App wie die Bildschirme, mit echtem Tresor im Temp-Ordner.

use std::fs;

use eframe::egui::Pos2;

use super::*;

const MASTER: &str = "Test-Master-2026!";

fn app(name: &str) -> (AegisApp, egui::Context) {
    let dir = std::env::temp_dir().join(format!("aegis-app-flow-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    (app_at(Ok(dir.join("vault.aegis"))), egui::Context::default())
}

/// Frisch gestartete App für diesen Tresor, mit schnellem Argon2.
fn app_at(path: Result<PathBuf, String>) -> AegisApp {
    let kdf = KdfParams { m_cost: 8, t_cost: 1, p_cost: 1 };
    let mut app = AegisApp { path, kdf, ..AegisApp::default() };
    app.load_master_attempts();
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
        if app.pending.is_none() && app.pin_wrap.is_none() {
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
    let first = app.path.as_ref().is_ok_and(|p| !p.exists());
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
    app.save_pin(ctx, current.is_some());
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
    app.save_pin(&ctx, false);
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
    let path = app.path.clone();
    let now = Instant::now();
    master_at(&mut app, &ctx, "falsch", now);
    assert_eq!(app.status, "Falsches Master-Passwort – noch 4 Versuche, dann 60 Sekunden Wartezeit");
    assert!(app.password.is_empty(), "ein zweites Enter darf keinen Versuch verbrauchen");
    for _ in 0..4 {
        master_at(&mut app, &ctx, "falsch", now);
    }
    assert_eq!(app.status, "5 falsche Master-Passwörter");

    let mut app = app_at(path);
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
    fs::remove_file(app.path.as_ref().unwrap()).unwrap();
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
    assert!(app.path.as_ref().unwrap().exists());
}

#[test]
fn fifth_wrong_master_deletes_the_vault_when_switched_on() {
    let (mut app, ctx) = ready("delete");
    let path = app.path.clone().unwrap();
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
    let mut app = app_at(app.path.clone());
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
    let path = app.path.clone().unwrap();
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
    set_pin(&mut app, &ctx, Some("111222"), "739164");
    assert_eq!(app.status, "Aktuelle PIN ist falsch");
    assert!(app.current_pin.is_empty());

    set_pin(&mut app, &ctx, Some("482915"), "739164");
    assert_eq!(app.status, "PIN geändert");
    assert_eq!(app.session.as_ref().unwrap().vault().pin.as_deref(), Some("739164"));

    app.lock(&ctx);
    pin(&mut app, &ctx, "482915");
    assert!(app.session.is_none(), "alte PIN gilt nicht mehr");
    pin(&mut app, &ctx, "739164");
    assert!(app.session.is_some(), "neue PIN entsperrt");
}

#[test]
fn restart_always_asks_for_master_and_keeps_pin() {
    let (app, ctx) = ready("restart");
    let path = app.path.clone();
    drop(app);
    // „Neustart“: neue App, gleicher Tresor.
    let mut app = app_at(path);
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
    *app.current_master = MASTER.into();
    *app.new_master = "Neues-Master-2026!".into();
    *app.new_master_confirm = "Neues-Master-2026!".into();
    app.change_master(&ctx);
    settle(&mut app, &ctx);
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
    ctx.run(input, |ctx| app.frame(ctx, now)).platform_output
}

/// Offener Tresor mit Schriften, bereit zum Zeichnen.
fn ready_to_draw(name: &str) -> (AegisApp, egui::Context) {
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
