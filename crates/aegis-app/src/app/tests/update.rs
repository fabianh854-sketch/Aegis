//! Update-Symbol, Update-Karte und Startbildschirm.

use aegis_update::UpdateStatus;

use super::*;
use crate::app::{
    status::{ERROR_VISIBLE_FOR, STATUS_VISIBLE_FOR},
    update_check::{Download, UpdatePoll},
};

/// Mitte des Update-Symbols, eingeklappt über „Sperren“ und im Sperrbildschirm unten links.
const UPDATE_SYMBOL: Pos2 = egui::pos2(28.0, 468.0);
const UPDATE_SYMBOL_LOCKED: Pos2 = egui::pos2(28.0, 514.0);
/// Höhe seiner Zeile in der aufgeklappten Seitenleiste, deren Zeilen enger stehen.
const UPDATE_ROW_OPEN_Y: f32 = 476.0;

#[test]
fn update_check_is_announced_only_once() {
    let (mut app, ctx) = ready_to_draw("update-once");
    let count = |texts: &[String], text: &str| texts.iter().filter(|t| *t == text).count();
    let search = |app: &mut AegisApp| {
        app.set_status(updates::CHECKING_NOTICE, false);
        app.updates.poll = Some(UpdatePoll::start(1, true, running()));
    };

    // Wie der Klick auf „Jetzt suchen“: Das Symbol dreht sich nur, der Text steht in der Titelleiste.
    search(&mut app);
    let texts = drawn_texts(&mut app, &ctx);
    assert_eq!(count(&texts, updates::CHECKING_NOTICE), 1, "{texts:?}");
    app.finish_check(UpdateStatus::None { checked_at: 1 }, true);
    let texts = drawn_texts(&mut app, &ctx);
    assert_eq!(count(&texts, updates::NO_UPDATE_NOTICE), 1, "{texts:?}");
    assert!(!app.updates.open, "die Antwort steht schon da");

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
        app.updates.open = false;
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
    assert!(app.status.text.is_empty(), "beim Formular steht nichts");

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
        assert!(app.status.error_at.is_none(), "das Passwortfeld wackelt nur nach einer falschen Eingabe");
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
    app.status.text.clear();

    click(&mut app, &ctx, UPDATE_SYMBOL);
    let texts = drawn_texts(&mut app, &ctx);
    assert!(has(&texts, "Update verfügbar") && has(&texts, "v9.9.9"), "{texts:?}");
    assert!(app.status.text.is_empty() && app.session.is_some(), "der Klick auf das Symbol installiert nichts");

    // „Später“ schließt die Karte, das Update bleibt über das Symbol erreichbar.
    let later = text_center(&mut app, &ctx, "Später");
    click(&mut app, &ctx, later);
    assert!(app.updates.dismissed && !app.updates.open);
    click(&mut app, &ctx, UPDATE_SYMBOL);
    assert!(!has(&drawn_texts(&mut app, &ctx), "Später"));

    // Der Test hat keinen Updater: Der Versuch, ihn zu starten, zeigt sich an der Meldung.
    let install = text_center(&mut app, &ctx, "Jetzt aktualisieren");
    click(&mut app, &ctx, install);
    assert!(app.status.text.starts_with("Updater konnte nicht gestartet werden"), "{}", app.status.text);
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
        assert!(!app.updates.open);
    }
}

/// Findet die Prüfung genau beim Klick auf „Überspringen“ ein Update, darf es nicht starten.
#[test]
fn a_late_click_on_skip_never_starts_the_update() {
    for security in [false, true] {
        let (mut app, ctx) = ready_to_draw(&format!("splash-{security}"));
        app.lock(&ctx);
        app.updates.splash = Some(Splash { shown_at: Instant::now() });
        app.updates.poll = Some(UpdatePoll::start(aegis_update::now(), false, running()));
        let searching = drawn(&mut app, &ctx);
        let skip = place(&searching, "Überspringen");
        let mouse = |app: &mut AegisApp, pressed| {
            let (pos, button, modifiers) = (skip.center(), egui::PointerButton::Primary, egui::Modifiers::NONE);
            let events =
                vec![egui::Event::PointerMoved(pos), egui::Event::PointerButton { pos, button, pressed, modifiers }];
            frame(app, &ctx, Instant::now(), events);
        };
        mouse(&mut app, true); // gedrückt, solange noch gesucht wird

        app.updates.poll = None;
        app.updates.status =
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
        assert_eq!(app.status.text, "", "Loslassen hat das Update gestartet");
        if app.updates.splash.is_some() {
            click(&mut app, &ctx, skip.center());
        }
        assert!(app.updates.splash.is_none() && app.status.text.is_empty());
    }
}

/// Ein Updater, der noch arbeitet.
fn running() -> updates::Finished {
    Box::new(|| None)
}

const NOT_STARTED: &str = "Updater konnte nicht gestartet werden";

/// Offener Tresor, in dem v9.9.9 gerade lädt. Der Updater endet, sobald in der Zelle ein Ergebnis steht.
/// Weil es keinen echten gibt, zeigt sich ein Neustart an der Meldung [`NOT_STARTED`].
fn downloading(name: &str) -> (AegisApp, egui::Context, std::rc::Rc<std::cell::Cell<Option<bool>>>) {
    let (mut app, ctx) = ready_to_draw(name);
    let version = "9.9.9".parse().unwrap();
    app.finish_check(UpdateStatus::Available { checked_at: 1, version, security: false }, false);
    app.status.text.clear();
    let result = std::rc::Rc::new(std::cell::Cell::new(None));
    let probe = result.clone();
    app.updates.download = Some(Download::start("9.9.9".into(), Box::new(move || probe.get())));
    (app, ctx, result)
}

/// Der Durchlauf so viele Sekunden später, in dem der Updater wieder gefragt wird.
fn later(app: &mut AegisApp, ctx: &egui::Context, secs: u64) {
    frame(app, ctx, Instant::now() + Duration::from_secs(secs), vec![]);
}

#[test]
fn aegis_stays_usable_while_an_update_loads() {
    let (mut app, ctx, result) = downloading("load-usable");
    click(&mut app, &ctx, UPDATE_SYMBOL);
    let texts = drawn_texts(&mut app, &ctx);
    assert!(has(&texts, "Update wird geladen…") && !has(&texts, "Jetzt aktualisieren"), "{texts:?}");
    press(&mut app, &ctx, egui::Key::Escape);
    save_entry(&mut app, "Beim Laden angelegt");
    drawn_texts(&mut app, &ctx);

    // Die Karte ist zu: Fertig geladen reißt niemanden aus der Arbeit.
    result.set(Some(true));
    later(&mut app, &ctx, 2);
    assert!(app.session.is_some());
    assert_eq!(app.status.short, "Update geladen");
    app.status.text.clear();

    // Neu gestartet wird erst auf Klick.
    app.editor = None;
    click(&mut app, &ctx, UPDATE_SYMBOL);
    assert!(app.session.is_some());
    let restart = text_center(&mut app, &ctx, "Jetzt neu starten");
    click(&mut app, &ctx, restart);
    assert!(app.status.text.starts_with(NOT_STARTED), "{}", app.status.text);
}

#[test]
fn whoever_waits_at_the_open_card_needs_no_second_click() {
    let (mut app, ctx, result) = downloading("load-wait");
    click(&mut app, &ctx, UPDATE_SYMBOL);
    later(&mut app, &ctx, 1);
    assert_eq!(app.status.text, "", "lädt noch");
    result.set(Some(true));
    later(&mut app, &ctx, 2);
    assert!(app.status.text.starts_with(NOT_STARTED), "{}", app.status.text);
}

#[test]
fn a_loading_update_survives_locking_without_restarting() {
    let (mut app, ctx, result) = downloading("load-lock");
    click(&mut app, &ctx, UPDATE_SYMBOL);
    app.lock(&ctx);
    result.set(Some(true));
    later(&mut app, &ctx, 2);
    assert_eq!(app.status.text, "", "mitten in der Passworteingabe startet nichts neu");
    click(&mut app, &ctx, UPDATE_SYMBOL_LOCKED);
    assert!(has(&drawn_texts(&mut app, &ctx), "Jetzt neu starten"));
}

#[test]
fn the_start_screen_waits_for_the_update_or_lets_you_in() {
    for wait in [true, false] {
        let (mut app, ctx, result) = downloading(&format!("load-splash-{wait}"));
        app.lock(&ctx);
        app.updates.splash = Some(Splash { shown_at: Instant::now() });
        let shapes = drawn(&mut app, &ctx);
        place(&shapes, "Update wird geladen…");
        assert!(visible_text(&shapes, "Jetzt aktualisieren").is_empty());
        if !wait {
            click(&mut app, &ctx, place(&shapes, "Weiter zu Aegis").center());
            assert!(app.updates.splash.is_none());
        }
        result.set(Some(true));
        later(&mut app, &ctx, 2);
        assert_eq!(app.status.text.starts_with(NOT_STARTED), wait, "{}", app.status.text);
    }
}

#[test]
fn a_failed_download_says_why_and_can_be_repeated() {
    let (mut app, ctx, _) = downloading("load-failed");
    app.updates.splash = Some(Splash { shown_at: Instant::now() });
    let message = "Netzwerkfehler: Verbindung abgebrochen (curl-Code 18)".to_string();
    app.download_failed(Some(UpdateStatus::Error { checked_at: 1, message: message.clone(), during_install: true }));
    assert!(app.updates.download.is_none() && app.updates.splash.is_none());
    click(&mut app, &ctx, UPDATE_SYMBOL);
    assert!(has(&drawn_texts(&mut app, &ctx), &message));
    assert!(app.messages.texts().iter().any(|t| t.contains(&message)));
    let read = text_center(&mut app, &ctx, "Verstanden");
    click(&mut app, &ctx, read);
    click(&mut app, &ctx, UPDATE_SYMBOL);
    assert!(has(&drawn_texts(&mut app, &ctx), "Jetzt aktualisieren"));

    // Beim Laden stellte sich heraus, dass es kein Update mehr gibt.
    let (mut app, _, _) = downloading("load-gone");
    app.download_failed(Some(UpdateStatus::NotInstalled { found: Box::new(UpdateStatus::None { checked_at: 1 }) }));
    assert_eq!(app.updates.status, Some(UpdateStatus::None { checked_at: 1 }));
    // Abgestürzt, ohne etwas zu melden.
    let (mut app, _, _) = downloading("load-crash");
    app.download_failed(None);
    assert!(app.updates.install_failure.is_some());
}

#[test]
fn a_slow_check_is_awaited_until_the_updater_ends() {
    let (mut app, ctx) = ready_to_draw("slow-check");
    let start = Instant::now();
    let done = std::rc::Rc::new(std::cell::Cell::new(None));
    let probe = done.clone();
    app.updates.poll = Some(UpdatePoll::start(u64::MAX, true, Box::new(move || probe.get())));
    app.poll_update_status(&ctx, start + Duration::from_secs(5 * 60));
    assert!(app.updates.poll.is_some(), "bei langsamem Netz dauert es länger");
    done.set(Some(true));
    app.poll_update_status(&ctx, start + Duration::from_secs(5 * 60 + 1));
    assert!(app.updates.poll.is_none());
    assert_eq!(app.status.text, updates::CHECK_TIMEOUT_NOTICE);
}

#[test]
fn the_open_sidebar_describes_the_update_symbol() {
    let (mut app, ctx) = ready_to_draw("update-label");
    let version = || "9.9.9".parse().unwrap();
    // Alles links vom Inhalt, was auf der Höhe des Symbols steht.
    let row = |app: &mut AegisApp| {
        let texts = placed_texts(app, &ctx, Instant::now()).into_iter();
        let in_row = |y: f32| (y - UPDATE_SYMBOL.y).abs() < 2.0 || (y - UPDATE_ROW_OPEN_Y).abs() < 2.0;
        let row = texts.filter(|(_, r)| r.left() < 220.0 && in_row(r.center().y));
        row.collect::<Vec<_>>()
    };
    assert_eq!(row(&mut app), [], "eingeklappt nur das Symbol");
    app.sidebar_open = true;
    // Der Text steht ganz in der Zeile, nichts wird abgeschnitten.
    let shows = |app: &mut AegisApp, label: &str| {
        let found = row(app);
        let [(text, rect)] = &found[..] else { panic!("{label}: {found:?}") };
        assert_eq!(text, label);
        assert!(rect.right() <= 206.0, "{label} ist zu lang: {rect:?}");
    };
    shows(&mut app, "Stand unbekannt");
    for (status, label) in [
        (UpdateStatus::None { checked_at: 1 }, "Aegis ist aktuell"),
        (UpdateStatus::Available { checked_at: 1, version: version(), security: false }, "Update verfügbar"),
        (UpdateStatus::Available { checked_at: 1, version: version(), security: true }, "Sicherheitsupdate"),
        (UpdateStatus::Unconfirmed { checked_at: 1 }, "Nicht bestätigt"),
        (UpdateStatus::Rejected { checked_at: 1, version: version(), reason: "x".into() }, "Nicht verifiziert"),
        (UpdateStatus::Error { checked_at: 1, message: "x".into(), during_install: false }, "Prüfung fehlgeschlagen"),
    ] {
        app.finish_check(status, false);
        shows(&mut app, label);
    }

    app.updates.install_failure = Some("x".into());
    shows(&mut app, "Update fehlgeschlagen");
    app.updates.install_failure = None;
    app.finish_check(UpdateStatus::None { checked_at: 1 }, false);
    app.updates.poll = Some(UpdatePoll::start(1, true, running()));
    shows(&mut app, updates::CHECKING_NOTICE);
    app.updates.poll = None;
    let mut download = Download::start("9.9.9".into(), Box::new(|| None));
    app.updates.download = Some(Download::start("9.9.9".into(), Box::new(|| None)));
    shows(&mut app, updates::LOADING);
    download.loaded();
    app.updates.download = Some(download);
    shows(&mut app, updates::LOADED);

    // Auch ein Klick auf den Text öffnet die Karte.
    app.status.text.clear();
    click(&mut app, &ctx, egui::pos2(150.0, UPDATE_ROW_OPEN_Y));
    assert!(app.updates.open);
}
