//! Die Oberfläche von Aegis: Zustand der App, ein Durchlauf je Bild und das Sperren.
//! Jede Ansicht steht in einem eigenen Untermodul.

mod entries;
mod generator_view;
mod pin;
mod restore;
mod secret_fields;
mod settings_view;
#[cfg(test)]
mod tests;
mod title_bar;
mod unlock;
mod update_check;
mod widgets;

use std::{
    path::PathBuf,
    time::{Duration, Instant, SystemTime},
};

use aegis_core::{KdfParams, PinLock, Session, Vault, VaultFiles};
use aegis_ui::{theme, window_buttons};
use aegis_update::UpdateStatus;
use eframe::egui::{self, Align, Layout, Rect, Rounding, Stroke, UiBuilder};
use zeroize::{Zeroize, Zeroizing};

use self::{
    entries::Editor,
    restore::Gate,
    secret_fields::forget_all_text_edits,
    title_bar::{
        repeats_badge, title_bar, title_mark_image, title_notices, update_badge, UpdateBadge, TITLE_BAR_HEIGHT,
    },
    unlock::{UnlockKind, UnlockResult},
    update_check::{BannerAction, Splash, UpdatePoll},
    widgets::{nav_button, Icon},
};
use crate::{
    attempts::{MasterAttempts, MasterEntered, PinGuard},
    clipboard::{Backend, ClipboardGuard, SystemClipboard},
    generator, settings,
    task::Task,
    updates,
};

const AUTO_LOCK_AFTER: Duration = Duration::from_secs(5 * 60);
const CLIPBOARD_CLEAR_AFTER: Duration = Duration::from_secs(30);
const STATUS_VISIBLE_FOR: Duration = Duration::from_secs(4);
/// Hinweis, wenn der letzte Stand nicht gemerkt werden konnte.
const NOT_REMEMBERED: &str = "Der Stand konnte nicht gemerkt werden, ältere Dateien fallen gerade nicht auf";
const SIDEBAR_OPEN_WIDTH: f32 = 220.0;
const SIDEBAR_CLOSED_WIDTH: f32 = 56.0;

#[derive(Clone, Copy, PartialEq)]
enum Nav {
    Entries,
    Favorites,
    Generator,
    Settings,
}

struct Settings {
    auto_lock: bool,
    clear_clipboard: bool,
}

pub struct AegisApp {
    /// Pfade von Tresor und gemerktem Stand oder Fehlertext, wenn sie nicht bestimmt werden können.
    files: Result<VaultFiles, String>,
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
    /// Falsche Eingaben beim Wiederherstellen von Backups mit eigenem Passwort und bei „PIN vergessen?“.
    /// Eigener Zähler: Sie dürfen nie dazu führen, dass der Tresor gelöscht wird.
    restore_attempts: MasterAttempts,
    /// Wiederherstellen oder Bestätigen statt des Sperrbildschirms.
    gate: Option<Gate>,
    /// „Andere Datei wählen…“ geklickt: Dialog nach diesem Durchlauf öffnen.
    browse: bool,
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
    /// Das Suchfeld ist aufgeklappt; sonst steht dort nur die Lupe.
    search_open: bool,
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
    /// „PIN vergessen?“ gewählt: Das Master-Passwort ersetzt die aktuelle PIN.
    pin_forgotten: bool,
    pin_master: Zeroizing<String>,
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

/// Tresor unter `%APPDATA%`, gemerkter Stand getrennt davon unter `%LOCALAPPDATA%`.
/// Kein Rückfall auf das aktuelle Verzeichnis: der Tresor soll nie an einem zufälligen Ort landen.
fn default_files() -> Result<VaultFiles, String> {
    let dir = |name: &str| {
        std::env::var_os(name)
            .filter(|v| !v.is_empty())
            .map(|base| PathBuf::from(base).join("Aegis"))
            .ok_or_else(|| format!("{name} nicht gesetzt – Speicherort unbekannt"))
    };
    Ok(VaultFiles { vault: dir("APPDATA")?.join("vault.aegis"), state: dir("LOCALAPPDATA")?.join("vault-state.dat") })
}

impl Default for AegisApp {
    fn default() -> Self {
        let gen_opts = generator::Options::default();
        let gen_password = Zeroizing::new(generator::generate(&gen_opts).unwrap_or_default());
        Self {
            files: default_files(),
            kdf: KdfParams::default(),
            password: Zeroizing::default(),
            confirm: Zeroizing::default(),
            pending: None,
            pin: Zeroizing::default(),
            pin_lock: None,
            pin_wrap: None,
            pin_guard: PinGuard::default(),
            master_attempts: MasterAttempts::default(),
            restore_attempts: MasterAttempts::default(),
            gate: None,
            browse: false,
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
            search_open: false,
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
            pin_forgotten: false,
            pin_master: Zeroizing::default(),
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
        let mut app = Self { settings_path: settings::path(), ..Self::default() };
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
        if let Ok(files) = &self.files {
            let (now, clock) = (Instant::now(), SystemTime::now());
            self.master_attempts = MasterAttempts::load(&files.vault, now, clock);
            self.restore_attempts = MasterAttempts::load(&restore::attempts_key(files), now, clock);
        }
    }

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

        self.expire_gate(ctx, idle);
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
            .stroke(Stroke::new(1.0_f32, theme::BORDER))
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
            // Sonst stünde z. B. „Suche nach Updates…“ zweimal da.
            if repeats_badge(&self.status, &badge) {
                self.status.clear();
            }
            // Meldungen des Sperrbildschirms stehen dort beim Formular, nicht in der Titelleiste.
            let status = if unlocked { self.status.as_str() } else { "" };
            let notices = Rect::from_min_max(
                egui::pos2(left_end + 16.0, title_rect.top()),
                egui::pos2(title_rect.right() - window_buttons::WIDTH - 10.0, title_rect.bottom()),
            );
            let detail = updates::banner_text(&banner);
            let mut banner_action = title_notices(ui, notices, &badge, detail.as_deref(), status, self.status_error);

            let content = Rect::from_min_max(egui::pos2(app_rect.left(), title_rect.bottom()), app_rect.max);
            let mut content_ui = ui.new_child(UiBuilder::new().max_rect(content).layout(Layout::top_down(Align::Min)));
            if self.splash.is_some() && !unlocked {
                banner_action = banner_action.or(self.splash_view(&mut content_ui));
            } else if needs_pin {
                self.pin_setup_view(&mut content_ui);
            } else if unlocked {
                self.main_view(&mut content_ui);
            } else if self.gate.is_some() {
                self.gate_view(&mut content_ui, now);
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

    fn main_view(&mut self, ui: &mut egui::Ui) {
        let rect = ui.max_rect();
        // Der Eintrag hat keine Seitenleiste, die Übersichten schon.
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
        let mut main_ui =
            ui.new_child(UiBuilder::new().max_rect(main.shrink2(padding)).layout(Layout::top_down(Align::Min)));
        if self.session.is_none() {
            return;
        }
        if self.editor.is_some() {
            self.editor_view(&mut main_ui);
        } else {
            match self.nav {
                Nav::Entries | Nav::Favorites => self.entries_view(&mut main_ui),
                Nav::Generator => self.generator_view(&mut main_ui),
                Nav::Settings => self.settings_view(&mut main_ui),
            }
        }
    }

    /// Seitenleiste, aufgeklappt oder eingeklappt.
    fn sidebar(&mut self, ui: &mut egui::Ui) {
        let open = self.sidebar_open;
        let outer = ui.max_rect();
        let inner = if open { outer.shrink2(egui::vec2(14.0, 20.0)) } else { outer.shrink2(egui::vec2(10.0, 20.0)) };
        let mut ui = ui.new_child(UiBuilder::new().max_rect(inner).layout(Layout::top_down(Align::Min)));

        // Auf-/Zuklappen sitzt in der Titelleiste; die Navigation beginnt direkt oben.
        ui.spacing_mut().item_spacing.y = if open { 2.0 } else { 10.0 };
        if !open && nav_button(&mut ui, false, Icon::Search, "Suchen", open) {
            self.nav = Nav::Entries;
            self.open_search();
        }
        let items = [
            (Nav::Entries, Icon::List, "Alle Einträge"),
            (Nav::Favorites, Icon::Star, "Favoriten"),
            (Nav::Generator, Icon::Key, "Passwortgenerator"),
            (Nav::Settings, Icon::Gear, "Einstellungen"),
        ];
        for (nav, icon, label) in items {
            if nav_button(&mut ui, self.nav == nav, icon, label, open) {
                self.nav = nav;
            }
        }

        let lock_width = if open { inner.width() } else { 36.0 };
        let lock_rect =
            Rect::from_min_size(egui::pos2(inner.left(), inner.bottom() - 36.0), egui::vec2(lock_width, 36.0));
        let mut lock_ui = ui.new_child(UiBuilder::new().max_rect(lock_rect));
        if nav_button(&mut lock_ui, false, Icon::Exit, "Sperren", open) {
            self.lock(lock_ui.ctx());
        }
    }

    fn lock(&mut self, ctx: &egui::Context) {
        if self.settings.clear_clipboard {
            self.clipboard.clear_now();
        }
        self.session = None; // Schlüssel und Einträge werden beim Drop genullt
        self.gate = None;
        self.editor = None;
        self.password.zeroize();
        self.confirm.zeroize();
        self.search.zeroize();
        self.search_open = false;
        self.current_master.zeroize();
        self.new_master.zeroize();
        self.new_master_confirm.zeroize();
        self.pin.zeroize();
        self.current_pin.zeroize();
        self.pin_master.zeroize();
        self.new_pin.zeroize();
        self.new_pin_confirm.zeroize();
        // Der Undo-Verlauf aller Felder enthält Klartext: Master-Passwort, Einträge, Notizen.
        forget_all_text_edits(ctx);
        // Das zuletzt gezeigte Passwort kann inzwischen in Gebrauch sein.
        self.regenerate();
        // Ist die PIN-Sperre noch nicht fertig, gilt diesmal das Master-Passwort. Sonst würde der
        // Bildschirm später mitten in der Eingabe auf PIN umspringen.
        self.pin_wrap = None;
        self.use_master = false;
        self.focus_pin = true;
        self.confirm_delete_vault = false;
        self.show_master_form = false;
        self.show_pin_form = false;
        self.pin_forgotten = false;
        self.status.clear();
        self.nav = Nav::Entries;
    }

    /// Meldung nach erfolgreichem Speichern. Ließ sich der Stand nicht merken, ist das wichtiger.
    fn set_saved_status(&mut self, text: impl Into<String>) {
        if self.session.as_ref().is_some_and(|s| !s.is_remembered()) {
            self.set_status(format!("{}. {NOT_REMEMBERED}", text.into()), true);
        } else {
            self.set_status(text, false);
        }
    }

    fn set_status(&mut self, text: impl Into<String>, error: bool) {
        self.status = text.into();
        self.status_error = error;
        self.status_at = Instant::now();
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
}

impl eframe::App for AegisApp {
    /// Transparent, damit die runden Fensterecken des Entwurfs sichtbar sind.
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        egui::Rgba::TRANSPARENT.to_array()
    }

    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.frame(ctx, Instant::now());
        if std::mem::take(&mut self.browse) {
            // Modal zum Aegis-Fenster; blockiert nur, solange der Dialog offen ist.
            let picked = rfd::FileDialog::new()
                .set_title("Backup des Tresors wählen")
                .add_filter("Aegis-Tresor", &["aegis", "bak", "old"])
                .add_filter("Alle Dateien", &["*"])
                .set_parent(frame)
                .pick_file();
            if let Some(source) = picked {
                self.choose_backup(source);
            }
        }
    }

    /// Beim Beenden kein Passwort in der Zwischenablage zurücklassen.
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if self.settings.clear_clipboard {
            self.clipboard.clear_now();
        }
    }
}
