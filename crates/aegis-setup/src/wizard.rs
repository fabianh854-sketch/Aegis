//! Der Assistent: Installieren (Willkommen → Lizenz → Optionen → Installation → Fertig)
//! und Deinstallieren (Bestätigen → Entfernen → Fertig), im Design der App.

use std::{
    path::PathBuf,
    process::Command,
    sync::mpsc::{self, Receiver, TryRecvError},
    time::Duration,
};

use eframe::egui::{
    self, Align, Align2, Color32, FontId, Layout, Margin, Rect, RichText, Rounding, Sense, Stroke, UiBuilder,
    ViewportCommand,
};

use crate::{
    install::{self, Existing, Options, Places, Step},
    payload::Payload,
    theme,
};

const TITLE_BAR_HEIGHT: f32 = 40.0;
const SIDEBAR_WIDTH: f32 = 210.0;
const FOOTER_HEIGHT: f32 = 64.0;
const LICENSE: &str = include_str!("../../../LICENSE");

/// Was der Installer tun soll.
pub enum Mode {
    Install,
    /// Deinstallieren aus diesem Programmordner.
    Uninstall { dir: PathBuf },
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
    job: Option<Receiver<Msg>>,
    step: Option<Step>,
    outcome: Option<Result<(), String>>,
    mark: Option<egui::TextureHandle>,
    logo: Option<egui::TextureHandle>,
}

impl Wizard {
    pub fn new(mode: Mode, payload: Result<Payload, String>) -> Self {
        let places = Places::current();
        let existing = install::find_existing();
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
            job: None,
            step: None,
            outcome: None,
            mark: None,
            logo: None,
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
        let opts = Options { dir: PathBuf::from(self.dir_text.trim()), start_menu: self.start_menu, desktop: self.desktop };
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
            let _ = Command::new(dir.join("aegis.exe")).current_dir(&dir).spawn();
        }
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }
}

impl eframe::App for Wizard {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        egui::Rgba::TRANSPARENT.to_array()
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_job();
        if self.busy() {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
        let mark = self
            .mark
            .get_or_insert_with(|| ctx.load_texture("mark", png(include_bytes!("../../aegis-app/assets/icon/aegis-mark-32.png")), egui::TextureOptions::LINEAR))
            .id();
        let logo = self
            .logo
            .get_or_insert_with(|| ctx.load_texture("logo", png(include_bytes!("../../aegis-app/assets/icon/aegis-256.png")), egui::TextureOptions::LINEAR))
            .id();

        let window = egui::Frame::none().fill(theme::PANEL).stroke(Stroke::new(1.0, theme::BORDER)).rounding(Rounding::same(12.0));
        egui::CentralPanel::default().frame(window).show(ctx, |ui| {
            let rect = ui.max_rect();
            let title = Rect::from_min_size(rect.min, egui::vec2(rect.width(), TITLE_BAR_HEIGHT));
            title_bar(ui, title, mark, &self.version(), !self.busy());

            let body = Rect::from_min_max(egui::pos2(rect.left(), title.bottom()), rect.max);
            let side = Rect::from_min_size(body.min, egui::vec2(SIDEBAR_WIDTH, body.height()));
            self.sidebar(ui, side, logo);

            let main = Rect::from_min_max(egui::pos2(side.right(), body.top()), body.max);
            let footer = Rect::from_min_max(egui::pos2(main.left(), main.bottom() - FOOTER_HEIGHT), main.max);
            let content = Rect::from_min_max(main.min, egui::pos2(main.right(), footer.top())).shrink2(egui::vec2(32.0, 24.0));
            let mut content_ui = ui.new_child(UiBuilder::new().max_rect(content).layout(Layout::top_down(Align::Min)));
            content_ui.spacing_mut().item_spacing.y = 10.0;
            self.page_content(&mut content_ui);
            self.footer(ui, footer);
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

    /// Linke Spalte: Schild, Name und die Schritte mit Markierung.
    fn sidebar(&self, ui: &mut egui::Ui, rect: Rect, logo: egui::TextureId) {
        ui.painter().rect_filled(rect, Rounding { sw: 12.0, ..Rounding::ZERO }, theme::SURFACE);
        ui.painter().vline(rect.right(), rect.y_range(), Stroke::new(1.0, theme::BORDER));
        let mut ui = ui.new_child(UiBuilder::new().max_rect(rect.shrink2(egui::vec2(24.0, 28.0))).layout(Layout::top_down(Align::Min)));
        ui.add(egui::Image::new((logo, egui::vec2(56.0, 56.0))));
        ui.add_space(10.0);
        ui.label(theme::heading("Aegis", 22.0));
        let subtitle = if matches!(self.mode, Mode::Uninstall { .. }) { "Deinstallation" } else { "Installation" };
        ui.label(theme::muted(subtitle, 13.0));
        ui.add_space(28.0);

        let (steps, current) = self.steps();
        let failed = matches!(self.outcome, Some(Err(_)));
        for (i, name) in steps.iter().enumerate() {
            let (row, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 30.0), Sense::hover());
            let dot = egui::pos2(row.left() + 8.0, row.center().y);
            let done = i < current || (i == current && i + 1 == steps.len() && !failed);
            let painter = ui.painter();
            let color = if i == current { theme::TEXT } else if done { theme::MUTED } else { theme::MUTED.gamma_multiply(0.6) };
            if done {
                painter.circle_filled(dot, 8.0, theme::ACCENT);
                check_mark(painter, dot, 4.0, theme::ACCENT_TEXT);
            } else if i == current {
                painter.circle_stroke(dot, 7.5, Stroke::new(1.5, if failed { theme::DANGER } else { theme::ACCENT }));
                painter.circle_filled(dot, 3.0, if failed { theme::DANGER } else { theme::ACCENT });
            } else {
                painter.circle_stroke(dot, 7.5, Stroke::new(1.0, theme::BORDER));
            }
            painter.text(egui::pos2(row.left() + 26.0, row.center().y), Align2::LEFT_CENTER, *name, FontId::proportional(14.0), color);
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
                ui.label(theme::heading("Wird entfernt…", 28.0));
                ui.add_space(8.0);
                progress_bar(ui, 0.6, true);
            }
            Page::UninstallDone => self.uninstall_done(ui),
        }
    }

    fn welcome(&mut self, ui: &mut egui::Ui) {
        ui.label(theme::heading("Willkommen", 28.0));
        if let Err(problem) = &self.payload {
            ui.add_space(6.0);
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
        ui.label(RichText::new(intro).size(15.0).color(theme::MUTED));
        ui.add_space(10.0);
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
        }
        ui.add_space(10.0);
        ui.label(theme::muted("Es werden keine Administratorrechte benötigt.", 13.0));
    }

    fn license(&mut self, ui: &mut egui::Ui) {
        ui.label(theme::heading("Lizenz", 28.0));
        ui.label(theme::muted("Aegis ist freie Software unter der Apache-Lizenz 2.0.", 14.0));
        let height = (ui.available_height() - 44.0).max(80.0);
        theme::card().inner_margin(Margin::same(12.0)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_height(height - 26.0);
            theme::scroll_area(ui, |ui| {
                ui.label(RichText::new(LICENSE).font(FontId::monospace(11.5)).color(theme::MUTED));
            });
        });
        switch_row(ui, "Ich akzeptiere die Lizenzbedingungen", None, &mut self.accepted);
    }

    fn options(&mut self, ui: &mut egui::Ui) {
        ui.label(theme::heading("Optionen", 28.0));
        ui.add_space(2.0);
        ui.label(theme::muted("Zielordner", 13.0));
        let fixed = self.existing.is_some();
        ui.add_enabled(!fixed, theme::input(&mut self.dir_text).font(FontId::monospace(13.0)));
        let hint = if fixed {
            "Aegis wird im bisherigen Ordner aktualisiert."
        } else {
            "Nur für dein Benutzerkonto, ohne Administratorrechte. So kann Aegis sich selbst aktualisieren."
        };
        ui.label(theme::muted(hint, 12.5));
        ui.add_space(6.0);
        ui.spacing_mut().item_spacing.y = 0.0;
        switch_row(ui, "Verknüpfung im Startmenü", None, &mut self.start_menu);
        switch_row(ui, "Verknüpfung auf dem Desktop", None, &mut self.desktop);
        ui.add_space(10.0);
        if let Ok(p) = &self.payload {
            let mb = f64::from(p.size_kib()) / 1024.0;
            ui.label(theme::muted(format!("Benötigter Speicherplatz: {mb:.1} MB").replace('.', ","), 13.0));
        }
    }

    fn progress(&mut self, ui: &mut egui::Ui) {
        ui.label(theme::heading("Wird installiert…", 28.0));
        ui.add_space(8.0);
        let done = self.step.map_or(0, |s| s as usize + 1);
        progress_bar(ui, done as f32 / 3.0, true);
        ui.add_space(12.0);
        for (step, text) in [
            (Step::Files, "Programmdateien kopieren"),
            (Step::Shortcuts, "Verknüpfungen anlegen"),
            (Step::Register, "Unter „Apps“ eintragen"),
        ] {
            step_line(ui, text, self.step.map_or(StepState::Pending, |s| match s.cmp(&step) {
                std::cmp::Ordering::Less => StepState::Pending,
                std::cmp::Ordering::Equal => StepState::Running,
                std::cmp::Ordering::Greater => StepState::Done,
            }));
        }
    }

    fn done(&mut self, ui: &mut egui::Ui) {
        match &self.outcome {
            Some(Ok(())) => {
                ui.label(theme::heading("Fertig", 28.0));
                let text = format!(
                    "Aegis {} ist installiert. Du findest es im Startmenü{}.",
                    self.version(),
                    if self.desktop { " und auf dem Desktop" } else { "" }
                );
                ui.label(RichText::new(text).size(15.0).color(theme::MUTED));
                ui.add_space(14.0);
                ui.spacing_mut().item_spacing.y = 0.0;
                switch_row(ui, "Aegis jetzt starten", None, &mut self.launch);
            }
            Some(Err(problem)) => {
                ui.label(theme::heading("Installation fehlgeschlagen", 28.0));
                error_card(ui, problem);
                ui.label(theme::muted("Mit „Zurück“ kannst du es erneut versuchen.", 13.0));
            }
            None => {}
        }
    }

    fn uninstall_confirm(&mut self, ui: &mut egui::Ui) {
        ui.label(theme::heading("Aegis deinstallieren", 28.0));
        let version = self.existing.as_ref().map(|e| format!("Aegis v{}", e.version)).unwrap_or_else(|| "Aegis".into());
        ui.label(
            RichText::new(format!("{version} wird aus diesem Ordner entfernt, mit Verknüpfungen und dem Eintrag unter „Apps“:"))
                .size(15.0)
                .color(theme::MUTED),
        );
        ui.label(RichText::new(&self.dir_text).font(FontId::monospace(13.0)));
        ui.add_space(10.0);
        ui.spacing_mut().item_spacing.y = 0.0;
        switch_row(
            ui,
            "Auch meinen Tresor und die Einstellungen löschen",
            Some("Standard: Tresor bleibt erhalten und wird bei einer neuen Installation wieder geöffnet"),
            &mut self.remove_data,
        );
        if self.remove_data {
            ui.add_space(8.0);
            error_card(ui, "Alle gespeicherten Passwörter werden unwiderruflich gelöscht. Das lässt sich nicht rückgängig machen.");
        }
    }

    fn uninstall_done(&mut self, ui: &mut egui::Ui) {
        match &self.outcome {
            Some(Ok(())) => {
                ui.label(theme::heading("Entfernt", 28.0));
                let text = if self.remove_data {
                    "Aegis, dein Tresor und die Einstellungen wurden entfernt."
                } else {
                    "Aegis wurde entfernt. Dein Tresor liegt weiterhin unter %APPDATA%\\Aegis."
                };
                ui.label(RichText::new(text).size(15.0).color(theme::MUTED));
            }
            Some(Err(problem)) => {
                ui.label(theme::heading("Deinstallation fehlgeschlagen", 28.0));
                error_card(ui, problem);
            }
            None => {}
        }
    }

    /// Untere Leiste: links „Abbrechen“, rechts „Zurück“ und die Hauptaktion.
    fn footer(&mut self, ui: &mut egui::Ui, rect: Rect) {
        ui.painter().hline(rect.x_range(), rect.top(), Stroke::new(1.0, theme::BORDER));
        let inner = rect.shrink2(egui::vec2(24.0, 0.0));
        let mut bar = ui.new_child(UiBuilder::new().max_rect(inner).layout(Layout::left_to_right(Align::Center)));
        let ctx = bar.ctx().clone();
        let busy = self.busy();
        let finished = matches!(self.page, Page::Done | Page::UninstallDone);
        if !busy && !finished && bar.add(theme::link_button("Abbrechen", theme::MUTED, 14.0)).clicked() {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }

        bar.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let payload_ok = self.payload.is_ok() && self.places.is_ok();
            let failed = matches!(self.outcome, Some(Err(_)));
            match self.page {
                Page::Welcome => {
                    if payload_ok {
                        if ui.add(theme::accent_button("Weiter")).clicked() {
                            self.page = Page::License;
                        }
                    } else if ui.add(theme::secondary_button("Schließen")).clicked() {
                        ctx.send_viewport_cmd(ViewportCommand::Close);
                    }
                }
                Page::License => {
                    if ui.add_enabled(self.accepted, theme::accent_button("Weiter")).clicked() {
                        self.page = Page::Options;
                    }
                    if ui.add(theme::secondary_button("Zurück")).clicked() {
                        self.page = Page::Welcome;
                    }
                }
                Page::Options => {
                    let label = if self.existing.is_some() { "Aktualisieren" } else { "Installieren" };
                    let ready = !self.dir_text.trim().is_empty();
                    if ui.add_enabled(ready, theme::accent_button(label)).clicked() {
                        self.start_install(&ctx);
                    }
                    if ui.add(theme::secondary_button("Zurück")).clicked() {
                        self.page = Page::License;
                    }
                }
                Page::Progress | Page::UninstallProgress => {}
                Page::Done => {
                    let label = if failed { "Schließen" } else { "Fertigstellen" };
                    if ui.add(theme::accent_button(label)).clicked() {
                        self.finish(&ctx);
                    }
                    if failed && ui.add(theme::secondary_button("Zurück")).clicked() {
                        self.outcome = None;
                        self.page = Page::Options;
                    }
                }
                Page::UninstallConfirm => {
                    let (label, fill) = if self.remove_data {
                        ("Alles löschen", theme::DANGER)
                    } else {
                        ("Deinstallieren", theme::ACCENT)
                    };
                    let button = egui::Button::new(theme::medium(label, 14.0).color(theme::ACCENT_TEXT))
                        .fill(fill)
                        .stroke(Stroke::NONE)
                        .min_size(egui::vec2(0.0, 36.0));
                    if ui.add_enabled(self.places.is_ok(), button).clicked() {
                        self.start_uninstall(&ctx);
                    }
                }
                Page::UninstallDone => {
                    if ui.add(theme::accent_button("Schließen")).clicked() {
                        self.finish(&ctx);
                    }
                    // Typisch: Aegis lief noch. Nach dem Schließen von Aegis direkt noch einmal.
                    if failed && ui.add(theme::secondary_button("Erneut versuchen")).clicked() {
                        self.outcome = None;
                        self.page = Page::UninstallConfirm;
                    }
                }
            }
        });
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
    let name = painter.text(egui::pos2(logo.right() + 8.0, rect.center().y), Align2::LEFT_CENTER, "Aegis Setup", FontId::proportional(12.0), theme::MUTED);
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
    let line = Stroke::new(1.0, if closable { theme::TEXT } else { theme::BORDER });
    let c = min_rect.center();
    painter.line_segment([c - egui::vec2(5.0, 0.0), c + egui::vec2(5.0, 0.0)], Stroke::new(1.0, theme::TEXT));
    let c = close_rect.center();
    painter.line_segment([c + egui::vec2(-6.0, -6.0), c + egui::vec2(6.0, 6.0)], line);
    painter.line_segment([c + egui::vec2(-6.0, 6.0), c + egui::vec2(6.0, -6.0)], line);
    painter.hline(rect.x_range(), rect.bottom(), Stroke::new(1.0, theme::BORDER));

    if minimize.clicked() {
        ui.ctx().send_viewport_cmd(ViewportCommand::Minimized(true));
    }
    if close.clicked() && closable {
        ui.ctx().send_viewport_cmd(ViewportCommand::Close);
    }
}

fn check_mark(painter: &egui::Painter, c: egui::Pos2, size: f32, color: Color32) {
    let stroke = Stroke::new(1.6, color);
    painter.line_segment([c + egui::vec2(-size * 0.9, 0.0), c + egui::vec2(-size * 0.2, size * 0.7)], stroke);
    painter.line_segment([c + egui::vec2(-size * 0.2, size * 0.7), c + egui::vec2(size, -size * 0.7)], stroke);
}

/// Fortschrittsbalken 6 px, Akzentgrün; `moving` lässt einen hellen Glanz darüber laufen.
fn progress_bar(ui: &mut egui::Ui, fraction: f32, moving: bool) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 6.0), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 3.0, theme::BORDER);
    let filled = Rect::from_min_max(rect.min, egui::pos2(rect.left() + rect.width() * fraction.clamp(0.0, 1.0), rect.bottom()));
    painter.rect_filled(filled, 3.0, theme::ACCENT);
    if moving && fraction < 1.0 {
        let t = (ui.input(|i| i.time) * 0.8).fract() as f32;
        let x = filled.left() + filled.width() * t;
        let glow = Rect::from_center_size(egui::pos2(x, rect.center().y), egui::vec2(40.0, rect.height())).intersect(filled);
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
                egui::Spinner::new().size(14.0).color(theme::ACCENT).paint_at(ui, Rect::from_center_size(c, egui::vec2(14.0, 14.0)));
            }
            StepState::Pending => {
                ui.painter().circle_stroke(c, 7.5, Stroke::new(1.0, theme::BORDER));
            }
        }
        let color = if matches!(state, StepState::Pending) { theme::MUTED } else { theme::TEXT };
        ui.label(RichText::new(text).size(14.0).color(color));
    });
}

fn error_card(ui: &mut egui::Ui, text: &str) {
    egui::Frame::none()
        .fill(theme::DANGER.gamma_multiply(0.12))
        .stroke(Stroke::new(1.0, theme::DANGER.gamma_multiply(0.5)))
        .rounding(Rounding::same(10.0))
        .inner_margin(Margin::symmetric(14.0, 12.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(text).size(14.0).color(theme::DANGER));
        });
}

/// Zeile mit Text links und Schalter rechts, wie in den Einstellungen der App.
fn switch_row(ui: &mut egui::Ui, label: &str, hint: Option<&str>, value: &mut bool) {
    let height = if hint.is_some() { 64.0 } else { 48.0 };
    ui.horizontal(|ui| {
        ui.set_min_height(height);
        ui.vertical(|ui| {
            // Platz für den Schalter rechts freihalten; längere Hinweise brechen um.
            ui.set_max_width(ui.available_width() - 56.0);
            ui.spacing_mut().item_spacing.y = 4.0;
            let text_height = if hint.is_some() { 40.0 } else { 20.0 };
            ui.add_space((height - text_height) / 2.0);
            ui.label(RichText::new(label).size(15.0));
            if let Some(hint) = hint {
                ui.label(theme::muted(hint, 12.5));
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let (rect, response) = ui.allocate_exact_size(egui::vec2(36.0, 20.0), Sense::click());
            if response.clicked() {
                *value = !*value;
            }
            let (fill, knob, x) = if *value {
                (theme::ACCENT, theme::ACCENT_TEXT, rect.right() - 10.0)
            } else {
                (theme::BORDER, theme::MUTED, rect.left() + 10.0)
            };
            ui.painter().rect_filled(rect, 10.0, fill);
            ui.painter().circle_filled(egui::pos2(x, rect.center().y), 8.0, knob);
        });
    });
}
