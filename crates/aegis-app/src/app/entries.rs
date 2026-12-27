//! Liste der Einträge oder nur der Favoriten und der geöffnete Eintrag.

use std::time::Duration;

use aegis_core::{Entry, Session};
use aegis_ui::{motion, theme};
use eframe::egui::{self, lerp, Align, FontId, Id, Layout, Margin, Rect, Sense, Stroke, StrokeKind, UiBuilder};
use zeroize::{Zeroize, Zeroizing};

use super::{
    navigation::Nav,
    widgets::{
        avatar, copy_button, countdown_ring, draw_icon, eye_button, icon_button, star_button, strength_bars,
        text_button, Icon, HEADER_GAP, HEADER_HEIGHT,
    },
    AegisApp,
};

/// Platz für Stern und „Details“ rechts in einer Zeile, samt Abständen.
const ROW_BUTTONS_WIDTH: f32 = 2.0 * (14.0 + 32.0);
/// Höhe eines Feldes der Liste.
const ROW_HEIGHT: f32 = 62.0;
/// Abstand zwischen zwei Feldern.
const ROW_GAP: f32 = 6.0;
/// Von einem Feld zum nächsten. Eine Raste des Mausrads rollt die Liste genau so weit.
const ROW_PITCH: f32 = ROW_HEIGHT + ROW_GAP;
/// So viel später als das vorige erscheint jedes Feld auf einer neuen Seite, in Sekunden.
const ROW_DELAY: f32 = 0.035;
/// Ab diesem Feld kommen alle gleichzeitig, damit eine lange Liste nicht warten lässt.
const LAST_DELAYED_ROW: usize = 8;
/// Breite des aufgeklappten Suchfelds; zugeklappt ist es so groß wie die Lupe.
const SEARCH_WIDTH: f32 = 220.0;

/// Suche in der Liste.
#[derive(Default)]
pub(super) struct Search {
    pub(super) text: String,
    /// Das Suchfeld ist aufgeklappt; sonst steht dort nur die Lupe.
    pub(super) open: bool,
    focus: bool,
}

/// Zeile der Liste. `shown` ist 1, solange der Eintrag passt, und geht sonst gegen 0.
struct Row {
    index: usize,
    title: String,
    username: String,
    favorite: bool,
    matches: bool,
    shown: f32,
}

enum RowClick {
    Details,
    Star,
}

/// Geöffneter Eintrag. `index` ist `None` für einen neuen Eintrag.
pub(super) struct Editor {
    index: Option<usize>,
    pub(super) entry: Entry,
    /// Stand beim Öffnen, um ungespeicherte Änderungen zu erkennen.
    original: Entry,
    pub(super) reveal: bool,
    confirm_delete: bool,
    confirm_discard: bool,
    copied: Option<Copied>,
    /// Wann der Eintrag zum ersten Mal zu sehen war (egui-Zeit). Ab da läuft [`COPY_LOCKED_FOR`].
    shown_at: Option<f64>,
}

#[derive(Clone, Copy, PartialEq)]
enum Field {
    Username,
    Password,
}

/// Zuletzt kopiertes Feld und wann (egui-Zeit). Dessen Knopf zeigt so lange einen Haken.
#[derive(Clone, Copy)]
struct Copied {
    field: Field,
    at: f64,
}

/// So lange bleibt der Haken nach dem Kopieren stehen, in Sekunden.
pub(super) const COPIED_FOR: f64 = 2.0;
/// So lange sind die Knöpfe „Kopieren“ gesperrt, nachdem ein gespeicherter Eintrag geöffnet wurde, in
/// Sekunden. Sonst kopiert der zweite Klick eines Doppelklicks auf „Details“ den Benutzernamen.
const COPY_LOCKED_FOR: f64 = 1.5;

impl AegisApp {
    pub(super) fn entries_view(&mut self, ui: &mut egui::Ui) {
        let only_favorites = self.nav == Nav::Favorites;
        let query = self.search.text.to_lowercase();
        let Some(vault) = self.session.as_ref().map(Session::vault) else { return };
        // Beim Suchen klappen unpassende Zeilen zu und passende wieder auf. Auf einer neuen Seite steht
        // die Liste dagegen sofort richtig da.
        let snap = self.page_is_new(ui.ctx());
        let mut rows = Vec::new();
        for (index, e) in vault.entries.iter().enumerate() {
            let matches = (e.favorite || !only_favorites)
                && (query.is_empty()
                    || e.title.to_lowercase().contains(&query)
                    || e.username.to_lowercase().contains(&query));
            let shown = motion::switch_or_snap(ui.ctx(), Id::unique(("row", only_favorites, index)), matches, snap);
            if shown > 0.0 {
                let (title, username) = (e.title.clone(), e.username.clone());
                rows.push(Row { index, title, username, favorite: e.favorite, matches, shown });
            }
        }

        let mut open_index = None;
        let mut toggle_index = None;
        let mut new_entry = false;
        ui.horizontal(|ui| {
            ui.set_min_height(HEADER_HEIGHT);
            ui.label(theme::page_title(if only_favorites { "Favoriten" } else { "Einträge" }));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                new_entry = icon_button(ui, Icon::Plus, "Neuer Eintrag", 36.0, true);
                self.search_field(ui);
            });
        });
        ui.add_space(HEADER_GAP);

        let opacity = motion::appear(ui.ctx(), Id::unique("list_empty"), rows.is_empty());
        if rows.is_empty() {
            let text = match (self.search.text.is_empty(), only_favorites) {
                (false, _) => "Keine Treffer",
                (true, true) => "Noch keine Favoriten. Klicke bei einem Eintrag auf den Stern.",
                (true, false) => "Noch keine Einträge",
            };
            ui.label(theme::muted(text, 14.0).color(theme::MUTED.gamma_multiply(opacity)));
        } else {
            // Nur so hoch, dass ganze Felder hineinpassen, sonst steht am Rand ein angeschnittenes.
            let mut area = ui.available_rect_before_wrap();
            let visible = ((area.height() + ROW_GAP) / ROW_PITCH).floor().max(1.0);
            area.set_height(visible * ROW_PITCH - ROW_GAP);
            let mut list = ui.new_child(UiBuilder::new().max_rect(area));
            theme::snapping_scroll_area(&mut list, ROW_PITCH, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                // Abstand nur zwischen den Feldern: Unter dem letzten würde er den Scrollbalken zu früh
                // zeigen. Er klappt mit den Feldern zu, damit beim Suchen nichts springt.
                let mut above = 0.0_f32;
                for (n, row) in rows.iter().enumerate() {
                    ui.add_space(ROW_GAP * above * row.shown);
                    above = above.max(row.shown);
                    let delay = motion::duration(ui.ctx(), ROW_DELAY * n.min(LAST_DELAYED_ROW) as f32);
                    let since = self.shown.since + f64::from(delay);
                    let arrived = motion::progress(ui.ctx(), since, motion::APPEAR);
                    match entry_row(ui, row, arrived, area) {
                        Some(RowClick::Details) => open_index = Some(row.index),
                        Some(RowClick::Star) => toggle_index = Some(row.index),
                        None => {}
                    }
                }
            });
        }

        if let Some(index) = toggle_index {
            self.toggle_favorite(index);
        }
        if let Some(index) = open_index {
            self.open_editor(Some(index));
        }
        if new_entry {
            self.open_editor(None);
        }
    }

    fn toggle_favorite(&mut self, index: usize) {
        let Some(session) = self.session.as_ref() else { return };
        let mut candidate = session.vault().clone();
        let entry = &mut candidate.entries[index];
        entry.favorite = !entry.favorite;
        let text = if entry.favorite { "Zu Favoriten hinzugefügt" } else { "Aus Favoriten entfernt" };
        if self.commit(candidate) {
            self.set_saved_status(text);
        }
    }

    pub(super) fn open_search(&mut self) {
        self.search.open = true;
        self.search.focus = true;
    }

    /// Lupe, die sich beim Klick nach links zum Suchfeld mit Kreuz aufzieht. Klappt ohne Suchtext von
    /// selbst wieder zu; mit Suchtext bleibt es offen, damit immer zu sehen ist, warum Einträge fehlen.
    fn search_field(&mut self, ui: &mut egui::Ui) {
        let id = Id::unique("entry_search");
        let open = motion::switch(ui.ctx(), id, self.search.open);
        if open == 0.0 {
            if icon_button(ui, Icon::Search, "Suchen", 36.0, false) {
                self.open_search();
            }
            return;
        }

        // Ein sehr schneller Klick bringt Drücken und Loslassen ins selbe Bild. Ein Feld, das in diesem Bild
        // entsteht, verlöre den Fokus durch das Drücken gleich wieder, deshalb bekommt es ihn erst im nächsten.
        if self.search.focus {
            if ui.input(|i| i.pointer.any_pressed()) {
                ui.ctx().request_repaint();
            } else {
                ui.memory_mut(|m| m.request_focus(id));
                self.search.focus = false;
            }
        }
        let focused = self.search.open && ui.memory(|m| m.has_focus(id));
        let (rect, _) = ui.allocate_exact_size(egui::vec2(lerp(36.0..=SEARCH_WIDTH, open), 36.0), egui::Sense::hover());
        let border = Stroke::new(1.0_f32, if focused { theme::ACCENT } else { theme::BORDER });
        ui.painter().rect(rect, 8.0, theme::SURFACE.gamma_multiply(open), border, StrokeKind::Inside);
        let color = motion::mix(theme::TEXT, theme::MUTED, open);
        draw_icon(ui.painter(), Icon::Search, egui::pos2(rect.left() + 18.0, rect.center().y), color);
        if !self.search.open {
            return; // klappt gerade zu: nur noch Rahmen und Lupe
        }

        // Text und Kreuz stehen von Anfang an an ihrem Platz und werden vom Rahmen freigegeben.
        let full = rect.with_min_x(rect.right() - SEARCH_WIDTH);
        let field = ui.scope(|ui| {
            ui.shrink_clip_rect(rect);
            ui.multiply_opacity(open);
            let mut close = false;
            let cross = full.with_min_x(full.right() - 32.0);
            let cross = ui.interact(cross, id.with("close"), egui::Sense::click());
            cross.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Suche schließen"));
            let color = motion::mix(theme::MUTED, theme::TEXT, motion::hover_of(ui, &cross));
            draw_icon(ui.painter(), Icon::Close, cross.rect.center(), color);
            close |= cross.on_hover_text("Suche schließen").clicked();

            let text = full.with_min_x(full.left() + 34.0).with_max_x(full.right() - 34.0);
            let field = egui::TextEdit::singleline(&mut self.search.text)
                .id(id)
                .frame(egui::Frame::NONE)
                .hint_text(theme::muted("Suchen", 14.0))
                .font(FontId::proportional(14.0))
                .align(egui::Align2::LEFT_CENTER);
            let field = ui.put(text, field);
            close |= field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape));
            close || (self.search.text.is_empty() && !field.has_focus() && !self.search.focus)
        });
        if field.inner {
            self.search.text.zeroize();
            self.search.open = false;
            ui.ctx().request_repaint();
        }
    }

    pub(super) fn open_editor(&mut self, index: Option<usize>) {
        let mut entry = Entry::default();
        match (index, &self.session) {
            (Some(i), Some(session)) => entry = session.vault().entries[i].clone(),
            // Unter „Favoriten“ angelegt, soll der Eintrag dort auch erscheinen.
            _ => entry.favorite = self.nav == Nav::Favorites,
        }
        self.editor = Some(Editor {
            index,
            original: entry.clone(),
            entry,
            reveal: false,
            confirm_delete: false,
            confirm_discard: false,
            copied: None,
            shown_at: None,
        });
    }

    pub(super) fn editor_view(&mut self, ui: &mut egui::Ui) {
        let is_new = self.editor.as_ref().is_none_or(|e| e.index.is_none());
        // Überschrift ist der Eintragstitel, wie im Entwurf.
        let heading = match self.editor.as_ref() {
            Some(e) if !e.entry.title.trim().is_empty() => e.entry.title.clone(),
            _ => "Neuer Eintrag".to_string(),
        };
        let confirm_discard = self.editor.as_ref().is_some_and(|e| e.confirm_discard);
        let mut save = false;
        let mut back = false;
        let mut discard = false;
        let mut delete = false;
        let mut copy = None;

        ui.horizontal(|ui| {
            ui.set_min_height(HEADER_HEIGHT);
            ui.spacing_mut().item_spacing.x = 14.0;
            back = icon_button(ui, Icon::Back, "Zurück", 36.0, false);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if ui.add(theme::accent_button("Speichern")).clicked() {
                    save = true;
                }
                let opacity = motion::switch(ui.ctx(), Id::unique("confirm_discard"), confirm_discard);
                if confirm_discard {
                    ui.scope(|ui| {
                        ui.multiply_opacity(opacity);
                        discard = ui.add(theme::secondary_button("Änderungen verwerfen")).clicked();
                    });
                }
                // Zuletzt, damit ein langer Titel vor den Knöpfen endet statt darunter.
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.add(egui::Label::new(theme::page_title(heading)).truncate());
                });
            });
        });
        ui.add_space(HEADER_GAP);

        let Some(editor) = self.editor.as_mut() else { return };

        let now = ui.input(|i| i.time);
        editor.copied = editor.copied.filter(|c| now - c.at < COPIED_FOR);
        if let Some(copied) = editor.copied {
            ui.ctx().request_repaint_after(Duration::from_secs_f64(copied.at + COPIED_FOR - now));
        }
        // Anteil der Kopiersperre, der noch läuft, von 1 bis 0. Ein neuer Eintrag hat keine.
        let shown_at = *editor.shown_at.get_or_insert(now);
        let locked = if is_new { 0.0 } else { (1.0 - (now - shown_at) / COPY_LOCKED_FOR).max(0.0) as f32 };
        if locked > 0.0 {
            ui.ctx().request_repaint();
        }
        // Die Nummer des Eintrags gehört zur Id, damit der Haken nicht beim nächsten Eintrag nachwirkt.
        let index = editor.index;
        let copied = editor.copied.map(|c| c.field);
        let done = |ctx: &egui::Context, field| {
            motion::morph(ctx, Id::unique(("copied", index, field as u8)), copied == Some(field))
        };

        // Titel und Benutzername nebeneinander, 20 px Abstand.
        let gap = 20.0;
        let column = (ui.available_width() - gap) / 2.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            ui.vertical(|ui| {
                ui.set_width(column);
                ui.label(theme::muted("Titel", 13.0));
                ui.add(theme::input(&mut editor.entry.title));
            });
            ui.vertical(|ui| {
                ui.set_width(column);
                ui.label(theme::muted("Benutzername", 13.0));
                let empty = editor.entry.username.is_empty();
                let done = done(ui.ctx(), Field::Username);
                if field_with_copy(ui, "Benutzername kopieren", empty, locked, done, |ui| {
                    ui.add(theme::input(&mut editor.entry.username));
                }) {
                    copy = Some(Field::Username);
                }
            });
        });
        ui.add_space(14.0);

        // Das Auge zum Anzeigen steht im Feld, „Kopieren“ wie beim Benutzernamen daneben.
        ui.label(theme::muted("Passwort", 13.0));
        let password_id = Id::unique("entry_password");
        let focused = ui.memory(|m| m.has_focus(password_id));
        let empty = editor.entry.password.is_empty();
        let done = done(ui.ctx(), Field::Password);
        if field_with_copy(ui, "Passwort kopieren", empty, locked, done, |ui| {
            let border = if focused { theme::ACCENT } else { theme::BORDER };
            theme::outlined(theme::SURFACE, border, 8, Margin::symmetric(14, 12)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let width = ui.available_width() - 40.0;
                    ui.add(
                        egui::TextEdit::singleline(&mut editor.entry.password)
                            .id(password_id)
                            .frame(egui::Frame::NONE)
                            .password(!editor.reveal)
                            .font(FontId::monospace(15.0))
                            .desired_width(width),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if eye_button(ui, editor.reveal) {
                            editor.reveal = !editor.reveal;
                        }
                    });
                });
            });
        }) {
            copy = Some(Field::Password);
        }
        strength_bars(ui, &editor.entry.password);
        ui.add_space(14.0);

        ui.label(theme::muted("Notizen", 13.0));
        // Bis zum unteren Rand, bei vorhandenen Einträgen abzüglich „Löschen“ (18 px) und 20 px Abstand.
        let notes_height = (ui.available_height() - if is_new { 0.0 } else { 38.0 }).max(80.0);
        ui.add(
            egui::TextEdit::multiline(&mut editor.entry.notes)
                .font(FontId::proportional(15.0))
                .margin(Margin::symmetric(14, 12))
                .desired_width(f32::INFINITY)
                .min_size(egui::vec2(0.0, notes_height)),
        );

        if !is_new {
            ui.add_space(12.0);
            let label = if editor.confirm_delete { "Wirklich löschen?" } else { "Löschen" };
            if text_button(ui, label, theme::DANGER, 14.0).clicked() {
                if editor.confirm_delete {
                    delete = true;
                } else {
                    editor.confirm_delete = true;
                }
            }
        }

        // Der Pfeil verwirft nie ungespeicherte Änderungen, auch nicht bei einem Doppelklick. Gibt es
        // welche, erscheint neben „Speichern“ ein eigener Knopf zum Verwerfen.
        let changed = editor.entry != editor.original;
        editor.confirm_discard = changed && (editor.confirm_discard || back);
        if discard || (back && !changed) {
            self.editor = None;
            self.status.text.clear();
        }
        if let (Some(field), Some(editor)) = (copy, self.editor.as_mut()) {
            editor.copied = Some(Copied { field, at: now });
            // Auch der Benutzername geht geschützt in die Zwischenablage, wie bei Strg+C.
            let secret = Zeroizing::new(match field {
                Field::Username => editor.entry.username.clone(),
                Field::Password => editor.entry.password.clone(),
            });
            self.copy_secret(ui.ctx(), &secret);
        }
        if save {
            self.save_editor();
        }
        if delete {
            self.delete_editor_entry();
        }
    }

    /// Schreibt den Eintrag auf einer Kopie des Vaults und übernimmt ihn erst nach erfolgreichem Speichern.
    pub(super) fn save_editor(&mut self) {
        let Some(editor) = self.editor.as_ref() else { return };
        if editor.entry.title.trim().is_empty() {
            self.set_status("Bitte einen Titel eingeben", true);
            return;
        }
        let Some(session) = self.session.as_ref() else { return };
        let mut candidate = session.vault().clone();
        let entry = editor.entry.clone();
        match editor.index {
            Some(i) => candidate.entries[i] = entry,
            None => candidate.entries.push(entry),
        }
        if self.commit(candidate) {
            self.editor = None;
            self.set_saved_status("Gespeichert");
        }
    }

    fn delete_editor_entry(&mut self) {
        let Some(index) = self.editor.as_ref().and_then(|e| e.index) else { return };
        let Some(session) = self.session.as_ref() else { return };
        let mut candidate = session.vault().clone();
        candidate.entries.remove(index);
        if self.commit(candidate) {
            self.editor = None;
            self.set_saved_status("Eintrag gelöscht");
        }
    }
}

/// Eingabefeld mit einem gleich hohen Knopf „Kopieren“ rechts daneben. Meldet einen Klick darauf.
/// Bei leerem Feld ist der Knopf ausgegraut, ebenso während der Sperre: `locked` ist ihr Anteil, der noch
/// läuft, und erscheint als Ring um das Symbol. `done` siehe [`copy_button`].
fn field_with_copy(
    ui: &mut egui::Ui,
    label: &str,
    empty: bool,
    locked: f32,
    done: f32,
    field: impl FnOnce(&mut egui::Ui),
) -> bool {
    const GAP: f32 = 8.0;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = GAP;
        let width = ui.available_width() - theme::FIELD_HEIGHT - GAP;
        ui.vertical(|ui| {
            ui.set_width(width);
            field(ui);
        });
        let button = ui.add_enabled_ui(!empty && locked == 0.0, |ui| copy_button(ui, label, done));
        // Außerhalb des gesperrten Bereichs gezeichnet, damit der Ring nicht mit verblasst.
        if !empty && locked > 0.0 {
            countdown_ring(ui.painter(), button.response.rect.center(), locked);
        }
        button.inner
    })
    .inner
}

/// Zeichnet einen Eintrag als eigenes Feld und meldet einen Klick auf Stern oder „Details“; ein
/// Doppelklick auf das Feld zählt wie „Details“. `arrived` geht von 0 bis 1, während das Feld auf einer
/// neuen Seite von unten an seinen Platz gleitet. `area` ist der sichtbare Teil der Liste: Beim Scrollen
/// erscheinen und verschwinden die Felder an seinem Rand.
fn entry_row(ui: &mut egui::Ui, row: &Row, arrived: f32, area: Rect) -> Option<RowClick> {
    let top = ui.cursor().min;
    let full = Rect::from_min_size(top, egui::vec2(ui.available_width(), ROW_HEIGHT));
    let rect = full.with_max_y(top.y + ROW_HEIGHT * row.shown);
    let content = full.shrink2(egui::vec2(16.0, 11.0));
    let mut ui_row = ui.new_child(UiBuilder::new().max_rect(content).layout(Layout::left_to_right(Align::Center)));
    if row.shown < 1.0 {
        ui_row.shrink_clip_rect(rect);
        ui_row.multiply_opacity(row.shown);
    }
    ui.advance_cursor_after_rect(rect);

    // Wie weit das Feld über den Rand der Liste hinausragt, von 0 bis 1.
    let above = ((area.top() - rect.top()) / ROW_HEIGHT).clamp(0.0, 1.0);
    let below = ((rect.bottom() - area.bottom()) / ROW_HEIGHT).clamp(0.0, 1.0);
    let edge = egui::emath::easing::cubic_out(1.0 - above.max(below));
    let offset = egui::vec2(0.0, 14.0 * (1.0 - arrived));
    let click = motion::shifted(&mut ui_row, arrived * edge, offset, |ui| {
        let pointed = row.matches && ui.rect_contains_pointer(rect);
        let over = motion::hover(ui.ctx(), Id::unique(("row_hover", row.index)), pointed);
        let fill = motion::mix(theme::SURFACE, theme::SURFACE_HI, over);
        let border = motion::mix(theme::BORDER, theme::MUTED, 0.45 * over);
        // Der Rahmen liegt ganz innen, damit der Abstand stimmt.
        ui.painter().rect(rect, 10.0, fill, Stroke::new(1.0_f32, border), StrokeKind::Inside);

        // Vor dem Inhalt angelegt, liegt die Fläche unten: Stern und „Details“ behalten ihre Klicks.
        // Ohne `FOCUSABLE`, denn Tab und Enter öffnen über „Details“.
        let surface = ui.interact(rect, Id::unique(("row_open", row.index)), Sense::CLICK);
        surface.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Mit Doppelklick öffnen"));
        // Titel und Benutzername liegen darüber und lassen sich markieren, sie melden den Doppelklick selbst.
        let mut double = surface.double_clicked();

        ui.spacing_mut().item_spacing.x = 14.0;
        avatar(ui, &row.title);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            // Langer Text endet vor den Knöpfen, statt sie hinauszuschieben.
            ui.set_max_width(ui.available_width() - ROW_BUTTONS_WIDTH);
            // Ohne Benutzername rückt der Titel in die Mitte: die halbe zweite Zeile darüber und darunter.
            let line = ui.fonts_mut(|f| f.row_height(&FontId::proportional(13.0))) + ui.spacing().item_spacing.y;
            let space = if row.username.is_empty() { line / 2.0 } else { 0.0 };
            ui.add_space(space);
            double |= ui.add(egui::Label::new(theme::medium(row.title.as_str(), 15.0)).truncate()).double_clicked();
            if row.username.is_empty() {
                ui.add_space(space);
            } else {
                double |=
                    ui.add(egui::Label::new(theme::muted(row.username.as_str(), 13.0)).truncate()).double_clicked();
            }
        });
        let mut click = double.then_some(RowClick::Details);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if icon_button(ui, Icon::Open, "Details", 32.0, false) {
                click = Some(RowClick::Details);
            }
            if star_button(ui, row.index, row.favorite) {
                click = Some(RowClick::Star);
            }
        });
        click
    });
    // Ein Feld, das gerade zuklappt, nimmt keine Klicks mehr an.
    click.filter(|_| row.matches)
}
