//! Ansicht „Einstellungen“ und das Ändern des Master-Passworts.

use std::time::{Duration, Instant};

use aegis_core::{AegisError, MasterChange, Session};
use aegis_ui::{motion, theme};
use eframe::egui::{self, RichText};
use zeroize::{Zeroize, Zeroizing};

use super::{
    extra_key::extra_key_problem,
    pin::PinProof,
    secret_fields::{
        forget_text_edits, keep_digits, password_input, pin_input, secret_hint, CURRENT_MASTER_ID, CURRENT_PIN_ID,
        NEW_MASTER_CONFIRM_ID, NEW_MASTER_ID, NEW_PIN_CONFIRM_ID, NEW_PIN_ID, PIN_MASTER_ID,
    },
    unlock::{validate_new_master, wait_notice},
    widgets::{encryption_card, lock_time_choice, setting_row, text_button, toggle, toggle_row, BUTTON_ROW_HEIGHT},
    AegisApp,
};
use crate::{settings, updates};

/// Beide Schutzschalter werden absichtlich nicht gespeichert: Nach jedem Start sind sie wieder an.
const OFF_UNTIL_RESTART: &str = "Ausschalten gilt nur bis zum nächsten Start";

/// Formular „Master-Passwort ändern“.
#[derive(Default)]
pub(super) struct MasterForm {
    pub(super) open: bool,
    pub(super) current: Zeroizing<String>,
    pub(super) new: Zeroizing<String>,
    pub(super) confirm: Zeroizing<String>,
}

impl AegisApp {
    pub(super) fn settings_view(&mut self, ui: &mut egui::Ui) {
        let mut change_master = false;
        let mut change_pin = false;
        let now = Instant::now();
        let master_waiting = self.restore_attempts.waiting(now);
        let pin_waiting = if self.pin_form.forgotten { master_waiting } else { self.pin_guard.waiting(now) };
        ui.label(theme::page_title("Einstellungen"));
        // Kein Abstand nötig: Die Zeilen bringen oben schon 16 px mit.

        theme::scroll_area(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            self.auto_lock_row(ui);
            toggle_row(
                ui,
                "Zwischenablage nach 30 Sekunden leeren",
                Some(OFF_UNTIL_RESTART),
                &mut self.settings.clear_clipboard,
                72.0,
            );
            if toggle_row(ui, "Beim Start nach Updates suchen", None, &mut self.persisted.check_updates_on_start, 52.0)
            {
                self.save_persisted();
            }

            let mut delete_vault = self.persisted.delete_vault_after_failures;
            if toggle_row(
                ui,
                "Tresor nach 5 falschen Master-Passwörtern löschen",
                Some("Ohne diese Option gibt es nur Wartezeiten"),
                &mut delete_vault,
                72.0,
            ) {
                // Einschalten erst nach der Warnung, ausschalten sofort.
                self.confirm_delete_vault = delete_vault;
                if !delete_vault {
                    self.persisted.delete_vault_after_failures = false;
                    self.save_persisted();
                }
            }
            motion::reveal(ui, "delete_vault_warning", self.confirm_delete_vault, |ui| {
                self.delete_vault_warning(ui);
                ui.add_space(8.0);
            });

            let has_updater = self.updates.updater.is_some();
            let update_height = if has_updater { BUTTON_ROW_HEIGHT } else { 0.0 };
            setting_row(ui, "Updates", None, update_height, |ui| {
                if has_updater {
                    let busy = self.updates.poll.is_some();
                    if ui.add_enabled(!busy, theme::secondary_button("Jetzt nach Updates suchen")).clicked() {
                        match self.start_update_check(true) {
                            Ok(()) => self.set_status(updates::CHECKING_NOTICE, false),
                            Err(e) => self.updater_not_started(&e.to_string()),
                        }
                    }
                } else {
                    ui.label(theme::muted("Updater nicht gefunden", 13.0));
                }
            });

            // Offenes Formular: der Button schließt es wieder.
            let label = if self.master_form.open { "Abbrechen" } else { "Master-Passwort ändern" };
            if setting_row(ui, "Master-Passwort ändern", None, BUTTON_ROW_HEIGHT, |ui| {
                ui.add(theme::secondary_button(label)).clicked()
            }) {
                self.master_form.open = !self.master_form.open;
                self.master_form.current.zeroize();
                self.master_form.new.zeroize();
                self.master_form.confirm.zeroize();
                forget_text_edits(ui.ctx(), &[CURRENT_MASTER_ID, NEW_MASTER_ID, NEW_MASTER_CONFIRM_ID]);
            }
            motion::reveal(ui, "master_form", self.master_form.open, |ui| {
                theme::card().show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 8.0;
                    ui.add(
                        password_input(&mut self.master_form.current, CURRENT_MASTER_ID)
                            .hint_text(secret_hint("Aktuelles Master-Passwort")),
                    );
                    ui.add(
                        password_input(&mut self.master_form.new, NEW_MASTER_ID)
                            .hint_text(secret_hint("Neues Master-Passwort (mind. 12 Zeichen)")),
                    );
                    ui.add(
                        password_input(&mut self.master_form.confirm, NEW_MASTER_CONFIRM_ID)
                            .hint_text(secret_hint("Wiederholen")),
                    );
                    ui.add_space(4.0);
                    change_master = save_button(ui, master_waiting);
                });
                ui.add_space(8.0);
            });

            let label = if self.pin_form.open { "Abbrechen" } else { "PIN ändern" };
            let hint = Some("Entsperrt Aegis nach dem Sperren");
            if setting_row(ui, "PIN ändern", hint, BUTTON_ROW_HEIGHT, |ui| {
                ui.add(theme::secondary_button(label)).clicked()
            }) {
                self.pin_form.open = !self.pin_form.open;
                self.pin_form.forgotten = false;
                self.pin_form.current.zeroize();
                self.pin_form.master.zeroize();
                self.pin_form.new.zeroize();
                self.pin_form.confirm.zeroize();
                forget_text_edits(ui.ctx(), &[CURRENT_PIN_ID, PIN_MASTER_ID, NEW_PIN_ID, NEW_PIN_CONFIRM_ID]);
            }
            motion::reveal(ui, "pin_form", self.pin_form.open, |ui| {
                theme::card().show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 8.0;
                    if self.pin_form.forgotten {
                        ui.add(
                            password_input(&mut self.pin_form.master, PIN_MASTER_ID)
                                .hint_text(secret_hint("Master-Passwort")),
                        );
                    } else {
                        let hint = secret_hint("Aktuelle PIN");
                        if ui.add(pin_input(&mut self.pin_form.current, CURRENT_PIN_ID).hint_text(hint)).changed() {
                            keep_digits(&mut self.pin_form.current);
                        }
                    }
                    let fields = [
                        (&mut self.pin_form.new, NEW_PIN_ID, "Neue PIN (6 bis 12 Ziffern)"),
                        (&mut self.pin_form.confirm, NEW_PIN_CONFIRM_ID, "Wiederholen"),
                    ];
                    for (text, id, hint) in fields {
                        let field = ui.add(pin_input(text, id).hint_text(secret_hint(hint)));
                        if field.changed() {
                            keep_digits(text);
                        }
                    }
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 16.0;
                        change_pin = save_button(ui, pin_waiting);
                        let label = if self.pin_form.forgotten { "Doch mit aktueller PIN" } else { "PIN vergessen?" };
                        if ui.add(theme::link_button(label, theme::ACCENT, 13.0)).clicked() {
                            self.pin_form.forgotten = !self.pin_form.forgotten;
                            self.pin_form.current.zeroize();
                            self.pin_form.master.zeroize();
                            forget_text_edits(ui.ctx(), &[CURRENT_PIN_ID, PIN_MASTER_ID]);
                        }
                    });
                });
                ui.add_space(8.0);
            });

            self.extra_key_row(ui);

            let shown = match &self.files {
                Ok(files) => files.vault.display().to_string(),
                Err(problem) => problem.clone(),
            };
            setting_row(ui, "Speicherort", None, 0.0, |ui| {
                ui.add(egui::Label::new(theme::muted(shown.clone(), 13.0).monospace()).truncate()).on_hover_text(shown);
            });
            ui.add_space(16.0);

            let extra_key = self.session.as_ref().is_some_and(|s| s.extra_key_start().is_some());
            encryption_card(ui, if extra_key { "vault.aegis · v2" } else { "vault.aegis · v1" });
            self.about_row(ui);
        });

        if change_master {
            self.change_master(ui.ctx(), Instant::now());
        }
        if change_pin {
            let ctx = ui.ctx().clone();
            let proof = if self.pin_form.forgotten { PinProof::Master } else { PinProof::CurrentPin };
            self.save_pin(&ctx, proof, Instant::now());
        }
    }

    /// „Automatisch sperren“: Schalter und links daneben die Zeit. Ausgeschaltet ist sie blass und fest.
    /// Ein Klick auf eine Zeit wählt sie nur vor; der Hinweis nennt bis „Übernehmen“ die geltende.
    /// Ausgeschaltet sagt er, wie lange das gilt.
    fn auto_lock_row(&mut self, ui: &mut egui::Ui) {
        if self.page_is_new(ui.ctx()) || !self.settings.auto_lock {
            self.picked_lock_after = None;
        }
        let current = self.persisted.lock_after;
        let mut picked = self.picked_lock_after.unwrap_or(current);
        let hint = if self.settings.auto_lock {
            format!("Nach {} Inaktivität", current.text())
        } else {
            OFF_UNTIL_RESTART.to_owned()
        };
        let apply = setting_row(ui, "Automatisch sperren", Some(&hint), 72.0, |ui| {
            toggle(ui, &mut self.settings.auto_lock, "Automatisch sperren");
            ui.add_space(16.0);
            lock_time_choice(ui, &mut picked, self.settings.auto_lock);
            let changed = picked != current && self.settings.auto_lock;
            let shown = motion::switch(ui.ctx(), egui::Id::unique("apply_lock_time"), changed);
            if shown <= 0.0 {
                return false;
            }
            ui.scope(|ui| {
                ui.multiply_opacity(shown);
                ui.add_enabled(changed, theme::accent_button("Übernehmen")).clicked()
            })
            .inner
        });
        self.picked_lock_after = (picked != current).then_some(picked);
        if apply {
            self.picked_lock_after = None;
            self.persisted.lock_after = picked;
            if self.save_persisted() {
                self.set_status(format!("Sperrt jetzt nach {}", picked.text()), false);
            }
        }
    }

    /// Warnung vor dem Einschalten von „Tresor löschen“.
    fn delete_vault_warning(&mut self, ui: &mut egui::Ui) {
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 8.0;
            ui.label(theme::medium("Achtung: Alle Passwörter gehen dabei verloren", 15.0).color(theme::DANGER));
            let text = "Nach 5 falschen Master-Passwörtern hintereinander löscht Aegis deinen Tresor und das \
                        Backup. Das lässt sich nicht rückgängig machen und gilt auch für Tippfehler oder wenn \
                        jemand anderes an deinem PC rät. Lege vorher eine Kopie von vault.aegis an einem \
                        anderen Ort ab.";
            ui.label(RichText::new(text).size(14.0));
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if ui.add(theme::secondary_button("Abbrechen")).clicked() {
                    self.confirm_delete_vault = false;
                }
                ui.add_space(10.0);
                if text_button(ui, "Löschen einschalten", theme::DANGER, 14.0).clicked() {
                    self.confirm_delete_vault = false;
                    self.persisted.delete_vault_after_failures = true;
                    self.save_persisted();
                }
            });
        });
    }

    /// Speichert die dauerhaften Einstellungen sofort und sagt, ob das ging; Fehler erscheinen rot in der
    /// Titelleiste.
    fn save_persisted(&mut self) -> bool {
        let result = match &self.settings_path {
            Some(path) => settings::save(path, &self.persisted).map_err(|e| e.to_string()),
            None => Err("APPDATA nicht gesetzt".to_string()),
        };
        if let Err(e) = &result {
            self.warn("Einstellung nicht gespeichert", format!("Einstellung konnte nicht gespeichert werden: {e}"));
        }
        result.is_ok()
    }

    pub(super) fn change_master(&mut self, ctx: &egui::Context, now: Instant) {
        if self.master_form.current.is_empty() {
            self.set_status("Bitte das aktuelle Passwort eingeben", true);
            return;
        }
        if let Err(msg) = validate_new_master(&self.master_form.new, &self.master_form.confirm) {
            self.set_status(msg, true);
            return;
        }
        let current = std::mem::take(&mut self.master_form.current);
        forget_text_edits(ctx, &[CURRENT_MASTER_ID]);
        let (new, kdf) = (self.master_form.new.clone(), self.kdf.clone());
        let change = |session: &mut Session| session.change_master(current.as_bytes(), new.as_bytes(), &kdf);
        let Some(result) = self.try_open_master(now, change) else { return };
        match result {
            Ok(outcome) => {
                self.master_form.new.zeroize();
                self.master_form.confirm.zeroize();
                forget_text_edits(ctx, &[NEW_MASTER_ID, NEW_MASTER_CONFIRM_ID]);
                self.master_form.open = false;
                // Ein vorbereiteter Notfallcode gehört noch zum alten Master-Passwort.
                self.close_extra_key(ctx);
                // Wie nach dem Entsperren mit dem Master-Passwort.
                self.pin_guard.reset();
                // Neuer Schlüssel: die PIN-Sperre enthielte sonst noch den alten.
                self.start_pin_wrap(ctx);
                match outcome {
                    MasterChange::Complete => self.set_saved_status("Master-Passwort geändert"),
                    // Das neue Passwort gilt trotzdem.
                    MasterChange::BackupNotRemoved(path) => self.warn(
                        "Altes Backup nicht gelöscht",
                        format!(
                            "Master-Passwort geändert, aber altes Backup {} konnte nicht entfernt werden – bitte manuell löschen",
                            path.display()
                        ),
                    ),
                }
            }
            Err(e @ AegisError::ExtraKeyMissing { .. }) => self.set_status(extra_key_problem(&e), true),
            Err(e) => self.warn("Speichern fehlgeschlagen", format!("Speichern fehlgeschlagen: {e}")),
        }
    }
}

/// „Speichern“; nach zu vielen falschen Eingaben steht dort die Restzeit. `true` bei einem Klick.
fn save_button(ui: &mut egui::Ui, waiting: Option<Duration>) -> bool {
    match waiting {
        Some(left) => {
            wait_notice(ui, left);
            false
        }
        None => ui.add(theme::accent_button("Speichern")).clicked(),
    }
}
