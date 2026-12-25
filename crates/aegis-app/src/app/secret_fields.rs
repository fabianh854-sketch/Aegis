//! Eingabefelder für Master-Passwort, PIN und Notfallcode, das Löschen ihres Textverlaufs und
//! geschütztes Kopieren.

use std::time::{Duration, Instant};

use aegis_core::tidy_code;
use aegis_ui::theme;
use eframe::egui::{self, text::CCursor, text::CCursorRange, FontId, Margin};
use zeroize::Zeroizing;

use super::AegisApp;

/// So lange bleibt ein kopiertes Geheimnis in der Zwischenablage.
pub(super) const CLIPBOARD_CLEAR_AFTER: Duration = Duration::from_secs(30);

/// Feste Ids der Master-Passwort-Felder. Ihr egui-Zustand (Undo-Verlauf mit Klartextkopien)
/// wird über diese Ids gelöscht, sobald die App das Passwort selbst verwirft.
pub(super) const UNLOCK_PASSWORD_ID: &str = "unlock_password";
pub(super) const UNLOCK_CONFIRM_ID: &str = "unlock_confirm";
pub(super) const CURRENT_MASTER_ID: &str = "current_master";
pub(super) const NEW_MASTER_ID: &str = "new_master";
pub(super) const NEW_MASTER_CONFIRM_ID: &str = "new_master_confirm";
pub(super) const UNLOCK_PIN_ID: &str = "unlock_pin";
pub(super) const CURRENT_PIN_ID: &str = "current_pin";
/// Master-Passwort statt der vergessenen PIN beim Ändern der PIN.
pub(super) const PIN_MASTER_ID: &str = "pin_master";
pub(super) const NEW_PIN_ID: &str = "new_pin";
pub(super) const NEW_PIN_CONFIRM_ID: &str = "new_pin_confirm";
/// Notfallcode im Sperrbildschirm und beim Wiederherstellen.
pub(super) const UNLOCK_CODE_ID: &str = "unlock_code";
pub(super) const EXTRA_KEY_MASTER_ID: &str = "extra_key_master";
pub(super) const EXTRA_KEY_PIN_ID: &str = "extra_key_pin";
/// Abtippen des neuen Notfallcodes.
pub(super) const EXTRA_KEY_CODE_ID: &str = "extra_key_code";

/// Passwortfeld wie im Entwurf: 44 px hoch, Punkte in Monospace.
/// Die feste `id` erlaubt, den Zustand des Felds später mit [`forget_text_edits`] zu löschen.
pub(super) fn password_input<'t>(text: &'t mut String, id: &str) -> egui::TextEdit<'t> {
    egui::TextEdit::singleline(text)
        .id(egui::Id::unique(id))
        .password(true)
        .font(FontId::monospace(15.0))
        .margin(Margin::symmetric(14, 12))
        .desired_width(f32::INFINITY)
}

/// Platzhalter in einem leeren Passwort- oder PIN-Feld, in derselben Schrift wie die Eingabe.
pub(super) fn secret_hint(text: &str) -> egui::RichText {
    theme::muted(text, 15.0).monospace()
}

/// PIN-Feld: wie das Passwortfeld, der Aufrufer behält nach jeder Änderung nur die Ziffern
/// ([`keep_digits`]). Absichtlich ohne Längengrenze: Sie würde eingefügten Text still kürzen, und
/// gespeichert würde eine andere PIN als gedacht. Zu lange PINs lehnt die Prüfung mit einer Meldung ab.
pub(super) fn pin_input<'t>(text: &'t mut String, id: &str) -> egui::TextEdit<'t> {
    password_input(text, id)
}

/// Entfernt alles außer Ziffern (z. B. eingefügter Text mit Leerzeichen).
pub(super) fn keep_digits(text: &mut String) {
    text.retain(|c| c.is_ascii_digit());
}

const GROUP: usize = 4;
const GROUPS_PER_LINE: usize = 4;

/// Notfallcode in zwei Zeilen zu vier Gruppen, so wie er auch angezeigt wird.
pub(super) fn grouped_code(code: &str) -> Zeroizing<String> {
    let mut text = Zeroizing::new(String::with_capacity(code.len() + code.len() / GROUP));
    for (i, c) in code.chars().enumerate() {
        if i > 0 && i % GROUP == 0 {
            text.push(if i % (GROUP * GROUPS_PER_LINE) == 0 { '\n' } else { ' ' });
        }
        text.push(c);
    }
    text
}

/// Feld für den Notfallcode. Die Eingabe wird beim Tippen in Gruppen aufgeteilt. Sie bleibt lesbar, damit
/// man sie mit dem Zettel vergleichen kann, lässt sich aber nicht kopieren; ohne `paste` auch nicht
/// einfügen, weil nur Abtippen zeigt, dass der Zettel stimmt. `true`, wenn Enter gedrückt wurde.
pub(super) fn code_field(
    ui: &mut egui::Ui,
    enabled: bool,
    text: &mut Zeroizing<String>,
    id: &str,
    paste: bool,
) -> bool {
    let id = egui::Id::unique(id);
    let mut enter = false;
    if ui.memory(|m| m.has_focus(id)) {
        ui.input_mut(|i| {
            i.events.retain(|event| match event {
                egui::Event::Copy | egui::Event::Cut => false,
                egui::Event::Paste(_) => paste,
                _ => true,
            });
            enter = i.consume_key(egui::Modifiers::NONE, egui::Key::Enter);
        });
    }
    let field = egui::TextEdit::multiline(&mut **text)
        .id(id)
        .font(FontId::monospace(15.0))
        .margin(Margin::symmetric(14, 12))
        .desired_rows(2)
        .desired_width(f32::INFINITY);
    let mut output = ui.add_enabled_ui(enabled, |ui| field.show(ui)).inner;
    if output.response.changed() {
        let cursor = output.cursor_range.map_or(usize::MAX, |range| range.primary.index.0);
        let before = tidy_code(&Zeroizing::new(text.chars().take(cursor).collect::<String>())).len();
        *text = grouped_code(&tidy_code(text));
        // Der Cursor bleibt hinter demselben Zeichen, auch wenn davor eine Lücke dazugekommen ist.
        let at = CCursor::new(before + before.saturating_sub(1) / GROUP);
        output.state.cursor.set_char_range(Some(CCursorRange::one(at)));
        output.state.store(ui.ctx(), id);
    }
    hide_from_other_programs(ui.ctx(), id, &output.galley);
    enter && enabled
}

/// Gibt Vorleseprogrammen und anderen Programmen, die Fenster auslesen, nur Punkte statt des Texts. Windows
/// legt für sie Kopien an, die Aegis nicht löschen kann; egui verdeckt von sich aus nur Passwortfelder.
fn hide_from_other_programs(ctx: &egui::Context, field: egui::Id, text: &egui::Galley) {
    let hidden = |c: char| if c.is_whitespace() { c } else { '•' };
    ctx.accesskit_node_builder(field, |node| {
        node.set_role(egui::accesskit::Role::PasswordInput);
        node.set_value(text.text().chars().map(hidden).collect::<String>());
    });
    for (i, row) in text.rows.iter().enumerate() {
        let line: String =
            row.glyphs.iter().map(|glyph| hidden(glyph.chr)).chain(row.ends_with_newline.then_some('\n')).collect();
        // Je Zeile ein Abschnitt; einen zweiten hätte sie erst ab 256 Zeichen.
        ctx.accesskit_node_builder(field.with(i).with(0_usize), |node| {
            node.set_character_lengths(line.chars().map(|c| c.len_utf8() as u8).collect::<Vec<_>>());
            node.set_value(line);
        });
    }
}

/// Andere Programme dürfen über die Bedienungshilfen von Windows keinen Text in Felder schreiben. egui
/// nähme ihn auch in gesperrten Feldern an und dort, wo nur Abtippen zeigt, dass der Zettel stimmt.
pub(super) fn ignore_foreign_text(input: &mut egui::RawInput) {
    input.events.retain(|event| {
        let egui::Event::AccessKitActionRequest(request) = event else { return true };
        !matches!(request.data, Some(egui::accesskit::ActionData::Value(_)))
    });
}

/// Was diese Tasten mit der Zwischenablage machen. Dieselben Tasten wie in egui unter Windows; der Text zum
/// Einfügen fehlt noch.
fn clipboard_command(key: egui::Key, modifiers: egui::Modifiers) -> Option<egui::Event> {
    use egui::{Event, Key};
    match key {
        Key::Cut => Some(Event::Cut),
        Key::Copy => Some(Event::Copy),
        Key::Paste => Some(Event::Paste(String::new())),
        Key::X if modifiers.command_only() => Some(Event::Cut),
        Key::C if modifiers.command_only() => Some(Event::Copy),
        Key::V if modifiers.command_only() => Some(Event::Paste(String::new())),
        Key::Delete if modifiers.shift => Some(Event::Cut),
        Key::Insert if modifiers.ctrl => Some(Event::Copy),
        Key::Insert if modifiers.shift => Some(Event::Paste(String::new())),
        _ => None,
    }
}

/// Ob der Cursor gerade in einem Textfeld steht.
fn in_text_field(ctx: &egui::Context) -> bool {
    let focused = ctx.memory(|m| m.focused());
    focused.is_some_and(|id| egui::widgets::text_edit::TextEditState::load(ctx, id).is_some())
}

/// Löscht den gespeicherten egui-Zustand dieser Textfelder. Er enthält den Undo-Verlauf mit
/// Klartextkopien des eingegebenen Texts, die Strg+Z sonst ins leere Feld zurückholt.
pub(super) fn forget_text_edits(ctx: &egui::Context, ids: &[&str]) {
    ctx.data_mut(|data| {
        for &id in ids {
            data.remove::<egui::widgets::text_edit::TextEditState>(egui::Id::unique(id));
        }
    });
}

/// Wie [`forget_text_edits`], für alle Textfelder und auch für den Text, der darin zu sehen war.
pub(super) fn forget_all_text_edits(ctx: &egui::Context) {
    ctx.data_mut(|data| data.remove_by_type::<egui::widgets::text_edit::TextEditState>());
    forget_shown_text(ctx);
}

/// Löscht Reste von Texten, die im Klartext zu sehen waren. egui setzt alle Texte über denselben Puffer und
/// überschreibt davon nur den Anfang; aus den Nummern der Zeichen darin ließe sich das Ende eines langen
/// Texts zurückrechnen. Der Aufruf ändert an der Darstellung nichts, aber egui verwirft danach vor dem
/// nächsten Bild alles, was es zum Setzen von Text angelegt hat.
pub(super) fn forget_shown_text(ctx: &egui::Context) {
    ctx.set_glyph_rasterizers(Vec::new());
}

impl AegisApp {
    /// Kopiert ein Geheimnis geschützt. Klappt das nicht, normal kopieren und darauf hinweisen.
    pub(super) fn copy_secret(&mut self, ctx: &egui::Context, secret: &str) {
        if secret.is_empty() {
            return;
        }
        let clear_after = self.settings.clear_clipboard.then_some(CLIPBOARD_CLEAR_AFTER);
        if self.clipboard.copy(secret, clear_after, Instant::now()).is_err() {
            ctx.copy_text(secret.to_string());
            self.warn(
                "Kopiert, aber ungeschützt",
                "Kopiert – Verlauf konnte nicht ausgeschlossen werden. Der Text kann noch im Zwischenablage-Verlauf von Windows stehen (Win+V)",
            );
        }
        ctx.request_repaint();
    }

    /// Macht aus Strg+C, Strg+X und Strg+V die Befehle für die Textfelder. Die Zwischenablage liest dabei
    /// Aegis und nicht egui, und nur, wenn der Text auch in ein Feld kommt. Beim Anmelden tut er das nie.
    pub(super) fn translate_clipboard_keys(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        // Kommen bei gehaltener Taste mehrere auf einmal an, reicht einmal Lesen.
        let mut pasted: Option<Zeroizing<String>> = None;
        input.events.retain_mut(|event| {
            let egui::Event::Key { key, modifiers, pressed: true, .. } = *event else { return true };
            let Some(mut command) = clipboard_command(key, modifiers) else { return true };
            if let egui::Event::Paste(text) = &mut command {
                if !in_text_field(ctx) {
                    return false;
                }
                if self.must_be_typed(ctx) {
                    self.refuse_paste();
                    return false;
                }
                *text = pasted.get_or_insert_with(|| self.clipboard.read()).replace("\r\n", "\n");
                if text.is_empty() {
                    return false;
                }
            }
            *event = command;
            true
        });
    }

    /// Strg+C und Strg+X in Textfeldern: egui würde den Text ungeschützt kopieren (Win+V-Verlauf,
    /// kein Leeren). Hier abfangen und wie beim Knopf „Kopieren“ behandeln. Gilt für alle Felder,
    /// denn auch Notizen enthalten Geheimnisse.
    /// Markierte Labels kopiert egui erst nach diesem Durchlauf, also an dieser Stelle vorbei:
    /// Labels mit Geheimnissen brauchen deshalb `selectable(false)`.
    pub(super) fn protect_copied_text(&mut self, ctx: &egui::Context) {
        let mut copied = Vec::new();
        ctx.output_mut(|o| {
            o.commands.retain_mut(|command| match command {
                egui::OutputCommand::CopyText(text) => {
                    copied.push(Zeroizing::new(std::mem::take(text)));
                    false
                }
                _ => true,
            });
        });
        // Wie bei der Zwischenablage selbst zählt nur der letzte Text.
        if let Some(text) = copied.last() {
            self.copy_secret(ctx, text);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keep_digits_drops_everything_else() {
        let mut s = String::from(" 48-29 15x");
        keep_digits(&mut s);
        assert_eq!(s, "482915");
    }

    #[test]
    fn code_is_grouped_in_two_lines() {
        assert_eq!(grouped_code("").as_str(), "");
        assert_eq!(grouped_code("ABCD").as_str(), "ABCD");
        assert_eq!(grouped_code("ABCDE").as_str(), "ABCD E");
        let text = grouped_code("0123456789ABCDEFGHJKMNPQRSTVWXYZ");
        assert_eq!(text.as_str(), "0123 4567 89AB CDEF\nGHJK MNPQ RSTV WXYZ");
    }
}
