//! Ablauftests: treiben die App wie die Bildschirme, mit echtem Tresor im Temp-Ordner. Hier stehen die
//! gemeinsamen Helfer, die Tests je Thema in den Untermodulen.

mod about;
mod entries;
mod extra_key;
mod layout;
mod lock;
mod login_paste;
mod master;
mod messages;
mod motion;
mod pin;
mod restore;
mod scroll;
mod settings_page;
mod update;
mod window_size;

use std::{fs, time::Duration};

use eframe::egui::Pos2;

use super::{pin::PinProof, *};

/// Standard, solange nichts anderes gewählt ist.
const AUTO_LOCK_AFTER: Duration = Duration::from_secs(5 * 60);
const MASTER: &str = "Test-Master-2026!";
const NEW_MASTER: &str = "Neues-Master-2026!";

fn app(name: &str) -> (AegisApp, egui::Context) {
    let dir = std::env::temp_dir().join(format!("aegis-app-flow-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let local = dir.join("Stand");
    let files = VaultFiles {
        vault: dir.join("vault.aegis"),
        state: local.join("vault-state.dat"),
        key: local.join("vault-key.dat"),
    };
    (app_at(Ok(files)), egui::Context::default())
}

/// Frisch gestartete App für diesen Tresor, mit schnellem Argon2.
fn app_at(files: Result<VaultFiles, String>) -> AegisApp {
    let kdf = KdfParams { m_cost: 8, t_cost: 1, p_cost: 1 };
    let mut app = AegisApp { files, kdf, ..AegisApp::default() };
    app.load_master_attempts();
    app.check_extra_key();
    app
}

/// Wartet wie die Oberfläche, bis kein Hintergrund-Job mehr läuft.
fn settle(app: &mut AegisApp, ctx: &egui::Context) {
    settle_at(app, ctx, Instant::now());
}

fn settle_at(app: &mut AegisApp, ctx: &egui::Context, now: Instant) {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        app.poll_unlock_tasks(ctx, now);
        app.poll_extra_key(ctx, now);
        if app.pending.is_none() && app.pin_wrap.is_none() && app.extra_key.task.is_none() {
            return;
        }
        assert!(Instant::now() < deadline, "Hintergrund-Job wurde nicht fertig");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn master(app: &mut AegisApp, ctx: &egui::Context, password: &str) {
    master_at(app, ctx, password, Instant::now());
}

fn master_at(app: &mut AegisApp, ctx: &egui::Context, password: &str, now: Instant) {
    let first = app.files.as_ref().is_ok_and(|f| !f.vault.exists());
    *app.unlock_form.password = password.into();
    *app.unlock_form.confirm = password.into();
    app.unlock(first, ctx.clone(), now);
    settle_at(app, ctx, now);
}

fn pin(app: &mut AegisApp, ctx: &egui::Context, value: &str) {
    pin_at(app, ctx, value, Instant::now());
}

fn pin_at(app: &mut AegisApp, ctx: &egui::Context, value: &str, now: Instant) {
    *app.unlock_form.pin = value.into();
    app.unlock_with_pin(ctx.clone(), now);
    settle_at(app, ctx, now);
}

/// `current: None` = Ersteinrichtung, `Some` = Ändern in den Einstellungen.
fn set_pin(app: &mut AegisApp, ctx: &egui::Context, current: Option<&str>, new: &str) {
    *app.pin_form.current = current.unwrap_or_default().into();
    *app.pin_form.new = new.into();
    *app.pin_form.confirm = new.into();
    let proof = if current.is_some() { PinProof::CurrentPin } else { PinProof::FirstSetup };
    app.save_pin(ctx, proof, Instant::now());
    settle(app, ctx);
}

/// Neuer Tresor mit PIN 482915, offen.
fn ready(name: &str) -> (AegisApp, egui::Context) {
    let (mut app, ctx) = app(name);
    master(&mut app, &ctx, MASTER);
    set_pin(&mut app, &ctx, None, "482915");
    assert!(app.pin_lock.is_some());
    (app, ctx)
}

fn change_pin_at(app: &mut AegisApp, ctx: &egui::Context, current: &str, now: Instant) {
    *app.pin_form.current = current.into();
    *app.pin_form.new = "739164".into();
    *app.pin_form.confirm = "739164".into();
    app.save_pin(ctx, PinProof::CurrentPin, now);
    settle_at(app, ctx, now);
}

/// Drückt Strg+V im Feld mit dieser Id, mit `text` in der Zwischenablage.
fn paste(app: &mut AegisApp, ctx: &egui::Context, id: &str, text: &str) {
    let clipboard = MemoryClipboard::default();
    *clipboard.content.borrow_mut() = Some(text.into());
    app.clipboard = ClipboardGuard::new(Box::new(clipboard));
    paste_key(app, ctx, id, egui::Key::V, egui::Modifiers { ctrl: true, ..egui::Modifiers::COMMAND });
}

/// Drückt im Feld mit dieser Id eine Taste zum Einfügen, auf demselben Weg wie in der echten App.
fn paste_key(app: &mut AegisApp, ctx: &egui::Context, id: &str, key: egui::Key, modifiers: egui::Modifiers) {
    ctx.memory_mut(|m| m.request_focus(egui::Id::unique(id)));
    frame(app, ctx, Instant::now(), vec![]);
    let event = egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers };
    let mut input = egui::RawInput { events: vec![event], ..Default::default() };
    eframe::App::raw_input_hook(app, ctx, &mut input);
    frame(app, ctx, Instant::now(), input.events);
}

/// Tippt `text` in das Feld mit dieser Id.
fn type_into(app: &mut AegisApp, ctx: &egui::Context, id: &str, text: &str) {
    ctx.memory_mut(|m| m.request_focus(egui::Id::unique(id)));
    frame(app, ctx, Instant::now(), vec![]);
    type_text(app, ctx, text);
}

/// Ein Durchlauf von egui. Bilder für die Grafikkarte wirft er weg, was egui ausdrücklich verlangt.
fn run_ui(ctx: &egui::Context, input: egui::RawInput, ui: impl FnMut(&mut egui::Ui)) -> egui::FullOutput {
    let mut out = ctx.run_ui(input, ui);
    out.textures_delta.clear();
    out
}

impl AegisApp {
    /// Ein Durchlauf bei sichtbarem Fenster, wie ihn eframe macht.
    fn frame(&mut self, ui: &mut egui::Ui, now: Instant) {
        self.advance(ui.ctx(), now);
        self.draw(ui, now);
    }
}

/// Ein Durchlauf der ganzen Oberfläche mit diesen Eingaben.
fn frame(app: &mut AegisApp, ctx: &egui::Context, now: Instant, events: Vec<egui::Event>) -> egui::PlatformOutput {
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(880.0, 560.0))),
        events,
        ..Default::default()
    };
    ctx.enable_accesskit();
    let output = run_ui(ctx, input, |ui| app.frame(ui, now)).platform_output;
    // Zeigt der Fokus auf ein Feld, das es in diesem Bild nicht gibt, stürzt die App ab, sobald ein
    // Vorleseprogramm mitliest.
    let update = output.accesskit_update.as_ref().unwrap();
    assert!(update.nodes.iter().any(|(id, _)| *id == update.focus), "Fokus auf einem Feld, das nicht da ist");
    output
}

/// Offener Tresor mit Schriften, bereit zum Zeichnen. Ohne Bewegungen: Jeder Durchlauf zeigt gleich
/// das Ergebnis.
fn ready_to_draw(name: &str) -> (AegisApp, egui::Context) {
    let (app, ctx) = ready_to_animate(name);
    ctx.global_style_mut(|s| s.animation_time = 0.0);
    (app, ctx)
}

/// Wie [`ready_to_draw`], mit Bewegungen wie in der echten App.
fn ready_to_animate(name: &str) -> (AegisApp, egui::Context) {
    let (app, ctx) = ready(name);
    theme::install_fonts(&ctx);
    theme::apply(&ctx);
    (app, ctx)
}

/// Klickt in den Einstellungen auf eine Zeit bis zum automatischen Sperren, ohne sie zu übernehmen.
fn pick_lock_time(app: &mut AegisApp, ctx: &egui::Context, minutes: &str) {
    app.nav = Nav::Settings;
    let choice = place(&drawn(app, ctx), minutes).center();
    click(app, ctx, choice);
}

fn choose_lock_time(app: &mut AegisApp, ctx: &egui::Context, minutes: &str) {
    pick_lock_time(app, ctx, minutes);
    let apply = place(&drawn(app, ctx), "Übernehmen").center();
    click(app, ctx, apply);
}

fn text_edit_states(ctx: &egui::Context) -> usize {
    ctx.data(|d| d.count::<egui::widgets::text_edit::TextEditState>())
}

/// Tippt `text` in das fokussierte Feld, ein Zeichen je Durchlauf.
fn type_text(app: &mut AegisApp, ctx: &egui::Context, text: &str) {
    for c in text.chars() {
        frame(app, ctx, Instant::now(), vec![egui::Event::Text(c.to_string())]);
    }
}

/// Zwischenablage im Speicher; `content` bleibt für den Test sichtbar.
#[derive(Clone, Default)]
struct MemoryClipboard {
    content: std::rc::Rc<std::cell::RefCell<Option<String>>>,
}

impl Backend for MemoryClipboard {
    fn set_secret(&mut self, text: &str) -> Result<(), ()> {
        *self.content.borrow_mut() = Some(text.to_string());
        Ok(())
    }
    fn read(&mut self) -> Option<String> {
        Some(self.content.borrow().clone().unwrap_or_default())
    }
    fn clear(&mut self) -> bool {
        *self.content.borrow_mut() = None;
        true
    }
}

/// Rechteck jedes gezeichneten Textes, der `text` enthält, auf das Sichtbare beschnitten.
fn visible_text(shapes: &[egui::epaint::ClippedShape], text: &str) -> Vec<(Rect, Rect)> {
    let mut found = Vec::new();
    for clipped in shapes {
        if let egui::Shape::Text(shape) = &clipped.shape {
            if shape.galley.text().contains(text) {
                let full = shape.visual_bounding_rect();
                found.push((full, full.intersect(clipped.clip_rect)));
            }
        }
    }
    found
}

/// Text, den egui selbst in die Zwischenablage legen würde, also ungeschützt.
fn unprotected_copy(out: &egui::PlatformOutput) -> Option<&str> {
    out.commands.iter().find_map(|command| match command {
        egui::OutputCommand::CopyText(text) => Some(text.as_str()),
        _ => None,
    })
}

/// Klickt wie mit der Maus: hinfahren, drücken, loslassen.
fn click(app: &mut AegisApp, ctx: &egui::Context, pos: Pos2) {
    let (button, modifiers) = (egui::PointerButton::Primary, egui::Modifiers::NONE);
    frame(app, ctx, Instant::now(), vec![egui::Event::PointerMoved(pos)]);
    for pressed in [true, false] {
        frame(app, ctx, Instant::now(), vec![egui::Event::PointerButton { pos, button, pressed, modifiers }]);
    }
    frame(app, ctx, Instant::now(), vec![]);
}

fn press(app: &mut AegisApp, ctx: &egui::Context, key: egui::Key) {
    let modifiers = egui::Modifiers::NONE;
    let event = egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers };
    frame(app, ctx, Instant::now(), vec![event]);
    frame(app, ctx, Instant::now(), vec![]);
}

const SEARCH_BUTTON: Pos2 = egui::pos2(784.0, 86.0);
const BACK_BUTTON: Pos2 = egui::pos2(50.0, 86.0);
const EMPTY_SPOT: Pos2 = egui::pos2(400.0, 500.0);
const FIRST_DETAILS: Pos2 = egui::pos2(816.0, 150.0);

fn favorites(app: &AegisApp) -> Vec<bool> {
    app.session.as_ref().expect("offen").vault().entries.iter().map(|e| e.favorite).collect()
}

/// Die Knöpfe neben Benutzername und Passwort: so groß, wie die Felder hoch sind, und rechts bündig.
fn copy_buttons(app: &mut AegisApp, ctx: &egui::Context) -> [Rect; 2] {
    let mut buttons: Vec<Rect> = Vec::new();
    for s in drawn(app, ctx) {
        if let egui::Shape::Rect(r) = &s.shape {
            if (r.rect.size() - egui::Vec2::splat(theme::FIELD_HEIGHT)).length() < 1.0 {
                buttons.push(r.rect);
            }
        }
    }
    buttons.sort_by(|a, b| a.top().total_cmp(&b.top()));
    let [username, password] = buttons[..] else { panic!("{buttons:?}") };
    assert!((username.right() - password.right()).abs() < 1.0, "{username:?} {password:?}");
    [username, password]
}

/// Alle Texte im Fenster.
fn drawn_texts(app: &mut AegisApp, ctx: &egui::Context) -> Vec<String> {
    texts_at(app, ctx, 560.0)
}

/// Wie [`drawn_texts`] in einem Fenster dieser Höhe, damit auch der untere Teil langer Seiten zu sehen ist.
fn texts_at(app: &mut AegisApp, ctx: &egui::Context, height: f32) -> Vec<String> {
    let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(880.0, height)));
    let input = egui::RawInput { screen_rect, ..Default::default() };
    all_texts(&run_ui(ctx, input, |ui| app.frame(ui, Instant::now())).shapes)
}

fn all_texts(shapes: &[egui::epaint::ClippedShape]) -> Vec<String> {
    let texts = shapes.iter().filter_map(|s| match &s.shape {
        egui::Shape::Text(t) => Some(t.galley.text().to_owned()),
        _ => None,
    });
    texts.collect()
}

fn has(texts: &[String], text: &str) -> bool {
    texts.iter().any(|t| t == text)
}

fn text_center(app: &mut AegisApp, ctx: &egui::Context, text: &str) -> Pos2 {
    let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(880.0, 560.0)));
    let input = egui::RawInput { screen_rect, ..Default::default() };
    let shapes = run_ui(ctx, input, |ui| app.frame(ui, Instant::now())).shapes;
    let (rect, _) = *visible_text(&shapes, text).first().unwrap_or_else(|| panic!("„{text}“ fehlt"));
    rect.center()
}

fn vault_path(app: &AegisApp) -> PathBuf {
    app.files.as_ref().unwrap().vault.clone()
}

fn save_entry(app: &mut AegisApp, title: &str) {
    app.open_editor(None);
    app.editor.as_mut().unwrap().entry.title = title.into();
    app.save_editor();
    assert_eq!(app.status.text, "Gespeichert");
}

/// Gesperrter Tresor mit „Alt“ und „Neu“; dazu eine Kopie von vor „Neu“ an einem anderen Ort.
fn with_copy(name: &str) -> (AegisApp, egui::Context, PathBuf) {
    let (mut app, ctx) = ready_to_draw(name);
    save_entry(&mut app, "Alt");
    let copy = vault_path(&app).with_file_name("kopie.aegis");
    fs::copy(vault_path(&app), &copy).unwrap();
    save_entry(&mut app, "Neu");
    app.lock(&ctx);
    (app, ctx, copy)
}

fn titles(app: &AegisApp) -> Vec<String> {
    app.session.as_ref().expect("offen").vault().entries.iter().map(|e| e.title.clone()).collect()
}

fn check_backup_at(
    app: &mut AegisApp,
    ctx: &egui::Context,
    source: &std::path::Path,
    login: (&str, &str),
    now: Instant,
) {
    if !matches!(app.gate, Some(Gate::Form(_))) {
        app.open_restore(ctx);
    }
    app.choose_backup(source.to_path_buf());
    *app.unlock_form.password = login.0.into();
    *app.unlock_form.pin = login.1.into();
    app.check_backup(ctx.clone(), now);
    settle_at(app, ctx, now);
}

fn forgotten_pin(app: &mut AegisApp, ctx: &egui::Context, password: &str, new: &str, now: Instant) {
    *app.pin_form.master = password.into();
    *app.pin_form.new = new.into();
    *app.pin_form.confirm = new.into();
    app.save_pin(ctx, PinProof::Master, now);
    settle(app, ctx);
}

fn change_master(app: &mut AegisApp, ctx: &egui::Context, current: &str, new: &str, now: Instant) {
    *app.master_form.current = current.into();
    *app.master_form.new = new.into();
    *app.master_form.confirm = new.into();
    app.change_master(ctx, now);
    settle(app, ctx);
}

/// Zeichnet `seconds` lang mit 60 Bildern je Sekunde und gibt alle dabei sichtbaren Texte zurück.
fn play(app: &mut AegisApp, ctx: &egui::Context, seconds: f64) -> Vec<String> {
    (0..(seconds * 60.0) as usize).flat_map(|_| drawn_texts(app, ctx)).collect()
}

/// Alles, was nach dem Einschwingen im Fenster gezeichnet ist.
fn drawn(app: &mut AegisApp, ctx: &egui::Context) -> Vec<egui::epaint::ClippedShape> {
    let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(880.0, 560.0)));
    let mut shapes = Vec::new();
    for _ in 0..2 {
        let input = egui::RawInput { screen_rect, ..Default::default() };
        shapes = run_ui(ctx, input, |ui| app.frame(ui, Instant::now())).shapes;
    }
    shapes
}

/// Zeile eines Textes, der genau einmal und unbeschnitten zu sehen sein muss. Anders als bei
/// [`visible_text`] zählt die ganze Zeilenhöhe, damit Texte mit und ohne Unterlängen vergleichbar sind.
fn place(shapes: &[egui::epaint::ClippedShape], text: &str) -> Rect {
    let found = shapes.iter().filter_map(|s| match &s.shape {
        egui::Shape::Text(t) if t.galley.text() == text => {
            assert!(s.clip_rect.contains_rect(t.visual_bounding_rect()), "„{text}“ ist abgeschnitten");
            Some(t.galley.rect.translate(t.pos.to_vec2()))
        }
        _ => None,
    });
    let found: Vec<Rect> = found.collect();
    let [line] = found[..] else { panic!("„{text}“ {} mal gezeichnet", found.len()) };
    line
}

/// Alle Texte mit ihrem Platz zur Zeit `now`.
fn placed_texts(app: &mut AegisApp, ctx: &egui::Context, now: Instant) -> Vec<(String, Rect)> {
    let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(880.0, 560.0)));
    let out = run_ui(ctx, egui::RawInput { screen_rect, ..Default::default() }, |ui| app.frame(ui, now));
    let texts = out.shapes.iter().filter_map(|s| match &s.shape {
        egui::Shape::Text(t) => Some((t.galley.text().to_owned(), t.galley.rect.translate(t.pos.to_vec2()))),
        _ => None,
    });
    texts.collect()
}
