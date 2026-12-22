//! Liste der Einträge und der geöffnete Eintrag.

use aegis_core::{Entry, Session};
use aegis_ui::theme;
use eframe::egui::{self, Align, FontId, Layout, Margin, RichText, Rounding, Stroke};
use zeroize::Zeroizing;

use super::{
    widgets::{avatar, strength_bars},
    AegisApp,
};

/// Geöffneter Eintrag. `index` ist `None` für einen neuen Eintrag.
pub(super) struct Editor {
    index: Option<usize>,
    pub(super) entry: Entry,
    /// Stand beim Öffnen, um ungespeicherte Änderungen zu erkennen.
    original: Entry,
    pub(super) reveal: bool,
    confirm_delete: bool,
    confirm_cancel: bool,
}

impl AegisApp {
    pub(super) fn entries_view(&mut self, ui: &mut egui::Ui) {
        let query = self.search.to_lowercase();
        let rows: Vec<(usize, String, String)> = match self.session.as_ref().map(Session::vault) {
            Some(vault) => vault
                .entries
                .iter()
                .enumerate()
                .filter(|(_, e)| {
                    query.is_empty()
                        || e.title.to_lowercase().contains(&query)
                        || e.username.to_lowercase().contains(&query)
                })
                .map(|(i, e)| (i, e.title.clone(), e.username.clone()))
                .collect(),
            None => return,
        };

        let mut open_index = None;
        let mut new_entry = false;
        ui.horizontal(|ui| {
            ui.set_min_height(36.0);
            ui.label(theme::heading("Einträge", 28.0));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add(theme::accent_button("+ Neuer Eintrag")).clicked() {
                    new_entry = true;
                }
                let search = ui.add(
                    egui::TextEdit::singleline(&mut self.search)
                        .hint_text(theme::muted("Suchen", 13.0))
                        .font(FontId::proportional(13.0))
                        .margin(Margin::symmetric(10.0, 9.0))
                        .desired_width(200.0),
                );
                if self.focus_search {
                    search.request_focus();
                    self.focus_search = false;
                }
            });
        });
        ui.add_space(12.0);

        if rows.is_empty() {
            let text = if self.search.is_empty() { "Noch keine Einträge" } else { "Keine Treffer" };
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
                        for (n, (index, title, username)) in rows.iter().enumerate() {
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
                                            ui.label(theme::medium(title.as_str(), 15.0));
                                            ui.label(theme::muted(username.as_str(), 13.0));
                                        });
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            let details = egui::Button::new(RichText::new("Details").size(13.0))
                                                .fill(egui::Color32::TRANSPARENT)
                                                .stroke(Stroke::new(1.0_f32, theme::BORDER))
                                                .min_size(egui::vec2(0.0, 30.0));
                                            if ui.add(details).clicked() {
                                                open_index = Some(*index);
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

        if let Some(index) = open_index {
            self.open_editor(Some(index));
        }
        if new_entry {
            self.open_editor(None);
        }
    }

    pub(super) fn open_editor(&mut self, index: Option<usize>) {
        let entry = match (index, &self.session) {
            (Some(i), Some(session)) => session.vault().entries[i].clone(),
            _ => Entry::default(),
        };
        self.editor = Some(Editor {
            index,
            original: entry.clone(),
            entry,
            reveal: false,
            confirm_delete: false,
            confirm_cancel: false,
        });
    }

    pub(super) fn editor_view(&mut self, ui: &mut egui::Ui) {
        let is_new = self.editor.as_ref().is_none_or(|e| e.index.is_none());
        // Überschrift ist der Eintragstitel, wie im Entwurf.
        let heading = match self.editor.as_ref() {
            Some(e) if !e.entry.title.trim().is_empty() => e.entry.title.clone(),
            _ => "Neuer Eintrag".to_string(),
        };
        let confirm_cancel = self.editor.as_ref().is_some_and(|e| e.confirm_cancel);
        let mut save = false;
        let mut cancel = false;
        let mut delete = false;
        let mut copy = false;

        ui.horizontal(|ui| {
            ui.set_min_height(36.0);
            ui.label(theme::heading(heading, 28.0));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if ui.add(theme::accent_button("Speichern")).clicked() {
                    save = true;
                }
                let label = if confirm_cancel { "Änderungen verwerfen?" } else { "Abbrechen" };
                if ui.add(theme::secondary_button(label)).clicked() {
                    cancel = true;
                }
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

        // Passwort: „Kopieren“ rechts über dem Feld, „Anzeigen“ im Feld.
        ui.horizontal(|ui| {
            ui.label(theme::muted("Passwort", 13.0));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(14.0);
                if ui.add(theme::link_button("Kopieren", theme::ACCENT, 13.0)).clicked() {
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
                    let width = ui.available_width() - 70.0;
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
                        let label = if editor.reveal { "Verbergen" } else { "Anzeigen" };
                        if ui.add(theme::link_button(label, theme::TEXT, 13.0)).clicked() {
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
            if ui.add(theme::link_button(label, theme::DANGER, 14.0)).clicked() {
                if editor.confirm_delete {
                    delete = true;
                } else {
                    editor.confirm_delete = true;
                }
            }
        }

        // Abbrechen mit ungespeicherten Änderungen braucht einen zweiten Klick.
        if cancel {
            if editor.entry != editor.original && !editor.confirm_cancel {
                editor.confirm_cancel = true;
            } else {
                self.editor = None;
                self.status.clear();
            }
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
            self.set_status("Gespeichert", false);
        }
    }

    fn delete_editor_entry(&mut self) {
        let Some(index) = self.editor.as_ref().and_then(|e| e.index) else { return };
        let Some(session) = self.session.as_ref() else { return };
        let mut candidate = session.vault().clone();
        candidate.entries.remove(index);
        if self.commit(candidate) {
            self.editor = None;
            self.set_status("Eintrag gelöscht", false);
        }
    }
}
