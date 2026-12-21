use std::{
    fs,
    path::PathBuf,
    time::{Duration, Instant, SystemTime},
};

use aegis_core::{AegisError, Entry, KdfParams, MasterChange, PinLock, Session, Vault};
use eframe::egui::{
    self, Align, Align2, FontId, Layout, Margin, Pos2, Rect, RichText, Rounding, Sense, Stroke,
    UiBuilder, ViewportCommand,
};
use zeroize::{Zeroize, Zeroizing};

use aegis_update::UpdateStatus;

use crate::{
    attempts::{
        countdown, duration_text, unlock_notice, MasterAttempts, MasterEntered, MasterFailure, PinFailure, PinGuard,
    },
    clipboard::{Backend, ClipboardGuard, SystemClipboard},
    generator,
    pin_rules::{self, PIN_LEN},
    settings,
    task::Task,
    theme,
    updates::{self, Banner},
};

const AUTO_LOCK_AFTER: Duration = Duration::from_secs(5 * 60);
const CLIPBOARD_CLEAR_AFTER: Duration = Duration::from_secs(30);
const STATUS_VISIBLE_FOR: Duration = Duration::from_secs(4);
const TITLE_BAR_HEIGHT: f32 = 40.0;
/// Wie oft die Statusdatei des Updaters während einer Prüfung gelesen wird.
const UPDATE_POLL_EVERY: Duration = Duration::from_millis(500);
/// So lange bleibt der Startbildschirm mindestens stehen, damit er nicht nur aufblitzt.
const SPLASH_MIN: Duration = Duration::from_millis(900);
/// Spätestens dann geht es zum Entsperren; die Prüfung läuft im Hintergrund weiter.
const SPLASH_MAX: Duration = Duration::from_secs(8);
/// So lange wird höchstens auf das Ergebnis der Update-Prüfung gewartet.
const UPDATE_POLL_FOR: Duration = Duration::from_secs(2 * 60);
const SIDEBAR_OPEN_WIDTH: f32 = 220.0;
const SIDEBAR_CLOSED_WIDTH: f32 = 56.0;
/// Mindestlänge für neue oder geänderte Master-Passwörter (in Zeichen, nicht Bytes).
const MIN_MASTER_LEN: usize = 12;
/// Feste Ids der Master-Passwort-Felder. Ihr egui-Zustand (Undo-Verlauf mit Klartextkopien)
/// wird über diese Ids gelöscht, sobald die App das Passwort selbst verwirft.
const UNLOCK_PASSWORD_ID: &str = "unlock_password";
const UNLOCK_CONFIRM_ID: &str = "unlock_confirm";
const CURRENT_MASTER_ID: &str = "current_master";
const NEW_MASTER_ID: &str = "new_master";
const NEW_MASTER_CONFIRM_ID: &str = "new_master_confirm";
const UNLOCK_PIN_ID: &str = "unlock_pin";
const CURRENT_PIN_ID: &str = "current_pin";
const NEW_PIN_ID: &str = "new_pin";
const NEW_PIN_CONFIRM_ID: &str = "new_pin_confirm";
/// Folge des letzten Versuchs, wenn das Löschen eingeschaltet ist („noch 1 Versuch, dann …“).
const VAULT_DELETED_NEXT: &str = "wird der Tresor gelöscht";

/// Womit gerade entsperrt wird.
#[derive(Clone, Copy, PartialEq)]
enum UnlockKind {
    /// Master-Passwort (auch Ersteinrichtung).
    Master,
    Pin,
}

/// Ergebnis eines Entsperr-Jobs. Der `AegisError` bleibt erhalten, damit eine falsche PIN
/// von anderen Fehlern unterschieden werden kann.
type UnlockResult = Result<Session, AegisError>;

#[derive(Clone, Copy, PartialEq)]
enum Nav {
    Entries,
    Generator,
    Settings,
}

/// Geöffneter Eintrag. `index` ist `None` für einen neuen Eintrag.
struct Editor {
    index: Option<usize>,
    entry: Entry,
    /// Stand beim Öffnen, um ungespeicherte Änderungen zu erkennen.
    original: Entry,
    reveal: bool,
    confirm_delete: bool,
    confirm_cancel: bool,
}

struct Settings {
    auto_lock: bool,
    clear_clipboard: bool,
}

/// Wartet auf das Ergebnis einer laufenden Update-Prüfung des Updaters.
struct UpdatePoll {
    /// Startzeit (Unix-Sekunden): nur Ergebnisse ab diesem Zeitpunkt zählen.
    started_at: u64,
    give_up_at: Instant,
    next_read: Instant,
    /// „Jetzt nach Updates suchen“: auch „kein Update“ und Fehler melden (die Startprüfung bleibt still).
    manual: bool,
}

/// Klick in der Hinweisleiste.
enum BannerAction {
    Install,
    Later,
    /// Installationsfehler gelesen und geschlossen.
    DismissInstallFailure,
    /// Startbildschirm verlassen, ohne etwas am Update zu ändern.
    Continue,
}

/// Startbildschirm beim Öffnen der App, solange die Update-Prüfung läuft.
struct Splash {
    shown_at: Instant,
}

/// Wie es auf dem Startbildschirm weitergeht.
#[derive(Debug, PartialEq)]
enum SplashStep {
    /// Prüfung läuft noch (oder Mindestzeit nicht um): weiter warten.
    Wait,
    /// Update gefunden: auf dem Startbildschirm anbieten.
    Offer,
    /// Kein Update, Fehler oder Zeit abgelaufen: weiter zum Entsperren.
    Leave,
}

/// Entscheidet anhand der verstrichenen Zeit, ob die Prüfung noch läuft, und ihres Ergebnisses.
fn splash_step(elapsed: Duration, checking: bool, status: Option<&UpdateStatus>) -> SplashStep {
    let found = matches!(status, Some(UpdateStatus::Available { .. }));
    if found && !checking {
        SplashStep::Offer
    } else if elapsed >= SPLASH_MAX {
        SplashStep::Leave
    } else if checking || elapsed < SPLASH_MIN {
        SplashStep::Wait
    } else {
        SplashStep::Leave
    }
}

pub struct AegisApp {
    /// Pfad zum Tresor oder Fehlertext, wenn er nicht bestimmt werden kann.
    path: Result<PathBuf, String>,
    /// Argon2-Parameter für neue Tresore, Passwortwechsel und die PIN-Sperre.
    /// Immer der Standard; nur Tests setzen schnellere Werte.
    kdf: KdfParams,
    // Entsperren
    password: Zeroizing<String>,
    confirm: Zeroizing<String>,
    /// Läuft gerade Entsperren/Anlegen im Hintergrund (Argon2)?
    pending: Option<(Task<UnlockResult>, UnlockKind)>,
    /// PIN-Eingabe im Sperrbildschirm.
    pin: Zeroizing<String>,
    /// Verschlüsselter Tresorschlüssel fürs PIN-Entsperren. Nur im Arbeitsspeicher, daher nach
    /// jedem Start erst nach dem Master-Passwort vorhanden.
    pin_lock: Option<PinLock>,
    /// Baut `pin_lock` im Hintergrund (Argon2), solange der Tresor offen ist.
    pin_wrap: Option<Task<PinLock>>,
    /// Falsche PINs seit dem letzten Entsperren und ihre Wartezeiten.
    pin_guard: PinGuard,
    /// Falsche Master-Passwörter seit dem letzten Entsperren; bleiben über einen Neustart erhalten.
    master_attempts: MasterAttempts,
    /// Letzte Eingabe des Master-Passworts: Danach gilt die PIN nur eine begrenzte Zeit.
    master_entered: Option<MasterEntered>,
    /// Im Sperrbildschirm „PIN vergessen?“ gewählt: Master-Passwort statt PIN.
    use_master: bool,
    /// Das PIN-Feld beim nächsten Zeichnen fokussieren.
    focus_pin: bool,
    // Sitzung
    session: Option<Session>,
    nav: Nav,
    sidebar_open: bool,
    /// Mini-Schild für die Titelleiste, wird beim ersten Frame hochgeladen.
    mark: Option<egui::TextureHandle>,
    /// Großes Schild für den Startbildschirm.
    logo: Option<egui::TextureHandle>,
    /// Startbildschirm mit Update-Prüfung; nur nach dem Öffnen der App, nie nach dem Sperren.
    splash: Option<Splash>,
    search: String,
    focus_search: bool,
    editor: Option<Editor>,
    /// War beim letzten Durchlauf ein Eintrag offen? Nach dem Schließen wird sein Textverlauf gelöscht.
    editor_was_open: bool,
    status: String,
    status_error: bool,
    status_at: Instant,
    last_activity: Instant,
    clipboard: ClipboardGuard<Box<dyn Backend>>,
    // Passwortgenerator
    gen_opts: generator::Options,
    gen_password: Zeroizing<String>,
    // Einstellungen
    settings: Settings,
    /// Dauerhafte Einstellungen (`settings.json`).
    persisted: settings::Persisted,
    /// Ort von `settings.json`; `None`, wenn er nicht bestimmt werden kann.
    settings_path: Option<PathBuf>,
    /// Warnung vor dem Einschalten von „Tresor löschen“ ist offen.
    confirm_delete_vault: bool,
    show_master_form: bool,
    current_master: Zeroizing<String>,
    new_master: Zeroizing<String>,
    new_master_confirm: Zeroizing<String>,
    show_pin_form: bool,
    current_pin: Zeroizing<String>,
    /// Neue PIN: in den Einstellungen und bei der Ersteinrichtung der PIN.
    new_pin: Zeroizing<String>,
    new_pin_confirm: Zeroizing<String>,
    // Updates
    updater: Option<PathBuf>,
    update_poll: Option<UpdatePoll>,
    update_status: Option<UpdateStatus>,
    /// „Später“ gilt nur für diese Sitzung der App.
    update_dismissed: bool,
    /// Fehler der letzten Installation (beim Start einmal aus `update.json` gelesen), bis er geschlossen wird.
    install_failure: Option<String>,
}

impl Default for AegisApp {
    fn default() -> Self {
        // Kein Rückfall auf das aktuelle Verzeichnis: der Tresor soll nie an einem zufälligen Ort landen.
        let path = std::env::var_os("APPDATA")
            .filter(|v| !v.is_empty())
            .map(|base| PathBuf::from(base).join("Aegis").join("vault.aegis"))
            .ok_or_else(|| "APPDATA nicht gesetzt – Speicherort unbekannt".to_string());
        let gen_opts = generator::Options::default();
        let gen_password = Zeroizing::new(generator::generate(&gen_opts).unwrap_or_default());
        Self {
            path,
            kdf: KdfParams::default(),
            password: Zeroizing::default(),
            confirm: Zeroizing::default(),
            pending: None,
            pin: Zeroizing::default(),
            pin_lock: None,
            pin_wrap: None,
            pin_guard: PinGuard::default(),
            master_attempts: MasterAttempts::default(),
            master_entered: None,
            use_master: false,
            focus_pin: false,
            session: None,
            nav: Nav::Entries,
            sidebar_open: false, // Standard: eingeklappt, nur Symbole
            mark: None,
            logo: None,
            splash: None,
            search: String::new(),
            focus_search: false,
            editor: None,
            editor_was_open: false,
            status: String::new(),
            status_error: false,
            status_at: Instant::now(),
            last_activity: Instant::now(),
            clipboard: ClipboardGuard::new(Box::new(SystemClipboard)),
            gen_opts,
            gen_password,
            settings: Settings { auto_lock: true, clear_clipboard: true },
            persisted: settings::Persisted::default(),
            settings_path: None,
            confirm_delete_vault: false,
            show_master_form: false,
            current_master: Zeroizing::default(),
            new_master: Zeroizing::default(),
            new_master_confirm: Zeroizing::default(),
            show_pin_form: false,
            current_pin: Zeroizing::default(),
            new_pin: Zeroizing::default(),
            new_pin_confirm: Zeroizing::default(),
            updater: None,
            update_poll: None,
            update_status: None,
            update_dismissed: false,
            install_failure: None,
        }
    }
}

impl AegisApp {
    /// Startet die App: lädt die Einstellungen und sucht bei Bedarf im Hintergrund nach Updates.
    pub fn new() -> Self {
        let mut app = Self::default();
        app.settings_path = settings::path();
        app.reload_persisted();
        app.load_master_attempts();
        app.updater = updates::updater_path();
        updates::sync_registered_version();
        // Genau einmal und vor der Startprüfung lesen: Diese überschreibt update.json gleich.
        let last = aegis_update::status_path().and_then(|path| aegis_update::read_status(&path));
        app.install_failure = updates::install_failure(last.as_ref(), aegis_update::now());
        // Ein Fehler beim Start der Prüfung ist hier kein Grund zu stören; „Jetzt suchen“ zeigt ihn.
        // Nur wenn die Prüfung wirklich läuft, gibt es den Startbildschirm.
        if app.persisted.check_updates_on_start && app.start_update_check(false).is_ok() {
            app.splash = Some(Splash { shown_at: Instant::now() });
        }
        app
    }

    /// Liest `settings.json` neu, z. B. weil ein zweites Aegis-Fenster etwas geändert hat.
    fn reload_persisted(&mut self) {
        if let Some(path) = &self.settings_path {
            self.persisted = settings::load(path);
        }
    }

    fn load_master_attempts(&mut self) {
        if let Ok(path) = &self.path {
            self.master_attempts = MasterAttempts::load(path, Instant::now(), SystemTime::now());
        }
    }

    /// Schaltet den Startbildschirm weiter, sobald die Prüfung fertig ist (oder zu lange dauert).
    fn advance_splash(&mut self, ctx: &egui::Context, now: Instant) {
        let Some(splash) = &self.splash else { return };
        let elapsed = now.duration_since(splash.shown_at);
        match splash_step(elapsed, self.update_poll.is_some(), self.update_status.as_ref()) {
            SplashStep::Leave => self.splash = None,
            SplashStep::Offer => {}
            SplashStep::Wait => ctx.request_repaint_after(Duration::from_millis(100)),
        }
    }

    /// Startbildschirm (Entwurf 00): Schild, Name, Version und Stand der Update-Prüfung.
    /// Ist ein Update da, wird es hier angeboten; sonst geht es von allein zum Entsperren.
    fn splash_view(&mut self, ui: &mut egui::Ui) -> Option<BannerAction> {
        let logo = self
            .logo
            .get_or_insert_with(|| ui.ctx().load_texture("aegis-logo", splash_logo_image(), egui::TextureOptions::LINEAR))
            .id();
        let offer = match &self.update_status {
            Some(UpdateStatus::Available { version, security, .. }) if self.update_poll.is_none() => {
                Some((version.to_string(), *security))
            }
            _ => None,
        };

        let height = if offer.is_some() { 420.0 } else { 300.0 };
        let column = Rect::from_center_size(ui.max_rect().center(), egui::vec2(320.0, height));
        let mut ui = ui.new_child(UiBuilder::new().max_rect(column).layout(Layout::top_down(Align::Center)));
        ui.spacing_mut().item_spacing.y = 8.0;

        ui.add(egui::Image::new((logo, egui::vec2(96.0, 96.0))));
        ui.add_space(8.0);
        ui.label(theme::heading("Aegis", 34.0));
        ui.label(theme::muted(app_version(), 13.0).monospace());
        ui.add_space(20.0);

        let mut action = None;
        match offer {
            None => {
                ui.horizontal(|ui| {
                    // Spinner und Text zusammen mittig: Breite vorher bekannt machen.
                    let text_width = 140.0;
                    ui.add_space((ui.available_width() - text_width - 22.0) / 2.0);
                    ui.add(egui::Spinner::new().size(14.0).color(theme::MUTED));
                    ui.label(theme::muted("Suche nach Updates…", 13.0));
                });
                ui.add_space(16.0);
                if ui.add(theme::link_button("Überspringen", theme::MUTED, 13.0)).clicked() {
                    action = Some(BannerAction::Continue);
                }
            }
            Some((version, security)) => {
                let (title, color) = if security {
                    (format!("Sicherheitsupdate v{version}"), theme::DANGER)
                } else {
                    (format!("Update auf v{version} verfügbar"), theme::TEXT)
                };
                ui.label(theme::medium(title, 17.0).color(color));
                let text = if security {
                    "Diese Version schließt eine Sicherheitslücke. Bitte jetzt aktualisieren."
                } else {
                    "Aegis wird kurz geschlossen, aktualisiert und danach neu gestartet."
                };
                ui.label(RichText::new(text).size(14.0).color(theme::MUTED));
                ui.add_space(12.0);
                if unlock_button(&mut ui, "Jetzt aktualisieren", false).clicked() {
                    action = Some(BannerAction::Install);
                }
                ui.add_space(6.0);
                if ui.add(theme::link_button("Später", theme::MUTED, 13.0)).clicked() {
                    action = Some(BannerAction::Later);
                }
            }
        }
        action
    }

    /// Startet `--check` und wartet danach auf ein frisches Ergebnis in `update.json`.
    fn start_update_check(&mut self, manual: bool) -> std::io::Result<()> {
        let updater = self
            .updater
            .clone()
            .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "Updater nicht gefunden"))?;
        let started_at = aegis_update::now();
        updates::spawn_check(&updater)?;
        let now = Instant::now();
        self.update_poll = Some(UpdatePoll {
            started_at,
            give_up_at: now + UPDATE_POLL_FOR,
            next_read: now + UPDATE_POLL_EVERY,
            manual,
        });
        Ok(())
    }

    /// Liest alle 2 s die Statusdatei, bis ein Ergebnis dieser Prüfung da ist (höchstens 2 Minuten).
    fn poll_update_status(&mut self, ctx: &egui::Context, now: Instant) {
        let Some(poll) = &mut self.update_poll else { return };
        if now >= poll.next_read {
            poll.next_read = now + UPDATE_POLL_EVERY;
            let fresh = aegis_update::status_path()
                .and_then(|path| aegis_update::read_status(&path))
                .filter(|status| updates::is_fresh(status, poll.started_at));
            if let Some(status) = fresh {
                let manual = poll.manual;
                self.update_poll = None;
                if manual {
                    match updates::check_notice(&status) {
                        Some((text, error)) => self.set_status(text, error),
                        // Ausdrücklich gesucht: ein früheres „Später“ gilt dann nicht mehr.
                        None => self.update_dismissed = false,
                    }
                }
                self.update_status = Some(status);
                return;
            }
        }
        if now >= poll.give_up_at {
            let manual = poll.manual;
            self.update_poll = None;
            if manual {
                self.set_status(updates::CHECK_TIMEOUT_NOTICE, true);
            }
        } else {
            ctx.request_repaint_after(poll.next_read.saturating_duration_since(now));
        }
    }

    /// „Aktualisieren“: sperrt, startet den Updater und schließt die App, damit er sie ersetzen kann.
    fn install_update(&mut self, ctx: &egui::Context) {
        let Some(updater) = self.updater.clone() else {
            self.set_status("Updater konnte nicht gestartet werden: nicht gefunden", true);
            return;
        };
        if self.session.is_some() {
            self.lock(ctx); // leert auch die Zwischenablage, falls so eingestellt
        }
        match updates::spawn_install(&updater) {
            Ok(()) => ctx.send_viewport_cmd(ViewportCommand::Close),
            Err(e) => self.set_status(format!("Updater konnte nicht gestartet werden: {e}"), true),
        }
    }
}

impl eframe::App for AegisApp {
    /// Transparent, damit die runden Fensterecken des Entwurfs sichtbar sind.
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        egui::Rgba::TRANSPARENT.to_array()
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.frame(ctx, Instant::now());
    }

    /// Beim Beenden kein Passwort in der Zwischenablage zurücklassen.
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if self.settings.clear_clipboard {
            self.clipboard.clear_now();
        }
    }
}

impl AegisApp {
    /// Ein Durchlauf der Oberfläche. `now` kommt von außen, damit Tests Zeit vergehen lassen können.
    fn frame(&mut self, ctx: &egui::Context, now: Instant) {
        // Erst messen, dann die neue Eingabe zählen: Nach Minimieren oder Standby kommt der erste
        // Durchlauf oft erst mit einer Eingabe, und die darf eine fällige Sperre nicht aufheben.
        let idle = now.duration_since(self.last_activity);
        if ctx.input(|i| !i.events.is_empty()) {
            self.last_activity = now;
        }

        if self.session.is_some() {
            if self.settings.auto_lock && idle >= AUTO_LOCK_AFTER {
                self.lock(ctx);
                self.set_status("Automatisch gesperrt", false);
            } else {
                ctx.request_repaint_after(Duration::from_secs(10));
            }
        }

        self.expire_pin(ctx, now);

        // Hinweise wie „Gespeichert“ verschwinden nach ein paar Sekunden, Fehler bleiben stehen.
        if !self.status.is_empty() && !self.status_error && self.session.is_some() {
            let shown = now.duration_since(self.status_at);
            if shown >= STATUS_VISIBLE_FOR {
                self.status.clear();
            } else {
                ctx.request_repaint_after(STATUS_VISIBLE_FOR - shown);
            }
        }

        if let Some(next) = self.clipboard.tick(now) {
            ctx.request_repaint_after(next);
        }

        self.poll_update_status(ctx, now);
        self.advance_splash(ctx, now);
        self.poll_unlock_tasks(ctx, now);

        // Ein Fenster ohne Windows-Rahmen: eigener Rand mit Radius 12 und eigene Titelleiste.
        let window = egui::Frame::none()
            .fill(theme::PANEL)
            .stroke(Stroke::new(1.0, theme::BORDER))
            .rounding(Rounding::same(12.0));
        let mark = self
            .mark
            .get_or_insert_with(|| ctx.load_texture("aegis-mark", title_mark_image(), egui::TextureOptions::LINEAR))
            .id();
        egui::CentralPanel::default().frame(window).show(ctx, |ui| {
            let app_rect = ui.max_rect();
            let title_rect = Rect::from_min_size(app_rect.min, egui::vec2(app_rect.width(), TITLE_BAR_HEIGHT));
            let unlocked = self.session.is_some();
            let needs_pin = self.needs_pin();
            // Meldungen des Sperrbildschirms stehen dort beim Formular, nicht in der Titelleiste.
            let status = if unlocked { self.status.as_str() } else { "" };
            // Der Seitenleisten-Knopf erscheint nur dort, wo es eine Seitenleiste gibt.
            let toggle = (unlocked && !needs_pin && self.editor.is_none()).then_some(self.sidebar_open);
            let (toggled, left_end) = title_bar(ui, title_rect, mark, toggle);
            if toggled {
                self.sidebar_open = !self.sidebar_open;
            }

            // Update-Hinweis und Meldungen rechts in der Titelleiste, links neben den Fensterknöpfen.
            // Auf dem Startbildschirm zeigt dieser selbst den Stand der Prüfung.
            let banner = updates::select_banner(self.install_failure.as_deref(), self.update_status.as_ref(), false);
            let badge = if self.splash.is_some() {
                UpdateBadge::None
            } else {
                update_badge(&banner, self.update_poll.is_some(), self.update_status.as_ref(), self.update_dismissed)
            };
            let notices = Rect::from_min_max(
                egui::pos2(left_end + 16.0, title_rect.top()),
                egui::pos2(title_rect.right() - WINDOW_BUTTONS_WIDTH - 10.0, title_rect.bottom()),
            );
            let detail = updates::banner_text(&banner);
            let mut banner_action =
                title_notices(ui, notices, &badge, detail.as_deref(), status, self.status_error);

            let content = Rect::from_min_max(egui::pos2(app_rect.left(), title_rect.bottom()), app_rect.max);
            let mut content_ui = ui.new_child(UiBuilder::new().max_rect(content).layout(Layout::top_down(Align::Min)));
            if self.splash.is_some() && !unlocked {
                banner_action = banner_action.or(self.splash_view(&mut content_ui));
            } else if needs_pin {
                self.pin_setup_view(&mut content_ui);
            } else if unlocked {
                self.main_view(&mut content_ui);
            } else if self.pin_lock.is_some() && !self.use_master {
                self.pin_unlock_view(&mut content_ui, now);
            } else {
                self.unlock_view(&mut content_ui, now);
            }

            match banner_action {
                Some(BannerAction::Install) => self.install_update(ctx),
                Some(BannerAction::Later) => {
                    self.update_dismissed = true;
                    self.splash = None;
                }
                Some(BannerAction::Continue) => self.splash = None,
                Some(BannerAction::DismissInstallFailure) => self.install_failure = None,
                None => {}
            }
        });
        self.protect_copied_text(ctx);

        // Sonst holt Strg+Z im nächsten Eintrag das Passwort des vorigen zurück.
        if self.editor_was_open && self.editor.is_none() {
            forget_all_text_edits(ctx);
        }
        self.editor_was_open = self.editor.is_some();
    }

    /// Offener Tresor ohne brauchbare PIN (neu, aus älterer Version oder inzwischen verboten):
    /// erst eine PIN festlegen.
    fn needs_pin(&self) -> bool {
        self.session.as_ref().is_some_and(|s| s.vault().pin.as_deref().is_none_or(|pin| pin_rules::weakness(pin).is_some()))
    }

    /// Verwirft die PIN-Sperre, wenn das Master-Passwort zu lange nicht eingegeben wurde.
    /// Ein offener Tresor bleibt offen; es zählt erst beim nächsten Entsperren.
    fn expire_pin(&mut self, ctx: &egui::Context, now: Instant) {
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

    fn set_status(&mut self, text: impl Into<String>, error: bool) {
        self.status = text.into();
        self.status_error = error;
        self.status_at = Instant::now();
    }

    fn lock(&mut self, ctx: &egui::Context) {
        if self.settings.clear_clipboard {
            self.clipboard.clear_now();
        }
        self.session = None; // Schlüssel und Einträge werden beim Drop genullt
        self.editor = None;
        self.password.zeroize();
        self.confirm.zeroize();
        self.search.zeroize();
        self.current_master.zeroize();
        self.new_master.zeroize();
        self.new_master_confirm.zeroize();
        self.pin.zeroize();
        self.current_pin.zeroize();
        self.new_pin.zeroize();
        self.new_pin_confirm.zeroize();
        // Der Undo-Verlauf aller Felder enthält Klartext: Master-Passwort, Einträge, Notizen.
        forget_all_text_edits(ctx);
        self.regenerate(); // das zuletzt gezeigte Passwort kann inzwischen in Gebrauch sein
        // Ist die PIN-Sperre noch nicht fertig, gilt diesmal das Master-Passwort. Sonst würde der
        // Bildschirm später mitten in der Eingabe auf PIN umspringen.
        self.pin_wrap = None;
        self.use_master = false;
        self.focus_pin = true;
        self.confirm_delete_vault = false;
        self.show_master_form = false;
        self.show_pin_form = false;
        self.status.clear();
        self.nav = Nav::Entries;
    }

    // ---- Entsperren (Entwurf 01) -------------------------------------------

    fn unlock_view(&mut self, ui: &mut egui::Ui, now: Instant) {
        // Ersteinrichtung genau dann, wenn es noch keine Tresordatei gibt.
        let first_start = self.path.as_ref().is_ok_and(|p| !p.exists());
        let busy = self.pending.is_some();
        let waiting = if busy || first_start { None } else { self.master_attempts.waiting(now) };
        let enabled = !busy && waiting.is_none();
        let texts = unlock_texts(first_start, busy);

        // Spalte 320 px breit, senkrecht und waagerecht mittig.
        let height = if first_start { 410.0 } else { 310.0 } + if self.pin_lock.is_some() { 30.0 } else { 0.0 };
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
        let first = ui.add_enabled(enabled, password_input(&mut self.password, UNLOCK_PASSWORD_ID));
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

        if let Err(problem) = &self.path {
            ui.add_space(4.0);
            ui.label(RichText::new(problem).size(13.0).color(theme::DANGER));
        } else if !self.status.is_empty() {
            ui.add_space(4.0);
            let color = if self.status_error { theme::DANGER } else { theme::MUTED };
            ui.label(RichText::new(&self.status).size(13.0).color(color));
        } else if let Some(text) = self.earlier_failures().filter(|_| !busy && !first_start) {
            ui.add_space(4.0);
            ui.label(RichText::new(text).size(13.0).color(theme::DANGER));
        }
    }

    /// Hinweis nach einem Neustart: Jemand hat es vorher schon mit falschen Master-Passwörtern versucht.
    fn earlier_failures(&self) -> Option<String> {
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
    fn unlock(&mut self, first_start: bool, ctx: egui::Context, now: Instant) {
        if self.pending.is_some() {
            return; // kein zweiter Vorgang, solange einer läuft
        }
        let path = match &self.path {
            Ok(p) => p.clone(),
            Err(problem) => {
                let problem = problem.clone();
                self.set_status(problem, true);
                return;
            }
        };
        let clock = SystemTime::now();
        if !first_start {
            self.master_attempts.refresh(&path, now, clock);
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
            if let Some(dir) = path.parent() {
                if let Err(e) = fs::create_dir_all(dir) {
                    self.set_status(format!("Ordner konnte nicht angelegt werden: {e}"), true);
                    return;
                }
            }
        }

        if !first_start {
            self.master_attempts.begin(&path, now, clock);
        }
        let password = self.password.clone();
        let kdf = self.kdf.clone();
        self.status.clear();
        let task = Task::spawn(
            move || {
                Ok(if first_start {
                    Session::create(&path, password.as_bytes(), &kdf)
                } else {
                    Session::open(&path, password.as_bytes())
                })
            },
            move || ctx.request_repaint(),
        );
        self.pending = Some((task, UnlockKind::Master));
    }

    /// Übernimmt fertige Hintergrund-Jobs: Entsperren und Vorbereiten der PIN-Sperre.
    fn poll_unlock_tasks(&mut self, ctx: &egui::Context, now: Instant) {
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

    /// Startet das PIN-Entsperren im Hintergrund (Argon2 auf die PIN, dann Tresor neu lesen).
    fn unlock_with_pin(&mut self, ctx: egui::Context, now: Instant) {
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
        let task = Task::spawn(move || Ok(lock.unlock(pin.as_bytes())), move || ctx.request_repaint());
        self.pending = Some((task, UnlockKind::Pin));
    }

    fn finish_unlock(
        &mut self,
        ctx: &egui::Context,
        kind: UnlockKind,
        result: Result<UnlockResult, String>,
        now: Instant,
    ) {
        match result {
            Ok(Ok(session)) => {
                // Der gerade gelungene Versuch ist beim Master-Passwort schon mitgezählt.
                let current = u32::from(kind == UnlockKind::Master);
                let wrong_masters = self.master_attempts.count().saturating_sub(current);
                let notice = unlock_notice(self.pin_guard.failures(), wrong_masters);
                self.master_attempts.clear(session.path());
                self.pin_guard.reset();
                self.session = Some(session);
                self.password.zeroize();
                self.confirm.zeroize();
                self.pin.zeroize();
                forget_text_edits(ctx, &[UNLOCK_PASSWORD_ID, UNLOCK_CONFIRM_ID, UNLOCK_PIN_ID]);
                self.nav = Nav::Entries;
                self.last_activity = now;
                self.status.clear();
                if let Some(notice) = notice {
                    self.set_status(notice, true); // rot, damit der Hinweis stehen bleibt
                }
                self.use_master = false;
                // Nach dem PIN-Entsperren passt die vorhandene Sperre weiter (gleicher Schlüssel,
                // gleiche PIN). Nach dem Master-Passwort wird sie neu gebaut.
                if kind == UnlockKind::Master {
                    self.master_entered = Some(MasterEntered::new(now, SystemTime::now()));
                    self.start_pin_wrap(ctx);
                }
            }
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

    /// Entsperren scheiterte, aber nicht am Passwort: zählt nicht als Fehlversuch.
    fn unlock_problem(&mut self, kind: UnlockKind, message: String) {
        if let (UnlockKind::Master, Ok(path)) = (kind, &self.path) {
            self.master_attempts.cancel(path);
        }
        self.set_status(message, true);
    }

    /// Falsches Master-Passwort: Zähler und Wartezeit zeigen oder, falls eingeschaltet, den Tresor löschen.
    fn wrong_master(&mut self, ctx: &egui::Context) {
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
        let Ok(path) = &self.path else { return };
        let result = aegis_core::destroy_vault(path);
        if result.is_ok() {
            self.master_attempts.clear(path);
        }
        self.pin_lock = None;
        match result {
            Ok(()) => self.set_status("Der Tresor wurde nach 5 falschen Master-Passwörtern gelöscht", true),
            Err(e) => self.set_status(format!("Der Tresor konnte nicht vollständig gelöscht werden ({e}). Bitte lösche im Ordner Aegis die Dateien vault.aegis und vault.aegis.bak von Hand"), true),
        }
    }

    /// Verschlüsselt den Tresorschlüssel im Hintergrund mit der PIN aus dem Tresor.
    /// Eine bisherige Sperre wird sofort verworfen, weil PIN oder Schlüssel neu sein können.
    fn start_pin_wrap(&mut self, ctx: &egui::Context) {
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

    // ---- PIN-Sperrbildschirm -----------------------------------------------

    fn pin_unlock_view(&mut self, ui: &mut egui::Ui, now: Instant) {
        let busy = self.pending.is_some();
        let waiting = self.pin_guard.waiting(now);
        let enabled = !busy && waiting.is_none();
        let column = Rect::from_center_size(ui.max_rect().center(), egui::vec2(320.0, 330.0));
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
            });
        }

        if !self.status.is_empty() {
            ui.add_space(4.0);
            let color = if self.status_error { theme::DANGER } else { theme::MUTED };
            ui.label(RichText::new(&self.status).size(13.0).color(color));
        }
    }

    // ---- PIN festlegen (nach dem ersten Entsperren) --------------------------

    fn pin_setup_view(&mut self, ui: &mut egui::Ui) {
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
    fn save_pin(&mut self, ctx: &egui::Context, check_current: bool) {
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
            self.set_status(if check_current { "PIN geändert" } else { "PIN festgelegt" }, false);
        }
    }

    // ---- Hauptansicht ------------------------------------------------------

    fn main_view(&mut self, ui: &mut egui::Ui) {
        let rect = ui.max_rect();
        // Der Eintrag (Entwurf 03) hat keine Seitenleiste, die Übersichten schon.
        let sidebar_width = match (self.editor.is_some(), self.sidebar_open) {
            (true, _) => 0.0,
            (false, true) => SIDEBAR_OPEN_WIDTH,
            (false, false) => SIDEBAR_CLOSED_WIDTH,
        };
        if sidebar_width > 0.0 {
            let side = Rect::from_min_size(rect.min, egui::vec2(sidebar_width, rect.height()));
            let mut side_ui = ui.new_child(UiBuilder::new().max_rect(side).layout(Layout::top_down(Align::Min)));
            self.sidebar(&mut side_ui);
        }

        let main = Rect::from_min_max(egui::pos2(rect.left() + sidebar_width, rect.top()), rect.max);
        let padding = if self.editor.is_none() && self.nav == Nav::Generator {
            egui::vec2(32.0, 22.0)
        } else {
            egui::vec2(32.0, 28.0)
        };
        let mut main_ui = ui.new_child(
            UiBuilder::new().max_rect(main.shrink2(padding)).layout(Layout::top_down(Align::Min)),
        );
        if self.session.is_none() {
            return;
        }
        if self.editor.is_some() {
            self.editor_view(&mut main_ui);
        } else {
            match self.nav {
                Nav::Entries => self.entries_view(&mut main_ui),
                Nav::Generator => self.generator_view(&mut main_ui),
                Nav::Settings => self.settings_view(&mut main_ui),
            }
        }
    }

    /// Seitenleiste (Entwurf 02 aufgeklappt, 02b eingeklappt).
    fn sidebar(&mut self, ui: &mut egui::Ui) {
        let open = self.sidebar_open;
        let outer = ui.max_rect();
        let inner = if open { outer.shrink2(egui::vec2(14.0, 20.0)) } else { outer.shrink2(egui::vec2(10.0, 20.0)) };
        let mut ui = ui.new_child(UiBuilder::new().max_rect(inner).layout(Layout::top_down(Align::Min)));

        // Auf-/Zuklappen sitzt in der Titelleiste; die Navigation beginnt direkt oben.
        ui.spacing_mut().item_spacing.y = if open { 2.0 } else { 10.0 };
        if !open && nav_button(&mut ui, false, Icon::Search, "Suchen", open) {
            self.nav = Nav::Entries;
            self.focus_search = true;
        }
        let items = [
            (Nav::Entries, Icon::List, "Alle Einträge"),
            (Nav::Generator, Icon::Key, "Passwortgenerator"),
            (Nav::Settings, Icon::Gear, "Einstellungen"),
        ];
        for (nav, icon, label) in items {
            if nav_button(&mut ui, self.nav == nav, icon, label, open) {
                self.nav = nav;
            }
        }

        let lock_width = if open { inner.width() } else { 36.0 };
        let lock_rect = Rect::from_min_size(egui::pos2(inner.left(), inner.bottom() - 36.0), egui::vec2(lock_width, 36.0));
        let mut lock_ui = ui.new_child(UiBuilder::new().max_rect(lock_rect));
        if nav_button(&mut lock_ui, false, Icon::Door, "Sperren", open) {
            self.lock(lock_ui.ctx());
        }
    }

    // ---- Einträge (Entwurf 02) ---------------------------------------------

    fn entries_view(&mut self, ui: &mut egui::Ui) {
        let query = self.search.to_lowercase();
        let rows: Vec<(usize, String, String)> = match self.session.as_ref().map(Session::vault) {
            Some(vault) => vault
                .entries
                .iter()
                .enumerate()
                .filter(|(_, e)| {
                    query.is_empty()
                        || e.title.to_lowercase().contains(&query)
                        || e.username.to_lowercase().contains(&query)
                })
                .map(|(i, e)| (i, e.title.clone(), e.username.clone()))
                .collect(),
            None => return,
        };

        let mut open_index = None;
        let mut new_entry = false;
        ui.horizontal(|ui| {
            ui.set_min_height(36.0);
            ui.label(theme::heading("Einträge", 28.0));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add(theme::accent_button("+ Neuer Eintrag")).clicked() {
                    new_entry = true;
                }
                let search = ui.add(
                    egui::TextEdit::singleline(&mut self.search)
                        .hint_text(theme::muted("Suchen", 13.0))
                        .font(FontId::proportional(13.0))
                        .margin(Margin::symmetric(10.0, 9.0))
                        .desired_width(200.0),
                );
                if self.focus_search {
                    search.request_focus();
                    self.focus_search = false;
                }
            });
        });
        ui.add_space(12.0);

        if rows.is_empty() {
            let text = if self.search.is_empty() { "Noch keine Einträge" } else { "Keine Treffer" };
            ui.label(theme::muted(text, 14.0));
        } else {
            theme::scroll_area(ui, |ui| {
                egui::Frame::none()
                    .fill(theme::SURFACE)
                    .stroke(Stroke::new(1.0, theme::BORDER))
                    .rounding(Rounding::same(12.0))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.spacing_mut().item_spacing.y = 0.0;
                        let last = rows.len() - 1;
                        for (n, (index, title, username)) in rows.iter().enumerate() {
                            // Platzhalter für den Hover-Hintergrund, damit er hinter dem Inhalt liegt.
                            let background = ui.painter().add(egui::Shape::Noop);
                            let row = egui::Frame::none()
                                .inner_margin(Margin::symmetric(16.0, 14.0))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 14.0;
                                        avatar(ui, title);
                                        ui.vertical(|ui| {
                                            ui.spacing_mut().item_spacing.y = 2.0;
                                            ui.label(theme::medium(title.as_str(), 15.0));
                                            ui.label(theme::muted(username.as_str(), 13.0));
                                        });
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            let details = egui::Button::new(RichText::new("Details").size(13.0))
                                                .fill(egui::Color32::TRANSPARENT)
                                                .stroke(Stroke::new(1.0, theme::BORDER))
                                                .min_size(egui::vec2(0.0, 30.0));
                                            if ui.add(details).clicked() {
                                                open_index = Some(*index);
                                            }
                                        });
                                    });
                                })
                                .response;

                            let rect = row.rect;
                            if ui.rect_contains_pointer(rect) {
                                let top = if n == 0 { 11.0 } else { 0.0 };
                                let bottom = if n == last { 11.0 } else { 0.0 };
                                let rounding = Rounding { nw: top, ne: top, sw: bottom, se: bottom };
                                ui.painter().set(
                                    background,
                                    egui::epaint::RectShape::filled(rect, rounding, theme::SURFACE_HI),
                                );
                            }
                            if n < last {
                                ui.painter().hline(rect.x_range(), rect.bottom(), Stroke::new(1.0, theme::BORDER));
                            }
                        }
                    });
            });
        }

        if let Some(index) = open_index {
            self.open_editor(Some(index));
        }
        if new_entry {
            self.open_editor(None);
        }
    }

    fn open_editor(&mut self, index: Option<usize>) {
        let entry = match (index, &self.session) {
            (Some(i), Some(session)) => session.vault().entries[i].clone(),
            _ => Entry::default(),
        };
        self.editor = Some(Editor {
            index,
            original: entry.clone(),
            entry,
            reveal: false,
            confirm_delete: false,
            confirm_cancel: false,
        });
    }

    // ---- Eintrag (Entwurf 03) ----------------------------------------------

    fn editor_view(&mut self, ui: &mut egui::Ui) {
        let is_new = self.editor.as_ref().is_none_or(|e| e.index.is_none());
        // Überschrift ist der Eintragstitel, wie im Entwurf.
        let heading = match self.editor.as_ref() {
            Some(e) if !e.entry.title.trim().is_empty() => e.entry.title.clone(),
            _ => "Neuer Eintrag".to_string(),
        };
        let confirm_cancel = self.editor.as_ref().is_some_and(|e| e.confirm_cancel);
        let mut save = false;
        let mut cancel = false;
        let mut delete = false;
        let mut copy = false;

        ui.horizontal(|ui| {
            ui.set_min_height(36.0);
            ui.label(theme::heading(heading, 28.0));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if ui.add(theme::accent_button("Speichern")).clicked() {
                    save = true;
                }
                let label = if confirm_cancel { "Änderungen verwerfen?" } else { "Abbrechen" };
                if ui.add(theme::secondary_button(label)).clicked() {
                    cancel = true;
                }
            });
        });
        ui.add_space(14.0);

        let Some(editor) = self.editor.as_mut() else { return };

        // Titel und Benutzername nebeneinander, 20 px Abstand.
        let gap = 20.0;
        let column = (ui.available_width() - gap) / 2.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            ui.vertical(|ui| {
                ui.set_width(column);
                ui.label(theme::muted("Titel", 13.0));
                ui.add(theme::input(&mut editor.entry.title));
            });
            ui.vertical(|ui| {
                ui.set_width(column);
                ui.label(theme::muted("Benutzername", 13.0));
                ui.add(theme::input(&mut editor.entry.username));
            });
        });
        ui.add_space(14.0);

        // Passwort: „Kopieren“ rechts über dem Feld, „Anzeigen“ im Feld.
        ui.horizontal(|ui| {
            ui.label(theme::muted("Passwort", 13.0));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(14.0);
                if ui.add(theme::link_button("Kopieren", theme::ACCENT, 13.0)).clicked() {
                    copy = true;
                }
            });
        });
        let password_id = egui::Id::new("entry_password");
        let focused = ui.memory(|m| m.has_focus(password_id));
        egui::Frame::none()
            .fill(theme::SURFACE)
            .stroke(Stroke::new(1.0, if focused { theme::ACCENT } else { theme::BORDER }))
            .rounding(Rounding::same(8.0))
            .inner_margin(Margin::symmetric(14.0, 12.0))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let width = ui.available_width() - 70.0;
                    ui.add(
                        egui::TextEdit::singleline(&mut editor.entry.password)
                            .id(password_id)
                            .frame(false)
                            .margin(Margin::ZERO)
                            .password(!editor.reveal)
                            .font(FontId::monospace(15.0))
                            .desired_width(width),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let label = if editor.reveal { "Verbergen" } else { "Anzeigen" };
                        if ui.add(theme::link_button(label, theme::TEXT, 13.0)).clicked() {
                            editor.reveal = !editor.reveal;
                        }
                    });
                });
            });
        ui.add_space(4.0);
        strength_bars(ui, &editor.entry.password, 44.0);
        ui.add_space(14.0);

        ui.label(theme::muted("Notizen", 13.0));
        let notes_height = (ui.available_height() - if is_new { 8.0 } else { 40.0 }).max(80.0);
        ui.add(
            egui::TextEdit::multiline(&mut editor.entry.notes)
                .font(FontId::proportional(14.0))
                .margin(Margin::symmetric(14.0, 12.0))
                .desired_width(f32::INFINITY)
                .min_size(egui::vec2(0.0, notes_height)),
        );

        if !is_new {
            ui.add_space(12.0);
            let label = if editor.confirm_delete { "Wirklich löschen?" } else { "Löschen" };
            if ui.add(theme::link_button(label, theme::DANGER, 14.0)).clicked() {
                if editor.confirm_delete {
                    delete = true;
                } else {
                    editor.confirm_delete = true;
                }
            }
        }

        // Abbrechen mit ungespeicherten Änderungen braucht einen zweiten Klick.
        if cancel {
            if editor.entry != editor.original && !editor.confirm_cancel {
                editor.confirm_cancel = true;
            } else {
                self.editor = None;
                self.status.clear();
            }
        }
        if copy {
            if let Some(editor) = self.editor.as_ref() {
                let secret = Zeroizing::new(editor.entry.password.clone());
                self.copy_secret(ui.ctx(), &secret);
            }
        }
        if save {
            self.save_editor();
        }
        if delete {
            self.delete_editor_entry();
        }
    }

    /// Schreibt den Eintrag auf einer Kopie des Vaults und übernimmt ihn erst nach erfolgreichem Speichern.
    fn save_editor(&mut self) {
        let Some(editor) = self.editor.as_ref() else { return };
        if editor.entry.title.trim().is_empty() {
            self.set_status("Bitte einen Titel eingeben", true);
            return;
        }
        let Some(session) = self.session.as_ref() else { return };
        let mut candidate = session.vault().clone();
        let entry = editor.entry.clone();
        match editor.index {
            Some(i) => candidate.entries[i] = entry,
            None => candidate.entries.push(entry),
        }
        if self.commit(candidate) {
            self.editor = None;
            self.set_status("Gespeichert", false);
        }
    }

    fn delete_editor_entry(&mut self) {
        let Some(index) = self.editor.as_ref().and_then(|e| e.index) else { return };
        let Some(session) = self.session.as_ref() else { return };
        let mut candidate = session.vault().clone();
        candidate.entries.remove(index);
        if self.commit(candidate) {
            self.editor = None;
            self.set_status("Eintrag gelöscht", false);
        }
    }

    /// Speichert `candidate` auf die Platte und macht es nur bei Erfolg zum aktuellen Vault.
    fn commit(&mut self, candidate: Vault) -> bool {
        let Some(session) = self.session.as_mut() else { return false };
        match session.commit(candidate) {
            Ok(()) => true,
            Err(e) => {
                self.set_status(format!("Speichern fehlgeschlagen: {e}"), true);
                false
            }
        }
    }

    // ---- Passwortgenerator (Entwurf 04) ------------------------------------

    /// Kopiert ein Geheimnis geschützt. Klappt das nicht, normal kopieren und darauf hinweisen.
    fn copy_secret(&mut self, ctx: &egui::Context, secret: &str) {
        if secret.is_empty() {
            return;
        }
        let clear_after = self.settings.clear_clipboard.then_some(CLIPBOARD_CLEAR_AFTER);
        if self.clipboard.copy(secret, clear_after, Instant::now()).is_err() {
            ctx.copy_text(secret.to_string());
            self.set_status("Kopiert – Verlauf konnte nicht ausgeschlossen werden", false);
        }
        ctx.request_repaint();
    }

    /// Strg+C und Strg+X in Textfeldern: egui würde den Text ungeschützt kopieren (Win+V-Verlauf,
    /// kein Leeren). Hier abfangen und wie beim Knopf „Kopieren“ behandeln. Gilt für alle Felder,
    /// denn auch Notizen enthalten Geheimnisse.
    /// Markierte Labels kopiert egui erst nach diesem Durchlauf, also an dieser Stelle vorbei:
    /// Labels mit Geheimnissen brauchen deshalb `selectable(false)`.
    fn protect_copied_text(&mut self, ctx: &egui::Context) {
        let copied = Zeroizing::new(ctx.output_mut(|o| std::mem::take(&mut o.copied_text)));
        self.copy_secret(ctx, &copied);
    }

    fn regenerate(&mut self) {
        self.gen_password = Zeroizing::new(generator::generate(&self.gen_opts).unwrap_or_default());
    }

    fn generator_view(&mut self, ui: &mut egui::Ui) {
        let mut regenerate = false;
        let mut copy = false;
        ui.label(theme::heading("Passwortgenerator", 28.0));
        ui.add_space(4.0);

        theme::plain_card(theme::SURFACE_HI, Margin::same(18.0)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 14.0;
            let shown = if self.gen_password.is_empty() {
                "Mindestens eine Zeichengruppe wählen".to_string()
            } else {
                self.gen_password.to_string()
            };
            // Nicht markierbar, sonst kopiert Strg+C an der geschützten Zwischenablage vorbei.
            let text = RichText::new(shown).size(22.0).family(theme::mono_medium());
            ui.add(egui::Label::new(text).selectable(false));
            ui.horizontal(|ui| {
                // Balken auf Höhe der 36 px hohen Buttons.
                ui.vertical(|ui| {
                    ui.add_space(16.0);
                    strength_bars(ui, &self.gen_password, 40.0);
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if ui.add(theme::accent_button("Kopieren")).clicked() {
                        copy = true;
                    }
                    if ui.add(theme::secondary_button("Neu erzeugen")).clicked() {
                        regenerate = true;
                    }
                });
            });
        });
        ui.add_space(4.0);

        ui.spacing_mut().item_spacing.y = 0.0;
        regenerate |= length_slider(ui, &mut self.gen_opts.length, 12, 32);
        regenerate |= toggle_row(ui, "Großbuchstaben", None, &mut self.gen_opts.upper, 40.0);
        regenerate |= toggle_row(ui, "Kleinbuchstaben", None, &mut self.gen_opts.lower, 40.0);
        regenerate |= toggle_row(ui, "Zahlen", None, &mut self.gen_opts.digits, 40.0);
        regenerate |= toggle_row(ui, "Symbole", None, &mut self.gen_opts.symbols, 40.0);
        regenerate |= toggle_row(
            ui,
            "Mehrdeutige Zeichen ausschließen",
            None,
            &mut self.gen_opts.exclude_ambiguous,
            40.0,
        );

        if copy {
            let secret = self.gen_password.clone();
            self.copy_secret(ui.ctx(), &secret);
        }
        if regenerate {
            self.regenerate();
        }
    }

    // ---- Einstellungen (Entwurf 05) ----------------------------------------

    fn settings_view(&mut self, ui: &mut egui::Ui) {
        let mut change_master = false;
        let mut change_pin = false;
        ui.label(theme::heading("Einstellungen", 28.0));
        ui.add_space(6.0);

        theme::scroll_area(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            toggle_row(
                ui,
                "Automatisch sperren",
                Some("Nach 5 Minuten Inaktivität"),
                &mut self.settings.auto_lock,
                72.0,
            );
            toggle_row(
                ui,
                "Zwischenablage nach 30 Sekunden leeren",
                None,
                &mut self.settings.clear_clipboard,
                52.0,
            );
            if toggle_row(
                ui,
                "Beim Start nach Updates suchen",
                None,
                &mut self.persisted.check_updates_on_start,
                52.0,
            ) {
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
            if self.confirm_delete_vault {
                self.delete_vault_warning(ui);
                ui.add_space(8.0);
            }

            let has_updater = self.updater.is_some();
            let update_height = if has_updater { BUTTON_ROW_HEIGHT } else { 0.0 };
            setting_row(ui, "Updates", None, update_height, |ui| {
                if has_updater {
                    let busy = self.update_poll.is_some();
                    if ui.add_enabled(!busy, row_button("Jetzt nach Updates suchen")).clicked() {
                        match self.start_update_check(true) {
                            Ok(()) => self.set_status("Suche nach Updates…", false),
                            Err(e) => self.set_status(format!("Updater konnte nicht gestartet werden: {e}"), true),
                        }
                    }
                } else {
                    ui.label(theme::muted("Updater nicht gefunden", 13.0));
                }
            });

            // Offenes Formular: der Button schließt es wieder.
            let label = if self.show_master_form { "Abbrechen" } else { "Master-Passwort ändern" };
            if setting_row(ui, "Master-Passwort ändern", None, BUTTON_ROW_HEIGHT, |ui| ui.add(row_button(label)).clicked()) {
                self.show_master_form = !self.show_master_form;
                self.current_master.zeroize();
                self.new_master.zeroize();
                self.new_master_confirm.zeroize();
                forget_text_edits(ui.ctx(), &[CURRENT_MASTER_ID, NEW_MASTER_ID, NEW_MASTER_CONFIRM_ID]);
            }
            if self.show_master_form {
                theme::card().show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 8.0;
                    ui.add(
                        password_input(&mut self.current_master, CURRENT_MASTER_ID)
                            .hint_text(theme::muted("Aktuelles Master-Passwort", 15.0)),
                    );
                    ui.add(
                        password_input(&mut self.new_master, NEW_MASTER_ID)
                            .hint_text(theme::muted("Neues Master-Passwort (mind. 12 Zeichen)", 15.0)),
                    );
                    ui.add(
                        password_input(&mut self.new_master_confirm, NEW_MASTER_CONFIRM_ID)
                            .hint_text(theme::muted("Wiederholen", 15.0)),
                    );
                    if ui.add(theme::accent_button("Speichern")).clicked() {
                        change_master = true;
                    }
                });
                ui.add_space(8.0);
            }

            let label = if self.show_pin_form { "Abbrechen" } else { "PIN ändern" };
            let hint = Some("Entsperrt Aegis nach dem Sperren");
            if setting_row(ui, "PIN ändern", hint, BUTTON_ROW_HEIGHT, |ui| ui.add(row_button(label)).clicked()) {
                self.show_pin_form = !self.show_pin_form;
                self.current_pin.zeroize();
                self.new_pin.zeroize();
                self.new_pin_confirm.zeroize();
                forget_text_edits(ui.ctx(), &[CURRENT_PIN_ID, NEW_PIN_ID, NEW_PIN_CONFIRM_ID]);
            }
            if self.show_pin_form {
                theme::card().show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 8.0;
                    let fields = [
                        (&mut self.current_pin, CURRENT_PIN_ID, "Aktuelle PIN"),
                        (&mut self.new_pin, NEW_PIN_ID, "Neue PIN (6 Ziffern)"),
                        (&mut self.new_pin_confirm, NEW_PIN_CONFIRM_ID, "Wiederholen"),
                    ];
                    for (text, id, hint) in fields {
                        let field = ui.add(pin_input(text, id).hint_text(theme::muted(hint, 15.0)));
                        if field.changed() {
                            keep_digits(text);
                        }
                    }
                    if ui.add(theme::accent_button("Speichern")).clicked() {
                        change_pin = true;
                    }
                });
                ui.add_space(8.0);
            }

            let shown = match &self.path {
                Ok(p) => p.display().to_string(),
                Err(problem) => problem.clone(),
            };
            setting_row(ui, "Speicherort", None, 0.0, |ui| {
                ui.add(egui::Label::new(theme::muted(shown.clone(), 13.0).monospace()).truncate())
                    .on_hover_text(shown);
            });
            ui.add_space(16.0);

            theme::plain_card(theme::SURFACE, Margin::symmetric(20.0, 18.0)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 10.0;
                ui.label(theme::muted("Verschlüsselung", 13.0));
                ui.label(RichText::new("Argon2id zur Schlüsselableitung, XChaCha20-Poly1305 zur Verschlüsselung").size(14.0));
                ui.label(theme::muted("vault.aegis · AEGS · v1", 13.0).monospace());
            });
        });

        if change_master {
            self.change_master(ui.ctx());
        }
        if change_pin {
            let ctx = ui.ctx().clone();
            self.save_pin(&ctx, true);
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
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if ui.add(theme::secondary_button("Abbrechen")).clicked() {
                    self.confirm_delete_vault = false;
                }
                if ui.add(theme::link_button("Löschen einschalten", theme::DANGER, 14.0)).clicked() {
                    self.confirm_delete_vault = false;
                    self.persisted.delete_vault_after_failures = true;
                    self.save_persisted();
                }
            });
        });
    }

    /// Speichert die dauerhaften Einstellungen sofort; Fehler erscheinen rot in der Statusleiste.
    fn save_persisted(&mut self) {
        let result = match &self.settings_path {
            Some(path) => settings::save(path, &self.persisted).map_err(|e| e.to_string()),
            None => Err("APPDATA nicht gesetzt".to_string()),
        };
        if let Err(e) = result {
            self.set_status(format!("Einstellung konnte nicht gespeichert werden: {e}"), true);
        }
    }

    fn change_master(&mut self, ctx: &egui::Context) {
        if self.current_master.is_empty() {
            self.set_status("Bitte das aktuelle Passwort eingeben", true);
            return;
        }
        if let Err(msg) = validate_new_master(&self.new_master, &self.new_master_confirm) {
            self.set_status(msg, true);
            return;
        }
        let Some(session) = self.session.as_mut() else { return };
        let result = session.change_master(
            self.current_master.as_bytes(),
            self.new_master.as_bytes(),
            &self.kdf,
        );
        self.current_master.zeroize();
        forget_text_edits(ctx, &[CURRENT_MASTER_ID]);
        match result {
            Ok(outcome) => {
                self.new_master.zeroize();
                self.new_master_confirm.zeroize();
                forget_text_edits(ctx, &[NEW_MASTER_ID, NEW_MASTER_CONFIRM_ID]);
                self.show_master_form = false;
                // Neuer Schlüssel: die PIN-Sperre enthielte sonst noch den alten.
                self.start_pin_wrap(ctx);
                match outcome {
                    MasterChange::Complete => self.set_status("Master-Passwort geändert", false),
                    // Rot, damit der Hinweis stehen bleibt: das neue Passwort gilt trotzdem.
                    MasterChange::BackupNotRemoved(path) => self.set_status(
                        format!(
                            "Master-Passwort geändert, aber altes Backup {} konnte nicht entfernt werden – bitte manuell löschen",
                            path.display()
                        ),
                        true,
                    ),
                }
            }
            Err(AegisError::WrongPassword) => self.set_status(AegisError::WrongPassword.to_string(), true),
            Err(e) => self.set_status(format!("Speichern fehlgeschlagen: {e}"), true),
        }
    }
}

struct UnlockTexts {
    title: &'static str,
    button: &'static str,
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
fn validate_new_master(new: &str, confirm: &str) -> Result<(), &'static str> {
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

/// „Falsche PIN – noch 4 Versuche, dann 60 Sekunden Wartezeit“; ohne weitere Wartezeit `last`.
fn retry_text(what: &str, left: u32, then: Option<Duration>, last: &str) -> String {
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
fn wait_notice(ui: &mut egui::Ui, left: Duration) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(320.0, 44.0), Sense::hover());
    ui.painter().rect(rect, Rounding::same(8.0), theme::SURFACE, Stroke::new(1.0, theme::BORDER));
    let text = format!("Nächster Versuch in {}", countdown(left));
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, FontId::proportional(15.0), theme::MUTED);
    ui.ctx().request_repaint_after(left.min(Duration::from_millis(250)));
}

/// Entfernt alles außer Ziffern (z. B. eingefügter Text mit Leerzeichen).
fn keep_digits(text: &mut String) {
    text.retain(|c| c.is_ascii_digit());
}

/// Großer Akzent-Button der Sperrbildschirme, 320 × 44; dreht beim Rechnen einen Kreis.
fn unlock_button(ui: &mut egui::Ui, label: &str, busy: bool) -> egui::Response {
    let button = egui::Button::new(theme::medium(label, 15.0).color(theme::ACCENT_TEXT))
        .fill(theme::ACCENT)
        .stroke(Stroke::NONE)
        .min_size(egui::vec2(320.0, 44.0));
    // Text mittig: egui richtet Button-Text nach dem Layout aus.
    let response = ui.vertical_centered_justified(|ui| ui.add_enabled(!busy, button)).inner;
    if busy {
        // Drehender Kreis links im Button, solange Argon2 im Hintergrund rechnet.
        let spot = Rect::from_center_size(
            egui::pos2(response.rect.left() + 26.0, response.rect.center().y),
            egui::vec2(18.0, 18.0),
        );
        egui::Spinner::new().size(18.0).color(theme::ACCENT_TEXT).paint_at(ui, spot);
    }
    response
}

// ---- Fenster-Titelleiste ---------------------------------------------------

/// Breite der beiden Fensterknöpfe (Minimieren, Schließen) rechts in der Titelleiste.
const WINDOW_BUTTONS_WIDTH: f32 = 2.0 * 46.0;

/// Titelleiste wie im Entwurf: Logo, „Aegis“ und Version links, Minimieren und Schließen rechts.
/// `sidebar_toggle: Some(offen)` zeigt rechts neben der Version den Seitenleisten-Knopf.
/// Gibt zurück, ob er geklickt wurde, und wo links der freie Bereich beginnt.
fn title_bar(ui: &mut egui::Ui, rect: Rect, mark: egui::TextureId, sidebar_toggle: Option<bool>) -> (bool, f32) {
    let drag = ui.interact(rect, egui::Id::new("title_bar"), Sense::click_and_drag());
    if drag.drag_started_by(egui::PointerButton::Primary) {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    }

    let close_rect = Rect::from_min_size(egui::pos2(rect.right() - 46.0, rect.top()), egui::vec2(46.0, rect.height()));
    let min_rect = close_rect.translate(egui::vec2(-46.0, 0.0));
    let close = ui.interact(close_rect, egui::Id::new("title_close"), Sense::click());
    let minimize = ui.interact(min_rect, egui::Id::new("title_minimize"), Sense::click());

    let painter = ui.painter();
    // Mini-Schild (32 px Bild, auf 16 px gezeichnet, damit es auch bei hoher Auflösung scharf bleibt).
    let logo = Rect::from_min_size(egui::pos2(rect.left() + 13.0, rect.center().y - 8.0), egui::vec2(16.0, 16.0));
    let full = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
    painter.image(mark, logo, full, egui::Color32::WHITE);
    let name = painter.text(
        egui::pos2(logo.right() + 8.0, rect.center().y),
        Align2::LEFT_CENTER,
        "Aegis",
        FontId::proportional(12.0),
        theme::MUTED,
    );
    // Version gedämpft in Monospace, damit sie sich vom Namen absetzt.
    let version = painter.text(
        egui::pos2(name.right() + 6.0, rect.center().y + 0.5),
        Align2::LEFT_CENTER,
        app_version(),
        FontId::monospace(11.0),
        theme::MUTED.gamma_multiply(0.6),
    );
    let mut left_end = version.right();

    let mut toggled = false;
    if let Some(open) = sidebar_toggle {
        // 28 × 28, rahmenlos wie die Navigation; Hover-Fläche wie bei Minimieren.
        let spot = Rect::from_center_size(egui::pos2(version.right() + 12.0 + 14.0, rect.center().y), egui::vec2(28.0, 28.0));
        left_end = spot.right();
        let label = if open { "Seitenleiste einklappen" } else { "Seitenleiste ausklappen" };
        let response = ui.interact(spot, egui::Id::new("sidebar_toggle"), Sense::click()).on_hover_text(label);
        let painter = ui.painter();
        if response.hovered() {
            painter.rect_filled(spot, 6.0, theme::SURFACE_HI);
        }
        let color = if response.hovered() { theme::TEXT } else { theme::MUTED };
        draw_sidebar_icon(painter, spot.center(), open, color);
        toggled = response.clicked();
    }

    let painter = ui.painter();
    if minimize.hovered() {
        painter.rect_filled(min_rect, 0.0, theme::SURFACE_HI);
    }
    if close.hovered() {
        let rounding = Rounding { ne: 12.0, ..Rounding::ZERO };
        painter.rect_filled(close_rect, rounding, theme::DANGER.gamma_multiply(0.35));
    }
    let line = Stroke::new(1.0, theme::TEXT);
    let c = min_rect.center();
    painter.line_segment([c - egui::vec2(5.0, 0.0), c + egui::vec2(5.0, 0.0)], line);
    let c = close_rect.center();
    painter.line_segment([c + egui::vec2(-6.0, -6.0), c + egui::vec2(6.0, 6.0)], line);
    painter.line_segment([c + egui::vec2(-6.0, 6.0), c + egui::vec2(6.0, -6.0)], line);

    if minimize.clicked() {
        ui.ctx().send_viewport_cmd(ViewportCommand::Minimized(true));
    }
    if close.clicked() {
        ui.ctx().send_viewport_cmd(ViewportCommand::Close);
    }
    (toggled, left_end)
}

/// Version dieses Builds, z. B. „v0.3.2“.
fn app_version() -> String {
    format!("v{}", env!("CARGO_PKG_VERSION"))
}

/// Was rechts in der Titelleiste über Updates steht.
#[derive(Debug, PartialEq)]
enum UpdateBadge {
    None,
    Checking,
    UpToDate,
    Update { version: String, dismissed: bool },
    Security { version: String },
    Stale,
    Rejected,
    InstallFailed,
}

/// Leitet den Hinweis aus Hinweisleisten-Zustand, laufender Prüfung und letztem Ergebnis ab.
/// Eine laufende Prüfung verdeckt nur „Aktuell“ und „nichts“, nie ein gefundenes Update.
fn update_badge(banner: &Banner, checking: bool, status: Option<&UpdateStatus>, dismissed: bool) -> UpdateBadge {
    match banner {
        Banner::InstallFailed { .. } => UpdateBadge::InstallFailed,
        Banner::Security { version } => UpdateBadge::Security { version: version.clone() },
        Banner::Update { version } => UpdateBadge::Update { version: version.clone(), dismissed },
        Banner::Rejected { .. } => UpdateBadge::Rejected,
        Banner::Stale { .. } | Banner::Unconfirmed => UpdateBadge::Stale,
        Banner::Hidden if checking => UpdateBadge::Checking,
        Banner::Hidden => match status {
            Some(UpdateStatus::None { .. }) => UpdateBadge::UpToDate,
            _ => UpdateBadge::None,
        },
    }
}

/// Rechter Teil der Titelleiste (zwischen Logo/Version und den Fensterknöpfen): ganz rechts der
/// Update-Hinweis, links daneben die aktuelle Meldung (z. B. „Gespeichert“).
/// `detail` ist der ausführliche Text für den Tooltip.
fn title_notices(
    ui: &mut egui::Ui,
    area: Rect,
    badge: &UpdateBadge,
    detail: Option<&str>,
    status: &str,
    status_error: bool,
) -> Option<BannerAction> {
    let mut action = None;
    let mut ui = ui.new_child(UiBuilder::new().max_rect(area).layout(Layout::right_to_left(Align::Center)));
    ui.spacing_mut().item_spacing.x = 8.0;
    let small = |text: &str, color| RichText::new(text).size(12.0).color(color);
    let with_detail = |r: egui::Response| match detail {
        Some(d) => r.on_hover_text(d),
        None => r,
    };
    // Kleine Pille in der Titelleiste, 24 px hoch.
    let pill = |text: &str, fill, color| {
        egui::Button::new(theme::medium(text, 12.0).color(color))
            .fill(fill)
            .stroke(Stroke::NONE)
            .rounding(Rounding::same(12.0))
            .min_size(egui::vec2(0.0, 24.0))
    };

    match badge {
        UpdateBadge::None => {}
        UpdateBadge::Checking => {
            ui.label(small("Suche nach Updates…", theme::MUTED));
            ui.add(egui::Spinner::new().size(12.0).color(theme::MUTED));
        }
        UpdateBadge::UpToDate => {
            ui.label(small("Aktuell", theme::MUTED)).on_hover_text("Keine neuere Version verfügbar");
            let (dot, _) = ui.allocate_exact_size(egui::vec2(6.0, 6.0), Sense::hover());
            ui.painter().circle_filled(dot.center(), 3.0, theme::ACCENT);
        }
        UpdateBadge::Update { version, dismissed: false } => {
            let clicked = with_detail(ui.add(pill(&format!("Update auf v{version}"), theme::ACCENT, theme::ACCENT_TEXT)))
                .clicked();
            if clicked {
                action = Some(BannerAction::Install);
            }
            if ui.add(theme::link_button("Später", theme::MUTED, 12.0)).clicked() {
                action = Some(BannerAction::Later);
            }
        }
        UpdateBadge::Update { version, dismissed: true } => {
            let link = theme::link_button(format!("v{version} verfügbar"), theme::ACCENT, 12.0);
            if with_detail(ui.add(link)).on_hover_text("Klicken zum Aktualisieren").clicked() {
                action = Some(BannerAction::Install);
            }
        }
        UpdateBadge::Security { version } => {
            let button = pill(&format!("Sicherheitsupdate v{version}"), theme::DANGER, theme::ACCENT_TEXT);
            if with_detail(ui.add(button)).clicked() {
                action = Some(BannerAction::Install);
            }
        }
        UpdateBadge::Stale => {
            with_detail(ui.label(small("Update-Status nicht bestätigt", theme::MUTED)));
        }
        UpdateBadge::Rejected => {
            with_detail(ui.label(small("Update nicht verifiziert", theme::DANGER)));
        }
        UpdateBadge::InstallFailed => {
            if ui.add(theme::link_button("×", theme::MUTED, 14.0)).on_hover_text("Schließen").clicked() {
                action = Some(BannerAction::DismissInstallFailure);
            }
            with_detail(ui.label(small("Update fehlgeschlagen", theme::DANGER)));
        }
    }

    if !status.is_empty() {
        if *badge != UpdateBadge::None {
            ui.label(small("·", theme::BORDER));
        }
        let color = if status_error { theme::DANGER } else { theme::MUTED };
        ui.add(egui::Label::new(small(status, color)).truncate());
    }
    action
}

/// Großes Schild für den Startbildschirm, aus `assets/icon/aegis-256.png`.
fn splash_logo_image() -> egui::ColorImage {
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon/aegis-256.png"))
        .expect("eingebettetes App-Icon ist ein gültiges PNG");
    egui::ColorImage::from_rgba_unmultiplied([icon.width as usize, icon.height as usize], &icon.rgba)
}

/// Mini-Schild aus `assets/icon/aegis-mark-32.png` (erzeugt aus `aegis-mark.svg`).
fn title_mark_image() -> egui::ColorImage {
    // Fest eingebettet: Ein Dekodierfehler wäre ein kaputter Build, kein Laufzeitfall.
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon/aegis-mark-32.png"))
        .expect("eingebettetes Mini-Schild ist ein gültiges PNG");
    egui::ColorImage::from_rgba_unmultiplied([icon.width as usize, icon.height as usize], &icon.rgba)
}

/// Seitenleisten-Symbol: Fensterrahmen mit linker Spalte, die gefüllt ist, wenn die Leiste offen ist.
fn draw_sidebar_icon(painter: &egui::Painter, c: Pos2, open: bool, color: egui::Color32) {
    let frame = Rect::from_center_size(c, egui::vec2(14.0, 11.0));
    let divider = frame.left() + 4.5;
    if open {
        let column = Rect::from_min_max(frame.left_top(), egui::pos2(divider, frame.bottom()));
        painter.rect_filled(column, Rounding { nw: 2.5, sw: 2.5, ..Rounding::ZERO }, color.gamma_multiply(0.6));
    }
    let stroke = Stroke::new(ICON_STROKE, color);
    painter.rect_stroke(frame, 2.5, stroke);
    painter.line_segment([egui::pos2(divider, frame.top()), egui::pos2(divider, frame.bottom())], stroke);
}

// ---- Kleine Bausteine ------------------------------------------------------

#[derive(Clone, Copy)]
enum Icon {
    Search,
    List,
    Key,
    Gear,
    Door,
}

/// Eintrag der Seitenleiste: 36 px hoch, Symbol links, Text 14 px. Eingeklappt nur das Symbol.
fn nav_button(ui: &mut egui::Ui, selected: bool, icon: Icon, label: &str, open: bool) -> bool {
    let width = if open { ui.available_width() } else { 36.0 };
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 36.0), Sense::click());
    // Sperren ist im Entwurf rot markiert.
    let color = match icon {
        Icon::Door => theme::DANGER,
        _ if selected => theme::TEXT,
        _ => theme::MUTED,
    };
    let painter = ui.painter();
    if selected {
        painter.rect_filled(rect, 8.0, theme::SURFACE_HI);
    } else if response.hovered() {
        painter.rect_filled(rect, 8.0, theme::SURFACE);
    }

    let center = if open { egui::pos2(rect.left() + 18.0, rect.center().y) } else { rect.center() };
    draw_icon(painter, icon, center, color);
    if open {
        painter.text(
            egui::pos2(rect.left() + 36.0, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(14.0),
            color,
        );
    }
    response.on_hover_text(label).clicked()
}

/// Stärke der Linien in allen gezeichneten Symbolen.
const ICON_STROKE: f32 = 1.25;

/// Navigationssymbole als feine Linienzeichnungen, ca. 12 × 12 px, ohne gefüllte Flächen.
fn draw_icon(painter: &egui::Painter, icon: Icon, c: Pos2, color: egui::Color32) {
    let stroke = Stroke::new(ICON_STROKE, color);
    let p = |dx: f32, dy: f32| egui::pos2(c.x + dx, c.y + dy);
    match icon {
        Icon::Search => {
            painter.circle_stroke(p(-1.0, -1.0), 4.25, stroke);
            painter.line_segment([p(2.1, 2.1), p(5.5, 5.5)], stroke);
        }
        Icon::List => {
            // Aufzählungspunkte und kürzere Linien wirken leichter als drei volle Balken.
            for dy in [-4.0, 0.0, 4.0] {
                painter.circle_filled(p(-5.25, dy), 0.95, color);
                painter.line_segment([p(-2.75, dy), p(6.0, dy)], stroke);
            }
        }
        Icon::Key => {
            // Ring, Schaft und zwei Zähne.
            painter.circle_stroke(p(-3.25, 0.0), 2.75, stroke);
            painter.line_segment([p(-0.5, 0.0), p(6.0, 0.0)], stroke);
            painter.line_segment([p(4.25, 0.0), p(4.25, 2.5)], stroke);
            painter.line_segment([p(2.25, 0.0), p(2.25, 1.75)], stroke);
        }
        Icon::Gear => {
            // Zahnrad: 8 Zähne als geschlossener Umriss, innen ein Ring als Nabe.
            const TEETH: usize = 8;
            let (outer, inner) = (5.75, 4.25);
            let step = std::f32::consts::TAU / TEETH as f32;
            let at = |r: f32, a: f32| p(r * a.cos(), r * a.sin());
            let mut outline = Vec::with_capacity(TEETH * 4);
            for k in 0..TEETH {
                let mid = k as f32 * step;
                outline.extend([
                    at(inner, mid - 0.34),
                    at(outer, mid - 0.2),
                    at(outer, mid + 0.2),
                    at(inner, mid + 0.34),
                ]);
            }
            painter.add(egui::Shape::closed_line(outline, stroke));
            painter.circle_stroke(c, 1.9, stroke);
        }
        Icon::Door => {
            // Tür mit Knauf auf einer Bodenlinie, die links und rechts übersteht.
            let door = Rect::from_min_max(p(-3.75, -6.0), p(3.75, 5.5));
            painter.rect_stroke(door, Rounding { nw: 1.5, ne: 1.5, sw: 0.0, se: 0.0 }, stroke);
            painter.line_segment([p(-6.0, 5.5), p(6.0, 5.5)], stroke);
            painter.circle_filled(p(1.6, 0.0), 0.95, color);
        }
    }
}

/// Passwortfeld wie im Entwurf: 44 px hoch, Punkte in Monospace.
/// Die feste `id` erlaubt, den Zustand des Felds später mit [`forget_text_edits`] zu löschen.
fn password_input<'t>(text: &'t mut String, id: &str) -> egui::TextEdit<'t> {
    egui::TextEdit::singleline(text)
        .id(egui::Id::new(id))
        .password(true)
        .font(FontId::monospace(16.0))
        .margin(Margin::symmetric(14.0, 12.0))
        .desired_width(f32::INFINITY)
}

/// PIN-Feld: wie das Passwortfeld, aber höchstens 6 Zeichen.
fn pin_input<'t>(text: &'t mut String, id: &str) -> egui::TextEdit<'t> {
    password_input(text, id).char_limit(PIN_LEN)
}

/// Löscht den gespeicherten egui-Zustand dieser Textfelder. Er enthält den Undo-Verlauf mit
/// Klartextkopien des eingegebenen Texts, die Strg+Z sonst ins leere Feld zurückholt.
fn forget_text_edits(ctx: &egui::Context, ids: &[&str]) {
    ctx.data_mut(|data| {
        for &id in ids {
            data.remove::<egui::widgets::text_edit::TextEditState>(egui::Id::new(id));
        }
    });
}

/// Wie [`forget_text_edits`], für alle Textfelder.
fn forget_all_text_edits(ctx: &egui::Context) {
    ctx.data_mut(|data| data.remove_by_type::<egui::widgets::text_edit::TextEditState>());
}

/// Schalter im Stil des Entwurfs: 36 × 20, Akzentgrün, wenn aktiv.
fn toggle(ui: &mut egui::Ui, value: &mut bool) -> egui::Response {
    let (rect, mut response) = ui.allocate_exact_size(egui::vec2(36.0, 20.0), Sense::click());
    if response.clicked() {
        *value = !*value;
        response.mark_changed();
    }
    let painter = ui.painter();
    let (fill, knob, knob_x) = if *value {
        (theme::ACCENT, theme::ACCENT_TEXT, rect.right() - 10.0)
    } else {
        (theme::BORDER, theme::MUTED, rect.left() + 10.0)
    };
    painter.rect_filled(rect, 10.0, fill);
    painter.circle_filled(egui::pos2(knob_x, rect.center().y), 8.0, knob);
    response
}

/// Zeile der Einstellungen wie im Entwurf: Text links (15 px, optional Hinweis 13 px darunter),
/// rechts ein Bedienelement, beides senkrecht mittig. Ohne Hinweis 52 px hoch, mit Hinweis 72 px
/// (jeweils 16 px Abstand oben und unten); `min_height` hebt das an, z. B. für 34-px-Buttons.
fn setting_row<R>(
    ui: &mut egui::Ui,
    label: &str,
    hint: Option<&str>,
    min_height: f32,
    control: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let text_height: f32 = if hint.is_some() { 40.0 } else { 20.0 };
    let height = (text_height + 32.0).max(min_height);
    ui.horizontal(|ui| {
        ui.set_min_height(height);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.add_space((height - text_height) / 2.0);
            ui.label(RichText::new(label).size(15.0));
            if let Some(hint) = hint {
                ui.label(theme::muted(hint, 13.0));
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), control).inner
    })
    .inner
}

/// Zeile mit Schalter rechts. Gibt `true` zurück, wenn er umgelegt wurde.
fn toggle_row(ui: &mut egui::Ui, label: &str, hint: Option<&str>, value: &mut bool, height: f32) -> bool {
    setting_row(ui, label, hint, height, |ui| toggle(ui, value).changed())
}

/// Button in einer Einstellungszeile, 34 px hoch wie im Entwurf.
fn row_button(text: &str) -> egui::Button<'static> {
    theme::secondary_button(text).min_size(egui::vec2(0.0, 34.0))
}

/// Höhe einer Zeile mit 34-px-Button: 16 px Abstand oben und unten.
const BUTTON_ROW_HEIGHT: f32 = 34.0 + 32.0;

/// Längen-Regler wie im Entwurf: „Länge“ darüber, grüne Spur, Zahl als Griff, 12 und 32 an den Enden.
fn length_slider(ui: &mut egui::Ui, value: &mut usize, min: usize, max: usize) -> bool {
    ui.horizontal(|ui| {
        ui.set_min_height(40.0);
        ui.label(RichText::new("Länge").size(15.0));
    });
    let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 44.0), Sense::click_and_drag());
    let y = rect.top() + 18.0;
    let track = Rect::from_min_max(egui::pos2(rect.left() + 28.0, y - 2.0), egui::pos2(rect.right() - 28.0, y + 2.0));

    let mut changed = false;
    if response.clicked() || response.dragged() {
        if let Some(pos) = response.interact_pointer_pos() {
            let t = ((pos.x - track.left()) / track.width()).clamp(0.0, 1.0);
            let new = min + (t * (max - min) as f32).round() as usize;
            if new != *value {
                *value = new;
                changed = true;
            }
        }
    }

    let t = (*value - min) as f32 / (max - min) as f32;
    let x = track.left() + t * track.width();
    let painter = ui.painter();
    painter.rect_filled(track, 2.0, theme::BORDER);
    painter.rect_filled(Rect::from_min_max(track.left_top(), egui::pos2(x, track.bottom())), 2.0, theme::ACCENT);
    let mono = FontId::monospace(12.0);
    painter.text(egui::pos2(rect.left(), y), Align2::LEFT_CENTER, min.to_string(), mono.clone(), theme::MUTED);
    painter.text(egui::pos2(rect.right(), y), Align2::RIGHT_CENTER, max.to_string(), mono, theme::MUTED);
    let badge = Rect::from_center_size(egui::pos2(x, y), egui::vec2(32.0, 20.0));
    painter.rect_filled(badge, 6.0, theme::TEXT);
    painter.text(
        badge.center(),
        Align2::CENTER_CENTER,
        (*value).to_string(),
        FontId::new(12.0, theme::mono_medium()),
        theme::ACCENT_TEXT,
    );
    changed
}

fn avatar(ui: &mut egui::Ui, title: &str) {
    let letter = title
        .chars()
        .next()
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_else(|| "?".into());
    // Fest 36 × 36 gezeichnet, damit die Zeile nicht die ganze Breite einnimmt.
    let (rect, _) = ui.allocate_exact_size(egui::vec2(36.0, 36.0), Sense::hover());
    ui.painter().rect_filled(rect, 8.0, theme::PANEL);
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, letter, FontId::new(17.0, theme::serif()), theme::TEXT);
}

/// Vier Balken für die Passwortstärke, ohne Beschriftung (wie im Entwurf).
fn strength_bars(ui: &mut egui::Ui, pw: &str, bar_width: f32) {
    let level = generator::strength(pw);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for i in 0..4 {
            let color = if i < level { theme::ACCENT } else { theme::BORDER };
            let (rect, _) = ui.allocate_exact_size(egui::vec2(bar_width, 4.0), Sense::hover());
            ui.painter().rect_filled(rect, 2.0, color);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_mark_is_32_square() {
        assert_eq!(title_mark_image().size, [32, 32]);
    }

    #[test]
    fn sidebar_starts_collapsed() {
        assert!(!AegisApp::default().sidebar_open);
    }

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

    #[test]
    fn keep_digits_drops_everything_else() {
        let mut s = String::from(" 48-29 15x");
        keep_digits(&mut s);
        assert_eq!(s, "482915");
    }

    /// Ablauftests: treiben die App wie die Bildschirme, mit echtem Tresor im Temp-Ordner.
    mod flow {
        use super::*;

        const MASTER: &str = "Test-Master-2026!";

        fn app(name: &str) -> (AegisApp, egui::Context) {
            let dir = std::env::temp_dir().join(format!("aegis-app-flow-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            (app_at(Ok(dir.join("vault.aegis"))), egui::Context::default())
        }

        /// Frisch gestartete App für diesen Tresor, mit schnellem Argon2.
        fn app_at(path: Result<PathBuf, String>) -> AegisApp {
            let kdf = KdfParams { m_cost: 8, t_cost: 1, p_cost: 1 };
            let mut app = AegisApp { path, kdf, ..AegisApp::default() };
            app.load_master_attempts();
            app
        }

        /// Wartet wie die Oberfläche, bis kein Hintergrund-Job mehr läuft.
        fn settle(app: &mut AegisApp, ctx: &egui::Context) {
            settle_at(app, ctx, Instant::now());
        }

        fn settle_at(app: &mut AegisApp, ctx: &egui::Context, now: Instant) {
            let deadline = Instant::now() + Duration::from_secs(20);
            loop {
                app.poll_unlock_tasks(ctx, now);
                if app.pending.is_none() && app.pin_wrap.is_none() {
                    return;
                }
                assert!(Instant::now() < deadline, "Hintergrund-Job wurde nicht fertig");
                std::thread::sleep(Duration::from_millis(5));
            }
        }

        fn master(app: &mut AegisApp, ctx: &egui::Context, password: &str) {
            master_at(app, ctx, password, Instant::now());
        }

        fn master_at(app: &mut AegisApp, ctx: &egui::Context, password: &str, now: Instant) {
            let first = app.path.as_ref().is_ok_and(|p| !p.exists());
            *app.password = password.into();
            *app.confirm = password.into();
            app.unlock(first, ctx.clone(), now);
            settle_at(app, ctx, now);
        }

        fn pin(app: &mut AegisApp, ctx: &egui::Context, value: &str) {
            pin_at(app, ctx, value, Instant::now());
        }

        fn pin_at(app: &mut AegisApp, ctx: &egui::Context, value: &str, now: Instant) {
            *app.pin = value.into();
            app.unlock_with_pin(ctx.clone(), now);
            settle_at(app, ctx, now);
        }

        /// `current: None` = Ersteinrichtung, `Some` = Ändern in den Einstellungen.
        fn set_pin(app: &mut AegisApp, ctx: &egui::Context, current: Option<&str>, new: &str) {
            *app.current_pin = current.unwrap_or_default().into();
            *app.new_pin = new.into();
            *app.new_pin_confirm = new.into();
            app.save_pin(ctx, current.is_some());
            settle(app, ctx);
        }

        /// Neuer Tresor mit PIN 482915, offen.
        fn ready(name: &str) -> (AegisApp, egui::Context) {
            let (mut app, ctx) = app(name);
            master(&mut app, &ctx, MASTER);
            set_pin(&mut app, &ctx, None, "482915");
            assert!(app.pin_lock.is_some());
            (app, ctx)
        }

        #[test]
        fn first_start_then_pin_setup_then_pin_unlock() {
            let (mut app, ctx) = app("first");
            master(&mut app, &ctx, MASTER);
            assert!(app.session.is_some());
            assert!(app.needs_pin(), "nach dem Anlegen muss zuerst eine PIN festgelegt werden");
            assert!(app.pin_lock.is_none());

            // Zu einfache und ungleiche PINs werden abgelehnt, der Tresor bleibt ohne PIN.
            set_pin(&mut app, &ctx, None, "123456");
            assert_eq!(app.status, "Diese PIN ist zu leicht zu erraten (Zahlenfolge)");
            *app.new_pin = "482915".into();
            *app.new_pin_confirm = "482916".into();
            app.save_pin(&ctx, false);
            assert_eq!(app.status, "Die PINs stimmen nicht überein");
            assert!(app.needs_pin());

            set_pin(&mut app, &ctx, None, "482915");
            assert!(!app.needs_pin());
            assert_eq!(app.status, "PIN festgelegt");
            assert!(app.new_pin.is_empty() && app.new_pin_confirm.is_empty(), "PIN-Felder geleert");
            assert!(app.pin_lock.is_some(), "PIN-Sperre ist vorbereitet");

            // Einen Eintrag speichern, sperren, mit PIN wieder öffnen: Eintrag ist da.
            app.open_editor(None);
            app.editor.as_mut().unwrap().entry.title = "GitHub".into();
            app.save_editor();
            app.lock(&ctx);
            assert!(app.session.is_none(), "Sperren verwirft die Sitzung");
            assert!(app.pin_lock.is_some(), "nach dem Sperren gilt die PIN");
            pin(&mut app, &ctx, "482915");
            let session = app.session.as_ref().expect("mit PIN entsperrt");
            assert_eq!(session.vault().entries[0].title, "GitHub");
            assert!(app.pin.is_empty(), "PIN-Feld geleert");
        }

        #[test]
        fn wrong_pins_count_down_wait_and_finally_need_the_master() {
            let (mut app, ctx) = ready("wrong");
            app.lock(&ctx);
            let mut now = Instant::now();
            for left in ["4 Versuche", "3 Versuche", "2 Versuche", "1 Versuch"] {
                pin_at(&mut app, &ctx, "000000", now);
                assert_eq!(app.status, format!("Falsche PIN – noch {left}, dann 60 Sekunden Wartezeit"));
                assert!(app.pin.is_empty(), "falsche PIN wird aus dem Feld gelöscht");
            }
            pin_at(&mut app, &ctx, "000000", now);
            assert_eq!(app.status, "5 falsche PINs");
            // Während der Wartezeit hilft auch die richtige PIN nicht und nichts wird gezählt.
            pin_at(&mut app, &ctx, "482915", now + Duration::from_secs(59));
            assert!(app.session.is_none() && app.pin_guard.failures() == 5);

            for _ in 5..40 {
                now += app.pin_guard.waiting(now).unwrap_or_default();
                app.master_entered = Some(MasterEntered::new(now, SystemTime::now())); // 8 Stunden hier ausklammern
                pin_at(&mut app, &ctx, "000000", now);
            }
            assert!(app.pin_lock.is_none(), "nach der letzten Stufe keine PIN mehr");
            assert_eq!(app.status, "Zu viele falsche PINs – bitte mit dem Master-Passwort entsperren");
            pin_at(&mut app, &ctx, "482915", now);
            assert!(app.session.is_none());

            master_at(&mut app, &ctx, MASTER, now);
            assert!(app.session.is_some());
            assert!(app.pin_lock.is_some(), "nach dem Master-Passwort gilt die PIN wieder");
            assert_eq!(app.status, "Vor dem Entsperren: 40 falsche PINs");
            assert_eq!(app.pin_guard.failures(), 0);
        }

        #[test]
        fn pin_needs_the_master_again_after_eight_hours() {
            let (mut app, ctx) = ready_to_draw("expiry");
            let start = Instant::now();
            app.lock(&ctx);
            frame(&mut app, &ctx, start + Duration::from_secs(7 * 3600), vec![]);
            assert!(app.pin_lock.is_some());
            frame(&mut app, &ctx, start + Duration::from_secs(8 * 3600), vec![]);
            assert!(app.pin_lock.is_none());
            assert_eq!(app.status, "Nach 8 Stunden ist wieder das Master-Passwort nötig");
        }

        /// Ohne gezeichneten Durchlauf (minimiertes Fenster) muss die Frist trotzdem gelten.
        #[test]
        fn expired_pin_is_refused_without_a_redraw() {
            let (mut app, ctx) = ready("expiry-direct");
            app.lock(&ctx);
            pin_at(&mut app, &ctx, "482915", Instant::now() + Duration::from_secs(8 * 3600));
            assert!(app.session.is_none());
        }

        #[test]
        fn eight_hours_do_not_close_an_open_vault() {
            let (mut app, ctx) = ready_to_draw("expiry-open");
            app.settings.auto_lock = false;
            frame(&mut app, &ctx, Instant::now() + Duration::from_secs(9 * 3600), vec![]);
            assert!(app.session.is_some());
        }

        #[test]
        fn wrong_masters_wait_even_after_a_restart() {
            let (mut app, ctx) = ready("master-wait");
            app.lock(&ctx);
            let path = app.path.clone();
            let now = Instant::now();
            master_at(&mut app, &ctx, "falsch", now);
            assert_eq!(app.status, "Falsches Master-Passwort – noch 4 Versuche, dann 60 Sekunden Wartezeit");
            assert!(app.password.is_empty(), "ein zweites Enter darf keinen Versuch verbrauchen");
            for _ in 0..4 {
                master_at(&mut app, &ctx, "falsch", now);
            }
            assert_eq!(app.status, "5 falsche Master-Passwörter");

            let mut app = app_at(path);
            let now = Instant::now();
            master_at(&mut app, &ctx, MASTER, now);
            assert!(app.session.is_none(), "die Wartezeit gilt auch nach dem Neustart");
            master_at(&mut app, &ctx, MASTER, now + Duration::from_secs(61));
            assert!(app.session.is_some());
            assert_eq!(app.status, "Vor dem Entsperren: 5 falsche Master-Passwörter");
            assert_eq!(app.master_attempts.count(), 0);
        }

        #[test]
        fn missing_vault_file_is_no_failed_attempt() {
            let (mut app, ctx) = ready("master-io");
            app.lock(&ctx);
            fs::remove_file(app.path.as_ref().unwrap()).unwrap();
            *app.password = MASTER.into();
            app.unlock(false, ctx.clone(), Instant::now());
            settle(&mut app, &ctx);
            assert!(app.status_error);
            assert_eq!(app.master_attempts.count(), 0);
        }

        #[test]
        fn vault_is_kept_by_default() {
            let (mut app, ctx) = ready("keep");
            assert!(!app.persisted.delete_vault_after_failures);
            app.lock(&ctx);
            let mut now = Instant::now();
            for _ in 0..12 {
                now += app.master_attempts.waiting(now).unwrap_or_default();
                master_at(&mut app, &ctx, "falsch", now);
            }
            assert!(app.path.as_ref().unwrap().exists());
        }

        #[test]
        fn fifth_wrong_master_deletes_the_vault_when_switched_on() {
            let (mut app, ctx) = ready("delete");
            let path = app.path.clone().unwrap();
            let backup = path.with_extension("aegis.bak");
            assert!(backup.exists());
            app.persisted.delete_vault_after_failures = true;
            app.lock(&ctx);
            for left in ["4 Versuche", "3 Versuche", "2 Versuche", "1 Versuch"] {
                master(&mut app, &ctx, "falsch");
                assert_eq!(app.status, format!("Falsches Master-Passwort – noch {left}, dann wird der Tresor gelöscht"));
                assert!(path.exists());
            }
            master(&mut app, &ctx, "falsch");
            assert!(!path.exists() && !backup.exists());
            assert_eq!(app.status, "Der Tresor wurde nach 5 falschen Master-Passwörtern gelöscht");
            assert!(app.pin_lock.is_none());
            // Danach wie beim ersten Start: neuer Tresor, keine alten Fehlversuche.
            master(&mut app, &ctx, MASTER);
            assert!(app.session.is_some() && app.needs_pin());
        }

        #[test]
        fn right_master_before_the_fifth_attempt_saves_the_vault() {
            let (mut app, ctx) = ready("delete-saved");
            app.persisted.delete_vault_after_failures = true;
            for _ in 0..2 {
                app.lock(&ctx);
                for _ in 0..4 {
                    master(&mut app, &ctx, "falsch");
                }
                master(&mut app, &ctx, MASTER);
                assert!(app.session.is_some(), "der Zähler beginnt nach dem Entsperren neu");
            }
        }

        /// Wer nach einem Neustart vor dem letzten Versuch steht, muss die Folge kennen.
        #[test]
        fn restart_still_warns_before_the_vault_is_deleted() {
            let (mut app, ctx) = ready("delete-warn");
            app.lock(&ctx);
            for _ in 0..4 {
                master(&mut app, &ctx, "falsch");
            }
            let mut app = app_at(app.path.clone());
            assert_eq!(app.earlier_failures().unwrap(), "4 falsche Master-Passwörter seit dem letzten Entsperren");
            app.persisted.delete_vault_after_failures = true;
            assert_eq!(
                app.earlier_failures().unwrap(),
                "4 falsche Master-Passwörter seit dem letzten Entsperren – noch 1 Versuch, dann wird der Tresor gelöscht"
            );
        }

        /// In einem zweiten Fenster ausgeschaltet: Dann darf auch dieses nicht mehr löschen.
        #[test]
        fn deletion_follows_the_setting_on_disk() {
            let (mut app, ctx) = ready("delete-setting");
            let path = app.path.clone().unwrap();
            let file = path.with_file_name("settings.json");
            app.settings_path = Some(file.clone());
            app.persisted.delete_vault_after_failures = true;
            settings::save(&file, &settings::Persisted::default()).unwrap();
            app.lock(&ctx);
            for _ in 0..5 {
                master(&mut app, &ctx, "falsch");
            }
            assert!(path.exists());
        }

        #[test]
        fn lock_overwrites_the_search_text() {
            let (mut app, ctx) = ready("search");
            app.search = "Bank".into();
            app.lock(&ctx);
            assert!(app.search.is_empty());
            // `zeroize` nullt den Puffer; `clear` ließe den Text im Speicher stehen.
            let start = app.search.as_ptr();
            // SAFETY: Der Puffer gehört `app.search` und war mit 4 Bytes gefüllt, also initialisiert.
            assert_eq!(unsafe { std::slice::from_raw_parts(start, 4) }, [0; 4]);
        }

        /// PIN aus einer älteren Version, die heute nicht mehr erlaubt ist.
        #[test]
        fn forbidden_old_pin_must_be_replaced() {
            let (mut app, ctx) = ready("old-pin");
            let mut vault = app.session.as_ref().unwrap().vault().clone();
            vault.pin = Some("010190".into());
            assert!(app.commit(vault));
            app.lock(&ctx);
            master(&mut app, &ctx, MASTER);
            assert!(app.needs_pin());
            assert!(app.pin_lock.is_none(), "die verbotene PIN entsperrt nichts mehr");
            set_pin(&mut app, &ctx, None, "739164");
            assert!(!app.needs_pin() && app.pin_lock.is_some());
        }

        #[test]
        fn successful_pin_resets_failure_count() {
            let (mut app, ctx) = ready("reset");
            app.lock(&ctx);
            pin(&mut app, &ctx, "000000");
            pin(&mut app, &ctx, "482915");
            assert!(app.session.is_some());
            assert_eq!(app.status, "Vor dem Entsperren: 1 falsche PIN");
            assert_eq!(app.pin_guard.failures(), 0);
        }

        #[test]
        fn forgot_pin_unlocks_with_master() {
            let (mut app, ctx) = ready("forgot");
            app.lock(&ctx);
            app.use_master = true; // „PIN vergessen?“
            master(&mut app, &ctx, "falsches-passwort");
            assert!(app.session.is_none());
            assert!(app.status_error);
            master(&mut app, &ctx, MASTER);
            assert!(app.session.is_some());
            assert!(!app.use_master);
            // Die PIN gilt danach weiter.
            app.lock(&ctx);
            pin(&mut app, &ctx, "482915");
            assert!(app.session.is_some());
        }

        #[test]
        fn change_pin_in_settings() {
            let (mut app, ctx) = ready("change");
            set_pin(&mut app, &ctx, Some("111222"), "739164");
            assert_eq!(app.status, "Aktuelle PIN ist falsch");
            assert!(app.current_pin.is_empty());

            set_pin(&mut app, &ctx, Some("482915"), "739164");
            assert_eq!(app.status, "PIN geändert");
            assert_eq!(app.session.as_ref().unwrap().vault().pin.as_deref(), Some("739164"));

            app.lock(&ctx);
            pin(&mut app, &ctx, "482915");
            assert!(app.session.is_none(), "alte PIN gilt nicht mehr");
            pin(&mut app, &ctx, "739164");
            assert!(app.session.is_some(), "neue PIN entsperrt");
        }

        #[test]
        fn restart_always_asks_for_master_and_keeps_pin() {
            let (app, ctx) = ready("restart");
            let path = app.path.clone();
            drop(app);
            // „Neustart“: neue App, gleicher Tresor.
            let mut app = app_at(path);
            assert!(app.pin_lock.is_none(), "nach dem Start keine PIN-Sperre");
            pin(&mut app, &ctx, "482915");
            assert!(app.session.is_none(), "PIN allein öffnet nach dem Start nichts");
            master(&mut app, &ctx, MASTER);
            assert!(!app.needs_pin(), "PIN aus dem Tresor bleibt erhalten");
            app.lock(&ctx);
            pin(&mut app, &ctx, "482915");
            assert!(app.session.is_some());
        }

        #[test]
        fn changed_master_password_rebuilds_pin_lock() {
            let (mut app, ctx) = ready("master");
            *app.current_master = MASTER.into();
            *app.new_master = "Neues-Master-2026!".into();
            *app.new_master_confirm = "Neues-Master-2026!".into();
            app.change_master(&ctx);
            settle(&mut app, &ctx);
            assert!(app.pin_lock.is_some());
            app.lock(&ctx);
            pin(&mut app, &ctx, "482915");
            assert!(app.session.is_some(), "PIN funktioniert mit dem neuen Schlüssel");
        }

        #[test]
        fn lock_before_pin_lock_is_ready_needs_master() {
            let (mut app, ctx) = ready("early");
            app.start_pin_wrap(&ctx); // läuft noch …
            app.lock(&ctx); // … und wird beim Sperren verworfen
            assert!(app.pin_lock.is_none() && app.pin_wrap.is_none());
            settle(&mut app, &ctx);
            assert!(app.pin_lock.is_none(), "kein späteres Umspringen auf die PIN");
        }

        #[test]
        fn lock_clears_all_secret_fields() {
            let (mut app, ctx) = ready("clear");
            *app.current_pin = "4829".into();
            *app.new_pin = "73".into();
            *app.current_master = "abc".into();
            app.show_pin_form = true;
            app.lock(&ctx);
            assert!(app.current_pin.is_empty() && app.new_pin.is_empty() && app.current_master.is_empty());
            assert!(!app.show_pin_form);
        }

        /// Ein Durchlauf der ganzen Oberfläche mit diesen Eingaben, wie ihn eframe auslöst.
        fn frame(
            app: &mut AegisApp,
            ctx: &egui::Context,
            now: Instant,
            events: Vec<egui::Event>,
        ) -> egui::PlatformOutput {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(880.0, 560.0))),
                events,
                ..Default::default()
            };
            ctx.run(input, |ctx| app.frame(ctx, now)).platform_output
        }

        /// Offener Tresor mit Schriften, bereit zum Zeichnen.
        fn ready_to_draw(name: &str) -> (AegisApp, egui::Context) {
            let (app, ctx) = ready(name);
            theme::install_fonts(&ctx);
            theme::apply(&ctx);
            (app, ctx)
        }

        #[test]
        fn input_after_a_long_pause_does_not_skip_auto_lock() {
            let (mut app, ctx) = ready_to_draw("autolock");
            let start = Instant::now();
            frame(&mut app, &ctx, start, vec![egui::Event::PointerMoved(egui::pos2(5.0, 5.0))]);
            // Minimiert oder Standby: kein Durchlauf, bis die Mausbewegung das Fenster weckt.
            let later = start + AUTO_LOCK_AFTER;
            frame(&mut app, &ctx, later, vec![egui::Event::PointerMoved(egui::pos2(9.0, 9.0))]);
            assert!(app.session.is_none(), "die fällige Sperre muss vor der neuen Eingabe greifen");
            assert_eq!(app.status, "Automatisch gesperrt");
        }

        #[test]
        fn regular_input_keeps_the_vault_open() {
            let (mut app, ctx) = ready_to_draw("active");
            let start = Instant::now();
            for minute in 0..12 {
                let now = start + Duration::from_secs(60 * minute);
                frame(&mut app, &ctx, now, vec![egui::Event::PointerMoved(egui::pos2(minute as f32, 5.0))]);
            }
            assert!(app.session.is_some());
        }

        #[test]
        fn auto_lock_can_be_switched_off() {
            let (mut app, ctx) = ready_to_draw("autolock-off");
            app.settings.auto_lock = false;
            let start = Instant::now();
            frame(&mut app, &ctx, start, vec![]);
            frame(&mut app, &ctx, start + AUTO_LOCK_AFTER * 10, vec![egui::Event::PointerGone]);
            assert!(app.session.is_some());
        }

        fn text_edit_states(ctx: &egui::Context) -> usize {
            ctx.data(|d| d.count::<egui::widgets::text_edit::TextEditState>())
        }

        /// Tippt `text` in das fokussierte Feld, ein Zeichen je Durchlauf.
        fn type_text(app: &mut AegisApp, ctx: &egui::Context, text: &str) {
            for c in text.chars() {
                frame(app, ctx, Instant::now(), vec![egui::Event::Text(c.to_string())]);
            }
        }

        /// Neuer Eintrag, dessen Passwort eingetippt wurde.
        fn typed_password(name: &str) -> (AegisApp, egui::Context) {
            let (mut app, ctx) = ready_to_draw(name);
            app.open_editor(None);
            app.editor.as_mut().unwrap().entry.title = "Bank".into();
            frame(&mut app, &ctx, Instant::now(), vec![]);
            ctx.memory_mut(|m| m.request_focus(egui::Id::new("entry_password")));
            frame(&mut app, &ctx, Instant::now(), vec![]);
            type_text(&mut app, &ctx, "Bank-Geheim-1");
            assert_eq!(app.editor.as_ref().unwrap().entry.password, "Bank-Geheim-1");
            assert!(text_edit_states(&ctx) > 0, "egui merkt sich den Verlauf des Felds");
            (app, ctx)
        }

        #[test]
        fn lock_forgets_typed_text_and_generated_password() {
            let (mut app, ctx) = typed_password("lock-undo");
            let generated = app.gen_password.to_string();
            app.lock(&ctx);
            assert_eq!(text_edit_states(&ctx), 0, "Undo-Verlauf mit Klartext bleibt nach dem Sperren");
            assert_ne!(*app.gen_password, generated);
            assert!(!app.gen_password.is_empty(), "der Generator zeigt danach ein neues Passwort");
        }

        /// Sonst holt Strg+Z im nächsten Eintrag das Passwort des vorigen zurück.
        #[test]
        fn closing_an_entry_forgets_its_typed_text() {
            let (mut app, ctx) = typed_password("close-undo");
            app.save_editor();
            assert!(app.editor.is_none());
            frame(&mut app, &ctx, Instant::now(), vec![]);
            let id = egui::Id::new("entry_password");
            let state = ctx.data_mut(|d| d.get_temp::<egui::widgets::text_edit::TextEditState>(id));
            assert!(state.is_none(), "Verlauf des Passwortfelds ist noch da");
        }

        /// Alle Zustände der Sperrbildschirme und die Warnung lassen sich zeichnen.
        #[test]
        fn new_screens_draw_without_panic() {
            let (mut app, ctx) = ready_to_draw("draw");
            let now = Instant::now();
            app.nav = Nav::Settings;
            app.confirm_delete_vault = true;
            frame(&mut app, &ctx, now, vec![]);
            app.lock(&ctx);
            for _ in 0..5 {
                pin_at(&mut app, &ctx, "000000", now);
            }
            frame(&mut app, &ctx, now, vec![]);
            app.use_master = true;
            for _ in 0..5 {
                master_at(&mut app, &ctx, "falsch", now);
            }
            frame(&mut app, &ctx, now, vec![]);
        }

        /// Zwischenablage im Speicher; `content` bleibt für den Test sichtbar.
        #[derive(Clone, Default)]
        struct MemoryClipboard {
            content: std::rc::Rc<std::cell::RefCell<Option<String>>>,
        }

        impl Backend for MemoryClipboard {
            fn set_secret(&mut self, text: &str) -> Result<(), ()> {
                *self.content.borrow_mut() = Some(text.to_string());
                Ok(())
            }
            fn read(&mut self) -> Option<String> {
                Some(self.content.borrow().clone().unwrap_or_default())
            }
            fn clear(&mut self) -> bool {
                *self.content.borrow_mut() = None;
                true
            }
        }

        /// Wie `ready_to_draw`, mit einem neuen Eintrag, dessen Passwort angezeigt und ganz markiert ist.
        fn revealed_password(name: &str) -> (AegisApp, egui::Context, MemoryClipboard) {
            let (mut app, ctx) = ready_to_draw(name);
            let clipboard = MemoryClipboard::default();
            app.clipboard = ClipboardGuard::new(Box::new(clipboard.clone()));
            app.open_editor(None);
            let editor = app.editor.as_mut().unwrap();
            editor.entry.password = "Sehr-Geheim-7".into();
            editor.reveal = true;
            frame(&mut app, &ctx, Instant::now(), vec![]);
            ctx.memory_mut(|m| m.request_focus(egui::Id::new("entry_password")));
            let select_all = egui::Event::Key {
                key: egui::Key::A,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::COMMAND,
            };
            frame(&mut app, &ctx, Instant::now(), vec![]);
            frame(&mut app, &ctx, Instant::now(), vec![select_all]);
            (app, ctx, clipboard)
        }

        #[test]
        fn ctrl_c_and_ctrl_x_on_a_shown_password_use_the_protected_clipboard() {
            for (name, event) in [("ctrl-c", egui::Event::Copy), ("ctrl-x", egui::Event::Cut)] {
                let (mut app, ctx, clipboard) = revealed_password(name);
                let out = frame(&mut app, &ctx, Instant::now(), vec![event]);
                assert_eq!(out.copied_text, "", "{name}: nichts über die normale Zwischenablage");
                assert_eq!(clipboard.content.borrow().as_deref(), Some("Sehr-Geheim-7"), "{name}");
                // Und wie beim Knopf „Kopieren“ nach 30 Sekunden wieder weg.
                frame(&mut app, &ctx, Instant::now() + CLIPBOARD_CLEAR_AFTER, vec![]);
                assert_eq!(*clipboard.content.borrow(), None, "{name}");
            }
        }

        #[test]
        fn generated_password_cannot_be_selected_and_copied() {
            let (mut app, ctx) = ready_to_draw("generator-copy");
            app.nav = Nav::Generator;
            let secret = app.gen_password.to_string();
            let modifiers = egui::Modifiers::NONE;
            // Dreifachklick markiert eine Textzeile; über die ganze Höhe der Passwortkarte versuchen.
            for y in (90..220).step_by(6) {
                let pos = egui::pos2(130.0, y as f32);
                frame(&mut app, &ctx, Instant::now(), vec![egui::Event::PointerMoved(pos)]);
                for pressed in [true, false, true, false, true, false] {
                    let button = egui::PointerButton::Primary;
                    let click = egui::Event::PointerButton { pos, button, pressed, modifiers };
                    frame(&mut app, &ctx, Instant::now(), vec![click]);
                }
                let out = frame(&mut app, &ctx, Instant::now(), vec![egui::Event::Copy]);
                assert_ne!(out.copied_text, secret, "Passwort bei y = {y} kopiert");
            }
            assert_eq!(*app.gen_password, secret, "kein Klick hat ein neues Passwort erzeugt");
        }
    }

    fn available(security: bool) -> UpdateStatus {
        UpdateStatus::Available { checked_at: 1, version: "0.9.0".parse().unwrap(), security }
    }

    #[test]
    fn splash_waits_offers_or_leaves() {
        let ms = Duration::from_millis;
        let none = UpdateStatus::None { checked_at: 1 };
        // Prüfung läuft: warten, bis höchstens SPLASH_MAX.
        assert_eq!(splash_step(ms(100), true, None), SplashStep::Wait);
        assert_eq!(splash_step(SPLASH_MAX, true, None), SplashStep::Leave);
        // Schnelles Ergebnis „kein Update“: erst nach der Mindestzeit weiter.
        assert_eq!(splash_step(ms(100), false, Some(&none)), SplashStep::Wait);
        assert_eq!(splash_step(SPLASH_MIN, false, Some(&none)), SplashStep::Leave);
        // Update gefunden: anbieten, auch nach SPLASH_MAX (der Nutzer entscheidet).
        assert_eq!(splash_step(ms(100), false, Some(&available(false))), SplashStep::Offer);
        assert_eq!(splash_step(SPLASH_MAX * 2, false, Some(&available(true))), SplashStep::Offer);
        // Altes Ergebnis während einer neuen Prüfung zählt noch nicht.
        assert_eq!(splash_step(ms(100), true, Some(&available(false))), SplashStep::Wait);
    }

    #[test]
    fn update_badge_states() {
        let none = UpdateStatus::None { checked_at: 1 };
        let update = Banner::Update { version: "0.9.0".into() };
        assert_eq!(update_badge(&Banner::Hidden, false, None, false), UpdateBadge::None);
        assert_eq!(update_badge(&Banner::Hidden, true, None, false), UpdateBadge::Checking);
        assert_eq!(update_badge(&Banner::Hidden, false, Some(&none), false), UpdateBadge::UpToDate);
        assert_eq!(update_badge(&Banner::Hidden, true, Some(&none), false), UpdateBadge::Checking);
        // Ein gefundenes Update bleibt sichtbar, auch während erneut geprüft wird.
        assert_eq!(
            update_badge(&update, true, None, false),
            UpdateBadge::Update { version: "0.9.0".into(), dismissed: false }
        );
        assert_eq!(
            update_badge(&update, false, None, true),
            UpdateBadge::Update { version: "0.9.0".into(), dismissed: true }
        );
        let unconfirmed = UpdateStatus::Unconfirmed { checked_at: 1 };
        assert_eq!(update_badge(&Banner::Unconfirmed, false, Some(&unconfirmed), false), UpdateBadge::Stale);
        let failed = Banner::InstallFailed { message: "x".into() };
        assert_eq!(update_badge(&failed, true, None, false), UpdateBadge::InstallFailed);
    }

    #[test]
    fn version_label_matches_cargo() {
        assert_eq!(app_version(), format!("v{}", env!("CARGO_PKG_VERSION")));
    }

    #[test]
    fn app_starts_without_pin_lock() {
        // Nach dem Start gibt es keine PIN-Sperre: zuerst ist immer das Master-Passwort nötig.
        let app = AegisApp::default();
        assert!(app.pin_lock.is_none() && app.session.is_none());
    }
}
