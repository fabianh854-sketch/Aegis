//! PIN: Sperrbildschirm, Festlegen, Ändern und Ablauf nach 8 Stunden.

use std::time::{Instant, SystemTime};

use aegis_core::Opened;
use aegis_ui::theme;
use eframe::egui::{self, Align, Layout, Rect, RichText, UiBuilder};
use zeroize::{Zeroize, Zeroizing};

use super::{
    secret_fields::{
        forget_text_edits, keep_digits, pin_input, CURRENT_PIN_ID, NEW_PIN_CONFIRM_ID, NEW_PIN_ID, UNLOCK_PIN_ID,
    },
    unlock::{wait_notice, UnlockKind, Unlocked},
    widgets::unlock_button,
    AegisApp,
};
use crate::{
    pin_rules::{self, PIN_LEN},
    task::Task,
};

impl AegisApp {
    pub(super) fn pin_unlock_view(&mut self, ui: &mut egui::Ui, now: Instant) {
        let busy = self.pending.is_some();
        let waiting = self.pin_guard.waiting(now);
        let enabled = !busy && waiting.is_none();
        let column = Rect::from_center_size(ui.max_rect().center(), egui::vec2(320.0, 360.0));
        let mut ui = ui.new_child(UiBuilder::new().max_rect(column).layout(Layout::top_down(Align::Min)));
        ui.spacing_mut().item_spacing.y = 8.0;

        ui.vertical_centered(|ui| ui.label(theme::heading("Tresor entsperren", 34.0)));
        ui.add_space(12.0);
        ui.label(RichText::new("Gib deine 6-stellige PIN ein.").size(14.0).color(theme::MUTED));
        ui.add_space(16.0);

        ui.label(theme::muted("PIN", 13.0));
        let field = ui.add_enabled(enabled, pin_input(&mut self.pin, UNLOCK_PIN_ID));
        if self.focus_pin && enabled {
            field.request_focus();
            self.focus_pin = false;
        }
        if field.changed() {
            keep_digits(&mut self.pin);
        }
        // Mit der sechsten Ziffer geht es ohne Klick los.
        let complete = field.changed() && self.pin.len() == PIN_LEN;
        let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        ui.add_space(12.0);

        let label = if busy { "Wird entsperrt…" } else { "Entsperren" };
        if let Some(left) = waiting {
            wait_notice(&mut ui, left);
        } else {
            let response = unlock_button(&mut ui, label, busy);
            if (response.clicked() || enter || complete) && enabled {
                let ctx = ui.ctx().clone();
                self.unlock_with_pin(ctx, now);
            }
        }
        ui.add_space(12.0);

        if !busy {
            ui.vertical_centered(|ui| {
                let forgot = theme::link_button("PIN vergessen? Mit Master-Passwort entsperren", theme::ACCENT, 13.0);
                if ui.add(forgot).clicked() {
                    self.use_master = true;
                    self.pin.zeroize();
                    forget_text_edits(ui.ctx(), &[UNLOCK_PIN_ID]);
                    self.status.clear();
                }
                let restore = theme::link_button("Backup wiederherstellen", theme::MUTED, 13.0);
                if ui.add(restore).clicked() {
                    self.open_restore(ui.ctx());
                }
            });
        }

        if !self.status.is_empty() {
            ui.add_space(4.0);
            let color = if self.status_error { theme::DANGER } else { theme::MUTED };
            ui.label(RichText::new(&self.status).size(13.0).color(color));
        }
    }

    /// Startet das PIN-Entsperren im Hintergrund (Argon2 auf die PIN, dann Tresor neu lesen).
    pub(super) fn unlock_with_pin(&mut self, ctx: egui::Context, now: Instant) {
        if self.pending.is_some() || self.pin_guard.waiting(now).is_some() {
            return;
        }
        self.expire_pin(&ctx, now);
        let Some(lock) = self.pin_lock.clone() else { return };
        if self.pin.len() != PIN_LEN {
            self.set_status("Bitte die 6-stellige PIN eingeben", true);
            return;
        }
        let pin = self.pin.clone();
        self.status.clear();
        let task = Task::spawn(
            move || Ok(lock.unlock(pin.as_bytes()).map(|s| Unlocked::Vault(Opened::Ready(s)))),
            move || ctx.request_repaint(),
        );
        self.pending = Some((task, UnlockKind::Pin));
    }

    /// Verwirft die PIN-Sperre, wenn das Master-Passwort zu lange nicht eingegeben wurde.
    /// Ein offener Tresor bleibt offen; es zählt erst beim nächsten Entsperren.
    pub(super) fn expire_pin(&mut self, ctx: &egui::Context, now: Instant) {
        if self.session.is_some() || self.pin_lock.is_none() {
            return;
        }
        match self.master_entered.and_then(|m| m.pin_valid_for(now, SystemTime::now())) {
            Some(left) => ctx.request_repaint_after(left),
            None => {
                self.pin_lock = None;
                self.pin.zeroize();
                forget_text_edits(ctx, &[UNLOCK_PIN_ID]);
                self.set_status("Nach 8 Stunden ist wieder das Master-Passwort nötig", false);
            }
        }
    }

    /// Verschlüsselt den Tresorschlüssel im Hintergrund mit der PIN aus dem Tresor.
    /// Eine bisherige Sperre wird sofort verworfen, weil PIN oder Schlüssel neu sein können.
    pub(super) fn start_pin_wrap(&mut self, ctx: &egui::Context) {
        self.pin_lock = None;
        self.pin_wrap = None;
        let Some(session) = self.session.as_ref() else { return };
        let Some(pin) = session.vault().pin.clone() else { return };
        let pin = Zeroizing::new(pin);
        if pin_rules::weakness(&pin).is_some() {
            return; // verboten: erst muss eine neue PIN festgelegt werden
        }
        let key = session.pin_key();
        let kdf = self.kdf.clone();
        let ctx = ctx.clone();
        self.pin_wrap = Some(Task::spawn(
            move || key.wrap(pin.as_bytes(), &kdf).map_err(|e| e.to_string()),
            move || ctx.request_repaint(),
        ));
    }

    /// Offener Tresor ohne brauchbare PIN (neu, aus älterer Version oder inzwischen verboten):
    /// erst eine PIN festlegen.
    pub(super) fn needs_pin(&self) -> bool {
        self.session
            .as_ref()
            .is_some_and(|s| s.vault().pin.as_deref().is_none_or(|pin| pin_rules::weakness(pin).is_some()))
    }

    pub(super) fn pin_setup_view(&mut self, ui: &mut egui::Ui) {
        let column = Rect::from_center_size(ui.max_rect().center(), egui::vec2(320.0, 400.0));
        let mut ui = ui.new_child(UiBuilder::new().max_rect(column).layout(Layout::top_down(Align::Min)));
        ui.spacing_mut().item_spacing.y = 8.0;

        ui.vertical_centered(|ui| ui.label(theme::heading("PIN festlegen", 34.0)));
        ui.add_space(12.0);
        let forbidden = self.session.as_ref().and_then(|s| s.vault().pin.as_deref().and_then(pin_rules::weakness));
        let intro = match forbidden {
            Some(reason) => format!(
                "Deine bisherige PIN ist zu leicht zu erraten ({reason}) und nicht mehr erlaubt. \
                 Bitte lege eine neue fest."
            ),
            None => "Mit dieser 6-stelligen PIN entsperrst du Aegis, nachdem es gesperrt wurde. Beim Start \
                     der App und nach 8 Stunden brauchst du dein Master-Passwort."
                .to_string(),
        };
        ui.label(RichText::new(intro).size(14.0).color(theme::MUTED));
        ui.add_space(16.0);

        ui.label(theme::muted("PIN (6 Ziffern)", 13.0));
        let first = ui.add(pin_input(&mut self.new_pin, NEW_PIN_ID));
        if first.changed() {
            keep_digits(&mut self.new_pin);
        }
        ui.add_space(4.0);
        ui.label(theme::muted("PIN bestätigen", 13.0));
        let second = ui.add(pin_input(&mut self.new_pin_confirm, NEW_PIN_CONFIRM_ID));
        if second.changed() {
            keep_digits(&mut self.new_pin_confirm);
        }
        let enter = second.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        ui.add_space(12.0);

        let response = unlock_button(&mut ui, "PIN speichern", false);
        if response.clicked() || enter {
            let ctx = ui.ctx().clone();
            self.save_pin(&ctx, false);
        }
    }

    /// Speichert eine neue PIN im Tresor. `check_current`: die bisherige PIN muss stimmen
    /// (Ändern in den Einstellungen); bei der Ersteinrichtung gibt es noch keine.
    pub(super) fn save_pin(&mut self, ctx: &egui::Context, check_current: bool) {
        let Some(session) = self.session.as_ref() else { return };
        let current_ok = session.vault().pin.as_deref() == Some(self.current_pin.as_str());
        self.current_pin.zeroize();
        forget_text_edits(ctx, &[CURRENT_PIN_ID]);
        if check_current && !current_ok {
            self.set_status("Aktuelle PIN ist falsch", true);
            return;
        }
        if let Err(msg) = validate_new_pin(&self.new_pin, &self.new_pin_confirm) {
            self.set_status(msg, true);
            return;
        }
        let mut candidate = session.vault().clone();
        candidate.pin = Some(self.new_pin.to_string());
        self.new_pin.zeroize();
        self.new_pin_confirm.zeroize();
        forget_text_edits(ctx, &[NEW_PIN_ID, NEW_PIN_CONFIRM_ID]);
        if self.commit(candidate) {
            self.show_pin_form = false;
            self.start_pin_wrap(ctx);
            self.set_saved_status(if check_current { "PIN geändert" } else { "PIN festgelegt" });
        }
    }
}

/// Prüft eine neue PIN und ihre Wiederholung.
fn validate_new_pin(new: &str, confirm: &str) -> Result<(), String> {
    if new.len() != PIN_LEN || !new.chars().all(|c| c.is_ascii_digit()) {
        return Err("Die PIN muss aus genau 6 Ziffern bestehen".into());
    }
    if let Some(reason) = pin_rules::weakness(new) {
        return Err(format!("Diese PIN ist zu leicht zu erraten ({reason})"));
    }
    if new != confirm {
        return Err("Die PINs stimmen nicht überein".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pin_policy() {
        assert!(validate_new_pin("", "").is_err());
        assert!(validate_new_pin("48291", "48291").is_err()); // 5 Ziffern
        assert!(validate_new_pin("4829153", "4829153").is_err()); // 7 Ziffern
        assert!(validate_new_pin("48a915", "48a915").is_err());
        assert!(validate_new_pin("４８２９１５", "４８２９１５").is_err()); // Vollbreiten-Ziffern
        assert!(validate_new_pin("482915", "482916").is_err());
        assert!(validate_new_pin("482915", "482915").is_ok());
    }

    #[test]
    fn guessable_pins_are_rejected_with_a_reason() {
        assert_eq!(validate_new_pin("010190", "010190").unwrap_err(), "Diese PIN ist zu leicht zu erraten (Datum)");
        assert!(validate_new_pin("123321", "123321").is_err());
    }
}
