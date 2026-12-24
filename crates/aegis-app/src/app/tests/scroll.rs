//! Weiches Scrollen und Einrasten der Listen.

use super::*;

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
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        delta: egui::vec2(0.0, -1.0),
        modifiers: egui::Modifiers::NONE,
    };
    for _ in 0..notches {
        let events = vec![egui::Event::PointerMoved(egui::pos2(400.0, 300.0)), wheel.clone()];
        let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(880.0, 560.0)));
        let input = egui::RawInput { screen_rect, events, ..Default::default() };
        let _ = run_ui(ctx, input, |ui| app.frame(ui, Instant::now()));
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
        run_ui(ctx, input, |ui| app.frame(ui, Instant::now())).shapes
    };
    for _ in 0..steps {
        let wheel = egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -5.0),
            modifiers: egui::Modifiers::NONE,
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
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
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        delta: egui::vec2(0.0, 1.0),
        modifiers: egui::Modifiers::NONE,
    };
    let mut events = vec![wheel];
    let way: Vec<f32> = (0..45)
        .map(|_| {
            let input = egui::RawInput { screen_rect, events: std::mem::take(&mut events), ..Default::default() };
            place(&run_ui(&ctx, input, |ui| app.frame(ui, Instant::now())).shapes, "Eintrag 7").top()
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
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        delta: egui::vec2(0.0, -notches),
        modifiers: egui::Modifiers::NONE,
    };
    let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(880.0, 560.0)));
    let mut events = vec![egui::Event::PointerMoved(at), wheel];
    (0..60)
        .map(|_| {
            let input = egui::RawInput { screen_rect, events: std::mem::take(&mut events), ..Default::default() };
            place(&run_ui(ctx, input, |ui| app.frame(ui, Instant::now())).shapes, text).top()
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
        // egui rückt den Inhalt beim Rollen auf ganze Pixel.
        assert!(jump > 0.1 && jump <= 2.0, "weich statt gesprungen: {jump}");
        assert_eq!(way[0], way[3], "erst nach einer kurzen Pause");
    }
    // Danach ist Ruhe: kein ständiges Neuzeichnen.
    app.status.text.clear(); // „Gespeichert“ blendet nach der echten Uhr ein
    play(&mut app, &ctx, 0.1);
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(880.0, 560.0))),
        ..Default::default()
    };
    let out = run_ui(&ctx, input, |ui| app.frame(ui, Instant::now()));
    let delay = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
    assert!(delay >= Duration::from_secs(5), "nächstes Bild schon nach {delay:?}");
}
