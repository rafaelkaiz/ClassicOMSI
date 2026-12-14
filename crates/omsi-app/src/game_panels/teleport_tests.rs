use super::*;
use omsi_map::spots::Spot;

pub(crate) fn window(names: &[&str]) -> Spots {
    Spots {
        spots: names
            .iter()
            .enumerate()
            .map(|(i, n)| Spot {
                name: n.to_string(),
                first: i * 2,
                metres: Some(400.0 + 700.0 * i as f64),
            })
            .collect(),
        ..Default::default()
    }
}

fn many(n: usize) -> Spots {
    let names: Vec<String> = (0..n).map(|i| format!("Stop {i:02}")).collect();
    window(&names.iter().map(String::as_str).collect::<Vec<_>>())
}

fn app() -> crate::App {
    let args = <crate::cli::Args as clap::Parser>::parse_from(["classicomsi"]);
    crate::assemble_app(args, Default::default())
}

fn hits(t: &Spots) -> Vec<String> {
    let laid = omsi_plugin_ui::layout(&panel(t, Palette::CLASSICOMSI), &omsi_ui::Fonts::new(), 1.0);
    laid.hits.iter().filter_map(|h| h.element.clone()).collect()
}

#[test]
fn the_search_finds_every_word_and_forgets_a_choice_it_hides() {
    let mut t = window(&[
        "Betriebshof Spandau",
        "U-Bhf. Ruhleben",
        "Spandau Freudstr.",
    ]);
    t.chosen = Some(2);
    t.search("SPANDAU freud");
    assert_eq!(t.found().len(), 1);
    assert_eq!(t.found()[0].first, 4);
    assert_eq!(t.chosen, None);
    t.chosen = Some(4);
    t.search("freud");
    assert_eq!(t.chosen, Some(4));
}

#[test]
fn the_pages_stop_at_the_first_and_the_last() {
    let mut t = many(16);
    assert_eq!(t.pages(), 2);
    t.turn(-1);
    assert_eq!(t.page, 0);
    t.turn(1);
    t.turn(1);
    assert_eq!(t.page, 1);
    assert!(!hits(&t).contains(&"next".to_string()));
    assert!(hits(&t).contains(&"prev".to_string()));
    assert!(!hits(&many(10)).contains(&"next".to_string()));
}

#[test]
fn the_keys_choose_across_the_pages() {
    let mut t = many(12);
    t.step(1);
    assert_eq!(t.chosen, Some(0));
    for _ in 0..10 {
        t.step(1);
    }
    assert_eq!((t.chosen, t.page), (Some(20), 1));
    t.step(-1);
    assert_eq!((t.chosen, t.page), (Some(18), 0));
}

#[test]
fn the_bus_is_sent_only_once_a_place_is_chosen() {
    let mut t = window(&["A", "B"]);
    assert!(!hits(&t).contains(&"go".to_string()));
    t.chosen = Some(2);
    assert!(hits(&t).contains(&"go".to_string()));

    let mut app = app();
    app.menus.game_panels.teleport = Some(window(&["A", "B"]));
    click(&mut app, "go");
    assert!(app.menus.game_panels.teleport.is_some());
    click(&mut app, "spot 2");
    assert_eq!(
        app.menus.game_panels.teleport.as_ref().unwrap().chosen,
        Some(2)
    );
    click(&mut app, "go");
    assert!(app.menus.game_panels.teleport.is_none());
}

#[test]
fn the_window_keeps_its_height_while_searching() {
    let fonts = omsi_ui::Fonts::new();
    let height = |t: &Spots| omsi_plugin_ui::layout(&panel(t, Palette::CLASSICOMSI), &fonts, 1.0).h;
    let mut t = many(9);
    let full = height(&t);
    t.search("Stop 03");
    assert_eq!(height(&t), full);
    t.search("nowhere");
    assert_eq!(height(&t), full);
}

#[test]
fn escape_closes_the_window() {
    let mut app = app();
    app.menus.game_panels.teleport = Some(window(&["A"]));
    assert!(app.menus.game_panels.any());
    assert!(app.close_game_panel());
    assert!(app.menus.game_panels.teleport.is_none());
}

#[test]
fn the_quick_menu_takes_the_place_of_the_window() {
    let mut app = app();
    app.menus.game_panels.teleport = Some(window(&["A"]));
    super::super::quick_menu::toggle(&mut app);
    assert!(app.menus.game_panels.teleport.is_none());
    assert!(app.menus.game_panels.quick.is_some());
}
