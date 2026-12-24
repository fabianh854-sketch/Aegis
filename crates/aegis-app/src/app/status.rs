//! Die letzte Meldung: kurz in der Titelleiste, im Sperrbildschirm beim Formular. Die Liste aller Meldungen
//! steht in `messages`.

use std::time::{Duration, Instant};

use aegis_ui::{motion, theme};
use eframe::egui::{self, Id, Vec2};

use super::{messages::Level, widgets::lock_text, AegisApp};

/// So lange steht eine Meldung in der Titelleiste, bevor sie in das Symbol daneben gleitet.
pub(super) const STATUS_VISIBLE_FOR: Duration = Duration::from_secs(4);
/// Fehler und Warnungen brauchen länger zum Lesen.
pub(super) const ERROR_VISIBLE_FOR: Duration = Duration::from_secs(8);
/// Auf dem letzten Stück ist die gleitende Meldung schon unsichtbar klein; dann antwortet gleich das Symbol.
pub(super) const ARRIVED: f32 = 0.85;
/// Hinweis, wenn der letzte Stand nicht gemerkt werden konnte.
pub(super) const NOT_REMEMBERED: &str = "Der Stand konnte nicht gemerkt werden, ältere Dateien fallen gerade nicht auf";

/// Letzte Meldung.
pub(super) struct Status {
    /// Vollständig, wie im Sperrbildschirm.
    pub(super) text: String,
    /// Kurze Fassung für die Titelleiste.
    pub(super) short: String,
    pub(super) error: bool,
    at: Instant,
    /// Ab dann gleitet sie aus der Titelleiste in das Symbol.
    pub(super) until: Instant,
    /// Letzte Fehlermeldung: Im Sperrbildschirm wackelt dann das Eingabefeld.
    pub(super) error_at: Option<Instant>,
}

impl Default for Status {
    fn default() -> Self {
        let now = Instant::now();
        Self { text: String::new(), short: String::new(), error: false, at: now, until: now, error_at: None }
    }
}

/// Deckkraft einer Meldung, die seit `since` da ist.
pub(super) fn fade_in(ctx: &egui::Context, now: Instant, since: Instant) -> f32 {
    let fade = motion::duration(ctx, motion::APPEAR);
    if fade <= 0.0 {
        return 1.0;
    }
    let opacity = now.duration_since(since).as_secs_f32() / fade;
    if opacity < 1.0 {
        ctx.request_repaint();
    }
    opacity.min(1.0)
}

/// Weg einer Meldung in ihr Symbol: 0 bis `until`, danach bis 1.
pub(super) fn tuck_away(ctx: &egui::Context, now: Instant, until: Instant) -> f32 {
    let Some(moving) = now.checked_duration_since(until) else { return 0.0 };
    let total = motion::duration(ctx, motion::TUCK_AWAY);
    if total <= 0.0 {
        return 1.0;
    }
    ctx.request_repaint();
    (moving.as_secs_f32() / total).min(1.0)
}

impl AegisApp {
    /// Meldung nach erfolgreichem Speichern. Ließ sich der Stand nicht merken, ist das wichtiger.
    pub(super) fn set_saved_status(&mut self, text: &str) {
        if self.session.as_ref().is_some_and(|s| !s.is_remembered()) {
            self.warn(format!("{text}, Stand nicht gemerkt"), format!("{text}. {NOT_REMEMBERED}"));
        } else {
            self.set_status(text, false);
        }
    }

    /// Kurze Meldung, die auch in der Titelleiste ganz zu lesen ist.
    pub(super) fn set_status(&mut self, text: impl Into<String>, error: bool) {
        let text = text.into();
        self.report(text.clone(), text, if error { Level::Hint } else { Level::Done });
    }

    /// Wichtige Meldung, die in der Liste bleibt. `short` steht in der Titelleiste, `text` in der Liste.
    pub(super) fn warn(&mut self, short: impl Into<String>, text: impl Into<String>) {
        self.report(short, text, Level::Important);
    }

    pub(super) fn report(&mut self, short: impl Into<String>, text: impl Into<String>, level: Level) {
        self.status.text = text.into();
        self.status.short = short.into();
        self.status.error = level != Level::Done;
        self.status.at = Instant::now();
        self.status.until = self.status.at + if self.status.error { ERROR_VISIBLE_FOR } else { STATUS_VISIBLE_FOR };
        if self.status.error {
            self.status.error_at = Some(self.status.at);
        }
        // Was im Sperrbildschirm beim Formular steht, muss danach nicht noch einmal in der Liste stehen.
        if self.session.is_some() || level == Level::Important {
            self.messages.add(&self.status.text, level, aegis_update::now());
        }
    }

    /// Deckkraft der Meldung in der Titelleiste beim Einblenden.
    pub(super) fn status_opacity(&self, ctx: &egui::Context, now: Instant) -> f32 {
        if self.status.text.is_empty() {
            return 1.0;
        }
        fade_in(ctx, now, self.status.at)
    }

    /// 0, solange die Meldung in der Titelleiste steht, bis 1, wenn sie im Symbol angekommen ist.
    pub(super) fn status_leaving(&self, ctx: &egui::Context, now: Instant) -> f32 {
        if self.session.is_none() {
            return 0.0; // im Sperrbildschirm bleibt sie beim Formular stehen
        }
        tuck_away(ctx, now, self.status.until)
    }

    /// Meldung oder Hinweis unter dem Formular eines Sperrbildschirms, neu eingeblendet mit jeder Meldung.
    pub(super) fn lock_message(&self, ui: &mut egui::Ui, text: &str, error: bool) {
        let opacity = motion::appear(ui.ctx(), Id::unique("lock_message"), self.status.at);
        let color = if error { theme::DANGER } else { theme::MUTED };
        ui.scope(|ui| {
            ui.multiply_opacity(opacity);
            lock_text(ui, text, 13.0, color);
        });
    }

    /// Versatz für das Eingabefeld der Sperrbildschirme, das nach jeder Fehlermeldung kurz wackelt.
    pub(super) fn error_shake(&self, ctx: &egui::Context) -> Vec2 {
        egui::vec2(motion::shake(ctx, Id::unique("lock_shake"), self.status.error_at), 0.0)
    }
}
