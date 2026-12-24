//! Meldungen in der Titelleiste und ihre Liste.

use super::*;

/// Das Ausrufezeichen links neben „Minimieren“.
const MESSAGES_MARK: Pos2 = egui::pos2(798.0, 20.0);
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
    let until = app.status.until;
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
        run_ui(&ctx, egui::RawInput { screen_rect: screen, ..Default::default() }, |ui| app.frame(ui, Instant::now()));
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
