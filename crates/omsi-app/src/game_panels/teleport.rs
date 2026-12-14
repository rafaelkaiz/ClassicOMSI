//! "Teleport the vehicle" (the quick menu's tile, OMSI 2's): the map's entry points by name,
//! with a search and how far each is, and the bus put on the first free place of the one
//! chosen.

use super::{card, el, input, row, text, theme_color};
use omsi_plugin::api::Value;
use omsi_plugin::ui::{Align, Anchor, Element, Kind, Panel, Rgba, RowAlign, Weight};
use omsi_ui::theme::Palette;
use omsi_ui::tr;

pub(crate) const PER_PAGE: usize = 10;
const WIDTH: f32 = 580.0;
const GAP: f32 = 3.0;

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Spot {
    pub(crate) name: String,
    pub(crate) first: usize,
    pub(crate) metres: Option<f64>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Teleport {
    pub(crate) spots: Vec<Spot>,
    pub(crate) query: String,
    pub(crate) page: usize,
    pub(crate) chosen: Option<usize>,
}

impl Teleport {
    fn found(&self) -> Vec<&Spot> {
        let words: Vec<String> = self
            .query
            .split_whitespace()
            .map(str::to_lowercase)
            .collect();
        self.spots
            .iter()
            .filter(|s| {
                let name = s.name.to_lowercase();
                words.iter().all(|w| name.contains(w))
            })
            .collect()
    }

    fn pages(&self) -> usize {
        self.found().len().div_ceil(PER_PAGE).max(1)
    }

    pub(crate) fn turn(&mut self, by: isize) {
        self.page = self
            .page
            .saturating_add_signed(by)
            .min(self.pages().saturating_sub(1));
    }

    fn search(&mut self, query: &str) {
        self.query = query.to_string();
        self.page = 0;
        if !self.found().iter().any(|s| Some(s.first) == self.chosen) {
            self.chosen = None;
        }
    }

    fn step(&mut self, by: isize) {
        let found = self.found();
        if found.is_empty() {
            return;
        }
        let now = found.iter().position(|s| Some(s.first) == self.chosen);
        let to = match now {
            Some(i) => i.saturating_add_signed(by).min(found.len() - 1),
            None => (self.page * PER_PAGE).min(found.len() - 1),
        };
        self.chosen = Some(found[to].first);
        self.page = to / PER_PAGE;
    }

    pub(crate) fn panel(&self, pal: Palette) -> Panel {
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
        let found = self.found();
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
            input("query", &self.query, &tr("Search"), 60),
            space(1.0),
        ];
        let shown = found.iter().skip(self.page * PER_PAGE).take(PER_PAGE);
        let mut lines = 0;
        for s in shown {
            let note = s
                .metres
                .map(|m| omsi_ui::units::Units::now().distance(m))
                .unwrap_or_default();
            let color = if self.chosen == Some(s.first) {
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
            let none = if self.spots.is_empty() {
                tr("This map has no entry points")
            } else {
                tr("Nothing found")
            };
            children.push(flat("none", &none, Some(""), line, true));
            lines = 1;
        }
        for _ in lines..self.spots.len().clamp(1, PER_PAGE) {
            children.push(space(omsi_plugin_ui::FLAT_H));
        }
        children.push(space(9.0));
        let mut foot = Vec::new();
        if self.pages() > 1 {
            foot.push(flat("prev", "‹", None, plain, self.page == 0));
            foot.push(el(
                None,
                Kind::Text {
                    text: format!("{} / {}", self.page + 1, self.pages()),
                    size: 13.0,
                    weight: Weight::Regular,
                    align: Align::Center,
                    wrap: false,
                },
            ));
            foot.push(flat(
                "next",
                "›",
                None,
                plain,
                self.page + 1 == self.pages(),
            ));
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
            self.chosen.is_none(),
        ));
        children.push(row(foot, RowAlign::Start));
        Panel {
            padding: 24.0,
            gap: GAP,
            radius: 0.0,
            background: Some(theme_color(pal.bg)),
            ..card(Anchor::Center, 0.0, 0.0, WIDTH, 255, pal, children)
        }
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
    app.menus.game_panels.teleport = Some(Teleport {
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
