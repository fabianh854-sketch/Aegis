//! Eigene Titelleiste: Logo, Seitenleisten-Knopf, Meldungen und Fensterknöpfe.

use aegis_ui::{motion, theme, window_buttons};
use eframe::egui::{
    self, Align2, FontId, Layout, Pos2, Rect, RichText, Rounding, Sense, Stroke, UiBuilder, ViewportCommand,
};

use super::widgets::ICON_STROKE;

pub(super) const TITLE_BAR_HEIGHT: f32 = 40.0;

/// Eine Meldung in ihrer kurzen Fassung, die neben einem Symbol steht und danach hineingleitet.
pub(super) struct StatusLine<'a> {
    pub(super) text: &'a str,
    pub(super) error: bool,
    /// Beim Erscheinen 0 bis 1.
    pub(super) opacity: f32,
    /// 0, solange sie steht, bis 1, wenn sie im Symbol bei `goal` angekommen ist.
    pub(super) leaving: f32,
    pub(super) goal: Pos2,
}

/// Titelleiste wie im Entwurf: Logo, „Aegis“ und Version links, Minimieren und Schließen rechts.
/// `sidebar_toggle: Some(offen)` zeigt rechts neben der Version den Seitenleisten-Knopf.
/// Gibt zurück, ob er geklickt wurde, und wo links der freie Bereich beginnt.
pub(super) fn title_bar(
    ui: &mut egui::Ui,
    rect: Rect,
    mark: egui::TextureId,
    sidebar_toggle: Option<bool>,
) -> (bool, f32) {
    let drag = ui.interact(rect, egui::Id::new("title_bar"), Sense::click_and_drag());
    if drag.drag_started_by(egui::PointerButton::Primary) {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    }

    window_buttons::show(ui, rect, true);

    let painter = ui.painter();
    // Mini-Schild (32 px Bild, auf 16 px gezeichnet, damit es auch bei hoher Auflösung scharf bleibt).
    let logo = Rect::from_min_size(egui::pos2(rect.left() + 13.0, rect.center().y - 8.0), egui::vec2(16.0, 16.0));
    let full = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
    painter.image(mark, logo, full, egui::Color32::WHITE);
    let name = painter.text(
        egui::pos2(logo.right() + 8.0, rect.center().y),
        Align2::LEFT_CENTER,
        "Aegis",
        FontId::proportional(12.0),
        theme::MUTED,
    );
    // Version gedämpft in Monospace, damit sie sich vom Namen absetzt.
    let version = painter.text(
        egui::pos2(name.right() + 6.0, rect.center().y + 0.5),
        Align2::LEFT_CENTER,
        app_version(),
        FontId::monospace(11.0),
        theme::MUTED.gamma_multiply(0.6),
    );
    let mut left_end = version.right();

    let mut toggled = false;
    if let Some(open) = sidebar_toggle {
        // 28 × 28, rahmenlos wie die Navigation; Hover-Fläche in derselben Farbe wie bei Minimieren.
        let spot =
            Rect::from_center_size(egui::pos2(version.right() + 12.0 + 14.0, rect.center().y), egui::vec2(28.0, 28.0));
        left_end = spot.right();
        let label = if open { "Seitenleiste einklappen" } else { "Seitenleiste ausklappen" };
        let response = ui.interact(spot, egui::Id::new("sidebar_toggle"), Sense::click()).on_hover_text(label);
        let over = motion::hover_of(ui, &response);
        let open = motion::switch(ui.ctx(), response.id, open);
        let painter = ui.painter();
        painter.rect_filled(spot, 6.0, theme::SURFACE_HI.gamma_multiply(over));
        draw_sidebar_icon(painter, spot.center(), open, motion::mix(theme::MUTED, theme::TEXT, over));
        toggled = response.clicked();
    }

    (toggled, left_end)
}

/// Version dieses Builds, z. B. „v0.3.2“.
pub(super) fn app_version() -> String {
    format!("v{}", env!("CARGO_PKG_VERSION"))
}

/// Die Meldung (z. B. „Gespeichert“) in `area`, dem freien Platz neben dem Symbol. `layout` legt fest,
/// auf welcher Seite sie beginnt.
pub(super) fn status_line(ui: &mut egui::Ui, area: Rect, layout: Layout, status: StatusLine) {
    if status.text.is_empty() {
        return;
    }
    let mut ui = ui.new_child(UiBuilder::new().max_rect(area).layout(layout));
    // Zieht sich in das Symbol zusammen und verblasst erst auf dem letzten Stück.
    let opacity = status.opacity * ((1.0 - status.leaving) / 0.5).min(1.0);
    motion::toward(&mut ui, opacity, 1.0 - status.leaving, status.goal, |ui| {
        let color = if status.error { theme::DANGER } else { theme::MUTED };
        ui.add(egui::Label::new(RichText::new(status.text).size(12.0).color(color)).truncate());
    });
}

/// Mini-Schild aus `assets/icon/aegis-mark-32.png` (erzeugt aus `aegis-mark.svg`).
pub(super) fn title_mark_image() -> egui::ColorImage {
    // Fest eingebettet: Ein Dekodierfehler wäre ein kaputter Build, kein Laufzeitfall.
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../../assets/icon/aegis-mark-32.png"))
        .expect("eingebettetes Mini-Schild ist ein gültiges PNG");
    egui::ColorImage::from_rgba_unmultiplied([icon.width as usize, icon.height as usize], &icon.rgba)
}

/// Seitenleisten-Symbol: Fensterrahmen mit linker Spalte, die sich füllt, wenn die Leiste aufgeht.
fn draw_sidebar_icon(painter: &egui::Painter, c: Pos2, open: f32, color: egui::Color32) {
    let frame = Rect::from_center_size(c, egui::vec2(14.0, 11.0));
    let divider = frame.left() + 4.5;
    if open > 0.0 {
        let column = Rect::from_min_max(frame.left_top(), egui::pos2(divider, frame.bottom()));
        painter.rect_filled(column, Rounding { nw: 2.5, sw: 2.5, ..Rounding::ZERO }, color.gamma_multiply(0.6 * open));
    }
    let stroke = Stroke::new(ICON_STROKE, color);
    painter.rect_stroke(frame, 2.5, stroke);
    painter.line_segment([egui::pos2(divider, frame.top()), egui::pos2(divider, frame.bottom())], stroke);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_mark_is_32_square() {
        assert_eq!(title_mark_image().size, [32, 32]);
    }

    #[test]
    fn version_label_matches_cargo() {
        assert_eq!(app_version(), format!("v{}", env!("CARGO_PKG_VERSION")));
    }
}
