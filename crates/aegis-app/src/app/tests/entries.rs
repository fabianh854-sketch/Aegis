//! Einträge: Suche, Favoriten, Kopieren und Bearbeiten.

use super::*;
use crate::app::{
    entries::COPIED_FOR,
    extra_key::{Panel, Plan},
};

const NEW_ENTRY_BUTTON: Pos2 = egui::pos2(830.0, 86.0);

#[test]
fn search_opens_on_click_and_closes_when_it_is_not_needed() {
    let (mut app, ctx) = ready_to_draw("search-toggle");
    save_entry(&mut app, "Bank");
    frame(&mut app, &ctx, Instant::now(), vec![]);
    assert!(!app.search.open, "am Anfang ist nur die Lupe da");

    // Aufgeklappt kann man sofort tippen.
    click(&mut app, &ctx, SEARCH_BUTTON);
    type_text(&mut app, &ctx, "ban");
    assert_eq!(app.search.text, "ban");
    // Mit Suchtext bleibt das Feld offen, sonst wäre der Filter unsichtbar.
    click(&mut app, &ctx, EMPTY_SPOT);
    assert!(app.search.open);
    // Das Kreuz am rechten Rand des Feldes leert die Suche.
    click(&mut app, &ctx, egui::pos2(786.0, 86.0));
    assert!(!app.search.open && app.search.text.is_empty());

    // Esc schließt, ein Klick daneben bei leerem Feld auch.
    click(&mut app, &ctx, SEARCH_BUTTON);
    type_text(&mut app, &ctx, "x");
    press(&mut app, &ctx, egui::Key::Escape);
    assert!(!app.search.open && app.search.text.is_empty());
    click(&mut app, &ctx, SEARCH_BUTTON);
    assert!(app.search.open);
    click(&mut app, &ctx, EMPTY_SPOT);
    assert!(!app.search.open);

    click(&mut app, &ctx, SEARCH_BUTTON);
    app.lock(&ctx);
    assert!(!app.search.open, "nach dem Sperren wieder zu");
}

/// Stern und „Details“ der ersten Zeile und „Favoriten“ in der eingeklappten Seitenleiste.
const FIRST_STAR: Pos2 = egui::pos2(776.0, 150.0);
const FAVORITES_NAV: Pos2 = egui::pos2(28.0, 170.0);

#[test]
fn star_marks_favorites_and_survives_a_restart() {
    let (mut app, ctx) = ready_to_draw("favorites");
    save_entry(&mut app, "Bank");
    save_entry(&mut app, "GitHub");
    click(&mut app, &ctx, FAVORITES_NAV);
    let shown = drawn_texts(&mut app, &ctx);
    assert!(shown.iter().any(|t| t.starts_with("Noch keine Favoriten")), "{shown:?}");

    app.nav = Nav::Entries;
    click(&mut app, &ctx, FIRST_STAR);
    assert_eq!(favorites(&app), [true, false]);
    assert_eq!(app.status.text, "Zu Favoriten hinzugefügt");
    assert!(app.editor.is_none(), "der Stern öffnet den Eintrag nicht");

    let mut app = app_at(app.files.clone());
    master(&mut app, &ctx, MASTER);
    assert_eq!(favorites(&app), [true, false]);

    click(&mut app, &ctx, FAVORITES_NAV);
    let shown = drawn_texts(&mut app, &ctx);
    assert!(shown.iter().any(|t| t == "Bank") && !shown.iter().any(|t| t == "GitHub"), "{shown:?}");
    click(&mut app, &ctx, FIRST_STAR);
    assert_eq!(favorites(&app), [false, false]);
    assert_eq!(app.status.text, "Aus Favoriten entfernt");
}

/// In den Favoriten hat eine Zeile eine andere Nummer als im Tresor.
#[test]
fn favorites_open_and_unmark_the_right_entry() {
    let (mut app, ctx) = ready_to_draw("favorites-index");
    save_entry(&mut app, "Bank");
    app.nav = Nav::Favorites;
    save_entry(&mut app, "GitHub");
    assert_eq!(favorites(&app), [false, true], "unter „Favoriten“ angelegt ist gleich ein Favorit");

    click(&mut app, &ctx, FIRST_DETAILS);
    let editor = app.editor.as_mut().expect("Eintrag offen");
    assert_eq!(editor.entry.title, "GitHub");
    editor.entry.username = "fabelwesen".into();
    app.save_editor();
    assert_eq!(favorites(&app), [false, true], "Bearbeiten behält den Stern");

    click(&mut app, &ctx, FIRST_STAR);
    assert_eq!(favorites(&app), [false, false]);
}

/// Ein Doppelklick auf das Feld öffnet den Eintrag, ein einfacher Klick nicht.
#[test]
fn a_double_click_on_a_row_opens_the_entry() {
    let (mut app, ctx) = ready_to_draw("double-click");
    save_entry(&mut app, "Bank");
    app.open_editor(None);
    let entry = &mut app.editor.as_mut().unwrap().entry;
    (entry.title, entry.username) = ("GitHub".into(), "fabelwesen".into());
    app.save_editor();
    // Freie Fläche der zweiten Zeile, Titel und Benutzername.
    let spots =
        [egui::pos2(500.0, 218.0), text_center(&mut app, &ctx, "GitHub"), text_center(&mut app, &ctx, "fabelwesen")];
    for spot in spots {
        // Genug Abstand zum vorigen Klick, sonst zählt egui beide zusammen.
        play(&mut app, &ctx, 0.5);
        click(&mut app, &ctx, spot);
        assert!(app.editor.is_none(), "ein einfacher Klick öffnet nichts ({spot:?})");
        click(&mut app, &ctx, spot);
        let editor = app.editor.take().unwrap_or_else(|| panic!("Doppelklick bei {spot:?}"));
        assert_eq!(editor.entry.title, "GitHub");
    }
    // Zweimal auf den Stern schaltet nur zweimal um.
    play(&mut app, &ctx, 0.5);
    click(&mut app, &ctx, FIRST_STAR);
    click(&mut app, &ctx, FIRST_STAR);
    assert_eq!(favorites(&app), [false, false]);
    assert!(app.editor.is_none(), "der Stern öffnet den Eintrag nicht");
}

/// Zwischen den zwei Klicks darf eine halbe Sekunde liegen.
#[test]
fn a_slow_double_click_still_opens_the_entry() {
    let (mut app, ctx) = ready_to_draw("double-click-slow");
    save_entry(&mut app, "Bank");
    let free = egui::pos2(500.0, 150.0);
    for (pause, opens) in [(0.6, false), (0.4, true)] {
        play(&mut app, &ctx, 0.6);
        click(&mut app, &ctx, free);
        play(&mut app, &ctx, pause);
        click(&mut app, &ctx, free);
        assert_eq!(app.editor.is_some(), opens, "{pause} s Pause");
    }
}

/// Ein Doppelklick auf „Details“ trifft beim zweiten Mal „Benutzername kopieren“. Deshalb sind die
/// Kopierknöpfe kurz nach dem Öffnen gesperrt.
#[test]
fn copy_buttons_wait_after_an_entry_is_opened() {
    let (mut app, ctx) = ready_to_draw("copy-lock");
    let clipboard = MemoryClipboard::default();
    app.clipboard = ClipboardGuard::new(Box::new(clipboard.clone()));
    app.open_editor(None);
    let entry = &mut app.editor.as_mut().unwrap().entry;
    (entry.title, entry.username, entry.password) = ("Bank".into(), "max.muster".into(), "Sehr-Geheim-7".into());
    app.save_editor();

    // Die Mitte von „Details“ liegt auch auf dem Knopf, der gleich darunter erscheint.
    let details = egui::pos2(816.0, 157.0);
    click(&mut app, &ctx, details);
    click(&mut app, &ctx, details);
    let [username, password] = copy_buttons(&mut app, &ctx);
    assert!(username.contains(details), "der zweite Klick lag auf dem Knopf: {username:?}");
    assert_eq!(*clipboard.content.borrow(), None);

    play(&mut app, &ctx, 1.0);
    for button in [username, password] {
        click(&mut app, &ctx, button.center());
        assert_eq!(*clipboard.content.borrow(), None, "nach gut einer Sekunde noch gesperrt");
    }
    play(&mut app, &ctx, 0.5);
    for (button, text) in [(username, "max.muster"), (password, "Sehr-Geheim-7")] {
        click(&mut app, &ctx, button.center());
        assert_eq!(clipboard.content.borrow().as_deref(), Some(text));
    }
}

/// Auch ein sehr langer Titel darf Stern und „Details“ nicht verdecken oder hinausschieben.
#[test]
fn long_titles_leave_room_for_the_star() {
    let (mut app, ctx) = ready_to_draw("favorites-long");
    save_entry(&mut app, &"Sehr langer Titel ".repeat(12));
    app.sidebar_open = true;
    click(&mut app, &ctx, FIRST_STAR);
    assert_eq!(favorites(&app), [true]);
    click(&mut app, &ctx, FIRST_DETAILS);
    assert!(app.editor.is_some());
}

#[test]
fn a_title_without_a_username_is_centered_in_its_row() {
    let (mut app, ctx) = ready_to_draw("title-centered");
    save_entry(&mut app, "Tresorfach");
    app.editor = None;
    drawn_texts(&mut app, &ctx);
    let title = text_center(&mut app, &ctx, "Tresorfach");
    // Der Buchstabe im Kästchen daneben steht genau in der Mitte des Felds.
    let row_center = 126.0 + 62.0 / 2.0;
    assert!((title.y - row_center).abs() < 2.0, "Titel bei {}, Mitte bei {row_center}", title.y);
}

/// Alles, was sich anklicken lässt, sagt Vorleseprogrammen, was es ist und wie es heißt.
#[test]
fn everything_clickable_has_a_role_and_a_name() {
    use egui::accesskit::{Action, Role};
    let (mut app, ctx) = ready_to_draw("clickable-roles");
    save_entry(&mut app, "Bank");
    let mut missing = std::collections::BTreeSet::new();
    let mut check = |app: &mut AegisApp, page: &str| {
        for _ in 0..2 {
            let update = frame(app, &ctx, Instant::now(), vec![]).accesskit_update.unwrap();
            for (_, node) in update.nodes.iter().filter(|(_, node)| node.supports_action(Action::Click)) {
                let named = node.label().or(node.placeholder()).is_some() || !node.labelled_by().is_empty();
                // Text ist anklickbar, damit man ihn markieren kann. Er meldet sich mit seinem Inhalt.
                let named = named || (node.role() == Role::Label && node.value().is_some());
                // Den Rollbalken benennt egui nicht, seine Rolle sagt genug.
                if node.role() == Role::Unknown || !(named || node.role() == Role::ScrollBar) {
                    missing.insert(format!("{page}: {:?} {:?} {:?}", node.role(), node.label(), node.bounds()));
                }
            }
        }
    };
    for open in [false, true] {
        app.sidebar_open = open;
        for nav in [Nav::Entries, Nav::Favorites, Nav::Generator, Nav::Settings] {
            app.nav = nav;
            check(&mut app, &format!("Seite {}", nav as u8));
        }
    }
    (app.pin_form.open, app.master_form.open) = (true, true);
    app.extra_key.panel = Panel::Password(Plan::TurnOn);
    check(&mut app, "Formulare");
    app.open_editor(Some(0));
    check(&mut app, "Eintrag");
    app.lock(&ctx);
    check(&mut app, "Sperrbildschirm");
    app.open_restore(&ctx);
    check(&mut app, "Wiederherstellen");
    assert!(missing.is_empty(), "{missing:#?}");
}

#[test]
fn icon_buttons_have_a_name_for_screen_readers() {
    let (mut app, ctx) = ready_to_draw("icon-names");
    ctx.enable_accesskit();
    save_entry(&mut app, "Bank");
    let names = |app: &mut AegisApp| -> Vec<String> {
        let update = frame(app, &ctx, Instant::now(), vec![]).accesskit_update.unwrap();
        update.nodes.iter().filter_map(|(_, node)| node.label().map(str::to_owned)).collect()
    };
    let list = names(&mut app);
    for name in ["Suchen", "Neuer Eintrag", "Zu Favoriten hinzufügen", "Details"] {
        assert!(list.iter().any(|n| n == name), "{name} fehlt in {list:?}");
    }
    app.open_editor(Some(0));
    let editor = names(&mut app);
    for name in ["Zurück", "Anzeigen", "Benutzername kopieren", "Passwort kopieren"] {
        assert!(editor.iter().any(|n| n == name), "{name} fehlt in {editor:?}");
    }
    (app.editor, app.nav) = (None, Nav::Settings);
    let settings = names(&mut app);
    for name in ["Nach 1 Minute sperren", "Nach 10 Minuten sperren"] {
        assert!(settings.iter().any(|n| n == name), "{name} fehlt in {settings:?}");
    }
}

#[test]
fn text_buttons_light_up_under_the_mouse() {
    let (mut app, ctx) = ready_to_draw("text-hover");
    save_entry(&mut app, "Bank");
    app.open_editor(Some(0));
    // Anzahl der Flächen in dieser Farbe und Ort der Beschriftung.
    let areas = |app: &mut AegisApp, text: &str, color: egui::Color32, events: Vec<egui::Event>| {
        let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(880.0, 560.0)));
        let input = egui::RawInput { screen_rect, events, ..Default::default() };
        let shapes = run_ui(&ctx, input, |ui| app.frame(ui, Instant::now())).shapes;
        let fill = color.gamma_multiply(0.22);
        let count = shapes.iter().filter(|s| matches!(&s.shape, egui::Shape::Rect(r) if r.fill == fill)).count();
        (count, visible_text(&shapes, text)[0].0)
    };
    let (text, color) = ("Löschen", theme::DANGER);
    areas(&mut app, text, color, vec![]);
    let (count, label) = areas(&mut app, text, color, vec![]);
    assert_eq!(count, 0, "ohne Maus nur Text");
    // Auch der Rand der Fläche neben dem Text zählt schon.
    let edge = label.right_center() + egui::vec2(6.0, 0.0);
    areas(&mut app, text, color, vec![egui::Event::PointerMoved(edge)]);
    assert_eq!(areas(&mut app, text, color, vec![]).0, 1);

    click(&mut app, &ctx, edge);
    assert!(app.editor.is_some(), "der erste Klick auf „Löschen“ fragt nur nach");
    click(&mut app, &ctx, edge);
    assert!(app.editor.is_none() && titles(&app).is_empty(), "der zweite löscht");
}

#[test]
fn eye_shows_and_hides_the_password() {
    let (mut app, ctx) = ready_to_draw("eye");
    app.open_editor(None);
    app.editor.as_mut().unwrap().entry.password = "Sehr-Geheim-7".into();
    // Rechts im Passwortfeld.
    let eye = egui::pos2(773.0, 268.0);
    for shown in [true, false] {
        click(&mut app, &ctx, eye);
        assert_eq!(app.editor.as_ref().unwrap().reveal, shown);
    }
}

/// Nach dem Kopieren wird das Symbol weich zu einem grünen Haken und von selbst wieder zurück.
#[test]
fn copy_icon_turns_into_a_green_check_and_back() {
    let (mut app, ctx) = ready_to_animate("copy-check");
    app.clipboard = ClipboardGuard::new(Box::new(MemoryClipboard::default()));
    app.open_editor(None);
    let entry = &mut app.editor.as_mut().unwrap().entry;
    (entry.username, entry.password) = ("max.muster".into(), "Sehr-Geheim-7".into());
    play(&mut app, &ctx, 0.5);
    let [username, password] = copy_buttons(&mut app, &ctx);
    // Farben der Linien im Knopf.
    let lines = |app: &mut AegisApp, button: Rect| -> Vec<egui::Color32> {
        let shapes = drawn(app, &ctx);
        let colors = shapes.iter().filter_map(|s| match &s.shape {
            egui::Shape::Path(p) if button.contains_rect(s.shape.visual_bounding_rect()) => match p.stroke.color {
                egui::epaint::ColorMode::Solid(color) => Some(color),
                egui::epaint::ColorMode::UV(_) => None,
            },
            _ => None,
        });
        colors.collect()
    };
    assert_eq!(lines(&mut app, password), [theme::TEXT]);

    click(&mut app, &ctx, username.center());
    let start = lines(&mut app, username);
    assert!(!start.contains(&theme::ACCENT), "nicht schlagartig grün: {start:?}");
    play(&mut app, &ctx, 0.5);
    assert_eq!(lines(&mut app, username), [theme::ACCENT]);
    assert_eq!(lines(&mut app, password), [theme::TEXT], "nur der gedrückte Knopf");

    // Jetzt liegt das Passwort in der Zwischenablage, also gilt nur noch dessen Haken.
    click(&mut app, &ctx, password.center());
    play(&mut app, &ctx, 0.5);
    assert_eq!(lines(&mut app, username), [theme::TEXT]);
    assert_eq!(lines(&mut app, password), [theme::ACCENT]);
    play(&mut app, &ctx, COPIED_FOR);
    assert_eq!(lines(&mut app, password), [theme::TEXT], "von selbst zurück");
}

#[test]
fn back_arrow_never_discards_changes() {
    let (mut app, ctx) = ready_to_draw("back-arrow");
    click(&mut app, &ctx, NEW_ENTRY_BUTTON);
    assert!(app.editor.is_some());
    click(&mut app, &ctx, BACK_BUTTON);
    assert!(app.editor.is_none(), "ohne Änderungen geht es sofort zurück");

    click(&mut app, &ctx, NEW_ENTRY_BUTTON);
    app.editor.as_mut().unwrap().entry.password = "Neu-1".into();
    click(&mut app, &ctx, BACK_BUTTON);
    click(&mut app, &ctx, BACK_BUTTON);
    assert_eq!(app.editor.as_ref().expect("Eintrag bleibt offen").entry.password, "Neu-1");
    // Links neben „Speichern“ steht jetzt der Knopf zum Verwerfen.
    click(&mut app, &ctx, egui::pos2(660.0, 86.0));
    assert!(app.editor.is_none());
}

#[test]
fn sidebar_starts_collapsed() {
    assert!(!AegisApp::default().sidebar_open);
}

#[test]
fn app_starts_without_pin_lock() {
    // Nach dem Start gibt es keine PIN-Sperre: zuerst ist immer das Master-Passwort nötig.
    let app = AegisApp::default();
    assert!(app.pin_lock.is_none() && app.session.is_none());
}

/// Auch die Lupe in der eingeklappten Seitenleiste zieht das Suchfeld auf, mit und ohne Bewegungen.
#[test]
fn search_opens_from_the_sidebar() {
    for (name, ready) in [("side-search", ready_to_draw as fn(&str) -> _), ("side-search-moving", ready_to_animate)] {
        let (mut app, ctx) = ready(name);
        save_entry(&mut app, "Bank");
        for _ in 0..3 {
            frame(&mut app, &ctx, Instant::now(), vec![]);
        }
        click(&mut app, &ctx, egui::pos2(28.0, 87.0));
        type_text(&mut app, &ctx, "ban");
        assert_eq!(app.search.text, "ban", "{name}");
    }
}

/// Bei einem sehr schnellen Klick kommen Drücken und Loslassen im selben Bild an. Auch dann geht das
/// Suchfeld auf, von jeder Seite aus, mit und ohne Bewegungen.
#[test]
fn a_very_quick_click_on_the_sidebar_search_opens_the_field() {
    let pos = egui::pos2(28.0, 87.0);
    let (button, modifiers) = (egui::PointerButton::Primary, egui::Modifiers::NONE);
    let press_and_release =
        [true, false].map(|pressed| egui::Event::PointerButton { pos, button, pressed, modifiers }).to_vec();
    for (name, ready) in [("quick-search", ready_to_draw as fn(&str) -> _), ("quick-search-moving", ready_to_animate)] {
        for from in [Nav::Entries, Nav::Favorites, Nav::Settings] {
            let case = format!("{name}-{}", from as u8);
            let (mut app, ctx) = ready(&case);
            save_entry(&mut app, "Bank");
            app.nav = from;
            for _ in 0..3 {
                frame(&mut app, &ctx, Instant::now(), vec![]);
            }
            frame(&mut app, &ctx, Instant::now(), vec![egui::Event::PointerMoved(pos)]);
            frame(&mut app, &ctx, Instant::now(), press_and_release.clone());
            frame(&mut app, &ctx, Instant::now(), vec![]);
            type_text(&mut app, &ctx, "ban");
            assert_eq!(app.search.text, "ban", "{case}");
        }
    }
}
