use glam::{DVec2, Vec2};

const EPS: f64 = 0.01;
const CORNER: u8 = 3;
const RIM: u8 = 2;
const CROSSING: u8 = 1;
const NO_OWNER: usize = usize::MAX;

#[derive(Clone, Copy)]
struct Edge {
    a: usize,
    b: usize,
    owner: usize,
    dead: bool,
}

struct Point {
    at: DVec2,
    rank: u8,
    gone: bool,
}

fn inside(p: DVec2, ring: &[DVec2]) -> bool {
    let mut odd = false;
    for k in 0..ring.len() {
        let (a, b) = (ring[k], ring[(k + 1) % ring.len()]);
        if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x) {
            odd = !odd;
        }
    }
    odd
}

fn crossing(a: DVec2, b: DVec2, c: DVec2, d: DVec2) -> Option<DVec2> {
    let (r, s) = (b - a, d - c);
    let det = r.perp_dot(s);
    if det.abs() < 1e-12 {
        return None;
    }
    let t = (c - a).perp_dot(s) / det;
    let u = (c - a).perp_dot(r) / det;
    let within = |v: f64| (-1e-9..=1.0 + 1e-9).contains(&v);
    (within(t) && within(u)).then(|| a + r * t.clamp(0.0, 1.0))
}

fn area(ring: &[DVec2]) -> f64 {
    (0..ring.len())
        .map(|k| ring[k].perp_dot(ring[(k + 1) % ring.len()]))
        .sum::<f64>()
        / 2.0
}

/// Omsi.exe 0x570f4c: points closer than the tolerance become one.
fn merge(points: &mut [Point], edges: &mut [Edge]) {
    let mut i = 0;
    while i < points.len() {
        let mut merged = false;
        if !points[i].gone {
            for j in i + 1..points.len() {
                if points[j].gone || points[i].at.distance(points[j].at) >= EPS {
                    continue;
                }
                let (lost, kept) = if points[i].rank > points[j].rank {
                    (j, i)
                } else {
                    (i, j)
                };
                for e in edges.iter_mut().filter(|e| !e.dead) {
                    if e.a == lost {
                        e.a = kept;
                    }
                    if e.b == lost {
                        e.b = kept;
                    }
                    if e.a == e.b {
                        e.dead = true;
                    }
                }
                points[lost].gone = true;
                merged = true;
                break;
            }
        }
        if !merged || points[i].gone {
            i += 1;
        }
    }
}

/// What is left of a grid cell once the holes are taken out of it, as Omsi.exe's polygon
/// routine (0x571418) gives it: each outline as its points in order. `cell` is the cell's
/// corners going round clockwise seen with x right, y up, as GenerateTerrain passes them.
///
/// The edge list holds the cell's sides, then each hole's sides that come near the cell;
/// two edges that cross are both replaced by their halves, added at the end, one crossing
/// at a time and from the start again after each (None once there are more crossings than
/// pairs of sides to begin with: two sides that nearly lie on each other never run out);
/// edges inside a hole or outside the cell go; and each outline is followed from the first edge of the list not yet used. None
/// when an outline does not close or a hole lies loose inside the cell.
pub(crate) fn omsi_cell_outlines(
    cell: [DVec2; 4],
    holes: &[Vec<DVec2>],
) -> Option<Vec<Vec<DVec2>>> {
    let lo = cell.iter().fold(DVec2::MAX, |m, p| m.min(*p)) - DVec2::splat(2.0 * EPS);
    let hi = cell.iter().fold(DVec2::MIN, |m, p| m.max(*p)) + DVec2::splat(2.0 * EPS);
    let mut points: Vec<Point> = cell
        .iter()
        .map(|p| Point {
            at: *p,
            rank: CORNER,
            gone: false,
        })
        .collect();
    let mut edges: Vec<Edge> = (0..4)
        .map(|k| Edge {
            a: k,
            b: (k + 1) % 4,
            owner: NO_OWNER,
            dead: false,
        })
        .collect();
    let rings: Vec<Vec<DVec2>> = holes
        .iter()
        .map(|r| {
            if area(r) < 0.0 {
                r.iter().rev().copied().collect()
            } else {
                r.clone()
            }
        })
        .collect();
    for (h, ring) in rings.iter().enumerate() {
        let first = points.len();
        points.extend(ring.iter().map(|p| Point {
            at: *p,
            rank: RIM,
            gone: false,
        }));
        for k in 0..ring.len() {
            let (p, q) = (ring[k], ring[(k + 1) % ring.len()]);
            let apart = (p.x < lo.x && q.x < lo.x)
                || (p.x > hi.x && q.x > hi.x)
                || (p.y < lo.y && q.y < lo.y)
                || (p.y > hi.y && q.y > hi.y);
            if !apart {
                edges.push(Edge {
                    a: first + k,
                    b: first + (k + 1) % ring.len(),
                    owner: h,
                    dead: false,
                });
            }
        }
    }
    let used: Vec<bool> = {
        let mut used = vec![false; points.len()];
        for e in &edges {
            used[e.a] = true;
            used[e.b] = true;
        }
        used
    };
    for (p, u) in points.iter_mut().zip(&used) {
        p.gone = !u;
    }
    merge(&mut points, &mut edges);
    let sides = edges.iter().filter(|e| !e.dead).count();
    let mut crossings = 0;
    loop {
        let mut hit = None;
        'scan: for i in 0..edges.len().saturating_sub(1) {
            if edges[i].dead {
                continue;
            }
            for j in i + 1..edges.len() {
                let (e, f) = (edges[i], edges[j]);
                if f.dead || e.a == f.a || e.a == f.b || e.b == f.a || e.b == f.b {
                    continue;
                }
                if let Some(p) = crossing(
                    points[e.a].at,
                    points[e.b].at,
                    points[f.a].at,
                    points[f.b].at,
                ) {
                    hit = Some((i, j, p));
                    break 'scan;
                }
            }
        }
        let Some((i, j, p)) = hit else { break };
        crossings += 1;
        if crossings > sides * (sides - 1) / 2 {
            return None;
        }
        let k = points.len();
        points.push(Point {
            at: p,
            rank: CROSSING,
            gone: false,
        });
        for n in [i, j] {
            let e = edges[n];
            edges.push(Edge { a: k, ..e });
            edges.push(Edge { b: k, ..e });
            edges[n].dead = true;
        }
        merge(&mut points, &mut edges);
    }
    let same = |e: &Edge, f: &Edge| e.a == f.a && e.b == f.b;
    let turned = |e: &Edge, f: &Edge| e.a == f.b && e.b == f.a;
    for i in 0..edges.len() {
        for j in i + 1..edges.len() {
            let (e, f) = (edges[i], edges[j]);
            let alike = (e.owner == NO_OWNER) == (f.owner == NO_OWNER);
            if !e.dead && !f.dead && alike && turned(&e, &f) {
                edges[i].dead = true;
                edges[j].dead = true;
            }
        }
    }
    for i in 0..edges.len() {
        for j in 0..edges.len() {
            let (e, f) = (edges[i], edges[j]);
            if e.dead || f.dead || e.owner != NO_OWNER || f.owner == NO_OWNER {
                continue;
            }
            if turned(&e, &f) {
                edges[i].dead = true;
            } else if same(&e, &f) {
                edges[j].dead = true;
            }
        }
    }
    let (inner_lo, inner_hi) = (lo + DVec2::splat(2.0 * EPS), hi - DVec2::splat(2.0 * EPS));
    for e in edges.iter_mut().filter(|e| !e.dead) {
        let mid = (points[e.a].at + points[e.b].at) / 2.0;
        let in_hole = rings
            .iter()
            .enumerate()
            .any(|(h, r)| h != e.owner && inside(mid, r));
        let in_cell = mid.x > inner_lo.x + 1e-7
            && mid.x < inner_hi.x - 1e-7
            && mid.y > inner_lo.y + 1e-7
            && mid.y < inner_hi.y - 1e-7;
        e.dead = in_hole || (e.owner != NO_OWNER && !in_cell);
    }
    for i in 0..edges.len() {
        for j in i + 1..edges.len() {
            let (e, f) = (edges[i], edges[j]);
            let alike = (e.owner == NO_OWNER) == (f.owner == NO_OWNER);
            if !e.dead && !f.dead && alike && same(&e, &f) {
                edges[j].dead = true;
            }
        }
    }
    loop {
        let mut changed = false;
        for p in 0..points.len() {
            let leaving = edges.iter().filter(|e| !e.dead && e.a == p).count();
            let arriving = edges.iter().filter(|e| !e.dead && e.b == p).count();
            if (leaving == 0) != (arriving == 0) {
                for e in edges.iter_mut().filter(|e| e.a == p || e.b == p) {
                    e.dead = true;
                }
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    edges.retain(|e| !e.dead);
    let mut seen = vec![false; edges.len()];
    let mut outlines = Vec::new();
    for start in 0..edges.len() {
        if seen[start] {
            continue;
        }
        let mut ring = Vec::new();
        let mut of_cell = false;
        let mut k = start;
        loop {
            seen[k] = true;
            ring.push(points[edges[k].a].at);
            of_cell |= edges[k].owner == NO_OWNER;
            let next = (0..edges.len())
                .find(|n| !seen[*n] && edges[*n].a == edges[k].b && !turned(&edges[*n], &edges[k]));
            match next {
                Some(n) => k = n,
                None => break,
            }
        }
        if edges[k].b != edges[start].a || ring.len() < 3 || !of_cell {
            return None;
        }
        outlines.push(ring);
    }
    Some(outlines)
}

fn cross(a: Vec2, b: Vec2, c: Vec2) -> f32 {
    (b.x - a.x) * (c.y - a.y) - (c.x - a.x) * (b.y - a.y)
}

fn strictly_inside(p: Vec2, t: [Vec2; 3]) -> bool {
    let c = [
        cross(p, t[0], t[1]),
        cross(p, t[1], t[2]),
        cross(p, t[2], t[0]),
    ];
    c[0] * c[1] > 0.0 && c[0] * c[2] > 0.0
}

/// The triangles Omsi.exe makes of an outline (0x56ff7c, one a call): the edge list is the
/// outline's edges and those of the triangles made so far, each with its two sides marked
/// used or free (0x56f83c); from the last edge down to the second and, for each, from the
/// last down to the first, two edges that share a corner and have their free sides towards
/// each other give a triangle, taken when it turns the outline's way and no other corner
/// lies strictly inside it (0x56fce0). `pts` go round clockwise seen with x right, y up.
pub(crate) fn omsi_triangles(pts: &[Vec2]) -> Vec<[usize; 3]> {
    let n = pts.len();
    let mut tris: Vec<[usize; 3]> = Vec::new();
    for _ in 0..n.saturating_sub(2) {
        let mut e: Vec<(usize, usize, bool, bool)> =
            (0..n).map(|i| (i, (i + 1) % n, false, true)).collect();
        for t in &tris {
            for k in 0..3 {
                let (u, v) = (t[k], t[(k + 1) % 3]);
                match e
                    .iter_mut()
                    .find(|x| (x.0 == u && x.1 == v) || (x.0 == v && x.1 == u))
                {
                    Some(x) if x.0 == u && x.1 == v => x.2 = true,
                    Some(x) => x.3 = true,
                    None => e.push((u, v, true, false)),
                }
            }
        }
        let mut hit = None;
        'search: for i in (1..e.len()).rev() {
            for j in (0..e.len()).rev() {
                if j == i {
                    continue;
                }
                let (a, b) = (e[i], e[j]);
                let (turned, first) = if a.0 == b.0 || a.1 == b.1 {
                    if !a.2 && !b.3 {
                        (false, true)
                    } else if !a.3 && !b.2 {
                        (true, false)
                    } else {
                        continue;
                    }
                } else if a.0 == b.1 || a.1 == b.0 {
                    if !a.2 && !b.2 {
                        (false, false)
                    } else if !a.3 && !b.3 {
                        (true, true)
                    } else {
                        continue;
                    }
                } else {
                    continue;
                };
                let (p, q) = if turned { (a.1, a.0) } else { (a.0, a.1) };
                let r = if first { b.0 } else { b.1 };
                if cross(pts[p], pts[q], pts[r]) >= 0.0 {
                    continue;
                }
                if (0..n).any(|k| {
                    k != p && k != q && k != r && strictly_inside(pts[k], [pts[p], pts[q], pts[r]])
                }) {
                    continue;
                }
                hit = Some([p, q, r]);
                break 'search;
            }
        }
        match hit {
            Some(t) => tris.push(t),
            None => break,
        }
    }
    tris
}

/// A cut cell as Omsi.exe leaves it: its outlines, each made into triangles. None when the
/// outlines cannot be had or do not cover `expected` square metres.
pub(crate) fn omsi_cell_faces(
    cell: [DVec2; 4],
    holes: &[Vec<DVec2>],
    expected: f64,
) -> Option<Vec<[DVec2; 3]>> {
    let mut faces = Vec::new();
    let mut covered = 0.0;
    for ring in omsi_cell_outlines(cell, holes)? {
        let flat: Vec<Vec2> = ring.iter().map(|p| p.as_vec2()).collect();
        let tris = omsi_triangles(&flat);
        if tris.len() != ring.len() - 2 {
            return None;
        }
        covered -= area(&ring);
        faces.extend(tris.iter().map(|t| t.map(|k| ring[k])));
    }
    ((covered - expected).abs() < 0.02).then_some(faces)
}
