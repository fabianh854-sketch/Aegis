//! Ältere Tresordateien: Ablehnen, bewusstes Wiederherstellen eines Backups mit Master-Passwort und PIN
//! und die Rückfrage, wenn dieser PC den Stand des Tresors nicht kennt.

use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime},
};

use aegis_core::{AegisError, Backup, Unconfirmed, VaultFiles, VaultInfo};
use aegis_ui::theme;
use eframe::egui::{self, Align, Layout, Rect, RichText, UiBuilder};
use zeroize::Zeroize;

use super::{
    secret_fields::{forget_text_edits, keep_digits, password_input, pin_input, UNLOCK_PASSWORD_ID, UNLOCK_PIN_ID},
    unlock::{retry_text, wait_notice, UnlockKind, Unlocked},
    widgets::unlock_button,
    AegisApp, AUTO_LOCK_AFTER,
};
use crate::{attempts::MasterFailure, local_time, task::Task};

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

/// Unter diesem Namen zählen Fehlversuche beim Wiederherstellen (`vault.aegis.restore.tries`).
pub(super) fn attempts_key(files: &VaultFiles) -> PathBuf {
    let mut name = files.vault.as_os_str().to_owned();
    name.push(".restore");
    PathBuf::from(name)
}

impl AegisApp {
    pub(super) fn open_restore(&mut self, ctx: &egui::Context) {
        self.clear_unlock_fields(ctx);
        self.status.clear();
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
            form.source = Some(source);
            self.status.clear();
        }
    }

    pub(super) fn close_gate(&mut self, ctx: &egui::Context) {
        self.gate = None;
        self.clear_unlock_fields(ctx);
        self.status.clear();
        self.focus_pin = true;
    }

    fn clear_unlock_fields(&mut self, ctx: &egui::Context) {
        self.password.zeroize();
        self.confirm.zeroize();
        self.pin.zeroize();
        forget_text_edits(ctx, &[UNLOCK_PASSWORD_ID, super::secret_fields::UNLOCK_CONFIRM_ID, UNLOCK_PIN_ID]);
    }

    /// Ein entschlüsselter, aber nicht bestätigter Tresor bleibt nicht länger im Speicher als ein offener.
    pub(super) fn expire_gate(&mut self, ctx: &egui::Context, idle: Duration) {
        if !matches!(self.gate, Some(Gate::Backup { .. } | Gate::Unconfirmed { .. })) {
            return;
        }
        if idle >= AUTO_LOCK_AFTER {
            self.close_gate(ctx);
            self.set_status("Nach 5 Minuten ohne Bestätigung abgebrochen", false);
        } else {
            ctx.request_repaint_after(Duration::from_secs(10));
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
        let clock = SystemTime::now();
        self.master_attempts.refresh(&files.vault, now, clock);
        self.restore_attempts.refresh(&attempts_key(&files), now, clock);
        if self.restore_waiting(shared, now).is_some() {
            return; // die Ansicht zeigt die Restzeit
        }
        if self.password.is_empty() {
            self.set_status("Bitte das Master-Passwort des Backups eingeben", true);
            return;
        }
        // Wie beim Entsperren vor der Prüfung zählen: Beenden der App spart keinen Versuch.
        if shared {
            self.master_attempts.begin(&files.vault, now, clock);
        } else {
            self.restore_attempts.begin(&attempts_key(&files), now, clock);
        }
        let (password, pin) = (self.password.clone(), self.pin.clone());
        self.status.clear();
        let task = Task::spawn(
            move || Ok(Backup::open(&files, &source, password.as_bytes(), pin.as_bytes()).map(Unlocked::Backup)),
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
                self.password.zeroize();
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

    fn wrong_restore_pin(&mut self, ctx: &egui::Context, now: Instant) {
        let Ok(files) = &self.files else { return };
        self.restore_attempts.begin(&attempts_key(files), now, SystemTime::now());
        self.pin.zeroize();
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
                if self.status.is_empty() {
                    self.set_saved_status("Backup wiederhergestellt");
                }
            }
            Err(e) => {
                self.set_status(format!("Wiederherstellen fehlgeschlagen, dein Tresor ist unverändert: {e}"), true)
            }
        }
    }

    pub(super) fn confirm_vault(&mut self, ctx: &egui::Context, now: Instant) {
        let (Ok(files), Some(Gate::Unconfirmed { vault, .. })) = (&self.files, &self.gate) else { return };
        if vault.needs_pin() {
            self.restore_attempts.refresh(&attempts_key(files), now, SystemTime::now());
            if self.restore_attempts.waiting(now).is_some() {
                return; // die Ansicht zeigt die Restzeit
            }
            match vault.check_pin(self.pin.as_bytes()) {
                Ok(()) => {}
                Err(AegisError::WrongPin) => return self.wrong_restore_pin(ctx, now),
                Err(e) => return self.set_status(e.to_string(), true),
            }
        }
        let Some(Gate::Unconfirmed { vault, .. }) = self.gate.take() else { return };
        match vault.confirm(self.pin.as_bytes()) {
            Ok(session) => self.enter_restored(ctx, session, now),
            Err(e) => self.set_status(e.to_string(), true),
        }
    }

    fn enter_restored(&mut self, ctx: &egui::Context, session: aegis_core::Session, now: Instant) {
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
        self.set_status(refusal_text(error), true);
    }

    pub(super) fn gate_view(&mut self, ui: &mut egui::Ui, now: Instant) {
        let height = match &self.gate {
            Some(Gate::Unconfirmed { vault, .. }) if vault.needs_pin() => 400.0,
            Some(Gate::Unconfirmed { .. } | Gate::Backup { .. }) => 310.0,
            _ => 480.0,
        };
        let column = Rect::from_center_size(ui.max_rect().center(), egui::vec2(320.0, height));
        let mut ui = ui.new_child(UiBuilder::new().max_rect(column).layout(Layout::top_down(Align::Min)));
        ui.spacing_mut().item_spacing.y = 8.0;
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
        let shown = if self.status.is_empty() { warning } else { Some(self.status.clone()) };
        if let Some(text) = shown.filter(|_| self.session.is_none()) {
            let color = if self.status_error || self.status.is_empty() { theme::DANGER } else { theme::MUTED };
            ui.label(RichText::new(text).size(13.0).color(color));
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

        ui.vertical_centered(|ui| ui.label(theme::heading("Backup wiederherstellen", 27.0)));
        ui.add_space(4.0);
        let intro = "Du brauchst das Master-Passwort und die PIN des Backups. Bevor etwas ersetzt wird, siehst du \
                     den Stand und kannst abbrechen.";
        ui.label(RichText::new(intro).size(14.0).color(theme::MUTED));
        ui.add_space(4.0);

        ui.label(RichText::new(chosen).size(14.0));
        if ui.add_enabled(!busy, theme::secondary_button("Andere Datei wählen…")).clicked() {
            self.browse = true;
        }
        ui.add_space(4.0);

        ui.label(theme::muted("Master-Passwort", 13.0));
        let first = ui.add_enabled(enabled, password_input(&mut self.password, UNLOCK_PASSWORD_ID));
        ui.label(theme::muted("PIN", 13.0));
        let second = ui.add_enabled(enabled, pin_input(&mut self.pin, UNLOCK_PIN_ID));
        if second.changed() {
            keep_digits(&mut self.pin);
        }
        let enter = (first.lost_focus() || second.lost_focus()) && ui.input(|i| i.key_pressed(egui::Key::Enter));
        ui.add_space(4.0);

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

    fn backup_view(&mut self, ui: &mut egui::Ui, now: Instant) {
        let Some(Gate::Backup { stand, .. }) = &self.gate else { return };
        let replaces = self.files.as_ref().is_ok_and(|f| f.vault.exists());
        ui.vertical_centered(|ui| ui.label(theme::heading("Dieses Backup nehmen?", 27.0)));
        ui.add_space(8.0);
        ui.label(theme::medium(stand.as_str(), 15.0));
        let text = if replaces {
            "Dein jetziger Tresor wird ersetzt. Alles, was du nach diesem Stand gespeichert hast, fehlt danach. \
             Es gelten wieder Master-Passwort und PIN aus dem Backup."
        } else {
            "Der Tresor wird auf diesem PC eingerichtet. Es gelten Master-Passwort und PIN aus dem Backup."
        };
        ui.label(RichText::new(text).size(14.0).color(theme::MUTED));
        ui.add_space(12.0);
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
        ui.vertical_centered(|ui| ui.label(theme::heading("Ist das dein Tresor?", 27.0)));
        ui.add_space(8.0);
        ui.label(theme::medium(stand.as_str(), 15.0));
        let text = if numbered {
            "Auf diesem PC ist für diesen Tresor kein Stand gemerkt. Nach einem PC-Wechsel oder einer \
             Neuinstallation ist das normal. Sonst könnte jemand eine ältere Datei eingespielt haben: Prüfe das Datum."
        } else {
            "Neu: Aegis merkt sich ab jetzt den letzten Stand und lehnt ältere Dateien ab. Bestätige dafür einmal \
             diese Datei. Erscheint diese Frage später noch einmal, könnte jemand eine ältere Datei eingespielt haben."
        };
        ui.label(RichText::new(text).size(14.0).color(if numbered { theme::DANGER } else { theme::MUTED }));
        ui.add_space(8.0);

        let mut enter = false;
        if needs_pin {
            ui.label(theme::muted("PIN", 13.0));
            let field = ui.add_enabled(waiting.is_none(), pin_input(&mut self.pin, UNLOCK_PIN_ID));
            if field.changed() {
                keep_digits(&mut self.pin);
            }
            enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            ui.add_space(4.0);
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
        ui.vertical_centered(|ui| {
            if ui.add(theme::link_button(label, theme::ACCENT, 13.0)).clicked() {
                self.close_gate(ui.ctx());
            }
        });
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
