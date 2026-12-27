//! „Über Aegis“ unter den Einstellungen.

use super::*;
use crate::app::{
    about::AboutPage,
    navigation::{Nav, Page},
};

/// Die Einstellungen sind höher als das Fenster; so ist auch ihre letzte Zeile zu sehen.
const TALL: f32 = 1200.0;

fn click_text(app: &mut AegisApp, ctx: &egui::Context, text: &str, nth: usize) {
    let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(880.0, TALL)));
    let frame = |app: &mut AegisApp, events| {
        let input = egui::RawInput { screen_rect, events, ..Default::default() };
        run_ui(ctx, input, |ui| app.frame(ui, Instant::now())).shapes
    };
    frame(app, vec![]);
    let shapes = frame(app, vec![]);
    let found = visible_text(&shapes, text);
    let (rect, _) = *found.get(nth).unwrap_or_else(|| panic!("„{text}“ {nth} fehlt"));
    let pos = rect.center();
    let press = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    for events in [vec![egui::Event::PointerMoved(pos)], vec![press(true)], vec![press(false)], vec![]] {
        frame(app, events);
    }
}

fn open_about(name: &str) -> (AegisApp, egui::Context) {
    let (mut app, ctx) = ready_to_draw(name);
    app.nav = Nav::Settings;
    click_text(&mut app, &ctx, "Anzeigen", 0);
    assert!(app.current_page() == Page::About(AboutPage::Overview));
    (app, ctx)
}

/// Wer Aegis gemacht hat, wird nur mit diesem Namen genannt.
#[test]
fn about_shows_version_and_author() {
    let (mut app, ctx) = open_about("about-version");
    let texts = drawn_texts(&mut app, &ctx);
    assert!(has(&texts, concat!("Aegis ", env!("CARGO_PKG_VERSION"))));
    assert!(has(&texts, "© 2026 HVX · freie Software, kostenlos"));
}

#[test]
fn every_page_opens_and_leads_back() {
    let (mut app, ctx) = open_about("about-pages");
    let pages = [
        (AboutPage::License, "Lizenz von Aegis"),
        (AboutPage::Parts, "Verwendete Bausteine"),
        (AboutPage::Privacy, "Datenschutz"),
        (AboutPage::Liability, "Haftung"),
    ];
    for (nth, (page, title)) in pages.into_iter().enumerate() {
        click_text(&mut app, &ctx, "Lesen", nth);
        assert!(app.current_page() == Page::About(page), "{title}");
        assert!(has(&drawn_texts(&mut app, &ctx), title));
        press_back(&mut app, &ctx);
        assert!(app.current_page() == Page::About(AboutPage::Overview), "{title}");
    }
    press_back(&mut app, &ctx);
    assert!(app.current_page() == Page::Overview(Nav::Settings));
}

/// Der Pfeil steht links vor der Überschrift.
fn press_back(app: &mut AegisApp, ctx: &egui::Context) {
    click(app, ctx, egui::pos2(106.0, 86.0));
}

#[test]
fn license_of_a_part_folds_out_and_in() {
    let (mut app, ctx) = open_about("about-parts");
    click_text(&mut app, &ctx, "Lesen", 1);
    let shown = |app: &mut AegisApp| texts_at(app, &ctx, TALL).iter().any(|t| t.starts_with("Permission is hereby"));
    assert!(!shown(&mut app));
    click_text(&mut app, &ctx, "Lizenztext", 0);
    assert!(shown(&mut app));
    click_text(&mut app, &ctx, "Schließen", 0);
    assert!(!shown(&mut app));
}

#[test]
fn locking_and_the_sidebar_leave_the_page() {
    let (mut app, ctx) = open_about("about-leave");
    // Das Zahnrad der eingeklappten Seitenleiste führt zurück zu den Einstellungen.
    click(&mut app, &ctx, egui::pos2(28.0, 271.0));
    assert!(app.current_page() == Page::Overview(Nav::Settings));

    click_text(&mut app, &ctx, "Anzeigen", 0);
    app.lock(&ctx);
    assert!(app.about.is_none());
}
