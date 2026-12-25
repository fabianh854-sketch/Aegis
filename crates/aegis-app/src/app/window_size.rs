//! Größe des Fensters: von [`MIN_SIZE`] bis [`MAX_SIZE`] frei am Rand und an den Ecken zu ziehen.

use eframe::egui::{self, CursorIcon, Id, Pos2, Rect, ResizeDirection, Sense, Vec2, ViewportCommand};

/// Größe beim Start und zugleich die kleinste.
pub const MIN_SIZE: Vec2 = egui::vec2(880.0, 560.0);
pub const MAX_SIZE: Vec2 = egui::vec2(1280.0, 800.0);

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
