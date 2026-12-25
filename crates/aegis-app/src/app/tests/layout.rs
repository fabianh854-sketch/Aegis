//! Anordnung der Ansichten: nichts abgeschnitten, nichts springt, Texte mittig.

use aegis_core::AegisError;

use super::*;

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
    app.unlock_form.use_master = true;
    for _ in 0..5 {
        master_at(&mut app, &ctx, "falsch", now);
    }
    frame(&mut app, &ctx, now, vec![]);
}

#[test]
fn generator_shows_every_option_without_cutting_it_off() {
    let (mut app, ctx) = ready_to_draw("generator-layout");
    app.nav = Nav::Generator;
    app.generated.options.length = 32;
    app.regenerate();
    for sidebar_open in [false, true] {
        app.sidebar_open = sidebar_open;
        let window = Rect::from_min_size(Pos2::ZERO, egui::vec2(880.0, 560.0));
        let mut shapes = Vec::new();
        for _ in 0..2 {
            let input = egui::RawInput { screen_rect: Some(window), ..Default::default() };
            shapes = run_ui(&ctx, input, |ui| app.frame(ui, Instant::now())).shapes;
        }
        // Von oben nach unten: Passwort, Knöpfe, Länge, dann die übrigen Einstellungen.
        let password = app.generated.password.to_string();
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

#[test]
fn the_encryption_card_is_as_flat_as_its_icon() {
    let (mut app, ctx) = ready_to_draw("encryption-card");
    app.nav = Nav::Settings;
    // Höher als das echte Fenster, damit die ganze Seite ohne Scrollen zu sehen ist.
    let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(880.0, 1000.0)));
    let mut shapes = Vec::new();
    for _ in 0..2 {
        let input = egui::RawInput { screen_rect, ..Default::default() };
        shapes = run_ui(&ctx, input, |ui| app.frame(ui, Instant::now())).shapes;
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

#[test]
fn headings_stay_in_place_when_the_page_changes() {
    let (mut app, ctx, copy) = with_copy("headings");
    let mut lock_screens = Vec::new();
    let mut note = |app: &mut AegisApp, title: &str| lock_screens.push(place(&drawn(app, &ctx), title).center());
    note(&mut app, "Tresor entsperren"); // PIN
    app.unlock_form.use_master = true;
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
        if t.galley.rows.iter().any(|row| (t.pos.x + row.rect().center().x - 440.0).abs() > 3.0) {
            off.push(text);
            continue;
        }
        let widths: Vec<f32> = t.galley.rows.iter().map(|row| row.rect().width()).collect();
        assert!(widths.len() <= 2 && widths[widths.len() - 1] > widths[0] / 2.0, "„{text}“: {widths:?}");
    }
    off
}

/// Zwei Zeilen trennen sich dort, wo der Satz ohnehin eine Pause hat.
#[test]
fn lock_texts_break_after_punctuation() {
    let (mut app, ctx) = ready_to_draw("break");
    app.lock(&ctx);
    app.unlock_form.use_master = true;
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
    app.unlock_form.use_master = true;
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

#[test]
fn lock_time_fields_never_touch() {
    let (mut app, ctx) = ready_to_draw("lock-time-gap");
    app.nav = Nav::Settings;
    let window = Rect::from_min_size(Pos2::ZERO, egui::vec2(880.0, 560.0));
    let input = || egui::RawInput { screen_rect: Some(window), ..Default::default() };
    run_ui(&ctx, input(), |ui| app.frame(ui, Instant::now()));
    let shapes = run_ui(&ctx, input(), |ui| app.frame(ui, Instant::now())).shapes;
    // Die Flächen der fünf Zeiten (unter der Maus und hinter der gewählten) sind 36 × 28 groß.
    let mut fields: Vec<Rect> = shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Rect(r) if (r.rect.size() - egui::vec2(36.0, 28.0)).length() < 0.5 => Some(r.rect),
            _ => None,
        })
        .collect();
    fields.sort_by(|a, b| a.left().total_cmp(&b.left()));
    fields.dedup_by(|a, b| (a.left() - b.left()).abs() < 0.5);
    assert_eq!(fields.len(), 5);
    for pair in fields.windows(2) {
        assert!(pair[1].left() - pair[0].right() >= 1.0, "Felder berühren sich: {pair:?}");
    }
}
