//! Ältere Tresordateien: Ablehnen, bewusstes Wiederherstellen eines Backups mit Master-Passwort und PIN
//! und die Rückfrage, wenn dieser PC den Stand des Tresors nicht kennt.

use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime},
};

use aegis_core::{AegisError, Backup, Session, Unconfirmed, VaultFiles, VaultInfo};
use aegis_ui::theme;
use eframe::egui::{self, Align, Layout};
use zeroize::Zeroize;

use super::{
    pin::WRONG_PIN_LENGTH,
    secret_fields::{
        forget_shown_text, forget_text_edits, keep_digits, password_input, pin_input, UNLOCK_CODE_ID,
        UNLOCK_CONFIRM_ID, UNLOCK_PASSWORD_ID, UNLOCK_PIN_ID,
    },
    unlock::{retry_text, wait_notice, wait_text, UnlockKind, Unlocked},
    widgets::{
        field_label, field_label_with_hint, lock_card, lock_column, lock_text, unlock_button, LOCK_BUTTON_GAP,
        LOCK_FIELD_GAP, LOCK_FORM_GAP, LOCK_MESSAGE_GAP, LOCK_TOP,
    },
    AegisApp,
};
use crate::{attempts::MasterFailure, local_time, pin_rules, settings::LockAfter, task::Task};

/// Steht an der Stelle des Sperrbildschirms, bis der Nutzer zurückgeht oder bestätigt.
pub(super) enum Gate {
    /// Backup wählen, Master-Passwort und PIN eingeben.
    Form(Form),
    /// Backup geprüft: Der Nutzer sieht den Stand und bestätigt das Ersetzen.
    Backup { backup: Box<Backup>, stand: String },
    /// Tresor ohne gemerkten Stand: Der Nutzer bestätigt, dass die Datei die richtige ist.
    Unconfirmed { vault: Box<Unconfirmed>, stand: String },
}

pub(super) struct Form {
    source: Option<PathBuf>,
    /// Gleiches Master-Passwort wie der Tresor: Dann zählen Fehlversuche dort mit.
    shared: bool,
}

/// Zeichnet ein Feld des Formulars; `true` nach Enter.
type FormField = fn(&mut AegisApp, &mut egui::Ui, bool) -> bool;

/// Warnung vor einem Backup ohne Zusatznummer, wenn die des Tresors auf diesem PC fehlt.
const NUMBER_LOST: &str = "Dieses Backup hat keine, und die deines Tresors fehlt auf diesem PC. Mit dem Notfallcode \
                           kannst du stattdessen deinen jetzigen Tresor entsperren.";

/// Unter diesem Namen zählen Fehlversuche beim Wiederherstellen (`vault.aegis.restore.tries`).
pub(super) fn attempts_key(files: &VaultFiles) -> PathBuf {
    let mut name = files.vault.as_os_str().to_owned();
    name.push(".restore");
    PathBuf::from(name)
}

impl AegisApp {
    pub(super) fn open_restore(&mut self, ctx: &egui::Context) {
        self.clear_unlock_fields(ctx);
        self.unlock_form.code_start = None; // steht erst fest, wenn ein Backup gewählt ist
        self.status.text.clear();
        self.gate = Some(Gate::Form(Form { source: None, shared: false }));
        // Die automatische Sicherung ist meist gemeint; eine andere Datei lässt sich danach wählen.
        if let Some(backup) = self.files.as_ref().ok().and_then(|f| aegis_core::automatic_backup(&f.vault)) {
            self.choose_backup(backup);
        }
    }

    pub(super) fn choose_backup(&mut self, source: PathBuf) {
        let Ok(files) = &self.files else { return };
        if let Some(Gate::Form(form)) = &mut self.gate {
            form.shared = aegis_core::shares_password(files, &source);
            self.unlock_form.code_start = aegis_core::missing_extra_key(files, &source);
            self.unlock_form.code.zeroize();
            form.source = Some(source);
            self.status.text.clear();
        }
    }

    pub(super) fn close_gate(&mut self, ctx: &egui::Context) {
        self.gate = None;
        self.clear_unlock_fields(ctx);
        self.check_extra_key();
        self.status.text.clear();
        self.unlock_form.focus_pin = true;
    }

    pub(super) fn clear_unlock_fields(&mut self, ctx: &egui::Context) {
        self.unlock_form.password.zeroize();
        self.unlock_form.confirm.zeroize();
        self.unlock_form.pin.zeroize();
        self.unlock_form.code.zeroize();
        self.unlock_form.paste_refused = false;
        forget_text_edits(ctx, &[UNLOCK_PASSWORD_ID, UNLOCK_CONFIRM_ID, UNLOCK_PIN_ID, UNLOCK_CODE_ID]);
        forget_shown_text(ctx); // der Notfallcode war lesbar
    }

    /// Ein entschlüsselter, aber nicht bestätigter Tresor bleibt nicht länger im Speicher als ein offener
    /// und nie länger als die 5 Minuten des Standards.
    pub(super) fn expire_gate(&mut self, ctx: &egui::Context, idle: Duration) {
        if !matches!(self.gate, Some(Gate::Backup { .. } | Gate::Unconfirmed { .. })) {
            return;
        }
        let (chosen, standard) = (self.persisted.lock_after, LockAfter::default());
        let limit = if chosen.minutes() < standard.minutes() { chosen } else { standard };
        let left = limit.duration().saturating_sub(idle);
        if left.is_zero() {
            self.close_gate(ctx);
            self.set_status(format!("Nach {} ohne Bestätigung abgebrochen", limit.text()), false);
        } else {
            ctx.request_repaint_after(left.min(Duration::from_secs(10)));
        }
    }

    /// Verbleibende Wartezeit nach falschen Eingaben, je nachdem, wo sie zählen.
    fn restore_waiting(&self, shared: bool, now: Instant) -> Option<Duration> {
        self.restore_attempts.waiting(now).max(self.master_attempts.waiting(now).filter(|_| shared))
    }

    /// Prüft das gewählte Backup im Hintergrund (Argon2). Geschrieben wird dabei nichts.
    pub(super) fn check_backup(&mut self, ctx: egui::Context, now: Instant) {
        let (Ok(files), Some(Gate::Form(form)), None) = (&self.files, &mut self.gate, &self.pending) else { return };
        let files = files.clone();
        let Some(source) = form.source.clone() else {
            self.set_status("Bitte zuerst ein Backup wählen", true);
            return;
        };
        // Neu bestimmen: Tresor oder Backup können sich seit der Auswahl geändert haben.
        let shared = aegis_core::shares_password(&files, &source);
        form.shared = shared;
        self.unlock_form.code_start = aegis_core::missing_extra_key(&files, &source);
        let clock = SystemTime::now();
        self.master_attempts.refresh(&files.vault, now, clock);
        self.restore_attempts.refresh(&attempts_key(&files), now, clock);
        if self.restore_waiting(shared, now).is_some() {
            return; // die Ansicht zeigt die Restzeit
        }
        if self.unlock_form.password.is_empty() {
            self.set_status("Bitte das Master-Passwort des Backups eingeben", true);
            return;
        }
        if self.wrong_pin_length() {
            return;
        }
        let code = match self.typed_code() {
            Ok(code) => code,
            Err(problem) => return self.set_status(problem, true),
        };
        // Wie beim Entsperren vor der Prüfung zählen: Beenden der App spart keinen Versuch.
        if shared {
            self.master_attempts.begin(&files.vault, now, clock);
        } else {
            self.restore_attempts.begin(&attempts_key(&files), now, clock);
        }
        let (password, pin) = (self.unlock_form.password.clone(), self.unlock_form.pin.clone());
        self.status.text.clear();
        let task = Task::spawn(
            move || {
                let backup =
                    Backup::open_with_code(&files, &source, password.as_bytes(), pin.as_bytes(), code.as_ref());
                Ok(backup.map(Unlocked::Backup))
            },
            move || ctx.request_repaint(),
        );
        self.pending = Some((task, UnlockKind::Restore { shared }));
    }

    /// Der letzte Versuch lag nicht am Master-Passwort und zählt nicht.
    pub(super) fn cancel_attempt(&mut self, kind: UnlockKind) {
        let Ok(files) = &self.files else { return };
        match kind {
            UnlockKind::Master | UnlockKind::Restore { shared: true } => self.master_attempts.cancel(&files.vault),
            UnlockKind::Restore { shared: false } => self.restore_attempts.cancel(&attempts_key(files)),
            UnlockKind::Pin => {}
        }
    }

    pub(super) fn restore_failed(&mut self, ctx: &egui::Context, kind: UnlockKind, error: AegisError, now: Instant) {
        match error {
            // Auch ein Rateversuch am Tresor selbst: gleiche Folgen wie im Sperrbildschirm.
            AegisError::Crypto if kind == (UnlockKind::Restore { shared: true }) => self.wrong_master(ctx),
            AegisError::Crypto => {
                self.unlock_form.password.zeroize();
                forget_text_edits(ctx, &[UNLOCK_PASSWORD_ID]);
                self.set_restore_failure("Falsches Master-Passwort oder beschädigte Datei");
            }
            AegisError::WrongPin => {
                self.cancel_attempt(kind);
                self.wrong_restore_pin(ctx, now);
            }
            e => self.unlock_problem(kind, e.to_string()),
        }
    }

    /// Meldet eine PIN mit falscher Länge. Ohne PIN geht es weiter: Sehr alte Backups haben keine.
    fn wrong_pin_length(&mut self) -> bool {
        let wrong = !self.unlock_form.pin.is_empty() && !pin_rules::is_well_formed(&self.unlock_form.pin);
        if wrong {
            self.set_status(WRONG_PIN_LENGTH, true);
        }
        wrong
    }

    fn wrong_restore_pin(&mut self, ctx: &egui::Context, now: Instant) {
        let Ok(files) = &self.files else { return };
        self.restore_attempts.begin(&attempts_key(files), now, SystemTime::now());
        self.unlock_form.pin.zeroize();
        forget_text_edits(ctx, &[UNLOCK_PIN_ID]);
        self.set_restore_failure("Falsche PIN");
    }

    pub(super) fn set_restore_failure(&mut self, what: &str) {
        // `false`: Fehler an einem Backup löschen nie den Tresor.
        let text = match self.restore_attempts.failure(false) {
            MasterFailure::Retry { left, then } => retry_text(what, left, then, ""),
            MasterFailure::Wait(_) | MasterFailure::Destroy => what.to_string(),
        };
        self.set_status(text, true);
    }

    /// Versuch mit einem Master-Passwort bei offenem Tresor. Alle Stellen zählen gemeinsam und mit denselben
    /// Wartezeiten wie beim Wiederherstellen, damit es sich hier nicht schneller raten lässt als im
    /// Sperrbildschirm. Nicht dessen Zähler: Den setzt schon das Entsperren mit der PIN zurück, und er kann
    /// zum Löschen des Tresors führen. `None`: Wartezeit oder falsch, die Meldung dazu steht dann schon da.
    pub(super) fn try_open_master<T>(
        &mut self,
        now: Instant,
        attempt: impl FnOnce(&mut Session) -> Result<T, AegisError>,
    ) -> Option<Result<T, AegisError>> {
        let (Ok(files), Some(session)) = (&self.files, &mut self.session) else { return None };
        let (key, clock) = (attempts_key(files), SystemTime::now());
        self.restore_attempts.refresh(&key, now, clock);
        if let Some(left) = self.restore_attempts.waiting(now) {
            self.set_status(wait_text(left), true);
            return None;
        }
        self.restore_attempts.begin(&key, now, clock);
        let result = attempt(session);
        match result {
            Ok(_) => self.restore_attempts.clear(&key),
            Err(AegisError::WrongPassword) => {
                self.set_restore_failure("Falsches Master-Passwort");
                return None;
            }
            Err(_) => self.restore_attempts.cancel(&key),
        }
        Some(result)
    }

    pub(super) fn show_backup(&mut self, ctx: &egui::Context, backup: Backup) {
        let stand = match &self.gate {
            Some(Gate::Form(Form { source: Some(source), .. })) => stand_text(&backup.info(), source),
            _ => return, // die Ansicht wurde inzwischen verlassen
        };
        self.clear_unlock_fields(ctx);
        self.gate = Some(Gate::Backup { backup: Box::new(backup), stand });
    }

    pub(super) fn show_unconfirmed(&mut self, ctx: &egui::Context, vault: Unconfirmed) {
        let Ok(files) = &self.files else { return };
        let stand = stand_text(&vault.info(), &files.vault);
        self.clear_unlock_fields(ctx);
        self.gate = Some(Gate::Unconfirmed { vault: Box::new(vault), stand });
    }

    /// Ersetzt den Tresor durch das geprüfte Backup und öffnet ihn.
    pub(super) fn restore_backup(&mut self, ctx: &egui::Context, now: Instant) {
        let Some(Gate::Backup { backup, .. }) = self.gate.take() else { return };
        match backup.restore() {
            Ok(session) => {
                self.enter_restored(ctx, session, now);
                if self.status.text.is_empty() {
                    self.set_saved_status("Backup wiederhergestellt");
                }
            }
            Err(e) => {
                self.set_status(format!("Wiederherstellen fehlgeschlagen, dein Tresor ist unverändert: {e}"), true)
            }
        }
    }

    pub(super) fn confirm_vault(&mut self, ctx: &egui::Context, now: Instant) {
        if self.wrong_pin_length() {
            return;
        }
        let (Ok(files), Some(Gate::Unconfirmed { vault, .. })) = (&self.files, &self.gate) else { return };
        if vault.needs_pin() {
            self.restore_attempts.refresh(&attempts_key(files), now, SystemTime::now());
            if self.restore_attempts.waiting(now).is_some() {
                return; // die Ansicht zeigt die Restzeit
            }
            match vault.check_pin(self.unlock_form.pin.as_bytes()) {
                Ok(()) => {}
                Err(AegisError::WrongPin) => return self.wrong_restore_pin(ctx, now),
                Err(e) => return self.set_status(e.to_string(), true),
            }
        }
        let Some(Gate::Unconfirmed { vault, .. }) = self.gate.take() else { return };
        match vault.confirm(self.unlock_form.pin.as_bytes()) {
            Ok(session) => self.enter_restored(ctx, session, now),
            Err(e) => self.set_status(e.to_string(), true),
        }
    }

    fn enter_restored(&mut self, ctx: &egui::Context, session: Session, now: Instant) {
        if let Ok(files) = &self.files {
            self.restore_attempts.clear(&attempts_key(files));
        }
        // Das Master-Passwort wurde vor der Bestätigung geprüft und zählt nicht mehr mit.
        self.enter_vault(ctx, UnlockKind::Master, session, 0, now);
    }

    /// Die Tresordatei ist älter als der gemerkte Stand oder gehört nicht zu diesem Tresor.
    pub(super) fn vault_refused(&mut self, ctx: &egui::Context, kind: UnlockKind, error: &AegisError) {
        self.cancel_attempt(kind);
        self.clear_unlock_fields(ctx);
        self.warn("Tresordatei abgelehnt", refusal_text(error));
    }

    pub(super) fn gate_view(&mut self, ui: &mut egui::Ui, now: Instant) {
        let (top, title) = match &self.gate {
            // Das längste Formular beginnt höher, sonst passt die Meldung darunter nicht ins Fenster.
            Some(Gate::Form(_)) => (20.0, "Backup wiederherstellen"),
            Some(Gate::Backup { .. }) => (LOCK_TOP, "Dieses Backup nehmen?"),
            _ => (LOCK_TOP, "Ist das dein Tresor?"),
        };
        let mut ui = lock_column(ui, top, title);
        match &self.gate {
            Some(Gate::Form(_)) => self.form_view(&mut ui, now),
            Some(Gate::Backup { .. }) => self.backup_view(&mut ui, now),
            Some(Gate::Unconfirmed { .. }) => self.unconfirmed_view(&mut ui, now),
            None => {}
        }
        // Erst nach der Ansicht, damit ein Klick in diesem Durchlauf schon zählt.
        let warning = match &self.gate {
            Some(Gate::Form(Form { shared: true, .. })) if self.pending.is_none() => self.earlier_failures(),
            _ => None,
        };
        let shown = if self.status.text.is_empty() { warning } else { Some(self.status.text.clone()) };
        if let Some(text) = shown.filter(|_| self.session.is_none()) {
            ui.add_space(LOCK_MESSAGE_GAP);
            self.lock_message(&mut ui, &text, self.status.error || self.status.text.is_empty());
        }
    }

    fn form_view(&mut self, ui: &mut egui::Ui, now: Instant) {
        let Some(Gate::Form(form)) = &self.gate else { return };
        let busy = self.pending.is_some();
        let waiting = if busy { None } else { self.restore_waiting(form.shared, now) };
        let enabled = !busy && waiting.is_none();
        let chosen = match (&form.source, &self.files) {
            (Some(source), Ok(files)) => source_text(source, files),
            _ => "Noch keine Datei gewählt".to_string(),
        };

        let code_start = self.unlock_form.code_start.clone();
        let intro = if code_start.is_some() {
            "Gib Master-Passwort, PIN und Notfallcode ein."
        } else {
            "Du brauchst Master-Passwort und PIN des Backups. Vor dem Ersetzen siehst du den Stand."
        };
        lock_text(ui, intro, 14.0, theme::MUTED);
        ui.add_space(LOCK_FORM_GAP);

        lock_text(ui, &chosen, 14.0, theme::TEXT);
        if ui.add_enabled(!busy, theme::secondary_button("Andere Datei wählen…")).clicked() {
            self.browse = true;
        }
        ui.add_space(LOCK_FIELD_GAP);

        // Mit dem Notfallcode dazu ist das Fenster zu niedrig für alle Felder untereinander.
        let mut enter = false;
        if let Some(start) = code_start {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                for (width, field) in [(208.0, Self::master_field as FormField), (104.0, Self::pin_field)] {
                    let part = Layout::top_down(Align::Min);
                    ui.allocate_ui_with_layout(egui::vec2(width, 0.0), part, |ui| enter |= field(self, ui, enabled));
                }
            });
            ui.add_space(LOCK_FIELD_GAP);
            enter |= self.unlock_code_field(ui, &start, enabled);
        } else {
            enter |= self.master_field(ui, enabled);
            ui.add_space(LOCK_FIELD_GAP);
            enter |= self.pin_field(ui, enabled);
        }
        ui.add_space(LOCK_BUTTON_GAP);

        if let Some(left) = waiting {
            wait_notice(ui, left);
        } else {
            let label = if busy { "Wird geprüft…" } else { "Backup prüfen" };
            let response = unlock_button(ui, label, busy);
            if (response.clicked() || enter) && enabled {
                self.check_backup(ui.ctx().clone(), now);
            }
        }
        if !busy {
            self.back_link(ui, "Zurück");
        }
    }

    fn master_field(&mut self, ui: &mut egui::Ui, enabled: bool) -> bool {
        field_label(ui, "Master-Passwort");
        let field = ui.add_enabled(enabled, password_input(&mut self.unlock_form.password, UNLOCK_PASSWORD_ID));
        if enabled && std::mem::take(&mut self.unlock_form.focus_password) {
            field.request_focus();
        }
        field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
    }

    fn pin_field(&mut self, ui: &mut egui::Ui, enabled: bool) -> bool {
        field_label(ui, "PIN");
        let field = ui.add_enabled(enabled, pin_input(&mut self.unlock_form.pin, UNLOCK_PIN_ID));
        if field.changed() {
            keep_digits(&mut self.unlock_form.pin);
        }
        field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
    }

    fn backup_view(&mut self, ui: &mut egui::Ui, now: Instant) {
        let Some(Gate::Backup { backup, stand }) = &self.gate else { return };
        let turns_off = backup.turns_extra_key_off();
        let replaces = self.files.as_ref().is_ok_and(|f| f.vault.exists());
        let text = if replaces {
            "Dein jetziger Tresor wird ersetzt. Alles, was du nach diesem Stand gespeichert hast, fehlt danach. \
             Es gelten wieder Master-Passwort und PIN aus dem Backup."
        } else {
            "Der Tresor wird auf diesem PC eingerichtet. Es gelten Master-Passwort und PIN aus dem Backup."
        };
        lock_card(ui, Some(stand), text, 14.0, theme::MUTED);
        if turns_off {
            ui.add_space(LOCK_FIELD_GAP);
            lock_card(ui, Some("Die Zusatznummer ist danach aus"), NUMBER_LOST, 14.0, theme::DANGER);
        }
        ui.add_space(LOCK_FORM_GAP);
        if unlock_button(ui, "Wiederherstellen", false).clicked() {
            self.restore_backup(ui.ctx(), now);
            return;
        }
        self.back_link(ui, "Abbrechen");
    }

    fn unconfirmed_view(&mut self, ui: &mut egui::Ui, now: Instant) {
        let Some(Gate::Unconfirmed { vault, stand }) = &self.gate else { return };
        let (needs_pin, numbered) = (vault.needs_pin(), vault.info().saved_at.is_some());
        let waiting = self.restore_attempts.waiting(now).filter(|_| needs_pin);
        let text = if numbered {
            "Auf diesem PC ist für diesen Tresor kein Stand gemerkt. Nach einem PC-Wechsel oder einer \
             Neuinstallation ist das normal. Sonst könnte jemand eine ältere Datei eingespielt haben: Prüfe das Datum."
        } else {
            "Neu: Aegis merkt sich ab jetzt den letzten Stand und lehnt ältere Dateien ab. Bestätige dafür einmal \
             diese Datei. Erscheint diese Frage später noch einmal, könnte jemand eine ältere Datei eingespielt haben."
        };
        lock_card(ui, Some(stand), text, 14.0, if numbered { theme::DANGER } else { theme::MUTED });
        ui.add_space(LOCK_FORM_GAP);

        let mut enter = false;
        if needs_pin {
            field_label_with_hint(ui, "PIN", self.paste_hint());
            let field = ui.add_enabled(waiting.is_none(), pin_input(&mut self.unlock_form.pin, UNLOCK_PIN_ID));
            if field.changed() {
                keep_digits(&mut self.unlock_form.pin);
                self.unlock_form.paste_refused = false;
            }
            enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            ui.add_space(LOCK_BUTTON_GAP);
        }
        if let Some(left) = waiting {
            wait_notice(ui, left);
        } else if unlock_button(ui, "Ja, öffnen", false).clicked() || enter {
            self.confirm_vault(ui.ctx(), now);
            return;
        }
        self.back_link(ui, "Nein, nicht öffnen");
    }

    fn back_link(&mut self, ui: &mut egui::Ui, label: &str) {
        ui.add_space(LOCK_BUTTON_GAP);
        if ui.add(theme::link_button(label, theme::ACCENT, 13.0)).clicked() {
            self.close_gate(ui.ctx());
        }
    }
}

/// „Stand: 22.12.2026, 16:05 Uhr · 42 Einträge“. Ohne eigenen Stand das Änderungsdatum der Datei; das
/// lässt sich fälschen, deshalb steht dabei, woher es kommt.
fn stand_text(info: &VaultInfo, path: &Path) -> String {
    let entries = match info.entries {
        1 => "1 Eintrag".to_string(),
        n => format!("{n} Einträge"),
    };
    let when = match info.saved_at {
        Some(t) => format!("Stand: {}", time_text(t)),
        None => match modified(path) {
            Some(t) => format!("Laut Windows zuletzt geändert: {}", time_text(t)),
            None => "Stand unbekannt".to_string(),
        },
    };
    format!("{when} · {entries}")
}

fn source_text(source: &Path, files: &VaultFiles) -> String {
    if aegis_core::automatic_backup(&files.vault).as_deref() == Some(source) {
        let when = modified(source).map(|t| format!(" vom {}", time_text(t))).unwrap_or_default();
        return format!("Sicherung{when}");
    }
    let name = source.file_name().unwrap_or(source.as_os_str());
    format!("Gewählt: {}", name.to_string_lossy())
}

fn refusal_text(error: &AegisError) -> String {
    let AegisError::Outdated { file, known } = error else { return error.to_string() };
    let file = file.map_or("älter, ohne Datum".to_string(), time_text);
    format!("{error}.\nStand der Datei: {file}\nLetzter Stand hier: {}", time_text(*known))
}

fn time_text(unix_seconds: u64) -> String {
    local_time::local(unix_seconds).unwrap_or_else(|| "unbekannt".to_string())
}

fn modified(path: &Path) -> Option<u64> {
    let time = fs::metadata(path).ok()?.modified().ok()?;
    time.duration_since(SystemTime::UNIX_EPOCH).ok().map(|d| d.as_secs())
}
