//! Liste der Einträge oder nur der Favoriten und der geöffnete Eintrag.

use aegis_core::{Entry, Session};
use aegis_ui::theme;
use eframe::egui::{self, Align, FontId, Layout, Margin, Rounding, Stroke};
use zeroize::{Zeroize, Zeroizing};

use super::{
    widgets::{avatar, bare_icon_button, draw_icon, icon_button, star_button, strength_bars, text_button, Icon},
    AegisApp, Nav,
};

/// Platz für Stern und „Details“ rechts in einer Zeile, samt Abständen.
const ROW_BUTTONS_WIDTH: f32 = 2.0 * (14.0 + 32.0);

/// Geöffneter Eintrag. `index` ist `None` für einen neuen Eintrag.
pub(super) struct Editor {
    index: Option<usize>,
    pub(super) entry: Entry,
    /// Stand beim Öffnen, um ungespeicherte Änderungen zu erkennen.
    original: Entry,
    pub(super) reveal: bool,
    confirm_delete: bool,
    confirm_discard: bool,
}

impl AegisApp {
    pub(super) fn entries_view(&mut self, ui: &mut egui::Ui) {
        let only_favorites = self.nav == Nav::Favorites;
        let query = self.search.to_lowercase();
        let rows: Vec<(usize, String, String, bool)> = match self.session.as_ref().map(Session::vault) {
            Some(vault) => vault
                .entries
                .iter()
                .enumerate()
                .filter(|(_, e)| e.favorite || !only_favorites)
                .filter(|(_, e)| {
                    query.is_empty()
                        || e.title.to_lowercase().contains(&query)
                        || e.username.to_lowercase().contains(&query)
                })
                .map(|(i, e)| (i, e.title.clone(), e.username.clone(), e.favorite))
                .collect(),
            None => return,
        };

        let mut open_index = None;
        let mut toggle_index = None;
        let mut new_entry = false;
        ui.horizontal(|ui| {
            ui.set_min_height(36.0);
            ui.label(theme::heading(if only_favorites { "Favoriten" } else { "Einträge" }, 28.0));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                new_entry = icon_button(ui, Icon::Plus, "Neuer Eintrag", 36.0, true);
                if self.search_open {
                    self.search_field(ui);
                } else if icon_button(ui, Icon::Search, "Suchen", 36.0, false) {
                    self.open_search();
                }
            });
        });
        ui.add_space(12.0);

        if rows.is_empty() {
            let text = match (self.search.is_empty(), only_favorites) {
                (false, _) => "Keine Treffer",
                (true, true) => "Noch keine Favoriten. Klicke bei einem Eintrag auf den Stern.",
                (true, false) => "Noch keine Einträge",
            };
            ui.label(theme::muted(text, 14.0));
        } else {
            theme::scroll_area(ui, |ui| {
                egui::Frame::none()
                    .fill(theme::SURFACE)
                    .stroke(Stroke::new(1.0_f32, theme::BORDER))
                    .rounding(Rounding::same(12.0))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.spacing_mut().item_spacing.y = 0.0;
                        let last = rows.len() - 1;
                        for (n, (index, title, username, favorite)) in rows.iter().enumerate() {
                            // Platzhalter für den Hover-Hintergrund, damit er hinter dem Inhalt liegt.
                            let background = ui.painter().add(egui::Shape::Noop);
                            let row = egui::Frame::none()
                                .inner_margin(Margin::symmetric(16.0, 14.0))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 14.0;
                                        avatar(ui, title);
                                        ui.vertical(|ui| {
                                            ui.spacing_mut().item_spacing.y = 2.0;
                                            // Langer Text endet vor den Knöpfen, statt sie hinauszuschieben.
                                            ui.set_max_width(ui.available_width() - ROW_BUTTONS_WIDTH);
                                            let title = theme::medium(title.as_str(), 15.0);
                                            ui.add(egui::Label::new(title).truncate());
                                            let username = theme::muted(username.as_str(), 13.0);
                                            ui.add(egui::Label::new(username).truncate());
                                        });
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            if icon_button(ui, Icon::Open, "Details", 32.0, false) {
                                                open_index = Some(*index);
                                            }
                                            if star_button(ui, *favorite) {
                                                toggle_index = Some(*index);
                                            }
                                        });
                                    });
                                })
                                .response;

                            let rect = row.rect;
                            if ui.rect_contains_pointer(rect) {
                                let top = if n == 0 { 11.0 } else { 0.0 };
                                let bottom = if n == last { 11.0 } else { 0.0 };
                                let rounding = Rounding { nw: top, ne: top, sw: bottom, se: bottom };
                                ui.painter().set(
                                    background,
                                    egui::epaint::RectShape::filled(rect, rounding, theme::SURFACE_HI),
                                );
                            }
                            if n < last {
                                ui.painter().hline(rect.x_range(), rect.bottom(), Stroke::new(1.0_f32, theme::BORDER));
                            }
                        }
                    });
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
        self.search_open = true;
        self.focus_search = true;
    }

    /// Aufgeklapptes Suchfeld mit Lupe und Kreuz. Klappt ohne Suchtext von selbst wieder zu; mit
    /// Suchtext bleibt es offen, damit immer zu sehen ist, warum Einträge fehlen.
    fn search_field(&mut self, ui: &mut egui::Ui) {
        let id = egui::Id::new("entry_search");
        if std::mem::take(&mut self.focus_search) {
            ui.memory_mut(|m| m.request_focus(id));
        }
        let focused = ui.memory(|m| m.has_focus(id));
        let mut close = false;
        let (rect, _) = ui.allocate_exact_size(egui::vec2(220.0, 36.0), egui::Sense::hover());
        let border = Stroke::new(1.0_f32, if focused { theme::ACCENT } else { theme::BORDER });
        ui.painter().rect(rect, 8.0, theme::SURFACE, border);
        draw_icon(ui.painter(), Icon::Search, egui::pos2(rect.left() + 17.0, rect.center().y), theme::MUTED);

        let cross = egui::Rect::from_min_max(egui::pos2(rect.right() - 32.0, rect.top()), rect.max);
        let cross = ui.interact(cross, id.with("close"), egui::Sense::click());
        cross.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Suche schließen"));
        let color = if cross.hovered() { theme::TEXT } else { theme::MUTED };
        draw_icon(ui.painter(), Icon::Close, cross.rect.center(), color);
        close |= cross.on_hover_text("Suche schließen").clicked();

        let text = egui::Rect::from_min_max(
            egui::pos2(rect.left() + 34.0, rect.top()),
            egui::pos2(rect.right() - 34.0, rect.bottom()),
        );
        let field = egui::TextEdit::singleline(&mut self.search)
            .id(id)
            .frame(false)
            .margin(Margin::ZERO)
            .hint_text(theme::muted("Suchen", 13.0))
            .font(FontId::proportional(13.0))
            .vertical_align(Align::Center);
        let field = ui.put(text, field);
        close |= field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape));
        close |= self.search.is_empty() && !field.has_focus();
        if close {
            self.search.zeroize();
            self.search_open = false;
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
        let mut copy = false;

        ui.horizontal(|ui| {
            ui.set_min_height(36.0);
            ui.spacing_mut().item_spacing.x = 14.0;
            back = icon_button(ui, Icon::Back, "Zurück", 36.0, false);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if ui.add(theme::accent_button("Speichern")).clicked() {
                    save = true;
                }
                if confirm_discard && ui.add(theme::secondary_button("Änderungen verwerfen")).clicked() {
                    discard = true;
                }
                // Zuletzt, damit ein langer Titel vor den Knöpfen endet statt darunter.
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.add(egui::Label::new(theme::heading(heading, 28.0)).truncate());
                });
            });
        });
        ui.add_space(14.0);

        let Some(editor) = self.editor.as_mut() else { return };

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
                ui.add(theme::input(&mut editor.entry.username));
            });
        });
        ui.add_space(14.0);

        // Passwort: „Kopieren“ rechts über dem Feld, das Auge zum Anzeigen im Feld.
        ui.horizontal(|ui| {
            ui.label(theme::muted("Passwort", 13.0));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(14.0);
                if text_button(ui, "Kopieren", theme::ACCENT, 13.0).clicked() {
                    copy = true;
                }
            });
        });
        let password_id = egui::Id::new("entry_password");
        let focused = ui.memory(|m| m.has_focus(password_id));
        egui::Frame::none()
            .fill(theme::SURFACE)
            .stroke(Stroke::new(1.0_f32, if focused { theme::ACCENT } else { theme::BORDER }))
            .rounding(Rounding::same(8.0))
            .inner_margin(Margin::symmetric(14.0, 12.0))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let width = ui.available_width() - 40.0;
                    ui.add(
                        egui::TextEdit::singleline(&mut editor.entry.password)
                            .id(password_id)
                            .frame(false)
                            .margin(Margin::ZERO)
                            .password(!editor.reveal)
                            .font(FontId::monospace(15.0))
                            .desired_width(width),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let (icon, label) =
                            if editor.reveal { (Icon::EyeOff, "Verbergen") } else { (Icon::Eye, "Anzeigen") };
                        if bare_icon_button(ui, icon, label).clicked() {
                            editor.reveal = !editor.reveal;
                        }
                    });
                });
            });
        ui.add_space(4.0);
        strength_bars(ui, &editor.entry.password, 44.0);
        ui.add_space(14.0);

        ui.label(theme::muted("Notizen", 13.0));
        let notes_height = (ui.available_height() - if is_new { 8.0 } else { 40.0 }).max(80.0);
        ui.add(
            egui::TextEdit::multiline(&mut editor.entry.notes)
                .font(FontId::proportional(14.0))
                .margin(Margin::symmetric(14.0, 12.0))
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
            self.status.clear();
        }
        if copy {
            if let Some(editor) = self.editor.as_ref() {
                let secret = Zeroizing::new(editor.entry.password.clone());
                self.copy_secret(ui.ctx(), &secret);
            }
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
