//! Einstellungen der freiwilligen Zusatznummer: einschalten, Notfallcode zeigen, wechseln, ausschalten.
//!
//! Der Notfallcode ist nur zum Aufschreiben da: kein Knopf zum Kopieren, keine Datei. Eingeschaltet wird
//! erst, wenn er einmal ganz abgetippt wurde. Beim Sperren und beim Verlassen der Einstellungen ist alles,
//! was hier steht, weg.

use std::{
    mem::Discriminant,
    time::{Duration, Instant, SystemTime},
};

use aegis_core::{AegisError, ExtraKeySwitch, MasterChange};
use aegis_ui::{motion, theme};
use eframe::egui::{self, Color32, RichText};
use zeroize::{Zeroize, Zeroizing};

use super::{
    pin::{PIN_BLOCKED, WRONG_PIN_LENGTH},
    restore::attempts_key,
    secret_fields::{
        code_field, forget_shown_text, forget_text_edits, grouped_code, keep_digits, password_input, pin_input,
        secret_hint, EXTRA_KEY_CODE_ID, EXTRA_KEY_MASTER_ID, EXTRA_KEY_PIN_ID,
    },
    unlock::{wait_notice, wait_text},
    widgets::{setting_row, text_button, BUTTON_ROW_HEIGHT},
    AegisApp,
};
use crate::{pin_rules, task::Task};

/// Was der Nutzer mit der Zusatznummer vorhat. Alles davon verlangt das Master-Passwort.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Plan {
    TurnOn,
    /// Neue Nummer statt der bisherigen.
    Renew,
    TurnOff,
    /// Notfallcode noch einmal anzeigen, zusätzlich mit PIN.
    Show,
}

/// Was unter der Zeile „Zusatznummer“ aufgeklappt ist.
#[derive(Default)]
pub(super) enum Panel {
    #[default]
    Closed,
    /// Eingeschaltet: Auswahl, was zu tun ist.
    Choice,
    /// Erklärung und Master-Passwort.
    Password(Plan),
    /// Neuer Notfallcode zum Aufschreiben.
    WriteDown(Plan, Box<ExtraKeySwitch>),
    /// Notfallcode vom Zettel abtippen.
    TypeBack(Plan, Box<ExtraKeySwitch>),
    /// Notfallcode der jetzigen Nummer.
    Code(Zeroizing<String>),
    /// Geschafft, mit dem Hinweis, was mit alten Kopien ist.
    Done(Plan),
}

/// Ergebnis der langsamen Schritte im Hintergrund.
pub(super) enum Prepared {
    Switch(Box<ExtraKeySwitch>),
    Code(Zeroizing<String>),
}

pub(super) type PreparedResult = Result<Prepared, AegisError>;

/// Zustand der Zusatznummer in den Einstellungen.
#[derive(Default)]
pub(super) struct ExtraKeyForm {
    pub(super) panel: Panel,
    pub(super) master: Zeroizing<String>,
    pub(super) pin: Zeroizing<String>,
    pub(super) typed: Zeroizing<String>,
    pub(super) task: Option<(Task<PreparedResult>, Plan)>,
    /// Beim Aufklappen war die Deinstallation veraltet.
    pub(super) old_uninstaller: bool,
    /// Das Feld zum Abtippen soll den Fokus bekommen, sobald es gezeichnet wird. Vorher darf ihn niemand
    /// setzen: Mit einem Vorleseprogramm stürzt die App sonst ab.
    focus_code: bool,
    /// Zuletzt gezeigte Karte: Nur beim Wechsel rollt die Ansicht mit.
    shown: Option<Discriminant<Panel>>,
}

/// Klick in einer der Karten.
enum Action {
    Close,
    Choose(Plan),
    Continue(Plan),
    WrittenDown,
    ShowAgain,
    Finish,
}

impl AegisApp {
    /// Zuklappen und alles Geheime darin vergessen.
    pub(super) fn close_extra_key(&mut self, ctx: &egui::Context) {
        self.extra_key = ExtraKeyForm::default();
        forget_text_edits(ctx, &[EXTRA_KEY_MASTER_ID, EXTRA_KEY_PIN_ID, EXTRA_KEY_CODE_ID]);
        forget_shown_text(ctx);
    }

    pub(super) fn extra_key_row(&mut self, ui: &mut egui::Ui) {
        let start = self.session.as_ref().and_then(|s| s.extra_key_start());
        let open = !matches!(self.extra_key.panel, Panel::Closed);
        let label = match (open, &start) {
            (true, _) => "Schließen",
            (false, None) => "Einschalten",
            (false, Some(_)) => "Verwalten",
        };
        let hint = match &start {
            None => "Aus. Schützt kopierte Tresordateien zusätzlich zum Master-Passwort".to_string(),
            Some(start) => format!("Eingeschaltet. Dein Notfallcode beginnt mit {start}"),
        };
        let clicked = setting_row(ui, "Zusatznummer für den Tresor", Some(&hint), BUTTON_ROW_HEIGHT, |ui| {
            ui.add(theme::secondary_button(label)).clicked()
        });
        if clicked {
            self.close_extra_key(ui.ctx());
            if !open {
                self.extra_key.panel = if start.is_some() { Panel::Choice } else { Panel::Password(Plan::TurnOn) };
                self.extra_key.old_uninstaller = start.is_none() && (self.uninstaller_is_old)();
            }
        }

        let mut action = None;
        let open = !matches!(self.extra_key.panel, Panel::Closed);
        motion::reveal(ui, "extra_key", open, |ui| {
            let warning = matches!(self.extra_key.panel, Panel::Password(Plan::TurnOn));
            let card = if warning { theme::danger_card() } else { theme::card() };
            let shown = card.show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 8.0;
                action = self.extra_key_card(ui);
            });
            // Ist die nächste Karte höher, läge ihr Knopf sonst unter dem Rand. Das Aufklappen rollt selbst.
            let now = std::mem::discriminant(&self.extra_key.panel);
            if self.extra_key.shown.replace(now).is_some_and(|before| before != now) {
                ui.scroll_to_rect(shown.response.rect.expand2(egui::vec2(0.0, 8.0)), None);
            }
            ui.add_space(8.0);
        });
        if let Some(action) = action {
            self.extra_key_action(ui.ctx(), action, Instant::now());
        }
    }

    fn extra_key_card(&mut self, ui: &mut egui::Ui) -> Option<Action> {
        let busy = self.extra_key.task.is_some();
        let waiting = match self.extra_key.panel {
            Panel::Password(plan) if !busy => self.extra_key_waiting(plan, Instant::now()),
            _ => None,
        };
        let form = &mut self.extra_key;
        let mut action = None;
        match &form.panel {
            Panel::Closed => {}
            Panel::Choice => {
                title(ui, "Was möchtest du tun?", theme::TEXT);
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    for (label, plan) in
                        [("Notfallcode anzeigen", Plan::Show), ("Neuen Notfallcode erzeugen", Plan::Renew)]
                    {
                        if ui.add(theme::secondary_button(label)).clicked() {
                            action = Some(Action::Choose(plan));
                        }
                    }
                    ui.add_space(10.0);
                    if text_button(ui, "Ausschalten", theme::DANGER, 14.0).clicked() {
                        action = Some(Action::Choose(Plan::TurnOff));
                    }
                });
            }
            &Panel::Password(plan) => {
                let (heading, texts, button) = password_texts(plan);
                title(ui, heading, if plan == Plan::TurnOn { theme::DANGER } else { theme::TEXT });
                for text in texts {
                    ui.label(RichText::new(*text).size(14.0));
                }
                if plan == Plan::TurnOn && form.old_uninstaller {
                    ui.label(RichText::new(OLD_UNINSTALLER).size(14.0).color(theme::DANGER));
                }
                ui.add_space(4.0);
                let hint = secret_hint("Master-Passwort");
                let field = password_input(&mut form.master, EXTRA_KEY_MASTER_ID).hint_text(hint);
                let field = ui.add_enabled(!busy, field);
                let mut enter = enter_in(ui, &field);
                if plan == Plan::Show {
                    let hint = secret_hint("PIN");
                    let field = ui.add_enabled(!busy, pin_input(&mut form.pin, EXTRA_KEY_PIN_ID).hint_text(hint));
                    if field.changed() {
                        keep_digits(&mut form.pin);
                    }
                    enter |= enter_in(ui, &field);
                }
                ui.add_space(4.0);
                let label = if busy { "Einen Moment…" } else { button };
                if let Some(left) = waiting {
                    wait_notice(ui, left);
                } else if ui.add_enabled(!busy, theme::accent_button(label)).clicked() || enter {
                    action = Some(Action::Continue(plan));
                }
            }
            Panel::WriteDown(_, switch) => {
                title(ui, "Schreib diesen Notfallcode auf Papier auf", theme::TEXT);
                code_box(ui, switch.code().unwrap_or_default());
                ui.label(theme::muted(
                    "Die Buchstaben I, L, O und U kommen nicht vor: Ein Kreis ist immer eine Null, ein Strich immer \
                     eine Eins. Im nächsten Schritt tippst du den Code zur Kontrolle ab.",
                    14.0,
                ));
                ui.add_space(4.0);
                if ui.add(theme::accent_button("Ich habe ihn aufgeschrieben")).clicked() {
                    action = Some(Action::WrittenDown);
                }
            }
            Panel::TypeBack(plan, _) => {
                let button = if *plan == Plan::Renew { "Code wechseln" } else { "Einschalten" };
                title(ui, "Tippe den Notfallcode von deinem Zettel ab", theme::TEXT);
                if std::mem::take(&mut form.focus_code) {
                    ui.memory_mut(|m| m.request_focus(egui::Id::unique(EXTRA_KEY_CODE_ID)));
                }
                let enter = code_field(ui, true, &mut form.typed, EXTRA_KEY_CODE_ID, false);
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 16.0;
                    if ui.add(theme::accent_button(button)).clicked() || enter {
                        action = Some(Action::Finish);
                    }
                    if ui.add(theme::link_button("Code noch einmal zeigen", theme::ACCENT, 13.0)).clicked() {
                        action = Some(Action::ShowAgain);
                    }
                });
            }
            Panel::Code(code) => {
                title(ui, "Dein Notfallcode", theme::TEXT);
                code_box(ui, code);
                ui.label(theme::muted(KEEP_IT_SAFE, 14.0));
                ui.add_space(4.0);
                if ui.add(theme::accent_button("Fertig")).clicked() {
                    action = Some(Action::Close);
                }
            }
            &Panel::Done(plan) => {
                let (heading, texts) = done_texts(plan);
                title(ui, heading, theme::TEXT);
                for text in texts {
                    ui.label(RichText::new(*text).size(14.0));
                }
                ui.add_space(4.0);
                if ui.add(theme::accent_button("Verstanden")).clicked() {
                    action = Some(Action::Close);
                }
            }
        }
        action
    }

    fn extra_key_action(&mut self, ctx: &egui::Context, action: Action, now: Instant) {
        let panel = std::mem::take(&mut self.extra_key.panel);
        self.extra_key.panel = match (action, panel) {
            (Action::Close, _) => return self.close_extra_key(ctx),
            (Action::Choose(plan), _) => Panel::Password(plan),
            (Action::Continue(plan), panel) => {
                self.extra_key.panel = panel;
                return self.prepare_extra_key(ctx, plan, now);
            }
            (Action::WrittenDown, Panel::WriteDown(plan, switch)) => {
                self.extra_key.focus_code = true;
                Panel::TypeBack(plan, switch)
            }
            (Action::ShowAgain, Panel::TypeBack(plan, switch)) => {
                // Sonst ließe sich der Code neben dem Feld ablesen statt vom Zettel.
                self.extra_key.typed.zeroize();
                forget_text_edits(ctx, &[EXTRA_KEY_CODE_ID]);
                Panel::WriteDown(plan, switch)
            }
            (Action::Finish, Panel::TypeBack(plan, switch)) => {
                self.extra_key.panel = Panel::TypeBack(plan, switch);
                return self.finish_extra_key(ctx);
            }
            (_, panel) => panel,
        };
    }

    /// Verbleibende Wartezeit. Das Master-Passwort zählt mit allen Stellen, die es bei offenem Tresor
    /// verlangen, die PIN mit dem Sperrbildschirm.
    pub(super) fn extra_key_waiting(&self, plan: Plan, now: Instant) -> Option<Duration> {
        self.restore_attempts.waiting(now).max(self.pin_guard.waiting(now).filter(|_| plan == Plan::Show))
    }

    /// Prüft das Master-Passwort im Hintergrund und bereitet den Schritt vor. Falsche Eingaben zählen mit
    /// denen an anderen Stellen zusammen, damit sich hier nichts schneller raten lässt.
    pub(super) fn prepare_extra_key(&mut self, ctx: &egui::Context, plan: Plan, now: Instant) {
        let (Ok(files), None) = (&self.files, &self.extra_key.task) else { return };
        let (key, clock) = (attempts_key(files), SystemTime::now());
        self.restore_attempts.refresh(&key, now, clock);
        if plan == Plan::Show && self.pin_guard.blocked() {
            return self.set_status(PIN_BLOCKED, true);
        }
        if let Some(left) = self.extra_key_waiting(plan, now) {
            return self.set_status(wait_text(left), true);
        }
        if self.extra_key.master.is_empty() {
            return self.set_status("Bitte das Master-Passwort eingeben", true);
        }
        if plan == Plan::Show && !pin_rules::is_well_formed(&self.extra_key.pin) {
            return self.set_status(WRONG_PIN_LENGTH, true);
        }
        let Some(session) = &self.session else { return };
        let job = session.extra_key_job();
        self.restore_attempts.begin(&key, now, clock);
        let kdf = self.kdf.clone();
        let master = std::mem::take(&mut self.extra_key.master);
        let pin = std::mem::take(&mut self.extra_key.pin);
        forget_text_edits(ctx, &[EXTRA_KEY_MASTER_ID, EXTRA_KEY_PIN_ID]);
        let repaint = ctx.clone();
        let task = Task::spawn(
            move || {
                let master = master.as_bytes();
                let switch = |switch| Prepared::Switch(Box::new(switch));
                Ok(match plan {
                    Plan::TurnOn | Plan::Renew => job.turn_on(master, &kdf).map(switch),
                    Plan::TurnOff => job.turn_off(master, &kdf).map(switch),
                    Plan::Show => job.show_code(master, pin.as_bytes()).map(Prepared::Code),
                })
            },
            move || repaint.request_repaint(),
        );
        self.extra_key.task = Some((task, plan));
    }

    /// Übernimmt das Ergebnis von [`AegisApp::prepare_extra_key`].
    pub(super) fn poll_extra_key(&mut self, ctx: &egui::Context, now: Instant) {
        let Some((task, plan)) = &self.extra_key.task else { return };
        let Some(result) = task.poll() else {
            return ctx.request_repaint_after(Duration::from_millis(100));
        };
        let plan = *plan;
        self.extra_key.task = None;
        let Ok(files) = &self.files else { return };
        let key = attempts_key(files);
        match result {
            Ok(Ok(prepared)) => {
                self.restore_attempts.clear(&key);
                match prepared {
                    Prepared::Code(code) => {
                        self.pin_guard.reset();
                        self.extra_key.panel = Panel::Code(code);
                    }
                    Prepared::Switch(switch) if plan == Plan::TurnOff => self.apply_extra_key(ctx, plan, &switch),
                    Prepared::Switch(switch) => self.extra_key.panel = Panel::WriteDown(plan, switch),
                }
            }
            Ok(Err(AegisError::WrongPassword)) => self.set_restore_failure("Falsches Master-Passwort"),
            Ok(Err(AegisError::WrongPin)) => {
                self.restore_attempts.clear(&key); // das Master-Passwort war richtig
                self.wrong_pin("Falsche PIN", PIN_BLOCKED, now);
            }
            Ok(Err(e)) => {
                self.restore_attempts.cancel(&key);
                self.set_status(extra_key_problem(&e), true);
            }
            Err(e) => {
                self.restore_attempts.cancel(&key);
                self.set_status(e, true);
            }
        }
    }

    /// Der Notfallcode ist abgetippt: umstellen, wenn er stimmt.
    pub(super) fn finish_extra_key(&mut self, ctx: &egui::Context) {
        match std::mem::take(&mut self.extra_key.panel) {
            Panel::TypeBack(plan, switch) => {
                self.apply_extra_key(ctx, plan, &switch);
                if !matches!(self.extra_key.panel, Panel::Done(_)) {
                    self.extra_key.panel = Panel::TypeBack(plan, switch);
                }
            }
            panel => self.extra_key.panel = panel,
        }
    }

    fn apply_extra_key(&mut self, ctx: &egui::Context, plan: Plan, switch: &ExtraKeySwitch) {
        let Some(session) = self.session.as_mut() else { return };
        match session.switch_extra_key(switch, &self.extra_key.typed) {
            Ok(outcome) => {
                self.close_extra_key(ctx);
                self.extra_key.panel = Panel::Done(plan);
                // Wie nach dem Entsperren mit dem Master-Passwort.
                self.pin_guard.reset();
                // Neuer Schlüssel: die PIN-Sperre enthielte sonst noch den alten.
                self.start_pin_wrap(ctx);
                match outcome {
                    MasterChange::Complete => self.set_saved_status(match plan {
                        Plan::TurnOff => "Zusatznummer ausgeschaltet",
                        Plan::Renew => "Notfallcode gewechselt",
                        Plan::TurnOn | Plan::Show => "Zusatznummer eingeschaltet",
                    }),
                    MasterChange::BackupNotRemoved(path) => self.warn(
                        "Altes Backup nicht gelöscht",
                        format!(
                            "Die Änderung gilt, aber das alte Backup {} konnte nicht entfernt werden – bitte manuell löschen",
                            path.display()
                        ),
                    ),
                }
            }
            Err(e @ AegisError::CodeTypo) => self.set_status(e.to_string(), true),
            Err(e) => self.warn(
                "Zusatznummer nicht geändert",
                format!("Die Zusatznummer konnte nicht geändert werden, dein Tresor ist unverändert: {e}"),
            ),
        }
    }
}

const KEEP_IT_SAFE: &str =
    "Bewahre den Notfallcode auf Papier auf, nicht auf diesem PC und nicht neben einer Kopie des Tresors.";

/// Hinweis bei [`AegisApp::uninstaller_is_old`].
pub(super) const OLD_UNINSTALLER: &str =
    "Die Deinstallation auf diesem PC ist veraltet: Sie löscht die Zusatznummer auch dann, wenn du deinen Tresor \
     behältst. Danach öffnet ihn nur noch der Notfallcode. Aegis erneuert sie bei der Suche nach Updates von selbst. \
     Kommt dieser Hinweis wieder, lade den aktuellen Installer von der Release-Seite, schließe Aegis und führe ihn \
     einmal aus. Dein Tresor bleibt dabei, wie er ist.";

/// Meldung für Einstellungen, die das Master-Passwort prüfen: Ohne die Nummer geht das nicht.
pub(super) fn extra_key_problem(error: &AegisError) -> String {
    match error {
        AegisError::ExtraKeyMissing { .. } => "Die Zusatznummer fehlt auf diesem PC. Bitte sperren und mit \
                                               Master-Passwort und Notfallcode entsperren"
            .to_string(),
        e => e.to_string(),
    }
}

/// Überschrift, Text und Knopf vor der Eingabe des Master-Passworts.
fn password_texts(plan: Plan) -> (&'static str, &'static [&'static str], &'static str) {
    match plan {
        Plan::TurnOn => (
            "Achtung: Ohne Notfallcode kommst du auf einem neuen PC nicht mehr an deinen Tresor",
            &[
                "Aegis speichert eine geheime Nummer nur auf diesem PC. Wer deine Tresordatei kopiert, kann sie dann \
                 auch mit deinem Master-Passwort nicht öffnen. Hier entsperrst du wie bisher.",
                "Für einen neuen PC oder nach einer Neuinstallation von Windows bekommst du einen Notfallcode. Geht \
                 er verloren, kann niemand den Tresor dort wieder öffnen, auch Aegis nicht. Bewahre ihn auf Papier \
                 auf, nicht auf diesem PC und nicht neben einer Kopie des Tresors.",
            ],
            "Weiter",
        ),
        Plan::Renew => (
            "Neuen Notfallcode erzeugen",
            &["Dein Tresor bekommt eine neue Nummer und du einen neuen Notfallcode. Der bisherige gilt danach nur noch \
               für Kopien, die du schon hast."],
            "Weiter",
        ),
        Plan::TurnOff => (
            "Zusatznummer ausschalten",
            &["Für eine kopierte Tresordatei reicht danach wieder allein dein Master-Passwort."],
            "Ausschalten",
        ),
        Plan::Show => (
            "Notfallcode anzeigen",
            &["Achte darauf, dass dir niemand auf den Bildschirm schaut."],
            "Anzeigen",
        ),
    }
}

fn done_texts(plan: Plan) -> (&'static str, &'static [&'static str]) {
    match plan {
        Plan::TurnOn | Plan::Show => (
            "Zusatznummer eingeschaltet",
            &[
                KEEP_IT_SAFE,
                "Kopien des Tresors von vorher, zum Beispiel auf einem USB-Stick, öffnen sich weiter allein mit dem \
                 Master-Passwort. Lösche sie und lege neue an.",
            ],
        ),
        Plan::Renew => (
            "Neuer Notfallcode gilt",
            &["Hebe den alten Zettel nur auf, solange du noch Kopien des Tresors von vorher hast: Sie brauchen den \
               alten Code. Lege am besten neue Kopien an und vernichte dann beides."],
        ),
        Plan::TurnOff => (
            "Zusatznummer ausgeschaltet",
            &["Den Notfallcode brauchst du nur noch für Kopien des Tresors von vorher. Lege am besten neue Kopien an, \
               dann kannst du den Zettel vernichten."],
        ),
    }
}

fn title(ui: &mut egui::Ui, text: &str, color: Color32) {
    ui.label(theme::medium(text, 15.0).color(color));
}

/// Notfallcode groß und in Gruppen. Gemalt statt als Textfeld: So lässt er sich nicht markieren und kopieren,
/// und andere Programme können ihn nicht auslesen. Windows legte für sie Kopien an, die liegen bleiben.
fn code_box(ui: &mut egui::Ui, code: &str) {
    theme::plain_card(theme::PANEL).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.vertical_centered(|ui| {
            let text = RichText::new(grouped_code(code).as_str()).monospace().size(22.0).line_height(Some(34.0));
            let wrap = Some(egui::TextWrapMode::Extend);
            let galley = egui::WidgetText::from(text).into_galley(ui, wrap, f32::INFINITY, egui::TextStyle::Body);
            let (rect, response) = ui.allocate_exact_size(galley.size(), egui::Sense::hover());
            ui.painter().galley(rect.min, galley, theme::TEXT);
            response.widget_info(|| {
                let text = "Der Notfallcode wird aus Sicherheitsgründen nicht vorgelesen";
                egui::WidgetInfo::labeled(egui::Role::Label, true, text)
            });
        });
    });
}

fn enter_in(ui: &egui::Ui, field: &egui::Response) -> bool {
    field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
}
