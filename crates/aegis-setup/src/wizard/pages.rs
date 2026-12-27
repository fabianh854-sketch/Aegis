//! Inhalt der einzelnen Seiten.

use aegis_licenses::{licenses, reflow, AEGIS, COPYRIGHT};
use aegis_ui::theme;
use eframe::egui::{self, Align, FontId, Layout, Margin, RichText, Sense};

use super::{
    widgets::{checkbox, error_card, page_header, progress_bar, step_line, StepState},
    Page, Wizard,
};
use crate::install::Step;

/// Die Lizenz von Aegis und danach die aller fremden Teile.
pub(super) fn license_texts() -> Vec<(String, String)> {
    let body = |text| reflow(text).join("\n\n");
    let mut texts = vec![(format!("Aegis {COPYRIGHT}"), body(AEGIS))];
    texts.extend(licenses().iter().map(|l| (format!("{} ({})", l.names.join(", "), l.license), body(l.text))));
    texts
}

impl Wizard {
    pub(super) fn page_content(&mut self, ui: &mut egui::Ui) {
        match self.page {
            Page::Welcome => self.welcome(ui),
            Page::License => self.license(ui),
            Page::Options => self.options(ui),
            Page::Progress => self.progress(ui),
            Page::Done => self.done(ui),
            Page::UninstallConfirm => self.uninstall_confirm(ui),
            Page::UninstallProgress => {
                page_header(ui, "Wird entfernt…", Some("Bitte warten, Aegis wird deinstalliert."));
                progress_bar(ui, 0.6, true);
            }
            Page::UninstallDone => self.uninstall_done(ui),
        }
    }

    fn welcome(&mut self, ui: &mut egui::Ui) {
        if let Err(problem) = &self.payload {
            page_header(ui, "Willkommen", None);
            error_card(ui, problem);
            return;
        }
        let version = self.version();
        let intro = match &self.existing {
            Some(e) if !e.version.is_empty() => format!(
                "Aegis v{} ist bereits installiert. Dieser Assistent aktualisiert auf {version}. \
                 Dein Tresor, deine PIN und deine Einstellungen bleiben erhalten.",
                e.version
            ),
            Some(_) => format!("Aegis ist bereits installiert. Dieser Assistent aktualisiert auf {version}."),
            None => format!("Dieser Assistent installiert Aegis {version} auf diesem Computer."),
        };
        page_header(ui, "Willkommen", Some(&intro));
        for (title, text) in [
            ("Lokal", "Dein Tresor bleibt auf diesem Gerät – kein Konto, keine Cloud."),
            ("Verschlüsselt", "Argon2id und XChaCha20-Poly1305 schützen jeden Eintrag."),
            ("Aktuell", "Neue Versionen werden geprüft, signiert geladen und per Klick installiert."),
        ] {
            // Punkt links, Titel und Text darunter umbrechend, damit nichts über den Rand läuft.
            ui.horizontal_top(|ui| {
                let (dot, _) = ui.allocate_exact_size(egui::vec2(14.0, 20.0), Sense::hover());
                ui.painter().circle_filled(dot.center(), 3.0, theme::ACCENT);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.set_max_width(ui.available_width());
                    ui.label(theme::medium(title, 14.0));
                    ui.label(theme::muted(text, 14.0));
                });
            });
            ui.add_space(8.0);
        }
        ui.add_space(4.0);
        ui.label(theme::muted("Klicke auf „Weiter“, um fortzufahren.", 13.0));
    }

    fn license(&mut self, ui: &mut egui::Ui) {
        page_header(
            ui,
            "Lizenz",
            Some("Bitte lies die Lizenzbedingungen. Aegis ist freie Software unter der Apache-Lizenz 2.0."),
        );
        // Platz unten für das Kontrollkästchen (24 px) und den Abstand davor.
        let card_height = (ui.available_height() - 48.0).max(80.0);
        // Rechts 28 px Innenabstand: die Scroll-Spur (16 px) liegt so innerhalb der Karte.
        theme::card_with(Margin { right: 28, ..Margin::same(theme::CARD_PADDING) }).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_height(card_height - 2.0 * f32::from(theme::CARD_PADDING));
            theme::scroll_area(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                for (title, text) in &self.licenses {
                    ui.label(theme::medium(title, 13.0));
                    ui.label(theme::muted(text, 13.0));
                    ui.add_space(8.0);
                }
            });
        });
        ui.add_space(12.0);
        checkbox(ui, &mut self.accepted, "Ich akzeptiere die Lizenzbedingungen", None);
    }

    fn options(&mut self, ui: &mut egui::Ui) {
        page_header(ui, "Optionen", Some("Zielordner und Verknüpfungen festlegen."));
        ui.label(theme::medium("Zielordner", 14.0));
        let fixed = self.existing.is_some();
        // Von rechts: Der Knopf ist so breit wie sein Text, das Feld bekommt den Rest.
        let row = egui::vec2(ui.available_width(), theme::FIELD_HEIGHT);
        ui.allocate_ui_with_layout(row, Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let browse = theme::secondary_button("Durchsuchen…").min_size(egui::vec2(0.0, theme::FIELD_HEIGHT));
            if ui.add_enabled(!fixed, browse).clicked() {
                self.browse = true;
            }
            let field = theme::input(&mut self.dir_text)
                .font(FontId::monospace(13.0))
                .align(egui::Align2::LEFT_CENTER)
                .min_size(egui::vec2(0.0, theme::FIELD_HEIGHT));
            ui.add_enabled(!fixed, field);
        });
        let size =
            self.payload.as_ref().map(|p| format!("{:.1} MB", f64::from(p.size_kib()) / 1024.0).replace('.', ","));
        let hint = match (fixed, size) {
            (true, _) => "Aegis wird im bisherigen Ordner aktualisiert.".to_string(),
            (false, Ok(size)) => format!("Nur für dein Benutzerkonto, ohne Administratorrechte · benötigt {size}"),
            (false, Err(_)) => "Nur für dein Benutzerkonto, ohne Administratorrechte".to_string(),
        };
        ui.label(theme::muted(hint, 13.0));
        ui.add_space(16.0);
        ui.label(theme::medium("Verknüpfungen", 14.0));
        checkbox(ui, &mut self.start_menu, "Im Startmenü", None);
        checkbox(ui, &mut self.desktop, "Auf dem Desktop", None);
    }

    fn progress(&mut self, ui: &mut egui::Ui) {
        page_header(ui, "Wird installiert…", Some("Bitte warten, Aegis wird eingerichtet."));
        let done = self.step.map_or(0, |s| s as usize + 1);
        progress_bar(ui, done as f32 / 3.0, true);
        ui.add_space(16.0);
        for (step, text) in [
            (Step::Files, "Programmdateien kopieren"),
            (Step::Shortcuts, "Verknüpfungen anlegen"),
            (Step::Register, "Unter „Apps“ eintragen"),
        ] {
            step_line(
                ui,
                text,
                self.step.map_or(StepState::Pending, |s| match s.cmp(&step) {
                    std::cmp::Ordering::Less => StepState::Pending,
                    std::cmp::Ordering::Equal => StepState::Running,
                    std::cmp::Ordering::Greater => StepState::Done,
                }),
            );
        }
    }

    fn done(&mut self, ui: &mut egui::Ui) {
        match &self.outcome {
            Some(Ok(())) => {
                let text = format!(
                    "Aegis {} ist installiert. Du findest es {}.",
                    self.version(),
                    match (self.start_menu, self.desktop) {
                        (true, true) => "im Startmenü und auf dem Desktop",
                        (true, false) => "im Startmenü",
                        (false, true) => "auf dem Desktop",
                        (false, false) => "im Zielordner",
                    }
                );
                page_header(ui, "Fertig", Some(&text));
                checkbox(ui, &mut self.launch, "Aegis jetzt starten", None);
            }
            Some(Err(problem)) => {
                page_header(
                    ui,
                    "Installation fehlgeschlagen",
                    Some("Es wurde nichts verändert, was du verlieren könntest."),
                );
                error_card(ui, problem);
                ui.add_space(8.0);
                ui.label(theme::muted("Mit „Zurück“ kannst du es erneut versuchen.", 13.0));
            }
            None => {}
        }
    }

    fn uninstall_confirm(&mut self, ui: &mut egui::Ui) {
        let name = self.existing.as_ref().map(|e| format!("Aegis v{}", e.version)).unwrap_or_else(|| "Aegis".into());
        let text = format!("Entfernt {name} samt Verknüpfungen und Eintrag unter „Apps“.");
        page_header(ui, "Aegis deinstallieren", Some(&text));
        ui.label(theme::medium("Programmordner", 14.0));
        theme::outlined(theme::SURFACE, theme::BORDER, 8, Margin::symmetric(14, 12)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.set_min_size(egui::vec2(ui.available_width(), theme::FIELD_HEIGHT - 24.0));
                ui.label(RichText::new(&self.dir_text).font(FontId::monospace(13.0)));
            });
        });
        ui.add_space(16.0);
        checkbox(
            ui,
            &mut self.remove_data,
            "Auch meinen Tresor und die Einstellungen löschen",
            Some("Ohne Häkchen bleibt der Tresor für eine spätere Installation erhalten."),
        );
        if self.remove_data {
            ui.add_space(6.0);
            error_card(ui, "Alle gespeicherten Passwörter werden unwiderruflich gelöscht.");
        }
    }

    fn uninstall_done(&mut self, ui: &mut egui::Ui) {
        match &self.outcome {
            Some(Ok(())) => {
                let text = if self.remove_data {
                    "Aegis, dein Tresor und die Einstellungen wurden entfernt."
                } else {
                    "Aegis wurde entfernt. Dein Tresor liegt weiterhin unter %APPDATA%\\Aegis."
                };
                page_header(ui, "Entfernt", Some(text));
            }
            Some(Err(problem)) => {
                page_header(ui, "Deinstallation fehlgeschlagen", None);
                error_card(ui, problem);
            }
            None => {}
        }
    }
}
