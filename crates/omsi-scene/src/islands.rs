//! Traffic islands and slim posts that are no solid things, which the AI steers clear of.
//! An object's measures are its model's: a map's own are often missing or wrong.

use glam::{DVec2, DVec3, Vec3};
use omsi_geometry::SplineCurve;
use omsi_scenery::sli::Spline;
use omsi_sim::collision::Obb;

/// An island stands this far over its road at least, and at most (m).
const ISLAND_HEIGHT: std::ops::RangeInclusive<f32> = 0.2..=1.5;
/// Wider than this (m) it is an embankment or a square.
const ISLAND_WIDTH: f32 = 6.0;
/// A post is this thick at most (m), a piece of an island this wide.
const POST_WIDTH: f32 = 1.0;
const PIECE_WIDTH: f32 = 2.1;

/// The cross-section of a traffic island: its left and right edge and its top (m). A spline
/// with no street or rail on it that rises from the road and comes down to it on both sides;
/// a pavement has its kerb on one side only.
fn island_section(def: &Spline) -> Option<(f32, f32, f32)> {
    if def.only_editor || def.paths.iter().any(|p| p.kind != 1) {
        return None;
    }
    let points = || def.profiles.iter().flat_map(|p| p.points.iter());
    let (x0, x1, z0, z1) = points().fold(
        (f32::MAX, f32::MIN, f32::MAX, f32::MIN),
        |(x0, x1, z0, z1), p| (x0.min(p.x), x1.max(p.x), z0.min(p.z), z1.max(p.z)),
    );
    let foot = |x: f32| points().any(|p| (p.x - x).abs() < 0.01 && p.z < 0.05);
    (ISLAND_HEIGHT.contains(&z1) && z0 > -0.5 && x1 - x0 <= ISLAND_WIDTH && foot(x0) && foot(x1))
        .then_some((x0, x1, z1))
}

/// The boxes along the traffic island `def` laid on `curve`, none for any other spline.
pub(super) fn island_boxes(def: &Spline, curve: &SplineCurve, mirror: bool, id: i64) -> Vec<Obb> {
    let Some((x0, x1, top)) = island_section(def) else {
        return Vec::new();
    };
    let (x0, x1) = if mirror { (-x1, -x0) } else { (x0, x1) };
    let middle = 0.5 * (x0 + x1) as f64;
    let turn = (curve.heading_at(curve.length) - curve.heading_at(0.0)).abs();
    let pieces = (curve.length / 8.0).max(turn / 10.0).ceil().max(1.0) as usize;
    let at = |k: usize| {
        let s = curve.length * k as f64 / pieces as f64;
        curve.offset_point(s, middle, 0.0)
    };
    (0..pieces)
        .map(|k| {
            let (a, b) = (at(k), at(k + 1));
            let along = (b - a).truncate();
            Obb {
                center: (a.truncate() + b.truncate()) * 0.5,
                half: DVec2::new(0.5 * (x1 - x0) as f64, 0.5 * along.length()),
                heading: along.x.atan2(along.y),
                z0: a.z.min(b.z),
                z1: a.z.max(b.z) + top as f64,
                id,
                ..Obb::point(DVec3::ZERO, 0.0)
            }
        })
        .collect()
}

/// The box (as a `[boundingbox]`) of an object that is a post or a piece of a traffic island.
pub(super) fn beside_box(ot: &super::staging::ObjectType) -> Option<[f32; 6]> {
    if ot.sco.only_editor || ot.sco.no_collision {
        return None;
    }
    let solid = ot.meshes.iter().zip(&ot.mesh_shadow);
    low_box(
        solid
            .filter(|(_, shadow)| !**shadow)
            .flat_map(|((m, _, _), _)| m.positions.iter().copied()),
    )
}

/// `beside_box` from the points of a model: what it is up to a metre over its foot, so that a
/// post is slim whatever hangs from its top.
fn low_box(points: impl Iterator<Item = Vec3> + Clone) -> Option<[f32; 6]> {
    let (z0, top) = points
        .clone()
        .fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p.z), b.max(p.z)));
    if z0.abs() > 0.5 || top < *ISLAND_HEIGHT.start() {
        return None;
    }
    let (lo, hi) = points
        .filter(|p| p.z < z0 + 1.0)
        .fold((Vec3::MAX, Vec3::MIN), |(a, b), p| (a.min(p), b.max(p)));
    let wide = (hi - lo).truncate().max_element();
    let post = wide <= POST_WIDTH && top > 0.4;
    let piece = wide <= PIECE_WIDTH && ISLAND_HEIGHT.contains(&top);
    let mid = (lo + hi) * 0.5;
    (post || piece).then_some([
        (hi.x - lo.x).max(0.05),
        (hi.y - lo.y).max(0.05),
        top - z0,
        mid.x,
        mid.y,
        0.5 * (top + z0),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use omsi_scenery::sli::{SplineProfile, SplineProfilePoint};

    fn spline(points: &[(f32, f32)]) -> Spline {
        Spline {
            profiles: vec![SplineProfile {
                texture: 0,
                points: points
                    .iter()
                    .map(|&(x, z)| SplineProfilePoint {
                        x,
                        z,
                        ..Default::default()
                    })
                    .collect(),
            }],
            ..Default::default()
        }
    }

    #[test]
    fn an_island_has_a_kerb_on_both_sides() {
        let island = spline(&[(-0.5, 0.0), (-0.5, 0.25), (0.5, 0.25), (0.5, 0.0)]);
        assert_eq!(island_section(&island), Some((-0.5, 0.5, 0.25)));
        let pavement = spline(&[(0.0, 0.0), (0.0, 0.25), (3.0, 0.25)]);
        assert_eq!(island_section(&pavement), None);
        let road = spline(&[(-3.0, 0.0), (0.0, 0.05), (3.0, 0.0)]);
        assert_eq!(island_section(&road), None);
        let mut street = island.clone();
        street.paths.push(Default::default());
        assert_eq!(island_section(&street), None);
    }

    #[test]
    fn posts_and_pieces_of_an_island_are_told_by_their_model() {
        let block = |a: [f32; 3], b: [f32; 3]| [Vec3::from(a), Vec3::from(b)].into_iter();
        // a post with a wide sign at its top
        let post = block([-0.05, -0.05, 0.0], [0.05, 0.05, 3.5]);
        let sign = block([-1.0, 0.0, 2.5], [1.0, 0.0, 3.5]);
        let b = low_box(post.chain(sign)).expect("a post");
        assert!(b[0] < 0.11 && b[2] == 3.5);
        // half of an island's round end, and the corner of a pavement
        assert!(low_box(block([-0.5, 0.0, 0.0], [0.5, 0.5, 0.25])).is_some());
        assert!(low_box(block([0.0, 0.0, 0.0], [3.0, 3.0, 0.25])).is_none());
        // a manhole cover, a sign on a wall
        assert!(low_box(block([-0.4, -0.4, 0.0], [0.4, 0.4, 0.03])).is_none());
        assert!(low_box(block([-0.4, 0.0, 2.0], [0.4, 0.1, 2.5])).is_none());
    }
}
