//! Kleine Bausteine der Oberfläche: Symbole, Knöpfe, Schalter und Regler.

use std::sync::Arc;

use aegis_ui::{motion, theme};
use eframe::egui::{
    self, Align, Align2, Color32, FontId, Galley, Layout, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, UiBuilder,
};

use super::{title_bar::TITLE_BAR_HEIGHT, window_size::MIN_SIZE};
use crate::{generator, settings::LockAfter};

/// Stärke der Linien in allen gezeichneten Symbolen.
pub(super) const ICON_STROKE: f32 = 1.25;
/// Höhe einer Einstellungszeile mit 36-px-Button: 16 px Abstand oben und unten.
pub(super) const BUTTON_ROW_HEIGHT: f32 = 36.0 + 32.0;
/// Höhe der Kopfzeile jeder Ansicht: Überschrift und Knöpfe daneben stehen auf derselben Mitte.
pub(super) const HEADER_HEIGHT: f32 = 38.0;
/// Zusätzlicher Abstand unter der Kopfzeile, mit dem normalen Zeilenabstand 20 px bis zum Inhalt.
pub(super) const HEADER_GAP: f32 = 12.0;

/// Abstand der Überschrift eines Sperrbildschirms zur Titelleiste im kleinsten Fenster. Überall gleich, damit
/// beim Wechsel zwischen PIN, Master-Passwort und Rückfragen nichts springt.
pub(super) const LOCK_TOP: f32 = 80.0;
/// Abstände der Sperrbildschirme, jeweils zusätzlich zum Zeilenabstand von 8 px.
pub(super) const LOCK_FORM_GAP: f32 = 12.0;
pub(super) const LOCK_FIELD_GAP: f32 = 4.0;
pub(super) const LOCK_BUTTON_GAP: f32 = 8.0;
pub(super) const LOCK_MESSAGE_GAP: f32 = 4.0;

/// Spalte eines Sperrbildschirms, 320 px breit und waagerecht mittig, mit ihrer Überschrift.
/// Auch alles darunter steht mittig; links beginnen nur Feldnamen ([`field_label`]) und längere Texte,
/// die dafür in einer Karte stehen ([`lock_text`]).
pub(super) fn lock_column(ui: &mut egui::Ui, top: f32, title: &str) -> egui::Ui {
    let area = ui.max_rect();
    // In einem höheren Fenster rückt alles gemeinsam tiefer und behält seinen Platz zur Mitte.
    let taller = (area.height() - (MIN_SIZE.y - TITLE_BAR_HEIGHT)).max(0.0);
    let min = egui::pos2(area.center().x - 160.0, area.top() + top + (taller / 2.0).round());
    let column = Rect::from_min_max(min, egui::pos2(min.x + 320.0, area.bottom()));
    let mut ui = ui.new_child(UiBuilder::new().max_rect(column).layout(Layout::top_down(Align::Center)));
    ui.spacing_mut().item_spacing.y = 8.0;
    // Eigener, breiterer Bereich: „Master-Passwort festlegen“ ist etwas breiter als die Spalte.
    let (line, _) = ui.allocate_exact_size(egui::vec2(320.0, HEADER_HEIGHT), Sense::hover());
    let wide = UiBuilder::new().max_rect(line.expand2(egui::vec2(40.0, 0.0))).layout(Layout::top_down(Align::Center));
    ui.new_child(wide).label(theme::page_title(title));
    ui.add_space(4.0);
    ui
}

/// Name eines Eingabefelds auf einem Sperrbildschirm, linksbündig über seinem Feld.
pub(super) fn field_label(ui: &mut egui::Ui, text: &str) {
    ui.with_layout(Layout::top_down(Align::Min), |ui| ui.label(theme::muted(text, 13.0)));
}

/// So viele Zeilen dürfen auf einem Sperrbildschirm höchstens mittig stehen.
const CENTERED_ROWS: usize = 2;

/// Hinweis oder Meldung auf einem Sperrbildschirm. Bis zu zwei Zeilen stehen mittig und werden etwa gleich
/// lang umbrochen, damit kein einzelnes Wort übrig bleibt. Mittiger Text mit mehr Zeilen liest sich
/// unruhig: Er steht deshalb linksbündig in einer Karte, so breit wie die Felder.
pub(super) fn lock_text(ui: &mut egui::Ui, text: &str, size: f32, color: Color32) {
    // Wie die Überschrift darf der Text etwas breiter sein als die Spalte.
    let (width, galley) = balanced(ui, text, size, 400.0);
    if galley.rows.len() > CENTERED_ROWS {
        return lock_card(ui, None, text, size, color);
    }
    let (rect, _) = ui.allocate_exact_size(egui::vec2(320.0, galley.size().y), Sense::hover());
    let line = Rect::from_center_size(rect.center(), egui::vec2(width, rect.height()));
    let wide = UiBuilder::new().max_rect(line).layout(Layout::top_down(Align::Center));
    ui.new_child(wide).label(RichText::new(text).size(size).color(color));
}

/// Karte mit längerem Text auf einem Sperrbildschirm, bei Warnungen rötlich.
pub(super) fn lock_card(ui: &mut egui::Ui, title: Option<&str>, text: &str, size: f32, color: Color32) {
    let card = if color == theme::DANGER { theme::danger_card() } else { theme::card() };
    card.show(ui, |ui| {
        ui.with_layout(Layout::top_down(Align::Min), |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 4.0;
            if let Some(title) = title {
                ui.label(theme::medium(title, 14.0));
            }
            ui.label(RichText::new(text).size(size).color(color));
        });
    });
}

/// Breite bis `max`, bei der sich `text` gut umbricht, und der Text dazu. Zwei Zeilen trennen sich möglichst
/// nach einem Satzzeichen; sonst gilt die kleinste Breite, die keine weitere Zeile kostet.
fn balanced(ui: &egui::Ui, text: &str, size: f32, max: f32) -> (f32, Arc<Galley>) {
    let font = FontId::proportional(size);
    let layout = |width: f32| ui.painter().layout(text.to_owned(), font.clone(), theme::TEXT, width);
    let widest = layout(max);
    if widest.rows.len() == 2 {
        for (end, _) in text.match_indices(' ').filter(|(i, _)| text[..*i].ends_with(['.', ',', ':', '–'])) {
            // egui zählt das Leerzeichen am Ende der Zeile zur Breite.
            let first = ui.painter().layout_no_wrap(text[..=end].to_owned(), font.clone(), theme::TEXT);
            let width = first.size().x.ceil();
            let galley = layout(width);
            if width <= max && galley.rows.len() == 2 && galley.rows[0].text().trim_end() == &text[..end] {
                return (width, galley);
            }
        }
    }
    let (mut low, mut high) = (0.0, max);
    while high - low > 1.0 {
        let middle = ((low + high) / 2.0_f32).round();
        if layout(middle).rows.len() > widest.rows.len() {
            low = middle;
        } else {
            high = middle;
        }
    }
    (high, layout(high))
}

#[derive(Clone, Copy)]
pub(super) enum Icon {
    Search,
    List,
    Star,
    Key,
    Gear,
    Exit,
    Plus,
    Open,
    Back,
    Close,
}

/// Eintrag der Seitenleiste: Symbol links, Text 14 px. `open` geht von 0 (nur das Symbol) bis 1.
/// Die Fläche hinter dem ausgewählten Eintrag zeichnet die Seitenleiste, weil sie dorthin gleitet.
pub(super) fn nav_button(ui: &mut egui::Ui, rect: Rect, selected: bool, icon: Icon, label: &str, open: f32) -> bool {
    let response = ui.interact(rect, egui::Id::unique(("nav", label)), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    let over = motion::hover(ui.ctx(), response.id, response.hovered() && !selected);
    let chosen = motion::hover(ui.ctx(), response.id.with("selected"), selected);
    // Sperren ist im Entwurf rot markiert.
    let color = match icon {
        Icon::Exit => theme::DANGER,
        _ => motion::mix(theme::MUTED, theme::TEXT, chosen),
    };
    let painter = ui.painter();
    painter.rect_filled(rect, 8.0, theme::SURFACE.gamma_multiply(over));
    draw_icon(painter, icon, egui::pos2(rect.left() + 18.0, rect.center().y), color);
    if open > 0.0 {
        painter.with_clip_rect(rect.intersect(painter.clip_rect())).text(
            egui::pos2(rect.left() + 36.0, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(14.0),
            color.gamma_multiply(open),
        );
    }
    response.on_hover_text(label).clicked()
}

/// Symbole als feine Linienzeichnungen, ca. 12 × 12 px.
pub(super) fn draw_icon(painter: &egui::Painter, icon: Icon, c: Pos2, color: egui::Color32) {
    let stroke = Stroke::new(ICON_STROKE, color);
    let p = |dx: f32, dy: f32| egui::pos2(c.x + dx, c.y + dy);
    match icon {
        Icon::Search => {
            painter.circle_stroke(p(-1.0, -1.0), 4.25, stroke);
            painter.line_segment([p(2.1, 2.1), p(5.5, 5.5)], stroke);
        }
        Icon::List => {
            // Aufzählungspunkte und kürzere Linien wirken leichter als drei volle Balken.
            for dy in [-4.0, 0.0, 4.0] {
                painter.circle_filled(p(-5.25, dy), 0.95, color);
                painter.line_segment([p(-2.75, dy), p(6.0, dy)], stroke);
            }
        }
        Icon::Star => draw_star(painter, c, color, 0.0, 1.0),
        Icon::Key => {
            // Ring, Schaft und zwei Zähne.
            painter.circle_stroke(p(-3.25, 0.0), 2.75, stroke);
            painter.line_segment([p(-0.5, 0.0), p(6.0, 0.0)], stroke);
            painter.line_segment([p(4.25, 0.0), p(4.25, 2.5)], stroke);
            painter.line_segment([p(2.25, 0.0), p(2.25, 1.75)], stroke);
        }
        Icon::Gear => {
            // Zahnrad: 8 Zähne als geschlossener Umriss, innen ein Ring als Nabe.
            const TEETH: usize = 8;
            let (outer, inner) = (5.75, 4.25);
            let step = std::f32::consts::TAU / TEETH as f32;
            let at = |r: f32, a: f32| p(r * a.cos(), r * a.sin());
            let mut outline = Vec::with_capacity(TEETH * 4);
            for k in 0..TEETH {
                let mid = k as f32 * step;
                outline.extend([
                    at(inner, mid - 0.34),
                    at(outer, mid - 0.2),
                    at(outer, mid + 0.2),
                    at(inner, mid + 0.34),
                ]);
            }
            painter.add(egui::Shape::closed_line(outline, stroke));
            painter.circle_stroke(c, 1.9, stroke);
        }
        Icon::Exit => {
            // Offener Türrahmen, aus dem ein Pfeil nach rechts zeigt. Auf halben Pixeln, damit er scharf ist.
            let frame = [p(0.5, -5.5), p(-3.5, -5.5), p(-4.5, -4.5), p(-4.5, 4.5), p(-3.5, 5.5), p(0.5, 5.5)];
            painter.add(egui::Shape::line(frame.to_vec(), stroke));
            painter.line_segment([p(-1.5, 0.5), p(5.5, 0.5)], stroke);
            painter.add(egui::Shape::line(vec![p(3.0, -2.0), p(5.5, 0.5), p(3.0, 3.0)], stroke));
        }
        Icon::Plus => {
            painter.line_segment([p(-5.5, 0.0), p(5.5, 0.0)], stroke);
            painter.line_segment([p(0.0, -5.5), p(0.0, 5.5)], stroke);
        }
        Icon::Open => {
            painter.add(egui::Shape::line(vec![p(-2.0, -4.5), p(2.5, 0.0), p(-2.0, 4.5)], stroke));
        }
        Icon::Back => {
            painter.line_segment([p(-6.0, 0.0), p(6.0, 0.0)], stroke);
            painter.add(egui::Shape::line(vec![p(-1.5, -4.5), p(-6.0, 0.0), p(-1.5, 4.5)], stroke));
        }
        Icon::Close => {
            painter.line_segment([p(-3.5, -3.5), p(3.5, 3.5)], stroke);
            painter.line_segment([p(-3.5, 3.5), p(3.5, -3.5)], stroke);
        }
    }
}

/// Abgerundeter Rahmen in einem Symbol. Anders als sonst schiebt egui ihn nicht auf ganze Pixel, damit er
/// zu den übrigen Linien passt.
pub(super) fn icon_frame(painter: &egui::Painter, rect: Rect, corner_radius: f32, stroke: Stroke) {
    let frame = egui::epaint::RectShape::stroke(rect, corner_radius, stroke, StrokeKind::Middle);
    painter.add(frame.with_round_to_pixels(false));
}

/// „Kopieren“ (0) wird zu einem grünen Haken (1): Die Blätter schrumpfen und verblassen, während der
/// Haken in einem Zug gezeichnet wird.
fn draw_copy(painter: &egui::Painter, c: Pos2, color: egui::Color32, done: f32) {
    let color = motion::mix(color, theme::ACCENT, done);
    let sheets = (1.0 - done / 0.6).max(0.0);
    if sheets > 0.0 {
        let scale = 0.6 + 0.4 * sheets;
        let p = |dx: f32, dy: f32| egui::pos2(c.x + dx * scale, c.y + dy * scale);
        let stroke = Stroke::new(ICON_STROKE, color.gamma_multiply(sheets));
        // Vorne ein ganzes Blatt, dahinter schaut das andere oben links heraus.
        icon_frame(painter, Rect::from_min_max(p(-2.5, -2.5), p(6.5, 6.5)), 2.0 * scale, stroke);
        let back = [(-4.0, 3.0), (-5.0, 3.0), (-6.0, 2.0), (-6.0, -5.0), (-5.0, -6.0), (2.0, -6.0), (3.0, -5.0)];
        let back = back.into_iter().chain([(3.0, -4.0)]).map(|(x, y)| p(x, y));
        painter.add(egui::Shape::line(back.collect(), stroke));
    }
    let drawn = ((done - 0.35) / 0.65).max(0.0);
    if drawn > 0.0 {
        let [start, corner, end] = [(-5.5, 0.5), (-1.75, 4.25), (6.0, -4.0)].map(|(x, y)| c + egui::vec2(x, y));
        // Der kurze Strich macht ein Drittel der Länge aus.
        const SHORT: f32 = 1.0 / 3.0;
        let mut line = vec![start, start.lerp(corner, (drawn / SHORT).min(1.0))];
        if drawn > SHORT {
            line.push(corner.lerp(end, (drawn - SHORT) / (1.0 - SHORT)));
        }
        painter.add(egui::Shape::line(line, Stroke::new(1.75_f32, color)));
    }
}

/// Stern mit fünf Zacken. `filled` geht von 0 (nur der Umriss) bis 1.
fn draw_star(painter: &egui::Painter, c: Pos2, color: egui::Color32, filled: f32, scale: f32) {
    let p = |dx: f32, dy: f32| egui::pos2(c.x + dx * scale, c.y + dy * scale);
    // Außen und innen abwechselnd, die erste Spitze zeigt nach oben.
    let points: Vec<Pos2> = (0..10)
        .map(|k| {
            let r = if k % 2 == 0 { 6.5 } else { 2.9 };
            let a = k as f32 * std::f32::consts::PI / 5.0;
            p(r * a.sin(), 0.5 - r * a.cos())
        })
        .collect();
    if filled > 0.0 {
        // egui füllt nur konvexe Formen, deshalb Dreiecke von der Mitte aus.
        let fill = color.gamma_multiply(filled);
        let mut mesh = egui::Mesh::default();
        mesh.colored_vertex(p(0.0, 0.5), fill);
        for (k, &point) in (1u32..).zip(&points) {
            mesh.colored_vertex(point, fill);
            mesh.add_triangle(0, k, k % 10 + 1);
        }
        painter.add(mesh);
    }
    painter.add(egui::Shape::closed_line(points, Stroke::new(ICON_STROKE, color)));
}

/// Auge: Mandelform aus zwei Bögen, innen die Iris. `struck` geht von 0 (offen) bis 1 (durchgestrichen).
fn draw_eye(painter: &egui::Painter, c: Pos2, color: egui::Color32, struck: f32) {
    const HALF: f32 = 6.5;
    let stroke = Stroke::new(ICON_STROKE, color);
    let p = |dx: f32, dy: f32| egui::pos2(c.x + dx, c.y + dy);
    let lid = |side: f32| {
        (-8..=8).map(move |k| {
            let x = k as f32 / 8.0;
            p(x * HALF * side, side * 4.25 * (1.0 - x * x))
        })
    };
    painter.add(egui::Shape::closed_line(lid(-1.0).chain(lid(1.0)).collect(), stroke));
    if struck < 1.0 {
        painter.circle_stroke(c, 1.9 * (1.0 - struck), stroke);
    }
    if struck > 0.0 {
        painter.line_segment([p(-5.0, 5.0), p(-5.0 + 10.0 * struck, 5.0 - 10.0 * struck)], stroke);
    }
}

/// Quadratischer Knopf nur mit Symbol. `label` erscheint beim Überfahren und ist der Name für
/// Vorleseprogramme.
pub(super) fn icon_button(ui: &mut egui::Ui, icon: Icon, label: &str, size: f32, accent: bool) -> bool {
    let (button, color) = if accent {
        (theme::accent_button(""), theme::ACCENT_TEXT)
    } else {
        (theme::secondary_button(""), theme::TEXT)
    };
    let response = square_button(ui, button, label, size);
    draw_icon(ui.painter(), icon, response.rect.center(), color);
    response.on_hover_text(label).clicked()
}

/// „Kopieren“ neben einem Feld, so hoch wie das Feld. `done` geht von 0 (Symbol) bis 1 (grüner Haken).
pub(super) fn copy_button(ui: &mut egui::Ui, label: &str, done: f32) -> bool {
    let response = square_button(ui, theme::secondary_button(""), label, theme::FIELD_HEIGHT);
    draw_copy(ui.painter(), response.rect.center(), theme::TEXT, done);
    response.on_hover_text(label).clicked()
}

/// Ring um das Symbol eines gesperrten Knopfs, der gegen den Uhrzeigersinn abläuft. `left` ist der Anteil
/// der Zeit, der noch bleibt, von 1 (voller Ring) bis 0.
pub(super) fn countdown_ring(painter: &egui::Painter, c: Pos2, left: f32) {
    const RADIUS: f32 = 14.0;
    const STEPS: f32 = 48.0;
    let steps = (STEPS * left).ceil().max(1.0);
    let points = (0..=steps as usize).map(|i| {
        // Von oben aus im Uhrzeigersinn.
        let angle = std::f32::consts::TAU * (left * i as f32 / steps - 0.25);
        c + RADIUS * egui::vec2(angle.cos(), angle.sin())
    });
    painter.add(egui::Shape::line(points.collect(), Stroke::new(1.75_f32, theme::ACCENT)));
}

fn square_button(ui: &mut egui::Ui, button: theme::Button, label: &str, size: f32) -> egui::Response {
    let response = ui.add_sized(egui::Vec2::splat(size), button.min_size(egui::Vec2::ZERO));
    let enabled = ui.is_enabled();
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    response
}

/// Stern zum An- und Abwählen als Favorit, so groß wie der Knopf „Details“ daneben. Ohne Rahmen,
/// damit eine lange Liste ruhig bleibt; beim Überfahren bekommt er eine grüne Fläche. Beim Umschalten
/// füllt er sich und wird kurz größer. `index` ist die Nummer des Eintrags im Tresor.
pub(super) fn star_button(ui: &mut egui::Ui, index: usize, favorite: bool) -> bool {
    let label = if favorite { "Aus Favoriten entfernen" } else { "Zu Favoriten hinzufügen" };
    let (rect, response) = ui.allocate_exact_size(egui::Vec2::splat(32.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, favorite, label));
    let over = highlight(ui, rect, &response, theme::ACCENT);
    let filled = motion::switch(ui.ctx(), egui::Id::unique(("star", index)), favorite);
    let scale = 1.0 + 0.3 * (filled * std::f32::consts::PI).sin();
    let color = motion::mix(theme::MUTED, theme::ACCENT, filled.max(over));
    draw_star(ui.painter(), rect.center(), color, filled, scale);
    response.on_hover_text(label).clicked()
}

/// Textknopf ohne Rahmen, siehe [`bare_button`].
pub(super) fn text_button(ui: &mut egui::Ui, label: &str, color: egui::Color32, size: f32) -> egui::Response {
    let text = ui.painter().layout_no_wrap(label.to_owned(), FontId::proportional(size), color);
    let (rect, response) = bare_button(ui, text.size(), label, color);
    ui.painter().galley(rect.min, text, color);
    response
}

/// Auge ohne Rahmen im Passwortfeld, siehe [`bare_button`]. `shown`: Das Passwort ist gerade zu sehen.
pub(super) fn eye_button(ui: &mut egui::Ui, shown: bool) -> bool {
    let label = if shown { "Verbergen" } else { "Anzeigen" };
    let (rect, response) = bare_button(ui, egui::Vec2::splat(18.0), label, theme::TEXT);
    let struck = motion::switch(ui.ctx(), response.id.with("struck"), shown);
    draw_eye(ui.painter(), rect.center(), theme::TEXT, struck);
    response.on_hover_text(label).clicked()
}

/// Platz für einen Knopf ohne Rahmen. Beim Überfahren bekommt er eine Fläche in seiner Farbe, die
/// über den Inhalt hinausragt; der Inhalt selbst bleibt dadurch bündig mit den Feldern daneben.
fn bare_button(ui: &mut egui::Ui, size: egui::Vec2, label: &str, color: egui::Color32) -> (Rect, egui::Response) {
    let (rect, space) = ui.allocate_exact_size(size, Sense::hover());
    // Die ganze Fläche ist anklickbar, nicht nur der Inhalt.
    let area = rect.expand2(egui::vec2(10.0, 5.0));
    let response = ui.interact(area, space.id.with("button"), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    highlight(ui, area, &response, color);
    (rect, response)
}

/// Fläche hinter einem Knopf ohne Rahmen, solange die Maus darauf ist. Sagt, wie stark sie zu sehen ist.
fn highlight(ui: &egui::Ui, area: Rect, response: &egui::Response, color: egui::Color32) -> f32 {
    let over = motion::hover_of(ui, response);
    let down = motion::hover(ui.ctx(), response.id.with("down"), response.is_pointer_button_down_on());
    if over > 0.0 {
        ui.painter().rect_filled(area, 8.0, color.gamma_multiply((0.22 + 0.13 * down) * over));
    }
    over
}

pub(super) fn avatar(ui: &mut egui::Ui, title: &str) {
    let letter = title.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_else(|| "?".into());
    // Fest 36 × 36 gezeichnet, damit die Zeile nicht die ganze Breite einnimmt.
    let (rect, _) = ui.allocate_exact_size(egui::vec2(36.0, 36.0), Sense::hover());
    ui.painter().rect_filled(rect, 8.0, theme::PANEL);
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, letter, FontId::new(17.0, theme::serif()), theme::TEXT);
}

/// Höhe der Balken für die Passwortstärke.
pub(super) const STRENGTH_HEIGHT: f32 = 4.0;

/// Vier Balken für die Passwortstärke, ohne Beschriftung (wie im Entwurf).
pub(super) fn strength_bars(ui: &mut egui::Ui, pw: &str) {
    const WIDTH: f32 = 44.0;
    const GAP: f32 = 4.0;
    let level = generator::strength(pw);
    let (row, response) = ui.allocate_exact_size(egui::vec2(4.0 * WIDTH + 3.0 * GAP, STRENGTH_HEIGHT), Sense::hover());
    for i in 0..4 {
        let left = row.left() + i as f32 * (WIDTH + GAP);
        let bar = Rect::from_min_size(egui::pos2(left, row.top()), egui::vec2(WIDTH, STRENGTH_HEIGHT));
        ui.painter().rect_filled(bar, 2.0, theme::BORDER);
        // Füllt sich von links und leert sich dorthin.
        let filled = motion::switch(ui.ctx(), response.id.with(i), i < level);
        if filled > 0.0 {
            ui.painter().rect_filled(bar.with_max_x(left + WIDTH * filled), 2.0, theme::ACCENT);
        }
    }
}

/// Großer Akzent-Button der Sperrbildschirme, 320 × 44; dreht beim Rechnen einen Kreis.
pub(super) fn unlock_button(ui: &mut egui::Ui, label: &str, busy: bool) -> egui::Response {
    let button = theme::Button::filled(label, 15.0, theme::ACCENT).min_size(egui::vec2(320.0, theme::FIELD_HEIGHT));
    // Text mittig: egui richtet Button-Text nach dem Layout aus.
    let response = ui.vertical_centered_justified(|ui| ui.add_enabled(!busy, button)).inner;
    if busy {
        // Drehender Kreis links im Button, solange Argon2 im Hintergrund rechnet.
        let spot = Rect::from_center_size(
            egui::pos2(response.rect.left() + 26.0, response.rect.center().y),
            egui::vec2(18.0, 18.0),
        );
        egui::Spinner::new().size(18.0).color(theme::ACCENT_TEXT).paint_at(ui, spot);
    }
    response
}

/// Schalter im Stil des Entwurfs: 36 × 20, Akzentgrün, wenn aktiv.
pub(super) fn toggle(ui: &mut egui::Ui, value: &mut bool, label: &str) -> egui::Response {
    let (rect, mut response) = ui.allocate_exact_size(egui::vec2(36.0, 20.0), Sense::click());
    if response.clicked() {
        *value = !*value;
        response.mark_changed();
    }
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Switch, true, *value, label));
    let on = motion::switch(ui.ctx(), response.id.with("on"), *value);
    let over = motion::hover_of(ui, &response);
    let painter = ui.painter();
    let off_fill = motion::mix(theme::BORDER, theme::MUTED, 0.25 * over);
    let on_fill = motion::mix(theme::ACCENT, egui::Color32::WHITE, 0.22 * over);
    painter.rect_filled(rect, 10.0, motion::mix(off_fill, on_fill, on));
    let knob = egui::pos2(egui::lerp(rect.left() + 10.0..=rect.right() - 10.0, on), rect.center().y);
    painter.circle_filled(knob, 8.0, motion::mix(theme::MUTED, theme::ACCENT_TEXT, on));
    response
}

/// Zeile der Einstellungen wie im Entwurf: Text links (15 px, optional Hinweis 13 px darunter),
/// rechts ein Bedienelement, beides senkrecht mittig. Ohne Hinweis 52 px hoch, mit Hinweis 72 px
/// (jeweils 16 px Abstand oben und unten); `min_height` hebt das an, z. B. für 36-px-Buttons.
pub(super) fn setting_row<R>(
    ui: &mut egui::Ui,
    label: &str,
    hint: Option<&str>,
    min_height: f32,
    control: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let text_height: f32 = if hint.is_some() { 40.0 } else { 20.0 };
    let height = (text_height + 32.0).max(min_height);
    ui.horizontal(|ui| {
        ui.set_min_height(height);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.add_space((height - text_height) / 2.0);
            ui.label(RichText::new(label).size(15.0));
            if let Some(hint) = hint {
                ui.label(theme::muted(hint, 13.0));
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), control).inner
    })
    .inner
}

/// Hinweis auf die Verschlüsselung: Schloss, darunter Datei und Format (`file`), rechts die Verfahren.
pub(super) fn encryption_card(ui: &mut egui::Ui, file: &str) {
    theme::plain_card(theme::SURFACE).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.set_min_height(40.0);
            ui.spacing_mut().item_spacing.x = 14.0;
            let (badge, _) = ui.allocate_exact_size(egui::Vec2::splat(40.0), Sense::hover());
            ui.painter().rect_filled(badge, 10.0, theme::ACCENT.gamma_multiply(0.14));
            draw_lock(ui.painter(), badge.center(), theme::ACCENT);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                ui.label(theme::medium("Dein Tresor ist verschlüsselt", 15.0));
                ui.label(theme::muted(file, 13.0).monospace());
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                tag(ui, "XChaCha20-Poly1305");
                tag(ui, "Argon2id");
            });
        });
    });
}

/// Kleines Schild mit Rahmen, 26 px hoch, nicht anklickbar.
fn tag(ui: &mut egui::Ui, text: &str) {
    let width = ui.painter().layout_no_wrap(text.to_owned(), FontId::proportional(13.0), theme::MUTED).size().x;
    let label = ui.add_sized(egui::vec2(width + 20.0, 26.0), egui::Label::new(theme::muted(text, 13.0)).extend());
    ui.painter().rect_stroke(label.rect, 13.0, Stroke::new(1.0_f32, theme::BORDER), StrokeKind::Inside);
}

/// Geschlossenes Schloss, ca. 14 × 17 px.
fn draw_lock(painter: &egui::Painter, c: Pos2, color: Color32) {
    let stroke = Stroke::new(1.5_f32, color);
    let p = |dx: f32, dy: f32| egui::pos2(c.x + dx, c.y + dy);
    icon_frame(painter, Rect::from_min_max(p(-7.5, -1.5), p(7.5, 9.5)), 2.0, stroke);
    // Bügel: zwei gerade Stücke, dazwischen ein Halbkreis.
    let arc = (0..=12).map(|k| {
        let a = std::f32::consts::PI * (1.0 + k as f32 / 12.0);
        p(4.25 * a.cos(), -4.5 + 4.25 * a.sin())
    });
    let shackle = std::iter::once(p(-4.25, -1.0)).chain(arc).chain([p(4.25, -1.0)]);
    painter.add(egui::Shape::line(shackle.collect(), stroke));
    painter.line_segment([p(0.0, 3.0), p(0.0, 5.0)], stroke);
}

/// Zeile mit Schalter rechts. Gibt `true` zurück, wenn er umgelegt wurde.
pub(super) fn toggle_row(ui: &mut egui::Ui, label: &str, hint: Option<&str>, value: &mut bool, height: f32) -> bool {
    setting_row(ui, label, hint, height, |ui| toggle(ui, value, label).changed())
}

/// Längen-Regler in einer Zeile: „Länge“, grüne Spur, Zahl als Griff, 12 und 32 an den Enden.
pub(super) fn length_slider(ui: &mut egui::Ui, value: &mut usize, min: usize, max: usize) -> bool {
    let (rect, response) = ui
        .horizontal(|ui| {
            // Vor dem Text, damit er auf Höhe der Spur steht.
            ui.set_min_height(32.0);
            ui.spacing_mut().item_spacing.x = 20.0;
            ui.label(RichText::new("Länge").size(15.0));
            ui.allocate_exact_size(egui::vec2(ui.available_width(), 32.0), Sense::click_and_drag())
        })
        .inner;
    let y = rect.center().y;
    let track = Rect::from_min_max(egui::pos2(rect.left() + 38.0, y - 2.0), egui::pos2(rect.right() - 38.0, y + 2.0));

    let mut changed = false;
    if response.clicked() || response.dragged() {
        if let Some(pos) = response.interact_pointer_pos() {
            let t = ((pos.x - track.left()) / track.width()).clamp(0.0, 1.0);
            let new = min + (t * (max - min) as f32).round() as usize;
            if new != *value {
                *value = new;
                changed = true;
            }
        }
    }

    response.widget_info(|| egui::WidgetInfo::slider(true, *value as f64, "Länge"));
    // Der Griff gleitet zum neuen Wert, statt von Stufe zu Stufe zu springen.
    let t = motion::glide(ui.ctx(), response.id.with("value"), (*value - min) as f32 / (max - min) as f32);
    let x = track.left() + t * track.width();
    let painter = ui.painter();
    painter.rect_filled(track, 2.0, theme::BORDER);
    painter.rect_filled(Rect::from_min_max(track.left_top(), egui::pos2(x, track.bottom())), 2.0, theme::ACCENT);
    let mono = FontId::monospace(12.0);
    painter.text(egui::pos2(rect.left(), y), Align2::LEFT_CENTER, min.to_string(), mono.clone(), theme::MUTED);
    painter.text(egui::pos2(rect.right(), y), Align2::RIGHT_CENTER, max.to_string(), mono, theme::MUTED);
    let badge = Rect::from_center_size(egui::pos2(x, y), egui::vec2(32.0, 20.0));
    painter.rect_filled(badge, 6.0, theme::TEXT);
    painter.text(
        badge.center(),
        Align2::CENTER_CENTER,
        (*value).to_string(),
        FontId::new(12.0, theme::mono_medium()),
        theme::ACCENT_TEXT,
    );
    changed
}

/// Auswahl der Zeit bis zum automatischen Sperren: alle Stufen nebeneinander, dahinter „Min.“. Die Fläche
/// hinter der gewählten gleitet zur nächsten. Ohne `enabled` ist die Auswahl blass und reagiert nicht.
pub(super) fn lock_time_choice(ui: &mut egui::Ui, chosen: &mut LockAfter, enabled: bool) {
    const CELL: egui::Vec2 = egui::vec2(36.0, 28.0);
    const EDGE: f32 = 4.0;
    // Damit sich die Flächen unter der Maus und hinter der gewählten Zeit nie berühren.
    const GAP: f32 = 2.0;
    let id = egui::Id::unique("lock_time");
    let on = motion::switch(ui.ctx(), id.with("enabled"), enabled);
    ui.scope(|ui| {
        ui.multiply_opacity(egui::lerp(0.4..=1.0, on));
        ui.label(theme::muted("Min.", 13.0));
        let count = LockAfter::CHOICES.len() as f32;
        let size = egui::vec2(CELL.x * count + GAP * (count - 1.0), CELL.y) + egui::Vec2::splat(2.0 * EDGE);
        let (track, _) = ui.allocate_exact_size(size, Sense::hover());
        let cell = |k: f32| Rect::from_min_size(track.min + egui::vec2(EDGE + (CELL.x + GAP) * k, EDGE), CELL);
        let current = LockAfter::CHOICES.iter().position(|c| c == chosen).unwrap_or_default();
        let selected = motion::glide(ui.ctx(), id.with("selected"), current as f32);
        ui.painter().rect_filled(track, 8.0, theme::SURFACE);
        ui.painter().rect_filled(cell(selected), 6.0, theme::ACCENT);
        for (k, choice) in LockAfter::CHOICES.into_iter().enumerate() {
            let rect = cell(k as f32);
            let sense = if enabled { Sense::click() } else { Sense::hover() };
            let response = ui.interact(rect, id.with(k), sense);
            let label = format!("Nach {} sperren", choice.text());
            let is_chosen = choice == *chosen;
            response.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, enabled, is_chosen, &label));
            if enabled {
                let over =
                    motion::hover(ui.ctx(), response.id, (response.hovered() || response.has_focus()) && !is_chosen);
                ui.painter().rect_filled(rect, 6.0, theme::BORDER.gamma_multiply(over));
            }
            // Die Farbe folgt der gleitenden Fläche, damit die Zahl darauf immer lesbar ist.
            let covered = (1.0 - (selected - k as f32).abs()).max(0.0);
            let color = motion::mix(theme::TEXT, theme::ACCENT_TEXT, covered);
            let font = FontId::new(14.0, theme::sans_medium());
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, choice.minutes(), font, color);
            if response.clicked() {
                *chosen = choice;
            }
        }
    });
}
