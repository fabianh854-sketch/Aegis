//! Ansicht „Passwortgenerator“.

use aegis_ui::theme;
use eframe::egui::{self, Align, Layout, Margin, RichText};
use zeroize::Zeroizing;

use super::{
    widgets::{length_slider, strength_bars, toggle_row},
    AegisApp,
};
use crate::generator;

impl AegisApp {
    pub(super) fn regenerate(&mut self) {
        self.gen_password = Zeroizing::new(generator::generate(&self.gen_opts).unwrap_or_default());
    }

    pub(super) fn generator_view(&mut self, ui: &mut egui::Ui) {
        let mut regenerate = false;
        let mut copy = false;
        ui.label(theme::heading("Passwortgenerator", 28.0));
        ui.add_space(4.0);

        theme::plain_card(theme::SURFACE_HI, Margin::same(18.0)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 14.0;
            let shown = if self.gen_password.is_empty() {
                "Mindestens eine Zeichengruppe wählen".to_string()
            } else {
                self.gen_password.to_string()
            };
            // Nicht markierbar, sonst kopiert Strg+C an der geschützten Zwischenablage vorbei.
            let text = RichText::new(shown).size(22.0).family(theme::mono_medium());
            ui.add(egui::Label::new(text).selectable(false));
            ui.horizontal(|ui| {
                // Balken auf Höhe der 36 px hohen Buttons.
                ui.vertical(|ui| {
                    ui.add_space(16.0);
                    strength_bars(ui, &self.gen_password, 40.0);
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if ui.add(theme::accent_button("Kopieren")).clicked() {
                        copy = true;
                    }
                    if ui.add(theme::secondary_button("Neu erzeugen")).clicked() {
                        regenerate = true;
                    }
                });
            });
        });
        ui.add_space(4.0);

        ui.spacing_mut().item_spacing.y = 0.0;
        regenerate |= length_slider(ui, &mut self.gen_opts.length, 12, 32);
        regenerate |= toggle_row(ui, "Großbuchstaben", None, &mut self.gen_opts.upper, 40.0);
        regenerate |= toggle_row(ui, "Kleinbuchstaben", None, &mut self.gen_opts.lower, 40.0);
        regenerate |= toggle_row(ui, "Zahlen", None, &mut self.gen_opts.digits, 40.0);
        regenerate |= toggle_row(ui, "Symbole", None, &mut self.gen_opts.symbols, 40.0);
        regenerate |=
            toggle_row(ui, "Mehrdeutige Zeichen ausschließen", None, &mut self.gen_opts.exclude_ambiguous, 40.0);

        if copy {
            let secret = self.gen_password.clone();
            self.copy_secret(ui.ctx(), &secret);
        }
        if regenerate {
            self.regenerate();
        }
    }
}
