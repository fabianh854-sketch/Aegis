//! Gemeinsames Aussehen von App und Installer: Farben, Schriften, Schild, Bewegung und Bausteine.

pub mod icons;
pub mod motion;
pub mod theme;
pub mod window_buttons;

/// Ein Durchlauf von egui in den Tests. Bilder für die Grafikkarte wirft er weg, was egui ausdrücklich verlangt.
#[cfg(test)]
fn run_ui(
    ctx: &eframe::egui::Context,
    input: eframe::egui::RawInput,
    ui: impl FnMut(&mut eframe::egui::Ui),
) -> eframe::egui::FullOutput {
    let mut out = ctx.run_ui(input, ui);
    out.textures_delta.clear();
    out
}
