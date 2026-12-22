//! Kleine Bausteine der Oberfläche: Symbole, Knöpfe, Schalter und Regler.

use aegis_ui::theme;
use eframe::egui::{self, Align, Align2, FontId, Layout, Pos2, Rect, RichText, Sense, Stroke};

use crate::generator;

/// Stärke der Linien in allen gezeichneten Symbolen.
pub(super) const ICON_STROKE: f32 = 1.25;
/// Höhe einer Zeile mit 34-px-Button: 16 px Abstand oben und unten.
pub(super) const BUTTON_ROW_HEIGHT: f32 = 34.0 + 32.0;

#[derive(Clone, Copy)]
pub(super) enum Icon {
    Search,
    List,
    Star,
    StarFilled,
    Key,
    Gear,
    Exit,
    Plus,
    Open,
    Back,
    Close,
    Eye,
    EyeOff,
}

/// Eintrag der Seitenleiste: 36 px hoch, Symbol links, Text 14 px. Eingeklappt nur das Symbol.
pub(super) fn nav_button(ui: &mut egui::Ui, selected: bool, icon: Icon, label: &str, open: bool) -> bool {
    let width = if open { ui.available_width() } else { 36.0 };
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 36.0), Sense::click());
    // Sperren ist im Entwurf rot markiert.
    let color = match icon {
        Icon::Exit => theme::DANGER,
        _ if selected => theme::TEXT,
        _ => theme::MUTED,
    };
    let painter = ui.painter();
    if selected {
        painter.rect_filled(rect, 8.0, theme::SURFACE_HI);
    } else if response.hovered() {
        painter.rect_filled(rect, 8.0, theme::SURFACE);
    }

    let center = if open { egui::pos2(rect.left() + 18.0, rect.center().y) } else { rect.center() };
    draw_icon(painter, icon, center, color);
    if open {
        painter.text(
            egui::pos2(rect.left() + 36.0, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(14.0),
            color,
        );
    }
    response.on_hover_text(label).clicked()
}

/// Symbole als feine Linienzeichnungen, ca. 12 × 12 px. Nur der Stern eines Favoriten ist gefüllt.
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
        Icon::Star | Icon::StarFilled => {
            // Fünf Zacken: außen und innen abwechselnd, die erste Spitze zeigt nach oben.
            let points: Vec<Pos2> = (0..10)
                .map(|k| {
                    let r = if k % 2 == 0 { 6.5 } else { 2.9 };
                    let a = k as f32 * std::f32::consts::PI / 5.0;
                    p(r * a.sin(), 0.5 - r * a.cos())
                })
                .collect();
            if matches!(icon, Icon::StarFilled) {
                // egui füllt nur konvexe Formen, deshalb Dreiecke von der Mitte aus.
                let mut mesh = egui::Mesh::default();
                mesh.colored_vertex(p(0.0, 0.5), color);
                for (k, &point) in (1u32..).zip(&points) {
                    mesh.colored_vertex(point, color);
                    mesh.add_triangle(0, k, k % 10 + 1);
                }
                painter.add(mesh);
            }
            painter.add(egui::Shape::closed_line(points, stroke));
        }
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
        Icon::Eye | Icon::EyeOff => {
            // Mandelform aus zwei Bögen, innen die Iris oder statt ihr ein schräger Strich.
            const HALF: f32 = 6.5;
            let lid = |side: f32| {
                (-8..=8).map(move |k| {
                    let x = k as f32 / 8.0;
                    p(x * HALF * side, side * 4.25 * (1.0 - x * x))
                })
            };
            painter.add(egui::Shape::closed_line(lid(-1.0).chain(lid(1.0)).collect(), stroke));
            if matches!(icon, Icon::EyeOff) {
                painter.line_segment([p(-5.0, 5.0), p(5.0, -5.0)], stroke);
            } else {
                painter.circle_stroke(c, 1.9, stroke);
            }
        }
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
    let response = ui.add_sized(egui::Vec2::splat(size), button.min_size(egui::Vec2::ZERO));
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    draw_icon(ui.painter(), icon, response.rect.center(), color);
    response.on_hover_text(label).clicked()
}

/// Stern zum An- und Abwählen als Favorit, so groß wie der Knopf „Details“ daneben. Ohne Rahmen,
/// damit eine lange Liste ruhig bleibt; beim Überfahren bekommt er eine grüne Fläche.
pub(super) fn star_button(ui: &mut egui::Ui, favorite: bool) -> bool {
    let (icon, color, label) = if favorite {
        (Icon::StarFilled, theme::ACCENT, "Aus Favoriten entfernen")
    } else {
        (Icon::Star, theme::MUTED, "Zu Favoriten hinzufügen")
    };
    let (rect, response) = ui.allocate_exact_size(egui::Vec2::splat(32.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, favorite, label));
    let lit = highlight(ui, rect, &response, theme::ACCENT);
    draw_icon(ui.painter(), icon, rect.center(), if lit { theme::ACCENT } else { color });
    response.on_hover_text(label).clicked()
}

/// Textknopf ohne Rahmen, siehe [`bare_button`].
pub(super) fn text_button(ui: &mut egui::Ui, label: &str, color: egui::Color32, size: f32) -> egui::Response {
    let text = ui.painter().layout_no_wrap(label.to_owned(), FontId::proportional(size), color);
    let (rect, response) = bare_button(ui, text.size(), label, color);
    ui.painter().galley(rect.min, text, color);
    response
}

/// Symbol ohne Rahmen, z. B. in einem Eingabefeld, siehe [`bare_button`].
pub(super) fn bare_icon_button(ui: &mut egui::Ui, icon: Icon, label: &str) -> egui::Response {
    let (rect, response) = bare_button(ui, egui::Vec2::splat(18.0), label, theme::TEXT);
    draw_icon(ui.painter(), icon, rect.center(), theme::TEXT);
    response.on_hover_text(label)
}

/// Platz für einen Knopf ohne Rahmen. Beim Überfahren bekommt er eine Fläche in seiner Farbe, die
/// über den Inhalt hinausragt; der Inhalt selbst bleibt dadurch bündig mit den Feldern daneben.
fn bare_button(ui: &mut egui::Ui, size: egui::Vec2, label: &str, color: egui::Color32) -> (Rect, egui::Response) {
    let (rect, space) = ui.allocate_exact_size(size, Sense::hover());
    // Die ganze Fläche ist anklickbar, nicht nur der Inhalt.
    let area = rect.expand2(egui::vec2(10.0, 5.0));
    let response = ui.interact(area, space.id.with("button"), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    highlight(ui, area, &response, color);
    (rect, response)
}

/// Fläche hinter einem Knopf ohne Rahmen, solange die Maus darauf ist. Sagt, ob sie zu sehen ist.
fn highlight(ui: &egui::Ui, area: Rect, response: &egui::Response, color: egui::Color32) -> bool {
    let lit = response.hovered() || response.has_focus();
    if lit {
        let strength = if response.is_pointer_button_down_on() { 0.35 } else { 0.22 };
        ui.painter().rect_filled(area, 8.0, color.gamma_multiply(strength));
    }
    lit
}

pub(super) fn avatar(ui: &mut egui::Ui, title: &str) {
    let letter = title.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_else(|| "?".into());
    // Fest 36 × 36 gezeichnet, damit die Zeile nicht die ganze Breite einnimmt.
    let (rect, _) = ui.allocate_exact_size(egui::vec2(36.0, 36.0), Sense::hover());
    ui.painter().rect_filled(rect, 8.0, theme::PANEL);
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, letter, FontId::new(17.0, theme::serif()), theme::TEXT);
}

/// Vier Balken für die Passwortstärke, ohne Beschriftung (wie im Entwurf).
pub(super) fn strength_bars(ui: &mut egui::Ui, pw: &str, bar_width: f32) {
    let level = generator::strength(pw);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for i in 0..4 {
            let color = if i < level { theme::ACCENT } else { theme::BORDER };
            let (rect, _) = ui.allocate_exact_size(egui::vec2(bar_width, 4.0), Sense::hover());
            ui.painter().rect_filled(rect, 2.0, color);
        }
    });
}

/// Großer Akzent-Button der Sperrbildschirme, 320 × 44; dreht beim Rechnen einen Kreis.
pub(super) fn unlock_button(ui: &mut egui::Ui, label: &str, busy: bool) -> egui::Response {
    let button = egui::Button::new(theme::medium(label, 15.0).color(theme::ACCENT_TEXT))
        .fill(theme::ACCENT)
        .stroke(Stroke::NONE)
        .min_size(egui::vec2(320.0, 44.0));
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
pub(super) fn toggle(ui: &mut egui::Ui, value: &mut bool) -> egui::Response {
    let (rect, mut response) = ui.allocate_exact_size(egui::vec2(36.0, 20.0), Sense::click());
    if response.clicked() {
        *value = !*value;
        response.mark_changed();
    }
    let painter = ui.painter();
    let (fill, knob, knob_x) = if *value {
        (theme::ACCENT, theme::ACCENT_TEXT, rect.right() - 10.0)
    } else {
        (theme::BORDER, theme::MUTED, rect.left() + 10.0)
    };
    painter.rect_filled(rect, 10.0, fill);
    painter.circle_filled(egui::pos2(knob_x, rect.center().y), 8.0, knob);
    response
}

/// Zeile der Einstellungen wie im Entwurf: Text links (15 px, optional Hinweis 13 px darunter),
/// rechts ein Bedienelement, beides senkrecht mittig. Ohne Hinweis 52 px hoch, mit Hinweis 72 px
/// (jeweils 16 px Abstand oben und unten); `min_height` hebt das an, z. B. für 34-px-Buttons.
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

/// Zeile mit Schalter rechts. Gibt `true` zurück, wenn er umgelegt wurde.
pub(super) fn toggle_row(ui: &mut egui::Ui, label: &str, hint: Option<&str>, value: &mut bool, height: f32) -> bool {
    setting_row(ui, label, hint, height, |ui| toggle(ui, value).changed())
}

/// Button in einer Einstellungszeile, 34 px hoch wie im Entwurf.
pub(super) fn row_button(text: &str) -> egui::Button<'static> {
    theme::secondary_button(text).min_size(egui::vec2(0.0, 34.0))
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

    let t = (*value - min) as f32 / (max - min) as f32;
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
