//! The square-cornered blocks of a flat window (`Kind::Flat`): its buttons and the lines of
//! its lists.

use super::{Hit, HitKind, INK, Layout, color};
use glam::Vec2;
use omsi_plugin::ui::Element;
use omsi_ui::{Color, Rect, Weight};

pub const FLAT_H: f32 = 36.0;
const PX: f32 = 14.0;
const NOTE_PX: f32 = 12.5;
const PAD: f32 = 14.0;

impl Layout<'_> {
    pub(crate) fn flat_natural(&self, text: &str) -> f32 {
        (self.width(text, PX, Weight::Bold) + 2.0 * PAD).ceil()
    }

    fn flat_ink(&self, fill: Color) -> Color {
        let [r, g, b, _] = fill.0;
        if 0.299 * r + 0.587 * g + 0.114 * b > 0.5 {
            self.colors.dark_ink
        } else {
            INK
        }
    }

    pub(crate) fn flat(&mut self, e: &Element, r: Rect, text: &str, note: Option<&str>, off: bool) {
        let b = Rect::new(r.x, r.y + (r.h - FLAT_H) * 0.5, r.w, FLAT_H);
        let hit = (!off).then(|| {
            self.out.hits.push(Hit {
                r: b,
                element: e.id.clone(),
                kind: HitKind::Click,
            });
            self.out.hits.len() - 1
        });
        let full = e.color.map(color).unwrap_or(self.colors.button);
        let fill = if off { full.alpha(0.35) } else { full };
        self.rounded(b, 0.0, fill, hit);
        let ink = if off {
            self.colors.muted
        } else if e.color.is_some() {
            self.flat_ink(full)
        } else {
            self.colors.ink
        };
        let room = (b.w - 2.0 * PAD).max(0.0);
        let Some(note) = note else {
            let t = self.fit(text, PX, Weight::Bold, room);
            let x = b.x + (b.w - self.width(&t, PX, Weight::Bold)) * 0.5;
            let y = self.baseline(b.y, b.h, PX, Weight::Bold);
            self.text(t, PX, Weight::Bold, Vec2::new(x, y), ink);
            return;
        };
        let note_w = self.width(note, NOTE_PX, Weight::Regular);
        let t = self.fit(text, PX, Weight::Medium, (room - note_w - PAD).max(0.0));
        let y = self.baseline(b.y, b.h, PX, Weight::Medium);
        self.text(t, PX, Weight::Medium, Vec2::new(b.x + PAD, y), ink);
        if !note.is_empty() {
            let y = self.baseline(b.y, b.h, NOTE_PX, Weight::Regular);
            let at = Vec2::new(b.right() - PAD - note_w, y);
            let soft = full.mix(ink, 0.7);
            self.text(note.to_string(), NOTE_PX, Weight::Regular, at, soft);
        }
    }
}
