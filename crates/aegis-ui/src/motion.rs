//! Kurze, ruhige Übergänge. Alle Dauern hängen an `Style::animation_time`: Steht sie auf 0, springt
//! alles sofort ans Ziel. Neu gezeichnet wird nur, solange sich wirklich etwas bewegt.

use eframe::egui::{
    self, emath::TSTransform, Align, AsIdSalt, Color32, Id, IdSalt, Layout, Pos2, Rect, Response, UiBuilder, Vec2,
};

/// Wert für `Style::animation_time`, auf den sich die Dauern unten beziehen.
pub(crate) const ANIMATION_TIME: f32 = 0.12;

/// Farbe unter der Maus.
const HOVER: f32 = 0.12;
/// Umschalten und Auf- oder Zuklappen.
const SWITCH: f32 = 0.2;
/// Ein Symbol verwandelt sich in ein anderes.
const MORPH: f32 = 0.3;
/// Erscheinen eines neuen Inhalts.
pub const APPEAR: f32 = 0.22;
/// Wie straff ein Scrollbereich dem Mausrad folgt, je Sekunde. Kleiner heißt weicher.
const FOLLOW: f32 = 15.0;
/// Wie straff eine Liste danach auf ein ganzes Feld gleitet. Viel weicher, man soll es kaum merken.
const SETTLE: f32 = 8.0;
/// So lange nach dem letzten Scrollen beginnt das Einrasten. Gilt auch ohne Bewegungen, sonst würde die
/// Liste schon zwischen zwei Schritten zurückspringen.
const SETTLE_PAUSE: f64 = 0.1;
/// Eine Meldung gleitet aus der Zeile in ihr Symbol.
pub const TUCK_AWAY: f32 = 0.5;
/// Wackeln nach einer falschen Eingabe.
const SHAKE: f32 = 0.35;

/// Dauer in Sekunden nach Berücksichtigung von `Style::animation_time`.
pub fn duration(ctx: &egui::Context, seconds: f32) -> f32 {
    seconds * ctx.global_style().animation_time / ANIMATION_TIME
}

/// 0 bis 1, je nachdem, wie lange `on` schon gilt. Für Farben unter der Maus.
pub fn hover(ctx: &egui::Context, id: Id, on: bool) -> f32 {
    ctx.animate_bool_with_time(id.with("hover"), on, duration(ctx, HOVER))
}

/// Wie [`hover`] für einen schon gezeichneten Knopf; zählt auch bei Auswahl mit der Tastatur.
pub fn hover_of(ui: &egui::Ui, response: &Response) -> f32 {
    hover(ui.ctx(), response.id, response.hovered() || response.has_focus())
}

/// 0 (aus) bis 1 (an) mit weichem Anfang und Ende. Beim ersten Mal gleich am Ziel.
pub fn switch(ctx: &egui::Context, id: Id, on: bool) -> f32 {
    ctx.animate_bool_with_time_and_easing(id, on, duration(ctx, SWITCH), egui::emath::easing::cubic_in_out)
}

/// Wie [`switch`], etwas länger, damit die Verwandlung eines Symbols zu erkennen ist.
pub fn morph(ctx: &egui::Context, id: Id, on: bool) -> f32 {
    ctx.animate_bool_with_time_and_easing(id, on, duration(ctx, MORPH), egui::emath::easing::cubic_in_out)
}

/// Wie [`switch`], mit `snap` ohne Übergang gleich am Ziel.
pub fn switch_or_snap(ctx: &egui::Context, id: Id, on: bool, snap: bool) -> f32 {
    if snap {
        return ctx.animate_bool_with_time(id, on, 0.0);
    }
    switch(ctx, id, on)
}

#[derive(Clone, Copy)]
struct Glide {
    from: f32,
    to: f32,
    since: f64,
}

/// Gleitet zu `target`, schnell am Anfang und sanft am Ende. Beim ersten Mal gleich am Ziel.
pub fn glide(ctx: &egui::Context, id: Id, target: f32) -> f32 {
    let rest = Glide { from: target, to: target, since: f64::NEG_INFINITY };
    let glide = ctx.data(|d| d.get_temp::<Glide>(id)).unwrap_or(rest);
    let value = |g: Glide| egui::lerp(g.from..=g.to, progress(ctx, g.since, SWITCH));
    let glide =
        if glide.to == target { glide } else { Glide { from: value(glide), to: target, since: ctx.input(|i| i.time) } };
    ctx.data_mut(|d| d.insert_temp(id, glide));
    value(glide)
}

/// Bewegung eines Scrollbereichs: Stand, Ziel und Geschwindigkeit im letzten Durchlauf (egui-Zeit `at`).
#[derive(Clone, Copy)]
struct Roll {
    offset: f32,
    target: f32,
    speed: f32,
    at: f64,
    /// Wann zuletzt gescrollt wurde.
    scrolled: f64,
    stiffness: f32,
}

/// Rollt einen Scrollbereich. Das Mausrad verschiebt das Ziel um `wheel`. Bei einer Liste gleich hoher
/// Felder im Abstand `pitch` rückt es auf das nächste ganze Feld, wenn es danach oder nach dem Ziehen
/// zwischen zwei Feldern liegt. Der Inhalt folgt wie an einer Feder ohne Nachschwingen: Er läuft sanft an
/// und aus, und ein neues Ziel gibt keinen Ruck. Bekommt den Stand `offset`, den neuen liefert [`rolled`]
/// im nächsten Durchlauf. Verschiebt etwas anderes den Inhalt oder gilt `held` (Maustaste gedrückt),
/// bricht die Bewegung ab.
pub(crate) fn roll(ctx: &egui::Context, id: Id, offset: f32, max: f32, pitch: Option<f32>, wheel: f32, held: bool) {
    let id = id.with("roll");
    let now = ctx.input(|i| i.time);
    let rest = Roll { offset, target: offset, speed: 0.0, at: now, scrolled: now, stiffness: SETTLE };
    let seen = ctx.data(|d| d.get_temp::<Roll>(id)).filter(|s| s.offset == offset && !held);
    let mut state = seen.unwrap_or(rest);
    if state.offset == state.target {
        state.at = now; // stand still, die Zeit seit dem letzten Bild zählt nicht
    }

    if wheel != 0.0 {
        // Vom Ziel aus weiter, damit bei schnellem Drehen keine Raste verloren geht.
        state.target += wheel;
        (state.scrolled, state.stiffness) = (now, FOLLOW);
    }
    state.target = state.target.clamp(0.0, max);
    let nearest = pitch.map_or(state.target, |p| ((state.target / p).round() * p).clamp(0.0, max));
    if (state.target - nearest).abs() > 0.05 && !held {
        let left = SETTLE_PAUSE - (now - state.scrolled);
        if left > 0.0 {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(left));
        } else {
            (state.target, state.stiffness) = (nearest, SETTLE);
        }
    }

    if state.offset != state.target {
        // Exakte Lösung der Feder, damit die Bewegung bei jeder Bildrate gleich aussieht.
        let scale = duration(ctx, 1.0);
        let t = if scale > 0.0 { (now - state.at) as f32 / scale } else { f32::INFINITY };
        let away = state.offset - state.target;
        let pull = state.speed + state.stiffness * away;
        let fade = (-state.stiffness * t).exp();
        let left = (away + pull * t) * fade;
        state.speed = (state.speed - state.stiffness * pull * t) * fade;
        state.at = now;
        if !left.is_finite() || (left.abs() < 0.3 && state.speed.abs() < 5.0 && t > 0.0) {
            (state.offset, state.speed) = (state.target, 0.0);
        } else {
            state.offset = state.target + left;
        }
        ctx.request_repaint();
    }
    ctx.data_mut(|d| d.insert_temp(id, state));
}

/// Rollt weich um `by` weiter. Gehört vor [`roll`], das die Bewegung ausführt.
fn roll_by(ctx: &egui::Context, id: Id, offset: f32, by: f32) {
    let id = id.with("roll");
    let now = ctx.input(|i| i.time);
    let rest = Roll { offset, target: offset, speed: 0.0, at: now, scrolled: now, stiffness: FOLLOW };
    let mut state = ctx.data(|d| d.get_temp::<Roll>(id)).filter(|s| s.offset == offset).unwrap_or(rest);
    if state.offset == state.target {
        state.at = now;
    }
    (state.target, state.scrolled, state.stiffness) = (offset + by, now, FOLLOW);
    ctx.data_mut(|d| d.insert_temp(id, state));
}

/// Was der Scrollbereich um `ui` zeigen soll. Ist es höher als die Ansicht, zählt der Anfang.
///
/// egui kann das mit `scroll_to_rect` nur ungenau: Solange sich der Inhalt dabei ändert, rollt es zu weit.
fn keep_in_view(ui: &egui::Ui, rect: Rect) {
    ui.data_mut(|d| d.insert_temp(Id::unique("keep_in_view"), Some(rect)));
}

/// Erfüllt den Wunsch aus [`keep_in_view`] für einen Scrollbereich mit dieser Ansicht. Gehört vor [`roll`].
pub(crate) fn follow(ctx: &egui::Context, id: Id, offset: f32, view: Rect) {
    let wanted = ctx.data_mut(|d| d.remove_temp::<Option<Rect>>(Id::unique("keep_in_view")));
    let Some(rect) = wanted.flatten() else { return };
    let above = rect.top() - view.top();
    let by = above.min((rect.bottom() - view.bottom()).max(0.0));
    if by != 0.0 {
        roll_by(ctx, id, offset, by);
    }
}

/// Stand, auf dem ein Scrollbereich in diesem Durchlauf stehen soll. Beim ersten Mal `None`.
pub(crate) fn rolled(ctx: &egui::Context, id: Id) -> Option<f32> {
    ctx.data(|d| d.get_temp::<Roll>(id.with("roll"))).map(|r| r.offset)
}

/// Farbe zwischen `from` und `to`.
pub fn mix(from: Color32, to: Color32, t: f32) -> Color32 {
    from.lerp_to_gamma(to, t)
}

/// Fortschritt seit `since` (egui-Zeit), schnell am Anfang und sanft am Ende.
pub fn progress(ctx: &egui::Context, since: f64, seconds: f32) -> f32 {
    let t = linear(ctx, since, seconds);
    egui::emath::easing::cubic_out(t)
}

fn linear(ctx: &egui::Context, since: f64, seconds: f32) -> f32 {
    let total = duration(ctx, seconds);
    let elapsed = (ctx.input(|i| i.time) - since) as f32;
    if total <= 0.0 || elapsed >= total {
        return 1.0;
    }
    ctx.request_repaint();
    (elapsed / total).max(0.0)
}

/// Vergisst alle laufenden Bewegungen; danach steht alles gleich an seinem Ziel. Beim Sperren nötig,
/// damit nichts aus dem offenen Tresor nachwirkt.
pub fn forget_all(ctx: &egui::Context) {
    ctx.clear_animations();
    ctx.data_mut(|data| {
        data.remove_by_type::<Glide>();
        data.remove_by_type::<Known>();
        data.remove_by_type::<Roll>();
    });
}

/// Hashwert eines Inhalts und seit wann (egui-Zeit) er zu sehen ist.
#[derive(Clone, Copy)]
struct Known {
    key: IdSalt,
    since: f64,
}

/// Seit wann `key` unter dieser `id` gilt. Beim ersten Mal „schon immer“.
fn unchanged_since(ctx: &egui::Context, id: Id, key: impl AsIdSalt) -> f64 {
    let key = IdSalt::new(key);
    let now = ctx.input(|i| i.time);
    ctx.data_mut(|data| {
        let known = data.get_temp_mut_or_insert_with(id, || Known { key, since: f64::NEG_INFINITY });
        if known.key != key {
            *known = Known { key, since: now };
        }
        known.since
    })
}

/// Deckkraft für einen Inhalt, der mit jedem neuen `key` frisch eingeblendet wird. Gemerkt wird nur
/// ein Hashwert, deshalb gehören keine Geheimnisse in `key`.
pub fn appear(ctx: &egui::Context, id: Id, key: impl AsIdSalt) -> f32 {
    progress(ctx, unchanged_since(ctx, id, key), APPEAR)
}

/// Seitlicher Versatz, der nach jedem neuen `key` kurz hin und her schwingt.
pub fn shake(ctx: &egui::Context, id: Id, key: impl AsIdSalt) -> f32 {
    let t = linear(ctx, unchanged_since(ctx, id, key), SHAKE);
    (t * 3.0 * std::f32::consts::TAU).sin() * 7.0 * (1.0 - t)
}

/// Zeichnet den Inhalt durchscheinend und verschoben. Anklickbar ist er sofort an seinem endgültigen
/// Platz, damit eine Bewegung die Bedienung nie verzögert.
pub fn shifted<R>(ui: &mut egui::Ui, opacity: f32, offset: Vec2, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.with_visual_transform(TSTransform::from_translation(offset), |ui| {
        ui.multiply_opacity(opacity);
        add(ui)
    })
    .inner
}

/// Zeichnet den Inhalt durchscheinend und um `scale` verkleinert auf `point` zu. Wie bei [`shifted`] ist er
/// sofort an seinem endgültigen Platz anklickbar.
pub fn toward<R>(ui: &mut egui::Ui, opacity: f32, scale: f32, point: Pos2, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    // `point` bleibt, wo er ist; alles andere rückt auf ihn zu.
    let transform = TSTransform::new(point.to_vec2() * (1.0 - scale), scale);
    ui.with_visual_transform(transform, |ui| {
        ui.multiply_opacity(opacity);
        add(ui)
    })
    .inner
}

/// Klappt einen Bereich auf und zu. Beim Zuklappen ist er noch kurz zu sehen, nimmt aber keine
/// Eingaben mehr an.
pub fn reveal(ui: &mut egui::Ui, id: &str, open: bool, add: impl FnOnce(&mut egui::Ui)) {
    reveal_with(ui, id, open, None, add);
}

/// Wie [`reveal`] in [`crate::theme::scroll_area`] für Bereiche, die höher als die Ansicht sein können: Die Zeile
/// darüber, `row` Punkte hoch, bleibt zu sehen. Dort beginnt das Lesen, und dort klappt man wieder zu.
pub fn reveal_below(ui: &mut egui::Ui, id: &str, open: bool, row: f32, add: impl FnOnce(&mut egui::Ui)) {
    reveal_with(ui, id, open, Some(row), add);
}

fn reveal_with(ui: &mut egui::Ui, id: &str, open: bool, row: Option<f32>, add: impl FnOnce(&mut egui::Ui)) {
    let id = Id::unique(id);
    let t = switch(ui.ctx(), id, open);
    let area = ui.available_rect_before_wrap();
    let mut builder = UiBuilder::new().max_rect(area).layout(Layout::top_down(Align::Min));
    if !open {
        builder = builder.disabled();
    }
    // Auch zugeklappt anlegen: egui zählt Bereiche mit, und die Ids darunter sollen gleich bleiben.
    let mut child = ui.new_child(builder);
    let moving = id.with("moving");
    if row.is_some() && !open {
        ui.data_mut(|d| d.insert_temp(moving, true));
    }
    if t == 0.0 {
        return;
    }
    if t < 1.0 {
        // Die Höhe ist erst nach dem Zeichnen bekannt, hier zählt die vom vorigen Durchlauf.
        let known: f32 = ui.data(|d| d.get_temp(id)).unwrap_or_default();
        child.shrink_clip_rect(area.with_max_y(area.top() + known * t).expand2(egui::vec2(1.0, 0.0)));
        child.multiply_opacity(t);
        if open && row.is_none() {
            // Öffnet sich der Bereich am unteren Rand, rollt die Ansicht mit, damit er zu sehen ist.
            ui.scroll_to_rect(area.with_max_y(area.top() + known * t), None);
        }
    }
    // Ein gesperrtes Textfeld mit Fokus nimmt in egui noch einen Durchlauf lang Eingaben an, deshalb bekommt
    // ein Bereich beim Zuklappen gar keine zu sehen.
    let events = if open { Vec::new() } else { ui.input_mut(|i| std::mem::take(&mut i.events)) };
    add(&mut child);
    if !open {
        ui.input_mut(|i| i.events = events);
    }
    let height = child.min_rect().height();
    // Auch im ersten Bild danach noch einmal, denn bis dahin hat sich der Inhalt darüber und darunter bewegt.
    if let Some(row) = row.filter(|_| open && ui.data(|d| d.get_temp(moving)).unwrap_or(true)) {
        ui.data_mut(|d| d.insert_temp(moving, t < 1.0));
        keep_in_view(ui, area.with_min_y(area.top() - row).with_max_y(area.top() + height * t));
    }
    ui.data_mut(|d| d.insert_temp(id, height));
    ui.advance_cursor_after_rect(Rect::from_min_size(area.min, egui::vec2(area.width(), height * t)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::run_ui;

    /// Ein Durchlauf zur Zeit `time`; gibt den Wert und die Wartezeit bis zum nächsten Bild zurück.
    fn at<R>(ctx: &egui::Context, time: f64, mut run: impl FnMut(&mut egui::Ui) -> R) -> (R, std::time::Duration) {
        let mut result = None;
        let input = egui::RawInput { time: Some(time), ..Default::default() };
        let out = run_ui(ctx, input, |ui| {
            egui::CentralPanel::default().show(ui, |ui| result = Some(run(ui)));
        });
        (result.unwrap(), out.viewport_output[&egui::ViewportId::ROOT].repaint_delay)
    }

    fn animated() -> egui::Context {
        let ctx = egui::Context::default();
        ctx.global_style_mut(|s| s.animation_time = ANIMATION_TIME);
        // egui zeichnet nach dem Start von selbst ein paar Mal neu.
        for k in 0..5 {
            at(&ctx, f64::from(k) * 0.01, |_| ());
        }
        ctx
    }

    #[test]
    fn new_content_appears_once_and_then_rests() {
        let ctx = animated();
        let step = |time, key: u32| at(&ctx, time, |ui| appear(ui.ctx(), Id::unique("x"), key));
        assert_eq!(step(1.0, 1).0, 1.0, "am Anfang ohne Bewegung");
        assert_eq!(step(2.0, 2).0, 0.0);
        let (half, delay) = step(2.1, 2);
        assert!(half > 0.5 && half < 1.0, "{half}");
        assert!(delay.is_zero(), "solange es läuft, folgt sofort das nächste Bild");
        step(2.5, 2);
        let (end, delay) = step(2.6, 2);
        assert_eq!(end, 1.0);
        assert!(delay > std::time::Duration::from_secs(1), "in Ruhe kein ständiges Neuzeichnen: {delay:?}");
    }

    #[test]
    fn without_animation_time_everything_is_there_at_once() {
        let ctx = animated();
        ctx.global_style_mut(|s| s.animation_time = 0.0);
        let id = Id::unique("x");
        for (time, on) in [(1.0, false), (1.01, true), (1.02, false)] {
            let (values, _) = at(&ctx, time, |ui| {
                let ctx = ui.ctx();
                (appear(ctx, id.with(1), on), switch(ctx, id.with(2), on), shake(ctx, id.with(3), on))
            });
            assert_eq!(values, (1.0, if on { 1.0 } else { 0.0 }, 0.0));
        }
    }

    #[test]
    fn revealed_area_grows_shrinks_and_ignores_input_while_closing() {
        let ctx = animated();
        let step = |time, open| {
            at(&ctx, time, |ui| {
                let top = ui.cursor().top();
                let mut enabled = None;
                ui.spacing_mut().item_spacing.y = 0.0;
                reveal(ui, "x", open, |ui| {
                    enabled = Some(ui.is_enabled());
                    ui.allocate_space(egui::vec2(10.0, 100.0));
                });
                (ui.cursor().top() - top, enabled)
            })
            .0
        };
        assert_eq!(step(1.0, false), (0.0, None), "zu wird gar nichts gezeichnet");
        let mut last = 0.0;
        for k in 1..=20 {
            let (height, enabled) = step(1.0 + f64::from(k) * 0.016, true);
            assert!(height >= last && enabled == Some(true));
            last = height;
        }
        assert_eq!(last, 100.0);
        let (height, enabled) = step(1.35, false);
        assert!(height > 0.0 && height < 100.0 && enabled == Some(false), "{height} {enabled:?}");
        for k in 1..=20 {
            step(1.35 + f64::from(k) * 0.016, false);
        }
        assert_eq!(step(2.0, false), (0.0, None));
    }
}
