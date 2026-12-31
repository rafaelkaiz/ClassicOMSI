//! Random traffic coming and going (docs/OMSI_TRAFFIC.md §2).

use omsi_map::MapRule;

use super::density::EMIT_NEVER;
use super::drive_tests::{car, fork, lane};
use super::network_tests::line;
use super::spawn::{GAP_SAME_PATH, START_INSET};
use super::*;

const TILE: f32 = 300.0;

/// A road running north through the tiles (0, 0), (0, 1), …, 300 m on each, with the
/// lanes (offset, reverse) given. Returns the lanes of every tile.
fn strip(tiles: i32, lanes: &[(f32, u8)], rules: &[MapRule]) -> (Network, Vec<Vec<PathId>>) {
    let mut net = Network::new();
    let specs: Vec<SplinePathSpec> = lanes
        .iter()
        .map(|(x, reverse)| SplinePathSpec {
            reverse: *reverse,
            ..lane(*x)
        })
        .collect();
    let ids = (0..tiles)
        .map(|k| {
            let tile = net.tile((0, k));
            let curve = line(0.0, (TILE * k as f32) as f64, 0.0, TILE as f64);
            net.add_spline(tile, k as i64 + 1, curve, false, &specs, rules)
        })
        .collect();
    net.post_calc();
    (net, ids)
}

fn one_list() -> AiList {
    AiList {
        all_veh: vec![VehicleParams::car()],
        groups: vec![AiGroup {
            ident: "cars".into(),
            types: vec![AiType {
                vehicle: 0,
                nonused_count: 1,
            }],
        }],
        random_group: 0,
    }
}

fn traffic(net: &Network, max_random: u32) -> Traffic {
    let settings = Settings {
        max_random,
        unsched_factor: 100.0,
        max_parked: 30,
    };
    let mut t = Traffic::new(settings, 11, vec![VehGroup::new(0)], one_list());
    t.network_changed(net);
    t
}

fn at(centre: (i32, i32), now: f64, frame: u32) -> Frame<'static> {
    Frame {
        centre,
        now,
        dt: 0.05,
        frame,
        mue: 1.0,
        users: &[],
    }
}

/// Whole frames of 50 ms from `now` on; `each` gets the traffic and the vehicles taken off.
fn run(
    t: &mut Traffic,
    net: &mut Network,
    rng: &mut DelphiRandom,
    main: &mut [MainBody],
    centre: (i32, i32),
    now: &mut f64,
    seconds: f64,
    mut each: impl FnMut(&Traffic, &Network, &[ActorId], f64),
) {
    for _ in 0..(seconds / 0.05) as u32 {
        let frame = (*now / 0.05).round() as u32;
        let gone = t.frame(net, rng, main, &at(centre, *now, frame), &|_| true);
        each(t, net, &gone, *now);
        *now += 0.05;
    }
}

fn unplaced(net: &Network, id: u32) -> Vehicle {
    let nowhere = PathId {
        tile: u32::MAX,
        path: u32::MAX,
    };
    let info = PathInfo::new(ActorId(id), Driver::Random, nowhere, 0.0);
    let mut v = Vehicle::new(info, VehicleParams::car(), net);
    v.lost = Some(Lost::Unplaced);
    v
}

fn density_rule(value: f64) -> MapRule {
    MapRule {
        path_index: 0,
        kind: "trafficdensity".into(),
        value,
        extra: 0.0,
        kill: false,
    }
}

/// §2.1
#[test]
fn the_factor_of_the_time_of_day_is_the_maps_curve_times_the_unsched_setting() {
    let mut d = TrafficDensities::new(vec![VehGroup::new(0)]);
    let settings = Settings {
        max_random: 100,
        unsched_factor: 50.0,
        max_parked: 0,
    };
    let road = [(0.0, 0.2), (12.0, 1.0)];
    d.set_time(
        &settings,
        &road,
        &[(0.0, 0.7)],
        (DayKind::Weekday, false),
        6.0,
    );
    assert!((d.act_road - 0.3).abs() < 1e-6, "{}", d.act_road);
    assert_eq!(d.act_passenger, 0.7);
    assert_eq!(d.groups[0].act_trafficdensity, d.act_road);
}

/// §2.1
#[test]
fn a_group_goes_by_its_curve_of_the_day_else_its_default_group_else_the_road() {
    let mut own = VehGroup::new(0);
    own.sunday = vec![(0.0, 0.4)];
    let mut copy = VehGroup::new(0);
    copy.default_density = 1;
    let mut d = TrafficDensities::new(vec![own, copy, VehGroup::new(0)]);
    let settings = Settings {
        max_random: 100,
        unsched_factor: 200.0,
        max_parked: 0,
    };
    d.set_time(
        &settings,
        &[(0.0, 1.0)],
        &[],
        (DayKind::Sunday, false),
        10.0,
    );
    let act: Vec<f32> = d.groups.iter().map(|g| g.act_trafficdensity).collect();
    assert_eq!(act, [0.8, 0.8, 2.0]);
    d.set_time(
        &settings,
        &[(0.0, 1.0)],
        &[],
        (DayKind::Saturday, false),
        10.0,
    );
    let act: Vec<f32> = d.groups.iter().map(|g| g.act_trafficdensity).collect();
    assert_eq!(act, [2.0, 2.0, 2.0]);
}

/// `extended_trafficdens.txt` (#2206), ClassicOMSI's own: no such file in OMSI 2.
#[test]
fn the_extended_density_goes_before_the_groups_curve_and_factor() {
    let (net, ids) = strip(1, &[(0.0, 0)], &[]);
    let p = ids[0][0];
    let mut group = VehGroup::new(0);
    group.weekday = vec![(0.0, 0.9)];
    group.density_factor = 0.1;
    group.extended = Some(0.4);
    let mut d = TrafficDensities::new(vec![group]);
    d.rebuild(&net);
    let settings = Settings {
        max_random: 100,
        unsched_factor: 50.0,
        max_parked: 0,
    };
    d.set_time(
        &settings,
        &[(0.0, 1.0)],
        &[],
        (DayKind::Weekday, false),
        10.0,
    );
    let carried = d.paths[&p].ai_dens[0];
    assert!((d.dens_now(p, 0) - carried * 0.2).abs() < 1e-6);
    d.groups[0].extended = None;
    d.set_time(
        &settings,
        &[(0.0, 1.0)],
        &[],
        (DayKind::Weekday, false),
        10.0,
    );
    assert!((d.dens_now(p, 0) - carried * 0.045).abs() < 1e-6);
}

/// §2.1 (0x7084f3..0x70863d)
#[test]
fn a_holiday_goes_by_the_sunday_curve_and_without_one_by_the_day_it_is() {
    let mut both = VehGroup::new(0);
    both.weekday = vec![(0.0, 0.3)];
    both.sunday = vec![(0.0, 0.1)];
    let mut workdays = VehGroup::new(0);
    workdays.weekday = vec![(0.0, 0.3)];
    let mut d = TrafficDensities::new(vec![both, workdays]);
    let settings = Settings {
        max_random: 100,
        unsched_factor: 100.0,
        max_parked: 0,
    };
    let mut on = |day, holiday| {
        d.set_time(&settings, &[(0.0, 1.0)], &[], (day, holiday), 10.0);
        [0, 1].map(|g| d.groups[g].act_trafficdensity)
    };
    assert_eq!(on(DayKind::Weekday, false), [0.3, 0.3]);
    assert_eq!(on(DayKind::Weekday, true), [0.1, 0.3]);
    assert_eq!(on(DayKind::Sunday, false), [0.1, 1.0]);
}

/// §2.1
#[test]
fn a_road_path_expects_one_vehicle_per_fifty_metres_times_its_rule_and_the_factors() {
    let (net, ids) = strip(1, &[(0.0, 0.0 as u8)], &[]);
    let mut t = traffic(&net, 10);
    assert_eq!(t.dens.ai_dens(&net, ids[0][0], 0), 6.0);
    t.dens.groups[0].act_trafficdensity = 0.5;
    t.dens.groups[0].density_factor = 0.5;
    assert_eq!(t.dens.dens_now(ids[0][0], 0), 1.5);
    let (net, ids) = strip(1, &[(0.0, 0)], &[density_rule(0.5)]);
    let t = traffic(&net, 10);
    assert_eq!(t.dens.ai_dens(&net, ids[0][0], 0), 3.0);
}

/// §2.1
#[test]
fn a_path_line_runs_on_through_single_links_and_ends_at_a_fork() {
    let f = fork();
    let t = traffic(&f.net, 10);
    let line = |p: PathId| t.dens.paths[&p].line;
    let after = |p: PathId| f.net.path(p).unwrap().next[0].path;
    assert_eq!(line(f.ahead), line(after(f.ahead)));
    assert_eq!(line(f.turn), line(after(f.turn)));
    assert_ne!(line(f.lead), line(f.ahead));
    assert_ne!(line(f.lead), line(f.turn));
    assert_ne!(line(f.ahead), line(f.turn));
    let l = t.dens.line_of(f.ahead).unwrap();
    assert!((l.length - 120.0).abs() < 1e-3);
    assert!((l.ai_dens[0] - 0.02 * 120.0).abs() < 1e-4);
}

/// §2.1
#[test]
fn bodies_count_on_their_path_and_its_line_and_the_relative_density_follows() {
    let (net, ids) = strip(3, &[(0.0, 0)], &[]);
    let mut t = traffic(&net, 10);
    t.vehicles.push(car(&net, 8, ids[0][0], 10.0));
    t.vehicles.push(car(&net, 9, ids[0][0], 50.0));
    t.count(&net, &[]);
    assert_eq!(t.dens.paths[&ids[0][0]].act, [2]);
    assert_eq!(t.dens.path_rel(ids[0][0], 0), 2.0 / 6.0);
    assert_eq!(t.dens.path_rel(ids[1][0], 0), 0.0);
    assert_eq!(t.dens.line_of(ids[2][0]).unwrap().act, [2]);
    assert_eq!(t.dens.line_rel(ids[2][0], 0), 2.0 / 18.0);
    t.dens.act_road = 0.5;
    t.count(&net, &[]);
    assert_eq!(t.dens.line_rel(ids[2][0], 0), 2.0 / 9.0);
}

/// §2.1
#[test]
fn a_body_also_counts_on_the_line_it_chose_at_the_fork_ahead() {
    let f = fork();
    let mut t = traffic(&f.net, 10);
    let mut v = car(&f.net, 8, f.lead, 10.0);
    v.info.forks[0] = Some((f.lead, 1));
    t.vehicles.push(v);
    t.count(&f.net, &[]);
    assert_eq!(t.dens.line_of(f.lead).unwrap().act, [1]);
    assert_eq!(t.dens.line_of(f.turn).unwrap().act, [1]);
    assert_eq!(t.dens.line_of(f.ahead).unwrap().act, [0]);
}

/// §3.8
#[test]
fn a_lane_change_takes_one_vehicle_from_the_old_line_to_the_new() {
    let (net, ids) = strip(1, &[(-1.75, 0), (1.75, 0)], &[]);
    let mut t = traffic(&net, 10);
    let (left, right) = (ids[0][0], ids[0][1]);
    t.vehicles.push(car(&net, 8, right, 10.0));
    t.count(&net, &[]);
    assert_eq!(t.dens.line_rel(left, 0), 0.0);
    t.dens.lane_changed(right, left, 0);
    assert_eq!(t.dens.line_rel(right, 0), 0.0);
    assert_eq!(t.dens.line_rel(left, 0), 1.0 / 6.0);
}

/// §2.2
#[test]
fn the_near_tiles_are_the_players_and_the_eight_round_it() {
    let mut net = Network::new();
    let tiles: Vec<u32> = [(0, 0), (0, 1), (1, 1), (0, 2), (2, 2), (-1, -1)]
        .iter()
        .map(|c| net.tile(*c))
        .collect();
    let mut near = NearTiles::default();
    near.update(&net, &TrafficDensities::default(), (0, 0), 11);
    let is: Vec<bool> = tiles.iter().map(|t| near.is_near(*t)).collect();
    assert_eq!(is, [true, true, true, false, false, true]);
}

/// §2.2
#[test]
fn a_tile_is_new_for_one_frame_and_the_density_sum_stands_only_then() {
    let (net, _) = strip(4, &[(0.0, 0)], &[]);
    let t = traffic(&net, 10);
    let mut near = NearTiles::default();
    near.update(&net, &t.dens, (0, 0), 11);
    assert!(near.is_new(0) && near.is_new(1) && !near.is_new(2));
    assert_eq!(near.ai_sum, [12.0]);
    assert!(near.new_exist);
    near.update(&net, &t.dens, (0, 0), 11);
    assert!(!near.is_new(0) && !near.is_new(1));
    assert_eq!(near.ai_sum, [0.0]);
    assert!(near.new_exist);
    near.update(&net, &t.dens, (0, 0), 11);
    assert!(!near.new_exist);
    near.update(&net, &t.dens, (0, 1), 11);
    assert!(near.is_new(2) && !near.is_new(1) && near.is_near(1));
    assert_eq!(near.ai_sum, [6.0]);
}

/// §2.2
#[test]
fn path_starts_are_where_a_road_comes_into_the_near_tiles() {
    let (net, ids) = strip(5, &[(1.75, 0), (-1.75, 1)], &[]);
    let t = traffic(&net, 10);
    let mut near = NearTiles::default();
    near.update(&net, &t.dens, (0, 2), 11);
    assert_eq!(near.starts[0], [ids[1][0], ids[3][1]]);
    assert!(near.starts[1].is_empty());
    near.update(&net, &t.dens, (0, 0), 11);
    assert_eq!(near.starts[0], [ids[0][0], ids[1][1]]);
}

/// §2.2
#[test]
fn a_tile_that_arrives_later_moves_the_path_starts_out_to_it() {
    let lanes = [(1.75, 0), (-1.75, 1)];
    let (mut net, mut ids) = strip(2, &lanes, &[]);
    let mut t = traffic(&net, 10);
    t.near.update(&net, &t.dens, (0, 1), 11);
    assert_eq!(t.near.starts[0], [ids[0][0], ids[1][1]]);
    let specs: Vec<SplinePathSpec> = lanes
        .iter()
        .map(|(x, reverse)| SplinePathSpec {
            reverse: *reverse,
            ..lane(*x)
        })
        .collect();
    let tile = net.tile((0, 2));
    let curve = line(0.0, (TILE * 2.0) as f64, 0.0, TILE as f64);
    ids.push(net.add_spline(tile, 3, curve, false, &specs, &[]));
    net.post_calc();
    t.network_changed(&net);
    assert_eq!(t.near.starts[0], [ids[0][0], ids[2][1]]);
}

/// §2.2
#[test]
fn a_two_way_path_at_the_edge_is_a_start_and_one_inside_is_not() {
    let (net, ids) = strip(5, &[(0.0, 2)], &[]);
    let t = traffic(&net, 10);
    let mut near = NearTiles::default();
    near.update(&net, &t.dens, (0, 2), 11);
    assert_eq!(near.starts[0], [ids[1][0], ids[3][0]]);
}

/// §2.2, §2.6
#[test]
fn on_maps_up_to_version_10_a_path_ruled_to_density_0_is_no_start() {
    let (net, ids) = strip(2, &[(0.0, 0)], &[density_rule(0.0)]);
    let t = traffic(&net, 10);
    let mut near = NearTiles::default();
    near.update(&net, &t.dens, (0, 0), 10);
    assert!(near.starts[0].is_empty());
    let mut near = NearTiles::default();
    near.update(&net, &t.dens, (0, 0), 11);
    assert_eq!(near.starts[0], [ids[0][0]]);
}

/// §2.3
#[test]
fn a_tile_turning_near_is_filled_at_random_points_with_about_its_share() {
    let (net, ids) = strip(3, &[(0.0, 0)], &[]);
    let mut t = traffic(&net, 1000);
    let mut rng = DelphiRandom::new(3);
    t.near.update(&net, &t.dens, (0, 1), 11);
    t.add_missing(&net, &mut rng, &[], 100.0);
    for tile in &ids {
        let zs: Vec<f32> = t
            .vehicles
            .iter()
            .filter(|v| v.info.path == tile[0])
            .map(|v| v.info.path_pos.z)
            .collect();
        assert!((3..=9).contains(&zs.len()), "{zs:?}");
        assert!(zs.iter().all(|z| (0.0..TILE).contains(z)));
        let spread =
            zs.iter().cloned().fold(0.0, f32::max) - zs.iter().cloned().fold(TILE, f32::min);
        assert!(spread > 50.0, "{zs:?}");
    }
    assert!(t.vehicles.iter().all(|v| !v.visible && v.info.uvg == 0));
    let filled = t.vehicles.len();
    t.near.update(&net, &t.dens, (0, 1), 11);
    t.add_missing(&net, &mut rng, &[], 100.0);
    assert_eq!(t.vehicles.len(), filled);
}

/// §2.3
#[test]
fn the_fill_has_the_density_as_its_mean() {
    let (net, _) = strip(1, &[(0.0, 0)], &[]);
    let mut rng = DelphiRandom::new(11);
    let mut total = 0;
    for _ in 0..400 {
        let mut t = traffic(&net, 1000);
        t.near.update(&net, &t.dens, (0, 0), 11);
        t.add_missing(&net, &mut rng, &[], 100.0);
        total += t.vehicles.len();
    }
    let mean = total as f32 / 400.0;
    assert!((mean - 6.0).abs() < 0.3, "{mean}");
}

/// §2.3
#[test]
fn junction_paths_are_not_filled() {
    let f = fork();
    assert!(!f.net.path(f.ahead).unwrap().crossings.is_empty());
    let mut rng = DelphiRandom::new(5);
    for _ in 0..50 {
        let mut t = traffic(&f.net, 1000);
        t.dens.groups[0].act_trafficdensity = 20.0;
        t.near.update(&f.net, &t.dens, (0, 0), 11);
        t.add_missing(&f.net, &mut rng, &[], 100.0);
        assert!(!t.vehicles.is_empty());
        assert!(
            t.vehicles
                .iter()
                .all(|v| v.info.path != f.ahead && v.info.path != f.turn)
        );
    }
}

/// §2.3
#[test]
fn the_emission_gap_is_uniform_with_a_mean_of_one_over_14_times_the_density_per_metre() {
    let (net, ids) = strip(1, &[(0.0, 0)], &[]);
    let mut t = traffic(&net, 10);
    let mut rng = DelphiRandom::new(1);
    let p = ids[0][0];
    let (mut sum, mut most) = (0.0f64, 0);
    for _ in 0..4000 {
        t.dens.set_emit_time(p, 0, TILE, 50_000, &mut rng);
        let gap = t.dens.paths[&p].next_emit[0] - 50_000;
        sum += gap as f64;
        most = most.max(gap);
    }
    let mean = sum / 4000.0;
    let expected = 1000.0 / (14.0 * 6.0 / 300.0);
    assert!((mean - expected).abs() < 0.04 * expected, "{mean}");
    assert!(most as f64 <= 2.0 * expected + 1.0 && most as f64 > 1.9 * expected);
    t.dens.groups[0].density_factor = 0.0;
    t.dens.set_emit_time(p, 0, TILE, 50_000, &mut rng);
    assert_eq!(t.dens.paths[&p].next_emit[0], EMIT_NEVER);
}

/// A traffic whose tiles are near but no longer new, with the start due to emit.
fn start_due(
    tiles: i32,
    lanes: &[(f32, u8)],
    centre: (i32, i32),
) -> (Network, Vec<Vec<PathId>>, Traffic) {
    let (net, ids) = strip(tiles, lanes, &[]);
    let mut t = traffic(&net, 1000);
    t.near.update(&net, &t.dens, centre, 11);
    t.near.update(&net, &t.dens, centre, 11);
    for start in t.near.starts[0].clone() {
        t.dens.paths.get_mut(&start).unwrap().next_emit[0] = 1;
    }
    (net, ids, t)
}

/// §2.3
#[test]
fn a_due_start_emits_one_vehicle_at_the_start_of_the_path_and_draws_its_next_time() {
    let (net, ids, mut t) = start_due(3, &[(0.0, 0)], (0, 1));
    let mut rng = DelphiRandom::new(1);
    t.add_missing(&net, &mut rng, &[], 100.0);
    assert_eq!(t.vehicles.len(), 1);
    let v = &t.vehicles[0];
    assert_eq!((v.info.path, v.info.path_pos.z), (ids[0][0], 0.0));
    assert_eq!(v.info.path_pos.x, 0.0);
    assert!(v.info.spurwechsel_auto && v.info.veh_type == Driver::Random);
    let next = t.dens.paths[&ids[0][0]].next_emit[0];
    assert!(next >= 100_000 && next < 100_000 + 7200, "{next}");
    t.add_missing(&net, &mut rng, &[], 100.0);
    assert_eq!(t.vehicles.len(), 1);
}

/// §2.3
#[test]
fn a_start_that_was_never_filled_or_while_the_timetable_thread_is_busy_emits_nothing() {
    let (net, _, mut t) = start_due(3, &[(0.0, 0)], (0, 1));
    let mut rng = DelphiRandom::new(1);
    t.scheduled_busy = true;
    t.add_missing(&net, &mut rng, &[], 100.0);
    assert!(t.vehicles.is_empty());
    t.scheduled_busy = false;
    for p in t.dens.paths.values_mut() {
        p.next_emit[0] = 0;
    }
    t.add_missing(&net, &mut rng, &[], 100.0);
    assert!(t.vehicles.is_empty());
}

/// §2.3
#[test]
fn a_start_waits_while_a_main_vehicle_is_within_ten_metres_plus_its_radius() {
    let (net, ids, mut t) = start_due(3, &[(0.0, 0)], (0, 1));
    let mut rng = DelphiRandom::new(1);
    let mut bus = PathInfo::new(ActorId(900), Driver::Player, ids[0][0], 12.0);
    bus.place(&net);
    let mut main = [MainBody {
        info: bus,
        visible: true,
    }];
    t.add_missing(&net, &mut rng, &main, 100.0);
    assert!(t.vehicles.is_empty());
    assert!(t.dens.paths[&ids[0][0]].next_emit[0] >= 100_000);
    t.dens.paths.get_mut(&ids[0][0]).unwrap().next_emit[0] = 1;
    main[0].visible = false;
    t.add_missing(&net, &mut rng, &main, 100.0);
    assert_eq!(t.vehicles.len(), 1);
    t.vehicles.clear();
    t.dens.paths.get_mut(&ids[0][0]).unwrap().next_emit[0] = 1;
    main[0].visible = true;
    main[0].info.path_pos.z = 12.5;
    main[0].info.place(&net);
    t.add_missing(&net, &mut rng, &main, 100.0);
    assert_eq!(t.vehicles.len(), 1);
}

/// §2.3
#[test]
fn a_start_waits_while_a_visible_random_vehicle_is_within_eight_metres_plus_its_radius_on_it() {
    let (net, ids, mut t) = start_due(3, &[(0.0, 0), (3.5, 0)], (0, 1));
    let mut rng = DelphiRandom::new(1);
    let (left, right) = (ids[0][0], ids[0][1]);
    t.dens.paths.get_mut(&right).unwrap().next_emit[0] = EMIT_NEVER;
    t.vehicles.push(car(&net, 8, left, 10.0));
    t.add_missing(&net, &mut rng, &[], 100.0);
    assert_eq!(t.vehicles.len(), 1);
    t.dens.paths.get_mut(&left).unwrap().next_emit[0] = 1;
    t.vehicles[0].info.path_pos.z = GAP_SAME_PATH + 2.3 + 0.1;
    t.add_missing(&net, &mut rng, &[], 100.0);
    assert_eq!(t.vehicles.len(), 2);
    t.vehicles.truncate(1);
    t.dens.paths.get_mut(&left).unwrap().next_emit[0] = 1;
    t.vehicles[0].info.path = right;
    t.vehicles[0].info.path_pos.z = 0.0;
    t.add_missing(&net, &mut rng, &[], 100.0);
    assert_eq!(t.vehicles.len(), 2);
}

/// §2.3
#[test]
fn the_cap_stops_the_fill_and_the_starts() {
    let (net, _) = strip(3, &[(0.0, 0)], &[]);
    let mut t = traffic(&net, 5);
    let mut rng = DelphiRandom::new(2);
    t.near.update(&net, &t.dens, (0, 1), 11);
    t.add_missing(&net, &mut rng, &[], 100.0);
    assert_eq!(t.vehicles.len(), 5);
    let (net, _, mut t) = start_due(3, &[(0.0, 0)], (0, 1));
    t.settings.max_random = 0;
    t.add_missing(&net, &mut rng, &[], 100.0);
    assert!(t.vehicles.is_empty());
}

/// §2.4
#[test]
fn a_vehicle_type_is_drawn_in_proportion_to_its_count_in_the_group() {
    let group = AiGroup {
        ident: "mix".into(),
        types: vec![
            AiType {
                vehicle: 4,
                nonused_count: 1,
            },
            AiType {
                vehicle: 7,
                nonused_count: 3,
            },
        ],
    };
    assert_eq!(group.nonused_count(), 4);
    let mut rng = DelphiRandom::new(9);
    let sevens = (0..4000)
        .filter(|_| group.random_veh(&mut rng) == Some(7))
        .count();
    assert!((2850..3150).contains(&sevens), "{sevens}");
    assert_eq!(AiGroup::default().random_veh(&mut rng), None);
}

/// §2.4
#[test]
fn every_vehicle_group_spawns_from_its_own_list() {
    let (net, _) = strip(1, &[(0.0, 0)], &[]);
    let mut lists = one_list();
    lists.all_veh.push(VehicleParams {
        ai_veh_type: 3,
        ..VehicleParams::car()
    });
    lists.groups.push(AiGroup {
        ident: "trucks".into(),
        types: vec![AiType {
            vehicle: 1,
            nonused_count: 2,
        }],
    });
    let settings = Settings {
        max_random: 1000,
        unsched_factor: 100.0,
        max_parked: 0,
    };
    let mut t = Traffic::new(
        settings,
        11,
        vec![VehGroup::new(0), VehGroup::new(1)],
        lists,
    );
    t.network_changed(&net);
    t.near.update(&net, &t.dens, (0, 0), 11);
    t.add_missing(&net, &mut DelphiRandom::new(4), &[], 100.0);
    assert!(t.vehicles.iter().any(|v| v.info.uvg == 0));
    assert!(t.vehicles.iter().any(|v| v.info.uvg == 1));
    for v in &t.vehicles {
        assert_eq!(v.model, v.info.uvg as usize);
        assert_eq!(v.info.ai_veh_type, 3 * v.info.uvg as u8);
    }
}

/// §2.6
#[test]
fn a_pathless_vehicle_is_put_one_metre_into_a_path_start_heading_its_way() {
    let (net, ids, mut t) = start_due(5, &[(1.75, 0), (-1.75, 1)], (0, 2));
    let mut rng = DelphiRandom::new(1);
    let (mut forward, mut against) = (0, 0);
    for k in 0..40 {
        let mut v = unplaced(&net, 100 + k);
        for l in &mut t.dens.lines {
            l.last_emit = 0;
        }
        assert!(set_new_path(
            &net,
            &mut t.dens,
            &t.near,
            &mut rng,
            &mut v,
            &[],
            100_000,
            11
        ));
        assert_eq!(v.lost, None);
        assert_eq!(v.info.veloc, 0.0);
        if v.info.path == ids[1][0] {
            assert_eq!((v.info.path_pos.z, v.info.reverse), (START_INSET, false));
            assert_eq!(v.info.path_pos.x, 1.75);
            forward += 1;
        } else {
            assert_eq!(v.info.path, ids[3][1]);
            assert_eq!(
                (v.info.path_pos.z, v.info.reverse),
                (TILE - START_INSET, true)
            );
            assert!((v.pose.heading - std::f64::consts::PI).abs() < 1e-9);
            against += 1;
        }
        t.dens.clear_counts();
    }
    assert!(forward > 8 && against > 8, "{forward} {against}");
}

/// §2.6
#[test]
fn a_line_that_carries_its_share_or_emitted_too_recently_takes_no_vehicle() {
    let (net, ids, mut t) = start_due(3, &[(0.0, 0)], (0, 1));
    let mut rng = DelphiRandom::new(1);
    let mut v = unplaced(&net, 100);
    assert!(set_new_path(
        &net,
        &mut t.dens,
        &t.near,
        &mut rng,
        &mut v,
        &[],
        100_000,
        11
    ));
    assert_eq!(t.dens.line_of(ids[0][0]).unwrap().act, [1]);
    let gap = (1000.0f32 * 900.0 / (14.0 * 6.0)).round() as u32;
    let mut w = unplaced(&net, 101);
    assert!(!set_new_path(
        &net,
        &mut t.dens,
        &t.near,
        &mut rng,
        &mut w,
        &[],
        100_000 + gap - 1,
        11
    ));
    assert_eq!(w.lost, Some(Lost::Unplaced));
    assert!(set_new_path(
        &net,
        &mut t.dens,
        &t.near,
        &mut rng,
        &mut w,
        &[],
        100_000 + gap,
        11
    ));
    let mut x = unplaced(&net, 102);
    let line = t.dens.paths[&ids[0][0]].line as usize;
    t.dens.lines[line].act[0] = 6;
    assert!(!set_new_path(
        &net,
        &mut t.dens,
        &t.near,
        &mut rng,
        &mut x,
        &[],
        900_000,
        11
    ));
    t.dens.lines[line].act[0] = 5;
    assert!(set_new_path(
        &net,
        &mut t.dens,
        &t.near,
        &mut rng,
        &mut x,
        &[],
        900_000,
        11
    ));
}

/// §2.6
#[test]
fn the_new_path_is_given_up_when_a_visible_vehicle_is_within_its_radius_plus_twice_the_new_ones() {
    let (net, ids, mut t) = start_due(3, &[(0.0, 0)], (0, 1));
    let mut rng = DelphiRandom::new(1);
    let mut other = PathInfo::new(ActorId(900), Driver::Timetable, ids[0][0], 7.5);
    other.place(&net);
    let mut bodies = [MainBody {
        info: other,
        visible: true,
    }];
    let mut v = unplaced(&net, 100);
    assert!(!set_new_path(
        &net,
        &mut t.dens,
        &t.near,
        &mut rng,
        &mut v,
        &bodies,
        100_000,
        11
    ));
    assert_eq!(v.lost, Some(Lost::Unplaced));
    assert_eq!(t.dens.line_of(ids[0][0]).unwrap().act, [1]);
    bodies[0].visible = false;
    assert!(set_new_path(
        &net,
        &mut t.dens,
        &t.near,
        &mut rng,
        &mut v,
        &bodies,
        200_000,
        11
    ));
    bodies[0].visible = true;
    bodies[0].info.path_pos.z = 8.0;
    bodies[0].info.place(&net);
    let mut w = unplaced(&net, 101);
    assert!(set_new_path(
        &net,
        &mut t.dens,
        &t.near,
        &mut rng,
        &mut w,
        &bodies,
        300_000,
        11
    ));
}

/// §2.6
#[test]
fn a_vehicle_the_paths_rule_shuts_out_gets_no_path() {
    let mut rule = density_rule(1.0);
    rule.kind = "no_cars".into();
    let (net, _) = strip(3, &[(0.0, 0)], &[rule]);
    let mut t = traffic(&net, 10);
    t.near.update(&net, &t.dens, (0, 1), 11);
    t.near.update(&net, &t.dens, (0, 1), 11);
    let mut v = unplaced(&net, 100);
    let mut rng = DelphiRandom::new(1);
    assert!(!set_new_path(
        &net,
        &mut t.dens,
        &t.near,
        &mut rng,
        &mut v,
        &[],
        100_000,
        11
    ));
}

/// §2.6
#[test]
fn in_the_frame_tiles_turn_near_the_path_is_drawn_among_them_by_density() {
    let (net, ids) = strip(4, &[(0.0, 0)], &[density_rule(2.0)]);
    let mut t = traffic(&net, 10);
    t.near.update(&net, &t.dens, (0, 0), 11);
    t.near.update(&net, &t.dens, (0, 1), 11);
    assert_eq!(t.near.ai_sum, [12.0]);
    let new = ids[2][0];
    assert_eq!(t.near.draw(&net, &t.dens, 0, 0, 3.0, 11), Some(new));
    let mut v = unplaced(&net, 100);
    let mut rng = DelphiRandom::new(1);
    assert!(set_new_path(
        &net,
        &mut t.dens,
        &t.near,
        &mut rng,
        &mut v,
        &[],
        100_000,
        11
    ));
    assert_eq!((v.info.path, v.info.path_pos.z), (new, 0.0));
    let (net, ids) = strip(3, &[(0.0, 0), (3.5, 0), (7.0, 0)], &[]);
    let mut t = traffic(&net, 10);
    t.near.update(&net, &t.dens, (0, 5), 11);
    t.near.update(&net, &t.dens, (0, 3), 11);
    let lanes = &ids[2];
    let pick = |r: f32| t.near.draw(&net, &t.dens, 0, 0, r, 11);
    assert_eq!(pick(0.0), Some(lanes[0]));
    assert_eq!(pick(5.9), Some(lanes[0]));
    assert_eq!(pick(6.0), Some(lanes[1]));
    assert_eq!(pick(17.9), Some(lanes[2]));
    assert_eq!(pick(99.0), Some(lanes[2]));
    assert_eq!(t.near.draw(&net, &t.dens, 1, 0, 1.0, 11), None);
}

/// §2.3, §2.6
#[test]
fn a_car_spawned_on_a_lane_against_its_direction_is_moved_to_a_path_start_or_removed() {
    let (mut net, ids, mut t) = start_due(5, &[(1.75, 0), (-1.75, 1)], (0, 2));
    for p in t.dens.paths.values_mut() {
        p.next_emit[0] = EMIT_NEVER;
    }
    let mut rng = DelphiRandom::new(6);
    assert!(t.place(&net, &mut rng, &[], ids[2][1], 0, true));
    assert!(!t.vehicles[0].info.reverse);
    let gone = t.frame(
        &mut net,
        &mut rng,
        &mut [],
        &at((0, 2), 100.0, 2000),
        &|_| true,
    );
    assert!(gone.is_empty());
    let v = &t.vehicles[0];
    assert!(t.near.starts[0].contains(&v.info.path));
    assert_eq!(v.info.reverse, v.info.path == ids[3][1]);
    assert!(t.place(&net, &mut rng, &[], ids[2][1], 0, true));
    let second = t.vehicles[1].info.id;
    let gone = t.frame(
        &mut net,
        &mut rng,
        &mut [],
        &at((0, 2), 100.05, 2001),
        &|_| true,
    );
    let moved = t.vehicles.iter().find(|v| v.info.id == second);
    match moved {
        Some(v) => assert!(t.near.starts[0].contains(&v.info.path)),
        None => assert_eq!(gone, [second]),
    }
}

/// §2.5
#[test]
fn a_car_reaching_the_end_of_the_network_is_removed_that_step() {
    let (mut net, ids) = strip(1, &[(0.0, 0)], &[]);
    let mut t = traffic(&net, 1);
    let mut v = car(&net, 8, ids[0][0], 290.0);
    v.info.veloc = 10.0;
    t.vehicles.push(v);
    let mut rng = DelphiRandom::new(1);
    let (mut now, mut last_z, mut removed) = (100.0, 0.0f32, None);
    run(
        &mut t,
        &mut net,
        &mut rng,
        &mut [],
        (0, 0),
        &mut now,
        5.0,
        |t, _, gone, now| {
            if let Some(v) = t.vehicles.first() {
                last_z = v.info.path_pos.z;
            }
            if gone == [ActorId(8)] && removed.is_none() {
                removed = Some(now);
            }
        },
    );
    assert!(removed.is_some());
    assert!(last_z <= TILE && last_z > TILE - 2.0, "{last_z}");
    assert!(t.vehicles.is_empty());
    assert!(net.held_by(ActorId(8)).is_empty());
}

/// §2.5
#[test]
fn a_car_on_a_path_off_the_near_tiles_is_removed() {
    let (mut net, ids) = strip(5, &[(0.0, 0)], &[]);
    let mut t = traffic(&net, 1);
    let mut v = car(&net, 8, ids[3][0], 290.0);
    v.info.veloc = 10.0;
    t.vehicles.push(v);
    let mut rng = DelphiRandom::new(1);
    let (mut now, mut seen_outside, mut frames) = (100.0, 0, 0);
    run(
        &mut t,
        &mut net,
        &mut rng,
        &mut [],
        (0, 2),
        &mut now,
        5.0,
        |t, _, gone, _| {
            if let Some(v) = t.vehicles.first() {
                frames += 1;
                seen_outside += (v.info.path == ids[4][0]) as u32;
            }
            assert!(gone.is_empty() || gone == [ActorId(8)]);
        },
    );
    assert!(t.vehicles.is_empty());
    assert_eq!(seen_outside, 1);
    assert!(frames > 5);
}

/// §2.5
#[test]
fn a_timetable_or_rail_vehicle_is_not_the_random_traffics_to_remove() {
    let (mut net, ids) = strip(5, &[(0.0, 0)], &[]);
    let mut t = traffic(&net, 1);
    let mut v = car(&net, 8, ids[4][0], 100.0);
    v.info.railroad = true;
    v.mode = PaiMode::Off;
    t.vehicles.push(v);
    let mut rng = DelphiRandom::new(1);
    let mut now = 100.0;
    run(
        &mut t,
        &mut net,
        &mut rng,
        &mut [],
        (0, 2),
        &mut now,
        1.0,
        |_, _, _, _| {},
    );
    assert_eq!(t.vehicles.len(), 1);
}

/// §2.5
#[test]
fn a_car_on_a_tile_being_unloaded_goes_with_it() {
    let (mut net, ids) = strip(3, &[(0.0, 0)], &[]);
    let mut t = traffic(&net, 2);
    t.vehicles.push(car(&net, 8, ids[0][0], 100.0));
    t.vehicles.push(car(&net, 9, ids[1][0], 100.0));
    t.tile_unloading(&mut net, ids[0][0].tile);
    net.unload_tile(ids[0][0].tile);
    net.post_calc();
    t.network_changed(&net);
    assert_eq!(t.vehicles[0].lost, Some(Lost::TileUnloaded));
    assert_eq!(t.kill(&mut net), [ActorId(8)]);
    assert_eq!(t.vehicles.len(), 1);
    assert!(!t.dens.paths.contains_key(&ids[0][0]));
}

/// §2.5
#[test]
fn a_car_standing_200_s_is_removed_and_stops_reserving_at_100_s() {
    let (mut net, ids) = strip(2, &[(0.0, 0)], &[]);
    let mut t = traffic(&net, 1);
    t.dens.act_road = 0.2;
    t.vehicles.push(car(&net, 8, ids[0][0], 250.0));
    let mut bus = PathInfo::new(ActorId(900), Driver::Player, ids[1][0], 5.0);
    bus.place(&net);
    let mut main = [MainBody {
        info: bus,
        visible: true,
    }];
    let mut rng = DelphiRandom::new(1);
    let (mut now, mut removed) = (0.0, None);
    let (mut stood_since, mut held_early, mut held_late) = (None, false, false);
    run(
        &mut t,
        &mut net,
        &mut rng,
        &mut main,
        (0, 0),
        &mut now,
        240.0,
        |t, net, gone, now| {
            if !gone.is_empty() {
                removed = Some(now);
            }
            let Some(v) = t.vehicles.first() else {
                return;
            };
            if v.stop && stood_since.is_none() {
                stood_since = Some(now);
            }
            let Some(since) = stood_since else {
                return;
            };
            let held = ids
                .iter()
                .any(|p| net.reservation(ActorId(8), p[0]).is_some());
            held_early |= held && now - since > 80.0 && now - since < 99.0;
            held_late |= held && now - since > 101.0;
        },
    );
    let stood = removed.unwrap() - stood_since.unwrap();
    assert!((stood - 200.0).abs() < 0.2, "{stood}");
    assert!(held_early && !held_late);
}

/// §2.3, §2.5
#[test]
fn cars_enter_at_a_path_start_at_about_the_expected_rate_and_never_inside_the_gap() {
    let (mut net, ids) = strip(5, &[(0.0, 0)], &[]);
    let mut t = traffic(&net, 1000);
    let mut rng = DelphiRandom::new(7);
    let start = ids[1][0];
    let (mut now, mut emitted, mut most) = (100.0f64, 0, 0);
    for k in 0..2400u32 {
        t.near.update(&net, &t.dens, (0, 2), 11);
        t.count(&net, &[]);
        let first_new = t.next_id;
        t.add_missing(&net, &mut rng, &[], now);
        if k > 0 {
            for v in t.vehicles.iter().filter(|v| v.info.id.0 >= first_new) {
                assert_eq!((v.info.path, v.info.path_pos.z), (start, 0.0));
                emitted += 1;
                for o in t.vehicles.iter().filter(|o| o.info.id.0 < first_new) {
                    let near =
                        o.info.path == start && o.info.path_pos.z < GAP_SAME_PATH + o.info.radius;
                    assert!(!(near && o.visible), "{}", o.info.path_pos.z);
                }
            }
        }
        t.step(&mut net, &mut rng, &mut [], &at((0, 2), now, k), &|_| true);
        t.kill(&mut net);
        most = most.max(t.vehicles.len());
        now += 0.05;
    }
    assert!((20..=40).contains(&emitted), "{emitted}");
    assert!(most < 60, "{most}");
}

/// §2.3
#[test]
fn the_cap_holds_while_traffic_comes_and_goes() {
    let (mut net, _) = strip(5, &[(0.0, 0), (3.5, 0)], &[]);
    let mut t = traffic(&net, 12);
    let mut rng = DelphiRandom::new(8);
    let (mut now, mut most, mut left) = (100.0, 0, 0);
    run(
        &mut t,
        &mut net,
        &mut rng,
        &mut [],
        (0, 2),
        &mut now,
        120.0,
        |t, _, gone, _| {
            most = most.max(t.vehicles.len());
            left += gone.len();
        },
    );
    assert_eq!(most, 12);
    assert!(left > 12, "{left}");
}

/// §2.2, §2.3, §2.5
#[test]
fn when_the_player_moves_on_a_tile_the_new_one_is_filled_and_the_one_left_behind_emptied() {
    let (mut net, ids) = strip(6, &[(0.0, 0)], &[]);
    let mut t = traffic(&net, 1000);
    for g in &mut t.dens.groups {
        g.act_trafficdensity = 0.5;
    }
    let mut rng = DelphiRandom::new(12);
    let mut now = 100.0;
    run(
        &mut t,
        &mut net,
        &mut rng,
        &mut [],
        (0, 2),
        &mut now,
        2.0,
        |_, _, _, _| {},
    );
    let on = |t: &Traffic, k: usize| {
        t.vehicles
            .iter()
            .filter(|v| v.info.path == ids[k][0])
            .count()
    };
    assert_eq!(on(&t, 4) + on(&t, 5) + on(&t, 0), 0);
    assert!(on(&t, 1) > 0);
    let before = t.next_id;
    let gone = t.frame(&mut net, &mut rng, &mut [], &at((0, 3), now, 5000), &|_| {
        true
    });
    let fresh: Vec<&Vehicle> = t
        .vehicles
        .iter()
        .filter(|v| v.info.id.0 >= before)
        .collect();
    assert!((1..=5).contains(&fresh.len()), "{}", fresh.len());
    assert!(fresh.iter().all(|v| v.info.path == ids[4][0]));
    assert!(!gone.is_empty());
    assert_eq!(on(&t, 1), 0);
}

/// §2.6
#[test]
fn before_version_11_every_car_is_made_at_load_and_put_on_path_starts_never_removed() {
    let (mut net, _) = strip(3, &[(0.0, 0)], &[]);
    let mut t = traffic(&net, 6);
    t.map_version = 10;
    let mut rng = DelphiRandom::new(3);
    t.fill_old_map(&net, &mut rng);
    assert_eq!(t.vehicles.len(), 6);
    assert!(t.vehicles.iter().all(|v| v.lost == Some(Lost::Unplaced)));
    let (mut now, mut on_road) = (100.0, 0);
    run(
        &mut t,
        &mut net,
        &mut rng,
        &mut [],
        (0, 1),
        &mut now,
        120.0,
        |t, _, gone, _| {
            assert!(gone.is_empty());
            on_road = on_road.max(t.vehicles.iter().filter(|v| v.lost.is_none()).count());
        },
    );
    assert_eq!(t.vehicles.len(), 6);
    assert!(on_road >= 4, "{on_road}");
}

/// §2.7
#[test]
fn a_parking_spot_gets_a_car_with_the_parked_setting_as_its_chance() {
    let mut rng = DelphiRandom::new(1);
    let mut settings = Settings {
        max_random: 0,
        unsched_factor: 100.0,
        max_parked: 30,
    };
    let filled = parked_spots(&mut rng, 10_000, &settings);
    let n = filled.iter().filter(|f| **f).count();
    assert!((2800..3200).contains(&n), "{n}");
    settings.max_parked = 0;
    assert!(parked_spots(&mut rng, 100, &settings).iter().all(|f| !f));
    settings.max_parked = 100;
    assert!(parked_spots(&mut rng, 100, &settings).iter().all(|f| *f));
}

/// A network host keeps traffic round its clients too.
#[test]
fn the_tiles_round_every_player_are_near() {
    let (net, _) = strip(8, &[(3.0, 0)], &[]);
    let mut near = NearTiles::default();
    near.update(&net, &TrafficDensities::default(), (0, 0), 11);
    let count = |near: &NearTiles| (0..8).filter(|t| near.is_near(*t)).count();
    assert_eq!(count(&near), 2);
    near.set_others(vec![(0, 6), (0, 6)]);
    near.update(&net, &TrafficDensities::default(), (0, 0), 11);
    assert_eq!(count(&near), 5);
    assert!(near.is_near(5) && near.is_near(7) && !near.is_near(3));
    assert!(near.is_new(6) && !near.is_new(0));
    near.set_others(Vec::new());
    near.update(&net, &TrafficDensities::default(), (0, 0), 11);
    assert_eq!(count(&near), 2);
}

/// §2.2: a tile read again while the player stands still is a new near tile, so its
/// paths get their emission times again.
#[test]
fn a_near_tile_that_is_unloaded_and_comes_back_is_new_again() {
    let (mut net, _) = strip(3, &[(0.0, 0)], &[]);
    let t = traffic(&net, 10);
    let mut near = NearTiles::default();
    near.update(&net, &t.dens, (0, 0), 11);
    near.update(&net, &t.dens, (0, 0), 11);
    assert!(near.is_near(1) && !near.is_new(1));
    net.unload_tile(1);
    net.post_calc();
    near.update(&net, &t.dens, (0, 0), 11);
    assert!(!near.is_near(1));
    let tile = net.tile((0, 1));
    net.add_spline(
        tile,
        2,
        line(0.0, TILE as f64, 0.0, TILE as f64),
        false,
        &[lane(0.0)],
        &[],
    );
    net.post_calc();
    near.update(&net, &t.dens, (0, 0), 11);
    assert!(near.is_near(1) && near.is_new(1));
}

#[test]
fn two_players_far_apart_have_half_the_cap_each() {
    let (net, ids) = strip(8, &[(0.0, 0)], &[]);
    let mut t = traffic(&net, 6);
    let mut rng = DelphiRandom::new(2);
    t.near.set_others(vec![(0, 6)]);
    t.near.update(&net, &t.dens, (0, 0), 11);
    let on = |t: &Traffic, tile: u32| {
        t.vehicles
            .iter()
            .filter(|v| v.info.path.tile.abs_diff(tile) <= 1)
            .count()
    };
    for _ in 0..40 {
        t.place(&net, &mut rng, &[], ids[0][0], 0, true);
    }
    assert_eq!(on(&t, 0), 3);
    for _ in 0..40 {
        t.place(&net, &mut rng, &[], ids[6][0], 0, true);
    }
    assert_eq!((on(&t, 0), on(&t, 6)), (3, 3));
    t.near.set_others(Vec::new());
    t.near.update(&net, &t.dens, (0, 0), 11);
    for _ in 0..40 {
        t.place(&net, &mut rng, &[], ids[0][0], 0, true);
    }
    assert_eq!(on(&t, 0), 40 + 3);
}
