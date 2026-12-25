//! Startbildschirm, Update-Prüfung und Start des Updaters.

use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

use aegis_ui::{icons, motion, theme};
use aegis_update::UpdateStatus;
use eframe::egui::{self, Align, Layout, Rect, UiBuilder, ViewportCommand};

use super::{messages::Level, title_bar::app_version, update_symbol::UpdateNotice, widgets::unlock_button, AegisApp};
use crate::updates::{self, Banner, Finished};

/// Wie oft die Statusdatei des Updaters während einer Prüfung gelesen wird.
const UPDATE_POLL_EVERY: Duration = Duration::from_millis(500);
/// So lange wird höchstens auf das Ergebnis der Update-Prüfung gewartet. Meist endet das Warten früher, nämlich
/// mit dem Updater; bei sehr langsamem Netz braucht er ein paar Minuten.
const UPDATE_POLL_FOR: Duration = Duration::from_secs(30 * 60);
/// Wie oft nachgesehen wird, ob ein Update fertig geladen ist.
const DOWNLOAD_POLL_EVERY: Duration = Duration::from_millis(250);
/// So lange bleibt der Startbildschirm mindestens stehen, damit er nicht nur aufblitzt.
const SPLASH_MIN: Duration = Duration::from_millis(900);
/// Spätestens dann geht es zum Entsperren; die Prüfung läuft im Hintergrund weiter.
const SPLASH_MAX: Duration = Duration::from_secs(8);

/// Alles rund um Updates: laufende Prüfung, Ergebnis und was davon zu sehen ist.
#[derive(Default)]
pub(super) struct Updates {
    /// Pfad des Updaters, falls er neben der App liegt.
    pub(super) updater: Option<PathBuf>,
    pub(super) poll: Option<UpdatePoll>,
    pub(super) status: Option<UpdateStatus>,
    /// „Später“ gilt nur für diese Sitzung der App.
    pub(super) dismissed: bool,
    /// Die Karte neben dem Update-Symbol ist offen.
    pub(super) open: bool,
    /// Ein Update, das gerade lädt oder schon bereitliegt.
    pub(super) download: Option<Download>,
    /// Wo das Update-Symbol in diesem Durchlauf steht, falls es eins gibt.
    pub(super) spot: Option<Rect>,
    /// „Aktualisieren“ hat nichts installiert: steht nach dem Neustart kurz neben dem Update-Symbol.
    pub(super) notice: Option<UpdateNotice>,
    /// Fehler der letzten Installation (beim Start einmal aus `update.json` gelesen), bis er geschlossen wird.
    pub(super) install_failure: Option<String>,
    /// Startbildschirm mit Update-Prüfung; nur nach dem Öffnen der App, nie nach dem Sperren.
    pub(super) splash: Option<Splash>,
}

/// Wartet auf das Ergebnis einer laufenden Update-Prüfung des Updaters.
pub(super) struct UpdatePoll {
    /// Startzeit (Unix-Sekunden): nur Ergebnisse ab diesem Zeitpunkt zählen.
    started_at: u64,
    give_up_at: Instant,
    next_read: Instant,
    /// „Jetzt nach Updates suchen“: auch „kein Update“ und Fehler melden (die Startprüfung bleibt still).
    manual: bool,
    updater: Finished,
}

impl UpdatePoll {
    pub(super) fn start(started_at: u64, manual: bool, updater: Finished) -> Self {
        let now = Instant::now();
        Self { started_at, give_up_at: now + UPDATE_POLL_FOR, next_read: now + UPDATE_POLL_EVERY, manual, updater }
    }
}

/// Ein Update nach dem Klick auf „Jetzt aktualisieren“. Aegis bleibt dabei offen und benutzbar.
pub(super) struct Download {
    pub(super) version: String,
    /// `None`: Alle Dateien liegen geprüft bereit.
    updater: Option<Finished>,
    next_look: Instant,
}

impl Download {
    pub(super) fn start(version: String, updater: Finished) -> Self {
        Self { version, updater: Some(updater), next_look: Instant::now() }
    }

    pub(super) fn loaded(&mut self) {
        self.updater = None;
    }

    pub(super) fn is_loading(&self) -> bool {
        self.updater.is_some()
    }
}

/// Klick auf den Update-Hinweis.
pub(super) enum BannerAction {
    Install,
    Later,
    /// Installationsfehler gelesen und geschlossen.
    DismissInstallFailure,
    /// Startbildschirm verlassen, ohne etwas am Update zu ändern.
    Continue,
}

/// Startbildschirm beim Öffnen der App, solange die Update-Prüfung läuft.
pub(super) struct Splash {
    pub(super) shown_at: Instant,
}

/// Wie es auf dem Startbildschirm weitergeht.
#[derive(Debug, PartialEq)]
enum SplashStep {
    /// Prüfung läuft noch (oder Mindestzeit nicht um): weiter warten.
    Wait,
    /// Update gefunden: auf dem Startbildschirm anbieten.
    Offer,
    /// Kein Update, Fehler oder Zeit abgelaufen: weiter zum Entsperren.
    Leave,
}

/// Entscheidet anhand der verstrichenen Zeit, ob die Prüfung noch läuft, und ihres Ergebnisses.
fn splash_step(elapsed: Duration, checking: bool, status: Option<&UpdateStatus>) -> SplashStep {
    let found = matches!(status, Some(UpdateStatus::Available { .. }));
    if found && !checking {
        SplashStep::Offer
    } else if elapsed >= SPLASH_MAX {
        SplashStep::Leave
    } else if checking || elapsed < SPLASH_MIN {
        SplashStep::Wait
    } else {
        SplashStep::Leave
    }
}

impl AegisApp {
    /// Schaltet den Startbildschirm weiter, sobald die Prüfung fertig ist (oder zu lange dauert).
    pub(super) fn advance_splash(&mut self, ctx: &egui::Context, now: Instant) {
        let Some(splash) = &self.updates.splash else { return };
        let elapsed = now.duration_since(splash.shown_at);
        match splash_step(elapsed, self.updates.poll.is_some(), self.updates.status.as_ref()) {
            SplashStep::Leave => self.updates.splash = None,
            SplashStep::Offer => {}
            SplashStep::Wait => ctx.request_repaint_after(Duration::from_millis(100)),
        }
    }

    /// Fertig geprüft und Update gefunden: Version und ob es ein Sicherheitsupdate ist.
    pub(super) fn offered_update(&self) -> Option<(String, bool)> {
        match &self.updates.status {
            Some(UpdateStatus::Available { version, security, .. }) if self.updates.poll.is_none() => {
                Some((version.to_string(), *security))
            }
            _ => None,
        }
    }

    /// Startbildschirm: Schild, Name, Version und Stand der Update-Prüfung.
    /// Ist ein Update da, wird es hier angeboten; sonst geht es von allein zum Entsperren.
    /// Schild und Name bleiben dabei stehen, und „Später“ erscheint genau dort, wo „Überspringen“ war:
    /// Ein Klick im falschen Moment darf nie das Update starten.
    pub(super) fn splash_view(&mut self, ui: &mut egui::Ui) -> Option<BannerAction> {
        let logo = self
            .logo
            .get_or_insert_with(|| {
                ui.ctx().load_texture("aegis-logo", icons::logo_image(), egui::TextureOptions::LINEAR)
            })
            .id();
        let offer = self.offered_update();
        let loading = self.updates.download.as_ref().is_some_and(Download::is_loading);

        let column = Rect::from_center_size(ui.max_rect().center(), egui::vec2(320.0, 420.0));
        let link = Rect::from_min_size(egui::pos2(column.left(), column.top() + 356.0), egui::vec2(320.0, 17.0));
        let mut ui = ui.new_child(UiBuilder::new().max_rect(column).layout(Layout::top_down(Align::Center)));
        ui.spacing_mut().item_spacing.y = 8.0;

        ui.add(egui::Image::new((logo, egui::vec2(96.0, 96.0))));
        ui.add_space(8.0);
        ui.label(theme::heading("Aegis", 34.0));
        ui.label(theme::muted(app_version(), 13.0).monospace());
        ui.add_space(20.0);

        // Nur was sich ändert, blendet sich neu ein.
        let opacity = motion::appear(ui.ctx(), egui::Id::unique("splash_offer"), (offer.is_some(), loading));
        ui.multiply_opacity(opacity);
        let mut action = None;
        match offer {
            _ if loading => {
                working(&mut ui, updates::LOADING);
                ui.label(theme::muted(updates::LOADING_SPLASH_NOTE, 13.0));
                if splash_link(&mut ui, link, "Weiter zu Aegis") {
                    action = Some(BannerAction::Continue);
                }
            }
            None => {
                working(&mut ui, updates::CHECKING_NOTICE);
                if splash_link(&mut ui, link, "Überspringen") {
                    action = Some(BannerAction::Continue);
                }
            }
            Some((version, security)) => {
                let (title, color) = if security {
                    (format!("Sicherheitsupdate v{version}"), theme::DANGER)
                } else {
                    (format!("Update auf v{version} verfügbar"), theme::TEXT)
                };
                ui.label(theme::medium(title, 17.0).color(color));
                let text = if security { updates::SECURITY_NOTE } else { updates::UPDATE_NOTE };
                ui.label(theme::muted(text, 14.0));
                ui.add_space(12.0);
                if unlock_button(&mut ui, "Jetzt aktualisieren", false).clicked() {
                    action = Some(BannerAction::Install);
                }
                if splash_link(&mut ui, link, "Später") {
                    action = Some(BannerAction::Later);
                }
            }
        }
        action
    }

    /// Startet `--check` und wartet danach auf ein frisches Ergebnis in `update.json`.
    pub(super) fn start_update_check(&mut self, manual: bool) -> std::io::Result<()> {
        let updater = self
            .updates
            .updater
            .clone()
            .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "Updater nicht gefunden"))?;
        let started_at = aegis_update::now();
        let updater = updates::spawn_check(&updater)?;
        self.updates.poll = Some(UpdatePoll::start(started_at, manual, updater));
        Ok(())
    }

    /// Liest regelmäßig die Statusdatei, bis ein Ergebnis dieser Prüfung da ist oder der Updater ohne eins endet.
    pub(super) fn poll_update_status(&mut self, ctx: &egui::Context, now: Instant) {
        let Some(poll) = &mut self.updates.poll else { return };
        let mut ended = false;
        if now >= poll.next_read {
            poll.next_read = now + UPDATE_POLL_EVERY;
            // Vor dem Lesen fragen: Was der Updater kurz vor seinem Ende schreibt, zählt noch.
            ended = (poll.updater)().is_some();
            let fresh = aegis_update::status_path()
                .and_then(|path| aegis_update::read_status(&path))
                .filter(|status| updates::is_fresh(status, poll.started_at));
            if let Some(status) = fresh {
                let manual = poll.manual;
                self.finish_check(status, manual);
                return;
            }
        }
        if ended || now >= poll.give_up_at {
            let manual = poll.manual;
            self.updates.poll = None;
            if manual {
                self.report(updates::CHECK_FAILED, updates::CHECK_TIMEOUT_NOTICE, Level::Hint);
            }
        } else {
            ctx.request_repaint_after(poll.next_read.saturating_duration_since(now));
        }
    }

    /// Übernimmt das Ergebnis der Prüfung und meldet es, wenn ausdrücklich gesucht wurde.
    pub(super) fn finish_check(&mut self, status: UpdateStatus, manual: bool) {
        self.updates.poll = None;
        if manual {
            match updates::check_notice(&status) {
                Some((text, true)) => self.report(updates::CHECK_FAILED, text, Level::Hint),
                Some((text, false)) => self.set_status(text, false),
                None => {
                    // Ausdrücklich gesucht: ein früheres „Später“ gilt dann nicht mehr.
                    self.updates.dismissed = false;
                    // Das Ergebnis zeigt die Karte neben dem Update-Symbol. Gesperrt bleibt sie zu.
                    self.updates.open = self.session.is_some();
                    // „Suche nach Updates…“ stimmt nicht mehr.
                    if self.status.text == updates::CHECKING_NOTICE {
                        self.status.text.clear();
                    }
                }
            }
        }
        // Nicht bestätigt oder abgelehnt gehört auch in die Liste der Meldungen.
        let banner = updates::banner_for(Some(&status));
        if matches!(banner, Banner::Stale { .. } | Banner::Unconfirmed | Banner::Rejected { .. }) {
            if let Some(text) = updates::banner_text(&banner) {
                self.messages.add(&text, Level::Important, status.checked_at());
            }
        }
        self.updates.status = Some(status);
    }

    /// Nach dem Neustart durch „Aktualisieren“: Es gab doch nichts zu installieren. `found` ist, was die
    /// erneute Prüfung des Updaters ergeben hat. Das Symbol zeigt es, kurz steht es auch daneben.
    pub(super) fn report_nothing_installed(&mut self, found: UpdateStatus) {
        let note = updates::banner_note(&updates::banner_for(Some(&found)));
        self.updates.notice = Some(UpdateNotice::new(note.is_some()));
        // Nicht bestätigt oder abgelehnt steht nach dem Entsperren ausführlich in der Liste.
        if let Some(note) = note {
            let text = format!("{}. {note}", updates::NOTHING_INSTALLED);
            self.messages.add(&text, Level::Important, found.checked_at());
        }
        self.updates.status = Some(found);
    }

    pub(super) fn updater_not_started(&mut self, reason: &str) {
        self.warn("Updater startet nicht", format!("Updater konnte nicht gestartet werden: {reason}"));
    }

    /// „Jetzt aktualisieren“: lädt das Update im Hintergrund. Liegt es schon bereit, startet Aegis neu.
    pub(super) fn install_update(&mut self, ctx: &egui::Context) {
        match &self.updates.download {
            Some(download) if download.is_loading() => return,
            Some(_) => return self.restart_for_update(ctx),
            None => {}
        }
        let Some((version, _)) = self.offered_update() else { return };
        let started = match &self.updates.updater {
            Some(updater) => updates::spawn_download(updater).map_err(|e| e.to_string()),
            None => Err("nicht gefunden".to_string()),
        };
        match started {
            Ok(updater) => {
                self.updates.install_failure = None;
                self.updates.download = Some(Download::start(version, updater));
                ctx.request_repaint();
            }
            Err(reason) => {
                self.updates.open = false;
                self.updater_not_started(&reason);
            }
        }
    }

    /// Sieht nach, ob das Update geladen ist. Wer vor der offenen Karte oder dem Startbildschirm wartet, bekommt
    /// es sofort; sonst bleibt es liegen, bis er neu starten will.
    pub(super) fn poll_download(&mut self, ctx: &egui::Context, now: Instant) {
        let Some(download) = &mut self.updates.download else { return };
        let Some(updater) = &mut download.updater else { return };
        if now < download.next_look {
            ctx.request_repaint_after(download.next_look.saturating_duration_since(now));
            return;
        }
        download.next_look = now + DOWNLOAD_POLL_EVERY;
        match updater() {
            None => ctx.request_repaint_after(DOWNLOAD_POLL_EVERY),
            Some(true) => {
                download.loaded();
                if self.updates.open || self.updates.splash.is_some() {
                    self.restart_for_update(ctx);
                } else if self.session.is_some() {
                    let text = format!("Update auf v{} geladen. {}", download.version, updates::LOADED_NOTE);
                    self.report(updates::LOADED, text, Level::Done);
                }
            }
            Some(false) => {
                let status = aegis_update::status_path().and_then(|path| aegis_update::read_status(&path));
                self.download_failed(status);
            }
        }
    }

    /// Der Updater hat nichts geladen. `status` ist, was er dazu geschrieben hat.
    pub(super) fn download_failed(&mut self, status: Option<UpdateStatus>) {
        self.updates.download = None;
        self.updates.splash = None;
        let message = match status {
            Some(UpdateStatus::NotInstalled { found }) => return self.report_nothing_installed(*found),
            Some(UpdateStatus::Error { message, during_install: true, .. }) => message,
            _ => "Der Updater wurde unerwartet beendet.".to_string(),
        };
        self.warn("Update fehlgeschlagen", format!("Update fehlgeschlagen: {message}"));
        self.updates.install_failure = Some(message);
    }

    /// Sperrt, startet den Updater und schließt die App, damit er sie durch das geladene Update ersetzen kann.
    fn restart_for_update(&mut self, ctx: &egui::Context) {
        self.updates.download = None;
        self.updates.open = false;
        let Some(updater) = self.updates.updater.clone() else {
            self.updater_not_started("nicht gefunden");
            return;
        };
        if self.session.is_some() {
            self.lock(ctx); // leert auch die Zwischenablage, falls so eingestellt
        }
        match updates::spawn_install(&updater) {
            Ok(()) => ctx.send_viewport_cmd(ViewportCommand::Close),
            Err(e) => self.updater_not_started(&e.to_string()),
        }
    }
}

/// Drehender Kreis und Text, zusammen mittig.
fn working(ui: &mut egui::Ui, text: &str) {
    ui.horizontal(|ui| {
        // Breite vorher bekannt machen.
        let font = egui::FontId::proportional(13.0);
        let text_width = ui.painter().layout_no_wrap(text.to_owned(), font, theme::MUTED).size().x;
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.add_space((ui.available_width() - text_width - 14.0 - 8.0) / 2.0);
        ui.add(egui::Spinner::new().size(14.0).color(theme::MUTED));
        ui.label(theme::muted(text, 13.0));
    });
}

/// Link unten auf dem Startbildschirm, immer an derselben Stelle `rect`. Eigene Id: egui verbindet
/// Drücken und Loslassen darüber, und „Jetzt aktualisieren“ darf nie die Id von „Überspringen“ erben.
fn splash_link(ui: &mut egui::Ui, rect: Rect, label: &str) -> bool {
    let builder = UiBuilder::new().id_salt("splash_link").max_rect(rect).layout(Layout::top_down(Align::Center));
    let mut ui = ui.new_child(builder);
    ui.add(theme::link_button(label, theme::MUTED, 13.0)).clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn available(security: bool) -> UpdateStatus {
        UpdateStatus::Available { checked_at: 1, version: "0.9.0".parse().unwrap(), security }
    }

    #[test]
    fn splash_waits_offers_or_leaves() {
        let ms = Duration::from_millis;
        let none = UpdateStatus::None { checked_at: 1 };
        // Prüfung läuft: warten, bis höchstens SPLASH_MAX.
        assert_eq!(splash_step(ms(100), true, None), SplashStep::Wait);
        assert_eq!(splash_step(SPLASH_MAX, true, None), SplashStep::Leave);
        // Schnelles Ergebnis „kein Update“: erst nach der Mindestzeit weiter.
        assert_eq!(splash_step(ms(100), false, Some(&none)), SplashStep::Wait);
        assert_eq!(splash_step(SPLASH_MIN, false, Some(&none)), SplashStep::Leave);
        // Update gefunden: anbieten, auch nach SPLASH_MAX (der Nutzer entscheidet).
        assert_eq!(splash_step(ms(100), false, Some(&available(false))), SplashStep::Offer);
        assert_eq!(splash_step(SPLASH_MAX * 2, false, Some(&available(true))), SplashStep::Offer);
        // Altes Ergebnis während einer neuen Prüfung zählt noch nicht.
        assert_eq!(splash_step(ms(100), true, Some(&available(false))), SplashStep::Wait);
    }
}
