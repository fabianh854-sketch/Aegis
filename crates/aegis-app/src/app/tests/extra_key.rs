//! Zusatznummer und Notfallcode.

use eframe::egui::Id;
use zeroize::Zeroizing;

use super::*;
use crate::app::extra_key::{Panel, Plan, OLD_UNINSTALLER};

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

/// Drückt einen Knopf wie ein Vorleseprogramm, auch wenn er gerade unter dem Fensterrand liegt.
fn press_button(app: &mut AegisApp, ctx: &egui::Context, name: &str) {
    frame(app, ctx, Instant::now(), vec![]);
    let update = frame(app, ctx, Instant::now(), vec![]).accesskit_update.unwrap();
    let target_node = update.nodes.iter().find(|(_, node)| node.label() == Some(name)).unwrap().0;
    let action = egui::accesskit::Action::Click;
    let request = egui::accesskit::ActionRequest { action, target_tree: update.tree_id, target_node, data: None };
    frame(app, ctx, Instant::now(), vec![egui::Event::AccessKitActionRequest(request)]);
    frame(app, ctx, Instant::now(), vec![]);
}

/// Schaltet die Zusatznummer ein oder wechselt sie und gibt den Notfallcode zurück.
fn new_code(app: &mut AegisApp, ctx: &egui::Context, plan: Plan) -> String {
    prepare(app, ctx, plan, MASTER, "");
    let Panel::WriteDown(plan, switch) = std::mem::take(&mut app.extra_key.panel) else {
        panic!("{}", app.status.text)
    };
    let code = switch.code().unwrap().to_string();
    app.extra_key.panel = Panel::TypeBack(plan, switch);
    *app.extra_key.typed = code.to_lowercase();
    app.finish_extra_key(ctx);
    assert!(matches!(app.extra_key.panel, Panel::Done(_)), "{}", app.status.text);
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
    assert_eq!(app.status.text, "Bitte das Master-Passwort eingeben");
    prepare(&mut app, &ctx, Plan::TurnOn, "falsch", "");
    assert_eq!(app.status.text, "Falsches Master-Passwort – noch 4 Versuche, dann 60 Sekunden Wartezeit");
    assert!(app.extra_key.master.is_empty());

    prepare(&mut app, &ctx, Plan::TurnOn, MASTER, "");
    assert_eq!(app.restore_attempts.count(), 0, "richtig: von vorn zählen");
    let Panel::WriteDown(plan, switch) = std::mem::take(&mut app.extra_key.panel) else {
        panic!("{}", app.status.text)
    };
    let code = switch.code().unwrap().to_string();
    app.extra_key.panel = Panel::TypeBack(plan, switch);
    let wrong = format!("{}{}", &code[..31], if code.ends_with('7') { '8' } else { '7' });
    for typed in ["", &code[..4], &wrong] {
        *app.extra_key.typed = typed.into();
        app.finish_extra_key(&ctx);
        assert_eq!(app.status.text, "Der Notfallcode stimmt so nicht. Bitte prüfe ihn auf Vertipper");
        assert!(matches!(app.extra_key.panel, Panel::TypeBack(..)));
        assert_eq!(app.session.as_ref().unwrap().extra_key_start(), None);
    }
    *app.extra_key.typed = code.clone();
    app.finish_extra_key(&ctx);
    assert_eq!(app.status.text, "Zusatznummer eingeschaltet");
    assert!(app.extra_key.typed.is_empty());
    settle(&mut app, &ctx);

    // PIN und Master-Passwort reichen auf diesem PC wie bisher.
    app.lock(&ctx);
    assert_eq!(app.unlock_form.code_start, None);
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
        assert_eq!(app.status.text, "Eine PIN hat 6 bis 12 Ziffern");
        assert_eq!((app.restore_attempts.count(), app.pin_guard.failures()), (0, 0));
    }
    prepare(&mut app, &ctx, Plan::Show, MASTER, "000000");
    assert_eq!(app.status.text, "Falsche PIN – noch 4 Versuche, dann 60 Sekunden Wartezeit");
    prepare(&mut app, &ctx, Plan::Show, MASTER, "482915");
    let Panel::Code(shown) = &app.extra_key.panel else { panic!("{}", app.status.text) };
    assert_eq!(shown.as_str(), code);

    let renewed = new_code(&mut app, &ctx, Plan::Renew);
    assert_eq!(app.status.text, "Notfallcode gewechselt");
    assert_ne!(renewed, code);

    prepare(&mut app, &ctx, Plan::TurnOff, MASTER, "");
    assert_eq!(app.status.text, "Zusatznummer ausgeschaltet");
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
    assert_eq!(app.status.text, "Aktuelle PIN ist falsch – noch 1 Versuch, dann 60 Sekunden Wartezeit");
    prepare_at(&mut app, &ctx, Plan::Show, MASTER, "000000", now);
    prepare_at(&mut app, &ctx, Plan::Show, MASTER, "482915", now);
    assert_eq!(app.status.text, "Nächster Versuch in 1:00", "auch die richtige PIN muss warten");
    now += Duration::from_secs(61);
    prepare_at(&mut app, &ctx, Plan::Show, MASTER, "482915", now);
    assert!(matches!(app.extra_key.panel, Panel::Code(_)), "{}", app.status.text);
    assert_eq!(app.pin_guard.failures(), 0);

    for _ in 0..40 {
        now += app.pin_guard.waiting(now).unwrap_or_default();
        prepare_at(&mut app, &ctx, Plan::Show, MASTER, "000000", now);
    }
    assert!(app.pin_guard.blocked() && app.pin_lock.is_none());
    prepare_at(&mut app, &ctx, Plan::Show, MASTER, "482915", now);
    assert_eq!(app.status.text, "Zu viele falsche PINs – bitte „PIN vergessen?“ wählen");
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
    assert_eq!(app.status.text, "Master-Passwort geändert");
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
    let focused = || ctx.memory(|m| m.has_focus(egui::Id::unique("extra_key_code")));
    press_button(&mut app, &ctx, "Ich habe ihn aufgeschrieben");
    assert!(matches!(app.extra_key.panel, Panel::TypeBack(..)) && focused());
    press_button(&mut app, &ctx, "Code noch einmal zeigen");
    assert!(matches!(app.extra_key.panel, Panel::WriteDown(..)) && !focused());
    press_button(&mut app, &ctx, "Ich habe ihn aufgeschrieben");
    assert!(focused());
}

/// Dasselbe mit der Maus: Der Klick, der ein Feld zeigt, darf ihm den Fokus nicht gleich wieder nehmen.
#[test]
fn a_click_that_shows_a_field_leaves_it_the_focus() {
    let (mut app, ctx) = ready_to_draw("click-focus");
    set_pin(&mut app, &ctx, None, "482915");
    app.nav = Nav::Settings;
    app.extra_key.panel = Panel::Password(Plan::TurnOn);
    play(&mut app, &ctx, 0.5);
    prepare(&mut app, &ctx, Plan::TurnOn, MASTER, "482915");
    play(&mut app, &ctx, 1.0); // die höhere Karte rollt ins Bild
    let written = text_center(&mut app, &ctx, "Ich habe ihn aufgeschrieben");
    click(&mut app, &ctx, written);
    type_text(&mut app, &ctx, "7");
    assert_eq!(app.extra_key.typed.as_str(), "7");

    app.lock(&ctx);
    app.unlock_form.use_master = true; // „PIN vergessen?“
    let back = text_center(&mut app, &ctx, "Zurück zur PIN-Eingabe");
    click(&mut app, &ctx, back);
    type_text(&mut app, &ctx, "4");
    assert_eq!(app.unlock_form.pin.as_str(), "4");
}

/// Windows legt für mitlesende Programme eigene Kopien aller Texte an, die Aegis nicht löschen kann. Der
/// Notfallcode darf deshalb nirgends dabei sein.
#[test]
fn code_is_never_handed_to_other_programs() {
    let (mut app, ctx) = ready_to_draw("extra-screen-reader");
    let texts = |app: &mut AegisApp| -> String {
        let update = frame(app, &ctx, Instant::now(), vec![]).accesskit_update.unwrap();
        let nodes = update.nodes.iter().map(|(_, node)| format!("{:?} {:?}\n", node.label(), node.value()));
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
    let Panel::WriteDown(_, switch) = &app.extra_key.panel else { panic!("{}", app.status.text) };
    let code = switch.code().unwrap().to_string();
    check(&texts(&mut app), &code, NOT_READ);
    let Panel::WriteDown(plan, switch) = std::mem::take(&mut app.extra_key.panel) else { unreachable!() };
    app.extra_key.panel = Panel::TypeBack(plan, switch);
    *app.extra_key.typed = super::secret_fields::grouped_code(&code).to_string();
    check(&texts(&mut app), &code, "•••• •••• •••• ••••");
    app.finish_extra_key(&ctx);
    settle(&mut app, &ctx);
    prepare(&mut app, &ctx, Plan::Show, MASTER, "482915");
    assert!(matches!(app.extra_key.panel, Panel::Code(_)), "{}", app.status.text);
    check(&texts(&mut app), &code, NOT_READ);

    let files = app.files.clone().unwrap();
    drop(app);
    fs::remove_file(&files.key).unwrap();
    let mut app = app_at(Ok(files));
    *app.unlock_form.code = super::secret_fields::grouped_code(&code).to_string();
    check(&texts(&mut app), &code, "•••• •••• •••• ••••");
}

#[test]
fn other_programs_cannot_write_into_a_field() {
    use egui::accesskit::{Action, ActionData, ActionRequest, TreeId};
    let (mut app, ctx) = app("extra-foreign-text");
    let request = |action, data| {
        egui::Event::AccessKitActionRequest(ActionRequest {
            action,
            target_tree: TreeId::ROOT,
            target_node: Id::unique("unlock_password").accesskit_id(),
            data,
        })
    };
    let write = request(Action::SetValue, Some(ActionData::Value("fremd".into())));
    frame(&mut app, &ctx, Instant::now(), vec![write.clone()]);
    assert_eq!(*app.unlock_form.password, "fremd", "ohne den Filter nimmt egui den Text an");

    // Vorleseprogramme dürfen weiter klicken und den Fokus setzen.
    let focus = request(Action::Focus, None);
    let insert = request(Action::ReplaceSelectedText, Some(ActionData::Value("fremd".into())));
    let mut input = egui::RawInput { events: vec![write, focus.clone(), insert], ..Default::default() };
    eframe::App::raw_input_hook(&mut app, &ctx, &mut input);
    assert_eq!(input.events, [focus]);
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
    assert_eq!(app.unlock_form.code_start.as_deref(), Some(&code[..4]));
    let other = {
        let (_, _, other) = with_extra_key("extra-lost-other");
        other
    };
    // Zwei verschiedene Nachbarn vertauschen; zwei gleiche ergäben wieder den richtigen Code.
    let at = code.as_bytes().windows(2).position(|pair| pair[0] != pair[1]).unwrap();
    let swapped = format!("{}{}{}{}", &code[..at], &code[at + 1..at + 2], &code[at..at + 1], &code[at + 2..]);
    for _ in 0..3 {
        for typed in ["", "ABCD", swapped.as_str(), &other] {
            *app.unlock_form.code = typed.into();
            master(&mut app, &ctx, MASTER);
            assert!(app.session.is_none() && app.status.error, "{typed}: {}", app.status.text);
            assert_eq!(app.master_attempts.count(), 0, "{typed}: {}", app.status.text);
        }
    }
    assert!(
        app.status.text.ends_with(&format!("Sie braucht den Code, der mit {} beginnt", &code[..4])),
        "{}",
        app.status.text
    );
    assert!(files.vault.exists());

    // Richtiger Code, falsches Passwort: ein echter Fehlversuch.
    *app.unlock_form.code = code.clone();
    master(&mut app, &ctx, "falsch");
    assert_eq!(app.master_attempts.count(), 1);
    master(&mut app, &ctx, MASTER);
    assert_eq!(titles(&app), ["Bank"], "{}", app.status.text);
    assert!(app.unlock_form.code.is_empty());
    app.lock(&ctx);
    app.pin_lock = None;
    assert_eq!(app.unlock_form.code_start, None, "die Nummer ist wieder gespeichert");
    master(&mut app, &ctx, MASTER);
    assert!(app.session.is_some());
}

/// Verschwindet die Nummer im laufenden Betrieb, zeigt der erste Versuch das Feld und kostet nichts.
#[test]
fn number_lost_while_locked_brings_up_the_field() {
    let (mut app, ctx, code) = with_extra_key("extra-late");
    app.lock(&ctx);
    app.unlock_form.use_master = true;
    fs::write(&app.files.as_ref().unwrap().key, "kaputt").unwrap();
    master(&mut app, &ctx, MASTER);
    assert_eq!(app.unlock_form.code_start.as_deref(), Some(&code[..4]));
    assert_eq!(
        (app.master_attempts.count(), app.unlock_form.password.as_str()),
        (0, MASTER),
        "das Passwort bleibt stehen"
    );
}

#[test]
fn backup_on_a_new_pc_needs_the_code() {
    let (old, _, code) = with_extra_key("extra-old-pc");
    let source = vault_path(&old);
    let (mut app, ctx) = app("extra-new-pc");
    assert_eq!(app.unlock_form.code_start, None);
    let now = Instant::now();
    check_backup_at(&mut app, &ctx, &source, (MASTER, "482915"), now);
    assert_eq!(app.status.text, format!("Bitte auch den Notfallcode eingeben, der mit {} beginnt", &code[..4]));
    *app.unlock_form.code = code.clone();
    app.check_backup(ctx.clone(), now);
    settle(&mut app, &ctx);
    assert!(matches!(app.gate, Some(Gate::Backup { .. })), "{}", app.status.text);
    assert!(app.unlock_form.code.is_empty());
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
        assert!(matches!(app.gate, Some(Gate::Backup { .. })), "{}", app.status.text);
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
    assert!(app.session.is_none() && app.status.text.contains("ohne Zusatznummer gespeichert"), "{}", app.status.text);
    assert_eq!(app.master_attempts.count(), 0);
}

#[test]
fn deleting_after_failures_removes_the_number_too() {
    let (mut app, ctx, _) = with_extra_key("extra-destroy");
    app.persisted.delete_vault_after_failures = true;
    app.lock(&ctx);
    app.unlock_form.use_master = true;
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
        ctx.memory_mut(|m| m.request_focus(Id::unique(id)));
        let input = egui::RawInput { events, ..Default::default() };
        let mut enter = false;
        let out = run_ui(&ctx, input, |ui| {
            egui::CentralPanel::default()
                .show(ui, |ui| enter = super::secret_fields::code_field(ui, true, &mut text, id, paste));
        });
        assert_eq!(unprotected_copy(&out.platform_output), None);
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
        press_button(&mut app, &ctx, "Einschalten");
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
