//! Sperren: Danach ist nichts aus dem Tresor mehr im Speicher.

use std::time::Duration;

use aegis_ui::motion;
use eframe::egui;
use zeroize::Zeroize;

use super::{
    extra_key::ExtraKeyForm, navigation::Nav, pin::PinForm, secret_fields::forget_all_text_edits,
    settings_view::MasterForm, unlock::UnlockForm, AegisApp,
};
use crate::hidden_redraw::{CoveredPreview, HiddenRedraw};

impl AegisApp {
    /// Sperrt nach der eingestellten Zeit ohne Eingaben (`idle`), auch bei minimiertem Fenster.
    pub(super) fn lock_when_idle(&mut self, ctx: &egui::Context, idle: Duration) {
        if self.session.is_none() {
            return;
        }
        let left = self.persisted.lock_after.duration().saturating_sub(idle);
        if !self.settings.auto_lock {
            ctx.request_repaint_after(Duration::from_secs(10));
        } else if left.is_zero() {
            self.lock(ctx);
            self.set_status("Automatisch gesperrt", false);
        } else {
            // Auch minimiert und ohne Eingaben pünktlich sperren.
            ctx.request_repaint_after(left.min(Duration::from_secs(10)));
        }
    }

    /// egui behält die Texte der letzten beiden Bilder und zeichnet ein minimiertes oder verdecktes Fenster
    /// von sich aus nicht neu. Ohne die zwei Bilder nach dem Sperren blieben offene Passwörter dort stehen.
    pub(super) fn draw_while_hidden(&mut self, ctx: &egui::Context) {
        if self.forget_frames > 0 {
            self.forget_frames -= 1;
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaintWhileHidden);
            ctx.request_repaint();
        } else {
            self.hidden_redraw = None; // minimiert das Fenster wieder, jetzt mit dem Sperrbildschirm als letztem Bild
            if self.covered_preview.as_ref().is_some_and(CoveredPreview::uncover_if_open) {
                self.covered_preview = None;
            }
        }
    }

    pub(super) fn lock(&mut self, ctx: &egui::Context) {
        self.session = None; // Schlüssel und Einträge werden beim Drop genullt
        self.gate = None;
        self.editor = None;
        // Die Formulare nullen ihre Eingaben beim Verwerfen. Danach wartet wieder das PIN-Feld auf die Eingabe.
        self.unlock_form = UnlockForm { focus_pin: true, ..UnlockForm::default() };
        self.master_form = MasterForm::default();
        self.pin_form = PinForm::default();
        self.extra_key = ExtraKeyForm::default();
        self.search.text.zeroize();
        self.search.open = false;
        // Der Undo-Verlauf aller Felder enthält Klartext: Master-Passwort, Einträge, Notizen.
        forget_all_text_edits(ctx);
        motion::forget_all(ctx);
        self.forget_frames = 2;
        ctx.request_repaint();
        // Das zuletzt gezeigte Passwort kann inzwischen in Gebrauch sein.
        self.regenerate();
        // Ist die PIN-Sperre noch nicht fertig, gilt diesmal das Master-Passwort. Sonst würde der
        // Bildschirm später mitten in der Eingabe auf PIN umspringen.
        self.pin_wrap = None;
        self.picked_lock_after = None;
        self.confirm_delete_vault = false;
        self.check_extra_key();
        self.status.text.clear();
        self.messages.lock();
        self.updates.open = false;
        self.nav = Nav::Entries;
        self.covered_preview = CoveredPreview::start();
        self.hidden_redraw = HiddenRedraw::start();
        if self.hidden_redraw.is_some() {
            self.skip_page_entry();
        }
        // Zuletzt: Hält ein anderes Programm die Zwischenablage fest, dauert das. Der Tresor ist dann schon zu.
        if self.settings.clear_clipboard {
            self.clipboard.clear_now();
        } else {
            self.clipboard.let_go();
        }
    }
}
