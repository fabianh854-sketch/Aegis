//! Ansicht „Passwortgenerator“.

use aegis_ui::{motion, theme};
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

        // Passwort und Länge stehen fest, nur die übrigen Einstellungen darunter scrollen.
        theme::plain_card(theme::SURFACE_HI, Margin::symmetric(18.0, 14.0)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 10.0;
            let shown = if self.gen_password.is_empty() {
                "Mindestens eine Zeichengruppe wählen".to_string()
            } else {
                self.gen_password.to_string()
            };
            // Nicht markierbar, sonst kopiert Strg+C an der geschützten Zwischenablage vorbei.
            let opacity = motion::appear(ui.ctx(), egui::Id::new("generated"), self.gen_count);
            let color = theme::TEXT.gamma_multiply(opacity);
            let text = RichText::new(shown).size(20.0).family(theme::mono_medium()).color(color);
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
                        self.gen_count = self.gen_count.wrapping_add(1);
                    }
                });
            });
        });
        regenerate |= length_slider(ui, &mut self.gen_opts.length, 12, 32);

        theme::scroll_area(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let opts = &mut self.gen_opts;
            for (label, value) in [
                ("Großbuchstaben", &mut opts.upper),
                ("Kleinbuchstaben", &mut opts.lower),
                ("Zahlen", &mut opts.digits),
                ("Symbole", &mut opts.symbols),
                ("Mehrdeutige Zeichen ausschließen", &mut opts.exclude_ambiguous),
            ] {
                regenerate |= toggle_row(ui, label, None, value, 0.0);
            }
        });

        if copy {
            let secret = self.gen_password.clone();
            self.copy_secret(ui.ctx(), &secret);
        }
        if regenerate {
            self.regenerate();
        }
    }
}
