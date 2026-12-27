//! Rahmen um die Seiten: Titelleiste, Seitenleiste mit den Schritten und Knopfzeile.

use aegis_ui::{icons, theme, window_buttons};
use eframe::egui::{self, Align, Align2, Color32, FontId, Layout, Rect, Sense, Stroke, UiBuilder, ViewportCommand};

use super::{widgets::check_mark, Mode, Page, Wizard};

const TITLE_BAR_HEIGHT: f32 = 40.0;
/// Wie die aufgeklappte Seitenleiste der App.
const SIDEBAR_WIDTH: f32 = 220.0;
/// Innenabstand des Inhalts wie in der App (links/rechts, oben).
const CONTENT_PADDING: egui::Vec2 = egui::vec2(32.0, 28.0);
/// Knopfzeile: 36 px hoch, 24 px über dem unteren Rand, 16 px Luft zum Inhalt darüber.
const BUTTON_HEIGHT: f32 = 36.0;
const BUTTON_BOTTOM: f32 = 24.0;
const BUTTON_GAP: f32 = 16.0;

const INSTALL_STEPS: [&str; 5] = ["Willkommen", "Lizenz", "Optionen", "Installation", "Fertig"];
const UNINSTALL_STEPS: [&str; 3] = ["Bestätigen", "Entfernen", "Fertig"];

impl Wizard {
    /// Zeichnet das ganze Fenster.
    pub(super) fn window(&mut self, ui: &mut egui::Ui) {
        let mark = self
            .mark
            .get_or_insert_with(|| ui.ctx().load_texture("mark", icons::mark_image(), egui::TextureOptions::LINEAR))
            .id();
        egui::CentralPanel::default().frame(theme::window()).show(ui, |ui| {
            let rect = ui.max_rect();
            let title = Rect::from_min_size(rect.min, egui::vec2(rect.width(), TITLE_BAR_HEIGHT));
            title_bar(ui, title, mark, &self.version(), !self.busy());

            let body = Rect::from_min_max(egui::pos2(rect.left(), title.bottom()), rect.max);
            let side = Rect::from_min_size(body.min, egui::vec2(SIDEBAR_WIDTH, body.height()));
            self.sidebar(ui, side);

            // Keine Trennlinien wie in der App: Seitenleiste, Inhalt und Knöpfe trennt nur der Abstand.
            let main = Rect::from_min_max(egui::pos2(side.right(), body.top()), body.max);
            let buttons = Rect::from_min_max(
                egui::pos2(main.left() + CONTENT_PADDING.x, main.bottom() - BUTTON_BOTTOM - BUTTON_HEIGHT),
                egui::pos2(main.right() - CONTENT_PADDING.x, main.bottom() - BUTTON_BOTTOM),
            );
            let content = Rect::from_min_max(
                main.min + CONTENT_PADDING,
                egui::pos2(main.right() - CONTENT_PADDING.x, buttons.top() - BUTTON_GAP),
            );
            let mut content_ui = ui.new_child(UiBuilder::new().max_rect(content).layout(Layout::top_down(Align::Min)));
            // Nie in die Knopfzeile zeichnen, auch wenn eine Seite einmal zu lang wird.
            content_ui.set_clip_rect(content.expand2(egui::vec2(8.0, 4.0)));
            content_ui.spacing_mut().item_spacing.y = 8.0;
            self.page_content(&mut content_ui);
            self.footer(ui, buttons);
        });
    }

    fn steps(&self) -> (&'static [&'static str], usize) {
        match self.page {
            Page::Welcome => (&INSTALL_STEPS, 0),
            Page::License => (&INSTALL_STEPS, 1),
            Page::Options => (&INSTALL_STEPS, 2),
            Page::Progress => (&INSTALL_STEPS, 3),
            Page::Done => (&INSTALL_STEPS, 4),
            Page::UninstallConfirm => (&UNINSTALL_STEPS, 0),
            Page::UninstallProgress => (&UNINSTALL_STEPS, 1),
            Page::UninstallDone => (&UNINSTALL_STEPS, 2),
        }
    }

    /// Linke Spalte wie die Seitenleiste der App: ohne eigene Fläche und ohne Rand, der aktuelle
    /// Schritt mit runder Auswahlfläche (36 px hoch, Symbol links, Text 14 px).
    fn sidebar(&self, ui: &mut egui::Ui, rect: Rect) {
        // Oben auf Höhe der Seitenüberschrift; das Schild steht schon in der Titelleiste.
        let inner =
            Rect::from_min_max(rect.min + egui::vec2(14.0, CONTENT_PADDING.y), rect.max - egui::vec2(14.0, 20.0));
        let mut ui = ui.new_child(UiBuilder::new().max_rect(inner).layout(Layout::top_down(Align::Min)));
        // Kopf eingerückt wie die Symbole der Schritte darunter.
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(theme::heading("Aegis", 22.0));
                let subtitle =
                    if matches!(self.mode, Mode::Uninstall { .. }) { "Deinstallation" } else { "Installation" };
                ui.label(theme::muted(subtitle, 13.0));
            });
        });
        ui.add_space(24.0);

        ui.spacing_mut().item_spacing.y = 2.0;
        let (steps, current) = self.steps();
        let failed = matches!(self.outcome, Some(Err(_)));
        for (i, name) in steps.iter().enumerate() {
            let (row, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 36.0), Sense::hover());
            let dot = egui::pos2(row.left() + 18.0, row.center().y);
            let done = i < current || (i == current && i + 1 == steps.len() && !failed);
            let painter = ui.painter();
            if i == current {
                painter.rect_filled(row, 8.0, theme::SURFACE_HI);
            }
            let color = if i == current {
                theme::TEXT
            } else if done {
                theme::MUTED
            } else {
                theme::MUTED.gamma_multiply(0.6)
            };
            if done {
                painter.circle_filled(dot, 8.0, theme::ACCENT);
                check_mark(painter, dot, 4.0, theme::ACCENT_TEXT);
            } else if i == current {
                painter.circle_stroke(
                    dot,
                    7.5,
                    Stroke::new(1.5_f32, if failed { theme::DANGER } else { theme::ACCENT }),
                );
                painter.circle_filled(dot, 3.0, if failed { theme::DANGER } else { theme::ACCENT });
            } else {
                painter.circle_stroke(dot, 7.5, Stroke::new(1.0_f32, theme::BORDER));
            }
            painter.text(
                egui::pos2(row.left() + 36.0, row.center().y),
                Align2::LEFT_CENTER,
                *name,
                FontId::proportional(14.0),
                color,
            );
        }
    }

    /// Knopfzeile unten rechts, bündig mit dem Inhalt, wie bei Windows-Installern: „Zurück“,
    /// Hauptaktion und mit etwas Abstand „Abbrechen“. Alle Knöpfe gleich hoch und mindestens gleich breit.
    fn footer(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let mut bar = ui.new_child(UiBuilder::new().max_rect(rect).layout(Layout::right_to_left(Align::Center)));
        bar.spacing_mut().item_spacing.x = 8.0;
        let ctx = bar.ctx().clone();
        let ui = &mut bar;
        let size = egui::vec2(104.0, 36.0);
        let primary = |text: &str| theme::accent_button(text).min_size(size);
        let secondary = |text: &str| theme::secondary_button(text).min_size(size);

        let payload_ok = self.payload.is_ok() && self.places.is_ok();
        let failed = matches!(self.outcome, Some(Err(_)));
        // Von rechts nach links: zuerst „Abbrechen“, dann Abstand, dann Hauptaktion, dann „Zurück“.
        let cancel = |ui: &mut egui::Ui, ctx: &egui::Context| {
            if ui.add(secondary("Abbrechen")).clicked() {
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            ui.add_space(8.0);
        };
        match self.page {
            Page::Welcome => {
                if payload_ok {
                    cancel(ui, &ctx);
                    if ui.add(primary("Weiter")).clicked() {
                        self.page = Page::License;
                    }
                } else if ui.add(primary("Schließen")).clicked() {
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
            }
            Page::License => {
                cancel(ui, &ctx);
                if ui.add_enabled(self.accepted, primary("Weiter")).clicked() {
                    self.page = Page::Options;
                }
                if ui.add(secondary("Zurück")).clicked() {
                    self.page = Page::Welcome;
                }
            }
            Page::Options => {
                cancel(ui, &ctx);
                let label = if self.existing.is_some() { "Aktualisieren" } else { "Installieren" };
                if ui.add_enabled(!self.dir_text.trim().is_empty(), primary(label)).clicked() {
                    self.start_install(&ctx);
                }
                if ui.add(secondary("Zurück")).clicked() {
                    self.page = Page::License;
                }
            }
            Page::Progress | Page::UninstallProgress => {
                // Während der Arbeit nichts anklickbar; ein ausgegrauter Knopf hält die Leiste ruhig.
                ui.add_enabled(false, secondary("Abbrechen"));
            }
            Page::Done if failed => {
                if ui.add(secondary("Schließen")).clicked() {
                    self.finish(&ctx);
                }
                ui.add_space(8.0);
                if ui.add(primary("Zurück")).clicked() {
                    self.outcome = None;
                    self.page = Page::Options;
                }
            }
            Page::Done => {
                if ui.add(primary("Fertigstellen")).clicked() {
                    self.finish(&ctx);
                }
            }
            Page::UninstallConfirm => {
                cancel(ui, &ctx);
                let (label, fill) = if self.remove_data {
                    ("Alles löschen", theme::DANGER)
                } else {
                    ("Deinstallieren", theme::ACCENT)
                };
                let button = theme::Button::filled(label, 14.0, fill).min_size(size);
                if ui.add_enabled(self.places.is_ok(), button).clicked() {
                    self.start_uninstall(&ctx);
                }
            }
            Page::UninstallDone if failed => {
                if ui.add(secondary("Schließen")).clicked() {
                    self.finish(&ctx);
                }
                ui.add_space(8.0);
                // Typisch: Aegis lief noch. Nach dem Schließen von Aegis direkt noch einmal.
                if ui.add(primary("Erneut versuchen")).clicked() {
                    self.outcome = None;
                    self.page = Page::UninstallConfirm;
                }
            }
            Page::UninstallDone => {
                if ui.add(primary("Schließen")).clicked() {
                    self.finish(&ctx);
                }
            }
        }
    }
}

/// Titelleiste: Schild, „Aegis Setup“ und Version links, Minimieren und Schließen rechts.
pub(super) fn title_bar(ui: &mut egui::Ui, rect: Rect, mark: egui::TextureId, version: &str, closable: bool) {
    let drag = ui.interact(rect, egui::Id::unique("title_bar"), Sense::click_and_drag());
    drag.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TitleBar, true, "Aegis Setup"));
    if drag.drag_started_by(egui::PointerButton::Primary) {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    }
    window_buttons::show(ui, rect, closable);

    let painter = ui.painter();
    let logo = Rect::from_min_size(egui::pos2(rect.left() + 13.0, rect.center().y - 8.0), egui::vec2(16.0, 16.0));
    painter.image(mark, logo, Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
    let name = painter.text(
        egui::pos2(logo.right() + 8.0, rect.center().y),
        Align2::LEFT_CENTER,
        "Aegis Setup",
        FontId::proportional(12.0),
        theme::MUTED,
    );
    painter.text(
        egui::pos2(name.right() + 6.0, rect.center().y + 0.5),
        Align2::LEFT_CENTER,
        version,
        FontId::monospace(11.0),
        theme::MUTED.gamma_multiply(0.6),
    );
}
