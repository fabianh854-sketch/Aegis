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

/// Bilder im kleinsten Fenster mit 60 je Sekunde, wie beim Nutzer.
struct Film {
    app: AegisApp,
    ctx: egui::Context,
    time: f64,
}

impl Film {
    fn frame(&mut self, events: Vec<egui::Event>) -> Vec<egui::epaint::ClippedShape> {
        self.time += 1.0 / 60.0;
        let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(880.0, 560.0)));
        let input = egui::RawInput { screen_rect, events, time: Some(self.time), ..Default::default() };
        run_ui(&self.ctx, input, |ui| self.app.frame(ui, Instant::now())).shapes
    }

    /// Klickt und wartet, bis sich nichts mehr bewegt.
    fn click(&mut self, pos: Pos2) -> Vec<egui::epaint::ClippedShape> {
        let press = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        for events in [vec![egui::Event::PointerMoved(pos)], vec![press(true)], vec![press(false)]] {
            self.frame(events);
        }
        self.rest()
    }

    fn rest(&mut self) -> Vec<egui::epaint::ClippedShape> {
        for _ in 0..45 {
            self.frame(vec![]);
        }
        self.frame(vec![])
    }

    /// Texte mit diesem Inhalt, die ganz zu sehen sind, von oben nach unten.
    fn shown(&mut self, text: &str) -> Vec<Rect> {
        let shapes = self.frame(vec![]);
        let shown = visible_text(&shapes, text).into_iter().filter(|(full, seen)| full == seen);
        shown.map(|(full, _)| full).collect()
    }
}

/// Lange Texte sind höher als das Fenster. Trotzdem beginnt das Lesen oben, bei Name und „Schließen“.
#[test]
fn unfolding_a_long_license_keeps_its_row_in_view() {
    let (mut app, ctx) = open_about("about-long");
    click_text(&mut app, &ctx, "Lesen", 1);
    ctx.global_style_mut(|s| s.animation_time = 0.12);
    let mut film = Film { app, ctx, time: 100.0 };
    film.rest();

    let count = film.shown("Lizenztext").len();
    assert!(count > 3, "{count}");
    // Erst die oberste, dann die unterste sichtbare Zeile.
    for nth in [0, count - 1] {
        let button = film.shown("Lizenztext")[nth];
        film.click(button.center());
        let close = film.shown("Schließen");
        assert_eq!(close.len(), 1, "Zeile {nth}: „Schließen“ ist nicht zu sehen");
        let name = film.app.about.as_ref().and_then(|about| about.unfolded).expect("aufgeklappt");
        let near = |rect: &Rect| (rect.center().y - close[0].center().y).abs() < 20.0;
        assert!(film.shown(name).iter().any(near), "Zeile {nth}: „{name}“ ist nicht zu sehen");
        film.click(close[0].center());
        assert!(film.shown("Schließen").is_empty());
    }

    // Wer weiter unten den nächsten Text öffnet, klappt den langen darüber zu. Auch dann bleibt die Zeile da.
    let first = film.shown("Lizenztext")[0];
    film.click(first.center());
    let mut next = None;
    for _ in 0..200 {
        next = film.shown("Lizenztext").first().copied();
        if next.is_some() {
            break;
        }
        let wheel = egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: egui::vec2(0.0, -10.0),
            phase: egui::TouchPhase::Move,
            modifiers: egui::Modifiers::NONE,
            source: egui::MouseWheelSource::Unknown,
        };
        film.frame(vec![egui::Event::PointerMoved(egui::pos2(400.0, 300.0)), wheel]);
        film.rest();
    }
    film.click(next.expect("Zeile unter dem langen Text").center());
    assert_eq!(film.shown("Schließen").len(), 1, "nach dem Wechsel ist „Schließen“ nicht zu sehen");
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
