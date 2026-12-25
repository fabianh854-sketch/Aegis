//! PIN: Sperrbildschirm, Festlegen, Ändern und Ablauf nach 8 Stunden.

use std::time::{Instant, SystemTime};

use aegis_core::Opened;
use aegis_ui::{motion, theme};
use eframe::egui;
use zeroize::{Zeroize, Zeroizing};

use super::{
    extra_key::extra_key_problem,
    secret_fields::{
        forget_text_edits, keep_digits, pin_input, CURRENT_PIN_ID, NEW_PIN_CONFIRM_ID, NEW_PIN_ID, PIN_MASTER_ID,
        UNLOCK_PIN_ID,
    },
    unlock::{retry_text, wait_notice, wait_text, UnlockKind, Unlocked},
    widgets::{
        field_label, field_label_with_hint, lock_column, lock_text, unlock_button, LOCK_BUTTON_GAP, LOCK_FIELD_GAP,
        LOCK_FORM_GAP, LOCK_MESSAGE_GAP, LOCK_TOP,
    },
    AegisApp,
};
use crate::{attempts::PinFailure, pin_rules, task::Task};

/// Meldung für eine Eingabe, die gar keine PIN sein kann. Sie kostet keinen Versuch.
pub(super) const WRONG_PIN_LENGTH: &str = "Eine PIN hat 6 bis 12 Ziffern";
/// Meldung bei offenem Tresor, wenn keine PIN mehr angenommen wird.
pub(super) const PIN_BLOCKED: &str = "Zu viele falsche PINs – bitte „PIN vergessen?“ wählen";

/// Neue PIN: bei der Ersteinrichtung und unter „PIN ändern“ in den Einstellungen.
#[derive(Default)]
pub(super) struct PinForm {
    /// In den Einstellungen aufgeklappt.
    pub(super) open: bool,
    /// „PIN vergessen?“ gewählt: Das Master-Passwort ersetzt die aktuelle PIN.
    pub(super) forgotten: bool,
    pub(super) current: Zeroizing<String>,
    pub(super) master: Zeroizing<String>,
    pub(super) new: Zeroizing<String>,
    pub(super) confirm: Zeroizing<String>,
}

impl AegisApp {
    pub(super) fn pin_unlock_view(&mut self, ui: &mut egui::Ui, now: Instant) {
        let busy = self.pending.is_some();
        let waiting = self.pin_guard.waiting(now);
        let enabled = !busy && waiting.is_none();
        let mut ui = lock_column(ui, LOCK_TOP, "Tresor entsperren");
        lock_text(&mut ui, "Gib deine PIN ein und drücke Enter.", 14.0, theme::MUTED);
        ui.add_space(LOCK_FORM_GAP);

        field_label_with_hint(&mut ui, "PIN", self.paste_hint());
        let shake = self.error_shake(ui.ctx());
        let field = motion::shifted(&mut ui, 1.0, shake, |ui| {
            ui.add_enabled(enabled, pin_input(&mut self.unlock_form.pin, UNLOCK_PIN_ID))
        });
        if self.unlock_form.focus_pin && enabled {
            field.request_focus();
            self.unlock_form.focus_pin = false;
        }
        if field.changed() {
            keep_digits(&mut self.unlock_form.pin);
            self.unlock_form.paste_refused = false;
        }
        // Erst mit Enter oder Klick: Die Länge der PIN kennt die App nicht, und von selbst zu entsperren
        // würde sie jedem verraten, der am gesperrten Aegis ein paar Ziffern tippt.
        let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        ui.add_space(LOCK_BUTTON_GAP);

        let label = if busy { "Wird entsperrt…" } else { "Entsperren" };
        if let Some(left) = waiting {
            wait_notice(&mut ui, left);
        } else {
            let response = unlock_button(&mut ui, label, busy);
            if (response.clicked() || enter) && enabled {
                let ctx = ui.ctx().clone();
                self.unlock_with_pin(ctx, now);
            }
        }
        ui.add_space(LOCK_BUTTON_GAP);

        if !busy {
            let forgot = theme::link_button("PIN vergessen?", theme::ACCENT, 13.0);
            if ui.add(forgot).clicked() {
                self.unlock_form.use_master = true;
                self.unlock_form.paste_refused = false;
                self.unlock_form.pin.zeroize();
                forget_text_edits(ui.ctx(), &[UNLOCK_PIN_ID]);
                self.status.text.clear();
            }
            let restore = theme::link_button("Backup wiederherstellen", theme::MUTED, 13.0);
            if ui.add(restore).clicked() {
                self.open_restore(ui.ctx());
            }
        }

        if !self.status.text.is_empty() {
            ui.add_space(LOCK_MESSAGE_GAP);
            self.lock_message(&mut ui, &self.status.text, self.status.error);
        }
    }

    /// Startet das PIN-Entsperren im Hintergrund (Argon2 auf die PIN, dann Tresor neu lesen).
    pub(super) fn unlock_with_pin(&mut self, ctx: egui::Context, now: Instant) {
        if self.pending.is_some() || self.pin_guard.waiting(now).is_some() {
            return;
        }
        self.expire_pin(&ctx, now);
        let Some(lock) = self.pin_lock.clone() else { return };
        if !pin_rules::is_well_formed(&self.unlock_form.pin) {
            self.set_status(WRONG_PIN_LENGTH, true);
            self.unlock_form.focus_pin = true;
            return;
        }
        let pin = self.unlock_form.pin.clone();
        self.status.text.clear();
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
                self.unlock_form.pin.zeroize();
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
        let mut ui = lock_column(ui, LOCK_TOP, "PIN festlegen");
        let forbidden = self.session.as_ref().and_then(|s| s.vault().pin.as_deref().and_then(pin_rules::weakness));
        let intro = match forbidden {
            Some(reason) => format!(
                "Deine bisherige PIN ist zu leicht zu erraten ({reason}) und nicht mehr erlaubt. \
                 Bitte lege eine neue fest."
            ),
            None => "Damit entsperrst du Aegis nach dem Sperren. Beim Start und nach 8 Stunden brauchst du dein \
                     Master-Passwort."
                .to_string(),
        };
        lock_text(&mut ui, &intro, 14.0, theme::MUTED);
        ui.add_space(LOCK_FORM_GAP);

        field_label(&mut ui, "PIN (6 bis 12 Ziffern)");
        let first = ui.add(pin_input(&mut self.pin_form.new, NEW_PIN_ID));
        if first.changed() {
            keep_digits(&mut self.pin_form.new);
        }
        ui.add_space(LOCK_FIELD_GAP);
        field_label(&mut ui, "PIN bestätigen");
        let second = ui.add(pin_input(&mut self.pin_form.confirm, NEW_PIN_CONFIRM_ID));
        if second.changed() {
            keep_digits(&mut self.pin_form.confirm);
        }
        let enter = second.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        ui.add_space(LOCK_BUTTON_GAP);

        let response = unlock_button(&mut ui, "PIN speichern", false);
        if response.clicked() || enter {
            let ctx = ui.ctx().clone();
            self.save_pin(&ctx, PinProof::FirstSetup, Instant::now());
        }
    }

    /// Speichert eine neue PIN im Tresor, wenn `proof` stimmt.
    pub(super) fn save_pin(&mut self, ctx: &egui::Context, proof: PinProof, now: Instant) {
        // Zuerst die neue PIN: Ein Tippfehler darin soll keinen Versuch kosten.
        if let Err(msg) = validate_new_pin(&self.pin_form.new, &self.pin_form.confirm) {
            self.set_status(msg, true);
            return;
        }
        let allowed = match proof {
            PinProof::FirstSetup => true,
            PinProof::CurrentPin => self.current_pin_ok(ctx, now),
            PinProof::Master => self.pin_master_ok(ctx, now),
        };
        if !allowed {
            return;
        }
        self.pin_guard.reset();
        let Some(session) = self.session.as_ref() else { return };
        let mut candidate = session.vault().clone();
        candidate.pin = Some(self.pin_form.new.to_string());
        self.pin_form.new.zeroize();
        self.pin_form.confirm.zeroize();
        forget_text_edits(ctx, &[NEW_PIN_ID, NEW_PIN_CONFIRM_ID]);
        if self.commit(candidate) {
            self.pin_form.open = false;
            self.pin_form.forgotten = false;
            self.start_pin_wrap(ctx);
            self.set_saved_status(if proof == PinProof::FirstSetup { "PIN festgelegt" } else { "PIN geändert" });
        }
    }

    /// Prüft die aktuelle PIN. Falsche zählen zusammen mit denen im Sperrbildschirm: Sonst ließe sie sich
    /// bei offenem Tresor schneller raten.
    fn current_pin_ok(&mut self, ctx: &egui::Context, now: Instant) -> bool {
        let Some(session) = &self.session else { return false };
        if self.pin_guard.blocked() {
            self.set_status(PIN_BLOCKED, true);
            return false;
        }
        if let Some(left) = self.pin_guard.waiting(now) {
            self.set_status(wait_text(left), true);
            return false;
        }
        if !pin_rules::is_well_formed(&self.pin_form.current) {
            self.set_status(WRONG_PIN_LENGTH, true);
            return false;
        }
        let pin = std::mem::take(&mut self.pin_form.current);
        forget_text_edits(ctx, &[CURRENT_PIN_ID]);
        let right = session.check_pin(pin.as_bytes()).is_ok();
        if !right {
            self.wrong_pin("Aktuelle PIN ist falsch", PIN_BLOCKED, now);
        }
        right
    }

    /// Zählt eine falsche PIN und meldet, wie es weitergeht; `blocked`, wenn keine PIN mehr hilft.
    pub(super) fn wrong_pin(&mut self, what: &str, blocked: &str, now: Instant) {
        let text = match self.pin_guard.fail(now) {
            PinFailure::Retry { left, then } => retry_text(what, left, then, "hilft nur noch das Master-Passwort"),
            PinFailure::Wait(_) => format!("{} falsche PINs", self.pin_guard.failures()),
            PinFailure::Blocked => {
                // Sperre verwerfen: ab jetzt geht es nur noch mit dem Master-Passwort.
                self.pin_lock = None;
                self.pin_wrap = None;
                blocked.to_string()
            }
        };
        self.set_status(text, true);
    }

    /// „PIN vergessen?“: Prüft das Master-Passwort und zählt Fehlversuche.
    fn pin_master_ok(&mut self, ctx: &egui::Context, now: Instant) -> bool {
        if self.pin_form.master.is_empty() {
            self.set_status("Bitte das Master-Passwort eingeben", true);
            return false;
        }
        let master = std::mem::take(&mut self.pin_form.master);
        forget_text_edits(ctx, &[PIN_MASTER_ID]);
        match self.try_open_master(now, |session| session.check_master(master.as_bytes())) {
            Some(Ok(())) => true,
            Some(Err(e)) => {
                self.set_status(extra_key_problem(&e), true);
                false
            }
            None => false,
        }
    }
}

/// Womit der Nutzer zeigt, dass er die PIN festlegen darf.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum PinProof {
    /// Noch keine (oder nur eine verbotene) PIN vorhanden, direkt nach dem Master-Passwort.
    FirstSetup,
    CurrentPin,
    /// Bisherige PIN vergessen.
    Master,
}

/// Prüft eine neue PIN und ihre Wiederholung.
fn validate_new_pin(new: &str, confirm: &str) -> Result<(), String> {
    if !pin_rules::is_well_formed(new) {
        return Err("Die PIN muss aus 6 bis 12 Ziffern bestehen".into());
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
        assert!(validate_new_pin("4829157391640", "4829157391640").is_err()); // 13 Ziffern
        assert!(validate_new_pin("48a915", "48a915").is_err());
        assert!(validate_new_pin("４８２９１５", "４８２９１５").is_err()); // Vollbreiten-Ziffern
        assert!(validate_new_pin("482915", "482916").is_err());
        for pin in ["482915", "4829153", "482915739164"] {
            assert!(validate_new_pin(pin, pin).is_ok(), "{pin}");
        }
    }

    #[test]
    fn guessable_pins_are_rejected_with_a_reason() {
        assert_eq!(validate_new_pin("010190", "010190").unwrap_err(), "Diese PIN ist zu leicht zu erraten (Datum)");
        assert!(validate_new_pin("123321", "123321").is_err());
    }
}
