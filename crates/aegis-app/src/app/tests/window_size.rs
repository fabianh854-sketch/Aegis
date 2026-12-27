//! Größe des Fensters: ziehen am Rand, und alle Ansichten im kleinsten und im größten Fenster.

use std::path::PathBuf;

use eframe::egui::{CursorIcon, ResizeDirection, ViewportCommand};

use super::{
    super::window_size::{self, fit_axis, SizeMemory},
    *,
};

/// Ein Durchlauf in einem Fenster dieser Größe.
fn output_at(app: &mut AegisApp, ctx: &egui::Context, size: Vec2, events: Vec<egui::Event>) -> egui::FullOutput {
    let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, size));
    run_ui(ctx, egui::RawInput { screen_rect, events, ..Default::default() }, |ui| app.frame(ui, Instant::now()))
}

/// Drückt an `pos` die Maustaste. Gibt den Mauszeiger davor und die Befehle an das Fenster zurück.
fn press_at(app: &mut AegisApp, ctx: &egui::Context, size: Vec2, pos: Pos2) -> (CursorIcon, Vec<ViewportCommand>) {
    let (button, modifiers) = (egui::PointerButton::Primary, egui::Modifiers::NONE);
    let button = |pressed| egui::Event::PointerButton { pos, button, pressed, modifiers };
    output_at(app, ctx, size, vec![egui::Event::PointerMoved(pos)]);
    let cursor = output_at(app, ctx, size, vec![]).platform_output.cursor_icon;
    let mut commands = Vec::new();
    for pressed in [true, false] {
        let out = output_at(app, ctx, size, vec![button(pressed)]);
        commands.extend(out.viewport_output.into_values().flat_map(|v| v.commands));
    }
    commands.retain(|c| !matches!(c, ViewportCommand::SetTheme(_))); // schickt egui beim ersten Mal selbst
    (cursor, commands)
}

#[test]
fn every_edge_and_corner_resizes_the_window() {
    use ResizeDirection::*;
    let (mut app, ctx) = ready_to_draw("resize-edges");
    for size in [MIN_SIZE, MAX_SIZE] {
        let (right, bottom, middle) = (size.x - 2.0, size.y - 2.0, (size / 2.0).to_pos2());
        let edges = [
            (egui::pos2(middle.x, 2.0), North, CursorIcon::ResizeVertical),
            (egui::pos2(middle.x, bottom), South, CursorIcon::ResizeVertical),
            (egui::pos2(2.0, middle.y), West, CursorIcon::ResizeHorizontal),
            (egui::pos2(right, middle.y), East, CursorIcon::ResizeHorizontal),
            (egui::pos2(2.0, 2.0), NorthWest, CursorIcon::ResizeNwSe),
            (egui::pos2(right, bottom), SouthEast, CursorIcon::ResizeNwSe),
            (egui::pos2(right, 2.0), NorthEast, CursorIcon::ResizeNeSw),
            (egui::pos2(2.0, bottom), SouthWest, CursorIcon::ResizeNeSw),
        ];
        for locked in [false, true] {
            if locked {
                app.lock(&ctx);
            }
            for (pos, direction, cursor) in edges {
                let expected = (cursor, vec![ViewportCommand::BeginResize(direction)]);
                assert_eq!(press_at(&mut app, &ctx, size, pos), expected, "{pos:?}, gesperrt: {locked}");
            }
        }
        pin(&mut app, &ctx, "482915");
    }
}

/// Zieht man über die größte Größe hinaus, erfährt egui vom Loslassen nichts.
#[test]
fn the_next_drag_works_after_letting_go_outside_the_window() {
    let (mut app, ctx) = ready_to_draw("resize-outside");
    let pos = egui::pos2(MIN_SIZE.x - 2.0, MIN_SIZE.y - 2.0);
    let (button, modifiers) = (egui::PointerButton::Primary, egui::Modifiers::NONE);
    let press = egui::Event::PointerButton { pos, button, pressed: true, modifiers };
    let mut frame = |events| {
        let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, MIN_SIZE));
        let mut input = egui::RawInput { screen_rect, events, ..Default::default() };
        eframe::App::raw_input_hook(&mut app, &ctx, &mut input);
        let out = run_ui(&ctx, input, |ui| app.frame(ui, Instant::now()));
        let commands = out.viewport_output.into_values().flat_map(|v| v.commands);
        commands.filter(|c| matches!(c, ViewportCommand::BeginResize(_))).count()
    };
    for _ in 0..3 {
        frame(vec![egui::Event::PointerMoved(pos)]);
        assert_eq!(frame(vec![press.clone()]), 1);
        assert_eq!(frame(vec![egui::Event::PointerGone]), 0);
        assert!(!ctx.input(|i| i.pointer.any_down()));
    }
}

/// Die Ränder nehmen den Knöpfen daneben nichts weg.
#[test]
fn buttons_next_to_the_edge_still_work() {
    let (mut app, ctx) = ready_to_draw("resize-buttons");
    for size in [MIN_SIZE, MAX_SIZE] {
        // Äußerste Punkte der sichtbaren Flächen, dazu die Mitte.
        for pos in [egui::pos2(size.x - 11.0, 9.0), egui::pos2(size.x - 11.0, 31.0), egui::pos2(size.x - 22.0, 20.0)] {
            assert_eq!(press_at(&mut app, &ctx, size, pos).1, [ViewportCommand::Close], "{pos:?}");
        }
        let minimize = press_at(&mut app, &ctx, size, egui::pos2(size.x - 50.0, 9.0)).1;
        assert_eq!(minimize, [ViewportCommand::Minimized(true)]);
        let (_, inside) = press_at(&mut app, &ctx, size, egui::pos2(400.0, size.y - 14.0));
        assert_eq!(inside, [], "innen zieht nichts am Rand");
        // Die Knöpfe der Seitenleiste beginnen 10 px neben dem Rand.
        press_at(&mut app, &ctx, size, egui::pos2(11.0, size.y - PAGE_MARGIN - 18.0));
        assert!(app.session.is_none(), "„Sperren“");
        pin(&mut app, &ctx, "482915");
    }
}

/// Sichtbare Texte mit ihrem Platz, wenn nichts mehr in Bewegung ist.
fn texts(app: &mut AegisApp, ctx: &egui::Context, size: Vec2) -> Vec<(String, Rect)> {
    output_at(app, ctx, size, vec![]);
    let shapes = output_at(app, ctx, size, vec![]).shapes;
    let texts = shapes.iter().filter_map(|s| match &s.shape {
        egui::Shape::Text(t) => {
            let rect = t.visual_bounding_rect();
            assert!(!rect.is_positive() || s.clip_rect.contains_rect(rect), "„{}“ ist abgeschnitten", t.galley.text());
            Some((t.galley.text().to_owned(), rect))
        }
        _ => None,
    });
    texts.collect()
}

/// In einem größeren Fenster rückt auf den Sperrbildschirmen alles gemeinsam in die Mitte.
#[test]
fn lock_screens_keep_their_place_around_the_middle() {
    let (mut app, ctx, _) = with_copy("resize-lock");
    let more = (MAX_SIZE - MIN_SIZE) / 2.0;
    let check = |app: &mut AegisApp| {
        let small = texts(app, &ctx, MIN_SIZE);
        let large = texts(app, &ctx, MAX_SIZE);
        assert_eq!(small.len(), large.len());
        for ((text, small), (_, large)) in small.into_iter().zip(large) {
            if small.top() > TITLE_BAR_HEIGHT {
                assert!((large.min - small.min - more).length() < 1.5, "„{text}“: {small:?} {large:?}");
            }
        }
    };
    check(&mut app); // PIN
    app.unlock_form.use_master = true;
    check(&mut app);
    app.open_restore(&ctx);
    check(&mut app);
}

#[test]
fn a_taller_window_shows_more_whole_entries() {
    let (mut app, ctx) = ready_to_draw("resize-list");
    for n in 1..=20 {
        save_entry(&mut app, &format!("Eintrag {n}"));
    }
    for (size, expected) in [(MIN_SIZE, 6), (MAX_SIZE, 9), (MIN_SIZE, 6)] {
        output_at(&mut app, &ctx, size, vec![]);
        let shapes = output_at(&mut app, &ctx, size, vec![]).shapes;
        let rows = shapes.iter().filter(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text().starts_with("Eintrag ") => {
                let rect = t.visual_bounding_rect();
                assert!(s.clip_rect.contains_rect(rect) || !s.clip_rect.intersects(rect), "angeschnitten: {rect:?}");
                s.clip_rect.contains_rect(rect)
            }
            _ => false,
        });
        assert_eq!(rows.count(), expected, "bei {size:?}");
    }
}

fn size_file(app: &AegisApp) -> PathBuf {
    app.files.as_ref().unwrap().vault.with_file_name("window.json")
}

fn frame_at(app: &mut AegisApp, ctx: &egui::Context, size: Vec2, now: Instant) {
    let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, size));
    run_ui(ctx, egui::RawInput { screen_rect, ..Default::default() }, |ui| app.frame(ui, now));
}

#[test]
fn a_broken_or_impossible_stored_size_never_breaks_the_window() {
    let (app, _) = app("size-load");
    let path = size_file(&app);
    assert_eq!(window_size::load(&path), MIN_SIZE, "ohne Datei");
    for (text, expected) in [
        (r#"{"width":1000,"height":700}"#, egui::vec2(1000.0, 700.0)),
        (r#"{"width":100000,"height":1e300}"#, MAX_SIZE),
        (r#"{"width":-5,"height":0}"#, MIN_SIZE),
        (r#"{"width":1000}"#, MIN_SIZE),
        (r#"{"width":"breit","height":700}"#, MIN_SIZE),
        ("{ kaputt", MIN_SIZE),
        ("null", MIN_SIZE),
    ] {
        fs::write(&path, text).unwrap();
        assert_eq!(window_size::load(&path), expected, "{text}");
    }
}

#[test]
fn a_dragged_size_is_remembered_for_the_next_start() {
    let (mut app, ctx) = ready_to_draw("size-remember");
    let path = size_file(&app);
    app.window_memory = SizeMemory::new(Some(path.clone()));
    let start = Instant::now();
    let after = |seconds| start + Duration::from_secs(seconds);

    frame_at(&mut app, &ctx, MIN_SIZE, start);
    frame_at(&mut app, &ctx, MIN_SIZE, after(5));
    assert!(!path.exists(), "ohne Ziehen wird nichts geschrieben");

    // Bald nach dem Ziehen steht die Größe in der Datei, auch wenn Windows Aegis später einfach beendet.
    let dragged = egui::vec2(1100.0, 720.0);
    frame_at(&mut app, &ctx, dragged, after(10));
    frame_at(&mut app, &ctx, dragged, after(12));
    assert_eq!(window_size::load(&path), dragged);

    // Sofort nach dem Ziehen geschlossen.
    frame_at(&mut app, &ctx, MAX_SIZE, after(20));
    eframe::App::on_exit(&mut app, None);
    assert_eq!(window_size::load(&path), MAX_SIZE);

    // Mit Strg und Plus vergrößert egui nur den Inhalt, nicht das Fenster.
    ctx.set_zoom_factor(2.0);
    frame_at(&mut app, &ctx, MAX_SIZE / 2.0, after(30));
    eframe::App::on_exit(&mut app, None);
    assert_eq!(window_size::load(&path), MAX_SIZE);
}

/// Auf einem kleinen Bildschirm startet das Fenster kleiner. Das darf die gewählte Größe nicht ersetzen.
#[test]
fn only_a_change_replaces_the_stored_size() {
    let (mut app, ctx) = ready_to_draw("size-small-screen");
    let path = size_file(&app);
    let stored = r#"{"width":1280,"height":800}"#;
    fs::write(&path, stored).unwrap();
    app.window_memory = SizeMemory::new(Some(path.clone()));
    let start = Instant::now();
    let shrunk = egui::vec2(1280.0, 680.0);
    frame_at(&mut app, &ctx, shrunk, start);
    frame_at(&mut app, &ctx, shrunk, start + Duration::from_secs(5));

    // Minimiert meldet Windows keine brauchbare Größe.
    let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(160.0, 28.0)));
    let mut input = egui::RawInput { screen_rect, ..Default::default() };
    input.viewports.entry(egui::ViewportId::ROOT).or_default().minimized = Some(true);
    run_ui(&ctx, input, |ui| app.frame(ui, start + Duration::from_secs(10)));

    eframe::App::on_exit(&mut app, None);
    assert_eq!(fs::read_to_string(&path).unwrap(), stored);
}

#[test]
fn a_restored_window_stays_on_its_screen() {
    // Arbeitsfläche von 0 bis 1040, kleinste Länge 560.
    let fit = |pos, len| fit_axis(pos, len, 0, 1040, 560);
    assert_eq!(fit(100, 800), (100, 800), "passt: nichts ändern");
    assert_eq!(fit(400, 800), (240, 800), "ragt unten hinaus: hochschieben");
    assert_eq!(fit(-50, 800), (0, 800), "beginnt darüber: herunterschieben");
    assert_eq!(fit(100, 1200), (0, 1040), "größer als der Bildschirm: verkleinern");
    // Ist der Bildschirm kleiner als die kleinste Größe, bleibt es bei dieser, mit dem Anfang im Bild.
    assert_eq!(fit_axis(100, 800, 0, 500, 560), (0, 560));
    // Ein Bildschirm links vom ersten hat negative Koordinaten.
    assert_eq!(fit_axis(-200, 800, -1920, 0, 560), (-800, 800));
}
