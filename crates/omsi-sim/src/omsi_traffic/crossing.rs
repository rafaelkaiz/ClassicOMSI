//! `TPathSegment.CalcCrossing` (0x7129bc, §1.4): where the outlines of two paths cut each
//! other, as a stretch of each. Copied with its quirks, which decide where traffic waits.

use std::collections::HashMap;

use glam::DVec2;

use super::network::flat;
use super::path::PathSegment;

/// The outline has a corner every 10° of turn (0x71371c).
const OUTLINE_STEP: f64 = 0.174_532_925_199_432_95;
/// The first path's outline is drawn at this part of its width (0x713728).
const FIRST_WIDTH_FACTOR: f32 = 0.8;

/// The stretch of each path (m from its start) the other's outline was found on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CrossingSpan {
    pub a_min: f32,
    pub a_max: f32,
    pub b_min: f32,
    pub b_max: f32,
}

#[derive(Clone, Copy)]
struct Corner {
    p: DVec2,
    /// Metres along the path.
    pos: f32,
    /// Its edge to the next corner cuts an edge of the other outline.
    cut: bool,
}

/// The outline of `seg` with `n` pieces a side: the left edge forward, then the right
/// edge back (0x712b42..0x712e7e).
fn outline(seg: &PathSegment, n: usize, half: f32) -> Vec<Corner> {
    let corner = |x: f32, pos: f32| Corner {
        p: flat(seg.point_at(pos, x)),
        pos,
        cut: false,
    };
    let left = (0..=n).map(|i| corner(seg.offset_x - half, i as f32 / n as f32 * seg.length));
    let right = (0..=n).map(|i| {
        corner(
            seg.offset_x + half,
            (1.0 - i as f32 / n as f32) * seg.length,
        )
    });
    left.chain(right).collect()
}

fn cross(a: DVec2, b: DVec2) -> f64 {
    a.y * b.x - a.x * b.y
}

struct Spans {
    span: Option<CrossingSpan>,
}

impl Spans {
    /// 0x712478. `x` goes to the first path's stretch; the second path's stretch is not
    /// grown: it is set from `y` and `l8`, the caller's last position on a path.
    fn add(&mut self, x: f32, y: f32, l8: f32) {
        match &mut self.span {
            None => {
                self.span = Some(CrossingSpan {
                    a_min: x,
                    a_max: x,
                    b_min: y,
                    b_max: y,
                })
            }
            Some(s) => {
                s.a_min = s.a_min.min(x);
                s.a_max = s.a_max.max(x);
                s.b_min = l8.min(y);
                s.b_max = l8.max(y);
            }
        }
    }
}

/// 0x71258c: the edges of `p` that cut nothing and lie on the inner side of every edge of
/// `q` that cuts nothing either. `p_is_b`: `p` is the second path's outline.
fn inside_pass(p: &[Corner], q: &[Corner], q_seg: &PathSegment, p_is_b: bool, spans: &mut Spans) {
    for k in 0..p.len() {
        if p[k].cut {
            continue;
        }
        let k2 = (k + 1) % p.len();
        let mut inside = true;
        for m in 0..q.len() {
            if q[m].cut {
                continue;
            }
            let edge = q[(m + 1) % q.len()].p - q[m].p;
            inside =
                cross(edge, p[k].p - q[m].p) > 0.0 && inside && cross(edge, p[k2].p - q[m].p) > 0.0;
            if !inside {
                break;
            }
        }
        if !inside {
            continue;
        }
        let (own, other) = (p[k].pos, q_seg.project(p[k].p));
        spans.add(other, own, other);
        let (own, other) = (p[k2].pos, q_seg.project(p[k2].p));
        if p_is_b {
            spans.add(other, own, other);
        } else {
            spans.add(own, other, other);
        }
    }
}

/// Whether the outlines of `a` and `b` cut each other, and the stretches found. `a` is the
/// path earlier in its group's list: its outline is narrowed to 80 %, and the number of
/// pieces of both outlines comes from its curvature.
pub fn calc_crossing(a: &PathSegment, b: &PathSegment) -> Option<CrossingSpan> {
    calc_crossing_of(&mut Outlines::default(), (0, a), (1, b))
}

type Outline = (Vec<Corner>, [f64; 4]);

/// The outlines already made for the paths of one group, by path, pieces and width.
#[derive(Default)]
pub struct Outlines {
    made: HashMap<(usize, usize, bool), Outline>,
}

impl Outlines {
    fn of(&mut self, key: usize, seg: &PathSegment, n: usize, first: bool) -> &Outline {
        self.made.entry((key, n, first)).or_insert_with(|| {
            let factor = if first { FIRST_WIDTH_FACTOR } else { 1.0 };
            let corners = outline(seg, n, factor * seg.width / 2.0);
            let mut b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
            for c in &corners {
                b = [
                    b[0].min(c.p.x),
                    b[1].min(c.p.y),
                    b[2].max(c.p.x),
                    b[3].max(c.p.y),
                ];
            }
            (corners, b)
        })
    }
}

/// `calc_crossing` for two paths of a group whose outlines `made` keeps, each with its
/// place in the group's list.
pub fn calc_crossing_of(
    made: &mut Outlines,
    (ka, a): (usize, &PathSegment),
    (kb, b): (usize, &PathSegment),
) -> Option<CrossingSpan> {
    const APART: f64 = 1e-6;
    let pieces = |len: f32| (a.curvature().abs() * len.abs() as f64 / OUTLINE_STEP) as usize + 1;
    let (mut pa, box_a) = made.of(ka, a, pieces(a.length), true).clone();
    let (pb, box_b) = made.of(kb, b, pieces(b.length), false);
    if box_a[0] > box_b[2] + APART
        || box_b[0] > box_a[2] + APART
        || box_a[1] > box_b[3] + APART
        || box_b[1] > box_a[3] + APART
    {
        return None;
    }
    let mut pb = pb.clone();
    let mut spans = Spans { span: None };
    let mut hit = false;
    for i in 0..pa.len() {
        let i2 = (i + 1) % pa.len();
        for j in 0..pb.len() {
            let j2 = (j + 1) % pb.len();
            let (da, db) = (pa[i2].p - pa[i].p, pb[j2].p - pb[j].p);
            let denom = db.x * da.y - db.y * da.x;
            if denom == 0.0 {
                continue;
            }
            let gap = pb[j].p - pa[i].p;
            let t = (gap.y * db.x - gap.x * db.y) / denom;
            let u = (gap.y * da.x - gap.x * da.y) / denom;
            if !(0.0..=1.0).contains(&t) || !(0.0..=1.0).contains(&u) {
                continue;
            }
            hit = true;
            let a_pos = pa[i].pos + t as f32 * (pa[i2].pos - pa[i].pos);
            let b_pos = pb[j].pos + u as f32 * (pb[j2].pos - pb[j].pos);
            spans.add(a_pos, b_pos, b_pos);
            pa[i].cut = true;
            pb[j].cut = true;
        }
    }
    inside_pass(&pa, &pb, b, false, &mut spans);
    inside_pass(&pb, &pa, a, true, &mut spans);
    if hit { spans.span } else { None }
}
