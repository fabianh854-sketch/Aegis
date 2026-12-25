//! Größe des Fensters: von [`MIN_SIZE`] bis [`MAX_SIZE`] frei am Rand und an den Ecken zu ziehen. Die gezogene
//! Größe steht in `window.json` und gilt beim nächsten Start wieder.

use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use eframe::egui::{self, CursorIcon, Id, Pos2, Rect, ResizeDirection, Sense, Vec2, ViewportCommand};
use serde::{Deserialize, Serialize};
use windows_sys::Win32::{
    Foundation::RECT,
    Graphics::Gdi::{GetMonitorInfoW, MonitorFromRect, MONITORINFO, MONITOR_DEFAULTTONEAREST},
};

/// Kleinste Größe und zugleich die beim Start, solange keine andere gemerkt ist.
pub const MIN_SIZE: Vec2 = egui::vec2(880.0, 560.0);
pub const MAX_SIZE: Vec2 = egui::vec2(1280.0, 800.0);

/// So lange muss eine neue Größe stehen, bevor sie gespeichert wird; beim Ziehen ändert sie sich laufend.
const SETTLE: Duration = Duration::from_secs(1);

/// So breit ist der Streifen am Rand, an dem man zieht.
const EDGE: f32 = 5.0;
/// Seitenlänge der Fläche in jeder Ecke. Sie endet vor der sichtbaren Fläche von „Fenster schließen“.
const CORNER: f32 = 10.0;

/// Legt die kleinste Größe fest, sobald das Fenster da ist. Ist der Bildschirm kleiner als [`MIN_SIZE`], hat
/// eframe das Fenster schon verkleinert; eine feste Untergrenze schöbe es wieder über den Bildschirmrand.
pub fn keep_minimum(cc: &eframe::CreationContext<'_>) {
    let Some(window) = cc.winit_window() else { return };
    let mut size = window.inner_size().to_logical::<f32>(window.scale_factor());
    size.width = size.width.min(MIN_SIZE.x);
    size.height = size.height.min(MIN_SIZE.y);
    window.set_min_inner_size(Some(size));
}

/// Das Fenster hat keinen Rahmen von Windows, also auch keinen Rand zum Ziehen. Als Letztes aufrufen, damit
/// die Ränder über allem anderen liegen. Gibt zurück, ob gerade ein Zug beginnt; dann gehört vor das nächste
/// Bild ein [`release_mouse`].
pub(super) fn resize_edges(ui: &egui::Ui, window: Rect) -> bool {
    let mut started = false;
    for (n, (area, direction, cursor)) in areas(window).into_iter().enumerate() {
        let response = ui.interact(area, Id::unique(("resize", n)), Sense::DRAG);
        if response.hovered() || response.dragged() {
            ui.ctx().set_cursor_icon(cursor);
        }
        if response.drag_started_by(egui::PointerButton::Primary) {
            // Ab hier zieht Windows selbst und hält dabei die kleinste und die größte Größe ein.
            ui.ctx().send_viewport_cmd(ViewportCommand::BeginResize(direction));
            started = true;
        }
    }
    started
}

/// Meldet egui die Maustaste als losgelassen, sobald Windows den Zug übernommen hat. Das echte Loslassen geht
/// verloren, wenn der Zeiger dabei neben dem Fenster steht, also bei jedem Zug über die größte Größe hinaus.
/// Danach hielte egui die Taste für gedrückt, und der nächste Zug käme nicht an.
pub(super) fn release_mouse(ctx: &egui::Context, input: &mut egui::RawInput) {
    let Some(pos) = ctx.input(|i| i.pointer.latest_pos()) else { return };
    let (button, modifiers) = (egui::PointerButton::Primary, egui::Modifiers::NONE);
    input.events.insert(0, egui::Event::PointerButton { pos, button, pressed: false, modifiers });
}

/// Erst die Ränder, dann die Ecken, die darüber liegen.
fn areas(w: Rect) -> [(Rect, ResizeDirection, CursorIcon); 8] {
    use ResizeDirection::{East, North, NorthEast, NorthWest, South, SouthEast, SouthWest, West};
    let corner = |at: Pos2| Rect::from_center_size(at, Vec2::splat(2.0 * CORNER)).intersect(w);
    [
        (w.with_max_y(w.top() + EDGE), North, CursorIcon::ResizeVertical),
        (w.with_min_y(w.bottom() - EDGE), South, CursorIcon::ResizeVertical),
        (w.with_max_x(w.left() + EDGE), West, CursorIcon::ResizeHorizontal),
        (w.with_min_x(w.right() - EDGE), East, CursorIcon::ResizeHorizontal),
        (corner(w.left_top()), NorthWest, CursorIcon::ResizeNwSe),
        (corner(w.right_bottom()), SouthEast, CursorIcon::ResizeNwSe),
        (corner(w.right_top()), NorthEast, CursorIcon::ResizeNeSw),
        (corner(w.left_bottom()), SouthWest, CursorIcon::ResizeNeSw),
    ]
}

/// Eine eigene Datei statt `settings.json`: So kann das Merken der Größe nie eine Schutzeinstellung überschreiben.
#[derive(Serialize, Deserialize)]
struct Stored {
    width: f32,
    height: f32,
}

/// `%APPDATA%\Aegis\window.json`
fn path() -> Option<PathBuf> {
    aegis_update::roaming_dir().map(|dir| dir.join("window.json"))
}

/// Die gemerkte Größe. Jedes Problem (fehlt, kaputt) ergibt [`MIN_SIZE`], und mehr oder weniger als erlaubt
/// wird nie daraus.
pub(super) fn load(path: &Path) -> Vec2 {
    let stored = fs::read(path).ok().and_then(|data| serde_json::from_slice::<Stored>(&data).ok());
    stored.map_or(MIN_SIZE, |s| egui::vec2(s.width, s.height).clamp(MIN_SIZE, MAX_SIZE))
}

/// Die Größe, mit der das Fenster startet.
pub fn initial_size() -> Vec2 {
    path().map_or(MIN_SIZE, |path| load(&path))
}

/// Speichert die Größe, sobald sie sich ändert.
#[derive(Default)]
pub(super) struct SizeMemory {
    /// `None`: nichts speichern.
    path: Option<PathBuf>,
    /// Größe im letzten Bild. Die erste ist die vom Start und wird nie gespeichert: Auf einem kleinen
    /// Bildschirm ist sie kleiner als die gewählte.
    size: Option<Vec2>,
    /// Seit wann die neue Größe noch nicht in der Datei steht.
    unsaved: Option<Instant>,
}

impl SizeMemory {
    pub fn new(path: Option<PathBuf>) -> Self {
        Self { path, ..Self::default() }
    }

    /// Für `%APPDATA%\Aegis\window.json`.
    pub fn in_app_data() -> Self {
        Self::new(path())
    }

    /// In jedem Bild aufrufen.
    pub fn follow(&mut self, ctx: &egui::Context, now: Instant) {
        // Minimiert meldet Windows keine Größe, mit der sich etwas anfangen ließe.
        if ctx.input(|i| i.viewport().minimized) == Some(true) {
            return;
        }
        // Mal Zoom: Mit Strg und Plus vergrößert egui nur den Inhalt, nicht das Fenster.
        let size = (ctx.viewport_rect().size() * ctx.zoom_factor()).round();
        if self.size.replace(size).is_some_and(|before| before != size) {
            self.unsaved = Some(now);
            ctx.request_repaint_after(SETTLE);
        }
    }

    /// Speichert, wenn die Größe nicht mehr in Bewegung ist. So bleibt sie auch erhalten, wenn Windows Aegis
    /// beim Herunterfahren einfach beendet.
    pub fn save_when_settled(&mut self, ctx: &egui::Context, now: Instant) {
        let Some(since) = self.unsaved else { return };
        match SETTLE.checked_sub(now.duration_since(since)) {
            Some(wait) if !wait.is_zero() => ctx.request_repaint_after(wait),
            _ => self.save(),
        }
    }

    /// Speichert, was noch aussteht.
    pub fn save(&mut self) {
        if self.unsaved.take().is_none() {
            return;
        }
        let (Some(path), Some(size)) = (&self.path, self.size) else { return };
        // Nur Bequemlichkeit: Geht das Schreiben schief, startet Aegis mit der bisherigen Größe.
        if let Ok(data) = serde_json::to_vec(&Stored { width: size.x, height: size.y }) {
            let _ = aegis_update::write_atomic(path, &data);
        }
    }
}

/// Eine gemerkte Größe kann über den Bildschirm hinausragen, etwa nach einem Wechsel von einem größeren.
/// Dann wird das Fenster hineingeschoben und notfalls verkleinert. In kleinster Größe bleibt alles, wie es ist.
pub fn keep_on_screen(cc: &eframe::CreationContext<'_>) {
    let Some(window) = cc.winit_window() else { return };
    let scale = window.scale_factor();
    let minimum = (f64::from(MIN_SIZE.x) * scale, f64::from(MIN_SIZE.y) * scale);
    let (mut inner, outer) = (window.inner_size(), window.outer_size());
    if f64::from(inner.width) <= minimum.0 && f64::from(inner.height) <= minimum.1 {
        return;
    }
    let Ok(mut at) = window.outer_position() else { return };
    let (width, height) = (outer.width as i32, outer.height as i32);
    let rect = RECT { left: at.x, top: at.y, right: at.x + width, bottom: at.y + height };
    let mut monitor =
        MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, rcMonitor: rect, rcWork: rect, dwFlags: 0 };
    // SAFETY: `rect` und `monitor` leben über die Aufrufe, `cbSize` nennt die Größe von `monitor`.
    if unsafe { GetMonitorInfoW(MonitorFromRect(&rect, MONITOR_DEFAULTTONEAREST), &mut monitor) } == 0 {
        return;
    }
    // Die Arbeitsfläche ist der Bildschirm ohne Taskleiste.
    let work = monitor.rcWork;
    let (x, fitted_width) = fit_axis(at.x, width, work.left, work.right, minimum.0.round() as i32);
    let (y, fitted_height) = fit_axis(at.y, height, work.top, work.bottom, minimum.1.round() as i32);
    if (fitted_width, fitted_height) != (width, height) {
        inner.width = inner.width.saturating_sub((width - fitted_width) as u32);
        inner.height = inner.height.saturating_sub((height - fitted_height) as u32);
        let _ = window.request_inner_size(inner);
    }
    if (x, y) != (at.x, at.y) {
        (at.x, at.y) = (x, y);
        window.set_outer_position(at);
    }
}

/// Anfang und Länge in einer Richtung, so dass beides zwischen `start` und `end` liegt. Kleiner als `minimum`
/// wird die Länge dabei nicht; reicht der Platz nicht, beginnt das Fenster bei `start`.
pub(super) fn fit_axis(pos: i32, len: i32, start: i32, end: i32, minimum: i32) -> (i32, i32) {
    let len = len.min((end - start).max(minimum));
    (pos.min(end - len).max(start), len)
}
