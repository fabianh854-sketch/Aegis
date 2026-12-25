#![windows_subsystem = "windows"]

mod app;
mod attempts;
mod clipboard;
mod clipboard_process;
mod generator;
mod hidden_redraw;
mod local_time;
mod master_rules;
mod pin_rules;
mod settings;
mod single_instance;
mod task;
mod updates;

use aegis_ui::{icons, theme};
use app::{initial_size, keep_minimum, keep_on_screen, AegisApp, MAX_SIZE};
use clipboard::SystemClipboard;
use eframe::egui;
use single_instance::Start;

/// Nullt freigegebenen Speicher, damit nach dem Sperren keine Klartext-Reste des Tresors bleiben.
#[global_allocator]
static ALLOC: aegis_core::ZeroizingAlloc = aegis_core::ZeroizingAlloc(std::alloc::System);

fn main() -> eframe::Result {
    // Von Aegis selbst gestartet, nur für die Zwischenablage: ohne Fenster, Sperre und Dateien.
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if let Some(code) = clipboard_process::serve(&args, std::io::stdin(), std::io::stdout(), &mut SystemClipboard) {
        std::process::exit(code);
    }
    // Die Sperre gilt bis zum Ende von `main`, also auch noch beim Aufräumen nach dem Schließen.
    let _lock = match single_instance::start() {
        Start::Run(lock) => lock,
        Start::Shown => return Ok(()),
        Start::Updating => {
            single_instance::explain("Aegis wird gerade aktualisiert und startet danach von selbst.");
            return Ok(());
        }
        Start::NoWindow => {
            single_instance::explain(
                "Aegis läuft bereits, das Fenster ist aber nicht erreichbar.\n\nVielleicht ist es in einer anderen \
                 Windows-Sitzung offen. Sonst Aegis im Task-Manager beenden und neu starten.",
            );
            return Ok(());
        }
    };
    let options = eframe::NativeOptions {
        // Rahmen wie im Entwurf: eigene Titelleiste, runde Ecken. Die kleinste Größe setzt `keep_minimum`.
        viewport: egui::ViewportBuilder::default()
            .with_title("Aegis")
            .with_inner_size(initial_size())
            .with_max_inner_size(MAX_SIZE)
            // Maximiert ginge das Fenster über `MAX_SIZE` hinaus, und winit schnitte den Inhalt ab.
            .with_maximize_button(false)
            .with_decorations(false)
            .with_transparent(true)
            .with_icon(icons::app_icon()),
        // Dithering legt Rauschen auch auf durchsichtige Pixel: die Flächen außerhalb der runden
        // Fensterecken wären dann als gesprenkeltes Quadrat sichtbar.
        dithering: false,
        // Strg+C, X und V übersetzt Aegis selbst: egui läse die Zwischenablage im eigenen Prozess, und davon
        // bliebe eine Kopie im Speicher.
        clipboard_shortcuts: false,
        ..Default::default()
    };
    eframe::run_native(
        "Aegis",
        options,
        Box::new(|cc| {
            theme::init(cc);
            keep_minimum(cc);
            keep_on_screen(cc);
            Ok(Box::new(AegisApp::new()))
        }),
    )
}
