//! A tile of its icon alone, as OMSI 2's quick menu has them (`Kind::Tile` with no text):
//! a square, the icon white on grey or on the tile's own colour, ringed in the accent when it
//! has the keys (`focus`), greyed and taking no clicks when it is `off`.

use super::{Hit, HitKind, INK, Item, Layout, color};
use omsi_plugin::ui::Element;
use omsi_ui::{Color, Rect};

/// How wide the square is; the icon is nearly two thirds of it.
pub(crate) const SQUARE: f32 = 84.0;
const SQUARE_R: f32 = 2.0;
const RING: f32 = 2.0;
/// A two-coloured icon (`name` and `name_hi`) fills more of its tile.
const ICON: f32 = 0.62;
const ICON_TWO: f32 = 0.86;
const SECOND_INK: Color = Color::rgba(255, 122, 26, 1.0);
const OWN_OFF_INK: Color = Color::rgba(146, 146, 146, 1.0);
const SECOND_OFF_INK: Color = Color::rgba(182, 182, 182, 1.0);
// (solid greys: see-through ink blends in linear light and stays bright)
const OFF_INK: Color = Color::rgba(84, 86, 92, 1.0);
const OFF_TILE: Color = Color::rgba(46, 48, 54, 0.3);

impl Layout<'_> {
    /// A square of its icon alone, white on grey or on its own colour (lit, as OMSI 2's
    /// orange tiles), ringed in the accent when it has the keys, greyed when it is off.
    pub(crate) fn square_tile(&mut self, e: &Element, r: Rect, icon: &str, focus: bool, off: bool) {
        let side = r.w.min(r.h);
        let b = Rect::new(r.x, r.y + (r.h - side) * 0.5, r.w, side);
        let ringed = focus && e.color.is_none();
        if ringed {
            let ring = Rect::new(b.x - RING, b.y - RING, b.w + 2.0 * RING, b.h + 2.0 * RING);
            self.rounded(ring, SQUARE_R + RING, self.colors.accent, None);
        }
        let hit = (!off).then(|| {
            self.out.hits.push(Hit {
                r: b,
                element: e.id.clone(),
                kind: HitKind::Click,
            });
            self.out.hits.len() - 1
        });
        let fill = if let Some(own) = e.color {
            color(own)
        } else if off {
            if self.colors.ink == INK {
                OFF_TILE
            } else {
                self.colors.tile.alpha(0.3)
            }
        } else {
            self.colors.tile
        };
        // (inside the ring a thin dark edge keeps the tile apart from it; solid, or the
        // ring would show through the see-through tile)
        if ringed {
            let inner = Rect::new(b.x + 1.0, b.y + 1.0, b.w - 2.0, b.h - 2.0);
            self.rounded(
                b,
                SQUARE_R,
                Color([
                    self.colors.card.0[0],
                    self.colors.card.0[1],
                    self.colors.card.0[2],
                    1.0,
                ]),
                None,
            );
            self.rounded(inner, SQUARE_R - 1.0, fill, hit);
        } else {
            self.rounded(b, SQUARE_R, fill, hit);
        }
        // (a solid grey: see-through ink blends in linear light and stays bright)
        let ink = if off && e.color.is_some() {
            OWN_OFF_INK
        } else if off {
            if self.colors.ink == INK {
                OFF_INK
            } else {
                self.colors.muted
            }
        } else if e.color.is_some() {
            INK
        } else {
            self.colors.ink
        };
        let second = format!("{icon}_hi");
        let two = omsi_ui::icons::svg(&second).is_some();
        let size = (side * if two { ICON_TWO } else { ICON }).round();
        self.out.items.push(Item::Icon {
            name: icon.to_string(),
            center: b.center(),
            size,
            color: ink,
        });
        if two {
            self.out.items.push(Item::Icon {
                name: second,
                center: b.center(),
                size,
                color: if off { SECOND_OFF_INK } else { SECOND_INK },
            });
        }
    }
}
