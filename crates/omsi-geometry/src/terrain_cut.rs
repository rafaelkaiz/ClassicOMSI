use std::collections::HashMap;

use glam::{DVec2, DVec3, Vec2, Vec3};
use omsi_map::Terrain;
use spade::{ConstrainedDelaunayTriangulation, Point2, Triangulation};

use crate::terrain_clip::omsi_cell_faces;
use crate::{MeshData, compute_normals_by_angle, tile_size};

const SNAP: f64 = 1e-4;
const WELD: f64 = 1e-3;

fn snap(p: DVec2) -> DVec2 {
    DVec2::new((p.x / SNAP).round() * SNAP, (p.y / SNAP).round() * SNAP)
}

fn key(p: DVec2) -> (i64, i64) {
    ((p.x / WELD).round() as i64, (p.y / WELD).round() as i64)
}

fn clip(a: DVec2, b: DVec2, lo: DVec2, hi: DVec2) -> Option<(f64, f64)> {
    let d = b - a;
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    for (p, q) in [
        (-d.x, a.x - lo.x),
        (d.x, hi.x - a.x),
        (-d.y, a.y - lo.y),
        (d.y, hi.y - a.y),
    ] {
        if p == 0.0 {
            if q < 0.0 {
                return None;
            }
        } else if p < 0.0 {
            t0 = t0.max(q / p);
        } else {
            t1 = t1.min(q / p);
        }
    }
    (t0 <= t1).then_some((t0, t1))
}

fn crossing(a: [DVec2; 2], b: [DVec2; 2]) -> Option<DVec2> {
    let (r, s) = (a[1] - a[0], b[1] - b[0]);
    let den = r.perp_dot(s);
    if den.abs() < 1e-12 {
        return None;
    }
    let t = (b[0] - a[0]).perp_dot(s) / den;
    let u = (b[0] - a[0]).perp_dot(r) / den;
    ((0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)).then(|| a[0] + r * t)
}

fn on_segment(p: DVec2, s: [DVec2; 2]) -> bool {
    let d = s[1] - s[0];
    let l2 = d.length_squared();
    if l2 == 0.0 {
        return false;
    }
    let t = (p - s[0]).dot(d) / l2;
    (0.0..=1.0).contains(&t) && (s[0] + d * t).distance_squared(p) < WELD * WELD
}

fn inside(p: DVec2, ring: &[DVec3]) -> bool {
    let mut odd = false;
    let n = ring.len();
    for i in 0..n {
        let (a, b) = (ring[i], ring[(i + 1) % n]);
        if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x) {
            odd = !odd;
        }
    }
    odd
}

fn rim_height(p: DVec2, rings: &[&Vec<DVec3>]) -> Option<f64> {
    let mut best: Option<(f64, f64)> = None;
    for ring in rings {
        let n = ring.len();
        for i in 0..n {
            let (a, b) = (ring[i], ring[(i + 1) % n]);
            let d = b.truncate() - a.truncate();
            let l2 = d.length_squared();
            let t = if l2 > 0.0 {
                ((p - a.truncate()).dot(d) / l2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let dist = (a.truncate() + d * t).distance_squared(p);
            if best.is_none_or(|(e, _)| dist < e) {
                best = Some((dist, a.z + (b.z - a.z) * t));
            }
        }
    }
    best.filter(|(d, _)| *d < 4.0 * WELD * WELD).map(|(_, z)| z)
}

/// The ground of one tile with the holes of aligned splines and objects cut out of it, as
/// Omsi.exe's TD3DTerrain.GenerateTerrain makes it (0x7a8191): the grid's own vertices stay,
/// a cell no hole reaches keeps its two triangles, and any other cell is its square less
/// the holes, whose new vertices stand at the height of the hole's rim.
/// `holes`: closed rims in tile-local metres (x, y, height).
pub fn build_cut_terrain_mesh(t: &Terrain, holes: &[Vec<DVec3>]) -> MeshData {
    let n = t.samples();
    let size = tile_size();
    let cell = size / t.cells as f64;
    let mut mesh = MeshData::default();
    for j in 0..n {
        for i in 0..n {
            let (x, y) = ((i as f64 * cell) as f32, (j as f64 * cell) as f32);
            mesh.positions.push(Vec3::new(x, y, t.height_at(i, j)));
            mesh.uvs.push(Vec2::new(x / size as f32, y / size as f32));
            mesh.normals.push(Vec3::Z);
        }
    }
    let bounds: Vec<[f64; 4]> = holes
        .iter()
        .map(|r| {
            r.iter()
                .fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, p| {
                    [b[0].min(p.x), b[1].min(p.y), b[2].max(p.x), b[3].max(p.y)]
                })
        })
        .collect();
    let mut extra: HashMap<(i64, i64), u32> = HashMap::new();
    for j in 0..n - 1 {
        for i in 0..n - 1 {
            let a = (j * n + i) as u32;
            let (b, c, d) = (a + 1, a + n as u32, a + n as u32 + 1);
            let lo = DVec2::new(i as f64 * cell, j as f64 * cell);
            let hi = lo + DVec2::splat(cell);
            let near: Vec<&Vec<DVec3>> = holes
                .iter()
                .zip(&bounds)
                .filter(|(r, q)| {
                    r.len() >= 3 && q[0] <= hi.x && q[2] >= lo.x && q[1] <= hi.y && q[3] >= lo.y
                })
                .map(|(r, _)| r)
                .collect();
            if near.is_empty() {
                mesh.indices.extend_from_slice(&[a, d, c, a, b, d]);
                continue;
            }
            let corners = [
                (snap(lo), a),
                (snap(DVec2::new(hi.x, lo.y)), b),
                (snap(DVec2::new(lo.x, hi.y)), c),
                (snap(hi), d),
            ];
            let mut segments: Vec<[DVec2; 2]> = vec![
                [corners[0].0, corners[1].0],
                [corners[1].0, corners[3].0],
                [corners[3].0, corners[2].0],
                [corners[2].0, corners[0].0],
            ];
            for ring in &near {
                for k in 0..ring.len() {
                    let (p, q) = (ring[k].truncate(), ring[(k + 1) % ring.len()].truncate());
                    if let Some((t0, t1)) = clip(p, q, lo, hi) {
                        let s = [snap(p + (q - p) * t0), snap(p + (q - p) * t1)];
                        if s[0] != s[1] {
                            segments.push(s);
                        }
                    }
                }
            }
            let mut splits: Vec<Vec<DVec2>> = segments.iter().map(|s| s.to_vec()).collect();
            for u in 0..segments.len() {
                for v in u + 1..segments.len() {
                    if let Some(p) = crossing(segments[u], segments[v]) {
                        let p = snap(p);
                        splits[u].push(p);
                        splits[v].push(p);
                    }
                    for e in 0..2 {
                        if on_segment(segments[v][e], segments[u]) {
                            splits[u].push(segments[v][e]);
                        }
                        if on_segment(segments[u][e], segments[v]) {
                            splits[v].push(segments[u][e]);
                        }
                    }
                }
            }
            let mut cdt = ConstrainedDelaunayTriangulation::<Point2<f64>>::new();
            let mut handles = HashMap::new();
            let mut failed = false;
            for (split, s) in splits.iter_mut().zip(&segments) {
                let dir = s[1] - s[0];
                split.sort_by(|u, v| (*u - s[0]).dot(dir).total_cmp(&(*v - s[0]).dot(dir)));
                let mut last = None;
                for p in split.iter() {
                    let h = match handles.get(&key(*p)) {
                        Some(h) => *h,
                        None => match cdt.insert(Point2::new(p.x, p.y)) {
                            Ok(h) => {
                                handles.insert(key(*p), h);
                                h
                            }
                            Err(_) => {
                                failed = true;
                                continue;
                            }
                        },
                    };
                    if let Some(l) = last {
                        if l != h {
                            cdt.try_add_constraint(l, h);
                        }
                    }
                    last = Some(h);
                }
            }
            if failed {
                mesh.indices.extend_from_slice(&[a, d, c, a, b, d]);
                continue;
            }
            let mut kept: Vec<[DVec2; 3]> = Vec::new();
            for face in cdt.inner_faces() {
                let p = face.vertices().map(|v| {
                    let q = v.position();
                    DVec2::new(q.x, q.y)
                });
                if (p[1] - p[0]).perp_dot(p[2] - p[0]).abs() < 1e-7 {
                    continue;
                }
                let mid = (p[0] + p[1] + p[2]) / 3.0;
                if near.iter().any(|r| inside(mid, r)) {
                    continue;
                }
                kept.push(p);
            }
            let expected: f64 = kept
                .iter()
                .map(|p| (p[1] - p[0]).perp_dot(p[2] - p[0]).abs() / 2.0)
                .sum();
            let flat: Vec<Vec<DVec2>> = near
                .iter()
                .map(|r| r.iter().map(|p| p.truncate()).collect())
                .collect();
            let cell = [DVec2::new(lo.x, hi.y), hi, DVec2::new(hi.x, lo.y), lo];
            let faces = omsi_cell_faces(cell, &flat, expected).unwrap_or(kept);
            for p in faces {
                let mut tri = [0u32; 3];
                for (k, q) in p.iter().enumerate() {
                    let at = key(*q);
                    let welded = (-1..=1)
                        .flat_map(|dx| (-1..=1).map(move |dy| (at.0 + dx, at.1 + dy)))
                        .find_map(|n| extra.get(&n).copied());
                    tri[k] = match corners.iter().find(|(c, _)| c.distance(*q) < 0.011) {
                        Some((_, index)) => *index,
                        None => match welded {
                            Some(index) => index,
                            None => {
                                let z = rim_height(*q, &near)
                                    .unwrap_or_else(|| t.sample(q.x as f32, q.y as f32) as f64);
                                mesh.positions
                                    .push(Vec3::new(q.x as f32, q.y as f32, z as f32));
                                mesh.uvs
                                    .push(Vec2::new((q.x / size) as f32, (q.y / size) as f32));
                                mesh.normals.push(Vec3::Z);
                                let index = mesh.positions.len() as u32 - 1;
                                extra.insert(at, index);
                                index
                            }
                        },
                    };
                }
                if (p[1] - p[0]).perp_dot(p[2] - p[0]) < 0.0 {
                    tri.swap(1, 2);
                }
                mesh.indices.extend_from_slice(&tri);
            }
        }
    }
    mesh.ranges.push((0, mesh.indices.len() as u32, 0));
    compute_normals_by_angle(&mut mesh);
    mesh
}
