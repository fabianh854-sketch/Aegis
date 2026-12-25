//! Update-Symbol in der Seitenleiste über „Sperren“, aufgeklappt mit Beschreibung, und die Karte, die es
//! beim Klick zeigt. Das Symbol zeigt nur den Stand. Eine Installation startet erst der Knopf in der Karte.

use std::time::Instant;

use aegis_ui::{motion, theme};
use aegis_update::UpdateStatus;
use eframe::egui::{
    self, Align, Align2, Color32, FontId, Id, Layout, Margin, Order, Painter, Pos2, Rect, RichText, Sense, Shape,
    Stroke,
};

use super::{
    messages::pulse,
    status::{fade_in, tuck_away, ARRIVED, ERROR_VISIBLE_FOR, STATUS_VISIBLE_FOR},
    title_bar::{app_version, status_line, StatusLine},
    update_check::{BannerAction, Download},
    widgets::ICON_STROKE,
    AegisApp,
};
use crate::{
    local_time,
    updates::{self, Banner},
};

/// Seitenlänge des Knopfs, so hoch wie die Einträge der Seitenleiste.
pub(super) const SYMBOL_SIZE: f32 = 36.0;
const CARD_WIDTH: f32 = 312.0;

/// Was das Symbol über Updates zeigt.
#[derive(Debug, Hash, PartialEq)]
pub(super) enum UpdateBadge {
    /// Nicht gesucht oder keine Antwort.
    Unknown,
    CheckFailed,
    Checking,
    UpToDate,
    Update {
        version: String,
        dismissed: bool,
    },
    Security {
        version: String,
    },
    /// Lädt, während Aegis benutzbar bleibt.
    Loading {
        version: String,
    },
    /// Geladen und geprüft; es fehlt nur der Neustart.
    Loaded {
        version: String,
    },
    Stale,
    Rejected,
    InstallFailed,
}

impl UpdateBadge {
    /// Leitet den Stand aus Update-Hinweis, laufender Prüfung und letztem Ergebnis ab.
    /// Eine laufende Prüfung verdeckt nie ein gefundenes Update.
    /// Hat der Nutzer sich für das Update entschieden, zählt nur noch, wie weit es ist.
    pub(super) fn new(
        banner: &Banner,
        checking: bool,
        status: Option<&UpdateStatus>,
        dismissed: bool,
        download: Option<&Download>,
    ) -> Self {
        if let Some(download) = download {
            let version = download.version.clone();
            return if download.is_loading() { Self::Loading { version } } else { Self::Loaded { version } };
        }
        match banner {
            Banner::InstallFailed { .. } => Self::InstallFailed,
            Banner::Security { version } => Self::Security { version: version.clone() },
            Banner::Update { version } => Self::Update { version: version.clone(), dismissed },
            Banner::Rejected { .. } => Self::Rejected,
            Banner::Stale { .. } | Banner::Unconfirmed => Self::Stale,
            Banner::Hidden if checking => Self::Checking,
            Banner::Hidden => match status {
                Some(UpdateStatus::None { .. }) => Self::UpToDate,
                Some(UpdateStatus::Error { .. }) => Self::CheckFailed,
                _ => Self::Unknown,
            },
        }
    }

    /// Sagt die Meldung dasselbe wie das Symbol? Im Sperrbildschirm reicht dann das Symbol.
    pub(super) fn says(&self, status: &str) -> bool {
        match self {
            Self::Checking => status == updates::CHECKING_NOTICE,
            Self::UpToDate => status == updates::NO_UPDATE_NOTICE,
            _ => false,
        }
    }

    /// Überschrift der Karte.
    fn title(&self) -> &'static str {
        match self {
            Self::Unknown => "Update-Stand unbekannt",
            Self::CheckFailed => updates::CHECK_FAILED,
            Self::Checking => updates::CHECKING_NOTICE,
            Self::UpToDate => "Aegis ist aktuell",
            Self::Update { .. } => "Update verfügbar",
            Self::Security { .. } => "Sicherheitsupdate verfügbar",
            Self::Loading { .. } => updates::LOADING,
            Self::Loaded { .. } => updates::LOADED,
            Self::Stale => "Update-Status nicht bestätigt",
            Self::Rejected => "Update nicht verifiziert",
            Self::InstallFailed => "Update fehlgeschlagen",
        }
    }

    /// Beschreibung neben dem Symbol in der aufgeklappten Seitenleiste; kurz genug für deren Breite.
    fn label(&self) -> &'static str {
        match self {
            Self::Unknown => "Stand unbekannt",
            Self::CheckFailed => "Prüfung fehlgeschlagen",
            Self::Security { .. } => "Sicherheitsupdate",
            Self::Stale => "Nicht bestätigt",
            Self::Rejected => "Nicht verifiziert",
            _ => self.title(),
        }
    }

    /// Hinweistext beim Überfahren.
    fn summary(&self) -> String {
        match self {
            Self::Update { version, .. } => format!("Update auf v{version} verfügbar"),
            Self::Security { version } => format!("Sicherheitsupdate v{version} verfügbar"),
            _ => self.title().to_string(),
        }
    }
}

/// „Kein Update installiert: …“ neben dem Symbol.
pub(super) struct UpdateNotice {
    error: bool,
    since: Instant,
    /// Ab dann gleitet sie in das Symbol.
    until: Instant,
    /// Wann sie dort angekommen ist.
    arrived: Option<Instant>,
}

impl UpdateNotice {
    pub(super) fn new(error: bool) -> Self {
        let since = Instant::now();
        let until = since + if error { ERROR_VISIBLE_FOR } else { STATUS_VISIBLE_FOR };
        Self { error, since, until, arrived: None }
    }
}

impl AegisApp {
    /// Steht nach dem Neustart kurz rechts neben dem Symbol und gleitet dann hinein, wie die Meldungen in
    /// der Titelleiste.
    pub(super) fn show_update_notice(&mut self, ui: &mut egui::Ui, badge: &UpdateBadge, now: Instant) {
        let (Some(notice), Some(spot)) = (&mut self.updates.notice, self.updates.spot) else { return };
        if notice.arrived.is_some() {
            return;
        }
        if self.updates.open {
            notice.until = notice.until.min(now); // die Karte zeigt dasselbe
        }
        let leaving = tuck_away(ui.ctx(), now, notice.until);
        if leaving >= ARRIVED {
            notice.arrived = Some(now);
            ui.ctx().request_repaint();
            return;
        }
        ui.ctx().request_repaint_after(notice.until.saturating_duration_since(now));
        let line = StatusLine {
            text: &format!("{}: {}", updates::NOTHING_INSTALLED, badge.title()),
            error: notice.error,
            opacity: fade_in(ui.ctx(), now, notice.since),
            leaving: egui::emath::easing::cubic_in_out(leaving),
            goal: symbol_center(spot),
        };
        let end = egui::pos2(ui.max_rect().right(), spot.bottom());
        let area = Rect::from_min_max(spot.right_top() + egui::vec2(6.0, 0.0), end);
        status_line(ui, area, Layout::left_to_right(Align::Center), line);
    }

    /// Das Symbol links in `spot`, bei `open` > 0 mit Beschreibung daneben wie in den anderen Zeilen der
    /// Seitenleiste. Ein Klick irgendwo in `spot` öffnet oder schließt die Karte.
    pub(super) fn update_symbol(
        &mut self,
        ui: &mut egui::Ui,
        spot: Rect,
        open: f32,
        badge: &UpdateBadge,
        now: Instant,
    ) {
        let response = ui.interact(spot, Id::unique("update_symbol"), Sense::click());
        let enabled = ui.is_enabled();
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, enabled, format!("Updates: {}", badge.summary()))
        });
        let over = motion::hover_of(ui, &response);
        let card = motion::switch(ui.ctx(), response.id.with("open"), self.updates.open);
        let lit = over.max(card);
        let color = match badge {
            UpdateBadge::Update { .. } | UpdateBadge::Loaded { .. } => theme::ACCENT,
            UpdateBadge::Security { .. } => theme::DANGER,
            _ => motion::mix(theme::MUTED, theme::TEXT, lit),
        };
        // Ein neues Update fällt durch eine farbige Fläche auf, nach „Später“ nur noch durch die Farbe.
        let calls = matches!(
            badge,
            UpdateBadge::Update { dismissed: false, .. } | UpdateBadge::Security { .. } | UpdateBadge::Loaded { .. }
        );

        // Ein neuer Stand blendet sich ein, statt aufzublitzen.
        let opacity = motion::appear(ui.ctx(), response.id.with("badge"), badge);
        let mut painter = ui.painter().clone();
        // Beim Überfahren wie die anderen Zeilen, bei offener Karte wie die gewählte.
        painter.rect_filled(spot, 8.0, motion::mix(theme::SURFACE, theme::SURFACE_HI, card).gamma_multiply(lit));
        painter.multiply_opacity(opacity);
        if calls {
            painter.rect_filled(spot, 8.0, color.gamma_multiply(0.18));
        }
        let turn = if matches!(badge, UpdateBadge::Checking | UpdateBadge::Loading { .. }) {
            ui.ctx().request_repaint();
            (ui.input(|i| i.time) * 4.0 % std::f64::consts::TAU) as f32
        } else {
            0.0
        };
        let arrived = self.updates.notice.as_ref().and_then(|n| n.arrived);
        draw_symbol(&painter, symbol_center(spot), badge, color, turn, pulse(ui.ctx(), now, arrived));
        if open > 0.0 {
            painter.with_clip_rect(spot.intersect(painter.clip_rect())).text(
                egui::pos2(spot.left() + SYMBOL_SIZE, spot.center().y),
                Align2::LEFT_CENTER,
                badge.label(),
                FontId::proportional(14.0),
                color.gamma_multiply(open),
            );
        }

        if enabled {
            self.updates.spot = Some(spot);
        }
        if response.clicked() {
            self.updates.open = !self.updates.open;
        }
        if !self.updates.open {
            response.on_hover_text(badge.summary());
        }
    }

    /// Die Karte neben dem Symbol. Sie wächst weich aus ihm heraus und schrumpft wieder hinein.
    pub(super) fn update_card(
        &mut self,
        ctx: &egui::Context,
        badge: &UpdateBadge,
        banner: &Banner,
    ) -> Option<BannerAction> {
        let Some(spot) = self.updates.spot.take() else {
            self.updates.open = false; // hier gibt es kein Symbol, z. B. im geöffneten Eintrag
            return None;
        };
        let t = motion::switch(ctx, Id::unique("update_card"), self.updates.open);
        if t == 0.0 {
            return None;
        }
        let area = egui::Area::new(Id::unique("update_area"))
            .order(Order::Foreground)
            .pivot(Align2::LEFT_BOTTOM)
            .fixed_pos(spot.right_bottom() + egui::vec2(14.0, 0.0))
            .fade_in(false)
            .enabled(self.updates.open);
        let card = area
            .show(ctx, |ui| {
                motion::toward(ui, t, 0.75 + 0.25 * t, spot.center(), |ui| self.update_card_content(ui, badge, banner))
            })
            .inner;

        let pointer = ctx.input(|i| i.pointer.interact_pos().filter(|_| i.pointer.any_pressed()));
        let outside = pointer.is_some_and(|p| !card.response.rect.contains(p) && !spot.contains(p));
        let escape = self.updates.open && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        // Nach „Jetzt aktualisieren“ zeigt sie, dass geladen wird.
        let done = card.inner.as_ref().is_some_and(|action| !matches!(action, BannerAction::Install));
        if outside || escape || done {
            self.updates.open = false;
        }
        card.inner
    }

    fn update_card_content(
        &self,
        ui: &mut egui::Ui,
        badge: &UpdateBadge,
        banner: &Banner,
    ) -> egui::InnerResponse<Option<BannerAction>> {
        theme::floating_card(Margin::same(theme::CARD_PADDING)).show(ui, |ui| {
            ui.set_width(CARD_WIDTH - 2.0 * f32::from(theme::CARD_PADDING));
            ui.spacing_mut().item_spacing.y = 4.0;
            let alarming =
                matches!(badge, UpdateBadge::Security { .. } | UpdateBadge::Rejected | UpdateBadge::InstallFailed);
            let color = if alarming { theme::DANGER } else { theme::TEXT };
            ui.label(theme::medium(badge.title(), 15.0).color(color));

            if let UpdateBadge::Update { version, .. }
            | UpdateBadge::Security { version }
            | UpdateBadge::Loading { version }
            | UpdateBadge::Loaded { version } = badge
            {
                versions(ui, version);
            }
            let text = match (updates::banner_note(banner), &self.updates.status) {
                _ if matches!(badge, UpdateBadge::Loading { .. }) => updates::LOADING_CARD_NOTE.to_string(),
                _ if matches!(badge, UpdateBadge::Loaded { .. }) => updates::LOADED_NOTE.to_string(),
                (Some(note), _) => note,
                (None, Some(UpdateStatus::Error { message, .. })) if *badge == UpdateBadge::CheckFailed => {
                    message.clone()
                }
                (None, _) if *badge == UpdateBadge::Unknown => {
                    "In den Einstellungen kannst du nach Updates suchen.".to_string()
                }
                (None, _) => format!("Installiert ist {}.", app_version()),
            };
            ui.label(theme::muted(text, 13.0));

            match badge {
                UpdateBadge::Update { .. } | UpdateBadge::Security { .. } => {
                    ui.add_space(12.0);
                    let later = matches!(badge, UpdateBadge::Update { dismissed: false, .. });
                    return ui.horizontal(|ui| offer(ui, later)).inner;
                }
                UpdateBadge::Loaded { .. } => {
                    ui.add_space(12.0);
                    let restart = ui.add(theme::accent_button("Jetzt neu starten")).clicked();
                    return restart.then_some(BannerAction::Install);
                }
                UpdateBadge::InstallFailed => {
                    ui.add_space(12.0);
                    let read = ui.add(theme::secondary_button("Verstanden")).clicked();
                    return read.then_some(BannerAction::DismissInstallFailure);
                }
                UpdateBadge::Checking | UpdateBadge::Loading { .. } | UpdateBadge::Unknown => {}
                UpdateBadge::UpToDate | UpdateBadge::CheckFailed | UpdateBadge::Stale | UpdateBadge::Rejected => {
                    let checked = self.updates.status.as_ref().and_then(|s| local_time::local(s.checked_at()));
                    if let Some(at) = checked {
                        ui.label(theme::muted(format!("Zuletzt geprüft: {at}"), 13.0));
                    }
                }
            }
            None
        })
    }
}

/// Mitte der Zeichnung: auf einer Höhe mit den Symbolen der anderen Zeilen.
fn symbol_center(spot: Rect) -> Pos2 {
    egui::pos2(spot.left() + SYMBOL_SIZE / 2.0, spot.center().y)
}

fn offer(ui: &mut egui::Ui, later: bool) -> Option<BannerAction> {
    ui.spacing_mut().item_spacing.x = 16.0;
    if ui.add(theme::accent_button("Jetzt aktualisieren")).clicked() {
        return Some(BannerAction::Install);
    }
    let later = later && ui.add(theme::link_button("Später", theme::MUTED, 14.0)).clicked();
    later.then_some(BannerAction::Later)
}

/// Installierte und neue Version mit einem Pfeil dazwischen.
fn versions(ui: &mut egui::Ui, new: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let version = |text: String, color| RichText::new(text).monospace().size(13.0).color(color);
        ui.label(version(app_version(), theme::MUTED));
        let (spot, _) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), Sense::hover());
        let p = |dx: f32, dy: f32| spot.center() + egui::vec2(dx, dy);
        let stroke = Stroke::new(ICON_STROKE, theme::MUTED);
        ui.painter().line_segment([p(-5.5, 0.0), p(5.5, 0.0)], stroke);
        ui.painter().add(Shape::line(vec![p(2.5, -3.0), p(5.5, 0.0), p(2.5, 3.0)], stroke));
        ui.label(version(format!("v{new}"), theme::TEXT));
    });
    ui.add_space(4.0);
}

/// Bei einem Update ein Pfeil in eine Ablage, sonst ein Pfeil im Kreis mit einer kleinen Marke unten rechts.
/// `turn` dreht den Kreis, solange gesucht wird. `scale` ist kurz größer als 1, wenn eine Meldung ankommt.
fn draw_symbol(painter: &Painter, c: Pos2, badge: &UpdateBadge, color: Color32, turn: f32, scale: f32) {
    let stroke = Stroke::new(ICON_STROKE, color);
    let p = |dx: f32, dy: f32| c + egui::vec2(dx, dy) * scale;
    if matches!(badge, UpdateBadge::Update { .. } | UpdateBadge::Security { .. } | UpdateBadge::Loaded { .. }) {
        painter.line_segment([p(0.0, -6.0), p(0.0, 2.0)], stroke);
        painter.add(Shape::line(vec![p(-3.25, -1.25), p(0.0, 2.0), p(3.25, -1.25)], stroke));
        let tray = [(-6.0, 2.5), (-6.0, 4.5), (-5.0, 5.5), (5.0, 5.5), (6.0, 4.5), (6.0, 2.5)];
        painter.add(Shape::line(tray.map(|(x, y)| p(x, y)).to_vec(), stroke));
        return;
    }

    const RADIUS: f32 = 5.6;
    let (sin, cos) = turn.sin_cos();
    let turned = |x: f32, y: f32| p(x * cos - y * sin, x * sin + y * cos);
    // Unten rechts endet der Kreis früher und lässt Platz für die Marke.
    let marked = matches!(
        badge,
        UpdateBadge::UpToDate | UpdateBadge::Stale | UpdateBadge::Rejected | UpdateBadge::InstallFailed
    );
    let (from, to) = (if marked { 1.5 } else { 0.34 }, std::f32::consts::TAU - 0.8);
    let arc = (0..=32).map(|k| egui::lerp(from..=to, k as f32 / 32.0));
    let tip = turned(6.5, -1.5);
    let circle = arc.map(|a| turned(RADIUS * a.cos(), RADIUS * a.sin())).chain([tip]);
    painter.add(Shape::line(circle.collect(), stroke));
    painter.add(Shape::line(vec![turned(6.5, -5.5), tip, turned(2.5, -1.5)], stroke));

    let disc = |text: &str, fill: Color32| {
        painter.circle_filled(p(6.5, 6.5), 5.0 * scale, fill);
        let font = FontId::new(9.0, theme::sans_medium());
        painter.text(p(6.5, 6.5), Align2::CENTER_CENTER, text, font, theme::PANEL);
    };
    match badge {
        UpdateBadge::UpToDate => {
            let check = vec![p(3.0, 5.75), p(5.5, 8.25), p(10.0, 3.0)];
            painter.add(Shape::line(check, Stroke::new(1.75_f32, theme::ACCENT)));
        }
        UpdateBadge::Stale => disc("?", theme::MUTED),
        UpdateBadge::Rejected | UpdateBadge::InstallFailed => disc("!", theme::DANGER),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn badge(banner: &Banner, checking: bool, status: Option<&UpdateStatus>, dismissed: bool) -> UpdateBadge {
        UpdateBadge::new(banner, checking, status, dismissed, None)
    }

    #[test]
    fn a_chosen_update_covers_every_other_state() {
        let version = || "0.9.0".to_string();
        let mut download = Download::start(version(), Box::new(|| None));
        let show = |download: &Download| UpdateBadge::new(&Banner::Unconfirmed, true, None, true, Some(download));
        assert_eq!(show(&download), UpdateBadge::Loading { version: version() });
        download.loaded();
        assert_eq!(show(&download), UpdateBadge::Loaded { version: version() });
    }

    #[test]
    fn update_badge_states() {
        let none = UpdateStatus::None { checked_at: 1 };
        let update = Banner::Update { version: "0.9.0".into() };
        assert_eq!(badge(&Banner::Hidden, false, None, false), UpdateBadge::Unknown);
        assert_eq!(badge(&Banner::Hidden, true, None, false), UpdateBadge::Checking);
        assert_eq!(badge(&Banner::Hidden, false, Some(&none), false), UpdateBadge::UpToDate);
        assert_eq!(badge(&Banner::Hidden, true, Some(&none), false), UpdateBadge::Checking);
        // Ein gefundenes Update bleibt sichtbar, auch während erneut geprüft wird.
        for (checking, dismissed) in [(true, false), (false, true)] {
            let expected = UpdateBadge::Update { version: "0.9.0".into(), dismissed };
            assert_eq!(badge(&update, checking, None, dismissed), expected);
        }
        // Ohne sicheres Ergebnis steht dort nie „aktuell“.
        let unconfirmed = UpdateStatus::Unconfirmed { checked_at: 1 };
        assert_eq!(badge(&Banner::Unconfirmed, false, Some(&unconfirmed), false), UpdateBadge::Stale);
        let error = UpdateStatus::Error { checked_at: 1, message: "offline".into(), during_install: false };
        assert_eq!(badge(&Banner::Hidden, false, Some(&error), false), UpdateBadge::CheckFailed);
        let failed = Banner::InstallFailed { message: "x".into() };
        assert_eq!(badge(&failed, true, None, false), UpdateBadge::InstallFailed);
    }
}
