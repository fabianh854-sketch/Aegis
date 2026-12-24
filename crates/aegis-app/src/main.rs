#![windows_subsystem = "windows"]

mod app;
mod attempts;
mod clipboard;
mod generator;
mod local_time;
mod master_rules;
mod pin_rules;
mod settings;
mod single_instance;
mod task;
mod updates;

use aegis_ui::theme;
use app::AegisApp;
use eframe::egui;
use single_instance::Start;

/// Nullt freigegebenen Speicher, damit nach dem Sperren keine Klartext-Reste des Tresors bleiben.
#[global_allocator]
static ALLOC: aegis_core::ZeroizingAlloc = aegis_core::ZeroizingAlloc(std::alloc::System);

fn main() -> eframe::Result {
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
        // Größe und Rahmen wie im Entwurf: 880 × 560, eigene Titelleiste, runde Ecken.
        viewport: egui::ViewportBuilder::default()
            .with_title("Aegis")
            .with_inner_size([880.0, 560.0])
            .with_resizable(false)
            .with_decorations(false)
            .with_transparent(true)
            .with_icon(app_icon()),
        // Dithering legt Rauschen auch auf durchsichtige Pixel: die Flächen außerhalb der runden
        // Fensterecken wären dann als gesprenkeltes Quadrat sichtbar.
        dithering: false,
        ..Default::default()
    };
    eframe::run_native(
        "Aegis",
        options,
        Box::new(|cc| {
            theme::install_fonts(&cc.egui_ctx);
            theme::apply(&cc.egui_ctx);
            Ok(Box::new(AegisApp::new()))
        }),
    )
}

/// Fenster- und Taskleisten-Icon, eingebettet aus `assets/icon/aegis-256.png` (erzeugt aus `aegis.svg`).
fn app_icon() -> egui::IconData {
    // Die Datei ist fest eingebettet; scheitert das Dekodieren, ist der Build kaputt, nicht die Laufzeit.
    eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon/aegis-256.png"))
        .expect("eingebettetes App-Icon ist ein gültiges PNG")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_icon_is_256_square_rgba() {
        let icon = app_icon();
        assert_eq!((icon.width, icon.height), (256, 256));
        assert_eq!(icon.rgba.len(), 256 * 256 * 4);
    }
}
