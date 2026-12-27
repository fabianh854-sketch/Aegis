//! Die Oberfläche von Aegis: Zustand der App, ein Durchlauf je Bild.
//! Jede Ansicht steht in einem eigenen Untermodul.

mod about;
mod entries;
mod extra_key;
mod generator_view;
mod lock;
mod messages;
mod navigation;
mod pin;
mod restore;
mod secret_fields;
mod settings_view;
mod status;
#[cfg(test)]
mod tests;
mod title_bar;
mod unlock;
mod update_check;
mod update_symbol;
mod widgets;
mod window_size;

use std::{
    path::PathBuf,
    time::{Instant, SystemTime},
};

use aegis_core::{KdfParams, PinLock, Session, Vault, VaultFiles};
use aegis_ui::{icons, theme, window_buttons};
use eframe::egui::{self, Align, Layout, Rect, UiBuilder, Vec2};

#[cfg(test)]
use self::window_size::MIN_SIZE;
pub use self::window_size::{initial_size, keep_minimum, keep_on_screen, MAX_SIZE};
use self::{
    about::About,
    entries::{Editor, Search},
    extra_key::ExtraKeyForm,
    generator_view::Generated,
    messages::{mark_center, Level, Messages, MARK_WIDTH},
    navigation::{Nav, Page, Shown},
    pin::PinForm,
    restore::Gate,
    secret_fields::{forget_all_text_edits, ignore_foreign_text},
    settings_view::MasterForm,
    status::{Status, ARRIVED},
    title_bar::{status_line, title_bar, StatusLine, TITLE_BAR_HEIGHT},
    unlock::{UnlockForm, UnlockKind, UnlockResult},
    update_check::{BannerAction, Splash, Updates},
    update_symbol::{UpdateBadge, SYMBOL_SIZE},
};
use crate::{
    attempts::{MasterAttempts, MasterEntered, PinGuard},
    clipboard::{Backend, ClipboardGuard, SystemClipboard},
    clipboard_process::ProcessClipboard,
    hidden_redraw::{HiddenRedraw, Preview},
    settings,
    task::Task,
    updates,
};

/// Abstand der Ansichten zur Titelleiste und zum unteren Fensterrand.
const PAGE_MARGIN: f32 = 28.0;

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
    unlock_form: UnlockForm,
    /// Läuft gerade Entsperren/Anlegen im Hintergrund (Argon2)?
    pending: Option<(Task<UnlockResult>, UnlockKind)>,
    /// Verschlüsselter Tresorschlüssel fürs PIN-Entsperren. Nur im Arbeitsspeicher, daher nach
    /// jedem Start erst nach dem Master-Passwort vorhanden.
    pin_lock: Option<PinLock>,
    /// Baut `pin_lock` im Hintergrund (Argon2), solange der Tresor offen ist.
    pin_wrap: Option<Task<PinLock>>,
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
    // Sitzung
    session: Option<Session>,
    nav: Nav,
    /// „Über Aegis“ steht über den Einstellungen.
    about: Option<About>,
    shown: Shown,
    sidebar_open: bool,
    /// Mini-Schild für die Titelleiste, wird beim ersten Frame hochgeladen.
    mark: Option<egui::TextureHandle>,
    /// Großes Schild für den Startbildschirm.
    logo: Option<egui::TextureHandle>,
    search: Search,
    editor: Option<Editor>,
    /// War beim letzten Durchlauf ein Eintrag offen? Nach dem Schließen wird sein Textverlauf gelöscht.
    editor_was_open: bool,
    status: Status,
    messages: Messages,
    last_activity: Instant,
    /// So viele Bilder zeichnet egui nach dem Sperren noch, auch wenn das Fenster nicht zu sehen ist.
    forget_frames: u8,
    /// Solange diese Bilder entstehen, ist ein minimiertes Fenster unsichtbar zurückgeholt.
    hidden_redraw: Option<HiddenRedraw>,
    /// Was Taskleiste, Alt+Tab und Win+Tab vom Fenster zeigen.
    preview: Preview,
    /// Im letzten Bild hat Windows angefangen, das Fenster größer oder kleiner zu ziehen.
    resizing: bool,
    /// Merkt sich die gezogene Größe für den nächsten Start.
    window_memory: window_size::SizeMemory,
    clipboard: ClipboardGuard<Box<dyn Backend>>,
    generated: Generated,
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
    master_form: MasterForm,
    pin_form: PinForm,
    extra_key: ExtraKeyForm,
    /// Löscht die Deinstallation auf diesem PC die Zusatznummer auch dann, wenn der Tresor bleiben soll?
    /// Jedes Mal neu nachsehen: Der Updater kann sie gerade erneuert haben.
    uninstaller_is_old: fn() -> bool,
    updates: Updates,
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

impl Default for AegisApp {
    fn default() -> Self {
        Self {
            files: default_files(),
            kdf: KdfParams::default(),
            unlock_form: UnlockForm::default(),
            pending: None,
            pin_lock: None,
            pin_wrap: None,
            pin_guard: PinGuard::default(),
            master_attempts: MasterAttempts::default(),
            restore_attempts: MasterAttempts::default(),
            gate: None,
            browse: false,
            master_entered: None,
            session: None,
            nav: Nav::Entries,
            about: None,
            shown: Shown::default(),
            sidebar_open: false, // Standard: eingeklappt, nur Symbole
            mark: None,
            logo: None,
            search: Search::default(),
            editor: None,
            editor_was_open: false,
            status: Status::default(),
            messages: Messages::default(),
            last_activity: Instant::now(),
            forget_frames: 0,
            hidden_redraw: None,
            preview: Preview::default(),
            resizing: false,
            window_memory: Default::default(),
            clipboard: ClipboardGuard::new(Box::new(ProcessClipboard::new(SystemClipboard))),
            generated: Generated::default(),
            settings: Settings { auto_lock: true, clear_clipboard: true },
            persisted: settings::Persisted::default(),
            settings_path: None,
            picked_lock_after: None,
            confirm_delete_vault: false,
            master_form: MasterForm::default(),
            pin_form: PinForm::default(),
            extra_key: ExtraKeyForm::default(),
            uninstaller_is_old: || false,
            updates: Updates::default(),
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
        app.window_memory = window_size::SizeMemory::in_app_data();
        app.uninstaller_is_old = updates::uninstaller_is_old;
        app.updates.updater = updates::updater_path();
        updates::sync_registered_version();
        // Genau einmal und vor der Startprüfung lesen: Diese überschreibt update.json gleich.
        let last = aegis_update::status_path().and_then(|path| aegis_update::read_status(&path));
        app.updates.install_failure = updates::install_failure(last.as_ref(), aegis_update::now());
        if let (Some(message), Some(status)) = (&app.updates.install_failure, &last) {
            let text = format!("Update fehlgeschlagen: {message}");
            app.messages.add(&text, Level::Important, status.checked_at());
        }
        // Ein Fehler beim Start der Prüfung ist hier kein Grund zu stören; „Jetzt suchen“ zeigt ihn.
        // Nur wenn die Prüfung wirklich läuft, gibt es den Startbildschirm.
        if app.persisted.check_updates_on_start && app.start_update_check(false).is_ok() {
            app.updates.splash = Some(Splash { shown_at: Instant::now() });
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

    /// Alles, was die Zeit mit sich bringt, vor allem das Sperren. Läuft vor jedem Zeichnen und auch bei
    /// minimiertem Fenster, wenn egui gar nichts zeichnet. `now` kommt von außen, damit Tests Zeit vergehen
    /// lassen können.
    fn advance(&mut self, ctx: &egui::Context, now: Instant) {
        let idle = now.duration_since(self.last_activity);
        self.lock_when_idle(ctx, idle);
        self.expire_gate(ctx, idle);
        self.expire_pin(ctx, now);
        self.draw_while_hidden(ctx);
        self.window_memory.save_when_settled(ctx, now);

        // Nach ein paar Sekunden gleitet jede Meldung aus der Titelleiste in das Symbol daneben.
        if !self.status.text.is_empty() && self.session.is_some() {
            if self.status_leaving(ctx, now) >= ARRIVED {
                self.status.text.clear();
                self.messages.arrive(now);
            } else {
                ctx.request_repaint_after(self.status.until.saturating_duration_since(now));
            }
        }
        self.messages.expire(now);

        if let Some(next) = self.clipboard.tick(now) {
            ctx.request_repaint_after(next);
        }

        self.poll_update_status(ctx, now);
        self.poll_download(ctx, now);
        self.advance_splash(ctx, now);
        self.poll_unlock_tasks(ctx, now);
        self.poll_extra_key(ctx, now);
    }

    /// Zeichnet das Fenster und führt aus, was darin angeklickt wurde.
    fn draw(&mut self, ui: &mut egui::Ui, now: Instant) {
        let ctx = &ui.ctx().clone();
        // Neue Eingaben zählen erst hier, nach `advance`: Nach Minimieren oder Standby kommt der erste
        // Durchlauf oft erst mit einer Eingabe, und die darf eine fällige Sperre nicht aufheben. Ohne
        // Zeichnen liefert egui außerdem immer wieder die Eingaben des letzten Bilds.
        if ctx.input(|i| !i.events.is_empty()) {
            self.last_activity = now;
        }
        self.window_memory.follow(ctx, now);
        // Ein Fenster ohne Windows-Rahmen: eigene Ecken mit Radius 12 und eigene Titelleiste.
        let mark = self
            .mark
            .get_or_insert_with(|| ctx.load_texture("aegis-mark", icons::mark_image(), egui::TextureOptions::LINEAR))
            .id();
        egui::CentralPanel::default().frame(theme::window()).show(ui, |ui| {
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

            let banner = updates::select_banner(self.updates.install_failure.as_deref(), self.updates.status.as_ref());
            let status = self.updates.status.as_ref();
            let (checking, dismissed) = (self.updates.poll.is_some(), self.updates.dismissed);
            let badge = UpdateBadge::new(&banner, checking, status, dismissed, self.updates.download.as_ref());
            // Beim Formular des Sperrbildschirms muss nicht stehen, was das Symbol schon zeigt.
            if !unlocked && badge.says(&self.status.text) {
                self.status.text.clear();
            }
            // Meldungen rechts in der Titelleiste, links neben den Fensterknöpfen. Die des Sperrbildschirms
            // stehen dort beim Formular.
            let text = if unlocked && !self.status.text.is_empty() { self.status.short.as_str() } else { "" };
            let mark_width = if unlocked { MARK_WIDTH } else { 0.0 };
            let notices = Rect::from_min_max(
                egui::pos2(left_end + 16.0, title_rect.top()),
                egui::pos2(title_rect.right() - window_buttons::WIDTH - mark_width - 10.0, title_rect.bottom()),
            );
            let line = StatusLine {
                text,
                error: self.status.error,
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
                self.update_symbol(ui, spot, 0.0, &badge, now);
            }
            let mut banner_action = None;
            match page {
                Page::Splash => banner_action = self.enter_page(ui, |app, ui| app.splash_view(ui)),
                Page::PinSetup => self.enter_page(ui, |app, ui| app.pin_setup_view(ui)),
                Page::Overview(_) | Page::About(_) | Page::Entry => self.main_view(ui, &badge, now),
                Page::RestoreForm | Page::RestoreConfirm => self.enter_page(ui, |app, ui| app.gate_view(ui, now)),
                Page::PinUnlock => self.enter_page(ui, |app, ui| app.pin_unlock_view(ui, now)),
                Page::Unlock => self.enter_page(ui, |app, ui| app.unlock_view(ui, now)),
            }

            if page == Page::Unlock {
                self.show_update_notice(ui, &badge, now);
            } else {
                self.updates.notice = None;
            }
            banner_action = banner_action.or(self.update_card(ctx, &badge, &banner));
            match banner_action {
                Some(BannerAction::Install) => self.install_update(ctx),
                Some(BannerAction::Later) => {
                    self.updates.dismissed = true;
                    self.updates.splash = None;
                }
                Some(BannerAction::Continue) => self.updates.splash = None,
                Some(BannerAction::DismissInstallFailure) => self.updates.install_failure = None,
                None => {}
            }
            // Erst hier: Hat dieser Durchlauf gerade gesperrt, ist auch die Liste sofort weg.
            if self.session.is_some() {
                self.messages_list(ctx, title_rect);
            }
            self.resizing |= window_size::resize_edges(ui, app_rect);
        });
        self.protect_copied_text(ctx);

        // Sonst holt Strg+Z im nächsten Eintrag das Passwort des vorigen zurück.
        if self.editor_was_open && self.editor.is_none() {
            forget_all_text_edits(ctx);
        }
        self.editor_was_open = self.editor.is_some();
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
}

impl eframe::App for AegisApp {
    /// Transparent, damit die runden Fensterecken des Entwurfs sichtbar sind.
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        egui::Rgba::TRANSPARENT.to_array()
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        ignore_foreign_text(input);
        if std::mem::take(&mut self.resizing) {
            window_size::release_mouse(ctx, input);
        }
        self.translate_clipboard_keys(ctx, input);
    }

    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.advance(ctx, Instant::now());
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.draw(ui, Instant::now());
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
        // Erst danach: Die Zwischenablage zu leeren ist wichtiger.
        self.window_memory.save();
    }
}
