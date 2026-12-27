//! Farben, Schriften und Stil nach dem ursprünglichen Design-Entwurf (nur noch im Git-Verlauf).
//! Die Farbwerte sind aus oklch-Angaben nach sRGB umgerechnet. Hintergrund und Flächen sind ein
//! dezentes Dunkelgrau, etwas heller als im Entwurf.

use eframe::egui::{self, Color32, CornerRadius, FontFamily, FontId, Margin, RichText, Stroke, TextStyle, Vec2};
use winit::platform::windows::WindowExtWindows;

use crate::motion;

pub const PANEL: Color32 = Color32::from_rgb(0x16, 0x17, 0x19); // oklch(0.205 …) Fenster, Seitenleiste
pub const SURFACE: Color32 = Color32::from_rgb(0x1f, 0x21, 0x23); // oklch(0.245 …) Felder, Listen
pub const SURFACE_HI: Color32 = Color32::from_rgb(0x29, 0x2c, 0x2f); // oklch(0.29 …) Auswahl, Karten
pub const BORDER: Color32 = Color32::from_rgb(0x3c, 0x3f, 0x43);
pub const TEXT: Color32 = Color32::from_rgb(0xf0, 0xf2, 0xf4);
pub const MUTED: Color32 = Color32::from_rgb(0xa7, 0xab, 0xb1);
pub const ACCENT: Color32 = Color32::from_rgb(0x61, 0xda, 0x92);
pub const ACCENT_TEXT: Color32 = Color32::from_rgb(0x0a, 0x14, 0x0e);
pub const DANGER: Color32 = Color32::from_rgb(0xff, 0x94, 0x8c);

/// Schriftfamilie für Überschriften (Source Serif 4).
pub const SERIF: &str = "serif";
/// IBM Plex Sans Medium (Gewicht 500), für Buttons und Eintragstitel.
pub const SANS_MEDIUM: &str = "sans_medium";
/// IBM Plex Mono Medium, für das erzeugte Passwort.
pub const MONO_MEDIUM: &str = "mono_medium";

pub fn serif() -> FontFamily {
    FontFamily::Name(SERIF.into())
}

pub fn sans_medium() -> FontFamily {
    FontFamily::Name(SANS_MEDIUM.into())
}

pub fn mono_medium() -> FontFamily {
    FontFamily::Name(MONO_MEDIUM.into())
}

/// Bindet die Schriften aus `aegis-app/assets/fonts` ein. Die Dateien sind per `include_bytes!` im Programm.
/// Lizenz: SIL Open Font License 1.1 (siehe `aegis-app/assets/fonts/OFL-*.txt`).
pub fn install_fonts(ctx: &egui::Context) {
    use egui::{FontData, FontDefinitions};

    let mut fonts = FontDefinitions::default();
    let files: [(&str, &'static [u8]); 5] = [
        ("plex_sans", include_bytes!("../../aegis-app/assets/fonts/IBMPlexSans-Regular.ttf")),
        ("plex_sans_medium", include_bytes!("../../aegis-app/assets/fonts/IBMPlexSans-Medium.ttf")),
        ("plex_mono", include_bytes!("../../aegis-app/assets/fonts/IBMPlexMono-Regular.ttf")),
        ("plex_mono_medium", include_bytes!("../../aegis-app/assets/fonts/IBMPlexMono-Medium.ttf")),
        ("source_serif", include_bytes!("../../aegis-app/assets/fonts/SourceSerif4-Regular.ttf")),
    ];
    for (name, bytes) in files {
        fonts.font_data.insert(name.to_owned(), FontData::from_static(bytes).into());
    }

    // Standardschrift und Monospace zuerst auf IBM Plex, die egui-Schriften bleiben als Ausweichliste.
    if let Some(list) = fonts.families.get_mut(&FontFamily::Proportional) {
        list.insert(0, "plex_sans".to_owned());
    }
    if let Some(list) = fonts.families.get_mut(&FontFamily::Monospace) {
        list.insert(0, "plex_mono".to_owned());
    }
    fonts.families.insert(serif(), vec!["source_serif".to_owned(), "plex_sans".to_owned()]);
    fonts.families.insert(sans_medium(), vec!["plex_sans_medium".to_owned(), "plex_sans".to_owned()]);
    fonts.families.insert(mono_medium(), vec!["plex_mono_medium".to_owned(), "plex_mono".to_owned()]);
    ctx.set_fonts(fonts);
}

/// Bereitet App und Installer beim Start vor: Schriften, Aussehen und Fenster.
pub fn init(cc: &eframe::CreationContext<'_>) {
    install_fonts(&cc.egui_ctx);
    apply(&cc.egui_ctx);
    // eframe schaltet für Fenster ohne Windows-Rahmen einen Schatten ein. Er ist eckig und zieht oben eine
    // Linie, das passt nicht zu den runden Ecken.
    if let Some(window) = cc.winit_window() {
        window.set_undecorated_shadow(false);
    }
}

/// Setzt das dunkle Farbschema, die Schriftgrößen und Abstände passend zum Entwurf.
pub fn apply(ctx: &egui::Context) {
    // Aegis ist immer dunkel. Ohne feste Wahl wechselt egui bei hellem Windows-Design auf sein
    // eigenes helles Schema, für das die Farben unten nicht gelten.
    ctx.set_theme(egui::Theme::Dark);

    let mut v = egui::Visuals::dark();
    v.panel_fill = PANEL;
    v.window_fill = PANEL;
    v.extreme_bg_color = SURFACE;
    v.override_text_color = Some(TEXT);
    v.selection.bg_fill = ACCENT.gamma_multiply(0.3);
    v.selection.stroke = Stroke::new(1.0_f32, ACCENT); // Rahmen eines fokussierten Eingabefelds
    widget(&mut v.widgets.noninteractive, PANEL);
    widget(&mut v.widgets.inactive, SURFACE);
    widget(&mut v.widgets.hovered, SURFACE_HI);
    widget(&mut v.widgets.active, SURFACE_HI);
    widget(&mut v.widgets.open, SURFACE);
    ctx.set_visuals(v);

    // Das Mausrad wertet `scroll_area_with` selbst aus, sonst würde egui zusätzlich rollen.
    ctx.options_mut(|o| o.input_options.line_scroll_speed = 0.0);
    // Ein Feld verliert den Fokus schon beim Drücken daneben. Beim Loslassen (Vorgabe) nähme egui ihn auch dem
    // Suchfeld wieder weg, das derselbe Klick auf die Lupe in der Seitenleiste gerade öffnet.
    ctx.options_mut(|o| o.input_options.surrender_focus_on = egui::SurrenderFocusOn::Presses);
    // So viel Zeit darf zwischen den zwei Klicks eines Doppelklicks liegen. egui lässt nur 0,3 s.
    ctx.options_mut(|o| o.input_options.max_double_click_delay = 0.5);
    // Die Symbole sind auf halbe Pixel genau gezeichnet. egui würde nur ihre waagerechten und senkrechten
    // Linien verschieben und sie damit verziehen.
    ctx.tessellation_options_mut(|o| o.round_line_segments_to_pixels = false);

    ctx.global_style_mut(|s| {
        s.animation_time = motion::ANIMATION_TIME;
        s.spacing.item_spacing = egui::vec2(10.0, 8.0);
        s.spacing.button_padding = egui::vec2(14.0, 6.0);
        s.text_styles = [
            (TextStyle::Small, FontId::proportional(13.0)),
            (TextStyle::Body, FontId::proportional(14.0)),
            (TextStyle::Button, FontId::proportional(14.0)),
            (TextStyle::Monospace, FontId::monospace(13.0)),
            (TextStyle::Heading, FontId::new(28.0, serif())),
        ]
        .into();
    });
}

fn widget(w: &mut egui::style::WidgetVisuals, fill: Color32) {
    w.bg_fill = fill;
    w.weak_bg_fill = fill;
    w.bg_stroke = Stroke::new(1.0_f32, BORDER);
    w.corner_radius = CornerRadius::same(8);
    w.fg_stroke = Stroke::new(1.0_f32, TEXT);
    w.expansion = 0.0; // sonst springt der Rahmen unter der Maus um 1 px; stattdessen wechselt die Farbe
}

// ---- Text ----------------------------------------------------------------

/// Überschrift in Source Serif 4.
pub fn heading(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).size(size).family(serif())
}

/// Überschrift einer Seite, in App und Installer überall gleich groß.
pub fn page_title(text: impl Into<String>) -> RichText {
    heading(text, 28.0)
}

/// Text in IBM Plex Sans Medium.
pub fn medium(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).size(size).family(sans_medium())
}

/// Gedämpfter Text, z. B. Feldbeschriftungen.
pub fn muted(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).size(size).color(MUTED)
}

// ---- Buttons -------------------------------------------------------------

/// Knopf mit Text, dessen Farbe unter der Maus weich wechselt.
pub struct Button {
    text: RichText,
    look: Look,
    min_size: Vec2,
    corner_radius: u8,
}

#[derive(Clone, Copy)]
enum Look {
    /// Gefüllte Fläche mit dunklem Text.
    Filled(Color32),
    /// Nur ein Rahmen.
    Outlined,
    /// Nur Text in dieser Farbe.
    Link(Color32),
}

impl Button {
    fn new(text: RichText, look: Look) -> Self {
        Self { text, look, min_size: egui::vec2(0.0, 36.0), corner_radius: 8 }
    }

    /// Gefüllter Knopf in `fill` mit eigener Schriftgröße.
    pub fn filled(text: impl Into<String>, size: f32, fill: Color32) -> Self {
        Self::new(medium(text, size).color(ACCENT_TEXT), Look::Filled(fill))
    }

    pub fn min_size(mut self, min_size: Vec2) -> Self {
        self.min_size = min_size;
        self
    }

    pub fn corner_radius(mut self, corner_radius: u8) -> Self {
        self.corner_radius = corner_radius;
        self
    }
}

impl egui::Widget for Button {
    fn ui(self, ui: &mut egui::Ui) -> egui::Response {
        // Die Farbe muss vor dem Zeichnen feststehen: Maßgeblich ist die Maus im vorigen Durchlauf.
        let id = ui.next_auto_id();
        let last = ui.ctx().read_response(id);
        let (over, down) = last.map_or((false, false), |r| {
            (r.enabled() && (r.hovered() || r.has_focus()), r.enabled() && r.is_pointer_button_down_on())
        });
        let over = motion::hover(ui.ctx(), id, over);
        let down = motion::hover(ui.ctx(), id.with("down"), down);

        // Gesperrt verblassen nur Fläche und Rahmen: Halb durchsichtige Schrift wäre auf dem Grün kaum zu lesen.
        let opacity = ui.opacity();
        let fade = if ui.is_enabled() { 1.0 } else { ui.visuals().disabled_alpha() };
        ui.set_opacity(opacity / fade);

        let button = match self.look {
            Look::Filled(fill) => {
                let fill = motion::mix(motion::mix(fill, Color32::WHITE, 0.22 * over), Color32::BLACK, 0.18 * down);
                egui::Button::new(self.text).fill(fill.gamma_multiply(fade)).stroke(Stroke::NONE)
            }
            Look::Outlined => {
                let fill = motion::mix(motion::mix(Color32::TRANSPARENT, SURFACE_HI, over), BORDER, 0.6 * down);
                let border = motion::mix(BORDER, MUTED, 0.45 * over);
                egui::Button::new(self.text)
                    .fill(fill.gamma_multiply(fade))
                    .stroke(Stroke::new(1.0_f32, border.gamma_multiply(fade)))
            }
            Look::Link(color) => {
                let lit = if color == MUTED { TEXT } else { motion::mix(color, Color32::WHITE, 0.5) };
                let color = motion::mix(motion::mix(color, lit, over), color, 0.6 * down);
                egui::Button::new(self.text.color(color)).frame(false).small()
            }
        };
        let button = match self.look {
            Look::Link(_) => button,
            _ => button.min_size(self.min_size).corner_radius(self.corner_radius),
        };
        let response = ui.add(button);
        ui.set_opacity(opacity);
        response
    }
}

/// Primärer Button in Akzentgrün (z. B. „Speichern“), 36 px hoch.
pub fn accent_button(text: impl Into<String>) -> Button {
    Button::filled(text, 14.0, ACCENT)
}

/// Sekundärer Button mit Rahmen (z. B. „Abbrechen“), 36 px hoch.
pub fn secondary_button(text: impl Into<String>) -> Button {
    Button::new(RichText::new(text).size(14.0).color(TEXT), Look::Outlined)
}

/// Textlink ohne Rahmen (z. B. „Kopieren“, „Löschen“).
pub fn link_button(text: impl Into<String>, color: Color32, size: f32) -> Button {
    Button::new(RichText::new(text).size(size), Look::Link(color))
}

// ---- Flächen und Felder --------------------------------------------------

/// Innenabstand aller Karten.
pub const CARD_PADDING: i8 = 16;

/// Fläche des ganzen Fensters mit Radius 12, bewusst ohne Rahmen: Er wäre am Fensterrand abgeschnitten und
/// nur an den runden Ecken als grauer Bogen zu sehen.
pub fn window() -> egui::Frame {
    egui::Frame::new().fill(PANEL).corner_radius(12)
}

/// Fläche ohne Rahmen mit Radius 12 (Generator-Karte, Verschlüsselungs-Hinweis).
pub fn plain_card(fill: Color32) -> egui::Frame {
    egui::Frame::new().fill(fill).corner_radius(12).inner_margin(CARD_PADDING)
}

/// Fläche mit 1 px breitem Rahmen. `padding` zählt ab dem äußeren Rand: egui rechnet den Rahmen sonst dazu,
/// und der Inhalt stünde nicht bündig mit Flächen ohne Rahmen.
pub fn outlined(fill: Color32, border: Color32, corner_radius: u8, padding: Margin) -> egui::Frame {
    egui::Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, border))
        .corner_radius(corner_radius)
        .inner_margin(padding - 1)
}

/// Kleine Karte mit Rahmen, z. B. für das Formular „Master-Passwort ändern“.
pub fn card() -> egui::Frame {
    card_with(Margin::same(CARD_PADDING))
}

/// Wie [`card`] mit eigenem Innenabstand.
pub fn card_with(padding: Margin) -> egui::Frame {
    outlined(SURFACE, BORDER, 12, padding)
}

/// Karte, die über dem Fenster schwebt, z. B. die Liste der Meldungen.
pub fn floating_card(padding: Margin) -> egui::Frame {
    card_with(padding).shadow(egui::epaint::Shadow {
        offset: [0, 6],
        blur: 24,
        spread: 0,
        color: Color32::from_black_alpha(140),
    })
}

/// Rötliche Karte für Warnungen und Fehler, die mehr als eine kurze Zeile brauchen.
pub fn danger_card() -> egui::Frame {
    card().fill(DANGER.gamma_multiply(0.12)).stroke(Stroke::new(1.0_f32, DANGER.gamma_multiply(0.5)))
}

/// Breite des Scrollbalkens.
const SCROLL_BAR_WIDTH: f32 = 4.0;
/// Abstand zwischen Inhalt und Scrollbalken.
const SCROLL_BAR_GAP: f32 = 12.0;
/// So weit ragt die Scroll-Spur in den rechten Innenabstand der Ansicht hinein. Der Inhalt
/// endet dadurch an derselben Stelle wie auf Seiten ohne Scrollen.
const SCROLL_LANE: f32 = SCROLL_BAR_WIDTH + SCROLL_BAR_GAP;

/// So weit rollt eine Raste des Mausrads, wo es keine gleich hohen Felder gibt. So viel wie in der Liste
/// der Einträge, damit sich das Scrollen überall gleich anfühlt.
const WHEEL_STEP: f32 = 68.0;

/// Senkrechter Scrollbereich im Stil des Entwurfs: ein 4 px schmaler, runder Griff in einer
/// eigenen Spur rechts neben dem Inhalt (überdeckt nie Schalter oder Buttons), ohne sichtbare
/// Schiene; beim Überfahren und Ziehen wird er heller. Braucht rechts 16 px freien Rand.
/// Das Mausrad rollt weich; der Inhalt bleibt stehen, wo er ausläuft.
pub fn scroll_area<R>(ui: &mut egui::Ui, add_contents: impl FnOnce(&mut egui::Ui) -> R) -> R {
    scroll_area_with(ui, None, add_contents)
}

/// Wie [`scroll_area`] für eine Liste gleich hoher Felder. Eine Raste des Mausrads rollt weich genau ein
/// Feld weiter, und die Liste bleibt immer auf einem ganzen Feld stehen. `pitch` ist der Abstand von
/// einem Feld zum nächsten.
pub fn snapping_scroll_area<R>(ui: &mut egui::Ui, pitch: f32, add_contents: impl FnOnce(&mut egui::Ui) -> R) -> R {
    scroll_area_with(ui, Some(pitch), add_contents)
}

fn scroll_area_with<R>(ui: &mut egui::Ui, pitch: Option<f32>, add_contents: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let content_style = ui.style().clone();
    let rect = ui.available_rect_before_wrap();
    let lane = rect.with_max_x(rect.max.x + SCROLL_LANE);
    let mut outer = ui.new_child(egui::UiBuilder::new().max_rect(lane).layout(*ui.layout()));

    // egui malt den Griff in der Hintergrundfarbe der Widgets und die Schiene in `extreme_bg_color`.
    // Beides gilt nur für diesen äußeren Bereich; der Inhalt bekommt unten wieder den normalen Stil.
    let style = outer.style_mut();
    style.spacing.scroll = egui::style::ScrollStyle {
        floating: false,
        bar_width: SCROLL_BAR_WIDTH,
        bar_inner_margin: SCROLL_BAR_GAP,
        bar_outer_margin: 0.0,
        handle_min_length: 32.0,
        fade: egui::style::ScrollFadeStyle { strength: 0.0, ..Default::default() },
        kinetic: egui::style::KineticScrollStyle { rubber_band: false, ..Default::default() },
        ..egui::style::ScrollStyle::solid()
    };
    let v = &mut style.visuals;
    v.extreme_bg_color = Color32::TRANSPARENT;
    for (w, color) in
        [(&mut v.widgets.inactive, BORDER), (&mut v.widgets.hovered, MUTED), (&mut v.widgets.active, MUTED)]
    {
        w.bg_fill = color;
        w.corner_radius = (SCROLL_BAR_WIDTH / 2.0).into();
    }

    let id = outer.scope_id();
    let mut area = egui::ScrollArea::vertical().auto_shrink([false, true]);
    if let Some(offset) = motion::rolled(ui.ctx(), id) {
        area = area.vertical_scroll_offset(offset);
    }
    let output = area.show(&mut outer, |ui| {
        ui.set_style(content_style);
        // Passt alles ohne Scrollen, bleibt die Spur leer, statt dass der Inhalt breiter wird.
        ui.set_max_width(rect.width());
        add_contents(ui)
    });
    let max = (output.content_size.y - output.inner_rect.height()).max(0.0);
    let held = ui.input(|i| i.pointer.any_down());
    let step = pitch.unwrap_or(WHEEL_STEP);
    let wheel = if ui.rect_contains_pointer(lane) { -step * ui.input(wheel_lines) } else { 0.0 };
    let offset = output.state.unclamped_offset().y;
    motion::follow(ui.ctx(), id, offset, output.inner_rect);
    motion::roll(ui.ctx(), id, offset, max, pitch, wheel, held);
    ui.advance_cursor_after_rect(outer.min_rect().intersect(rect));
    output.inner
}

/// Rasten des Mausrads in diesem Durchlauf, nach oben positiv. Bei Touchpads auch Bruchteile davon.
fn wheel_lines(input: &egui::InputState) -> f32 {
    let lines = |event: &egui::Event| match event {
        egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta, modifiers, .. } if modifiers.is_none() => {
            delta.y
        }
        _ => 0.0,
    };
    input.events.iter().map(lines).sum()
}

/// Höhe aller einzeiligen Eingabefelder und der großen Knöpfe daneben oder darunter.
pub const FIELD_HEIGHT: f32 = 44.0;

/// Einzeiliges Eingabefeld wie im Entwurf: 44 px hoch, 15 px Schrift, 14 px Innenabstand.
pub fn input(text: &mut String) -> egui::TextEdit<'_> {
    egui::TextEdit::singleline(text)
        .font(FontId::proportional(15.0))
        .margin(Margin::symmetric(14, 12))
        .desired_width(f32::INFINITY)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::run_ui;

    #[test]
    fn colors_do_not_follow_the_windows_theme() {
        for system in [egui::Theme::Light, egui::Theme::Dark] {
            let ctx = egui::Context::default();
            install_fonts(&ctx);
            apply(&ctx);
            // Das Windows-Design meldet egui erst mit dem ersten Durchlauf, also nach `apply`.
            let input = egui::RawInput { system_theme: Some(system), ..Default::default() };
            let _ = run_ui(&ctx, input, |_| {});
            let style = ctx.global_style();
            assert_eq!(style.visuals.extreme_bg_color, SURFACE, "Eingabefelder bei {system:?}");
            assert_eq!(style.visuals.override_text_color, Some(TEXT), "Text bei {system:?}");
            assert_eq!(style.spacing.item_spacing, egui::vec2(10.0, 8.0), "Abstände bei {system:?}");
        }
    }

    #[test]
    fn buttons_change_color_softly_under_the_mouse() {
        let ctx = egui::Context::default();
        install_fonts(&ctx);
        apply(&ctx);
        let pos = egui::pos2(20.0, 20.0);
        let mut time = 0.0;
        let mut fill = |events: Vec<egui::Event>, wait: f64| {
            time += wait;
            let mut area = egui::Rect::NOTHING;
            let input = egui::RawInput { time: Some(time), events, ..Default::default() };
            let shapes = run_ui(&ctx, input, |ui| {
                egui::CentralPanel::default().show(ui, |ui| area = ui.add(secondary_button("Text")).rect);
            })
            .shapes;
            let button = shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Rect(r) if r.rect == area => Some(r.fill),
                _ => None,
            });
            button.expect("Fläche des Knopfs")
        };
        assert_eq!(fill(vec![], 0.016), Color32::TRANSPARENT);
        fill(vec![egui::Event::PointerMoved(pos)], 0.016);
        let first = fill(vec![], 0.016);
        assert!(first != Color32::TRANSPARENT && first != SURFACE_HI, "unterwegs: {first:?}");
        for _ in 0..20 {
            fill(vec![], 0.016);
        }
        assert_eq!(fill(vec![], 0.016), SURFACE_HI);
    }

    /// Ein Rahmen wäre am Fensterrand abgeschnitten und nur an den runden Ecken als grauer Bogen zu sehen.
    #[test]
    fn the_window_has_no_line_at_its_corners() {
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(880.0, 560.0));
        let ctx = egui::Context::default();
        let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
        let mut content = egui::Rect::NOTHING;
        let shapes = run_ui(&ctx, input, |ui| {
            egui::CentralPanel::default().frame(window()).show(ui, |ui| content = ui.max_rect());
        })
        .shapes;
        let rects: Vec<_> = shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Rect(r) => Some(r),
                _ => None,
            })
            .collect();
        assert_eq!(rects.len(), 1, "nur die Fläche des Fensters");
        assert_eq!((rects[0].fill, rects[0].corner_radius), (PANEL, CornerRadius::same(12)));
        assert!(rects[0].stroke.is_empty(), "kein Rahmen");
        assert_eq!((rects[0].rect, content), (screen, screen), "Fläche und Inhalt füllen das Fenster");
    }

    #[test]
    fn disabled_buttons_keep_readable_text() {
        let ctx = egui::Context::default();
        install_fonts(&ctx);
        apply(&ctx);
        let shapes = run_ui(&ctx, egui::RawInput::default(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| ui.add_enabled(false, accent_button("Text")));
        })
        .shapes;
        let faded = ACCENT.gamma_multiply(0.5);
        assert!(shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Rect(r) if r.fill == faded)), "Fläche verblasst");
        let text = shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(t) => Some((t.galley.job.sections[0].format.color, t.opacity_factor)),
            _ => None,
        });
        assert_eq!(text, Some((ACCENT_TEXT, 1.0)), "Schrift bleibt");
    }
}
