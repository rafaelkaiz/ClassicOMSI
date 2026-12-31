use super::*;

const BUS: PartBox = (DVec3::ZERO, 0.0, [2.5, 12.0, 3.0, 0.0, 0.0, 1.5]);

fn camera(position: DVec3, yaw: f32, pitch: f32) -> Camera {
    Camera {
        position,
        yaw,
        pitch,
        roll: 0.0,
        fov_deg: 50.0,
        near: 0.1,
        far: 1000.0,
    }
}

#[test]
fn a_flank_and_an_end_are_seen_from_a_corner_and_none_from_within() {
    let seen = planes_seen(DVec3::new(6.0, 10.0, 1.7), &[BUS]);
    assert_eq!(seen.len(), 2);
    assert!(seen[0].normal.abs_diff_eq(Vec3::X, 1e-5));
    assert!(seen[1].normal.abs_diff_eq(Vec3::Y, 1e-5));
    assert_eq!(planes_seen(DVec3::new(-6.0, 0.0, 1.7), &[BUS]).len(), 1);
    assert!(planes_seen(DVec3::new(0.0, 2.0, 1.7), &[BUS]).is_empty());
}

#[test]
fn a_turned_bus_turns_its_planes() {
    let bus = (DVec3::ZERO, 90.0, BUS.2);
    let seen = planes_seen(DVec3::new(10.0, 0.0, 1.7), &[bus]);
    assert_eq!(seen.len(), 1);
    assert!(seen[0].normal.abs_diff_eq(Vec3::X, 1e-5));
    assert!((seen[0].point.x - 5.5).abs() < 1e-5);
}

#[test]
fn the_mirrored_camera_sees_a_mirrored_point_where_the_camera_sees_the_pane() {
    let plane = Plane {
        point: DVec3::new(1.25, 0.0, 0.0),
        normal: Vec3::X,
        half: [6.0, 1.5],
        depth: 0.5,
        inside: None,
    };
    let eye = camera(DVec3::new(6.0, -3.0, 1.7), -70.0, 4.0);
    let there = mirrored(&eye, &plane);
    assert!((there.position.x + 3.5).abs() < 1e-6);
    let pane = Vec3::new(1.25, 0.0, 2.0);
    let a = eye.view_proj(1.6, DVec3::ZERO).project_point3(pane);
    let b = there.view_proj(1.6, DVec3::ZERO).project_point3(pane);
    assert!(
        (a.x + b.x).abs() < 1e-4 && (a.y - b.y).abs() < 1e-4,
        "{a} {b}"
    );
}

#[test]
fn what_lies_behind_the_pane_is_cut_off() {
    let plane = Vec4::new(1.0, 0.0, 0.0, -1.25);
    let eye = camera(DVec3::new(-3.5, 0.0, 1.7), 90.0, 0.0);
    let m = clipped(eye.view_proj(1.6, DVec3::ZERO), plane);
    let z = |x: f32| m.project_point3(Vec3::new(x, 0.3, 1.5)).z;
    assert!(z(0.0) > 1.0);
    assert!(z(1.3) <= 1.0 && z(1.3) > z(20.0) && z(20.0) > z(900.0));
    assert!(z(900.0) >= 0.0);
}

#[test]
fn the_levels_differ_in_size_and_never_exceed_the_window() {
    assert_eq!(picture_size(1, 2560, 1440), (640, 360));
    assert_eq!(picture_size(2, 2560, 1440), (1280, 720));
    assert_eq!(picture_size(3, 3840, 2160), (2560, 1440));
    assert_eq!(picture_size(3, 1920, 1080), (1920, 1080));
}

#[test]
fn the_nearest_buses_before_the_camera_mirror_measured_to_their_sides() {
    let eye = camera(DVec3::new(0.0, 0.0, 1.7), 0.0, 0.0);
    let at = |y: f64, length: f32| {
        let bb = [2.5, length, 3.0, 0.0, 0.0, 1.5];
        (1.0, vec![(DVec3::new(0.0, y, 0.0), 0.0, bb)])
    };
    let (long, short, behind, beyond) = (
        at(12.0, 18.0),
        at(11.0, 8.0),
        at(-8.0, 12.0),
        at(60.0, 12.0),
    );
    let found = mirroring_buses(&eye, [short, behind.clone(), long, beyond.clone()]);
    assert_eq!(
        found.iter().map(|b| b.1[0].2[1]).collect::<Vec<_>>(),
        [18.0, 8.0]
    );
    assert!(mirroring_buses(&eye, [behind, beyond]).is_empty());
}

#[test]
fn a_mirrored_picture_is_wider_than_the_window() {
    let wide = widened(60.0);
    assert!(wide > 64.0 && wide < 68.0, "{wide}");
}

#[test]
fn the_bus_the_camera_is_in_leaves_its_place_to_the_others() {
    let eye = camera(DVec3::new(0.0, 5.0, 2.0), 0.0, 0.0);
    let other = vec![(DVec3::new(0.0, 14.0, 0.0), 180.0, BUS.2)];
    let found = mirroring_buses(&eye, [(1.0, vec![BUS]), (0.6, other)]);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].0, 0.6);
    let seen = planes_seen(eye.position, &found[0].1);
    assert_eq!(seen.len(), 1);
    assert!(seen[0].normal.abs_diff_eq(-Vec3::Y, 1e-5));
}

#[test]
fn a_side_out_of_the_picture_is_not_drawn() {
    let at = DVec3::new(6.0, 10.0, 1.7);
    let seen = planes_seen(at, &[BUS]);
    let look = |yaw: f32| camera(at, yaw, 0.0).view_proj(1.6, at);
    assert!(seen.iter().all(|p| p.in_view(look(-135.0), at)));
    assert!(!seen[0].in_view(look(45.0), at) && !seen[1].in_view(look(45.0), at));
}

#[test]
fn the_mirroring_and_the_own_buses_go_without_the_fixed_picture() {
    let at = |y: f64| (DVec3::new(0.0, y, 0.0), 90.0, BUS.2);
    let lighting = Lighting {
        own_buses: vec![at(100.0)],
        mirroring_buses: vec![(0.6, vec![at(10.0)]), (1.0, vec![at(37.25)])],
        ..Default::default()
    };
    let (bodies, n) = bare_bodies(
        &lighting,
        &[(0, 1.0), (1, 1.0)],
        DVec3::ZERO,
        DVec3::new(0.0, 5.0, 0.0),
    );
    assert_eq!(n, 3);
    assert_eq!([bodies[1][3], bodies[3][3]], [1.0, 1.0]);
    assert!((bodies[5][3] - 0.5).abs() < 1e-3, "{}", bodies[5][3]);
    assert_eq!(bodies[2][..3], [0.0, 5.0, 1.5]);
    assert_eq!(bodies[3][..3], [1.5, 6.25, 1.75]);
}

#[test]
fn a_bus_seen_from_between_its_wall_and_its_mirrors_still_mirrors() {
    let wide = |x: f64, y: f64| -> PartBox {
        (DVec3::new(x, y, 0.0), 0.0, [3.3, 13.0, 3.0, 0.0, 0.0, 1.5])
    };
    let eye = camera(DVec3::new(1.5, -3.0, 1.7), 350.0, 0.0);
    assert!(point_in_vehicle_box(eye.position, &wide(0.0, 0.0)));
    let behind = |x: f64| (0.6, vec![wide(x, -11.0)]);
    let found = mirroring_buses(
        &eye,
        [behind(1.0), behind(5.0), (1.0, vec![wide(0.0, 0.0)])],
    );
    assert_eq!(found.iter().map(|b| b.0).collect::<Vec<_>>(), [1.0]);
}

#[test]
fn a_coupled_bus_mirrors_in_the_section_looked_at() {
    let bb = [2.5, 9.0, 3.0, 0.0, 0.0, 1.5];
    let bus = |turn: f64| -> [PartBox; 2] {
        [
            (DVec3::new(0.0, 5.0, 0.0), 0.0, bb),
            (DVec3::new(0.0, -5.0, 0.0), turn, bb),
        ]
    };
    let shown = |turn: f64, at: DVec3, yaw: f32| {
        let view = camera(at, yaw, 0.0).view_proj(1.6, at);
        sides_shown(at, view, &bus(turn))
    };
    let beside = DVec3::new(2.4, 0.5, 1.7);
    let ahead = shown(12.0, beside, 0.0);
    assert_eq!(ahead.len(), 1);
    assert!(ahead[0].normal.abs_diff_eq(Vec3::X, 1e-5));
    let away = DVec3::new(20.0, 0.0, 1.7);
    assert_eq!(shown(12.0, away, -90.0).len(), 2);
    assert_eq!(shown(0.0, away, -90.0).len(), 1);
}

fn flank(x: f64) -> Plane {
    Plane {
        point: DVec3::new(x, 0.0, 1.5),
        normal: Vec3::X,
        half: [6.0, 1.5],
        depth: 0.5,
        inside: None,
    }
}

#[test]
fn a_side_that_has_moved_on_keeps_its_picture_and_a_new_one_takes_a_free_one() {
    let (mut held, mut waiting) = ([None; PLANES], Vec::new());
    let side = |x: f64| (flank(x), Some(1.0));
    choose(&mut held, &mut waiting, &[side(0.0), side(-20.0)], 0.1);
    let sides = [side(-19.5), side(40.0), side(0.2)];
    let used = choose(&mut held, &mut waiting, &sides, 0.1);
    assert_eq!(used, [(0, 2), (1, 0), (2, 1)]);
    assert!(held.iter().flatten().all(|h| h.shown == 1.0));
}

#[test]
fn a_larger_side_relieves_a_smaller_one_gradually() {
    let (mut held, mut waiting) = ([None; PLANES], Vec::new());
    let sides = |fifth: f32| {
        [
            (0.0, 5.0),
            (10.0, 4.0),
            (20.0, 3.0),
            (30.0, 1.0),
            (40.0, fifth),
        ]
        .map(|(x, size)| (flank(x), Some(size)))
    };
    let shown = |held: &[Option<Held>; PLANES], x: f64| {
        let of = held.iter().flatten().find(|h| h.plane.point.x == x);
        of.map(|h| h.shown)
    };
    choose(&mut held, &mut waiting, &sides(0.5), 0.25);
    assert_eq!(waiting.len(), 1);
    choose(&mut held, &mut waiting, &sides(1.2), 0.25);
    assert_eq!((shown(&held, 30.0), shown(&held, 40.0)), (Some(1.0), None));
    let mut seen = Vec::new();
    for _ in 0..8 {
        choose(&mut held, &mut waiting, &sides(2.0), 0.25);
        seen.push((shown(&held, 30.0), shown(&held, 40.0)));
    }
    let going = [0.75, 0.5, 0.25].map(|s| (Some(s), None));
    let coming = [0.0, 0.25, 0.5, 0.75, 1.0].map(|s| (None, Some(s)));
    assert_eq!(seen, [&going[..], &coming[..]].concat());
}

#[test]
fn the_inside_of_the_own_bus_takes_its_pictures_at_once() {
    let (mut held, mut waiting) = ([None; PLANES], Vec::new());
    let street = [0.0, 10.0, 20.0, 30.0].map(|x| (flank(x), Some(1.0 + x as f32)));
    choose(&mut held, &mut waiting, &street, 0.1);
    let wall = Plane {
        inside: Some((0, 1)),
        ..flank(-3.0)
    };
    let sides = [&[(wall, None)][..], &street[..]].concat();
    let used = choose(&mut held, &mut waiting, &sides, 0.1);
    assert_eq!(used, [(0, 4), (1, 3), (2, 2), (3, 0)]);
    assert_eq!(held[3].map(|h| h.shown), Some(1.0));
    assert!(waiting[0].same_side(&flank(0.0)));
}

#[test]
fn the_third_nearest_bus_mirrors_where_its_front_is_before_the_camera() {
    let eye = camera(DVec3::new(0.0, 0.0, 1.7), 0.0, 0.0);
    let view = eye.view_proj(1.78, eye.position);
    let bus = |x: f64, y: f64, heading: f64| (1.0, vec![(DVec3::new(x, y, 0.0), heading, BUS.2)]);
    let all = [
        bus(-6.5, 8.0, 190.0),
        bus(0.5, 14.0, 180.0),
        bus(6.0, 7.0, 170.0),
    ];
    let near = mirroring_buses(&eye, all);
    assert_eq!(near[2].1[0].0.y, 14.0);
    let mut sides = Vec::new();
    for (_, sections) in &near {
        let shown = sides_shown(eye.position, view, sections);
        sides.extend(
            shown
                .into_iter()
                .map(|p| (p, Some(p.size_in(view, eye.position)))),
        );
    }
    let (mut held, mut waiting) = ([None; PLANES], Vec::new());
    choose(&mut held, &mut waiting, &sides, 0.1);
    let front = sides_shown(eye.position, view, &near[2].1)[0];
    assert!(front.normal.abs_diff_eq(-Vec3::Y, 1e-5));
    assert!(held.iter().flatten().any(|h| h.plane == front));
}

#[test]
fn the_bus_in_full_detail_stays_until_another_is_clearly_larger() {
    let (mut held, mut waiting) = ([None; PLANES], Vec::new());
    choose(
        &mut held,
        &mut waiting,
        &[(flank(0.0), Some(1.0)), (flank(9.0), Some(1.0))],
        0.1,
    );
    assert_eq!(finest(&mut held, &[(0, 0, 2.0), (1, 1, 1.0)]), Some(0));
    assert_eq!(finest(&mut held, &[(0, 0, 1.0), (1, 1, 1.2)]), Some(0));
    assert_eq!(finest(&mut held, &[(0, 0, 1.0), (1, 1, 1.4)]), Some(1));
    assert_eq!(finest(&mut held, &[(0, 0, 1.2), (1, 1, 1.0)]), Some(1));
}

#[test]
fn the_pictures_are_drawn_by_turns() {
    let side = |x: f64| Plane {
        point: DVec3::new(x, 0.0, 1.5),
        normal: Vec3::X,
        half: [6.0, 1.5],
        depth: 0.5,
        inside: None,
    };
    let eye = camera(DVec3::new(8.0, 0.0, 1.7), -90.0, 0.0);
    let keep = |plane: Plane, drawn: u64| {
        Some(Kept {
            plane,
            camera: eye,
            drawn,
            view_proj: Mat4::IDENTITY,
            origin: DVec3::ZERO,
        })
    };
    let kept = [keep(side(0.0), 9), keep(side(-20.0), 8), None, None];
    let used = [(0, side(0.0)), (1, side(-20.0))];
    assert_eq!(due(&kept, &used, &eye, 3, 10), [1]);
    assert_eq!(due(&kept, &used, &eye, 1, 10), [0usize; 0]);
    assert_eq!(due(&kept, &used, &eye, 1, 11), [1]);
    let with_new = [(0, side(0.0)), (2, side(40.0))];
    assert_eq!(due(&kept, &with_new, &eye, 3, 10), [2]);
    let turned = camera(eye.position, -80.0, 0.0);
    assert_eq!(due(&kept, &used, &turned, 1, 10), [0, 1]);
}

#[test]
fn a_kept_picture_follows_the_render_origin() {
    let eye = camera(DVec3::new(1000.0, 500.0, 2.0), 30.0, 0.0);
    let old = DVec3::new(900.0, 400.0, 0.0);
    let kept = Kept {
        plane: Plane {
            point: DVec3::ZERO,
            normal: Vec3::X,
            half: [1.0, 1.0],
            depth: 0.5,
            inside: None,
        },
        camera: eye,
        drawn: 1,
        view_proj: eye.view_proj(1.6, old),
        origin: old,
    };
    let new = DVec3::new(1100.0, 600.0, 0.0);
    let p = DVec3::new(1010.0, 520.0, 3.0);
    let at = |m: Mat4, o: DVec3| m.project_point3((p - o).as_vec3());
    let (a, b) = (
        at(kept.view_proj, old),
        at(kept.view_proj_from(new, &kept.plane), new),
    );
    assert!(a.abs_diff_eq(b, 1e-3), "{a} {b}");
}

#[test]
fn the_inside_of_a_bus_mirrors_in_its_walls_and_goes_along_with_it() {
    let matrix = |eye: &Camera| eye.view_proj(1.6, eye.position);
    let eye = camera(DVec3::new(-0.6, 4.0, 1.8), -45.0, 0.0);
    let seen = walls_round(eye.position, matrix(&eye), &[BUS]);
    let faces: Vec<_> = seen.iter().map(|p| p.inside).collect();
    assert_eq!(faces, [Some((0, 1)), Some((0, 2))]);
    assert!(seen[0].normal.abs_diff_eq(Vec3::X, 1e-5));
    let back = camera(DVec3::new(-0.6, -4.0, 1.8), 180.0, 0.0);
    let faces = |buses: &[PartBox]| -> Vec<_> {
        let seen = walls_round(back.position, matrix(&back), buses);
        seen.iter().filter_map(|p| p.inside).collect()
    };
    let trailer = (DVec3::new(0.0, -14.0, 0.0), 0.0, BUS.2);
    assert!(faces(&[BUS]).contains(&(0, 3)));
    let through = faces(&[BUS, trailer]);
    assert!(through.contains(&(1, 3)) && !through.contains(&(0, 3)));
    let away = camera(DVec3::new(6.0, 4.0, 1.8), -90.0, 0.0);
    assert!(walls_round(away.position, matrix(&away), &[BUS]).is_empty());

    let there = mirrored(&eye, &seen[0]);
    let kept = Kept {
        plane: seen[0],
        camera: eye,
        drawn: 1,
        view_proj: there.view_proj(1.6, DVec3::ZERO),
        origin: DVec3::ZERO,
    };
    let go = DVec3::new(300.0, 20.0, 1.0);
    let moved = walls_round(eye.position + go, matrix(&eye), &[(go, 0.0, BUS.2)]);
    assert!(kept.shows(&moved[0]));
    let at = |m: Mat4, p: DVec3| m.project_point3(p.as_vec3());
    let seat = DVec3::new(0.5, 6.0, 1.2);
    let origin = DVec3::new(300.0, 0.0, 0.0);
    let (a, b) = (
        at(kept.view_proj, seat),
        at(kept.view_proj_from(origin, &moved[0]), seat + go - origin),
    );
    assert!(a.abs_diff_eq(b, 1e-3), "{a} {b}");
}

#[test]
fn only_the_bus_its_driver_and_those_in_it_are_in_its_panes() {
    let mut inside = Inside {
        sections: vec![BUS],
        driver: vec![7],
        without_driver: false,
    };
    assert!(inside.holds(1, DVec3::ZERO, false));
    assert!(!inside.holds(1, DVec3::ZERO, true));
    assert!(inside.holds(7, DVec3::ZERO, true));
    assert!(inside.holds(2, DVec3::new(0.5, -3.0, 0.9), false));
    assert!(!inside.holds(2, DVec3::new(4.0, -3.0, 0.9), false));
    inside.without_driver = true;
    assert!(!inside.holds(7, DVec3::ZERO, true));
    assert!(!inside.holds(7, DVec3::new(0.5, 4.0, 0.9), false));
    assert!(inside.holds(2, DVec3::new(0.5, -3.0, 0.9), false));
}

#[test]
fn beside_the_joint_the_flanks_of_the_other_section_mirror_too() {
    let sections: [PartBox; 2] = [
        (DVec3::ZERO, 0.0, [2.5, 11.08, 2.6, 0.0, 0.0, 1.8]),
        (
            DVec3::new(0.0, -8.67, 0.0),
            0.0,
            [2.472, 6.4, 2.6, 0.0, 0.074, 1.8],
        ),
    ];
    let faces = |y: f64, yaw: f32| -> Vec<_> {
        let eye = camera(DVec3::new(0.0, y, 2.1), yaw, -8.0);
        let view_proj = eye.view_proj(1.6, eye.position);
        let seen = walls_round(eye.position, view_proj, &sections);
        seen.iter().filter_map(|p| p.inside).collect()
    };
    assert_eq!(faces(-5.4, 185.0), [(1, 3), (1, 0), (1, 1)]);
    assert_eq!(faces(-7.0, 185.0), [(1, 0), (1, 1), (1, 3)]);
    assert_eq!(faces(4.0, 0.0), [(0, 0), (0, 1), (0, 2)]);
}
