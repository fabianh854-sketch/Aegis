//! Die Oberfläche von Aegis: Zustand der App, ein Durchlauf je Bild und das Sperren.
//! Jede Ansicht steht in einem eigenen Untermodul.

mod entries;
mod extra_key;
mod generator_view;
mod messages;
mod pin;
mod restore;
mod secret_fields;
mod settings_view;
#[cfg(test)]
mod tests;
mod title_bar;
mod unlock;
mod update_check;
mod update_symbol;
mod widgets;

use std::{
    path::PathBuf,
    time::{Duration, Instant, SystemTime},
};

use aegis_core::{KdfParams, PinLock, Session, Vault, VaultFiles};
use aegis_ui::{icons, motion, theme, window_buttons};
use aegis_update::UpdateStatus;
use eframe::egui::{self, lerp, Align, Id, Layout, Rect, Rounding, Stroke, UiBuilder, Vec2};
use zeroize::{Zeroize, Zeroizing};

use self::{
    entries::Editor,
    extra_key::ExtraKeyForm,
    messages::{mark_center, Level, Messages, MARK_WIDTH},
    restore::Gate,
    secret_fields::forget_all_text_edits,
    title_bar::{status_line, title_bar, StatusLine, TITLE_BAR_HEIGHT},
    unlock::{UnlockKind, UnlockResult},
    update_check::{BannerAction, Splash, UpdatePoll},
    update_symbol::{UpdateBadge, UpdateNotice, SYMBOL_SIZE},
    widgets::{lock_text, nav_button, Icon, HEADER_HEIGHT},
};
use crate::{
    attempts::{MasterAttempts, MasterEntered, PinGuard},
    clipboard::{Backend, ClipboardGuard, SystemClipboard},
    clipboard_process::ProcessClipboard,
    generator, settings,
    task::Task,
    updates,
};

const CLIPBOARD_CLEAR_AFTER: Duration = Duration::from_secs(30);
/// So lange steht eine Meldung in der Titelleiste, bevor sie in das Symbol daneben gleitet.
const STATUS_VISIBLE_FOR: Duration = Duration::from_secs(4);
/// Fehler und Warnungen brauchen länger zum Lesen.
const ERROR_VISIBLE_FOR: Duration = Duration::from_secs(8);
/// Auf dem letzten Stück ist die gleitende Meldung schon unsichtbar klein; dann antwortet gleich das Symbol.
const ARRIVED: f32 = 0.85;
/// Hinweis, wenn der letzte Stand nicht gemerkt werden konnte.
const NOT_REMEMBERED: &str = "Der Stand konnte nicht gemerkt werden, ältere Dateien fallen gerade nicht auf";
const SIDEBAR_OPEN_WIDTH: f32 = 220.0;
const SIDEBAR_CLOSED_WIDTH: f32 = 56.0;
/// Abstand der Ansichten zur Titelleiste und zum unteren Fensterrand.
const PAGE_MARGIN: f32 = 28.0;

#[derive(Clone, Copy, PartialEq)]
enum Nav {
    Entries,
    Favorites,
    Generator,
    Settings,
}

/// Was unter der Titelleiste steht. Jeder Wechsel blendet die neue Seite ein.
#[derive(Clone, Copy, PartialEq)]
enum Page {
    /// Startbildschirm, auch mit gefundenem Update: Schild und Name bleiben dabei stehen.
    Splash,
    Unlock,
    PinUnlock,
    PinSetup,
    RestoreForm,
    RestoreConfirm,
    Overview(Nav),
    Entry,
}

impl Page {
    /// Sperrbildschirme: Es gibt keine Seitenleiste, und der Tresor ist zu.
    fn is_locked(self) -> bool {
        matches!(self, Page::Unlock | Page::PinUnlock | Page::RestoreForm | Page::RestoreConfirm)
    }

    /// Von wo die Seite hereinkommt: Einträge von rechts und zurück von links, in der Seitenleiste je
    /// nach Richtung von unten oder oben, alles andere leicht von unten.
    fn entry_offset(self, previous: Option<Page>) -> Vec2 {
        match (previous, self) {
            (_, Page::Entry) => egui::vec2(28.0, 0.0),
            (Some(Page::Entry), Page::Overview(_)) => egui::vec2(-28.0, 0.0),
            (Some(Page::Overview(from)), Page::Overview(to)) if (to as u8) < (from as u8) => egui::vec2(0.0, -16.0),
            _ => egui::vec2(0.0, 16.0),
        }
    }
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
    /// Notfallcode im Sperrbildschirm und beim Wiederherstellen.
    code: Zeroizing<String>,
    /// Die Zusatznummer der Tresordatei (oder des gewählten Backups) fehlt auf diesem PC: So beginnt der
    /// Notfallcode, der dann nötig ist.
    code_start: Option<String>,
    /// Falsche PINs seit dem letzten Entsperren und ihre Wartezeiten.
    pin_guard: PinGuard,
    /// Falsche Master-Passwörter seit dem letzten Entsperren; bleiben über einen Neustart erhalten.
    master_attempts: MasterAttempts,
    /// Falsche Eingaben beim Wiederherstellen von Backups mit eigenem Passwort und falsche Master-Passwörter
    /// bei offenem Tresor („PIN vergessen?“, Master-Passwort ändern).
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
    /// Zuletzt gezeichnete Seite, seit wann (egui-Zeit) und aus welcher Richtung sie kam.
    page: Option<Page>,
    page_since: f64,
    page_offset: Vec2,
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
    /// Letzte Meldung, vollständig. Steht im Sperrbildschirm beim Formular.
    status: String,
    /// Ihre kurze Fassung für die Titelleiste.
    status_short: String,
    status_error: bool,
    status_at: Instant,
    /// Ab dann gleitet sie aus der Titelleiste in das Symbol.
    status_until: Instant,
    messages: Messages,
    /// Letzte Fehlermeldung: Im Sperrbildschirm wackelt dann das Eingabefeld.
    error_at: Option<Instant>,
    last_activity: Instant,
    clipboard: ClipboardGuard<Box<dyn Backend>>,
    // Passwortgenerator
    gen_opts: generator::Options,
    gen_password: Zeroizing<String>,
    /// Zählt „Neu erzeugen“, damit sich das neue Passwort einblendet.
    gen_count: u32,
    // Einstellungen
    settings: Settings,
    /// Dauerhafte Einstellungen (`settings.json`).
    persisted: settings::Persisted,
    /// Ort von `settings.json`; `None`, wenn er nicht bestimmt werden kann.
    settings_path: Option<PathBuf>,
    /// Vorausgewählte Zeit bis zum automatischen Sperren. Sie gilt erst nach „Übernehmen“.
    picked_lock_after: Option<settings::LockAfter>,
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
    extra_key: ExtraKeyForm,
    /// Löscht die Deinstallation auf diesem PC die Zusatznummer auch dann, wenn der Tresor bleiben soll?
    /// Jedes Mal neu nachsehen: Der Updater kann sie gerade erneuert haben.
    uninstaller_is_old: fn() -> bool,
    // Updates
    updater: Option<PathBuf>,
    update_poll: Option<UpdatePoll>,
    update_status: Option<UpdateStatus>,
    /// „Später“ gilt nur für diese Sitzung der App.
    update_dismissed: bool,
    /// Die Karte neben dem Update-Symbol ist offen.
    update_open: bool,
    /// Wo das Update-Symbol in diesem Durchlauf steht, falls es eins gibt.
    update_spot: Option<Rect>,
    /// „Aktualisieren“ hat nichts installiert: steht nach dem Neustart kurz neben dem Update-Symbol.
    update_notice: Option<UpdateNotice>,
    /// Fehler der letzten Installation (beim Start einmal aus `update.json` gelesen), bis er geschlossen wird.
    install_failure: Option<String>,
}

/// Tresor unter `%APPDATA%`, gemerkter Stand und Zusatznummer getrennt davon unter `%LOCALAPPDATA%`.
/// Kein Rückfall auf das aktuelle Verzeichnis: der Tresor soll nie an einem zufälligen Ort landen.
fn default_files() -> Result<VaultFiles, String> {
    let missing = |name: &str| format!("{name} nicht gesetzt – Speicherort unbekannt");
    let local = aegis_update::local_dir().ok_or_else(|| missing("LOCALAPPDATA"))?;
    Ok(VaultFiles {
        vault: aegis_update::roaming_dir().ok_or_else(|| missing("APPDATA"))?.join("vault.aegis"),
        state: local.join("vault-state.dat"),
        key: local.join("vault-key.dat"),
    })
}

/// Deckkraft einer Meldung, die seit `since` da ist.
fn fade_in(ctx: &egui::Context, now: Instant, since: Instant) -> f32 {
    let fade = motion::duration(ctx, motion::APPEAR);
    if fade <= 0.0 {
        return 1.0;
    }
    let opacity = now.duration_since(since).as_secs_f32() / fade;
    if opacity < 1.0 {
        ctx.request_repaint();
    }
    opacity.min(1.0)
}

/// Weg einer Meldung in ihr Symbol: 0 bis `until`, danach bis 1.
fn tuck_away(ctx: &egui::Context, now: Instant, until: Instant) -> f32 {
    let Some(moving) = now.checked_duration_since(until) else { return 0.0 };
    let total = motion::duration(ctx, motion::TUCK_AWAY);
    if total <= 0.0 {
        return 1.0;
    }
    ctx.request_repaint();
    (moving.as_secs_f32() / total).min(1.0)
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
            code: Zeroizing::default(),
            code_start: None,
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
            page: None,
            page_since: 0.0,
            page_offset: Vec2::ZERO,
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
            status_short: String::new(),
            status_error: false,
            status_at: Instant::now(),
            status_until: Instant::now(),
            messages: Messages::default(),
            error_at: None,
            last_activity: Instant::now(),
            clipboard: ClipboardGuard::new(Box::new(ProcessClipboard::new(SystemClipboard))),
            gen_opts,
            gen_password,
            gen_count: 0,
            settings: Settings { auto_lock: true, clear_clipboard: true },
            persisted: settings::Persisted::default(),
            settings_path: None,
            picked_lock_after: None,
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
            extra_key: ExtraKeyForm::default(),
            uninstaller_is_old: || false,
            updater: None,
            update_poll: None,
            update_status: None,
            update_dismissed: false,
            update_open: false,
            update_spot: None,
            update_notice: None,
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
        app.check_extra_key();
        app.uninstaller_is_old = updates::uninstaller_is_old;
        app.updater = updates::updater_path();
        updates::sync_registered_version();
        // Genau einmal und vor der Startprüfung lesen: Diese überschreibt update.json gleich.
        let last = aegis_update::status_path().and_then(|path| aegis_update::read_status(&path));
        app.install_failure = updates::install_failure(last.as_ref(), aegis_update::now());
        if let (Some(message), Some(status)) = (&app.install_failure, &last) {
            let text = format!("Update fehlgeschlagen: {message}");
            app.messages.add(&text, Level::Important, status.checked_at());
        }
        // Ein Fehler beim Start der Prüfung ist hier kein Grund zu stören; „Jetzt suchen“ zeigt ihn.
        // Nur wenn die Prüfung wirklich läuft, gibt es den Startbildschirm.
        if app.persisted.check_updates_on_start && app.start_update_check(false).is_ok() {
            app.splash = Some(Splash { shown_at: Instant::now() });
        } else if let Some(found) = updates::nothing_installed(last, aegis_update::now()) {
            // Sonst sähe der Neustart nach „Aktualisieren“ aus, als wäre nichts passiert.
            app.report_nothing_installed(found);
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
            let left = self.persisted.lock_after.duration().saturating_sub(idle);
            if !self.settings.auto_lock {
                ctx.request_repaint_after(Duration::from_secs(10));
            } else if left.is_zero() {
                self.lock(ctx);
                self.set_status("Automatisch gesperrt", false);
            } else {
                // Auch minimiert und ohne Eingaben pünktlich sperren.
                ctx.request_repaint_after(left.min(Duration::from_secs(10)));
            }
        }

        self.expire_gate(ctx, idle);
        self.expire_pin(ctx, now);

        // Nach ein paar Sekunden gleitet jede Meldung aus der Titelleiste in das Symbol daneben.
        if !self.status.is_empty() && self.session.is_some() {
            if self.status_leaving(ctx, now) >= ARRIVED {
                self.status.clear();
                self.messages.arrive(now);
            } else {
                ctx.request_repaint_after(self.status_until.saturating_duration_since(now));
            }
        }
        self.messages.expire(now);

        if let Some(next) = self.clipboard.tick(now) {
            ctx.request_repaint_after(next);
        }

        self.poll_update_status(ctx, now);
        self.advance_splash(ctx, now);
        self.poll_unlock_tasks(ctx, now);
        self.poll_extra_key(ctx, now);

        // Ein Fenster ohne Windows-Rahmen: eigener Rand mit Radius 12 und eigene Titelleiste.
        let window = egui::Frame::none()
            .fill(theme::PANEL)
            .stroke(Stroke::new(1.0_f32, theme::BORDER))
            .rounding(Rounding::same(12.0));
        let mark = self
            .mark
            .get_or_insert_with(|| ctx.load_texture("aegis-mark", icons::mark_image(), egui::TextureOptions::LINEAR))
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

            let banner = updates::select_banner(self.install_failure.as_deref(), self.update_status.as_ref());
            let status = self.update_status.as_ref();
            let badge = UpdateBadge::new(&banner, self.update_poll.is_some(), status, self.update_dismissed);
            // Beim Formular des Sperrbildschirms muss nicht stehen, was das Symbol schon zeigt.
            if !unlocked && badge.says(&self.status) {
                self.status.clear();
            }
            // Meldungen rechts in der Titelleiste, links neben den Fensterknöpfen. Die des Sperrbildschirms
            // stehen dort beim Formular.
            let text = if unlocked && !self.status.is_empty() { self.status_short.as_str() } else { "" };
            let mark_width = if unlocked { MARK_WIDTH } else { 0.0 };
            let notices = Rect::from_min_max(
                egui::pos2(left_end + 16.0, title_rect.top()),
                egui::pos2(title_rect.right() - window_buttons::WIDTH - mark_width - 10.0, title_rect.bottom()),
            );
            let line = StatusLine {
                text,
                error: self.status_error,
                opacity: self.status_opacity(ctx, now),
                leaving: egui::emath::easing::cubic_in_out(self.status_leaving(ctx, now)),
                goal: mark_center(title_rect),
            };
            status_line(ui, notices, Layout::right_to_left(Align::Center), line);
            if unlocked {
                self.messages_mark(ui, title_rect, now);
            }

            let content = Rect::from_min_max(egui::pos2(app_rect.left(), title_rect.bottom()), app_rect.max);
            let mut content_ui = ui.new_child(UiBuilder::new().max_rect(content).layout(Layout::top_down(Align::Min)));
            let ui = &mut content_ui;
            let page = self.current_page();
            // Ein Notfallcode bleibt nur stehen, solange man die Einstellungen ansieht.
            if page != Page::Overview(Nav::Settings) && !matches!(self.extra_key.panel, extra_key::Panel::Closed) {
                self.close_extra_key(ctx);
            }
            if page.is_locked() {
                // Ohne Seitenleiste steht das Update-Symbol dort, wo sonst „Sperren“ ist.
                let left_bottom = content.left_bottom() + egui::vec2(10.0, -PAGE_MARGIN);
                let spot = Rect::from_min_size(left_bottom - egui::vec2(0.0, SYMBOL_SIZE), Vec2::splat(SYMBOL_SIZE));
                self.update_symbol(ui, spot, &badge, now);
            }
            let mut banner_action = None;
            match page {
                Page::Splash => banner_action = self.enter_page(ui, |app, ui| app.splash_view(ui)),
                Page::PinSetup => self.enter_page(ui, |app, ui| app.pin_setup_view(ui)),
                Page::Overview(_) | Page::Entry => self.main_view(ui, &badge, now),
                Page::RestoreForm | Page::RestoreConfirm => self.enter_page(ui, |app, ui| app.gate_view(ui, now)),
                Page::PinUnlock => self.enter_page(ui, |app, ui| app.pin_unlock_view(ui, now)),
                Page::Unlock => self.enter_page(ui, |app, ui| app.unlock_view(ui, now)),
            }

            if page == Page::Unlock {
                self.show_update_notice(ui, &badge, now);
            } else {
                self.update_notice = None;
            }
            banner_action = banner_action.or(self.update_card(ctx, &badge, &banner));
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
            // Erst hier: Hat dieser Durchlauf gerade gesperrt, ist auch die Liste sofort weg.
            if self.session.is_some() {
                self.messages_list(ctx, title_rect);
            }
        });
        self.protect_copied_text(ctx);

        // Sonst holt Strg+Z im nächsten Eintrag das Passwort des vorigen zurück.
        if self.editor_was_open && self.editor.is_none() {
            forget_all_text_edits(ctx);
        }
        self.editor_was_open = self.editor.is_some();
    }

    fn current_page(&self) -> Page {
        if self.session.is_some() {
            return match (self.needs_pin(), &self.editor) {
                (true, _) => Page::PinSetup,
                (false, Some(_)) => Page::Entry,
                (false, None) => Page::Overview(self.nav),
            };
        }
        match &self.gate {
            _ if self.splash.is_some() => Page::Splash,
            Some(Gate::Form(_)) => Page::RestoreForm,
            Some(Gate::Backup { .. } | Gate::Unconfirmed { .. }) => Page::RestoreConfirm,
            None if self.pin_lock.is_some() && !self.use_master => Page::PinUnlock,
            None => Page::Unlock,
        }
    }

    /// Zeichnet die aktuelle Seite. Eine neue blendet sich mit einer kleinen Bewegung ein. Die vorige ist
    /// dabei sofort weg und wird nie mitgezeichnet, sonst wären beim Sperren noch Einträge zu sehen.
    fn enter_page<R>(&mut self, ui: &mut egui::Ui, draw: impl FnOnce(&mut Self, &mut egui::Ui) -> R) -> R {
        let page = self.current_page();
        if self.page != Some(page) {
            self.page_offset = page.entry_offset(self.page);
            self.page_since = ui.input(|i| i.time);
            self.page = Some(page);
        }
        let t = motion::progress(ui.ctx(), self.page_since, motion::APPEAR);
        motion::shifted(ui, t, self.page_offset * (1.0 - t), |ui| draw(self, ui))
    }

    /// Wird die aktuelle Seite in diesem Durchlauf zum ersten Mal gezeichnet?
    fn page_is_new(&self, ctx: &egui::Context) -> bool {
        ctx.input(|i| i.time) == self.page_since
    }

    /// Deckkraft der Meldung in der Titelleiste beim Einblenden.
    fn status_opacity(&self, ctx: &egui::Context, now: Instant) -> f32 {
        if self.status.is_empty() {
            return 1.0;
        }
        fade_in(ctx, now, self.status_at)
    }

    /// 0, solange die Meldung in der Titelleiste steht, bis 1, wenn sie im Symbol angekommen ist.
    fn status_leaving(&self, ctx: &egui::Context, now: Instant) -> f32 {
        if self.session.is_none() {
            return 0.0; // im Sperrbildschirm bleibt sie beim Formular stehen
        }
        tuck_away(ctx, now, self.status_until)
    }

    fn main_view(&mut self, ui: &mut egui::Ui, badge: &UpdateBadge, now: Instant) {
        let rect = ui.max_rect();
        // Der Eintrag hat keine Seitenleiste, die Übersichten schon. Sie gleitet hinaus und wieder herein.
        let editing = self.editor.is_some();
        let open = motion::switch(ui.ctx(), Id::new("sidebar_open"), self.sidebar_open);
        let shown = motion::switch(ui.ctx(), Id::new("sidebar_shown"), !editing);
        let sidebar_width = lerp(SIDEBAR_CLOSED_WIDTH..=SIDEBAR_OPEN_WIDTH, open);
        let side = Rect::from_min_size(rect.min, egui::vec2(sidebar_width, rect.height()));
        let mut builder = UiBuilder::new().max_rect(side).layout(Layout::top_down(Align::Min));
        if editing {
            builder = builder.disabled();
        }
        // Immer anlegen, sonst ändern sich die Ids der Felder im Eintrag, sobald die Leiste weg ist.
        let mut side_ui = ui.new_child(builder);
        if shown > 0.0 {
            let offset = egui::vec2(-SIDEBAR_CLOSED_WIDTH * (1.0 - shown), 0.0);
            motion::shifted(&mut side_ui, shown, offset, |ui| self.sidebar(ui, open, badge, now));
        }

        let left = if editing { 0.0 } else { sidebar_width };
        let main = Rect::from_min_max(egui::pos2(rect.left() + left, rect.top()), rect.max);
        let mut area = main.shrink2(egui::vec2(32.0, PAGE_MARGIN));
        if self.editor.is_none() && self.nav == Nav::Generator {
            // Die letzte Zeile bringt unten schon Abstand mit; so passt alles ohne Scrollen.
            area.max.y += 12.0;
        }
        // Eigene Id je Seite, damit sich jede merkt, wie weit sie gerollt ist.
        let page = UiBuilder::new().id_salt(("page", self.nav as u8));
        let mut main_ui = ui.new_child(page.max_rect(area).layout(Layout::top_down(Align::Min)));
        if self.session.is_none() {
            return;
        }
        self.enter_page(&mut main_ui, |app, ui| {
            if app.editor.is_some() {
                app.editor_view(ui);
            } else {
                match app.nav {
                    Nav::Entries | Nav::Favorites => app.entries_view(ui),
                    Nav::Generator => app.generator_view(ui),
                    Nav::Settings => app.settings_view(ui),
                }
            }
        });
    }

    /// Seitenleiste. `open` geht von 0 (eingeklappt, nur Symbole) bis 1 (aufgeklappt mit Text).
    fn sidebar(&mut self, ui: &mut egui::Ui, open: f32, badge: &UpdateBadge, now: Instant) {
        let outer = ui.max_rect();
        let left = outer.left() + lerp(10.0..=14.0, open);
        let width = outer.right() - lerp(10.0..=14.0, open) - left;
        let row = |y: f32| Rect::from_min_size(egui::pos2(left, y), egui::vec2(width, 36.0));

        // Auf-/Zuklappen sitzt in der Titelleiste; die Navigation beginnt direkt oben. Die Lupe gibt es nur
        // eingeklappt, beim Aufklappen rücken die übrigen Einträge an ihre Stelle.
        // Der erste Eintrag steht auf der Mitte der Überschrift daneben, „Sperren“ bündig mit dem Inhalt.
        let top = outer.top() + PAGE_MARGIN + (HEADER_HEIGHT - 36.0) / 2.0;
        let pitch = lerp(46.0..=38.0, open);
        let first = top + lerp(pitch..=0.0, open);
        if open < 0.5 {
            let search = ui.scope(|ui| {
                ui.multiply_opacity(1.0 - 2.0 * open);
                nav_button(ui, row(top), false, Icon::Search, "Suchen", 0.0)
            });
            if search.inner && !self.sidebar_open {
                self.nav = Nav::Entries;
                self.open_search();
            }
        }
        let selected = motion::glide(ui.ctx(), Id::new("nav_selected"), f32::from(self.nav as u8));
        ui.painter().rect_filled(row(first + pitch * selected), 8.0, theme::SURFACE_HI);
        let items = [
            (Nav::Entries, Icon::List, "Alle Einträge"),
            (Nav::Favorites, Icon::Star, "Favoriten"),
            (Nav::Generator, Icon::Key, "Passwortgenerator"),
            (Nav::Settings, Icon::Gear, "Einstellungen"),
        ];
        for (nav, icon, label) in items {
            let rect = row(first + pitch * f32::from(nav as u8));
            if nav_button(ui, rect, self.nav == nav, icon, label, open) {
                self.nav = nav;
            }
        }

        let lock_row = row(outer.bottom() - PAGE_MARGIN - 36.0);
        // Auch in der aufgeklappten Leiste nur das Symbol, ohne Text.
        let above = lock_row.min - egui::vec2(0.0, pitch);
        self.update_symbol(ui, Rect::from_min_size(above, Vec2::splat(SYMBOL_SIZE)), badge, now);
        if nav_button(ui, lock_row, false, Icon::Exit, "Sperren", open) {
            self.lock(ui.ctx());
        }
    }

    fn lock(&mut self, ctx: &egui::Context) {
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
        self.code.zeroize();
        self.extra_key = ExtraKeyForm::default();
        self.current_pin.zeroize();
        self.pin_master.zeroize();
        self.new_pin.zeroize();
        self.new_pin_confirm.zeroize();
        // Der Undo-Verlauf aller Felder enthält Klartext: Master-Passwort, Einträge, Notizen.
        forget_all_text_edits(ctx);
        motion::forget_all(ctx);
        // Das zuletzt gezeigte Passwort kann inzwischen in Gebrauch sein.
        self.regenerate();
        // Ist die PIN-Sperre noch nicht fertig, gilt diesmal das Master-Passwort. Sonst würde der
        // Bildschirm später mitten in der Eingabe auf PIN umspringen.
        self.pin_wrap = None;
        self.use_master = false;
        self.focus_pin = true;
        self.picked_lock_after = None;
        self.confirm_delete_vault = false;
        self.show_master_form = false;
        self.show_pin_form = false;
        self.pin_forgotten = false;
        self.check_extra_key();
        self.status.clear();
        self.messages.lock();
        self.update_open = false;
        self.nav = Nav::Entries;
        // Zuletzt: Hält ein anderes Programm die Zwischenablage fest, dauert das. Der Tresor ist dann schon zu.
        if self.settings.clear_clipboard {
            self.clipboard.clear_now();
        } else {
            self.clipboard.let_go();
        }
    }

    /// Meldung nach erfolgreichem Speichern. Ließ sich der Stand nicht merken, ist das wichtiger.
    fn set_saved_status(&mut self, text: &str) {
        if self.session.as_ref().is_some_and(|s| !s.is_remembered()) {
            self.warn(format!("{text}, Stand nicht gemerkt"), format!("{text}. {NOT_REMEMBERED}"));
        } else {
            self.set_status(text, false);
        }
    }

    /// Kurze Meldung, die auch in der Titelleiste ganz zu lesen ist.
    fn set_status(&mut self, text: impl Into<String>, error: bool) {
        let text = text.into();
        self.report(text.clone(), text, if error { Level::Hint } else { Level::Done });
    }

    /// Wichtige Meldung, die in der Liste bleibt. `short` steht in der Titelleiste, `text` in der Liste.
    fn warn(&mut self, short: impl Into<String>, text: impl Into<String>) {
        self.report(short, text, Level::Important);
    }

    fn report(&mut self, short: impl Into<String>, text: impl Into<String>, level: Level) {
        self.status = text.into();
        self.status_short = short.into();
        self.status_error = level != Level::Done;
        self.status_at = Instant::now();
        self.status_until = self.status_at + if self.status_error { ERROR_VISIBLE_FOR } else { STATUS_VISIBLE_FOR };
        if self.status_error {
            self.error_at = Some(self.status_at);
        }
        // Was im Sperrbildschirm beim Formular steht, muss danach nicht noch einmal in der Liste stehen.
        if self.session.is_some() || level == Level::Important {
            self.messages.add(&self.status, level, aegis_update::now());
        }
    }

    /// Meldung oder Hinweis unter dem Formular eines Sperrbildschirms, neu eingeblendet mit jeder Meldung.
    fn lock_message(&self, ui: &mut egui::Ui, text: &str, error: bool) {
        let opacity = motion::appear(ui.ctx(), Id::new("lock_message"), self.status_at);
        let color = if error { theme::DANGER } else { theme::MUTED };
        ui.scope(|ui| {
            ui.multiply_opacity(opacity);
            lock_text(ui, text, 13.0, color);
        });
    }

    /// Versatz für das Eingabefeld der Sperrbildschirme, das nach jeder Fehlermeldung kurz wackelt.
    fn error_shake(&self, ctx: &egui::Context) -> Vec2 {
        egui::vec2(motion::shake(ctx, Id::new("lock_shake"), self.error_at), 0.0)
    }

    /// Speichert `candidate` auf die Platte und macht es nur bei Erfolg zum aktuellen Vault.
    fn commit(&mut self, candidate: Vault) -> bool {
        let Some(session) = self.session.as_mut() else { return false };
        match session.commit(candidate) {
            Ok(()) => true,
            Err(e) => {
                self.warn("Speichern fehlgeschlagen", format!("Speichern fehlgeschlagen: {e}"));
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
            self.warn(
                "Kopiert, aber ungeschützt",
                "Kopiert – Verlauf konnte nicht ausgeschlossen werden. Der Text kann noch im Zwischenablage-Verlauf von Windows stehen (Win+V)",
            );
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
