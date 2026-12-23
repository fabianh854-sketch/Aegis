//! Eingabefelder für Master-Passwort und PIN und das Löschen ihres Textverlaufs.

use eframe::egui::{self, FontId, Margin};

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

/// Passwortfeld wie im Entwurf: 44 px hoch, Punkte in Monospace.
/// Die feste `id` erlaubt, den Zustand des Felds später mit [`forget_text_edits`] zu löschen.
pub(super) fn password_input<'t>(text: &'t mut String, id: &str) -> egui::TextEdit<'t> {
    egui::TextEdit::singleline(text)
        .id(egui::Id::new(id))
        .password(true)
        .font(FontId::monospace(15.0))
        .margin(Margin::symmetric(14.0, 12.0))
        .desired_width(f32::INFINITY)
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

/// Löscht den gespeicherten egui-Zustand dieser Textfelder. Er enthält den Undo-Verlauf mit
/// Klartextkopien des eingegebenen Texts, die Strg+Z sonst ins leere Feld zurückholt.
pub(super) fn forget_text_edits(ctx: &egui::Context, ids: &[&str]) {
    ctx.data_mut(|data| {
        for &id in ids {
            data.remove::<egui::widgets::text_edit::TextEditState>(egui::Id::new(id));
        }
    });
}

/// Wie [`forget_text_edits`], für alle Textfelder.
pub(super) fn forget_all_text_edits(ctx: &egui::Context) {
    ctx.data_mut(|data| data.remove_by_type::<egui::widgets::text_edit::TextEditState>());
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
}
