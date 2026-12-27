//! Bausteine der Seiten: Überschrift, Kontrollkästchen, Fortschritt, Fehlerkarte.

use aegis_ui::theme;
use eframe::egui::{self, Color32, Rect, RichText, Sense, Stroke, StrokeKind};

pub(super) fn check_mark(painter: &egui::Painter, c: egui::Pos2, size: f32, color: Color32) {
    let stroke = Stroke::new(1.6_f32, color);
    painter.line_segment([c + egui::vec2(-size * 0.9, 0.0), c + egui::vec2(-size * 0.2, size * 0.7)], stroke);
    painter.line_segment([c + egui::vec2(-size * 0.2, size * 0.7), c + egui::vec2(size, -size * 0.7)], stroke);
}

/// Fortschrittsbalken 6 px, Akzentgrün; `moving` lässt einen hellen Glanz darüber laufen.
pub(super) fn progress_bar(ui: &mut egui::Ui, fraction: f32, moving: bool) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 6.0), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 3.0, theme::BORDER);
    let filled =
        Rect::from_min_max(rect.min, egui::pos2(rect.left() + rect.width() * fraction.clamp(0.0, 1.0), rect.bottom()));
    painter.rect_filled(filled, 3.0, theme::ACCENT);
    if moving && fraction < 1.0 {
        let t = (ui.input(|i| i.time) * 0.8).fract() as f32;
        let x = filled.left() + filled.width() * t;
        let glow =
            Rect::from_center_size(egui::pos2(x, rect.center().y), egui::vec2(40.0, rect.height())).intersect(filled);
        painter.rect_filled(glow, 3.0, Color32::from_white_alpha(40));
        ui.ctx().request_repaint();
    }
}

#[derive(Clone, Copy)]
pub(super) enum StepState {
    Pending,
    Running,
    Done,
}

pub(super) fn step_line(ui: &mut egui::Ui, text: &str, state: StepState) {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(18.0, 22.0), Sense::hover());
        let c = rect.center();
        match state {
            StepState::Done => {
                ui.painter().circle_filled(c, 8.0, theme::ACCENT);
                check_mark(ui.painter(), c, 4.0, theme::ACCENT_TEXT);
            }
            StepState::Running => {
                egui::Spinner::new()
                    .size(14.0)
                    .color(theme::ACCENT)
                    .paint_at(ui, Rect::from_center_size(c, egui::vec2(14.0, 14.0)));
            }
            StepState::Pending => {
                ui.painter().circle_stroke(c, 7.5, Stroke::new(1.0_f32, theme::BORDER));
            }
        }
        let color = if matches!(state, StepState::Pending) { theme::MUTED } else { theme::TEXT };
        ui.label(RichText::new(text).size(14.0).color(color));
    });
}

pub(super) fn error_card(ui: &mut egui::Ui, text: &str) {
    theme::danger_card().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new(text).size(14.0).color(theme::DANGER));
    });
}

/// Überschrift jeder Seite, darunter optional ein erklärender Satz; danach immer derselbe Abstand.
pub(super) fn page_header(ui: &mut egui::Ui, title: &str, subtitle: Option<&str>) {
    ui.label(theme::page_title(title));
    if let Some(subtitle) = subtitle {
        ui.add_space(4.0);
        ui.label(theme::muted(subtitle, 14.0));
    }
    ui.add_space(12.0);
}

/// Kontrollkästchen wie in Windows-Installern: 18 px Kästchen, Text direkt daneben, die ganze
/// Zeile ist anklickbar. Optionaler Hinweis darunter, eingerückt unter den Text.
pub(super) fn checkbox(ui: &mut egui::Ui, value: &mut bool, label: &str, hint: Option<&str>) {
    let response = ui
        .horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let (rect, mut response) = ui.allocate_exact_size(egui::vec2(18.0, 18.0), Sense::click());
            response.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, *value, label));
            let text = ui
                .vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.set_max_width(ui.available_width());
                    let mut r = ui.add(egui::Label::new(RichText::new(label).size(14.0)).sense(Sense::click()));
                    if let Some(hint) = hint {
                        r = r.union(ui.add(egui::Label::new(theme::muted(hint, 13.0)).sense(Sense::click())));
                    }
                    r
                })
                .inner;
            response = response.union(text);
            let box_rect = Rect::from_center_size(rect.center(), egui::vec2(18.0, 18.0));
            let hovered = response.hovered();
            let painter = ui.painter();
            if *value {
                painter.rect_filled(box_rect, 4.0, theme::ACCENT);
                check_mark(painter, box_rect.center(), 4.5, theme::ACCENT_TEXT);
            } else {
                painter.rect_filled(box_rect, 4.0, theme::SURFACE);
                painter.rect_stroke(
                    box_rect,
                    4.0,
                    Stroke::new(1.0_f32, if hovered { theme::MUTED } else { theme::BORDER }),
                    StrokeKind::Inside,
                );
            }
            response
        })
        .inner;
    if response.clicked() {
        *value = !*value;
    }
    ui.add_space(10.0);
}
