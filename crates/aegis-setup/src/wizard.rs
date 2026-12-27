//! Der Assistent: Installieren (Willkommen → Lizenz → Optionen → Installation → Fertig)
//! und Deinstallieren (Bestätigen → Entfernen → Fertig), im Design der App.
//!
//! Hier stehen Zustand und Ablauf, das Zeichnen in den Untermodulen.

mod layout;
mod pages;
#[cfg(test)]
mod tests;
mod widgets;

use std::{
    path::PathBuf,
    process::Command,
    sync::mpsc::{self, Receiver, TryRecvError},
    time::Duration,
};

use aegis_update::APP_EXE;
use eframe::egui::{self, ViewportCommand};

use crate::{
    install::{self, Existing, Options, Places, Step},
    payload::Payload,
};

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
    /// Lizenzseite: Überschriften und Texte, einmal vorbereitet, weil es sehr viele sind.
    licenses: Vec<(String, String)>,
    dir_text: String,
    start_menu: bool,
    desktop: bool,
    launch: bool,
    remove_data: bool,
    /// „Durchsuchen…“ wurde geklickt; der Dialog öffnet sich im nächsten `ui` (dort gibt es das Fenster).
    browse: bool,
    job: Option<Receiver<Msg>>,
    step: Option<Step>,
    outcome: Option<Result<(), String>>,
    mark: Option<egui::TextureHandle>,
}

impl Wizard {
    pub fn new(mode: Mode, payload: Result<Payload, String>) -> Self {
        Self::with(mode, payload, Places::current(), install::find_existing())
    }

    fn with(
        mode: Mode,
        payload: Result<Payload, String>,
        places: Result<Places, String>,
        existing: Option<Existing>,
    ) -> Self {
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
            licenses: pages::license_texts(),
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
        let result = loop {
            match rx.try_recv() {
                Ok(Msg::Step(step)) => self.step = Some(step),
                Ok(Msg::Finished(result)) => break result,
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => break Err("Vorgang unerwartet abgebrochen".into()),
            }
        };
        self.outcome = Some(result);
        self.job = None;
        self.page = if self.page == Page::UninstallProgress { Page::UninstallDone } else { Page::Done };
    }

    /// Modal zum Installer-Fenster; blockiert nur, solange der Dialog offen ist.
    fn choose_folder(&mut self, frame: &eframe::Frame) {
        let start = PathBuf::from(self.dir_text.trim());
        let start = start.ancestors().find(|p| p.is_dir()).map(PathBuf::from).unwrap_or_default();
        let picked = rfd::FileDialog::new()
            .set_title("Zielordner für Aegis wählen")
            .set_directory(start)
            .set_parent(frame)
            .pick_folder();
        if let Some(folder) = picked {
            self.dir_text = own_subfolder(folder).display().to_string();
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

    /// Läuft auch bei minimiertem Fenster, wenn egui nichts zeichnet.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_job();
        if self.busy() {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        if std::mem::take(&mut self.browse) {
            self.choose_folder(frame);
        }
        self.window(ui);
    }
}

/// Wie bei Windows-Installern: in einen eigenen Unterordner „Aegis“ installieren.
fn own_subfolder(picked: PathBuf) -> PathBuf {
    if picked.file_name().is_some_and(|n| n.eq_ignore_ascii_case("Aegis")) {
        picked
    } else {
        picked.join("Aegis")
    }
}
