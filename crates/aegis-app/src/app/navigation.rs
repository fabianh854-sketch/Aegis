//! Welche Seite zu sehen ist, wie sie hereinkommt und die Seitenleiste.

use std::time::Instant;

use aegis_ui::{motion, theme};
use eframe::egui::{self, lerp, Align, Id, Layout, Rect, UiBuilder, Vec2};

use super::{
    about::AboutPage,
    restore::Gate,
    update_symbol::UpdateBadge,
    widgets::{nav_button, Icon, HEADER_HEIGHT},
    AegisApp, PAGE_MARGIN,
};

const SIDEBAR_OPEN_WIDTH: f32 = 220.0;
const SIDEBAR_CLOSED_WIDTH: f32 = 56.0;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Nav {
    Entries,
    Favorites,
    Generator,
    Settings,
}

/// Was unter der Titelleiste steht. Jeder Wechsel blendet die neue Seite ein.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Page {
    /// Startbildschirm, auch mit gefundenem Update: Schild und Name bleiben dabei stehen.
    Splash,
    Unlock,
    PinUnlock,
    PinSetup,
    RestoreForm,
    RestoreConfirm,
    Overview(Nav),
    /// „Über Aegis“ unter den Einstellungen.
    About(AboutPage),
    Entry,
}

impl Page {
    /// Sperrbildschirme: Es gibt keine Seitenleiste, und der Tresor ist zu.
    pub(super) fn is_locked(self) -> bool {
        matches!(self, Page::Unlock | Page::PinUnlock | Page::RestoreForm | Page::RestoreConfirm)
    }

    /// Von wo die Seite hereinkommt: Einträge und Unterseiten von rechts und zurück von links, in der
    /// Seitenleiste je nach Richtung von unten oder oben, alles andere leicht von unten.
    pub(super) fn entry_offset(self, previous: Option<Page>) -> Vec2 {
        match (previous, self) {
            (_, Page::Entry) => egui::vec2(28.0, 0.0),
            (Some(Page::Entry), Page::Overview(_))
            | (Some(Page::About(_)), Page::Overview(Nav::Settings) | Page::About(AboutPage::Overview)) => {
                egui::vec2(-28.0, 0.0)
            }
            (_, Page::About(_)) => egui::vec2(28.0, 0.0),
            (Some(Page::Overview(from)), Page::Overview(to)) if (to as u8) < (from as u8) => egui::vec2(0.0, -16.0),
            _ => egui::vec2(0.0, 16.0),
        }
    }
}

/// Zuletzt gezeichnete Seite, seit wann (egui-Zeit) und aus welcher Richtung sie kam.
#[derive(Default)]
pub(super) struct Shown {
    page: Option<Page>,
    pub(super) since: f64,
    offset: Vec2,
}

impl AegisApp {
    pub(super) fn current_page(&self) -> Page {
        if self.session.is_some() {
            return match (self.needs_pin(), &self.editor, &self.about) {
                (true, ..) => Page::PinSetup,
                (false, Some(_), _) => Page::Entry,
                (false, None, Some(about)) => Page::About(about.page),
                (false, None, None) => Page::Overview(self.nav),
            };
        }
        match &self.gate {
            _ if self.updates.splash.is_some() => Page::Splash,
            Some(Gate::Form(_)) => Page::RestoreForm,
            Some(Gate::Backup { .. } | Gate::Unconfirmed { .. }) => Page::RestoreConfirm,
            None if self.pin_lock.is_some() && !self.unlock_form.use_master => Page::PinUnlock,
            None => Page::Unlock,
        }
    }

    /// Zeichnet die aktuelle Seite. Eine neue blendet sich mit einer kleinen Bewegung ein. Die vorige ist
    /// dabei sofort weg und wird nie mitgezeichnet, sonst wären beim Sperren noch Einträge zu sehen.
    pub(super) fn enter_page<R>(&mut self, ui: &mut egui::Ui, draw: impl FnOnce(&mut Self, &mut egui::Ui) -> R) -> R {
        let page = self.current_page();
        if self.shown.page != Some(page) {
            self.shown.offset = page.entry_offset(self.shown.page);
            self.shown.since = ui.input(|i| i.time);
            self.shown.page = Some(page);
        }
        let t = motion::progress(ui.ctx(), self.shown.since, motion::APPEAR);
        motion::shifted(ui, t, self.shown.offset * (1.0 - t), |ui| draw(self, ui))
    }

    /// Zeigt die aktuelle Seite gleich fertig statt eingeblendet, wenn nur wenige Bilder von ihr entstehen.
    pub(super) fn skip_page_entry(&mut self) {
        self.shown = Shown { page: Some(self.current_page()), since: f64::NEG_INFINITY, offset: Vec2::ZERO };
    }

    /// Wird die aktuelle Seite in diesem Durchlauf zum ersten Mal gezeichnet?
    pub(super) fn page_is_new(&self, ctx: &egui::Context) -> bool {
        ctx.input(|i| i.time) == self.shown.since
    }

    pub(super) fn main_view(&mut self, ui: &mut egui::Ui, badge: &UpdateBadge, now: Instant) {
        let rect = ui.max_rect();
        // Der Eintrag hat keine Seitenleiste, die Übersichten schon. Sie gleitet hinaus und wieder herein.
        let editing = self.editor.is_some();
        let open = motion::switch(ui.ctx(), Id::unique("sidebar_open"), self.sidebar_open);
        let shown = motion::switch(ui.ctx(), Id::unique("sidebar_shown"), !editing);
        let sidebar_width = lerp(SIDEBAR_CLOSED_WIDTH..=SIDEBAR_OPEN_WIDTH, open);
        let side = Rect::from_min_size(rect.min, egui::vec2(sidebar_width, rect.height()));
        let mut builder = UiBuilder::new().max_rect(side).layout(Layout::top_down(Align::Min));
        if editing {
            builder = builder.disabled();
        }
        // Immer anlegen, sonst ändern sich die Ids der Felder im Eintrag, sobald die Leiste weg ist.
        let mut side_ui = ui.new_child(builder);
        if shown > 0.0 {
            let offset = egui::vec2(-SIDEBAR_CLOSED_WIDTH * (1.0 - shown), 0.0);
            motion::shifted(&mut side_ui, shown, offset, |ui| self.sidebar(ui, open, badge, now));
        }

        let left = if editing { 0.0 } else { sidebar_width };
        let main = Rect::from_min_max(egui::pos2(rect.left() + left, rect.top()), rect.max);
        let mut area = main.shrink2(egui::vec2(32.0, PAGE_MARGIN));
        if self.editor.is_none() && self.nav == Nav::Generator {
            // Die letzte Zeile bringt unten schon Abstand mit; so passt alles ohne Scrollen.
            area.max.y += 12.0;
        }
        // Eigene Id je Seite, damit sich jede merkt, wie weit sie gerollt ist.
        let page = UiBuilder::new().id_salt(("page", self.nav as u8, self.about.as_ref().map(|a| a.page as u8)));
        let mut main_ui = ui.new_child(page.max_rect(area).layout(Layout::top_down(Align::Min)));
        if self.session.is_none() {
            return;
        }
        self.enter_page(&mut main_ui, |app, ui| {
            if app.editor.is_some() {
                app.editor_view(ui);
            } else if app.about.is_some() {
                app.about_view(ui);
            } else {
                match app.nav {
                    Nav::Entries | Nav::Favorites => app.entries_view(ui),
                    Nav::Generator => app.generator_view(ui),
                    Nav::Settings => app.settings_view(ui),
                }
            }
        });
    }

    /// Seitenleiste. `open` geht von 0 (eingeklappt, nur Symbole) bis 1 (aufgeklappt mit Text).
    fn sidebar(&mut self, ui: &mut egui::Ui, open: f32, badge: &UpdateBadge, now: Instant) {
        let outer = ui.max_rect();
        let left = outer.left() + lerp(10.0..=14.0, open);
        let width = outer.right() - lerp(10.0..=14.0, open) - left;
        let row = |y: f32| Rect::from_min_size(egui::pos2(left, y), egui::vec2(width, 36.0));

        // Auf-/Zuklappen sitzt in der Titelleiste; die Navigation beginnt direkt oben. Die Lupe gibt es nur
        // eingeklappt, beim Aufklappen rücken die übrigen Einträge an ihre Stelle.
        // Der erste Eintrag steht auf der Mitte der Überschrift daneben, „Sperren“ bündig mit dem Inhalt.
        let top = outer.top() + PAGE_MARGIN + (HEADER_HEIGHT - 36.0) / 2.0;
        let pitch = lerp(46.0..=38.0, open);
        let first = top + lerp(pitch..=0.0, open);
        if open < 0.5 {
            let search = ui.scope(|ui| {
                ui.multiply_opacity(1.0 - 2.0 * open);
                nav_button(ui, row(top), false, Icon::Search, "Suchen", 0.0)
            });
            if search.inner && !self.sidebar_open {
                self.nav = Nav::Entries;
                self.about = None;
                self.open_search();
            }
        }
        let selected = motion::glide(ui.ctx(), Id::unique("nav_selected"), f32::from(self.nav as u8));
        ui.painter().rect_filled(row(first + pitch * selected), 8.0, theme::SURFACE_HI);
        let items = [
            (Nav::Entries, Icon::List, "Alle Einträge"),
            (Nav::Favorites, Icon::Star, "Favoriten"),
            (Nav::Generator, Icon::Key, "Passwortgenerator"),
            (Nav::Settings, Icon::Gear, "Einstellungen"),
        ];
        for (nav, icon, label) in items {
            let rect = row(first + pitch * f32::from(nav as u8));
            if nav_button(ui, rect, self.nav == nav, icon, label, open) {
                self.nav = nav;
                self.about = None;
            }
        }

        let lock_row = row(outer.bottom() - PAGE_MARGIN - 36.0);
        self.update_symbol(ui, lock_row.translate(egui::vec2(0.0, -pitch)), open, badge, now);
        if nav_button(ui, lock_row, false, Icon::Exit, "Sperren", open) {
            self.lock(ui.ctx());
        }
    }
}
