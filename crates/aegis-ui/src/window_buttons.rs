//! Minimieren und Schließen in der eigenen Titelleiste von App und Installer.

use eframe::egui::{self, Color32, Rect, Sense, Stroke, ViewportCommand};

use crate::{motion, theme};

/// Platz für beide Knöpfe rechts in der Titelleiste.
pub const WIDTH: f32 = 64.0;
/// Seitenlänge der Fläche beim Überfahren, so hoch wie die Hinweise in der Titelleiste.
const SPOT: f32 = 24.0;
/// Halbe Breite der Symbole.
const HALF: f32 = 3.75;
/// Linienstärke wie bei den übrigen Symbolen.
const STROKE: f32 = 1.25;

/// Zeichnet beide Knöpfe an den rechten Rand der Titelleiste `bar` und führt Klicks aus.
/// `closable: false` sperrt das Schließen, z. B. während der Installation.
pub fn show(ui: &mut egui::Ui, bar: Rect, closable: bool) {
    // Anklickbar ist die ganze Höhe der Leiste bis in die Fensterecke, nicht nur die kleine Fläche.
    let split = bar.right() - 36.0;
    let close = Rect::from_min_max(egui::pos2(split, bar.top()), bar.max);
    let minimize = Rect::from_min_max(egui::pos2(bar.right() - WIDTH, bar.top()), egui::pos2(split, bar.bottom()));
    let y = bar.center().y;

    let button = |id: &str, area: Rect, x: f32, enabled: bool, name: &str, hover: (Color32, Color32)| {
        let response = ui.interact(area, egui::Id::unique(id), if enabled { Sense::click() } else { Sense::hover() });
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, name));
        let over = motion::hover(ui.ctx(), response.id, enabled && response.hovered());
        let fill = motion::mix(Color32::TRANSPARENT, hover.0, over);
        let color = if enabled { motion::mix(theme::MUTED, hover.1, over) } else { theme::BORDER };
        let center = egui::pos2(x, y);
        ui.painter().rect_filled(Rect::from_center_size(center, egui::Vec2::splat(SPOT)), 6.0, fill);
        (response.clicked(), center, Stroke::new(STROKE, color))
    };

    let hover = (theme::SURFACE_HI, theme::TEXT);
    let (clicked, c, line) = button("title_minimize", minimize, bar.right() - 50.0, true, "Minimieren", hover);
    ui.painter().line_segment([c - egui::vec2(HALF, 0.0), c + egui::vec2(HALF, 0.0)], line);
    if clicked {
        ui.ctx().send_viewport_cmd(ViewportCommand::Minimized(true));
    }

    let hover = (theme::DANGER.gamma_multiply(0.22), theme::DANGER);
    let (clicked, c, line) = button("title_close", close, bar.right() - 22.0, closable, "Fenster schließen", hover);
    ui.painter().line_segment([c + egui::vec2(-HALF, -HALF), c + egui::vec2(HALF, HALF)], line);
    ui.painter().line_segment([c + egui::vec2(-HALF, HALF), c + egui::vec2(HALF, -HALF)], line);
    if clicked {
        ui.ctx().send_viewport_cmd(ViewportCommand::Close);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::run_ui;

    const BAR: Rect = Rect { min: egui::pos2(0.0, 0.0), max: egui::pos2(880.0, 40.0) };

    /// Fährt zu `pos`, klickt und gibt die Befehle an das Fenster zurück.
    fn click(pos: egui::Pos2, closable: bool) -> Vec<ViewportCommand> {
        let ctx = egui::Context::default();
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let mut commands = Vec::new();
        for event in [egui::Event::PointerMoved(pos), button(true), button(false)] {
            let input = egui::RawInput { screen_rect: Some(BAR), events: vec![event], ..Default::default() };
            let out = run_ui(&ctx, input, |ui| {
                egui::CentralPanel::default().show(ui, |ui| show(ui, BAR, closable));
            });
            commands.extend(out.viewport_output.into_values().flat_map(|v| v.commands));
        }
        commands.retain(|c| !matches!(c, ViewportCommand::SetTheme(_))); // schickt egui beim ersten Mal selbst
        commands
    }

    #[test]
    fn buttons_minimize_and_close() {
        let (minimize, close) = (egui::pos2(830.0, 20.0), egui::pos2(858.0, 20.0));
        assert_eq!(click(minimize, true), [ViewportCommand::Minimized(true)]);
        assert_eq!(click(close, true), [ViewportCommand::Close]);
        // Auch ganz in der Ecke, wo die kleine Fläche schon zu Ende ist.
        assert_eq!(click(egui::pos2(878.0, 2.0), true), [ViewportCommand::Close]);
        // Während der Installation lässt sich das Fenster nicht schließen, aber minimieren.
        assert_eq!(click(close, false), []);
        assert_eq!(click(minimize, false), [ViewportCommand::Minimized(true)]);
    }
}
