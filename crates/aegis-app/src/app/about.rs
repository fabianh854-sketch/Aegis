//! „Über Aegis“ unter den Einstellungen: Version, Lizenzen, Datenschutz und Haftung.

use aegis_licenses::{reflow, Part, Parts, AEGIS, COPYRIGHT};
use aegis_ui::{icons, motion, theme};
use eframe::egui::{self, Align, Label, RichText};

use super::{
    widgets::{icon_button, setting_row, text_button, Icon, BUTTON_ROW_HEIGHT, HEADER_GAP, HEADER_HEIGHT},
    AegisApp,
};

/// Zeilen, die breiter laufen, liest man schlecht.
const TEXT_WIDTH: f32 = 640.0;

const PRIVACY: [(&str, &str); 4] = [
    (
        "Aegis sammelt nichts",
        "Kein Konto, keine Werbung, keine Statistik. Deine Einträge liegen verschlüsselt auf diesem PC und werden \
         nirgendwohin geschickt.",
    ),
    (
        "Nur der Updater geht ins Internet",
        "Er fragt bei GitHub nach der neuesten Version und lädt Updates von dort. Dabei sieht GitHub deine \
         IP-Adresse, wie beim Öffnen jeder Website. Aus deinem Tresor schickt er nichts mit.",
    ),
    (
        "Abschalten",
        "Schalte unter Einstellungen „Beim Start nach Updates suchen“ aus. Dann fragt Aegis nur noch, wenn du selbst \
         auf „Jetzt nach Updates suchen“ klickst.",
    ),
    (
        "Löschen",
        "Beim Deinstallieren bleibt dein Tresor erhalten. Wähle dort „Auch meinen Tresor und die Einstellungen \
         löschen“, wenn alles weg soll.",
    ),
];

const LIABILITY: [(&str, &str); 3] = [
    (
        "Ohne Gewähr",
        "Aegis ist kostenlos und kommt ohne Garantie. Was das genau heißt, steht in der Apache-Lizenz 2.0, \
         Abschnitte 7 und 8. Rechte, die dir das Gesetz immer gibt, bleiben davon unberührt.",
    ),
    (
        "Master-Passwort vergessen",
        "Niemand kann es zurücksetzen, auch der Entwickler nicht. Ohne Master-Passwort bleibt dein Tresor zu. Hast \
         du die Zusatznummer eingeschaltet, brauchst du auf einem neuen PC auch den Notfallcode.",
    ),
    (
        "Lege Kopien an",
        "Geht dein PC kaputt, ist auch der Tresor darauf weg. Kopiere vault.aegis deshalb ab und zu an einen anderen \
         Ort. Wo die Datei liegt, steht in den Einstellungen unter „Speicherort“. Auf einem neuen PC brauchst du zum \
         Wiederherstellen Master-Passwort und PIN, mit Zusatznummer auch den Notfallcode.",
    ),
];

#[derive(Clone, Copy, PartialEq)]
pub(super) enum AboutPage {
    Overview,
    License,
    Parts,
    Privacy,
    Liability,
}

/// Offene Ansicht „Über Aegis“. Die Liste der Bausteine gibt es nur, solange sie offen ist.
pub(super) struct About {
    pub(super) page: AboutPage,
    parts: Parts,
    /// Baustein, dessen Lizenztext aufgeklappt ist.
    pub(super) unfolded: Option<&'static str>,
}

impl About {
    fn new() -> Self {
        Self { page: AboutPage::Overview, parts: Parts::load(), unfolded: None }
    }
}

impl AegisApp {
    /// Letzte Zeile der Einstellungen.
    pub(super) fn about_row(&mut self, ui: &mut egui::Ui) {
        let hint = "Version, Lizenzen, Datenschutz und Haftung";
        if row(ui, "Über Aegis", hint, "Anzeigen") {
            self.about = Some(About::new());
        }
    }

    pub(super) fn about_view(&mut self, ui: &mut egui::Ui) {
        let Some(about) = &mut self.about else { return };
        let title = match about.page {
            AboutPage::Overview => "Über Aegis",
            AboutPage::License => "Lizenz von Aegis",
            AboutPage::Parts => "Verwendete Bausteine",
            AboutPage::Privacy => "Datenschutz",
            AboutPage::Liability => "Haftung",
        };
        let back = ui.horizontal(|ui| {
            ui.set_min_height(HEADER_HEIGHT);
            ui.spacing_mut().item_spacing.x = 14.0;
            let back = icon_button(ui, Icon::Back, "Zurück", 36.0, false);
            ui.label(theme::page_title(title));
            back
        });
        ui.add_space(HEADER_GAP);

        match about.page {
            AboutPage::Overview => {
                let logo = self.logo.get_or_insert_with(|| {
                    ui.ctx().load_texture("aegis-logo", icons::logo_image(), egui::TextureOptions::LINEAR)
                });
                version_card(ui, logo);
                if let Some(page) = overview(ui, &about.parts) {
                    about.page = page;
                }
            }
            AboutPage::License => theme::scroll_area(ui, |ui| license_text(ui, AEGIS)),
            AboutPage::Parts => parts_list(ui, &about.parts, &mut about.unfolded),
            AboutPage::Privacy => sections(ui, &PRIVACY),
            AboutPage::Liability => sections(ui, &LIABILITY),
        }

        if back.inner {
            if about.page == AboutPage::Overview {
                self.about = None;
            } else {
                about.page = AboutPage::Overview;
            }
        }
    }
}

/// Zeile mit einem Knopf rechts. Vorleseprogramme hören dazu auch, wozu er gehört.
fn row(ui: &mut egui::Ui, label: &str, hint: &str, button: &str) -> bool {
    setting_row(ui, label, Some(hint), BUTTON_ROW_HEIGHT, |ui| {
        let response = ui.add(theme::secondary_button(button));
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{label}: {button}")));
        response.clicked()
    })
}

fn version_card(ui: &mut egui::Ui, logo: &egui::TextureHandle) {
    theme::plain_card(theme::SURFACE).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.set_min_height(44.0);
            ui.spacing_mut().item_spacing.x = 14.0;
            ui.add(egui::Image::new((logo.id(), egui::Vec2::splat(44.0))));
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                ui.add_space(2.0);
                ui.label(theme::medium(concat!("Aegis ", env!("CARGO_PKG_VERSION")), 15.0));
                ui.label(theme::muted(format!("{COPYRIGHT} · freie Software, kostenlos"), 13.0));
            });
        });
    });
}

fn overview(ui: &mut egui::Ui, parts: &Parts) -> Option<AboutPage> {
    let count = format!("{} Rust-Bausteine, {} Schriften und eine Wortliste", parts.crates.len(), parts.fonts.len());
    let rows = [
        (AboutPage::License, "Lizenz von Aegis", "Apache-Lizenz 2.0: benutzen, weitergeben und ändern erlaubt"),
        (AboutPage::Parts, "Verwendete Bausteine", &count),
        (AboutPage::Privacy, "Datenschutz", "Kein Konto, keine Statistik, alles bleibt auf deinem PC"),
        (AboutPage::Liability, "Haftung", "Ohne Gewähr. Ein vergessenes Master-Passwort kann niemand ersetzen"),
    ];
    let mut chosen = None;
    ui.add_space(4.0);
    theme::scroll_area(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for (page, label, hint) in rows {
            if row(ui, label, hint, "Lesen") {
                chosen = Some(page);
            }
        }
    });
    chosen
}

fn parts_list(ui: &mut egui::Ui, parts: &Parts, unfolded: &mut Option<&'static str>) {
    theme::scroll_area(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.label(theme::muted("In Aegis steckt freie Software anderer Entwickler. Danke dafür!", 14.0));
        ui.add_space(8.0);
        for part in parts.iter() {
            part_row(ui, part, unfolded);
        }
    });
}

fn part_row(ui: &mut egui::Ui, part: &Part, unfolded: &mut Option<&'static str>) {
    let open = *unfolded == Some(part.name);
    let label = if open { "Schließen" } else { "Lizenztext" };
    let top = ui.cursor().top();
    let clicked = setting_row(ui, part.name, Some(part.license), 0.0, |ui| {
        let response = text_button(ui, label, theme::ACCENT, 14.0);
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{}: {label}", part.name)));
        response.clicked()
    });
    if clicked {
        *unfolded = (!open).then_some(part.name);
    }
    let row = ui.cursor().top() - top;
    motion::reveal_below(ui, &format!("license_{}", part.name), open, row, |ui| {
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            license_text(ui, part.text);
        });
        ui.add_space(8.0);
    });
}

fn license_text(ui: &mut egui::Ui, text: &str) {
    ui.spacing_mut().item_spacing.y = 8.0;
    for paragraph in reflow(text) {
        ui.label(theme::muted(paragraph, 13.0));
    }
}

/// Überschriften mit je einem Absatz.
fn sections(ui: &mut egui::Ui, texts: &[(&str, &str)]) {
    theme::scroll_area(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.set_max_width(TEXT_WIDTH);
        for (title, text) in texts {
            ui.label(theme::medium(*title, 15.0));
            ui.add_space(4.0);
            ui.add(Label::new(RichText::new(*text).size(14.0).color(theme::MUTED)).halign(Align::Min));
            ui.add_space(20.0);
        }
    });
}
