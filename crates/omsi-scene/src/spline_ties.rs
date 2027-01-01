//! Which of a tile's splines lie exactly level with an earlier one of the tile.
use glam::{Vec2, Vec3};
use std::collections::HashMap;

use omsi_geometry::MeshData;

const LEVEL: f32 = 0.0005;
const OVERLAP: f32 = 0.05;
const CELL: f32 = 8.0;
const MAX_STEP: u8 = 2;

struct Face {
    p: [Vec3; 3],
    spline: usize,
}

fn cells(lo: Vec2, hi: Vec2) -> Option<impl Iterator<Item = (i32, i32)>> {
    let (x0, x1) = ((lo.x / CELL).floor() as i32, (hi.x / CELL).floor() as i32);
    let (y0, y1) = ((lo.y / CELL).floor() as i32, (hi.y / CELL).floor() as i32);
    let count = (x1 as i64 - x0 as i64 + 1) * (y1 as i64 - y0 as i64 + 1);
    (count <= 4096).then(|| (x0..=x1).flat_map(move |x| (y0..=y1).map(move |y| (x, y))))
}

fn bounds(p: &[Vec3; 3]) -> (Vec3, Vec3) {
    (p[0].min(p[1]).min(p[2]), p[0].max(p[1]).max(p[2]))
}

fn height(p: &[Vec3; 3], at: Vec2) -> f32 {
    let (e, f) = (p[1] - p[0], p[2] - p[0]);
    let d = e.truncate().perp_dot(f.truncate());
    let q = at - p[0].truncate();
    p[0].z + (q.perp_dot(f.truncate()) * e.z + e.truncate().perp_dot(q) * f.z) / d
}

fn lies_level(a: &[Vec3; 3], b: &[Vec3; 3]) -> bool {
    let ((al, ah), (bl, bh)) = (bounds(a), bounds(b));
    if al.x >= bh.x || bl.x >= ah.x || al.y >= bh.y || bl.y >= ah.y {
        return false;
    }
    if al.z > bh.z + LEVEL || bl.z > ah.z + LEVEL {
        return false;
    }
    let turn = (b[1] - b[0])
        .truncate()
        .perp_dot((b[2] - b[0]).truncate())
        .signum();
    let mut poly: Vec<Vec2> = a.iter().map(|p| p.truncate()).collect();
    for k in 0..3 {
        let (from, to) = (b[k].truncate(), b[(k + 1) % 3].truncate());
        let side = |p: Vec2| (to - from).perp_dot(p - from) * turn;
        let mut kept = Vec::with_capacity(poly.len() + 1);
        for i in 0..poly.len() {
            let (p, q) = (poly[i], poly[(i + 1) % poly.len()]);
            let (sp, sq) = (side(p), side(q));
            if sp >= 0.0 {
                kept.push(p);
            }
            if (sp >= 0.0) != (sq >= 0.0) {
                kept.push(p + (q - p) * (sp / (sp - sq)));
            }
        }
        poly = kept;
        if poly.len() < 3 {
            return false;
        }
    }
    let area = (1..poly.len() - 1)
        .map(|i| (poly[i] - poly[0]).perp_dot(poly[i + 1] - poly[0]))
        .sum::<f32>()
        .abs()
        * 0.5;
    area > OVERLAP
        && poly
            .iter()
            .all(|&p| (height(a, p) - height(b, p)).abs() <= LEVEL)
}

/// The depth step of each spline, in the tile's order: one more than the highest of the earlier
/// ones it lies level with, at most `MAX_STEP`. Omsi.exe draws them in that order with LESSEQUAL,
/// so the later one is seen.
pub(crate) fn spline_steps(meshes: &[&MeshData]) -> Vec<u8> {
    let mut faces: Vec<Face> = Vec::new();
    let mut grid: HashMap<(i32, i32), Vec<u32>> = HashMap::new();
    let mut steps: Vec<u8> = Vec::with_capacity(meshes.len());
    for (spline, mesh) in meshes.iter().enumerate() {
        let first = faces.len();
        let mut step = 0;
        for t in mesh.indices.chunks_exact(3) {
            let corner = |i: u32| mesh.positions.get(i as usize).copied();
            let (Some(a), Some(b), Some(c)) = (corner(t[0]), corner(t[1]), corner(t[2])) else {
                continue;
            };
            let n = (b - a).cross(c - a);
            if !n.is_finite() || n.z.abs() <= 0.5 * n.length() || n.z.abs() < 1e-4 {
                continue;
            }
            let p = [a, b, c];
            faces.push(Face { p, spline });
            if step >= MAX_STEP {
                continue;
            }
            let (lo, hi) = bounds(&p);
            let Some(cells) = cells(lo.truncate(), hi.truncate()) else {
                continue;
            };
            for cell in cells {
                for &i in grid.get(&cell).into_iter().flatten() {
                    let f = &faces[i as usize];
                    let over = (steps[f.spline] + 1).min(MAX_STEP);
                    if over > step && lies_level(&p, &f.p) {
                        step = over;
                    }
                }
            }
        }
        for (i, f) in faces.iter().enumerate().skip(first) {
            let (lo, hi) = bounds(&f.p);
            for cell in cells(lo.truncate(), hi.truncate()).into_iter().flatten() {
                grid.entry(cell).or_default().push(i as u32);
            }
        }
        steps.push(step);
    }
    steps
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strip(x0: f32, x1: f32, y0: f32, y1: f32, z: [f32; 2], pieces: u32) -> MeshData {
        let mut mesh = MeshData::default();
        for i in 0..=pieces {
            let t = i as f32 / pieces as f32;
            let (y, z) = (y0 + (y1 - y0) * t, z[0] + (z[1] - z[0]) * t);
            mesh.positions.push(Vec3::new(x0, y, z));
            mesh.positions.push(Vec3::new(x1, y, z));
        }
        for i in 0..pieces {
            let a = i * 2;
            mesh.indices.extend([a, a + 1, a + 2, a + 1, a + 3, a + 2]);
        }
        mesh
    }

    fn steps(meshes: &[MeshData]) -> Vec<u8> {
        spline_steps(&meshes.iter().collect::<Vec<_>>())
    }

    #[test]
    fn a_lane_laid_level_on_an_earlier_road_takes_a_step() {
        let road = strip(0.0, 7.0, 0.0, 80.0, [0.1, 0.5], 1);
        let lane = strip(1.0, 4.0, 10.0, 60.0, [0.15, 0.4], 9);
        let text = strip(2.0, 3.0, 20.0, 30.0, [0.2, 0.25], 1);
        assert_eq!(steps(&[road, lane, text]), [0, 1, 2]);
    }

    #[test]
    fn roads_that_meet_cross_or_lie_apart_take_none() {
        let road = || strip(0.0, 7.0, 0.0, 80.0, [0.1, 0.1], 4);
        let next = strip(0.0, 7.0, 80.0, 120.0, [0.1, 0.1], 2);
        let paint = strip(1.0, 2.0, 0.0, 80.0, [0.101, 0.101], 4);
        let through = strip(1.0, 2.0, 0.0, 80.0, [0.0, 0.2], 1);
        assert_eq!(steps(&[road(), next]), [0, 0]);
        assert_eq!(steps(&[road(), paint]), [0, 0]);
        assert_eq!(steps(&[road(), through]), [0, 0]);
    }

    #[test]
    fn a_road_overlapping_another_at_its_end_takes_a_step() {
        let a = strip(0.0, 7.0, 0.0, 80.0, [0.1, 0.1], 1);
        let b = strip(0.0, 7.0, 79.0, 120.0, [0.1, 0.1], 1);
        assert_eq!(steps(&[a, b]), [0, 1]);
    }
}
