use crate::build_cut_terrain_mesh;
use crate::terrain_clip::{omsi_cell_faces, omsi_cell_outlines, omsi_triangles};
use glam::{DVec2, DVec3, Vec2};
use omsi_map::Terrain;

fn cell(lo: DVec2, hi: DVec2) -> [DVec2; 4] {
    [DVec2::new(lo.x, hi.y), hi, DVec2::new(hi.x, lo.y), lo]
}

fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<DVec2> {
    vec![
        DVec2::new(x0, y0),
        DVec2::new(x1, y0),
        DVec2::new(x1, y1),
        DVec2::new(x0, y1),
    ]
}

fn area(t: &[DVec2; 3]) -> f64 {
    (t[1] - t[0]).perp_dot(t[2] - t[0]).abs() / 2.0
}

#[test]
fn a_cell_no_hole_reaches_keeps_its_square() {
    let c = cell(DVec2::ZERO, DVec2::splat(5.0));
    let outlines = omsi_cell_outlines(c, &[rect(20.0, 20.0, 30.0, 30.0)]).unwrap();
    assert_eq!(outlines.len(), 1);
    assert_eq!(outlines[0].len(), 4);
}

#[test]
fn a_hole_over_half_a_cell_leaves_the_other_half() {
    let c = cell(DVec2::ZERO, DVec2::splat(5.0));
    let faces = omsi_cell_faces(c, &[rect(2.0, -1.0, 9.0, 9.0)], 10.0).unwrap();
    assert!((faces.iter().map(area).sum::<f64>() - 10.0).abs() < 1e-6);
    assert!(faces.iter().flatten().all(|p| p.x < 2.0 + 1e-6));
}

#[test]
fn a_hole_over_the_whole_cell_leaves_nothing() {
    let c = cell(DVec2::ZERO, DVec2::splat(5.0));
    let faces = omsi_cell_faces(c, &[rect(-1.0, -1.0, 9.0, 9.0)], 0.0).unwrap();
    assert!(faces.is_empty());
}

#[test]
fn a_hole_over_a_corner_leaves_a_six_sided_outline() {
    let c = cell(DVec2::ZERO, DVec2::splat(5.0));
    let outlines = omsi_cell_outlines(c, &[rect(3.0, 3.0, 9.0, 9.0)]).unwrap();
    assert_eq!(outlines.len(), 1);
    assert_eq!(outlines[0].len(), 6);
    let faces = omsi_cell_faces(c, &[rect(3.0, 3.0, 9.0, 9.0)], 21.0).unwrap();
    assert_eq!(faces.len(), 4);
}

#[test]
fn a_cut_that_does_not_cover_the_expected_area_is_refused() {
    let c = cell(DVec2::ZERO, DVec2::splat(5.0));
    assert!(omsi_cell_faces(c, &[rect(2.0, -1.0, 9.0, 9.0)], 12.0).is_none());
}

#[test]
fn an_outline_of_n_points_gives_n_less_two_triangles() {
    let pts = [
        Vec2::new(0.0, 5.0),
        Vec2::new(5.0, 5.0),
        Vec2::new(5.0, 2.0),
        Vec2::new(3.0, 0.0),
        Vec2::new(0.0, 0.0),
    ];
    let tris = omsi_triangles(&pts);
    assert_eq!(tris.len(), 3);
    let covered: f32 = tris
        .iter()
        .map(|t| {
            (pts[t[1]] - pts[t[0]])
                .perp_dot(pts[t[2]] - pts[t[0]])
                .abs()
                / 2.0
        })
        .sum();
    assert!((covered - 23.0).abs() < 1e-4);
}

#[test]
fn the_ground_of_a_tile_is_cut_along_the_rim_at_the_rims_height() {
    let t = Terrain {
        cells: 60,
        heights: vec![10.0; 61 * 61],
    };
    let rim: Vec<DVec3> = rect(101.0, 52.0, 137.0, 58.5)
        .into_iter()
        .map(|p| p.extend(9.5))
        .collect();
    let mesh = build_cut_terrain_mesh(&t, &[rim]);
    let size = omsi_map::tile_size();
    let mut covered = 0.0f64;
    for tri in mesh.indices.chunks(3) {
        let p = [0, 1, 2].map(|k| mesh.positions[tri[k] as usize]);
        let c = (p[0] + p[1] + p[2]) / 3.0;
        assert!(
            !(c.x > 101.0 && c.x < 137.0 && c.y > 52.0 && c.y < 58.5),
            "ground inside the hole at {c:?}"
        );
        covered += ((p[1] - p[0])
            .truncate()
            .perp_dot((p[2] - p[0]).truncate())
            .abs()
            / 2.0) as f64;
    }
    assert!(
        (covered - (size * size - 36.0 * 6.5)).abs() < 0.05,
        "{covered}"
    );
    let on_rim: Vec<_> = mesh.positions[61 * 61..].iter().collect();
    assert!(!on_rim.is_empty());
    assert!(on_rim.iter().all(|p| (p.z - 9.5).abs() < 1e-4));
}

#[test]
fn the_ground_of_a_tile_without_holes_is_the_plain_grid() {
    let t = Terrain {
        cells: 60,
        heights: vec![10.0; 61 * 61],
    };
    let mesh = build_cut_terrain_mesh(&t, &[]);
    assert_eq!(mesh.positions.len(), 61 * 61);
    assert_eq!(mesh.indices.len(), 60 * 60 * 6);
}
