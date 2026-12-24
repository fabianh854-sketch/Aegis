//! Schild von Aegis als Fenstersymbol und als Bild, eingebettet aus `aegis-app/assets/icon`.

use eframe::{egui, icon_data::from_png_bytes};

/// Fenster- und Taskleisten-Icon aus `aegis-256.png` (erzeugt aus `aegis.svg`).
pub fn app_icon() -> egui::IconData {
    // Fest eingebettet: Ein Dekodierfehler wäre ein kaputter Build, kein Laufzeitfall.
    from_png_bytes(include_bytes!("../../aegis-app/assets/icon/aegis-256.png"))
        .expect("eingebettetes App-Icon ist ein gültiges PNG")
}

/// Großes Schild für den Startbildschirm, dasselbe Bild wie [`app_icon`].
pub fn logo_image() -> egui::ColorImage {
    image(&app_icon())
}

/// Mini-Schild für die Titelleiste aus `aegis-mark-32.png` (erzeugt aus `aegis-mark.svg`).
pub fn mark_image() -> egui::ColorImage {
    let icon = from_png_bytes(include_bytes!("../../aegis-app/assets/icon/aegis-mark-32.png"))
        .expect("eingebettetes Mini-Schild ist ein gültiges PNG");
    image(&icon)
}

fn image(icon: &egui::IconData) -> egui::ColorImage {
    egui::ColorImage::from_rgba_unmultiplied([icon.width as usize, icon.height as usize], &icon.rgba)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_icon_is_256_square_rgba() {
        let icon = app_icon();
        assert_eq!((icon.width, icon.height), (256, 256));
        assert_eq!(icon.rgba.len(), 256 * 256 * 4);
        assert_eq!(logo_image().resolution(), [256, 256]);
    }

    #[test]
    fn title_mark_is_32_square() {
        assert_eq!(mark_image().resolution(), [32, 32]);
    }
}
