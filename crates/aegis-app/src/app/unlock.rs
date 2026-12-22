//! Entsperren und Anlegen des Tresors mit dem Master-Passwort, samt Fehlversuchen.

use std::{
    fs,
    time::{Duration, Instant, SystemTime},
};

use aegis_core::{AegisError, Backup, Opened, Session};
use aegis_ui::{motion, theme};
use eframe::egui::{self, Align, Align2, FontId, Layout, Rect, RichText, Rounding, Sense, Stroke, UiBuilder};
use zeroize::Zeroize;

use super::{
    secret_fields::{forget_text_edits, password_input, UNLOCK_CONFIRM_ID, UNLOCK_PASSWORD_ID, UNLOCK_PIN_ID},
    widgets::unlock_button,
    AegisApp, Nav, NOT_REMEMBERED,
};
use crate::{
    attempts::{countdown, duration_text, unlock_notice, MasterEntered, MasterFailure, PinFailure},
    task::Task,
};

/// Mindestlänge für neue oder geänderte Master-Passwörter (in Zeichen, nicht Bytes).
const MIN_MASTER_LEN: usize = 12;
/// Folge des letzten Versuchs, wenn das Löschen eingeschaltet ist („noch 1 Versuch, dann …“).
const VAULT_DELETED_NEXT: &str = "wird der Tresor gelöscht";

/// Womit gerade entsperrt wird.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum UnlockKind {
    /// Master-Passwort (auch Ersteinrichtung).
    Master,
    Pin,
    /// Prüfen eines Backups. `shared`: Es hat dasselbe Master-Passwort wie der Tresor.
    Restore {
        shared: bool,
    },
}

/// Was ein erfolgreicher Entsperr-Job liefert.
pub(super) enum Unlocked {
    Vault(Opened),
    Backup(Backup),
}

/// Ergebnis eines Entsperr-Jobs. Der `AegisError` bleibt erhalten, damit eine falsche PIN
/// von anderen Fehlern unterschieden werden kann.
pub(super) type UnlockResult = Result<Unlocked, AegisError>;

struct UnlockTexts {
    title: &'static str,
    button: &'static str,
}

impl AegisApp {
    pub(super) fn unlock_view(&mut self, ui: &mut egui::Ui, now: Instant) {
        // Ersteinrichtung genau dann, wenn es noch keine Tresordatei gibt.
        let first_start = self.files.as_ref().is_ok_and(|f| !f.vault.exists());
        let busy = self.pending.is_some();
        let waiting = if busy || first_start { None } else { self.master_attempts.waiting(now) };
        let enabled = !busy && waiting.is_none();
        let texts = unlock_texts(first_start, busy);

        // Spalte 320 px breit, senkrecht und waagerecht mittig.
        let height = if first_start { 440.0 } else { 340.0 } + if self.pin_lock.is_some() { 30.0 } else { 0.0 };
        let column = Rect::from_center_size(ui.max_rect().center(), egui::vec2(320.0, height));
        let mut ui = ui.new_child(UiBuilder::new().max_rect(column).layout(Layout::top_down(Align::Min)));
        ui.spacing_mut().item_spacing.y = 8.0;

        ui.vertical_centered(|ui| {
            // Der längere Titel der Ersteinrichtung passt sonst nicht in die 320 px.
            ui.label(theme::heading(texts.title, if first_start { 27.0 } else { 34.0 }));
        });
        ui.add_space(12.0);
        let intro = if first_start {
            "Willkommen bei Aegis. Dieses Passwort öffnet deinen Tresor und lässt sich nicht wiederherstellen."
        } else {
            "Dein Master-Passwort öffnet den Tresor. Er bleibt lokal auf diesem Gerät."
        };
        ui.label(RichText::new(intro).size(14.0).color(theme::MUTED));
        ui.add_space(16.0);

        let label = if first_start { "Master-Passwort (mind. 12 Zeichen)" } else { "Master-Passwort" };
        ui.label(theme::muted(label, 13.0));
        let shake = self.error_shake(ui.ctx());
        let first = motion::shifted(&mut ui, 1.0, shake, |ui| {
            ui.add_enabled(enabled, password_input(&mut self.password, UNLOCK_PASSWORD_ID))
        });
        let mut enter = first.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));

        if first_start {
            ui.add_space(4.0);
            ui.label(theme::muted("Passwort bestätigen", 13.0));
            let second = ui.add_enabled(!busy, password_input(&mut self.confirm, UNLOCK_CONFIRM_ID));
            enter |= second.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        }
        ui.add_space(12.0);

        if let Some(left) = waiting {
            wait_notice(&mut ui, left);
        } else {
            let response = unlock_button(&mut ui, texts.button, busy);
            if (response.clicked() || enter) && enabled {
                let ctx = ui.ctx().clone();
                self.unlock(first_start, ctx, now);
            }
        }
        ui.add_space(12.0);

        // Kam der Nutzer über „PIN vergessen?“ hierher, kann er zurück zur PIN.
        if self.pin_lock.is_some() && !busy {
            ui.vertical_centered(|ui| {
                if ui.add(theme::link_button("Zurück zur PIN-Eingabe", theme::ACCENT, 13.0)).clicked() {
                    self.use_master = false;
                    self.focus_pin = true;
                    self.password.zeroize();
                    forget_text_edits(ui.ctx(), &[UNLOCK_PASSWORD_ID]);
                    self.status.clear();
                }
            });
        }

        if !busy {
            ui.vertical_centered(|ui| {
                let label = if first_start { "Vorhandenen Tresor importieren" } else { "Backup wiederherstellen" };
                if ui.add(theme::link_button(label, theme::MUTED, 13.0)).clicked() {
                    self.open_restore(ui.ctx());
                }
            });
        }

        if let Err(problem) = &self.files {
            ui.add_space(4.0);
            ui.label(RichText::new(problem).size(13.0).color(theme::DANGER));
        } else if !self.status.is_empty() {
            ui.add_space(4.0);
            self.lock_message(&mut ui, &self.status, self.status_error);
        } else if let Some(text) = self.earlier_failures().filter(|_| !busy && !first_start) {
            ui.add_space(4.0);
            ui.label(RichText::new(text).size(13.0).color(theme::DANGER));
        }
    }

    /// Hinweis nach einem Neustart: Jemand hat es vorher schon mit falschen Master-Passwörtern versucht.
    pub(super) fn earlier_failures(&self) -> Option<String> {
        let count = self.master_attempts.count();
        if count == 0 {
            return None;
        }
        let text = format!("{} seit dem letzten Entsperren", wrong_masters_text(count));
        Some(match self.master_attempts.failure(self.persisted.delete_vault_after_failures) {
            // Wer vor dem Löschen steht, muss das vor dem nächsten Versuch wissen.
            MasterFailure::Retry { left, then: None } => retry_text(&text, left, None, VAULT_DELETED_NEXT),
            _ => text,
        })
    }

    /// Prüft die Eingaben sofort und startet die Schlüsselableitung im Hintergrund.
    pub(super) fn unlock(&mut self, first_start: bool, ctx: egui::Context, now: Instant) {
        if self.pending.is_some() {
            return; // kein zweiter Vorgang, solange einer läuft
        }
        let files = match &self.files {
            Ok(files) => files.clone(),
            Err(problem) => {
                let problem = problem.clone();
                self.set_status(problem, true);
                return;
            }
        };
        let clock = SystemTime::now();
        if !first_start {
            self.master_attempts.refresh(&files.vault, now, clock);
            if self.master_attempts.waiting(now).is_some() {
                return; // der Sperrbildschirm zeigt die Restzeit
            }
        }
        if self.password.is_empty() {
            self.set_status("Bitte Master-Passwort eingeben", true);
            return;
        }
        if first_start {
            if let Err(msg) = validate_new_master(&self.password, &self.confirm) {
                self.set_status(msg, true);
                return;
            }
            if let Some(dir) = files.vault.parent() {
                if let Err(e) = fs::create_dir_all(dir) {
                    self.set_status(format!("Ordner konnte nicht angelegt werden: {e}"), true);
                    return;
                }
            }
        }

        if !first_start {
            self.master_attempts.begin(&files.vault, now, clock);
        }
        let password = self.password.clone();
        let kdf = self.kdf.clone();
        self.status.clear();
        let task = Task::spawn(
            move || {
                Ok(if first_start {
                    Session::create(&files, password.as_bytes(), &kdf).map(Opened::Ready)
                } else {
                    Session::open(&files, password.as_bytes())
                }
                .map(Unlocked::Vault))
            },
            move || ctx.request_repaint(),
        );
        self.pending = Some((task, UnlockKind::Master));
    }

    /// Übernimmt fertige Hintergrund-Jobs: Entsperren und Vorbereiten der PIN-Sperre.
    pub(super) fn poll_unlock_tasks(&mut self, ctx: &egui::Context, now: Instant) {
        if let Some((task, kind)) = &self.pending {
            match task.poll() {
                Some(result) => {
                    let kind = *kind;
                    self.pending = None;
                    self.finish_unlock(ctx, kind, result, now);
                }
                None => ctx.request_repaint_after(Duration::from_millis(100)),
            }
        }

        if let Some(task) = &self.pin_wrap {
            match task.poll() {
                Some(Ok(lock)) => {
                    self.pin_wrap = None;
                    self.pin_lock = Some(lock);
                }
                Some(Err(e)) => {
                    self.pin_wrap = None;
                    self.set_status(format!("PIN-Entsperren nicht verfügbar: {e}"), true);
                }
                None => ctx.request_repaint_after(Duration::from_millis(100)),
            }
        }
    }

    fn finish_unlock(
        &mut self,
        ctx: &egui::Context,
        kind: UnlockKind,
        result: Result<UnlockResult, String>,
        now: Instant,
    ) {
        match result {
            Ok(Ok(Unlocked::Vault(Opened::Ready(session)))) => {
                // Der gerade gelungene Versuch ist beim Master-Passwort schon mitgezählt.
                let current = u32::from(kind == UnlockKind::Master);
                self.enter_vault(ctx, kind, session, current, now);
            }
            // Passwort richtig, aber noch nicht bestätigt: Der Versuch zählt nicht als falsch.
            Ok(Ok(Unlocked::Vault(Opened::Unknown(unknown)))) => {
                self.cancel_attempt(kind);
                self.show_unconfirmed(ctx, unknown);
            }
            Ok(Ok(Unlocked::Backup(backup))) => {
                self.cancel_attempt(kind);
                self.show_backup(ctx, backup);
            }
            Ok(Err(e)) if matches!(kind, UnlockKind::Restore { .. }) => self.restore_failed(ctx, kind, e, now),
            Ok(Err(e @ (AegisError::Outdated { .. } | AegisError::OtherVault))) => self.vault_refused(ctx, kind, &e),
            Ok(Err(AegisError::WrongPin)) => {
                self.pin.zeroize();
                forget_text_edits(ctx, &[UNLOCK_PIN_ID]);
                self.focus_pin = true;
                let text = match self.pin_guard.fail(now) {
                    PinFailure::Retry { left, then } => {
                        retry_text("Falsche PIN", left, then, "hilft nur noch das Master-Passwort")
                    }
                    PinFailure::Wait(_) => format!("{} falsche PINs", self.pin_guard.failures()),
                    PinFailure::Blocked => {
                        // Sperre verwerfen: ab jetzt geht es nur noch mit dem Master-Passwort.
                        self.pin_lock = None;
                        "Zu viele falsche PINs – bitte mit dem Master-Passwort entsperren".to_string()
                    }
                };
                self.set_status(text, true);
            }
            Ok(Err(e)) if kind == UnlockKind::Pin => {
                // Z. B. wurde die Datei inzwischen mit einem anderen Master-Passwort gespeichert.
                self.pin.zeroize();
                forget_text_edits(ctx, &[UNLOCK_PIN_ID]);
                self.pin_lock = None;
                self.set_status(format!("{e} – bitte mit dem Master-Passwort entsperren"), true);
            }
            Ok(Err(AegisError::Crypto)) => self.wrong_master(ctx),
            Ok(Err(e)) => self.unlock_problem(kind, e.to_string()),
            Err(e) => self.unlock_problem(kind, e),
        }
    }

    /// Zeigt den geöffneten Tresor. `current`: So viele der gezählten Master-Passwörter waren richtig.
    pub(super) fn enter_vault(
        &mut self,
        ctx: &egui::Context,
        kind: UnlockKind,
        session: Session,
        current: u32,
        now: Instant,
    ) {
        let wrong_masters = self.master_attempts.count().saturating_sub(current);
        let notice = unlock_notice(self.pin_guard.failures(), wrong_masters);
        self.master_attempts.clear(session.path());
        self.pin_guard.reset();
        let remembered = session.is_remembered();
        self.session = Some(session);
        self.gate = None;
        self.password.zeroize();
        self.confirm.zeroize();
        self.pin.zeroize();
        forget_text_edits(ctx, &[UNLOCK_PASSWORD_ID, UNLOCK_CONFIRM_ID, UNLOCK_PIN_ID]);
        self.nav = Nav::Entries;
        self.last_activity = now;
        self.status.clear();
        // Rot, damit die Hinweise stehen bleiben.
        let hints: Vec<String> = notice.into_iter().chain((!remembered).then(|| NOT_REMEMBERED.into())).collect();
        if !hints.is_empty() {
            self.set_status(hints.join(". "), true);
        }
        self.use_master = false;
        // Nach dem PIN-Entsperren passt die vorhandene Sperre weiter (gleicher Schlüssel,
        // gleiche PIN). Nach dem Master-Passwort wird sie neu gebaut.
        if kind != UnlockKind::Pin {
            self.master_entered = Some(MasterEntered::new(now, SystemTime::now()));
            self.start_pin_wrap(ctx);
        }
    }

    /// Entsperren scheiterte, aber nicht am Passwort: zählt nicht als Fehlversuch.
    pub(super) fn unlock_problem(&mut self, kind: UnlockKind, message: String) {
        self.cancel_attempt(kind);
        self.set_status(message, true);
    }

    /// Falsches Master-Passwort: Zähler und Wartezeit zeigen oder, falls eingeschaltet, den Tresor löschen.
    pub(super) fn wrong_master(&mut self, ctx: &egui::Context) {
        // Feld leeren, sonst verbraucht ein zweites Enter mit demselben Passwort den nächsten Versuch.
        self.password.zeroize();
        forget_text_edits(ctx, &[UNLOCK_PASSWORD_ID]);
        ctx.memory_mut(|m| m.request_focus(egui::Id::new(UNLOCK_PASSWORD_ID)));
        self.reload_persisted(); // Löschen nur, wenn es wirklich noch eingeschaltet ist
        let text = match self.master_attempts.failure(self.persisted.delete_vault_after_failures) {
            MasterFailure::Retry { left, then } => {
                retry_text("Falsches Master-Passwort", left, then, VAULT_DELETED_NEXT)
            }
            MasterFailure::Wait(_) => wrong_masters_text(self.master_attempts.count()),
            MasterFailure::Destroy => {
                self.destroy_vault();
                return;
            }
        };
        self.set_status(text, true);
    }

    /// Löscht Tresor und Backup unwiderruflich. Danach beginnt Aegis wie beim ersten Start.
    fn destroy_vault(&mut self) {
        let Ok(files) = &self.files else { return };
        let result = aegis_core::destroy_vault(&files.vault);
        if result.is_ok() {
            self.master_attempts.clear(&files.vault);
        }
        self.pin_lock = None;
        self.gate = None;
        match result {
            Ok(()) => self.set_status("Der Tresor wurde nach 5 falschen Master-Passwörtern gelöscht", true),
            Err(e) => self.set_status(format!("Der Tresor konnte nicht vollständig gelöscht werden ({e}). Bitte lösche im Ordner Aegis die Dateien vault.aegis, vault.aegis.bak und vault.aegis.old von Hand"), true),
        }
    }
}

/// Überschrift und Button-Text des Entsperren-Bildschirms.
fn unlock_texts(first_start: bool, busy: bool) -> UnlockTexts {
    match (first_start, busy) {
        (true, false) => UnlockTexts { title: "Master-Passwort festlegen", button: "Tresor anlegen" },
        (true, true) => UnlockTexts { title: "Master-Passwort festlegen", button: "Wird angelegt…" },
        (false, false) => UnlockTexts { title: "Tresor entsperren", button: "Entsperren" },
        (false, true) => UnlockTexts { title: "Tresor entsperren", button: "Wird entsperrt…" },
    }
}

/// Prüft ein neues Master-Passwort und seine Wiederholung.
pub(super) fn validate_new_master(new: &str, confirm: &str) -> Result<(), &'static str> {
    if new.is_empty() {
        return Err("Bitte ein neues Passwort eingeben");
    }
    if new.chars().count() < MIN_MASTER_LEN {
        return Err("Mindestens 12 Zeichen");
    }
    if new != confirm {
        return Err("Die Passwörter stimmen nicht überein");
    }
    Ok(())
}

/// „Falsche PIN – noch 4 Versuche, dann 60 Sekunden Wartezeit“; ohne weitere Wartezeit `last`.
pub(super) fn retry_text(what: &str, left: u32, then: Option<Duration>, last: &str) -> String {
    let tries = if left == 1 { "Versuch" } else { "Versuche" };
    let then = then.map_or(last.to_string(), |wait| format!("{} Wartezeit", duration_text(wait)));
    format!("{what} – noch {left} {tries}, dann {then}")
}

fn wrong_masters_text(count: u32) -> String {
    match count {
        1 => "1 falsches Master-Passwort".to_string(),
        n => format!("{n} falsche Master-Passwörter"),
    }
}

/// Steht während einer Wartezeit an der Stelle des Entsperren-Knopfs, gleich hoch.
pub(super) fn wait_notice(ui: &mut egui::Ui, left: Duration) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(320.0, 44.0), Sense::hover());
    ui.painter().rect(rect, Rounding::same(8.0), theme::SURFACE, Stroke::new(1.0_f32, theme::BORDER));
    let text = format!("Nächster Versuch in {}", countdown(left));
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, FontId::proportional(15.0), theme::MUTED);
    ui.ctx().request_repaint_after(left.min(Duration::from_millis(250)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unlock_texts_cover_all_states() {
        let t = unlock_texts(true, false);
        assert_eq!((t.title, t.button), ("Master-Passwort festlegen", "Tresor anlegen"));
        let t = unlock_texts(true, true);
        assert_eq!((t.title, t.button), ("Master-Passwort festlegen", "Wird angelegt…"));
        let t = unlock_texts(false, false);
        assert_eq!((t.title, t.button), ("Tresor entsperren", "Entsperren"));
        let t = unlock_texts(false, true);
        assert_eq!((t.title, t.button), ("Tresor entsperren", "Wird entsperrt…"));
    }

    #[test]
    fn master_policy() {
        assert!(validate_new_master("", "").is_err());
        assert!(validate_new_master("kurz", "kurz").is_err());
        assert!(validate_new_master("zwölfzeichen", "zwölfzeichen").is_ok()); // 12 Zeichen
        assert!(validate_new_master("äöüäöüäöüäö", "äöüäöüäöüäö").is_err()); // 11 Zeichen, 22 Byte
        assert!(validate_new_master("zwölfzeichen", "zwölfzeichEn").is_err());
    }
}
