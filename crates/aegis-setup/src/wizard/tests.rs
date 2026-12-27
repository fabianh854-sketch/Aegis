//! Ablauftests: klicken sich wie ein Nutzer durch den Assistenten, ohne Fenster.
//!
//! Kein Test darf eine echte Installation oder Deinstallation starten: Beide ändern den Eintrag unter
//! „Apps“ des Benutzers, der die Tests ausführt. Den Hintergrund-Job ersetzt deshalb [`fake_job`].

use std::sync::mpsc::Sender;

use eframe::egui::{
    accesskit::{Node, Role},
    Event, FullOutput, PointerButton, RawInput, Rect,
};

use super::*;

const VERSION: &str = "1.2.3";

fn payload() -> Result<Payload, String> {
    Ok(Payload { version: VERSION.parse().unwrap(), app: b"app", updater: b"updater" })
}

fn places() -> Result<Places, String> {
    let root = std::env::temp_dir().join("aegis-setup-wizard");
    Ok(Places {
        default_dir: root.join("Aegis"),
        start_menu: root.join("Startmenü"),
        desktop: root.join("Desktop"),
        local_data: root.join("Local"),
        roaming_data: root.join("Roaming"),
    })
}

fn existing(version: &str) -> Option<Existing> {
    Some(Existing { dir: PathBuf::from(r"D:\Programme\Aegis"), version: version.into() })
}

fn installer() -> Wizard {
    Wizard::with(Mode::Install, payload(), places(), None)
}

fn uninstaller() -> Wizard {
    let mode = Mode::Uninstall { dir: PathBuf::from(r"D:\Programme\Aegis") };
    Wizard::with(mode, Err(String::new()), places(), existing(VERSION))
}

/// Tut so, als liefe gerade eine Installation oder Deinstallation. Das Ergebnis schickt der Test.
fn fake_job(wizard: &mut Wizard, page: Page) -> Sender<Msg> {
    let (tx, rx) = mpsc::channel();
    wizard.job = Some(rx);
    wizard.page = page;
    tx
}

/// Der Assistent mit dem, was er zuletzt gezeichnet hat.
struct Screen {
    wizard: Wizard,
    ctx: egui::Context,
    nodes: Vec<Node>,
    closed: bool,
}

impl Screen {
    fn new(wizard: Wizard) -> Self {
        let ctx = egui::Context::default();
        aegis_ui::theme::install_fonts(&ctx);
        aegis_ui::theme::apply(&ctx);
        ctx.enable_accesskit();
        let mut screen = Self { wizard, ctx, nodes: Vec::new(), closed: false };
        // Ein Bild zum Einrichten, eins mit den endgültigen Maßen.
        screen.frame(Vec::new());
        screen.frame(Vec::new());
        screen
    }

    fn frame(&mut self, events: Vec<Event>) {
        let screen_rect = Some(Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(760.0, 520.0)));
        self.wizard.poll_job();
        let mut output: FullOutput =
            self.ctx.run_ui(RawInput { screen_rect, events, ..RawInput::default() }, |ui| self.wizard.window(ui));
        output.textures_delta.clear();
        self.closed |= output.viewport_output.values().any(|v| v.commands.contains(&ViewportCommand::Close));
        let update = output.platform_output.accesskit_update.unwrap();
        self.nodes = update.nodes.into_iter().map(|(_, node)| node).collect();
    }

    fn find(&self, name: &str) -> Option<&Node> {
        let clickable = |node: &&Node| matches!(node.role(), Role::Button | Role::CheckBox);
        self.nodes.iter().filter(clickable).find(|node| node.label() == Some(name))
    }

    fn enabled(&self, name: &str) -> bool {
        self.find(name).is_some_and(|node| !node.is_disabled())
    }

    fn shows(&self, text: &str) -> bool {
        self.nodes.iter().any(|node| node.value().is_some_and(|value| value.contains(text)))
    }

    fn click(&mut self, name: &str) {
        let bounds = self.find(name).unwrap_or_else(|| panic!("„{name}“ fehlt")).bounds().unwrap();
        let pos = egui::pos2((bounds.x0 + bounds.x1) as f32 / 2.0, (bounds.y0 + bounds.y1) as f32 / 2.0);
        let button = PointerButton::Primary;
        let press = |pressed| Event::PointerButton { pos, button, pressed, modifiers: egui::Modifiers::NONE };
        self.frame(vec![Event::PointerMoved(pos)]);
        self.frame(vec![press(true)]);
        self.frame(vec![press(false)]);
        self.frame(Vec::new());
    }
}

#[test]
fn license_page_shows_the_licenses_of_all_parts() {
    let mut s = Screen::new(installer());
    s.click("Weiter");
    for text in ["Aegis © 2026 HVX", "Apache License", "IBM Plex Sans", "Rust-Standardbibliothek", "mslnk"] {
        assert!(s.shows(text), "„{text}“ fehlt");
    }
}

#[test]
fn license_must_be_accepted_before_the_options() {
    let mut s = Screen::new(installer());
    s.click("Weiter");
    assert_eq!(s.wizard.page, Page::License);
    s.click("Weiter");
    assert_eq!(s.wizard.page, Page::License, "ohne Häkchen geht es nicht weiter");
    s.click("Ich akzeptiere die Lizenzbedingungen");
    s.click("Weiter");
    assert_eq!(s.wizard.page, Page::Options);
    assert!(s.enabled("Installieren") && s.enabled("Durchsuchen…"));
    s.click("Zurück");
    s.click("Zurück");
    assert_eq!(s.wizard.page, Page::Welcome);
    assert!(s.wizard.accepted && !s.closed);
    s.click("Abbrechen");
    assert!(s.closed);
}

/// Beschädigter Installer, fehlende Windows-Ordner oder eine neuere Version: Es geht nur „Schließen“.
#[test]
fn nothing_to_install_offers_only_closing() {
    let dir = std::env::temp_dir().join(format!("aegis-setup-newer-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(APP_EXE), b"neuer").unwrap();
    let newer = Some(Existing { dir: dir.clone(), version: "1.2.4".into() });
    for (wizard, reason) in [
        (Wizard::with(Mode::Install, Err("Signatur falsch".into()), places(), None), "Signatur falsch"),
        (Wizard::with(Mode::Install, payload(), places(), newer), "v1.2.4"),
        (Wizard::with(Mode::Install, payload(), Err("kein Ordner".into()), None), ""),
    ] {
        let mut s = Screen::new(wizard);
        assert!(s.shows(reason) && s.find("Weiter").is_none(), "{reason}");
        s.click("Schließen");
        assert!(s.closed);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn update_stays_in_the_installed_folder() {
    let mut wizard = Wizard::with(Mode::Install, payload(), places(), existing("1.2.2"));
    assert_eq!(wizard.dir_text, r"D:\Programme\Aegis");
    wizard.page = Page::Options;
    let mut s = Screen::new(wizard);
    assert!(s.enabled("Aktualisieren") && s.find("Installieren").is_none());
    assert!(!s.enabled("Durchsuchen…"));
    s.click("Durchsuchen…");
    assert!(!s.wizard.browse);
}

#[test]
fn empty_folder_cannot_be_installed_to() {
    let mut wizard = installer();
    wizard.page = Page::Options;
    wizard.dir_text = "  ".into();
    assert!(!Screen::new(wizard).enabled("Installieren"));
}

#[test]
fn picked_folder_gets_its_own_subfolder() {
    let dir = |parts: &[&str]| parts.iter().collect::<PathBuf>();
    assert_eq!(own_subfolder(dir(&["Programme"])), dir(&["Programme", "Aegis"]));
    assert_eq!(own_subfolder(dir(&["Programme", "aegis"])), dir(&["Programme", "aegis"]));
    assert_eq!(own_subfolder(dir(&["Aegis", "Tools"])), dir(&["Aegis", "Tools", "Aegis"]));
}

#[test]
fn window_stays_open_while_working() {
    for (wizard, page) in [(installer(), Page::Progress), (uninstaller(), Page::UninstallProgress)] {
        let mut wizard = wizard;
        let _job = fake_job(&mut wizard, page);
        let mut s = Screen::new(wizard);
        assert!(!s.enabled("Abbrechen"));
        s.click("Abbrechen");
        s.click("Fenster schließen");
        assert!(!s.closed && s.wizard.busy() && s.wizard.page == page);
    }
}

#[test]
fn finished_install_names_the_shortcuts_and_closes() {
    let mut wizard = installer();
    // Sonst würde „Fertigstellen“ versuchen, Aegis zu starten.
    wizard.launch = false;
    let job = fake_job(&mut wizard, Page::Progress);
    let mut s = Screen::new(wizard);
    job.send(Msg::Step(Step::Shortcuts)).unwrap();
    s.frame(Vec::new());
    assert!(s.wizard.step == Some(Step::Shortcuts) && s.wizard.page == Page::Progress);
    job.send(Msg::Finished(Ok(()))).unwrap();
    s.frame(Vec::new());
    assert_eq!(s.wizard.page, Page::Done);
    assert!(s.shows("Aegis v1.2.3 ist installiert. Du findest es im Startmenü."));
    s.click("Fertigstellen");
    assert!(s.closed);
}

/// Fehler und ein abgestürzter Job führen auf die Fehlerseite, und von dort geht es noch einmal.
#[test]
fn failure_is_shown_and_can_be_retried() {
    for crashed in [false, true] {
        for (wizard, page, retry, back) in [
            (installer(), Page::Progress, "Zurück", Page::Options),
            (uninstaller(), Page::UninstallProgress, "Erneut versuchen", Page::UninstallConfirm),
        ] {
            let mut wizard = wizard;
            let job = fake_job(&mut wizard, page);
            if !crashed {
                job.send(Msg::Finished(Err("Zugriff verweigert".into()))).unwrap();
            }
            drop(job);
            let mut s = Screen::new(wizard);
            assert!(s.shows(if crashed { "Vorgang unerwartet abgebrochen" } else { "Zugriff verweigert" }));
            assert!(s.enabled("Schließen") && !s.wizard.busy());
            s.click(retry);
            assert!(s.wizard.page == back && s.wizard.outcome.is_none());
        }
    }
}

#[test]
fn vault_is_only_deleted_when_ticked() {
    const TICK: &str = "Auch meinen Tresor und die Einstellungen löschen";
    let mut s = Screen::new(uninstaller());
    assert_eq!(s.wizard.page, Page::UninstallConfirm);
    assert!(!s.wizard.remove_data && s.enabled("Deinstallieren") && s.find("Alles löschen").is_none());
    s.click(TICK);
    assert!(s.wizard.remove_data && s.enabled("Alles löschen") && s.find("Deinstallieren").is_none());
    assert!(s.shows("unwiderruflich gelöscht"));
    s.click(TICK);
    assert!(!s.wizard.remove_data && s.enabled("Deinstallieren"));
}

/// Vorleseprogramme erfahren, was ein Kästchen ist, wie es heißt und ob es angehakt ist.
#[test]
fn checkbox_and_title_bar_have_a_role_and_a_name() {
    use egui::accesskit::{Action, Role, Toggled};
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
        let bar = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(720.0, 40.0));
        layout::title_bar(ui, bar, egui::TextureId::default(), "v1.2.3", true);
        widgets::checkbox(ui, &mut true, "Im Startmenü", None);
    });
    output.textures_delta.clear();
    let nodes = output.platform_output.accesskit_update.unwrap().nodes;
    let find = |role: Role| nodes.iter().find(|(_, node)| node.role() == role).map(|(_, node)| node).unwrap();
    assert_eq!(find(Role::TitleBar).label(), Some("Aegis Setup"));
    assert_eq!(find(Role::CheckBox).label(), Some("Im Startmenü"));
    assert_eq!(find(Role::CheckBox).toggled(), Some(Toggled::True));
    let unknown = |node: &egui::accesskit::Node| node.role() == Role::Unknown;
    assert!(!nodes.iter().any(|(_, node)| node.supports_action(Action::Click) && unknown(node)));
}
