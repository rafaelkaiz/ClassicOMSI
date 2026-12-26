//! "Teleport the vehicle" (the quick menu's tile, OMSI 2's): the map's entry points by name,
//! with a search and how far each is, and the bus put on the first free place of the one
//! chosen.

use super::{card, el, input, row, text, theme_color};
use omsi_map::spots::{PER_PAGE, Spots};
use omsi_plugin::api::Value;
use omsi_plugin::ui::{Align, Anchor, Element, Kind, Panel, Rgba, RowAlign, Weight};
use omsi_ui::theme::Palette;
use omsi_ui::tr;

const WIDTH: f32 = 580.0;
const GAP: f32 = 3.0;

pub(crate) fn panel(t: &Spots, pal: Palette) -> Panel {
    let dark = pal == Palette::CLASSICOMSI;
    let muted = theme_color(pal.text_dim);
    let line = theme_color(pal.panel);
    let plain = theme_color(pal.field);
    let accent = theme_color(pal.accent);
    let picked = if dark {
        theme_color(pal.accent.darken(0.42))
    } else {
        accent
    };
    let found = t.found();
    let mut children = vec![
        row(
            vec![
                Element {
                    grow: true,
                    ..text(&tr("Teleport the vehicle"), 22.0, Weight::Bold)
                },
                Element {
                    clickable: true,
                    color: Some(muted),
                    ..el(
                        Some("close"),
                        Kind::Icon {
                            name: "close".into(),
                            size: 24.0,
                        },
                    )
                },
            ],
            RowAlign::Start,
        ),
        Element {
            color: Some(muted),
            ..text(&tr("Choose where it should appear"), 13.0, Weight::Regular)
        },
        space(9.0),
        input("query", &t.query, &tr("Search"), 60),
        space(1.0),
    ];
    let shown = found.iter().skip(t.page * PER_PAGE).take(PER_PAGE);
    let mut lines = 0;
    for s in shown {
        let note = s
            .metres
            .map(|m| omsi_ui::units::Units::now().distance(m))
            .unwrap_or_default();
        let color = if t.chosen == Some(s.first) {
            picked
        } else {
            line
        };
        children.push(flat(
            &format!("spot {}", s.first),
            &s.name,
            Some(&note),
            color,
            false,
        ));
        lines += 1;
    }
    if lines == 0 {
        let none = if t.spots.is_empty() {
            tr("This map has no entry points")
        } else {
            tr("Nothing found")
        };
        children.push(flat("none", &none, Some(""), line, true));
        lines = 1;
    }
    for _ in lines..t.spots.len().clamp(1, PER_PAGE) {
        children.push(space(omsi_plugin_ui::FLAT_H));
    }
    children.push(space(9.0));
    let mut foot = Vec::new();
    if t.pages() > 1 {
        foot.push(flat("prev", "‹", None, plain, t.page == 0));
        foot.push(el(
            None,
            Kind::Text {
                text: format!("{} / {}", t.page + 1, t.pages()),
                size: 13.0,
                weight: Weight::Regular,
                align: Align::Center,
                wrap: false,
            },
        ));
        foot.push(flat("next", "›", None, plain, t.page + 1 == t.pages()));
    }
    foot.push(Element {
        grow: true,
        ..space(1.0)
    });
    foot.push(flat("close", &tr("Cancel"), None, plain, false));
    foot.push(flat(
        "go",
        &tr("Teleport"),
        None,
        accent,
        t.chosen.is_none(),
    ));
    children.push(row(foot, RowAlign::Start));
    Panel {
        padding: 24.0,
        gap: GAP,
        radius: 0.0,
        background: Some(Rgba({
            let [r, g, b, _] = theme_color(pal.bg).0;
            [r, g, b, 219]
        })),
        ..card(Anchor::Center, 0.0, 0.0, WIDTH, 255, pal, children)
    }
}

fn space(size: f32) -> Element {
    el(None, Kind::Space { size })
}

fn flat(id: &str, name: &str, note: Option<&str>, color: Rgba, off: bool) -> Element {
    Element {
        color: Some(color),
        ..el(
            Some(id),
            Kind::Flat {
                text: name.to_string(),
                note: note.map(str::to_string),
                off,
            },
        )
    }
}

pub(crate) fn open(app: &mut crate::App) {
    if app.player.is_none() {
        app.service_msg = Some((tr("No vehicle to teleport").into_owned(), 3.0));
        return;
    }
    app.menus.game_panels.teleport = Some(Spots {
        spots: crate::game_lists::free_spots(app),
        ..Default::default()
    });
}

pub(crate) fn change(app: &mut crate::App, id: &str, value: &Value) {
    if let (Some(t), "query", Value::Str(s)) = (app.menus.game_panels.teleport.as_mut(), id, value)
    {
        t.search(s);
    }
}

pub(crate) fn click(app: &mut crate::App, id: &str) {
    let Some(t) = app.menus.game_panels.teleport.as_mut() else {
        return;
    };
    match id {
        "close" => app.menus.game_panels.teleport = None,
        "prev" => t.turn(-1),
        "next" => t.turn(1),
        "query" if t.chosen.is_none() => t.step(0),
        "go" => {
            if let Some(first) = t.chosen {
                app.menus.game_panels.teleport = None;
                crate::game_lists::teleport_to_spot(app, first);
            }
        }
        _ => {
            if let Some(first) = id.strip_prefix("spot ").and_then(|i| i.parse().ok()) {
                t.chosen = Some(first);
            }
        }
    }
}

pub(crate) fn key(app: &mut crate::App, code: winit::keyboard::KeyCode) -> bool {
    use winit::keyboard::KeyCode as K;
    let Some(t) = app.menus.game_panels.teleport.as_mut() else {
        return false;
    };
    match code {
        K::ArrowUp => t.step(-1),
        K::ArrowDown => t.step(1),
        K::PageUp => t.turn(-1),
        K::PageDown => t.turn(1),
        K::Enter | K::NumpadEnter => click(app, "go"),
        _ => return false,
    }
    true
}

#[cfg(test)]
#[path = "teleport_tests.rs"]
pub(super) mod tests;
