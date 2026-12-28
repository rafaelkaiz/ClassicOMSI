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

#[test]
fn a_needle_of_a_hole_through_a_cell_is_given_up_at_once() {
    let ring = vec![
        DVec2::new(335.4289915216357, 168.23392030890545),
        DVec2::new(329.9716063545791, 170.19997728277917),
        DVec2::new(324.5287019728896, 172.2057750736626),
        DVec2::new(319.10056776584634, 174.25120703695393),
        DVec2::new(313.6874923374244, 176.33616442077323),
        DVec2::new(308.2897634909518, 178.46053637174737),
        DVec2::new(302.9076682138068, 180.62420994090166),
        DVec2::new(297.54149266215813, 182.8270700896669),
        DVec2::new(292.1915221457539, 185.068999695995),
        DVec2::new(286.8580411127482, 187.34987956058558),
        DVec2::new(281.54133313458055, 189.66958841322548),
        DVec2::new(276.24168089089744, 192.02800291923404),
        DVec2::new(275.59530672054416, 191.80336913720816),
        DVec2::new(207.52114509346643, 40.57432116353584),
        DVec2::new(274.42172308504064, 187.9781446837203),
        DVec2::new(279.75095366671076, 185.60656743076834),
        DVec2::new(285.0973351740697, 183.27391185458532),
        DVec2::new(290.4605833497833, 180.98030197820503),
        DVec2::new(295.8404130397482, 178.72585974867252),
        DVec2::new(301.2365382082519, 176.51070503056167),
        DVec2::new(306.6486719531804, 174.33495559959988),
        DVec2::new(312.0765265212742, 172.19872713640848),
        DVec2::new(317.51981332342575, 170.10213322035042),
        DVec2::new(322.9782429500233, 168.04528532349286),
        DVec2::new(328.4515251863397, 166.02829280467927),
        DVec2::new(333.939369027961, 164.05126290371504),
        DVec2::new(339.44148269625975, 162.11430073566794),
        DVec2::new(286.2459321078418, 9.230333765541218),
        DVec2::new(340.7461147254685, 165.86381207365412),
        DVec2::new(340.90056731486425, 166.30770868369882),
    ];
    let cell = [
        DVec2::new(295.0, 35.0),
        DVec2::new(300.0, 35.0),
        DVec2::new(300.0, 30.0),
        DVec2::new(295.0, 30.0),
    ];
    let started = std::time::Instant::now();
    assert!(omsi_cell_outlines(cell, &[ring]).is_none());
    assert!(started.elapsed().as_secs_f64() < 1.0);
}
