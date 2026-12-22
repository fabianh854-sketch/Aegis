//! Der Assistent: Installieren (Willkommen → Lizenz → Optionen → Installation → Fertig)
//! und Deinstallieren (Bestätigen → Entfernen → Fertig), im Design der App.

use std::{
    path::PathBuf,
    process::Command,
    sync::mpsc::{self, Receiver, TryRecvError},
    time::Duration,
};

use aegis_ui::theme;
use aegis_update::APP_EXE;
use eframe::egui::{
    self, Align, Align2, Color32, FontId, Layout, Margin, Rect, RichText, Rounding, Sense, Stroke, UiBuilder,
    ViewportCommand,
};

use crate::{
    install::{self, Existing, Options, Places, Step},
    payload::Payload,
};

const TITLE_BAR_HEIGHT: f32 = 40.0;
/// Wie die aufgeklappte Seitenleiste der App.
const SIDEBAR_WIDTH: f32 = 220.0;
/// Innenabstand des Inhalts wie in der App (links/rechts, oben).
const CONTENT_PADDING: egui::Vec2 = egui::vec2(32.0, 28.0);
/// Knopfzeile: 36 px hoch, 24 px über dem unteren Rand, 16 px Luft zum Inhalt darüber.
const BUTTON_HEIGHT: f32 = 36.0;
const BUTTON_BOTTOM: f32 = 24.0;
const BUTTON_GAP: f32 = 16.0;
const LICENSE: &str = include_str!("../../../LICENSE");
/// Lizenzen der Schriften, die in aegis.exe und im Installer stecken; sie müssen mitgeliefert werden.
const FONT_LICENSES: [(&str, &str); 2] = [
    ("Schriften IBM Plex Sans und IBM Plex Mono", include_str!("../../aegis-app/assets/fonts/OFL-IBMPlex.txt")),
    ("Schrift Source Serif 4", include_str!("../../aegis-app/assets/fonts/OFL-SourceSerif.txt")),
];

/// Was der Installer tun soll.
pub enum Mode {
    Install,
    /// Deinstallieren aus diesem Programmordner.
    Uninstall {
        dir: PathBuf,
    },
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Page {
    Welcome,
    License,
    Options,
    Progress,
    Done,
    UninstallConfirm,
    UninstallProgress,
    UninstallDone,
}

enum Msg {
    Step(Step),
    Finished(Result<(), String>),
}

pub struct Wizard {
    mode: Mode,
    page: Page,
    payload: Result<Payload, String>,
    places: Result<Places, String>,
    existing: Option<Existing>,
    accepted: bool,
    dir_text: String,
    start_menu: bool,
    desktop: bool,
    launch: bool,
    remove_data: bool,
    /// „Durchsuchen…“ wurde geklickt; der Dialog öffnet sich im nächsten `update` (dort gibt es das Fenster).
    browse: bool,
    job: Option<Receiver<Msg>>,
    step: Option<Step>,
    outcome: Option<Result<(), String>>,
    mark: Option<egui::TextureHandle>,
}

impl Wizard {
    pub fn new(mode: Mode, payload: Result<Payload, String>) -> Self {
        let places = Places::current();
        let existing = install::find_existing();
        // Ohne Programmdateien bietet der Assistent nur noch „Schließen“ an.
        let payload =
            payload.and_then(|p| match existing.as_ref().and_then(|e| install::downgrade_problem(e, p.version)) {
                Some(problem) => Err(problem),
                None => Ok(p),
            });
        let dir_text = match (&mode, &existing, &places) {
            (Mode::Uninstall { dir }, _, _) => dir.display().to_string(),
            (_, Some(e), _) => e.dir.display().to_string(),
            (_, None, Ok(p)) => p.default_dir.display().to_string(),
            _ => String::new(),
        };
        let page = match mode {
            Mode::Install => Page::Welcome,
            Mode::Uninstall { .. } => Page::UninstallConfirm,
        };
        Self {
            mode,
            page,
            payload,
            places,
            existing,
            accepted: false,
            dir_text,
            start_menu: true,
            desktop: false,
            launch: true,
            remove_data: false,
            browse: false,
            job: None,
            step: None,
            outcome: None,
            mark: None,
        }
    }

    fn version(&self) -> String {
        match &self.payload {
            Ok(p) => format!("v{}", p.version),
            Err(_) => format!("v{}", env!("CARGO_PKG_VERSION")),
        }
    }

    fn busy(&self) -> bool {
        self.job.is_some()
    }

    /// Startet die Installation im Hintergrund, damit die Fortschrittsanzeige weiterläuft.
    fn start_install(&mut self, ctx: &egui::Context) {
        let (Ok(payload), Ok(places)) = (&self.payload, &self.places) else { return };
        let payload = *payload;
        let places = places.clone();
        let opts =
            Options { dir: PathBuf::from(self.dir_text.trim()), start_menu: self.start_menu, desktop: self.desktop };
        let setup = std::env::current_exe().unwrap_or_default();
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let progress_tx = tx.clone();
            let progress_ctx = ctx.clone();
            let mut progress = move |step| {
                let _ = progress_tx.send(Msg::Step(step));
                progress_ctx.request_repaint();
                // Kurz sichtbar lassen; die Dateien sind klein und sonst flackert die Anzeige nur.
                std::thread::sleep(Duration::from_millis(250));
            };
            let result = install::install(&payload, &opts, &places, &setup, true, &mut progress);
            let _ = tx.send(Msg::Finished(result));
            ctx.request_repaint();
        });
        self.job = Some(rx);
        self.step = None;
        self.outcome = None;
        self.page = Page::Progress;
    }

    fn start_uninstall(&mut self, ctx: &egui::Context) {
        let (Mode::Uninstall { dir }, Ok(places)) = (&self.mode, &self.places) else { return };
        let (dir, places, remove_data) = (dir.clone(), places.clone(), self.remove_data);
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(400));
            let _ = tx.send(Msg::Finished(install::uninstall(&dir, &places, remove_data, true)));
            ctx.request_repaint();
        });
        self.job = Some(rx);
        self.outcome = None;
        self.page = Page::UninstallProgress;
    }

    fn poll_job(&mut self) {
        let Some(rx) = &self.job else { return };
        loop {
            match rx.try_recv() {
                Ok(Msg::Step(step)) => self.step = Some(step),
                Ok(Msg::Finished(result)) => {
                    self.outcome = Some(result);
                    self.job = None;
                    self.page = if self.page == Page::UninstallProgress { Page::UninstallDone } else { Page::Done };
                    return;
                }
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => {
                    self.outcome = Some(Err("Vorgang unerwartet abgebrochen".into()));
                    self.job = None;
                    self.page = if self.page == Page::UninstallProgress { Page::UninstallDone } else { Page::Done };
                    return;
                }
            }
        }
    }

    fn finish(&mut self, ctx: &egui::Context) {
        if self.page == Page::Done && self.launch && matches!(self.outcome, Some(Ok(()))) {
            let dir = PathBuf::from(self.dir_text.trim());
            let _ = Command::new(dir.join(APP_EXE)).current_dir(&dir).spawn();
        }
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }
}

impl eframe::App for Wizard {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        egui::Rgba::TRANSPARENT.to_array()
    }

    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.poll_job();
        if std::mem::take(&mut self.browse) {
            // Modal zum Installer-Fenster; blockiert nur, solange der Dialog offen ist.
            let start = PathBuf::from(self.dir_text.trim());
            let start = start.ancestors().find(|p| p.is_dir()).map(PathBuf::from).unwrap_or_default();
            let picked = rfd::FileDialog::new()
                .set_title("Zielordner für Aegis wählen")
                .set_directory(start)
                .set_parent(frame)
                .pick_folder();
            if let Some(folder) = picked {
                // Wie bei Windows-Installern: in einen eigenen Unterordner „Aegis“ installieren.
                let folder = if folder.file_name().is_some_and(|n| n.eq_ignore_ascii_case("Aegis")) {
                    folder
                } else {
                    folder.join("Aegis")
                };
                self.dir_text = folder.display().to_string();
            }
        }
        if self.busy() {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
        let mark = self
            .mark
            .get_or_insert_with(|| {
                ctx.load_texture(
                    "mark",
                    png(include_bytes!("../../aegis-app/assets/icon/aegis-mark-32.png")),
                    egui::TextureOptions::LINEAR,
                )
            })
            .id();
        let window = egui::Frame::none()
            .fill(theme::PANEL)
            .stroke(Stroke::new(1.0_f32, theme::BORDER))
            .rounding(Rounding::same(12.0));
        egui::CentralPanel::default().frame(window).show(ctx, |ui| {
            let rect = ui.max_rect();
            let title = Rect::from_min_size(rect.min, egui::vec2(rect.width(), TITLE_BAR_HEIGHT));
            title_bar(ui, title, mark, &self.version(), !self.busy());

            let body = Rect::from_min_max(egui::pos2(rect.left(), title.bottom()), rect.max);
            let side = Rect::from_min_size(body.min, egui::vec2(SIDEBAR_WIDTH, body.height()));
            self.sidebar(ui, side);

            // Keine Trennlinien wie in der App: Seitenleiste, Inhalt und Knöpfe trennt nur der Abstand.
            let main = Rect::from_min_max(egui::pos2(side.right(), body.top()), body.max);
            let buttons = Rect::from_min_max(
                egui::pos2(main.left() + CONTENT_PADDING.x, main.bottom() - BUTTON_BOTTOM - BUTTON_HEIGHT),
                egui::pos2(main.right() - CONTENT_PADDING.x, main.bottom() - BUTTON_BOTTOM),
            );
            let content = Rect::from_min_max(
                main.min + CONTENT_PADDING,
                egui::pos2(main.right() - CONTENT_PADDING.x, buttons.top() - BUTTON_GAP),
            );
            let mut content_ui = ui.new_child(UiBuilder::new().max_rect(content).layout(Layout::top_down(Align::Min)));
            // Nie in die Knopfzeile zeichnen, auch wenn eine Seite einmal zu lang wird.
            content_ui.set_clip_rect(content.expand2(egui::vec2(8.0, 4.0)));
            content_ui.spacing_mut().item_spacing.y = 10.0;
            self.page_content(&mut content_ui);
            self.footer(ui, buttons);
        });
    }
}

// ---- Bereiche ------------------------------------------------------------

impl Wizard {
    fn steps(&self) -> (&'static [&'static str], usize) {
        match self.page {
            Page::Welcome => (&INSTALL_STEPS, 0),
            Page::License => (&INSTALL_STEPS, 1),
            Page::Options => (&INSTALL_STEPS, 2),
            Page::Progress => (&INSTALL_STEPS, 3),
            Page::Done => (&INSTALL_STEPS, 4),
            Page::UninstallConfirm => (&UNINSTALL_STEPS, 0),
            Page::UninstallProgress => (&UNINSTALL_STEPS, 1),
            Page::UninstallDone => (&UNINSTALL_STEPS, 2),
        }
    }

    /// Linke Spalte wie die Seitenleiste der App: ohne eigene Fläche und ohne Rand, der aktuelle
    /// Schritt mit runder Auswahlfläche (36 px hoch, Symbol links, Text 14 px).
    fn sidebar(&self, ui: &mut egui::Ui, rect: Rect) {
        // Oben auf Höhe der Seitenüberschrift; das Schild steht schon in der Titelleiste.
        let inner =
            Rect::from_min_max(rect.min + egui::vec2(14.0, CONTENT_PADDING.y), rect.max - egui::vec2(14.0, 20.0));
        let mut ui = ui.new_child(UiBuilder::new().max_rect(inner).layout(Layout::top_down(Align::Min)));
        // Kopf eingerückt wie die Symbole der Schritte darunter.
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(theme::heading("Aegis", 22.0));
                let subtitle =
                    if matches!(self.mode, Mode::Uninstall { .. }) { "Deinstallation" } else { "Installation" };
                ui.label(theme::muted(subtitle, 13.0));
            });
        });
        ui.add_space(24.0);

        ui.spacing_mut().item_spacing.y = 2.0;
        let (steps, current) = self.steps();
        let failed = matches!(self.outcome, Some(Err(_)));
        for (i, name) in steps.iter().enumerate() {
            let (row, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 36.0), Sense::hover());
            let dot = egui::pos2(row.left() + 18.0, row.center().y);
            let done = i < current || (i == current && i + 1 == steps.len() && !failed);
            let painter = ui.painter();
            if i == current {
                painter.rect_filled(row, 8.0, theme::SURFACE_HI);
            }
            let color = if i == current {
                theme::TEXT
            } else if done {
                theme::MUTED
            } else {
                theme::MUTED.gamma_multiply(0.6)
            };
            if done {
                painter.circle_filled(dot, 8.0, theme::ACCENT);
                check_mark(painter, dot, 4.0, theme::ACCENT_TEXT);
            } else if i == current {
                painter.circle_stroke(
                    dot,
                    7.5,
                    Stroke::new(1.5_f32, if failed { theme::DANGER } else { theme::ACCENT }),
                );
                painter.circle_filled(dot, 3.0, if failed { theme::DANGER } else { theme::ACCENT });
            } else {
                painter.circle_stroke(dot, 7.5, Stroke::new(1.0_f32, theme::BORDER));
            }
            painter.text(
                egui::pos2(row.left() + 36.0, row.center().y),
                Align2::LEFT_CENTER,
                *name,
                FontId::proportional(14.0),
                color,
            );
        }
    }

    fn page_content(&mut self, ui: &mut egui::Ui) {
        match self.page {
            Page::Welcome => self.welcome(ui),
            Page::License => self.license(ui),
            Page::Options => self.options(ui),
            Page::Progress => self.progress(ui),
            Page::Done => self.done(ui),
            Page::UninstallConfirm => self.uninstall_confirm(ui),
            Page::UninstallProgress => {
                page_header(ui, "Wird entfernt…", Some("Bitte warten, Aegis wird deinstalliert."));
                progress_bar(ui, 0.6, true);
            }
            Page::UninstallDone => self.uninstall_done(ui),
        }
    }

    fn welcome(&mut self, ui: &mut egui::Ui) {
        if let Err(problem) = &self.payload {
            page_header(ui, "Willkommen", None);
            error_card(ui, problem);
            return;
        }
        let version = self.version();
        let intro = match &self.existing {
            Some(e) if !e.version.is_empty() => format!(
                "Aegis v{} ist bereits installiert. Dieser Assistent aktualisiert auf {version}. \
                 Dein Tresor, deine PIN und deine Einstellungen bleiben erhalten.",
                e.version
            ),
            Some(_) => format!("Aegis ist bereits installiert. Dieser Assistent aktualisiert auf {version}."),
            None => format!("Dieser Assistent installiert Aegis {version} auf diesem Computer."),
        };
        page_header(ui, "Willkommen", Some(&intro));
        for (title, text) in [
            ("Lokal", "Dein Tresor bleibt auf diesem Gerät – kein Konto, keine Cloud."),
            ("Verschlüsselt", "Argon2id und XChaCha20-Poly1305 schützen jeden Eintrag."),
            ("Aktuell", "Neue Versionen werden geprüft, signiert geladen und per Klick installiert."),
        ] {
            // Punkt links, Titel und Text darunter umbrechend, damit nichts über den Rand läuft.
            ui.horizontal_top(|ui| {
                let (dot, _) = ui.allocate_exact_size(egui::vec2(14.0, 20.0), Sense::hover());
                ui.painter().circle_filled(dot.center(), 3.0, theme::ACCENT);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.set_max_width(ui.available_width());
                    ui.label(theme::medium(title, 14.0));
                    ui.label(theme::muted(text, 14.0));
                });
            });
            ui.add_space(4.0);
        }
        ui.add_space(6.0);
        ui.label(theme::muted("Klicke auf „Weiter“, um fortzufahren.", 13.0));
    }

    fn license(&mut self, ui: &mut egui::Ui) {
        page_header(
            ui,
            "Lizenz",
            Some("Bitte lies die Lizenzbedingungen. Aegis ist freie Software unter der Apache-Lizenz 2.0."),
        );
        // Platz unten für das Kontrollkästchen (24 px) und den Abstand davor.
        let card_height = (ui.available_height() - 44.0).max(80.0);
        // Rechts 28 px Innenabstand: die Scroll-Spur (16 px) liegt so innerhalb der Karte.
        theme::card().inner_margin(Margin { left: 16.0, right: 28.0, top: 12.0, bottom: 12.0 }).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_height(card_height - 24.0);
            theme::scroll_area(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                for paragraph in reflow(LICENSE) {
                    ui.label(RichText::new(paragraph).size(12.5).color(theme::MUTED));
                }
                for (fonts, license) in FONT_LICENSES {
                    ui.add_space(8.0);
                    ui.label(theme::medium(fonts, 13.0));
                    for paragraph in reflow(license) {
                        ui.label(RichText::new(paragraph).size(12.5).color(theme::MUTED));
                    }
                }
            });
        });
        ui.add_space(12.0);
        checkbox(ui, &mut self.accepted, "Ich akzeptiere die Lizenzbedingungen", None);
    }

    fn options(&mut self, ui: &mut egui::Ui) {
        page_header(ui, "Optionen", Some("Zielordner und Verknüpfungen festlegen."));
        ui.label(theme::medium("Zielordner", 13.5));
        ui.add_space(2.0);
        let fixed = self.existing.is_some();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let button_width = 116.0;
            // `desired_width` meint die Textbreite; der Innenabstand des Felds (2 × 14 px) kommt dazu.
            let field_margin = 2.0 * 14.0;
            let field = theme::input(&mut self.dir_text)
                .font(FontId::monospace(13.0))
                .desired_width(ui.available_width() - button_width - 8.0 - field_margin);
            let field = ui.add_enabled(!fixed, field);
            let browse =
                theme::secondary_button("Durchsuchen…").min_size(egui::vec2(button_width, field.rect.height()));
            if ui.add_enabled(!fixed, browse).clicked() {
                self.browse = true;
            }
        });
        let size =
            self.payload.as_ref().map(|p| format!("{:.1} MB", f64::from(p.size_kib()) / 1024.0).replace('.', ","));
        let hint = match (fixed, size) {
            (true, _) => "Aegis wird im bisherigen Ordner aktualisiert.".to_string(),
            (false, Ok(size)) => format!("Nur für dein Benutzerkonto, ohne Administratorrechte · benötigt {size}"),
            (false, Err(_)) => "Nur für dein Benutzerkonto, ohne Administratorrechte".to_string(),
        };
        ui.label(theme::muted(hint, 12.5));
        ui.add_space(18.0);
        ui.label(theme::medium("Verknüpfungen", 13.5));
        ui.add_space(4.0);
        checkbox(ui, &mut self.start_menu, "Im Startmenü", None);
        checkbox(ui, &mut self.desktop, "Auf dem Desktop", None);
    }

    fn progress(&mut self, ui: &mut egui::Ui) {
        page_header(ui, "Wird installiert…", Some("Bitte warten, Aegis wird eingerichtet."));
        let done = self.step.map_or(0, |s| s as usize + 1);
        progress_bar(ui, done as f32 / 3.0, true);
        ui.add_space(16.0);
        for (step, text) in [
            (Step::Files, "Programmdateien kopieren"),
            (Step::Shortcuts, "Verknüpfungen anlegen"),
            (Step::Register, "Unter „Apps“ eintragen"),
        ] {
            step_line(
                ui,
                text,
                self.step.map_or(StepState::Pending, |s| match s.cmp(&step) {
                    std::cmp::Ordering::Less => StepState::Pending,
                    std::cmp::Ordering::Equal => StepState::Running,
                    std::cmp::Ordering::Greater => StepState::Done,
                }),
            );
        }
    }

    fn done(&mut self, ui: &mut egui::Ui) {
        match &self.outcome {
            Some(Ok(())) => {
                let text = format!(
                    "Aegis {} ist installiert. Du findest es {}.",
                    self.version(),
                    match (self.start_menu, self.desktop) {
                        (true, true) => "im Startmenü und auf dem Desktop",
                        (true, false) => "im Startmenü",
                        (false, true) => "auf dem Desktop",
                        (false, false) => "im Zielordner",
                    }
                );
                page_header(ui, "Fertig", Some(&text));
                checkbox(ui, &mut self.launch, "Aegis jetzt starten", None);
            }
            Some(Err(problem)) => {
                page_header(
                    ui,
                    "Installation fehlgeschlagen",
                    Some("Es wurde nichts verändert, was du verlieren könntest."),
                );
                error_card(ui, problem);
                ui.add_space(8.0);
                ui.label(theme::muted("Mit „Zurück“ kannst du es erneut versuchen.", 13.0));
            }
            None => {}
        }
    }

    fn uninstall_confirm(&mut self, ui: &mut egui::Ui) {
        let name = self.existing.as_ref().map(|e| format!("Aegis v{}", e.version)).unwrap_or_else(|| "Aegis".into());
        let text = format!("Entfernt {name} samt Verknüpfungen und Eintrag unter „Apps“.");
        page_header(ui, "Aegis deinstallieren", Some(&text));
        ui.label(theme::medium("Programmordner", 13.5));
        ui.add_space(2.0);
        egui::Frame::none()
            .fill(theme::SURFACE)
            .stroke(Stroke::new(1.0_f32, theme::BORDER))
            .rounding(Rounding::same(8.0))
            .inner_margin(Margin::symmetric(14.0, 10.0))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(&self.dir_text).font(FontId::monospace(12.5)));
            });
        ui.add_space(16.0);
        checkbox(
            ui,
            &mut self.remove_data,
            "Auch meinen Tresor und die Einstellungen löschen",
            Some("Ohne Häkchen bleibt der Tresor für eine spätere Installation erhalten."),
        );
        if self.remove_data {
            ui.add_space(6.0);
            error_card(ui, "Alle gespeicherten Passwörter werden unwiderruflich gelöscht.");
        }
    }

    fn uninstall_done(&mut self, ui: &mut egui::Ui) {
        match &self.outcome {
            Some(Ok(())) => {
                let text = if self.remove_data {
                    "Aegis, dein Tresor und die Einstellungen wurden entfernt."
                } else {
                    "Aegis wurde entfernt. Dein Tresor liegt weiterhin unter %APPDATA%\\Aegis."
                };
                page_header(ui, "Entfernt", Some(text));
            }
            Some(Err(problem)) => {
                page_header(ui, "Deinstallation fehlgeschlagen", None);
                error_card(ui, problem);
            }
            None => {}
        }
    }

    /// Knopfzeile unten rechts, bündig mit dem Inhalt, wie bei Windows-Installern: „Zurück“,
    /// Hauptaktion und mit etwas Abstand „Abbrechen“. Alle Knöpfe gleich hoch und mindestens gleich breit.
    fn footer(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let mut bar = ui.new_child(UiBuilder::new().max_rect(rect).layout(Layout::right_to_left(Align::Center)));
        bar.spacing_mut().item_spacing.x = 8.0;
        let ctx = bar.ctx().clone();
        let ui = &mut bar;
        let size = egui::vec2(104.0, 36.0);
        let primary = |text: &str| theme::accent_button(text).min_size(size);
        let secondary = |text: &str| theme::secondary_button(text).min_size(size);

        let payload_ok = self.payload.is_ok() && self.places.is_ok();
        let failed = matches!(self.outcome, Some(Err(_)));
        // Von rechts nach links: zuerst „Abbrechen“, dann Abstand, dann Hauptaktion, dann „Zurück“.
        let cancel = |ui: &mut egui::Ui, ctx: &egui::Context| {
            if ui.add(secondary("Abbrechen")).clicked() {
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            ui.add_space(8.0);
        };
        match self.page {
            Page::Welcome => {
                if payload_ok {
                    cancel(ui, &ctx);
                    if ui.add(primary("Weiter")).clicked() {
                        self.page = Page::License;
                    }
                } else if ui.add(primary("Schließen")).clicked() {
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
            }
            Page::License => {
                cancel(ui, &ctx);
                if ui.add_enabled(self.accepted, primary("Weiter")).clicked() {
                    self.page = Page::Options;
                }
                if ui.add(secondary("Zurück")).clicked() {
                    self.page = Page::Welcome;
                }
            }
            Page::Options => {
                cancel(ui, &ctx);
                let label = if self.existing.is_some() { "Aktualisieren" } else { "Installieren" };
                if ui.add_enabled(!self.dir_text.trim().is_empty(), primary(label)).clicked() {
                    self.start_install(&ctx);
                }
                if ui.add(secondary("Zurück")).clicked() {
                    self.page = Page::License;
                }
            }
            Page::Progress | Page::UninstallProgress => {
                // Während der Arbeit nichts anklickbar; ein ausgegrauter Knopf hält die Leiste ruhig.
                ui.add_enabled(false, secondary("Abbrechen"));
            }
            Page::Done if failed => {
                if ui.add(secondary("Schließen")).clicked() {
                    self.finish(&ctx);
                }
                ui.add_space(8.0);
                if ui.add(primary("Zurück")).clicked() {
                    self.outcome = None;
                    self.page = Page::Options;
                }
            }
            Page::Done => {
                if ui.add(primary("Fertigstellen")).clicked() {
                    self.finish(&ctx);
                }
            }
            Page::UninstallConfirm => {
                cancel(ui, &ctx);
                let (label, fill) = if self.remove_data {
                    ("Alles löschen", theme::DANGER)
                } else {
                    ("Deinstallieren", theme::ACCENT)
                };
                let button = egui::Button::new(theme::medium(label, 14.0).color(theme::ACCENT_TEXT))
                    .fill(fill)
                    .stroke(Stroke::NONE)
                    .min_size(size);
                if ui.add_enabled(self.places.is_ok(), button).clicked() {
                    self.start_uninstall(&ctx);
                }
            }
            Page::UninstallDone if failed => {
                if ui.add(secondary("Schließen")).clicked() {
                    self.finish(&ctx);
                }
                ui.add_space(8.0);
                // Typisch: Aegis lief noch. Nach dem Schließen von Aegis direkt noch einmal.
                if ui.add(primary("Erneut versuchen")).clicked() {
                    self.outcome = None;
                    self.page = Page::UninstallConfirm;
                }
            }
            Page::UninstallDone => {
                if ui.add(primary("Schließen")).clicked() {
                    self.finish(&ctx);
                }
            }
        }
    }
}

const INSTALL_STEPS: [&str; 5] = ["Willkommen", "Lizenz", "Optionen", "Installation", "Fertig"];
const UNINSTALL_STEPS: [&str; 3] = ["Bestätigen", "Entfernen", "Fertig"];

// ---- Bausteine -----------------------------------------------------------

fn png(bytes: &[u8]) -> egui::ColorImage {
    let icon = eframe::icon_data::from_png_bytes(bytes).expect("eingebettetes PNG ist gültig");
    egui::ColorImage::from_rgba_unmultiplied([icon.width as usize, icon.height as usize], &icon.rgba)
}

/// Titelleiste: Schild, „Aegis Setup“ und Version links, Minimieren und Schließen rechts.
fn title_bar(ui: &mut egui::Ui, rect: Rect, mark: egui::TextureId, version: &str, closable: bool) {
    let drag = ui.interact(rect, egui::Id::new("title_bar"), Sense::click_and_drag());
    if drag.drag_started_by(egui::PointerButton::Primary) {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    }
    let close_rect = Rect::from_min_size(egui::pos2(rect.right() - 46.0, rect.top()), egui::vec2(46.0, rect.height()));
    let min_rect = close_rect.translate(egui::vec2(-46.0, 0.0));
    let close = ui.interact(close_rect, egui::Id::new("close"), Sense::click());
    let minimize = ui.interact(min_rect, egui::Id::new("minimize"), Sense::click());

    let painter = ui.painter();
    let logo = Rect::from_min_size(egui::pos2(rect.left() + 13.0, rect.center().y - 8.0), egui::vec2(16.0, 16.0));
    painter.image(mark, logo, Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
    let name = painter.text(
        egui::pos2(logo.right() + 8.0, rect.center().y),
        Align2::LEFT_CENTER,
        "Aegis Setup",
        FontId::proportional(12.0),
        theme::MUTED,
    );
    painter.text(
        egui::pos2(name.right() + 6.0, rect.center().y + 0.5),
        Align2::LEFT_CENTER,
        version,
        FontId::monospace(11.0),
        theme::MUTED.gamma_multiply(0.6),
    );
    if minimize.hovered() {
        painter.rect_filled(min_rect, 0.0, theme::SURFACE_HI);
    }
    if close.hovered() && closable {
        painter.rect_filled(close_rect, Rounding { ne: 12.0, ..Rounding::ZERO }, theme::DANGER.gamma_multiply(0.35));
    }
    let line = Stroke::new(1.0_f32, if closable { theme::TEXT } else { theme::BORDER });
    let c = min_rect.center();
    painter.line_segment([c - egui::vec2(5.0, 0.0), c + egui::vec2(5.0, 0.0)], Stroke::new(1.0_f32, theme::TEXT));
    let c = close_rect.center();
    painter.line_segment([c + egui::vec2(-6.0, -6.0), c + egui::vec2(6.0, 6.0)], line);
    painter.line_segment([c + egui::vec2(-6.0, 6.0), c + egui::vec2(6.0, -6.0)], line);

    if minimize.clicked() {
        ui.ctx().send_viewport_cmd(ViewportCommand::Minimized(true));
    }
    if close.clicked() && closable {
        ui.ctx().send_viewport_cmd(ViewportCommand::Close);
    }
}

fn check_mark(painter: &egui::Painter, c: egui::Pos2, size: f32, color: Color32) {
    let stroke = Stroke::new(1.6_f32, color);
    painter.line_segment([c + egui::vec2(-size * 0.9, 0.0), c + egui::vec2(-size * 0.2, size * 0.7)], stroke);
    painter.line_segment([c + egui::vec2(-size * 0.2, size * 0.7), c + egui::vec2(size, -size * 0.7)], stroke);
}

/// Fortschrittsbalken 6 px, Akzentgrün; `moving` lässt einen hellen Glanz darüber laufen.
fn progress_bar(ui: &mut egui::Ui, fraction: f32, moving: bool) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 6.0), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 3.0, theme::BORDER);
    let filled =
        Rect::from_min_max(rect.min, egui::pos2(rect.left() + rect.width() * fraction.clamp(0.0, 1.0), rect.bottom()));
    painter.rect_filled(filled, 3.0, theme::ACCENT);
    if moving && fraction < 1.0 {
        let t = (ui.input(|i| i.time) * 0.8).fract() as f32;
        let x = filled.left() + filled.width() * t;
        let glow =
            Rect::from_center_size(egui::pos2(x, rect.center().y), egui::vec2(40.0, rect.height())).intersect(filled);
        painter.rect_filled(glow, 3.0, Color32::from_white_alpha(40));
        ui.ctx().request_repaint();
    }
}

#[derive(Clone, Copy)]
enum StepState {
    Pending,
    Running,
    Done,
}

fn step_line(ui: &mut egui::Ui, text: &str, state: StepState) {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(18.0, 22.0), Sense::hover());
        let c = rect.center();
        match state {
            StepState::Done => {
                ui.painter().circle_filled(c, 8.0, theme::ACCENT);
                check_mark(ui.painter(), c, 4.0, theme::ACCENT_TEXT);
            }
            StepState::Running => {
                egui::Spinner::new()
                    .size(14.0)
                    .color(theme::ACCENT)
                    .paint_at(ui, Rect::from_center_size(c, egui::vec2(14.0, 14.0)));
            }
            StepState::Pending => {
                ui.painter().circle_stroke(c, 7.5, Stroke::new(1.0_f32, theme::BORDER));
            }
        }
        let color = if matches!(state, StepState::Pending) { theme::MUTED } else { theme::TEXT };
        ui.label(RichText::new(text).size(14.0).color(color));
    });
}

fn error_card(ui: &mut egui::Ui, text: &str) {
    egui::Frame::none()
        .fill(theme::DANGER.gamma_multiply(0.12))
        .stroke(Stroke::new(1.0_f32, theme::DANGER.gamma_multiply(0.5)))
        .rounding(Rounding::same(10.0))
        .inner_margin(Margin::symmetric(14.0, 12.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(text).size(14.0).color(theme::DANGER));
        });
}

/// Überschrift jeder Seite, darunter optional ein erklärender Satz; danach immer derselbe Abstand.
fn page_header(ui: &mut egui::Ui, title: &str, subtitle: Option<&str>) {
    ui.label(theme::heading(title, 28.0));
    if let Some(subtitle) = subtitle {
        ui.add_space(2.0);
        ui.label(RichText::new(subtitle).size(14.5).color(theme::MUTED));
    }
    ui.add_space(14.0);
}

/// Kontrollkästchen wie in Windows-Installern: 18 px Kästchen, Text direkt daneben, die ganze
/// Zeile ist anklickbar. Optionaler Hinweis darunter, eingerückt unter den Text.
fn checkbox(ui: &mut egui::Ui, value: &mut bool, label: &str, hint: Option<&str>) {
    let response = ui
        .horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let (rect, mut response) = ui.allocate_exact_size(egui::vec2(18.0, 22.0), Sense::click());
            let text = ui
                .vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.set_max_width(ui.available_width());
                    let mut r = ui.add(egui::Label::new(RichText::new(label).size(14.5)).sense(Sense::click()));
                    if let Some(hint) = hint {
                        r = r.union(ui.add(egui::Label::new(theme::muted(hint, 12.5)).sense(Sense::click())));
                    }
                    r
                })
                .inner;
            response = response.union(text);
            let box_rect = Rect::from_center_size(rect.center(), egui::vec2(18.0, 18.0));
            let hovered = response.hovered();
            let painter = ui.painter();
            if *value {
                painter.rect_filled(box_rect, 4.0, theme::ACCENT);
                check_mark(painter, box_rect.center(), 4.5, theme::ACCENT_TEXT);
            } else {
                painter.rect_filled(box_rect, 4.0, theme::SURFACE);
                painter.rect_stroke(
                    box_rect,
                    4.0,
                    Stroke::new(1.0_f32, if hovered { theme::MUTED } else { theme::BORDER }),
                );
            }
            response
        })
        .inner;
    if response.clicked() {
        *value = !*value;
    }
    ui.add_space(6.0);
}

/// Fügt hart umbrochene Absätze (wie in LICENSE) zu fließendem Text zusammen, damit die Karte
/// selbst umbrechen kann. Der zentrierte Titelblock am Anfang bleibt zeilenweise.
fn reflow(text: &str) -> Vec<String> {
    text.replace("\r\n", "\n")
        .split("\n\n")
        .map(|block| block.trim_matches('\n'))
        .filter(|block| !block.trim().is_empty())
        .map(|block| {
            let centered = block.lines().next().is_some_and(|l| l.len() - l.trim_start().len() >= 10);
            let lines = block.lines().map(str::trim).filter(|l| !l.is_empty());
            if centered {
                lines.collect::<Vec<_>>().join("\n")
            } else {
                lines.collect::<Vec<_>>().join(" ")
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reflow_joins_paragraph_lines_and_keeps_title_block() {
        let text = "            Apache License\n            Version 2.0\n\n   1. Definitions.\n\n   \"License\" shall mean\n   the terms.\n";
        assert_eq!(
            reflow(text),
            vec!["Apache License\nVersion 2.0", "1. Definitions.", "\"License\" shall mean the terms."]
        );
    }

    #[test]
    fn license_reflows_into_paragraphs() {
        let paragraphs = reflow(LICENSE);
        assert!(paragraphs.len() > 20);
        assert!(paragraphs.iter().all(|p| !p.contains("\n\n")));
    }
}
