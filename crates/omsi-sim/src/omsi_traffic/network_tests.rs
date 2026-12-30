//! The network as Omsi.exe builds and links it (docs/OMSI_TRAFFIC.md §1.3 to §1.5).

use glam::DVec3;
use omsi_geometry::SplineCurve;
use omsi_map::MapRule;

use super::*;

pub(super) fn line(x: f64, y: f64, heading_deg: f64, length: f64) -> SplineCurve {
    SplineCurve {
        start: DVec3::new(x, y, 0.0),
        heading_deg,
        length,
        radius: 0.0,
        grad_start: 0.0,
        grad_end: 0.0,
        delta_h: None,
        cant_start: 0.0,
        cant_end: 0.0,
        skew_start: 0.0,
        skew_end: 0.0,
        tex_offset: 0.0,
        seed: 0,
        half_cant_width: 0.0,
    }
}

pub(super) fn object_path(x: f32, y: f32, heading_deg: f32, length: f32) -> ObjectPathSpec {
    ObjectPathSpec {
        typ: TYP_ROAD,
        pos: [x, y, 0.0],
        heading_deg,
        radius: 0.0,
        length,
        grad_start: 0.0,
        grad_end: 0.0,
        width: 3.0,
        reverse: 0,
        blinker: 0,
        switchdir: -1,
        crossingproblem: false,
        ampel: -1,
        delta_h: None,
        cant_start: 0.0,
        cant_end: 0.0,
    }
}

fn lane(offset_x: f32, reverse: u8) -> SplinePathSpec {
    SplinePathSpec {
        typ: TYP_ROAD,
        offset_x,
        offset_y: 0.0,
        width: 3.0,
        reverse,
    }
}

/// One object per path, all on one tile unless a tile is given.
fn objects(paths: &[ObjectPathSpec]) -> (Network, Vec<PathId>) {
    let mut net = Network::new();
    let tile = net.tile((0, 0));
    let ids = paths
        .iter()
        .enumerate()
        .map(|(i, p)| net.add_object(tile, i as i64, DVec3::ZERO, 0.0, &[*p], &[], None)[0])
        .collect();
    net.post_calc();
    (net, ids)
}

fn link(path: PathId, rev: bool) -> PathLink {
    PathLink { path, rev }
}

/// §1.4
#[test]
fn ends_within_20_cm_are_joined_end_to_start() {
    let (net, ids) = objects(&[
        object_path(0.0, 0.0, 0.0, 10.0),
        object_path(0.15, 10.0, 0.0, 10.0),
    ]);
    assert_eq!(net.path(ids[0]).unwrap().next, [link(ids[1], false)]);
    assert_eq!(net.path(ids[1]).unwrap().previous, [link(ids[0], false)]);
    assert!(net.path(ids[0]).unwrap().previous.is_empty());
}

/// §1.4
#[test]
fn ends_more_than_20_cm_apart_are_not_joined() {
    let (net, ids) = objects(&[
        object_path(0.0, 0.0, 0.0, 10.0),
        object_path(0.0, 10.25, 0.0, 10.0),
    ]);
    assert!(net.path(ids[0]).unwrap().next.is_empty());
    assert!(net.path(ids[1]).unwrap().previous.is_empty());
}

/// §1.4, §1.7
#[test]
fn ends_of_different_types_are_not_joined() {
    let mut foot = object_path(0.0, 10.0, 0.0, 10.0);
    foot.typ = TYP_FOOT;
    let (net, ids) = objects(&[object_path(0.0, 0.0, 0.0, 10.0), foot]);
    assert!(net.path(ids[0]).unwrap().next.is_empty());
}

/// §1.4
#[test]
fn ends_on_tiles_that_are_not_neighbours_are_not_joined() {
    for (coord, joined) in [((1, 1), true), ((2, 0), false)] {
        let mut net = Network::new();
        let (t0, t1) = (net.tile((0, 0)), net.tile(coord));
        let a = net.add_object(
            t0,
            1,
            DVec3::ZERO,
            0.0,
            &[object_path(0.0, 0.0, 0.0, 10.0)],
            &[],
            None,
        )[0];
        net.add_object(
            t1,
            2,
            DVec3::ZERO,
            0.0,
            &[object_path(0.0, 10.0, 0.0, 10.0)],
            &[],
            None,
        );
        net.post_calc();
        assert_eq!(!net.path(a).unwrap().next.is_empty(), joined, "{coord:?}");
    }
}

/// §1.4: ends pointing into their paths less than 66° apart are the branches of a fork.
#[test]
fn branches_leaving_one_point_are_not_joined_to_each_other() {
    let (net, ids) = objects(&[
        object_path(0.0, 0.0, 0.0, 10.0),
        object_path(0.0, 0.0, 30.0, 10.0),
    ]);
    assert!(net.path(ids[0]).unwrap().previous.is_empty());
    assert!(net.path(ids[1]).unwrap().previous.is_empty());
}

/// §1.4: any turn of up to 114° is a join.
#[test]
fn a_right_angle_turn_is_joined_and_a_hairpin_is_not() {
    let (net, ids) = objects(&[
        object_path(0.0, 0.0, 0.0, 10.0),
        object_path(0.0, 10.0, 90.0, 10.0),
        object_path(0.0, 10.0, 150.0, 10.0),
    ]);
    assert_eq!(net.path(ids[0]).unwrap().next, [link(ids[1], false)]);
}

/// §1.4: `nextrev`.
#[test]
fn paths_meeting_end_to_end_or_start_to_start_are_linked_reversed() {
    let (net, ids) = objects(&[
        object_path(0.0, 0.0, 0.0, 10.0),
        object_path(0.0, 20.0, 180.0, 10.0),
        object_path(0.0, 0.0, 180.0, 10.0),
    ]);
    assert_eq!(net.path(ids[0]).unwrap().next, [link(ids[1], true)]);
    assert_eq!(net.path(ids[1]).unwrap().next, [link(ids[0], true)]);
    assert_eq!(net.path(ids[0]).unwrap().previous, [link(ids[2], true)]);
    assert_eq!(net.path(ids[2]).unwrap().previous, [link(ids[0], true)]);
}

/// §1.3
#[test]
fn consecutive_spline_paths_of_one_type_and_direction_are_lane_neighbours() {
    let mut net = Network::new();
    let tile = net.tile((0, 0));
    let paths = [lane(-5.0, 1), lane(2.0, 0), lane(30.0, 0)];
    let ids = net.add_spline(tile, 7, line(0.0, 0.0, 0.0, 50.0), false, &paths, &[]);
    let seg = |i: usize| net.path(ids[i]).unwrap();
    assert_eq!((seg(0).next_l, seg(0).next_r), (None, None));
    assert_eq!((seg(1).next_l, seg(1).next_r), (None, Some(ids[2])));
    assert_eq!((seg(2).next_l, seg(2).next_r), (Some(ids[1]), None));
}

/// §1.3
#[test]
fn a_mirrored_spline_negates_the_offsets_and_swaps_the_directions() {
    let mut net = Network::new();
    let tile = net.tile((0, 0));
    let paths = [lane(2.0, 0), lane(-2.0, 1), lane(6.0, 2)];
    let ids = net.add_spline(tile, 7, line(0.0, 0.0, 0.0, 50.0), true, &paths, &[]);
    let got: Vec<(f32, u8)> = ids
        .iter()
        .map(|&i| {
            let s = net.path(i).unwrap();
            (s.offset_x, s.reverse)
        })
        .collect();
    assert_eq!(got, [(-2.0, 1), (2.0, 0), (-6.0, 2)]);
}

/// §1.4: right of way only exists inside objects.
#[test]
fn spline_paths_that_cross_are_no_crossings() {
    let mut net = Network::new();
    let tile = net.tile((0, 0));
    let a = net.add_spline(
        tile,
        1,
        line(0.0, -10.0, 0.0, 20.0),
        false,
        &[lane(0.0, 0)],
        &[],
    )[0];
    let b = net.add_spline(
        tile,
        2,
        line(-10.0, 0.0, 90.0, 20.0),
        false,
        &[lane(0.0, 0)],
        &[],
    )[0];
    net.post_calc();
    assert!(net.path(a).unwrap().crossings.is_empty());
    assert!(net.path(b).unwrap().crossings.is_empty());
}

fn one_object(paths: &[ObjectPathSpec]) -> (Network, Vec<PathId>) {
    let mut net = Network::new();
    let tile = net.tile((0, 0));
    let ids = net.add_object(tile, 1, DVec3::ZERO, 0.0, paths, &[], None);
    net.post_calc();
    (net, ids)
}

/// §1.4: the stretches as `CalcCrossing` leaves them for two paths crossing at right
/// angles in their middles.
#[test]
fn paths_of_one_object_whose_outlines_cut_are_crossings_of_each_other() {
    let (net, ids) = one_object(&[
        object_path(0.0, -10.0, 0.0, 20.0),
        object_path(-10.0, 0.0, 90.0, 20.0),
    ]);
    let (a, b) = (net.path(ids[0]).unwrap(), net.path(ids[1]).unwrap());
    assert_eq!(
        a.crossings,
        [PathCrossing {
            other: ids[1],
            parallel: false
        }]
    );
    assert_eq!(
        b.crossings,
        [PathCrossing {
            other: ids[0],
            parallel: false
        }]
    );
    let near = |got: f32, want: f32| (got - want).abs() < 1e-3;
    assert!(near(a.crossing_min, 0.0) && near(a.crossing_max, 20.0));
    assert!(near(b.crossing_min, 0.0) && near(b.crossing_max, 11.5));
}

/// §1.4
#[test]
fn a_path_without_crossings_has_an_empty_stretch() {
    let (net, ids) = one_object(&[
        object_path(0.0, 0.0, 0.0, 20.0),
        object_path(10.0, 0.0, 0.0, 20.0),
    ]);
    let a = net.path(ids[0]).unwrap();
    assert!(a.crossings.is_empty());
    assert_eq!((a.crossing_min, a.crossing_max), (20.0, 0.0));
}

/// §1.4
#[test]
fn paths_of_different_objects_are_no_crossings() {
    let (net, ids) = objects(&[
        object_path(0.0, -10.0, 0.0, 20.0),
        object_path(-10.0, 0.0, 90.0, 20.0),
    ]);
    assert!(net.path(ids[0]).unwrap().crossings.is_empty());
}

/// §1.4
#[test]
fn paths_linked_directly_are_no_crossings() {
    let (net, ids) = one_object(&[
        object_path(0.0, 0.0, 0.0, 10.0),
        object_path(0.0, 10.0, 80.0, 10.0),
    ]);
    assert_eq!(net.path(ids[0]).unwrap().next.len(), 1);
    assert!(net.path(ids[0]).unwrap().crossings.is_empty());
}

/// §1.4: two arms of a merge overlap where they end; all their headings are within 90°.
#[test]
fn the_arms_of_a_merge_are_parallel_crossings_and_parallel_paths() {
    let (net, ids) = one_object(&[
        object_path(0.0, 0.0, 0.0, 20.0),
        object_path(-3.4730, 0.3038, 10.0, 20.0),
        object_path(0.0, 20.0, 0.0, 10.0),
    ]);
    let a = net.path(ids[0]).unwrap();
    assert_eq!(
        a.crossings,
        [PathCrossing {
            other: ids[1],
            parallel: true
        }]
    );
    assert_eq!(a.parallel, [ids[1]]);
    assert_eq!(net.path(ids[1]).unwrap().parallel, [ids[0]]);
}

/// §1.4: only the first path of a pair is narrowed to 80 % of its width.
#[test]
fn the_earlier_path_of_a_pair_has_the_narrower_outline() {
    let through = object_path(0.0, -10.0, 0.0, 20.0);
    let stub = object_path(-10.0, 0.0, 90.0, 8.7);
    let (net, ids) = one_object(&[through, stub]);
    assert!(net.path(ids[0]).unwrap().crossings.is_empty());
    let (net, ids) = one_object(&[stub, through]);
    assert_eq!(net.path(ids[0]).unwrap().crossings.len(), 1);
}

/// §1.2, §1.6
#[test]
fn rules_and_object_path_marks_reach_the_segment() {
    let rule = |kind: &str, value: f64, kill: bool| MapRule {
        path_index: 1,
        kind: kind.into(),
        value,
        extra: 0.0,
        kill,
    };
    let mut marked = object_path(-10.0, 0.0, 90.0, 20.0);
    marked.crossingproblem = true;
    marked.blinker = 2;
    marked.ampel = 3;
    let mut net = Network::new();
    let tile = net.tile((0, 0));
    let rules = [
        rule("priority", 192.0, false),
        rule("speedlimit", 30.0, false),
    ];
    let paths = [object_path(0.0, -10.0, 0.0, 20.0), marked];
    let program = super::lights_tests::light_program(38.0, &[&[], &[], &[], &[]]);
    let ids = net.add_object(tile, 1, DVec3::ZERO, 0.0, &paths, &rules, Some(&program));
    let (a, b) = (net.path(ids[0]).unwrap(), net.path(ids[1]).unwrap());
    assert_eq!((a.rule.priority, b.rule.priority), (128, 192));
    assert_eq!(b.rule.speedlimit, Some(30.0));
    assert!(b.crossingproblem && b.blinker == 2 && !a.crossingproblem);
    assert_eq!((a.light, b.light.map(|l| l.index)), (None, Some(3)));
    assert_eq!(b.light.unwrap().approach_dist, Some(10.0));
    let killed = [rule("priority", 192.0, false), rule("priority", 0.0, true)];
    assert_eq!(PathRule::from_map(&killed, 1).priority, 128);
}

/// §1.3: the object's heading turns its paths clockwise about its place.
#[test]
fn an_object_path_is_laid_in_the_turned_object() {
    let mut net = Network::new();
    let tile = net.tile((0, 0));
    let pos = DVec3::new(100.0, 50.0, 2.0);
    let id = net.add_object(
        tile,
        1,
        pos,
        90.0,
        &[object_path(0.0, 5.0, 0.0, 10.0)],
        &[],
        None,
    )[0];
    let seg = net.path(id).unwrap();
    assert!((seg.centre(0.0) - DVec3::new(105.0, 50.0, 2.0)).length() < 1e-6);
    assert!((seg.centre(10.0) - DVec3::new(115.0, 50.0, 2.0)).length() < 1e-6);
}

/// §1.5
#[test]
fn a_body_over_the_crossing_stretch_is_on_the_crossing() {
    let (mut net, ids) = one_object(&[
        object_path(0.0, -10.0, 0.0, 20.0),
        object_path(-10.0, 0.0, 90.0, 20.0),
    ]);
    net.path_mut(ids[0]).unwrap().crossing_min = 8.5;
    net.path_mut(ids[0]).unwrap().crossing_max = 11.5;
    for (z, on) in [(6.0, false), (6.6, true), (13.4, true), (13.6, false)] {
        let mut body = PathInfo::new(ActorId(1), Driver::Random, ids[0], z);
        net.clear_occupancy();
        net.add_occupancy(&mut body);
        assert_eq!(body.on_crossing, on, "{z}");
    }
    let group = net.group(net.path(ids[0]).unwrap().group).unwrap();
    assert_eq!(group.occupancy.len(), 1);
    assert_eq!(
        (group.occupancy[0].xmin, group.occupancy[0].xmax),
        (-1.0, 1.0)
    );
}

/// §1.3
#[test]
fn an_unloaded_tile_takes_its_paths_and_their_links_away() {
    let mut net = Network::new();
    let (t0, t1) = (net.tile((0, 0)), net.tile((0, 1)));
    let a = net.add_object(
        t0,
        1,
        DVec3::ZERO,
        0.0,
        &[object_path(0.0, 0.0, 0.0, 10.0)],
        &[],
        None,
    )[0];
    let b = net.add_object(
        t1,
        2,
        DVec3::ZERO,
        0.0,
        &[object_path(0.0, 10.0, 0.0, 10.0)],
        &[],
        None,
    )[0];
    net.post_calc();
    assert_eq!(net.path(a).unwrap().next.len(), 1);
    net.unload_tile(t1);
    net.post_calc();
    assert!(net.path(b).is_none());
    assert!(net.path(a).unwrap().next.is_empty());
}

/// §2.1
#[test]
fn a_group_without_a_density_of_its_own_takes_the_one_its_default_names() {
    let own = |g: u16, d: f32| PathRule {
        density: vec![(g, d)],
        ..Default::default()
    };
    let none = PathRule::default();
    let defaults = [1, 1, 0, 2, 5];
    assert_eq!(none.density(0, &defaults), 1.0);
    assert_eq!(none.density(1, &defaults), 1.0);
    assert_eq!(none.density(2, &defaults), 0.0);
    assert_eq!(none.density(4, &defaults), 1.0);
    assert_eq!(none.density(7, &defaults), 1.0);
    assert_eq!(own(0, 0.4).density(1, &defaults), 0.4);
    assert_eq!(own(1, 0.3).density(3, &defaults), 0.3);
    assert_eq!(own(0, 0.4).density(3, &defaults), 0.4);
    assert_eq!(own(2, 0.7).density(2, &defaults), 0.7);
    assert_eq!(own(3, 0.0).density(3, &defaults), 0.0);
}

/// §1.3
#[test]
fn an_objects_paths_are_laid_on_its_height_field() {
    let mut paths = [
        object_path(0.0, 0.0, 0.0, 10.0),
        object_path(50.0, 0.0, 90.0, 10.0),
    ];
    let ground = |x: f32, y: f32| (x < 20.0).then_some((0.5 - 0.05 * x + 0.1 * y, -0.05, 0.1));
    deform_specs(&mut paths, &ground);
    let p = &paths[0];
    assert!((p.pos[2] - 0.5).abs() < 1e-6);
    assert!((p.grad_start - 0.1).abs() < 1e-6 && (p.grad_end - 0.1).abs() < 1e-6);
    assert!((p.cant_start - 0.05).abs() < 1e-6 && (p.cant_end - 0.05).abs() < 1e-6);
    assert!((p.delta_h.unwrap() - 1.0).abs() < 1e-5);
    assert_eq!(paths[1].pos[2], 0.0);
    assert_eq!(paths[1].delta_h, Some(0.0));
    assert_eq!((paths[1].grad_start, paths[1].cant_end), (0.0, 0.0));
    let mut net = Network::new();
    let tile = net.tile((0, 0));
    let ids = net.add_object(tile, 1, DVec3::new(0.0, 0.0, 30.0), 0.0, &paths, &[], None);
    let c = &net.path(ids[0]).unwrap().curve;
    assert!((c.offset_point(0.0, 0.0, 0.0).z - 30.5).abs() < 1e-6);
    assert!((c.offset_point(10.0, 0.0, 0.0).z - 31.5).abs() < 1e-5);
    assert!((c.offset_point(5.0, 1.0, 0.0).z - 30.95).abs() < 1e-3);
}

/// §1.3
#[test]
fn an_object_paths_gradients_are_rises_per_metre() {
    let mut up = object_path(0.0, 0.0, 0.0, 25.0);
    up.grad_end = 0.04;
    let (net, ids) = objects(&[up, object_path(0.0, 25.0, 0.0, 10.0)]);
    let c = &net.path(ids[0]).unwrap().curve;
    assert!((c.offset_point(25.0, 0.0, 0.0).z - 0.5).abs() < 1e-6);
    assert!((c.slope_at(25.0) - 0.04).abs() < 1e-9);
}

#[test]
fn a_wide_object_on_a_scaled_tile_meets_the_spline_of_the_tile_beyond() {
    let scale = (1.0009, 1.0009);
    let path = object_path(270.0, 300.0, 0.0, 10.0);
    let joined = |scaled: bool| {
        let mut net = Network::new();
        let (a, b) = (net.tile((0, 0)), net.tile((1, 1)));
        let s = if scaled { scale } else { (1.0, 1.0) };
        let o = net.add_object_scaled(a, 1, (DVec3::ZERO, 0.0, s), &[path], &[], None)[0];
        let start = (270.0 * scale.0, 310.0 * scale.1);
        let l = net.add_spline(
            b,
            2,
            line(start.0, start.1, 0.0, 20.0),
            false,
            &[lane(0.0, 0)],
            &[],
        )[0];
        net.post_calc();
        net.path(o).unwrap().next.iter().any(|n| n.path == l)
    };
    assert!(joined(true));
    assert!(!joined(false));
}

/// §1.2 (0x7b767e, 0x7b76da, 0x7a2208, 0x7a228b)
#[test]
fn a_path_2_of_an_object_file_keeps_its_cant() {
    let sco = omsi_scenery::SceneryObject::parse(&omsi_cfg::CfgFile::from_str(
        "x.sco",
        "[path]\n0\n0\n0\n0\n0\n20\n0\n0\n0\n3\n0\n0\n\
         [path_2]\n0\n0\n0\n0\n0\n20\n0\n0\n0\n3\n0\n0\n0\n0.05\n",
    ));
    let specs = object_specs(&sco);
    assert_eq!((specs[0].cant_start, specs[0].cant_end), (0.0, 0.0));
    assert_eq!((specs[1].cant_start, specs[1].cant_end), (0.0, 0.05));
    let (net, ids) = objects(&specs[1..]);
    let c = &net.path(ids[0]).unwrap().curve;
    assert!(c.offset_point(0.0, 1.0, 0.0).z.abs() < 1e-6);
    assert!((c.offset_point(20.0, 1.0, 0.0).z + 0.05).abs() < 1e-3);
}
