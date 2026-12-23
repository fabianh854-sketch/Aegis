//! Eigene Titelleiste: Logo, Seitenleisten-Knopf, Meldungen und Fensterknöpfe.

use aegis_ui::{motion, theme, window_buttons};
use aegis_update::UpdateStatus;
use eframe::egui::{
    self, Align, Align2, FontId, Layout, Pos2, Rect, RichText, Rounding, Sense, Stroke, UiBuilder, ViewportCommand,
};

use super::{update_check::BannerAction, widgets::ICON_STROKE};
use crate::updates::{self, Banner};

pub(super) const TITLE_BAR_HEIGHT: f32 = 40.0;

/// Was rechts in der Titelleiste über Updates steht.
#[derive(Debug, Hash, PartialEq)]
pub(super) enum UpdateBadge {
    None,
    Checking,
    UpToDate,
    Update { version: String, dismissed: bool },
    Security { version: String },
    Stale,
    Rejected,
    InstallFailed,
}

/// Die letzte Meldung in ihrer kurzen Fassung.
pub(super) struct StatusLine<'a> {
    pub(super) text: &'a str,
    pub(super) error: bool,
    /// Beim Erscheinen 0 bis 1.
    pub(super) opacity: f32,
    /// 0, solange sie steht, bis 1, wenn sie im Symbol bei `goal` angekommen ist.
    pub(super) leaving: f32,
    pub(super) goal: Pos2,
}

/// Titelleiste wie im Entwurf: Logo, „Aegis“ und Version links, Minimieren und Schließen rechts.
/// `sidebar_toggle: Some(offen)` zeigt rechts neben der Version den Seitenleisten-Knopf.
/// Gibt zurück, ob er geklickt wurde, und wo links der freie Bereich beginnt.
pub(super) fn title_bar(
    ui: &mut egui::Ui,
    rect: Rect,
    mark: egui::TextureId,
    sidebar_toggle: Option<bool>,
) -> (bool, f32) {
    let drag = ui.interact(rect, egui::Id::new("title_bar"), Sense::click_and_drag());
    if drag.drag_started_by(egui::PointerButton::Primary) {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    }

    window_buttons::show(ui, rect, true);

    let painter = ui.painter();
    // Mini-Schild (32 px Bild, auf 16 px gezeichnet, damit es auch bei hoher Auflösung scharf bleibt).
    let logo = Rect::from_min_size(egui::pos2(rect.left() + 13.0, rect.center().y - 8.0), egui::vec2(16.0, 16.0));
    let full = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
    painter.image(mark, logo, full, egui::Color32::WHITE);
    let name = painter.text(
        egui::pos2(logo.right() + 8.0, rect.center().y),
        Align2::LEFT_CENTER,
        "Aegis",
        FontId::proportional(12.0),
        theme::MUTED,
    );
    // Version gedämpft in Monospace, damit sie sich vom Namen absetzt.
    let version = painter.text(
        egui::pos2(name.right() + 6.0, rect.center().y + 0.5),
        Align2::LEFT_CENTER,
        app_version(),
        FontId::monospace(11.0),
        theme::MUTED.gamma_multiply(0.6),
    );
    let mut left_end = version.right();

    let mut toggled = false;
    if let Some(open) = sidebar_toggle {
        // 28 × 28, rahmenlos wie die Navigation; Hover-Fläche in derselben Farbe wie bei Minimieren.
        let spot =
            Rect::from_center_size(egui::pos2(version.right() + 12.0 + 14.0, rect.center().y), egui::vec2(28.0, 28.0));
        left_end = spot.right();
        let label = if open { "Seitenleiste einklappen" } else { "Seitenleiste ausklappen" };
        let response = ui.interact(spot, egui::Id::new("sidebar_toggle"), Sense::click()).on_hover_text(label);
        let over = motion::hover_of(ui, &response);
        let open = motion::switch(ui.ctx(), response.id, open);
        let painter = ui.painter();
        painter.rect_filled(spot, 6.0, theme::SURFACE_HI.gamma_multiply(over));
        draw_sidebar_icon(painter, spot.center(), open, motion::mix(theme::MUTED, theme::TEXT, over));
        toggled = response.clicked();
    }

    (toggled, left_end)
}

/// Version dieses Builds, z. B. „v0.3.2“.
pub(super) fn app_version() -> String {
    format!("v{}", env!("CARGO_PKG_VERSION"))
}

/// Leitet das Abzeichen aus Update-Hinweis, laufender Prüfung und letztem Ergebnis ab.
/// Eine laufende Prüfung verdeckt nur „Aktuell“ und „nichts“, nie ein gefundenes Update.
pub(super) fn update_badge(
    banner: &Banner,
    checking: bool,
    status: Option<&UpdateStatus>,
    dismissed: bool,
) -> UpdateBadge {
    match banner {
        Banner::InstallFailed { .. } => UpdateBadge::InstallFailed,
        Banner::Security { version } => UpdateBadge::Security { version: version.clone() },
        Banner::Update { version } => UpdateBadge::Update { version: version.clone(), dismissed },
        Banner::Rejected { .. } => UpdateBadge::Rejected,
        Banner::Stale { .. } | Banner::Unconfirmed => UpdateBadge::Stale,
        Banner::Hidden if checking => UpdateBadge::Checking,
        Banner::Hidden => match status {
            Some(UpdateStatus::None { .. }) => UpdateBadge::UpToDate,
            _ => UpdateBadge::None,
        },
    }
}

/// Sagt die Meldung dasselbe wie das Abzeichen daneben? Dann reicht das Abzeichen. Verdeckt ein
/// anderer Hinweis (z. B. „Update fehlgeschlagen“) die Prüfung, bleibt die Meldung nötig.
pub(super) fn repeats_badge(status: &str, badge: &UpdateBadge) -> bool {
    match badge {
        UpdateBadge::Checking => status == updates::CHECKING_NOTICE,
        UpdateBadge::UpToDate => status == updates::NO_UPDATE_NOTICE,
        _ => false,
    }
}

/// Rechter Teil der Titelleiste (zwischen Logo/Version und den Fensterknöpfen): ganz rechts der
/// Update-Hinweis, links daneben die aktuelle Meldung (z. B. „Gespeichert“).
/// `detail` ist der ausführliche Text für den Tooltip.
pub(super) fn title_notices(
    ui: &mut egui::Ui,
    area: Rect,
    badge: &UpdateBadge,
    detail: Option<&str>,
    status: StatusLine,
) -> Option<BannerAction> {
    let mut action = None;
    let mut ui = ui.new_child(UiBuilder::new().max_rect(area).layout(Layout::right_to_left(Align::Center)));
    ui.spacing_mut().item_spacing.x = 8.0;
    let small = |text: &str, color| RichText::new(text).size(12.0).color(color);
    let with_detail = |r: egui::Response| match detail {
        Some(d) => r.on_hover_text(d),
        None => r,
    };
    // Kleine Pille in der Titelleiste, 24 px hoch.
    let pill =
        |text: &str, fill| theme::Button::filled(text, 12.0, fill).rounding(12.0).min_size(egui::vec2(0.0, 24.0));

    // Ein neuer Hinweis blendet sich ein, statt aufzublitzen.
    let opacity = motion::appear(ui.ctx(), egui::Id::new("update_badge"), badge);
    ui.set_opacity(opacity);
    match badge {
        UpdateBadge::None => {}
        UpdateBadge::Checking => {
            ui.label(small(updates::CHECKING_NOTICE, theme::MUTED));
            ui.add(egui::Spinner::new().size(12.0).color(theme::MUTED));
        }
        UpdateBadge::UpToDate => {
            ui.label(small("Aktuell", theme::MUTED)).on_hover_text("Keine neuere Version verfügbar");
            let (dot, _) = ui.allocate_exact_size(egui::vec2(6.0, 6.0), Sense::hover());
            ui.painter().circle_filled(dot.center(), 3.0, theme::ACCENT);
        }
        UpdateBadge::Update { version, dismissed: false } => {
            let clicked = with_detail(ui.add(pill(&format!("Update auf v{version}"), theme::ACCENT))).clicked();
            if clicked {
                action = Some(BannerAction::Install);
            }
            if ui.add(theme::link_button("Später", theme::MUTED, 12.0)).clicked() {
                action = Some(BannerAction::Later);
            }
        }
        UpdateBadge::Update { version, dismissed: true } => {
            let link = theme::link_button(format!("v{version} verfügbar"), theme::ACCENT, 12.0);
            if with_detail(ui.add(link)).on_hover_text("Klicken zum Aktualisieren").clicked() {
                action = Some(BannerAction::Install);
            }
        }
        UpdateBadge::Security { version } => {
            let button = pill(&format!("Sicherheitsupdate v{version}"), theme::DANGER);
            if with_detail(ui.add(button)).clicked() {
                action = Some(BannerAction::Install);
            }
        }
        UpdateBadge::Stale => {
            with_detail(ui.label(small("Update-Status nicht bestätigt", theme::MUTED)));
        }
        UpdateBadge::Rejected => {
            with_detail(ui.label(small("Update nicht verifiziert", theme::DANGER)));
        }
        UpdateBadge::InstallFailed => {
            if ui.add(theme::link_button("×", theme::MUTED, 14.0)).on_hover_text("Schließen").clicked() {
                action = Some(BannerAction::DismissInstallFailure);
            }
            with_detail(ui.label(small("Update fehlgeschlagen", theme::DANGER)));
        }
    }

    ui.set_opacity(1.0);
    if !status.text.is_empty() {
        // Zieht sich in das Symbol zusammen und verblasst erst auf dem letzten Stück.
        let opacity = status.opacity * ((1.0 - status.leaving) / 0.5).min(1.0);
        motion::toward(&mut ui, opacity, 1.0 - status.leaving, status.goal, |ui| {
            if *badge != UpdateBadge::None {
                ui.label(small("·", theme::BORDER));
            }
            let color = if status.error { theme::DANGER } else { theme::MUTED };
            ui.add(egui::Label::new(small(status.text, color)).truncate());
        });
    }
    action
}

/// Mini-Schild aus `assets/icon/aegis-mark-32.png` (erzeugt aus `aegis-mark.svg`).
pub(super) fn title_mark_image() -> egui::ColorImage {
    // Fest eingebettet: Ein Dekodierfehler wäre ein kaputter Build, kein Laufzeitfall.
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../../assets/icon/aegis-mark-32.png"))
        .expect("eingebettetes Mini-Schild ist ein gültiges PNG");
    egui::ColorImage::from_rgba_unmultiplied([icon.width as usize, icon.height as usize], &icon.rgba)
}

/// Seitenleisten-Symbol: Fensterrahmen mit linker Spalte, die sich füllt, wenn die Leiste aufgeht.
fn draw_sidebar_icon(painter: &egui::Painter, c: Pos2, open: f32, color: egui::Color32) {
    let frame = Rect::from_center_size(c, egui::vec2(14.0, 11.0));
    let divider = frame.left() + 4.5;
    if open > 0.0 {
        let column = Rect::from_min_max(frame.left_top(), egui::pos2(divider, frame.bottom()));
        painter.rect_filled(column, Rounding { nw: 2.5, sw: 2.5, ..Rounding::ZERO }, color.gamma_multiply(0.6 * open));
    }
    let stroke = Stroke::new(ICON_STROKE, color);
    painter.rect_stroke(frame, 2.5, stroke);
    painter.line_segment([egui::pos2(divider, frame.top()), egui::pos2(divider, frame.bottom())], stroke);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_mark_is_32_square() {
        assert_eq!(title_mark_image().size, [32, 32]);
    }

    #[test]
    fn update_badge_states() {
        let none = UpdateStatus::None { checked_at: 1 };
        let update = Banner::Update { version: "0.9.0".into() };
        assert_eq!(update_badge(&Banner::Hidden, false, None, false), UpdateBadge::None);
        assert_eq!(update_badge(&Banner::Hidden, true, None, false), UpdateBadge::Checking);
        assert_eq!(update_badge(&Banner::Hidden, false, Some(&none), false), UpdateBadge::UpToDate);
        assert_eq!(update_badge(&Banner::Hidden, true, Some(&none), false), UpdateBadge::Checking);
        // Ein gefundenes Update bleibt sichtbar, auch während erneut geprüft wird.
        assert_eq!(
            update_badge(&update, true, None, false),
            UpdateBadge::Update { version: "0.9.0".into(), dismissed: false }
        );
        assert_eq!(
            update_badge(&update, false, None, true),
            UpdateBadge::Update { version: "0.9.0".into(), dismissed: true }
        );
        let unconfirmed = UpdateStatus::Unconfirmed { checked_at: 1 };
        assert_eq!(update_badge(&Banner::Unconfirmed, false, Some(&unconfirmed), false), UpdateBadge::Stale);
        let failed = Banner::InstallFailed { message: "x".into() };
        assert_eq!(update_badge(&failed, true, None, false), UpdateBadge::InstallFailed);
    }

    #[test]
    fn version_label_matches_cargo() {
        assert_eq!(app_version(), format!("v{}", env!("CARGO_PKG_VERSION")));
    }
}
