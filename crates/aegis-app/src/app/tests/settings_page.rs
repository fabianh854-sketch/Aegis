//! Einstellungen: Sperrzeit und Schalter.

use super::*;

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
    assert_eq!(app.status.text, "Sperrt jetzt nach 10 Minuten");
    assert!(!offered(&mut app));
}

#[test]
fn lock_time_that_cannot_be_saved_is_reported() {
    let (mut app, ctx) = ready_to_draw("autolock-unsaved");
    choose_lock_time(&mut app, &ctx, "1");
    assert_eq!(app.status.short, "Einstellung nicht gespeichert");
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
