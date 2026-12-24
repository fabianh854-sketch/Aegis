//! Bewegungen: Seitenwechsel, Auf- und Zuklappen.

use zeroize::Zeroize;

use super::*;

/// Entscheidend für die Sicherheit: Eine laufende Bewegung darf nichts aus dem Tresor länger zeigen.
#[test]
fn locking_during_an_animation_hides_everything_at_once() {
    let secrets = ["Bank", "GitHub", "fabelwesen", "Sehr-Geheim-7"];
    let hidden = |texts: &[String]| !texts.iter().any(|t| secrets.iter().any(|s| t.contains(s)));
    type Step = (&'static str, fn(&mut AegisApp));
    let steps: [Step; 6] = [
        ("page", |app| app.nav = Nav::Favorites),
        ("search", |app| app.search.text = "git".into()),
        ("search-close", |app| (app.search.text, app.search.open) = (String::new(), false)),
        ("entry", |app| app.open_editor(Some(0))),
        ("form", |app| (app.nav, app.pin_form.open) = (Nav::Settings, true)),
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
                let out = run_ui(&ctx, input, |ui| app.frame(ui, later));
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

/// Minimiert entsteht nach dem Sperren nur ein Bild, und das behält Windows für die Taskleiste.
#[test]
fn skipped_page_entry_shows_the_lock_screen_complete_at_once() {
    let first_frame = |skip: bool| {
        let (mut app, ctx) = ready_to_animate(&format!("skip-entry-{skip}"));
        play(&mut app, &ctx, 0.5);
        app.lock(&ctx);
        if skip {
            app.skip_page_entry();
        }
        let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(880.0, 560.0)));
        let input = egui::RawInput { screen_rect, ..Default::default() };
        let shapes = run_ui(&ctx, input, |ui| app.frame(ui, Instant::now())).shapes;
        shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == "Tresor entsperren" => Some(t.opacity_factor),
            _ => None,
        })
    };
    assert_eq!(first_frame(false), None, "sonst blendet sich die Seite erst ein");
    assert_eq!(first_frame(true), Some(1.0));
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
        let out =
            run_ui(&ctx, egui::RawInput { screen_rect, ..Default::default() }, |ui| app.frame(ui, Instant::now()));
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
    assert_eq!(app.search.text, "ban", "tippen geht, während das Suchfeld noch aufgeht");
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
    app.search.text = "git".into();
    play(&mut app, &ctx, 0.05);
    assert!(has(&drawn_texts(&mut app, &ctx), "Bank"), "klappt noch zu");
    click(&mut app, &ctx, egui::pos2(816.0, 125.0));
    assert!(app.editor.is_none(), "die zuklappende Zeile lässt sich nicht öffnen");
    play(&mut app, &ctx, 0.5);
    let texts = drawn_texts(&mut app, &ctx);
    assert!(has(&texts, "GitHub") && !has(&texts, "Bank"), "{texts:?}");
    app.search.text.clear();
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
    app.master_form.open = true;
    play(&mut app, &ctx, 0.5);
    ctx.memory_mut(|m| m.request_focus(egui::Id::unique("current_master")));
    play(&mut app, &ctx, 0.05);
    type_text(&mut app, &ctx, "ab");
    assert_eq!(*app.master_form.current, "ab");
    app.master_form.open = false;
    app.master_form.current.zeroize();
    type_text(&mut app, &ctx, "cd");
    assert!(app.master_form.current.is_empty());
}
