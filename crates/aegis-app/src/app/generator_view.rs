//! Ansicht „Passwortgenerator“.

use aegis_ui::{motion, theme};
use eframe::egui::{self, Align, Layout, RichText};
use zeroize::Zeroizing;

use super::{
    widgets::{length_slider, strength_bars, toggle_row, HEADER_GAP, STRENGTH_HEIGHT},
    AegisApp,
};
use crate::generator;

/// Einstellungen des Generators und das zuletzt erzeugte Passwort.
pub(super) struct Generated {
    pub(super) options: generator::Options,
    pub(super) password: Zeroizing<String>,
    /// Zählt „Neu erzeugen“, damit sich das neue Passwort einblendet.
    count: u32,
}

impl Default for Generated {
    fn default() -> Self {
        let options = generator::Options::default();
        let password = Zeroizing::new(generator::generate(&options).unwrap_or_default());
        Self { options, password, count: 0 }
    }
}

impl AegisApp {
    pub(super) fn regenerate(&mut self) {
        self.generated.password = Zeroizing::new(generator::generate(&self.generated.options).unwrap_or_default());
    }

    pub(super) fn generator_view(&mut self, ui: &mut egui::Ui) {
        let mut regenerate = false;
        let mut copy = false;
        ui.label(theme::page_title("Passwortgenerator"));
        ui.add_space(HEADER_GAP);

        // Passwort und Länge stehen fest, nur die übrigen Einstellungen darunter scrollen.
        theme::plain_card(theme::SURFACE_HI).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let shown = if self.generated.password.is_empty() {
                "Mindestens eine Zeichengruppe wählen".to_string()
            } else {
                self.generated.password.to_string()
            };
            // Nicht markierbar, sonst kopiert Strg+C an der geschützten Zwischenablage vorbei.
            let opacity = motion::appear(ui.ctx(), egui::Id::unique("generated"), self.generated.count);
            let color = theme::TEXT.gamma_multiply(opacity);
            let text = RichText::new(shown).size(20.0).family(theme::mono_medium()).color(color);
            ui.add(egui::Label::new(text).selectable(false));
            ui.horizontal(|ui| {
                // Balken auf Höhe der 36 px hohen Buttons.
                ui.vertical(|ui| {
                    ui.add_space((36.0 - STRENGTH_HEIGHT) / 2.0);
                    strength_bars(ui, &self.generated.password);
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if ui.add(theme::accent_button("Kopieren")).clicked() {
                        copy = true;
                    }
                    if ui.add(theme::secondary_button("Neu erzeugen")).clicked() {
                        regenerate = true;
                        self.generated.count = self.generated.count.wrapping_add(1);
                    }
                });
            });
        });
        regenerate |= length_slider(ui, &mut self.generated.options.length, 12, 32);

        theme::scroll_area(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let opts = &mut self.generated.options;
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
            let secret = self.generated.password.clone();
            self.copy_secret(ui.ctx(), &secret);
        }
        if regenerate {
            self.regenerate();
        }
    }
}
