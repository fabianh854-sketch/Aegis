//! Alle Meldungen vollständig und mit Uhrzeit: das Ausrufezeichen in der Titelleiste und seine Liste.
//! In der Zeile daneben steht nur kurz die letzte Meldung, danach gleitet sie in das Symbol.

use std::time::{Duration, Instant};

use aegis_ui::{motion, theme, window_buttons};
use eframe::egui::{
    self, Align, Align2, Color32, Id, Layout, Margin, Order, Painter, Pos2, Rect, RichText, Rounding, Sense, Shape,
    Stroke, UiBuilder,
};

use super::{widgets::ICON_STROKE, AegisApp};
use crate::local_time;

/// Platz für das Symbol links neben den Fensterknöpfen.
pub(super) const MARK_WIDTH: f32 = 34.0;
/// So lange bleibt eine unwichtige Meldung in der Liste.
const KEEP_MINOR_FOR: Duration = Duration::from_secs(60);
/// Mehr wichtige Meldungen hebt die Liste nicht auf, die ältesten fallen weg.
const MAX_MESSAGES: usize = 50;
/// So lange pulsiert das Symbol, wenn eine Meldung angekommen ist.
const PULSE: f32 = 0.35;
const LIST_WIDTH: f32 = 400.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Level {
    /// Erledigt, z. B. „Gespeichert“.
    Done,
    /// Eine Eingabe oder Aktion hat nicht geklappt; der Nutzer kann es gleich noch einmal versuchen.
    Hint,
    /// Darf nicht untergehen: bleibt in der Liste, bis der Nutzer sie leert.
    Important,
}

struct Message {
    text: String,
    level: Level,
    /// Datum und Uhrzeit in der Zeitzone des PCs.
    stamp: String,
    since: Instant,
    unread: bool,
}

/// Nur im Arbeitsspeicher, nie auf der Platte. Meldungen nennen keine Einträge und keine Geheimnisse.
#[derive(Default)]
pub(super) struct Messages {
    /// Die neueste zuerst.
    list: Vec<Message>,
    open: bool,
    /// „Alle löschen“ geklickt: Die Liste schließt sich noch weich und wird dann geleert.
    clearing: bool,
    /// Wann zuletzt eine Meldung im Symbol angekommen ist.
    arrived: Option<Instant>,
    /// Stand die Maus zuletzt über der Liste? Dann rollt das Mausrad sie und nicht die Seite.
    pub(super) hovered: bool,
}

impl Messages {
    /// `at` in Unix-Sekunden. Dieselbe Meldung steht nur einmal in der Liste, mit der letzten Uhrzeit.
    pub(super) fn add(&mut self, text: &str, level: Level, at: u64) {
        let stamp = local_time::local(at).unwrap_or_else(|| "Uhrzeit unbekannt".to_string());
        let unread = level == Level::Important && !self.open;
        self.list.retain(|m| m.text != text);
        self.list.insert(0, Message { text: text.to_string(), level, stamp, since: Instant::now(), unread });
        self.list.truncate(MAX_MESSAGES);
    }

    /// Unwichtiges verschwindet von selbst, aber nicht, solange die Liste offen ist und gelesen wird.
    pub(super) fn expire(&mut self, now: Instant) {
        if !self.open {
            self.list.retain(|m| m.level == Level::Important || now.duration_since(m.since) < KEEP_MINOR_FOR);
        }
    }

    /// Beim Sperren ist die Liste sofort zu. Nur Wichtiges ist nach dem Entsperren wieder da.
    pub(super) fn lock(&mut self) {
        let list = if self.clearing { Vec::new() } else { std::mem::take(&mut self.list) };
        *self = Self { list, ..Self::default() };
        self.list.retain(|m| m.level == Level::Important);
    }

    /// Eine Meldung ist aus der Zeile in das Symbol geglitten.
    pub(super) fn arrive(&mut self, now: Instant) {
        self.arrived = Some(now);
    }

    /// Ungelesenes Wichtiges. Was noch in der Zeile steht, färbt das Symbol erst, wenn es dort ankommt.
    fn alarm(&self, in_line: &str) -> bool {
        self.list.iter().any(|m| m.unread && m.text != in_line)
    }

    fn open(&mut self) {
        if std::mem::take(&mut self.clearing) {
            self.list.clear();
        }
        self.open = true;
        self.list.iter_mut().for_each(|m| m.unread = false);
    }

    #[cfg(test)]
    pub(super) fn texts(&self) -> Vec<&str> {
        self.list.iter().map(|m| m.text.as_str()).collect()
    }

    #[cfg(test)]
    pub(super) fn is_open(&self) -> bool {
        self.open
    }
}

/// Mitte des Symbols in der Titelleiste `title`.
pub(super) fn mark_center(title: Rect) -> Pos2 {
    egui::pos2(title.right() - window_buttons::WIDTH - 18.0, title.center().y)
}

impl AegisApp {
    /// Das Ausrufezeichen im Kreis: bei offenem Tresor immer da, rot bei ungelesenem Wichtigem.
    pub(super) fn messages_mark(&mut self, ui: &mut egui::Ui, title: Rect, now: Instant) {
        let ctx = ui.ctx().clone();
        let center = mark_center(title);
        let spot = Rect::from_center_size(center, egui::Vec2::splat(28.0));
        let response = ui.interact(spot, Id::new("messages_mark"), Sense::click());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Meldungen"));

        let over = motion::hover_of(ui, &response);
        let open = motion::switch(&ctx, response.id.with("open"), self.messages.open);
        let in_line = if self.status.is_empty() { "" } else { self.status.as_str() };
        let alarm = motion::switch(&ctx, response.id.with("alarm"), self.messages.alarm(in_line));
        let scale = 1.0 + 0.28 * self.pulse(&ctx, now);
        let color = motion::mix(theme::MUTED, theme::TEXT, over.max(open));
        let color = motion::mix(color, theme::DANGER, alarm);

        let painter = ui.painter();
        painter.rect_filled(spot, 6.0, theme::SURFACE_HI.gamma_multiply(over.max(open)));
        painter.circle_filled(center, 7.5 * scale, theme::DANGER.gamma_multiply(0.18 * alarm));
        painter.circle_stroke(center, 7.0 * scale, Stroke::new(ICON_STROKE, color));
        exclamation(painter, center, 0.8 * scale, color);

        if response.clicked() {
            if self.messages.open {
                self.messages.open = false;
            } else {
                self.messages.open();
                self.status_until = self.status_until.min(now); // steht jetzt in der Liste
            }
        }
        if !self.messages.open {
            response.on_hover_text("Meldungen");
        }
    }

    /// 0 in Ruhe, dazwischen kurz bis 1, nachdem eine Meldung angekommen ist.
    fn pulse(&self, ctx: &egui::Context, now: Instant) -> f32 {
        let total = motion::duration(ctx, PULSE);
        let elapsed = self.messages.arrived.map_or(f32::MAX, |at| now.saturating_duration_since(at).as_secs_f32());
        if elapsed >= total {
            return 0.0;
        }
        ctx.request_repaint();
        (elapsed / total * std::f32::consts::PI).sin()
    }

    /// Die Liste unter dem Symbol. Sie wächst weich aus ihm heraus und schrumpft wieder hinein.
    pub(super) fn messages_list(&mut self, ctx: &egui::Context, title: Rect) {
        let t = motion::switch(ctx, Id::new("messages_list"), self.messages.open);
        if t == 0.0 {
            if std::mem::take(&mut self.messages.clearing) {
                self.messages.list.clear();
            }
            self.messages.hovered = false;
            return;
        }
        let center = mark_center(title);
        let corner = egui::pos2(title.right() - 12.0, title.bottom() + 2.0);
        let area = egui::Area::new(Id::new("messages_area"))
            .order(Order::Foreground)
            .pivot(Align2::RIGHT_TOP)
            .fixed_pos(corner)
            .fade_in(false)
            .enabled(self.messages.open);
        let max_height = ctx.screen_rect().bottom() - corner.y - 16.0;
        let rect = area
            .show(ctx, |ui| {
                motion::toward(ui, t, 0.75 + 0.25 * t, center, |ui| self.messages_card(ui, max_height)).response.rect
            })
            .inner;

        if self.messages.open && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            self.messages.open = false;
        }
        let pointer = ctx.input(|i| i.pointer.interact_pos());
        self.messages.hovered = pointer.is_some_and(|p| rect.contains(p));
        let mark = Rect::from_center_size(center, egui::Vec2::splat(28.0));
        let outside = pointer.is_some_and(|p| !rect.contains(p) && !mark.contains(p));
        if outside && ctx.input(|i| i.pointer.any_pressed()) {
            self.messages.open = false;
        }
    }

    fn messages_card(&mut self, ui: &mut egui::Ui, max_height: f32) -> egui::InnerResponse<()> {
        let shadow = egui::epaint::Shadow {
            offset: egui::vec2(0.0, 6.0),
            blur: 24.0,
            spread: 0.0,
            color: Color32::from_black_alpha(140),
        };
        let card =
            theme::card().shadow(shadow).inner_margin(Margin { bottom: 4.0, ..Margin::same(theme::CARD_PADDING) });
        card.show(ui, |ui| {
            let width = LIST_WIDTH - 2.0 * theme::CARD_PADDING;
            ui.set_width(width);
            ui.spacing_mut().item_spacing = egui::vec2(12.0, 0.0);
            ui.horizontal(|ui| {
                ui.label(theme::medium("Meldungen", 15.0));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let clear = theme::link_button("Alle löschen", theme::MUTED, 13.0);
                    if !self.messages.list.is_empty() && ui.add(clear).clicked() {
                        (self.messages.clearing, self.messages.open) = (true, false);
                    }
                });
            });
            ui.add_space(12.0);
            let rest = egui::vec2(width, max_height - 60.0);
            let mut ui_list = ui.new_child(
                UiBuilder::new()
                    .max_rect(Rect::from_min_size(ui.cursor().min, rest))
                    .layout(Layout::top_down(Align::Min)),
            );
            theme::scroll_area(&mut ui_list, |ui| {
                if self.messages.list.is_empty() {
                    separator(ui);
                    ui.add_space(14.0);
                    ui.label(theme::muted("Keine Meldungen", 14.0));
                    ui.add_space(12.0);
                }
                for message in &self.messages.list {
                    message_row(ui, message);
                }
            });
            ui.advance_cursor_after_rect(ui_list.min_rect());
        })
    }
}

fn separator(ui: &egui::Ui) {
    let top = ui.cursor().top() + 0.5;
    ui.painter().hline(ui.max_rect().x_range(), top, Stroke::new(1.0_f32, theme::BORDER));
}

fn message_row(ui: &mut egui::Ui, message: &Message) {
    separator(ui);
    ui.add_space(14.0);
    ui.horizontal_top(|ui| {
        let (spot, _) = ui.allocate_exact_size(egui::Vec2::splat(28.0), Sense::hover());
        let color = if message.level == Level::Done { theme::ACCENT } else { theme::DANGER };
        ui.painter().circle_filled(spot.center(), 14.0, color.gamma_multiply(0.16));
        if message.level == Level::Done {
            let check = [(-4.0, 0.5), (-1.2, 3.3), (4.4, -3.0)].map(|(x, y)| spot.center() + egui::vec2(x, y));
            ui.painter().add(Shape::line(check.to_vec(), Stroke::new(1.6_f32, color)));
        } else {
            exclamation(ui.painter(), spot.center(), 1.1, color);
        }
        ui.vertical(|ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(&message.text).size(14.0));
            ui.add_space(4.0);
            ui.label(theme::muted(&message.stamp, 13.0));
        });
    });
    ui.add_space(14.0);
}

/// Ausrufezeichen, bei `scale` 1 knapp 10 px hoch.
fn exclamation(painter: &Painter, center: Pos2, scale: f32, color: Color32) {
    let at = |y: f32| center + egui::vec2(0.0, y * scale);
    let width = 2.0 * scale.min(1.0);
    let stem = Rect::from_min_max(at(-4.6) - egui::vec2(width / 2.0, 0.0), at(1.2) + egui::vec2(width / 2.0, 0.0));
    painter.rect_filled(stem, Rounding::same(width / 2.0), color);
    painter.circle_filled(at(4.0), 1.2 * scale, color);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minor_messages_expire_and_important_ones_stay() {
        let mut messages = Messages::default();
        messages.add("Wichtig", Level::Important, 1);
        messages.add("Hinweis", Level::Hint, 2);
        messages.add("Gespeichert", Level::Done, 3);
        assert_eq!(messages.texts(), ["Gespeichert", "Hinweis", "Wichtig"], "die neueste zuerst");
        messages.expire(Instant::now());
        assert_eq!(messages.texts().len(), 3);

        // Offen: nichts verschwindet unter den Augen des Nutzers.
        let later = Instant::now() + KEEP_MINOR_FOR;
        messages.open();
        messages.expire(later);
        assert_eq!(messages.texts().len(), 3);
        messages.open = false;
        messages.expire(later);
        assert_eq!(messages.texts(), ["Wichtig"]);
    }

    #[test]
    fn only_unread_important_messages_raise_the_alarm() {
        let mut messages = Messages::default();
        messages.add("Gespeichert", Level::Done, 1);
        messages.add("Hinweis", Level::Hint, 1);
        assert!(!messages.alarm(""));
        messages.add("Wichtig", Level::Important, 1);
        assert!(!messages.alarm("Wichtig"), "steht noch in der Zeile");
        assert!(messages.alarm("") && messages.alarm("Gespeichert"));
        messages.open();
        assert!(!messages.alarm(""));
        // Kommt dieselbe Meldung noch einmal, ist sie wieder neu, steht aber nur einmal da.
        messages.open = false;
        messages.add("Wichtig", Level::Important, 2);
        assert!(messages.alarm(""));
        assert_eq!(messages.texts(), ["Wichtig", "Hinweis", "Gespeichert"]);
    }

    #[test]
    fn the_list_never_grows_without_limit() {
        let mut messages = Messages::default();
        for k in 0..2 * MAX_MESSAGES {
            messages.add(&format!("Meldung {k}"), Level::Important, 1);
        }
        assert_eq!(messages.texts().len(), MAX_MESSAGES);
        assert_eq!(messages.texts()[0], format!("Meldung {}", 2 * MAX_MESSAGES - 1));
    }
}
