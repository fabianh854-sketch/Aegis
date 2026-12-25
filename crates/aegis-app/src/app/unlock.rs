//! Entsperren und Anlegen des Tresors mit dem Master-Passwort, samt Fehlversuchen.

use std::{
    fs,
    time::{Duration, Instant, SystemTime},
};

use aegis_core::{AegisError, Backup, ExtraKey, Opened, Session};
use aegis_ui::{motion, theme};
use eframe::egui::{self, Align2, FontId, Sense, Stroke, StrokeKind};
use zeroize::{Zeroize, Zeroizing};

use super::{
    extra_key::OLD_UNINSTALLER,
    navigation::Nav,
    restore::Gate,
    secret_fields::{
        code_field, forget_text_edits, password_input, UNLOCK_CODE_ID, UNLOCK_CONFIRM_ID, UNLOCK_PASSWORD_ID,
        UNLOCK_PIN_ID,
    },
    status::NOT_REMEMBERED,
    widgets::{
        field_label, field_label_with_hint, lock_column, lock_text, unlock_button, LOCK_BUTTON_GAP, LOCK_FIELD_GAP,
        LOCK_FORM_GAP, LOCK_MESSAGE_GAP, LOCK_TOP,
    },
    AegisApp,
};
use crate::{
    attempts::{countdown, duration_text, wrong_inputs, MasterEntered, MasterFailure},
    master_rules,
    task::Task,
};

/// Mindestlänge für neue oder geänderte Master-Passwörter (in Zeichen, nicht Bytes).
const MIN_MASTER_LEN: usize = 12;
/// Meldung für ein leicht erratbares neues Master-Passwort.
pub(super) const GUESSABLE_MASTER: &str = "Zu leicht zu erraten – besser vier zufällige Wörter";
/// Hinweis am Feld nach einem Versuch, PIN oder Master-Passwort beim Anmelden einzufügen.
pub(super) const NO_PASTE: &str = "Einfügen gesperrt, bitte eintippen";
/// Folge des letzten Versuchs, wenn das Löschen eingeschaltet ist („noch 1 Versuch, dann …“).
const VAULT_DELETED_NEXT: &str = "wird der Tresor gelöscht";

/// Eingaben der Sperrbildschirme, auch beim Wiederherstellen.
#[derive(Default)]
pub(super) struct UnlockForm {
    pub(super) password: Zeroizing<String>,
    pub(super) confirm: Zeroizing<String>,
    pub(super) pin: Zeroizing<String>,
    /// Notfallcode.
    pub(super) code: Zeroizing<String>,
    /// Die Zusatznummer der Tresordatei (oder des gewählten Backups) fehlt auf diesem PC: So beginnt der
    /// Notfallcode, der dann nötig ist.
    pub(super) code_start: Option<String>,
    /// „PIN vergessen?“ gewählt: Master-Passwort statt PIN.
    pub(super) use_master: bool,
    /// Das PIN-Feld beim nächsten Zeichnen fokussieren.
    pub(super) focus_pin: bool,
    /// Ebenso das Feld für das Master-Passwort.
    pub(super) focus_password: bool,
    /// Einfügen wurde abgelehnt: Am Feld steht [`NO_PASTE`], bis wieder getippt wird.
    pub(super) paste_refused: bool,
}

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

        // Ohne die Zusatznummer des Tresors (neuer PC) braucht es auch den Notfallcode.
        let code_start = self.unlock_form.code_start.clone().filter(|_| !first_start);

        let mut ui = lock_column(ui, LOCK_TOP, texts.title);
        let intro = if first_start {
            "Willkommen bei Aegis. Dieses Passwort öffnet deinen Tresor und lässt sich nicht wiederherstellen."
        } else if code_start.is_some() {
            "Auf diesem PC fehlt die Zusatznummer. Du brauchst auch deinen Notfallcode."
        } else {
            "Dein Master-Passwort öffnet den Tresor. Er bleibt lokal auf diesem Gerät."
        };
        lock_text(&mut ui, intro, 14.0, theme::MUTED);
        ui.add_space(LOCK_FORM_GAP);

        let label = if first_start { "Master-Passwort (mind. 12 Zeichen)" } else { "Master-Passwort" };
        field_label_with_hint(&mut ui, label, self.paste_hint());
        let shake = self.error_shake(ui.ctx());
        let first = motion::shifted(&mut ui, 1.0, shake, |ui| {
            ui.add_enabled(enabled, password_input(&mut self.unlock_form.password, UNLOCK_PASSWORD_ID))
        });
        if enabled && std::mem::take(&mut self.unlock_form.focus_password) {
            first.request_focus();
        }
        if first.changed() {
            self.unlock_form.paste_refused = false;
        }
        let mut enter = first.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));

        if first_start {
            ui.add_space(LOCK_FIELD_GAP);
            field_label(&mut ui, "Passwort bestätigen");
            let second = ui.add_enabled(!busy, password_input(&mut self.unlock_form.confirm, UNLOCK_CONFIRM_ID));
            enter |= second.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        }
        if let Some(start) = &code_start {
            ui.add_space(LOCK_FIELD_GAP);
            enter |= self.unlock_code_field(&mut ui, start, enabled);
        }
        ui.add_space(LOCK_BUTTON_GAP);

        if let Some(left) = waiting {
            wait_notice(&mut ui, left);
        } else {
            let response = unlock_button(&mut ui, texts.button, busy);
            if (response.clicked() || enter) && enabled {
                let ctx = ui.ctx().clone();
                self.unlock(first_start, ctx, now);
            }
        }
        ui.add_space(LOCK_BUTTON_GAP);

        // Kam der Nutzer über „PIN vergessen?“ hierher, kann er zurück zur PIN.
        let back = theme::link_button("Zurück zur PIN-Eingabe", theme::ACCENT, 13.0);
        if self.pin_lock.is_some() && !busy && ui.add(back).clicked() {
            self.unlock_form.use_master = false;
            self.unlock_form.focus_pin = true;
            self.unlock_form.paste_refused = false;
            self.unlock_form.password.zeroize();
            forget_text_edits(ui.ctx(), &[UNLOCK_PASSWORD_ID]);
            self.status.text.clear();
        }

        if !busy {
            let label = if first_start { "Vorhandenen Tresor importieren" } else { "Backup wiederherstellen" };
            if ui.add(theme::link_button(label, theme::MUTED, 13.0)).clicked() {
                self.open_restore(ui.ctx());
            }
        }

        if let Err(problem) = &self.files {
            ui.add_space(LOCK_MESSAGE_GAP);
            lock_text(&mut ui, problem, 13.0, theme::DANGER);
        } else if !self.status.text.is_empty() {
            ui.add_space(LOCK_MESSAGE_GAP);
            self.lock_message(&mut ui, &self.status.text, self.status.error);
        } else if let Some(text) = self.earlier_failures().filter(|_| !busy && !first_start) {
            ui.add_space(LOCK_MESSAGE_GAP);
            lock_text(&mut ui, &text, 13.0, theme::DANGER);
        }
    }

    /// Steht der Cursor in einem Feld, in dem man sich mit PIN oder Master-Passwort anmeldet? Dort wird nur
    /// getippt. Beim Anlegen des Tresors und beim Wiederherstellen eines Backups gilt das nicht, obwohl die
    /// Felder dieselben Ids haben.
    pub(super) fn must_be_typed(&self, ctx: &egui::Context) -> bool {
        let focused = ctx.memory(|m| m.focused());
        [UNLOCK_PIN_ID, UNLOCK_PASSWORD_ID].iter().any(|&id| focused == Some(egui::Id::unique(id)))
            && !matches!(self.gate, Some(Gate::Form(_)))
            && self.files.as_ref().is_ok_and(|f| f.vault.exists())
    }

    /// Einfügen beim Anmelden abgelehnt: Hinweis am Feld, das dabei einmal wackelt.
    pub(super) fn refuse_paste(&mut self) {
        if !std::mem::replace(&mut self.unlock_form.paste_refused, true) {
            self.status.error_at = Some(Instant::now());
        }
    }

    /// Hinweis neben dem Namen des Felds, nachdem Einfügen abgelehnt wurde.
    pub(super) fn paste_hint(&self) -> Option<&'static str> {
        self.unlock_form.paste_refused.then_some(NO_PASTE)
    }

    /// Feld für den Notfallcode, hier und beim Wiederherstellen. `true` nach Enter.
    pub(super) fn unlock_code_field(&mut self, ui: &mut egui::Ui, start: &str, enabled: bool) -> bool {
        field_label(ui, &format!("Notfallcode (beginnt mit {start})"));
        code_field(ui, enabled, &mut self.unlock_form.code, UNLOCK_CODE_ID, true)
    }

    /// Fehlt diesem PC die Zusatznummer des Tresors? Dann zeigt der Sperrbildschirm das Feld für den Code.
    pub(super) fn check_extra_key(&mut self) {
        self.unlock_form.code_start = self.files.as_ref().ok().and_then(|f| aegis_core::missing_extra_key(f, &f.vault));
    }

    /// Liest den eingetippten Notfallcode; `Ok(None)`, wenn keiner nötig ist. Vertipper fallen schon hier auf
    /// und sind kein Fehlversuch.
    pub(super) fn typed_code(&self) -> Result<Option<ExtraKey>, String> {
        match &self.unlock_form.code_start {
            None => Ok(None),
            Some(start) if self.unlock_form.code.is_empty() => {
                Err(format!("Bitte auch den Notfallcode eingeben, der mit {start} beginnt"))
            }
            Some(_) => ExtraKey::from_code(&self.unlock_form.code).map(Some).map_err(|e| e.to_string()),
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
        if self.unlock_form.password.is_empty() {
            self.set_status("Bitte Master-Passwort eingeben", true);
            return;
        }
        if first_start {
            if let Err(msg) = validate_new_master(&self.unlock_form.password, &self.unlock_form.confirm) {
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

        let code = match self.typed_code() {
            _ if first_start => None,
            Ok(code) => code,
            Err(problem) => return self.set_status(problem, true),
        };
        if !first_start {
            self.master_attempts.begin(&files.vault, now, clock);
        }
        let password = self.unlock_form.password.clone();
        let kdf = self.kdf.clone();
        self.status.text.clear();
        let task = Task::spawn(
            move || {
                Ok(if first_start {
                    Session::create(&files, password.as_bytes(), &kdf).map(Opened::Ready)
                } else {
                    Session::open_with_code(&files, password.as_bytes(), code.as_ref())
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
                    self.warn("PIN-Entsperren nicht verfügbar", format!("PIN-Entsperren nicht verfügbar: {e}"));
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
            Ok(Err(e @ (AegisError::Outdated { .. } | AegisError::OtherVault | AegisError::ExtraKeyExpected))) => {
                self.vault_refused(ctx, kind, &e)
            }
            Ok(Err(AegisError::WrongPin)) => {
                self.unlock_form.pin.zeroize();
                forget_text_edits(ctx, &[UNLOCK_PIN_ID]);
                self.unlock_form.focus_pin = true;
                self.wrong_pin("Falsche PIN", "Zu viele falsche PINs – bitte mit dem Master-Passwort entsperren", now);
            }
            Ok(Err(e)) if kind == UnlockKind::Pin => {
                // Z. B. wurde die Datei inzwischen mit einem anderen Master-Passwort gespeichert.
                self.unlock_form.pin.zeroize();
                forget_text_edits(ctx, &[UNLOCK_PIN_ID]);
                self.pin_lock = None;
                self.set_status(format!("{e} – bitte mit dem Master-Passwort entsperren"), true);
            }
            Ok(Err(AegisError::Crypto)) => self.wrong_master(ctx),
            Ok(Err(e)) => {
                self.check_extra_key(); // die Nummer kann seit dem Sperren verschwunden sein
                self.unlock_problem(kind, e.to_string())
            }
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
        let wrong = wrong_inputs(self.pin_guard.failures(), wrong_masters);
        self.master_attempts.clear(session.path());
        self.pin_guard.reset();
        let remembered = session.is_remembered();
        let extra_key_on = session.extra_key_start().is_some();
        let extra_key_stored = session.is_extra_key_stored();
        self.session = Some(session);
        self.gate = None;
        self.clear_unlock_fields(ctx);
        self.nav = Nav::Entries;
        self.last_activity = now;
        self.status.text.clear();
        if !remembered {
            self.warn("Stand nicht gemerkt", NOT_REMEMBERED);
        }
        // Nur nach dem Master-Passwort, sonst käme der Hinweis bei jedem Entsperren wieder.
        if extra_key_on && kind != UnlockKind::Pin && (self.uninstaller_is_old)() {
            self.warn("Deinstallation veraltet", OLD_UNINSTALLER);
        }
        if !extra_key_stored {
            self.warn(
                "Zusatznummer nicht gespeichert",
                "Die Zusatznummer ist auf diesem PC nicht gespeichert. Beim nächsten Start brauchst du wieder den \
                 Notfallcode",
            );
        }
        if let Some(wrong) = wrong {
            let text = format!("Vor dem Entsperren: {wrong}");
            self.warn(wrong, text);
        }
        self.unlock_form.use_master = false;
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
        self.unlock_form.password.zeroize();
        forget_text_edits(ctx, &[UNLOCK_PASSWORD_ID]);
        self.unlock_form.focus_password = true;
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
        let result = aegis_core::destroy_vault(files);
        if result.is_ok() {
            self.master_attempts.clear(&files.vault);
        }
        self.pin_lock = None;
        self.gate = None;
        match result {
            Ok(()) => self.warn("Tresor gelöscht", "Der Tresor wurde nach 5 falschen Master-Passwörtern gelöscht"),
            Err(e) => self.warn("Tresor nicht vollständig gelöscht", format!("Der Tresor konnte nicht vollständig gelöscht werden ({e}). Bitte lösche im Ordner Aegis die Dateien vault.aegis, vault.aegis.bak und vault.aegis.old und in %LOCALAPPDATA%\\Aegis die Datei vault-key.dat von Hand")),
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

/// Prüft ein neues Master-Passwort und seine Wiederholung. Nur für das Anlegen und Ändern: Beim
/// Entsperren gelten auch ältere Passwörter, die heute abgelehnt würden.
pub(super) fn validate_new_master(new: &str, confirm: &str) -> Result<(), &'static str> {
    if new.is_empty() {
        return Err("Bitte ein neues Passwort eingeben");
    }
    if new.chars().count() < MIN_MASTER_LEN {
        return Err("Mindestens 12 Zeichen");
    }
    if master_rules::is_guessable(new) {
        return Err(GUESSABLE_MASTER);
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

pub(super) fn wait_text(left: Duration) -> String {
    format!("Nächster Versuch in {}", countdown(left))
}

/// Steht während einer Wartezeit an der Stelle des Knopfs, im Sperrbildschirm gleich hoch.
pub(super) fn wait_notice(ui: &mut egui::Ui, left: Duration) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(320.0, theme::FIELD_HEIGHT), Sense::hover());
    ui.painter().rect(rect, 8.0, theme::SURFACE, Stroke::new(1.0_f32, theme::BORDER), StrokeKind::Inside);
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, wait_text(left), FontId::proportional(15.0), theme::MUTED);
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
        assert_eq!(validate_new_master("123456789012", "123456789012"), Err(GUESSABLE_MASTER));
    }
}
