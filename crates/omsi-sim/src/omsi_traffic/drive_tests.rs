//! How a road vehicle drives (docs/OMSI_TRAFFIC.md §3).

use glam::DVec3;
use hashbrown::HashMap;
use omsi_geometry::SplineCurve;
use omsi_map::MapRule;

use super::network_tests::{line, object_path};
use super::*;

pub(super) fn lane(offset_x: f32) -> SplinePathSpec {
    SplinePathSpec {
        typ: TYP_ROAD,
        offset_x,
        offset_y: 0.0,
        width: 3.5,
        reverse: 0,
    }
}

/// Splines laid end to end from the origin heading north, each with the lanes at those
/// offsets, the leftmost first. `shape` is (length, radius).
pub(super) fn road(shape: &[(f64, f64)], offsets: &[f32]) -> (Network, Vec<Vec<PathId>>) {
    let mut net = Network::new();
    let tile = net.tile((0, 0));
    let specs: Vec<SplinePathSpec> = offsets.iter().map(|o| lane(*o)).collect();
    let (mut at, mut heading) = (DVec3::ZERO, 0.0);
    let mut ids = Vec::new();
    for (i, (length, radius)) in shape.iter().enumerate() {
        let curve = SplineCurve {
            start: at,
            radius: *radius,
            ..line(at.x, at.y, heading, *length)
        };
        at = curve.end_point();
        heading = curve.heading_at(*length);
        ids.push(net.add_spline(tile, i as i64 + 1, curve, false, &specs, &[]));
    }
    net.post_calc();
    (net, ids)
}

/// Densities from a table: (line, path) `AIDensRel` per path, 0 where not listed.
#[derive(Default)]
pub(super) struct Table {
    pub rel: HashMap<PathId, (f32, f32)>,
    pub moved: Vec<(PathId, PathId)>,
}

impl Densities for Table {
    fn ai_dens(&self, net: &Network, path: PathId, uvg: u16) -> f32 {
        RuleDensities.ai_dens(net, path, uvg)
    }
    fn path_rel(&self, path: PathId, _uvg: u16) -> f32 {
        self.rel.get(&path).map_or(0.0, |r| r.1)
    }
    fn line_rel(&self, path: PathId, _uvg: u16) -> f32 {
        self.rel.get(&path).map_or(0.0, |r| r.0)
    }
    fn lane_changed(&mut self, from: PathId, to: PathId, _uvg: u16) {
        self.moved.push((from, to));
    }
}

/// A car of random traffic in the middle of `path` at `z`; IDs that are multiples of 8
/// look ahead on frame 0.
pub(super) fn car(net: &Network, id: u32, path: PathId, z: f32) -> Vehicle {
    let mut info = PathInfo::new(ActorId(id), Driver::Random, path, z);
    info.path_pos.x = net.path(path).unwrap().offset_x;
    Vehicle::new(info, VehicleParams::car(), net)
}

pub(super) struct World {
    pub net: Network,
    pub dens: Table,
    pub rng: DelphiRandom,
    pub users: Vec<UserVehicle>,
    pub now: f64,
    pub frame: u32,
}

impl World {
    pub fn new(net: Network) -> World {
        World {
            net,
            dens: Table::default(),
            rng: DelphiRandom::new(1),
            users: Vec::new(),
            now: 100.0,
            frame: 0,
        }
    }

    pub fn env(&mut self, dt: f32) -> Env<'_, Table> {
        Env {
            net: &mut self.net,
            dens: &mut self.dens,
            rng: &mut self.rng,
            users: &self.users,
            now: self.now,
            dt,
            frame: self.frame,
            mue: 1.0,
        }
    }

    /// The AI tick of vehicle `i` alone, with everybody's occupancy.
    pub fn pai(&mut self, all: &mut [Vehicle], i: usize) {
        self.net.clear_occupancy();
        for v in all.iter_mut() {
            self.net.add_occupancy(&mut v.info);
        }
        let infos: Vec<PathInfo> = all.iter().map(|v| v.info.clone()).collect();
        all[i].calculate_pai(&mut self.env(0.05), &infos);
    }

    /// Frames of 50 ms for `seconds`, or until `stop` says so.
    pub fn run(
        &mut self,
        all: &mut [Vehicle],
        seconds: f32,
        mut stop: impl FnMut(&[Vehicle]) -> bool,
    ) {
        for _ in 0..(seconds / 0.05) as u32 {
            step_all(all, &mut self.env(0.05));
            self.now += 0.05;
            self.frame += 1;
            if stop(all) {
                return;
            }
        }
    }
}

fn straight() -> (Network, PathId) {
    let (net, ids) = road(&[(1000.0, 0.0)], &[0.0]);
    (net, ids[0][0])
}

fn two_lanes() -> (Network, PathId, PathId) {
    let (net, ids) = road(&[(1000.0, 0.0)], &[-1.75, 1.75]);
    (net, ids[0][0], ids[0][1])
}

fn rule(kind: &str, value: f64) -> MapRule {
    MapRule {
        path_index: 0,
        kind: kind.into(),
        value,
        extra: 0.0,
        kill: false,
    }
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-3
}

/// §3.2
#[test]
fn the_path_limit_is_the_maps_unless_a_rule_sets_one() {
    let (mut net, p) = straight();
    net.maxspeed = 60.0;
    assert_eq!(
        max_speed(net.path(p).unwrap(), net.maxspeed, 1.5, false),
        60.0
    );
    net.path_mut(p).unwrap().rule = PathRule::from_map(&[rule("speedlimit", 30.0)], 0);
    assert_eq!(
        max_speed(net.path(p).unwrap(), net.maxspeed, 1.5, false),
        30.0
    );
}

/// §3.2
#[test]
fn an_emergency_vehicle_ignores_the_limits_but_not_the_curve() {
    let (mut net, p) = straight();
    net.path_mut(p).unwrap().rule = PathRule::from_map(&[rule("speedlimit", 30.0)], 0);
    assert_eq!(max_speed(net.path(p).unwrap(), 50.0, 1.5, true), 200.0);
    net.path_mut(p).unwrap().curve.radius = -24.0;
    assert!(close(
        max_speed(net.path(p).unwrap(), 50.0, 1.5, true),
        21.6
    ));
}

/// §3.2
#[test]
fn a_curve_limits_the_speed_to_the_lateral_acceleration() {
    let (mut net, p) = straight();
    net.path_mut(p).unwrap().curve.radius = 30.0;
    let want = 3.6 * (1.5f32 * 30.0).sqrt();
    assert!(close(
        max_speed(net.path(p).unwrap(), 50.0, 1.5, false),
        want
    ));
    assert_eq!(kurven_a_max_driving(1.0), 1.5);
    assert!(close(kurven_a_max_driving(0.3), 0.3 * 9.81 * 0.3));
}

/// §3.2
#[test]
fn the_ai_plans_ten_percent_above_the_limit_and_up_to_thirty_for_the_rowdiest() {
    assert!(close(planned(50.0, 0.0), 55.0));
    assert!(close(planned(50.0, 1.0), 66.0));
}

/// §3.2
#[test]
fn the_braking_curve_reaches_the_next_paths_speed_at_its_start() {
    assert!(close(braking_curve(30.0, 1.5, 0.0), 30.0));
    let v = braking_curve(30.0, 1.5, 40.0) / 3.6;
    assert!(close(v * v - (30.0f32 / 3.6).powi(2), 2.0 * 1.5 * 40.0));
}

/// §3.2
#[test]
fn the_target_speed_falls_along_the_braking_curve_to_a_slower_path_ahead() {
    let (mut net, ids) = road(&[(200.0, 0.0), (200.0, 0.0)], &[0.0]);
    net.path_mut(ids[1][0]).unwrap().rule = PathRule::from_map(&[rule("speedlimit", 20.0)], 0);
    let mut w = World::new(net);
    let mut all = [car(&w.net, 8, ids[0][0], 178.0)];
    w.pai(&mut all, 0);
    let a = all[0].soll.ai_stdbrems;
    assert!(close(all[0].soll.v, braking_curve(22.0, a, 20.0)));
    assert!(all[0].soll.v < 55.0);
}

/// §3.3
#[test]
fn the_lane_edges_keep_the_body_20_cm_inside_and_swap_against_the_path() {
    let (net, _, right) = two_lanes();
    let seg = net.path(right).unwrap();
    let me = car(&net, 8, right, 0.0).info;
    assert!(close(x_left_max(seg, &me, false), 1.75 - 0.55));
    assert!(close(x_right_max(seg, &me, false), 1.75 + 0.55));
    assert!(close(x_left_max(seg, &me, true), 1.75 + 0.55));
}

/// §3.3
#[test]
fn a_body_too_wide_for_its_lane_keeps_to_the_centre() {
    let (net, _, right) = two_lanes();
    let mut me = car(&net, 8, right, 0.0).info;
    me.x_l = -1.7;
    assert_eq!(x_left_max(net.path(right).unwrap(), &me, false), 1.75);
}

/// §3.3
#[test]
fn only_curves_to_the_traffics_side_shift_the_vehicle() {
    let lever = 3.0;
    let out = (30.0f32 * 30.0 + 9.0).sqrt() - 30.0;
    assert!(close(curve_offset(30.0, lever, false), out));
    assert_eq!(curve_offset(-30.0, lever, false), 0.0);
    assert!(close(curve_offset(-30.0, lever, true), -out));
    assert_eq!(curve_offset(30.0, lever, true), 0.0);
    assert_eq!(curve_offset(0.0, lever, false), 0.0);
}

/// §3.3
#[test]
fn the_curves_just_ahead_weigh_most() {
    assert!(close(curve_weight(-10.0, 3.0, 3.0), 0.5));
    assert!(close(curve_weight(0.0, 1.5, 3.0), 0.375));
    assert!(close(curve_weight(1.5, 3.0, 3.0), 0.125));
    assert_eq!(curve_weight(3.0, 50.0, 3.0), 0.0);
}

/// §3.3
#[test]
fn einordnen_takes_the_centre_then_the_left_then_the_right() {
    assert_eq!(einordnen(10.0, 50.0, 50.0, 50.0), 0);
    assert_eq!(einordnen(10.0, 50.0, 50.0, 10.0), -1);
    assert_eq!(einordnen(10.0, 10.0, 50.0, 10.0), 1);
    assert_eq!(einordnen(10.0, 10.0, 10.0, 10.0), 0);
}

/// §3.3
#[test]
fn the_target_is_the_indicators_edge_then_the_einordnen_side_then_the_centre() {
    let (net, _, right) = two_lanes();
    let seg = net.path(right).unwrap();
    let mut me = car(&net, 8, right, 0.0).info;
    assert_eq!(target_x(seg, &me), 1.75);
    me.einordnen = 1;
    assert!(close(target_x(seg, &me), 2.3));
    me.blinker = 2;
    assert!(close(target_x(seg, &me), 1.2));
}

/// §3.4
#[test]
fn the_closing_factor_makes_a_leader_at_speed_far_and_an_oncoming_body_near() {
    assert_eq!(closing_factor(true, 0.0, 10.0), 1.0);
    assert_eq!(closing_factor(true, 10.0, 0.0), 1.0);
    assert!(close(closing_factor(true, 5.0, 10.0), 2.0));
    assert_eq!(closing_factor(true, 9.5, 10.0), 10.0);
    assert_eq!(closing_factor(true, 15.0, 10.0), 10.0);
    assert!(close(closing_factor(false, 10.0, 10.0), 0.5));
    assert!(close(closing_factor(true, 2.5, 10.0), 0.5 + 2.0 / 3.0));
}

/// §3.4
#[test]
fn a_body_ahead_on_the_lane_sets_the_free_distance_to_its_rear() {
    let (net, p) = straight();
    let mut w = World::new(net);
    let mut all = [car(&w.net, 8, p, 100.0), car(&w.net, 16, p, 150.0)];
    w.pai(&mut all, 0);
    assert_eq!((all[0].freedist, all[0].kolltype), (46.0, 1));
    w.pai(&mut all, 1);
    assert_eq!((all[1].freedist, all[1].kolltype), (500.0, -1));
}

/// §3.4
#[test]
fn a_body_on_the_other_lane_is_not_in_the_way_until_it_changes_lane() {
    let (net, left, right) = two_lanes();
    let mut w = World::new(net);
    let mut all = [car(&w.net, 8, right, 100.0), car(&w.net, 17, left, 150.0)];
    w.pai(&mut all, 0);
    assert_eq!((all[0].freedist, all[0].kolltype), (500.0, -1));
    all[1].info.spurwechsel = 1;
    all[1].info.blinker = 3;
    w.pai(&mut all, 0);
    assert_eq!((all[0].freedist, all[0].kolltype), (46.0, 1));
}

/// §3.4, §3.7 (0x720708)
#[test]
fn the_place_across_the_lane_is_carried_along_the_paths_looked_at() {
    let mut net = Network::new();
    let tile = net.tile((0, 0));
    let first = net.add_spline(
        tile,
        1,
        line(0.0, 0.0, 0.0, 100.0),
        false,
        &[lane(0.0)],
        &[],
    );
    let second = net.add_spline(
        tile,
        2,
        line(-3.0, 100.0, 0.0, 100.0),
        false,
        &[lane(0.0), lane(3.0)],
        &[],
    );
    net.post_calc();
    let (beside, ahead) = (second[0], second[1]);
    let mut w = World::new(net);
    let mut all = [
        car(&w.net, 8, first[0], 50.0),
        car(&w.net, 16, beside, 30.0),
    ];
    w.pai(&mut all, 0);
    assert_eq!(all[0].freedist, 500.0);
    let mut all = [car(&w.net, 8, first[0], 50.0), car(&w.net, 16, ahead, 30.0)];
    w.pai(&mut all, 0);
    assert_eq!((all[0].freedist, all[0].kolltype), (76.0, 1));
}

/// §3.4
#[test]
fn an_oncoming_body_counts_nearer_by_its_length() {
    let (net, p) = straight();
    let mut w = World::new(net);
    let mut all = [car(&w.net, 8, p, 100.0), car(&w.net, 16, p, 150.0)];
    all[1].info.reverse = true;
    w.pai(&mut all, 0);
    assert_eq!(all[0].freedist, 42.0);
}

/// §3.4
#[test]
fn a_body_overlapping_the_vehicle_is_a_collision() {
    let (net, p) = straight();
    let mut w = World::new(net);
    let mut all = [car(&w.net, 8, p, 100.0), car(&w.net, 16, p, 103.0)];
    w.pai(&mut all, 0);
    assert_eq!((all[0].freedist, all[0].kolltype), (0.0, 1));
    assert!(all[0].stop);
}

/// §3.4
#[test]
fn a_body_alongside_on_any_lane_with_its_reference_point_further_on_slows_the_vehicle() {
    let (net, left, right) = two_lanes();
    let mut w = World::new(net);
    let mut all = [car(&w.net, 8, right, 100.0), car(&w.net, 16, left, 101.0)];
    w.pai(&mut all, 0);
    assert_eq!(all[0].kolltype, -1);
    assert_eq!(all[0].look_v, 5.0);
    all[1].info.path_pos.z = 99.0;
    w.pai(&mut all, 0);
    assert_eq!(all[0].look_v, 55.0);
    w.pai(&mut all, 1);
    assert_eq!(all[1].look_v, 5.0);
}

/// §3.4
#[test]
fn a_vehicle_blocked_ahead_keeps_to_the_side_the_leader_moves_away_from() {
    let (net, p) = straight();
    let mut w = World::new(net);
    let mut all = [car(&w.net, 8, p, 100.0), car(&w.net, 16, p, 150.0)];
    all[1].info.path_pos.x = 1.6;
    all[1].info.blinker = 3;
    w.pai(&mut all, 0);
    assert_eq!(all[0].freedist, 46.0);
    assert_eq!(all[0].info.einordnen, -1);
    assert!(close(all[0].soll.x, -0.55));
}

/// §3.4
#[test]
fn an_emergency_vehicle_pushes_on_the_vehicle_within_50_m_ahead() {
    let (net, p) = straight();
    let mut w = World::new(net);
    let mut all = [car(&w.net, 8, p, 100.0), car(&w.net, 16, p, 140.0)];
    all[0].info.emergency = true;
    step_all(&mut all, &mut w.env(0.05));
    assert_eq!(all[1].info.pushed, 36.0);
    w.now += 2.5;
    all[0].info.emergency = false;
    step_all(&mut all, &mut w.env(0.05));
    assert_eq!(all[1].info.pushed, -1.0);
}

/// §3.4
#[test]
fn a_user_vehicle_ahead_is_seen_by_its_box() {
    let (net, p) = straight();
    let mut w = World::new(net);
    let mut all = [car(&w.net, 8, p, 100.0)];
    w.users.push(UserVehicle {
        pose: Pose {
            pos: DVec3::new(0.0, 120.0, 0.0),
            heading: 0.0,
        },
        x_l: -1.25,
        x_r: 1.25,
        z_b: -6.0,
        z_f: 6.0,
        veloc: 0.0,
        blinker: 1,
        on_spline_path: true,
    });
    w.pai(&mut all, 0);
    assert_eq!((all[0].freedist, all[0].kolltype), (12.0, 1));
    assert_eq!(
        (all[0].info.leftfree, all[0].info.rightfree),
        (100.0, 100.0)
    );
}

/// §3.9: Omsi.exe's horn rule, with the permission it never passes on given by the option.
#[test]
fn with_the_option_a_vehicle_honks_at_a_user_vehicle_close_ahead() {
    let user = UserVehicle {
        pose: Pose {
            pos: DVec3::new(0.0, 112.0, 0.0),
            heading: 0.0,
        },
        x_l: -1.25,
        x_r: 1.25,
        z_b: -6.0,
        z_f: 6.0,
        veloc: 0.0,
        blinker: 1,
        on_spline_path: true,
    };
    let honks = |on: bool| {
        super::drive::AI_HORN.store(on, std::sync::atomic::Ordering::Relaxed);
        let (net, p) = straight();
        let mut w = World::new(net);
        w.now = 10.0;
        let mut all = [car(&w.net, 8, p, 100.0)];
        all[0].tacho = 28.8;
        w.users.push(user.clone());
        w.pai(&mut all, 0);
        all[0].horn
    };
    assert!(!honks(false));
    assert!(honks(true));
    super::drive::AI_HORN.store(false, std::sync::atomic::Ordering::Relaxed);
}

/// §3.4, §3.5
#[test]
fn a_user_vehicle_beside_takes_the_room_on_that_side_and_holds_the_vehicle_back() {
    let (net, p) = straight();
    let mut w = World::new(net);
    let mut all = [car(&w.net, 8, p, 100.0)];
    w.users.push(UserVehicle {
        pose: Pose {
            pos: DVec3::new(-3.0, 100.0, 0.0),
            heading: 0.0,
        },
        x_l: -1.0,
        x_r: 1.0,
        z_b: -2.0,
        z_f: 2.0,
        veloc: 0.0,
        blinker: 1,
        on_spline_path: true,
    });
    w.pai(&mut all, 0);
    assert_eq!((all[0].info.leftfree, all[0].info.rightfree), (1.0, 100.0));
    let mut me = all[0].info.clone();
    me.path_pos.x = 0.0;
    assert_eq!(held_back(&me, -3.5, 0.0), (0.0, false));
    assert_eq!(held_back(&me, -3.5, -2.0), (-2.0, true));
    assert_eq!(held_back(&me, 0.5, 0.0), (0.5, false));
}

/// §3.6
#[test]
fn the_check_boxes_reach_the_braking_distance_ahead_of_the_front() {
    let (net, p) = straight();
    let me = car(&net, 8, p, 0.0).info;
    let (large, small) = check_boxes(&me, 36.0, 2.0, 0.0);
    assert!((large.half_length - (100.0 / 4.0 + 1.5) / 2.0 * 1.1).abs() < 1e-5);
    assert!((small.half_length - (100.0 / 10.0 + 1.4) / 2.0 * 1.1).abs() < 1e-5);
    assert!((large.centre.y - (2.0 + 26.5 / 2.0)).abs() < 1e-5);
    assert!((large.half_width - 1.1).abs() < 1e-6);
}

/// §3.5
#[test]
fn the_planned_deceleration_grows_with_speed_from_the_files_value() {
    let p = VehicleParams::car();
    assert!(close(ai_stdbrems(&p, 0.0, 1.0, 0.0, false), 1.5));
    assert!(close(ai_stdbrems(&p, 40.0, 1.0, 1.0, false), 1.5 * 1.5));
    assert!(close(ai_stdbrems(&p, 100.0, 1.0, 0.0, true), 4.5));
    assert!(close(ai_stdbrems(&p, 100.0, 0.1, 0.0, true), 0.981));
    assert!(close(ai_stdbrems(&p, 0.0, 0.2, 0.0, false), 0.981));
    assert!(close(normbrakedist(36.0, 2.0), 60.0));
}

/// §3.5
#[test]
fn the_speed_for_a_free_distance_stops_one_metre_short() {
    assert_eq!(speed_for_freedist(1.0, 1.5), 0.0);
    assert_eq!(speed_for_freedist(-1.0, 1.5), 0.0);
    assert!(close(speed_for_freedist(7.0, 1.5), 3.6 * 3.0));
}

/// §3.5
#[test]
fn the_vehicle_stops_below_2_m_and_goes_again_above_3_m() {
    assert!(stop_rule(false, 1.9, 1, 10.0));
    assert!(!stop_rule(false, 1.9, 0, 10.0));
    assert!(stop_rule(false, 100.0, -1, 1.4));
    assert!(stop_rule(true, 2.5, 1, 10.0));
    assert!(!stop_rule(true, 3.1, 1, 4.1));
    assert!(stop_rule(true, 3.1, 1, 4.0));
}

/// §3.5
#[test]
fn a_vehicle_that_overlaps_with_the_right_to_be_there_creeps_on() {
    let (net, p) = straight();
    let mut w = World::new(net);
    let mut all = [car(&w.net, 8, p, 100.0)];
    w.pai(&mut all, 0);
    assert_eq!((all[0].freedist, all[0].kolltype), (500.0, -1));
    all[0].kolltype = 0;
    all[0].freedist = -1.0;
    w.frame = 1;
    w.pai(&mut all, 0);
    assert_eq!(all[0].soll.v, 5.0);
    assert!(!all[0].stop);
}

/// §3.5
#[test]
fn the_brake_comes_on_above_105_percent_and_the_throttle_rises_by_one_a_second() {
    let p = VehicleParams::car();
    let none = Pedals::default();
    let at = |q: f32| pedals(&p, none, q, false, false, 0.0, 0.05);
    assert_eq!(at(1.04).brake, 0.0);
    assert!(close(at(1.2).brake, 0.3));
    assert_eq!(
        (at(1.2).throttle, at(1.5).brake, at(2.1).brake),
        (0.0, 0.7, 1.0)
    );
    assert!(close(at(0.5).throttle, 0.05));
    let full = Pedals {
        throttle: 1.0,
        brake: 0.0,
    };
    assert!(close(
        pedals(&p, full, 0.5, false, false, 0.0, 0.05).throttle,
        0.85
    ));
    assert!(close(
        pedals(&p, full, 0.5, false, true, 0.0, 0.05).throttle,
        1.0
    ));
    assert!(close(
        pedals(&p, full, 0.96, false, false, 0.0, 0.05).throttle,
        0.4
    ));
    let held = pedals(&p, full, 0.5, true, false, 0.0, 0.05);
    assert_eq!((held.throttle, held.brake), (0.0, 0.3));
    assert_eq!(
        (speed_ratio(30.0, 60.0), speed_ratio(30.0, 0.5)),
        (0.5, 30.0)
    );
}

/// §3.5
#[test]
fn a_vehicle_askew_is_slowed_but_never_below_its_speed_in_metres_a_second() {
    assert_eq!(askew_limit(50.0, 0.0, 10.0), 50.0);
    assert_eq!(askew_limit(50.0, 10.0, 10.0), 20.0);
    assert_eq!(askew_limit(50.0, -40.0, 5.0), 10.0);
    assert_eq!(askew_limit(3.0, 40.0, 12.0), 12.0);
}

/// §3.5
#[test]
fn the_heading_target_is_20_degrees_a_metre_capped_by_the_speed() {
    let (net, p) = straight();
    let seg = net.path(p).unwrap();
    let params = VehicleParams::car();
    let mut me = car(&net, 8, p, 100.0).info;
    let mut st = Steering::default();
    steer(&mut st, &params, seg, &me, 0.5, 0.0, 0.0, 0.05);
    assert_eq!((st.x_diff, st.hdg_soll, st.hdg_ist), (0.5, 10.0, 0.0));
    assert!(close(
        st.inv_lenk_r_ist,
        (10f32.to_radians().tan() / 3.3).min(0.2)
    ));
    me.veloc = 20.0;
    let mut st = Steering::default();
    steer(&mut st, &params, seg, &me, -3.0, 72.0, 72.0, 0.05);
    assert_eq!(st.hdg_soll, -10.0);
    assert!(close(st.inv_lenk_r_ist, -20.0 / (72.0 * 72.0)));
    assert!(close(
        st.hdg_ist,
        st.inv_lenk_r_ist * 20.0 * 0.05 * 180.0 / std::f32::consts::PI
    ));
    me.reverse = true;
    let mut st = Steering::default();
    steer(&mut st, &params, seg, &me, -3.0, 72.0, 72.0, 0.05);
    assert_eq!(st.hdg_soll, 10.0);
}

/// §3.5
#[test]
fn rail_vehicles_do_not_steer() {
    let (net, p) = straight();
    let me = car(&net, 8, p, 100.0).info;
    let mut params = VehicleParams::car();
    params.vehtype = 2;
    let mut st = Steering {
        hdg_ist: 3.0,
        ..Steering::default()
    };
    steer(
        &mut st,
        &params,
        net.path(p).unwrap(),
        &me,
        1.0,
        0.0,
        0.0,
        0.05,
    );
    assert_eq!((st.hdg_ist, st.inv_lenk_r_ist), (0.0, 0.0));
}

/// §3.6
#[test]
fn the_look_ahead_reaches_by_the_vehicles_type() {
    let mut p = VehicleParams::car();
    let reach: Vec<f32> = (0..4)
        .map(|t| {
            p.vehtype = t;
            p.max_dist(false)
        })
        .collect();
    assert_eq!(reach, [500.0, 20.0, 1500.0, 5000.0]);
    assert_eq!(p.max_dist(true), 1000.0);
}

/// §3.6
#[test]
fn a_vehicle_switched_off_stands_at_the_right_edge_and_a_standing_one_keeps_looking() {
    let (net, p) = straight();
    let mut w = World::new(net);
    let mut all = [car(&w.net, 8, p, 100.0), car(&w.net, 16, p, 150.0)];
    all[0].mode = PaiMode::Off;
    w.pai(&mut all, 0);
    assert_eq!(all[0].soll.v, 0.0);
    assert!(close(all[0].soll.x, 0.55));
    assert_eq!(all[0].freedist, 0.0);
    all[0].mode = PaiMode::Standing;
    w.frame = 3;
    w.pai(&mut all, 0);
    assert_eq!((all[0].soll.v, all[0].freedist), (0.0, 46.0));
    assert!(all[0].stop);
}

/// §3.6
#[test]
fn random_traffic_keeps_its_targets_between_its_looks() {
    let (net, p) = straight();
    let mut w = World::new(net);
    let mut all = [car(&w.net, 8, p, 100.0), car(&w.net, 16, p, 150.0)];
    w.frame = 1;
    w.pai(&mut all, 0);
    assert_eq!(all[0].freedist, 0.0);
    w.frame = 8;
    w.pai(&mut all, 0);
    assert_eq!(all[0].freedist, 46.0);
    all[1].info.path_pos.z = 120.0;
    w.frame = 9;
    w.pai(&mut all, 0);
    assert_eq!(all[0].freedist, 46.0);
}

/// §2.5, §3.5
#[test]
fn random_traffic_standing_100_s_reserves_nothing_and_after_200_s_is_lost() {
    let (net, p) = straight();
    let mut w = World::new(net);
    let mut all = [car(&w.net, 8, p, 1.0), car(&w.net, 16, p, 6.0)];
    w.pai(&mut all, 0);
    assert_eq!(w.net.reservation(ActorId(8), p), Some(0));
    all[0].waittime = 100.0;
    w.pai(&mut all, 0);
    assert_eq!(w.net.reservation(ActorId(8), p), None);
    all[0].waittime = 199.99;
    w.pai(&mut all, 0);
    assert_eq!(all[0].lost, Some(Lost::StoodTooLong));
    all[1].stop = true;
    all[1].waittime = 50.0;
    w.pai(&mut all, 1);
    assert_eq!(all[1].waittime, 0.0);
}

/// §3.9
#[test]
fn the_ai_never_honks() {
    let (net, p) = straight();
    let mut w = World::new(net);
    let mut all = [car(&w.net, 8, p, 100.0), car(&w.net, 16, p, 110.0)];
    all[0].info.veloc = 15.0;
    all[0].tacho = 54.0;
    all[0].allow_horn = true;
    w.pai(&mut all, 0);
    assert!(all[0].freedist / all[0].info.normbrakedist < 0.3);
    assert!(!all[0].horn && !all[0].allow_horn);
}

/// §3.10
#[test]
fn the_speed_changes_by_the_pedals_within_the_grip_and_stops_at_zero() {
    let f = |drive: f32, brake: f32| Forces {
        drive,
        brake,
        mass: 1.0,
    };
    let step = |v: f32, f: Forces, mue: f32| integrate(v, f.net(v) / f.mass, mue, 0.1);
    assert!(close(step(10.0, f(2.0, 0.5), 1.0), 10.15));
    assert!(close(step(0.0, f(1.0, 3.0), 1.0), 0.0));
    assert!(close(step(0.1, f(0.0, 5.0), 1.0), 0.0));
    assert!(close(step(10.0, f(0.0, 300.0), 0.5), 10.0 - 4.905));
}

/// §3.10 step 3 (0x7df33a..0x7df5ff)
#[test]
fn the_script_s_forces_move_the_vehicle_by_its_mass() {
    let f = Forces {
        drive: 3000.0,
        brake: 600.0,
        mass: 1200.0,
    };
    assert!(close(f.net(5.0), 2400.0));
    assert!(close(f.net(-5.0), 3600.0));
    assert!(close(f.net(0.0), 2400.0));
    assert!(close(integrate(5.0, f.net(5.0) / f.mass, 1.0, 0.5), 6.0));
    let held = Forces {
        drive: -200.0,
        brake: 600.0,
        mass: 1200.0,
    };
    assert_eq!(held.net(0.0), 0.0);
    let backwards = Forces {
        drive: -900.0,
        brake: 600.0,
        mass: 1200.0,
    };
    assert!(close(backwards.net(0.0), -300.0));
}

/// §3.10 step 3 (0x7df548..0x7df5c2)
#[test]
fn a_force_that_is_no_number_brakes_the_vehicle_to_a_stop() {
    assert!(close(integrate(20.0, f32::NAN, 1.0, 0.02), 20.0 - 9.81));
    assert_eq!(integrate(3.0, f32::NAN, 1.0, 0.02), 0.0);
    assert!(integrate(0.0, f32::NAN, 1.0, 0.02).is_finite());
}

/// §3.10 step 3
#[test]
fn a_vehicle_drives_on_what_its_script_reports() {
    let (net, id) = straight();
    let mut w = World::new(net);
    let mut all = [car(&w.net, 1, id, 10.0)];
    all[0].visible = true;
    all[0].info.veloc = 10.0;
    all[0].forces = Some(Forces {
        drive: 0.0,
        brake: 2400.0,
        mass: 1200.0,
    });
    all[0].calculate_path(&mut w.env(0.1));
    assert!(close(all[0].info.veloc, 9.8));
}

/// §3.10
#[test]
fn a_vehicle_out_of_sight_takes_its_target_speed_at_once() {
    let (net, p) = straight();
    let mut w = World::new(net);
    let mut all = [car(&w.net, 8, p, 100.0)];
    all[0].visible = false;
    step_all(&mut all, &mut w.env(0.05));
    assert!(close(all[0].info.veloc, 55.0 / 3.6));
    assert!(close(all[0].info.path_pos.z, 100.0 + 55.0 / 3.6 * 0.05));
    assert!(close(all[0].tacho, 55.0));
}

/// §3.10
#[test]
fn the_advance_along_a_curve_is_shorter_on_its_outside() {
    let (net, ids) = road(&[(100.0, 50.0)], &[-2.0]);
    let mut w = World::new(net);
    let mut all = [car(&w.net, 8, ids[0][0], 10.0)];
    all[0].info.veloc = 10.0;
    all[0].mode = PaiMode::Off;
    all[0].params.roll = 0.0;
    all[0].calculate_path(&mut w.env(0.1));
    assert!(close(
        all[0].info.path_pos.z,
        10.0 + 1.0 / (1.0 + 2.0 / 50.0)
    ));
}

/// §3.10
#[test]
fn the_body_takes_height_pitch_and_bank_from_the_path_at_its_reference_point() {
    let mut net = Network::new();
    let tile = net.tile((0, 0));
    let curve = SplineCurve {
        start: DVec3::new(0.0, 0.0, 10.0),
        grad_start: 5.0,
        grad_end: 5.0,
        cant_start: 4.0,
        cant_end: 4.0,
        half_cant_width: 3.0,
        ..line(0.0, 0.0, 90.0, 100.0)
    };
    let p = net.add_spline(tile, 1, curve, false, &[lane(1.0)], &[])[0];
    net.post_calc();
    let mut v = car(&net, 8, p, 40.0);
    v.params.ai_deltaheight = 0.3;
    v.place(&net);
    assert!((v.pose.pos - DVec3::new(40.0, -1.0, 10.0 + 2.0 + 0.3 - 0.04)).length() < 1e-6);
    assert!((v.pose.heading - std::f64::consts::FRAC_PI_2).abs() < 1e-9);
    assert!((v.pose.pitch - 0.05f64.atan()).abs() < 1e-9);
    assert!((v.pose.roll - 0.04f64.atan()).abs() < 1e-9);
    v.params.drehpunkt = 2.0;
    v.place(&net);
    assert!((v.pose.pos - DVec3::new(38.0, -1.0, 12.26 - 0.1)).length() < 1e-6);
    v.params.drehpunkt = 0.0;
    v.info.reverse = true;
    v.place(&net);
    assert!((v.pose.pitch + 0.05f64.atan()).abs() < 1e-9);
    assert!((v.pose.roll + 0.04f64.atan()).abs() < 1e-9);
    assert_eq!(v.info.pose.pos, v.pose.pos);
}

/// §3.10
#[test]
fn a_curve_turns_the_other_way_under_a_body_driving_against_its_path() {
    let mut net = Network::new();
    let tile = net.tile((0, 0));
    let curve = SplineCurve {
        radius: 50.0,
        ..line(0.0, 0.0, 0.0, 100.0)
    };
    let both = SplinePathSpec {
        reverse: 2,
        ..lane(0.0)
    };
    let p = net.add_spline(tile, 1, curve, false, &[both], &[])[0];
    net.post_calc();
    let mut w = World::new(net);
    let mut all = [car(&w.net, 8, p, 50.0), car(&w.net, 16, p, 50.0)];
    all[1].info.reverse = true;
    for v in &mut all {
        v.info.veloc = 10.0;
        v.mode = PaiMode::Off;
        v.calculate_path(&mut w.env(0.05));
    }
    assert!(all[0].lost.is_none() && all[1].lost.is_none());
    assert!(all[0].wagenwinkel.abs() > 1e-3);
    assert!(close(all[1].wagenwinkel, -all[0].wagenwinkel));
}

/// §3.10
#[test]
fn a_vehicle_against_a_one_way_path_is_taken_off_it() {
    let (net, p) = straight();
    let mut w = World::new(net);
    let mut all = [car(&w.net, 8, p, 100.0)];
    all[0].info.reverse = true;
    all[0].calculate_path(&mut w.env(0.05));
    assert_eq!(all[0].lost, Some(Lost::WrongWay));
}

/// §3.10
#[test]
fn the_body_trails_the_point_that_follows_the_direction_of_travel() {
    let (net, p) = straight();
    let mut w = World::new(net);
    let mut all = [car(&w.net, 8, p, 100.0)];
    all[0].info.veloc = 10.0;
    all[0].mode = PaiMode::Off;
    all[0].steering.hdg_ist = 10.0;
    all[0].calculate_path(&mut w.env(0.05));
    let turned = -all[0].wagenwinkel;
    assert!(turned > 0.0 && turned < 10f32.to_radians());
    assert!(close(all[0].info.hdg, turned));
    assert!(all[0].info.path_pos.x > 0.0);
    all[0].params.lenkhebel = 0.0;
    all[0].calculate_path(&mut w.env(0.05));
    assert!(close(all[0].info.hdg, 10f32.to_radians()));
}

/// A T junction: `lead` runs north into an object whose paths go on (`ahead`) and turn
/// right (`turn`, indicator 3), each followed by 100 m of road.
pub(super) struct Fork {
    pub net: Network,
    pub lead: PathId,
    pub ahead: PathId,
    pub turn: PathId,
}

pub(super) fn fork() -> Fork {
    let mut net = Network::new();
    let tile = net.tile((0, 0));
    let one = [lane(0.0)];
    let lead = net.add_spline(tile, 1, line(0.0, -200.0, 0.0, 200.0), false, &one, &[])[0];
    let mut turn = object_path(0.0, 0.0, 0.0, 15.707_963);
    turn.radius = 10.0;
    turn.blinker = 3;
    let ids = net.add_object(
        tile,
        2,
        DVec3::ZERO,
        0.0,
        &[object_path(0.0, 0.0, 0.0, 20.0), turn],
        &[],
        None,
    );
    net.add_spline(tile, 3, line(0.0, 20.0, 0.0, 100.0), false, &one, &[]);
    net.add_spline(tile, 4, line(10.0, 10.0, 90.0, 100.0), false, &one, &[]);
    net.post_calc();
    Fork {
        net,
        lead,
        ahead: ids[0],
        turn: ids[1],
    }
}

fn choose(f: &Fork, w: &mut World, me: &PathInfo) -> Option<usize> {
    let links = &f.net.path(f.lead).unwrap().next;
    switch_path(
        &f.net,
        &w.dens,
        &mut w.rng,
        me,
        f.lead,
        links,
        &mut [None; 5],
        &mut 0,
        None,
    )
}

/// §3.7
#[test]
fn random_traffic_takes_the_link_whose_line_is_emptiest_among_those_it_may_use() {
    let f = fork();
    let mut w = World::new(f.net.clone());
    let me = car(&f.net, 8, f.lead, 100.0).info;
    assert_eq!(f.net.path(f.lead).unwrap().next.len(), 2);
    assert_eq!(choose(&f, &mut w, &me), Some(0));
    w.dens.rel.insert(f.ahead, (0.8, 0.0));
    w.dens.rel.insert(f.turn, (0.3, 0.0));
    assert_eq!(choose(&f, &mut w, &me), Some(1));
    let mut closed = f.net.clone();
    closed.path_mut(f.turn).unwrap().rule.cars_prohibited = true;
    let closed = Fork { net: closed, ..f };
    assert_eq!(choose(&closed, &mut w, &me), Some(0));
}

/// §3.7, §3.11
#[test]
fn when_no_link_qualifies_the_draw_never_gives_the_last_one() {
    let f = fork();
    let mut w = World::new(f.net.clone());
    let mut me = car(&f.net, 8, f.lead, 100.0).info;
    me.ai_veh_type = 2;
    for _ in 0..50 {
        assert_eq!(choose(&f, &mut w, &me), Some(0));
    }
}

/// §3.7, §3.11
#[test]
fn the_choice_at_a_fork_is_kept_and_the_sixth_fork_of_a_walk_is_no_way() {
    let f = fork();
    let mut w = World::new(f.net.clone());
    let me = car(&f.net, 8, f.lead, 100.0).info;
    let links = &f.net.path(f.lead).unwrap().next;
    let mut forks = [None; 5];
    let go = |w: &mut World, forks: &mut [Option<(PathId, i32)>; 5], counter: &mut u8| {
        switch_path(
            &f.net, &w.dens, &mut w.rng, &me, f.lead, links, forks, counter, None,
        )
    };
    assert_eq!(go(&mut w, &mut forks, &mut 0), Some(0));
    assert_eq!(forks[0], Some((f.lead, 0)));
    w.dens.rel.insert(f.ahead, (0.8, 0.0));
    assert_eq!(go(&mut w, &mut forks, &mut 0), Some(0));
    let mut counter = 1;
    assert_eq!(go(&mut w, &mut forks, &mut counter), Some(1));
    assert_eq!((counter, forks[1]), (2, Some((f.lead, 1))));
    assert_eq!(go(&mut w, &mut forks, &mut 5), None);
}

/// §3.7
#[test]
fn the_players_indicator_and_a_timetables_track_choose_their_links() {
    let f = fork();
    let mut w = World::new(f.net.clone());
    let mut me = car(&f.net, 8, f.lead, 100.0).info;
    me.veh_type = Driver::Player;
    assert_eq!(choose(&f, &mut w, &me), Some(0));
    me.blinker = 3;
    assert_eq!(choose(&f, &mut w, &me), Some(1));
    me.blinker = 2;
    assert_eq!(choose(&f, &mut w, &me), Some(0));
    me.veh_type = Driver::Timetable;
    assert_eq!(choose(&f, &mut w, &me), None);
    let track = TrackList {
        entries: vec![f.lead, f.turn],
        entry: 0,
    };
    let links = &f.net.path(f.lead).unwrap().next;
    let mut entry = 0;
    let got = switch_path(
        &f.net,
        &w.dens,
        &mut w.rng,
        &me,
        f.lead,
        links,
        &mut [None; 5],
        &mut 0,
        Some((&track, &mut entry)),
    );
    assert_eq!((got, entry), (Some(1), 1));
}

/// §3.11
#[test]
fn a_vehicle_fits_a_path_by_its_type_and_the_paths_rules() {
    let (mut net, p) = straight();
    let mut me = car(&net, 8, p, 0.0).info;
    let kinds = |net: &Network, me: &mut PathInfo| -> Vec<bool> {
        (0..4)
            .map(|k| {
                me.ai_veh_type = k;
                type_fits(net, net.path(p).unwrap(), me)
            })
            .collect()
    };
    assert_eq!(kinds(&net, &mut me), [true, true, false, false]);
    net.path_mut(p).unwrap().rule.cars_prohibited = true;
    assert_eq!(kinds(&net, &mut me), [false, false, false, false]);
    net.path_mut(p).unwrap().rule.buses_allowed = true;
    assert_eq!(kinds(&net, &mut me), [false, true, true, false]);
    net.path_mut(p).unwrap().rule.trucks_allowed = true;
    assert_eq!(kinds(&net, &mut me), [false, true, true, true]);
    net.ignore_truckflags = true;
    assert_eq!(kinds(&net, &mut me), [true, true, true, true]);
    me.vehtype = 2;
    assert!(!type_fits(&net, net.path(p).unwrap(), &me));
}

/// §1.6, §3.11
#[test]
fn the_indicator_comes_from_the_first_marked_path_within_100_m_even_beyond_a_red_light() {
    let f = fork();
    let mut w = World::new(f.net.clone());
    w.dens.rel.insert(f.ahead, (0.8, 0.0));
    let mut all = [car(&w.net, 8, f.lead, 90.0)];
    w.pai(&mut all, 0);
    assert_eq!(all[0].info.blinker, 0);
    assert_eq!(all[0].info.forks[0], Some((f.lead, 1)));
    all[0].info.path_pos.z = 110.0;
    w.net.path_mut(f.turn).unwrap().blockiert = 2;
    w.pai(&mut all, 0);
    assert_eq!(all[0].info.blinker, 3);
    assert_eq!((all[0].freedist, all[0].kolltype), (88.0, 2));
    assert!(close(all[0].soll.x, 0.55));
}

/// §3.1
#[test]
fn a_body_off_its_lane_indicates_toward_it() {
    let (net, left, right) = two_lanes();
    let mut w = World::new(net);
    let mut all = [car(&w.net, 8, left, 100.0)];
    all[0].info.path_pos.x = 0.5;
    w.pai(&mut all, 0);
    assert_eq!((all[0].info.rel_pos_error, all[0].info.blinker), (1, 2));
    all[0].info.path = right;
    all[0].info.path_pos.x = -0.5;
    w.pai(&mut all, 0);
    assert_eq!((all[0].info.rel_pos_error, all[0].info.blinker), (-1, 3));
    all[0].info.path_pos.x = 0.5;
    w.pai(&mut all, 0);
    assert_eq!((all[0].info.rel_pos_error, all[0].info.blinker), (0, 0));
}

fn changer(w: &mut World, right: PathId, left: PathId) -> Vehicle {
    w.dens.rel.insert(right, (1.0, 1.0));
    w.dens.rel.insert(left, (0.4, 0.5));
    let mut v = car(&w.net, 8, right, 100.0);
    v.info.spurwechsel_auto = true;
    v
}

/// §3.8
#[test]
fn a_lane_change_is_asked_for_only_to_a_line_less_than_half_as_full_with_an_emptier_path() {
    let (net, left, right) = two_lanes();
    let mut w = World::new(net);
    let mut all = [changer(&mut w, right, left)];
    w.pai(&mut all, 0);
    assert_eq!(
        (all[0].info.spurwechsel, all[0].info.spurwechsel_time),
        (-1, 100.0)
    );
    for (rel, asked) in [((0.5, 0.5), 0), ((0.4, 1.0), 0), ((0.1, 0.9), -1)] {
        all[0].info.spurwechsel = 0;
        all[0].info.spurwechsel_time = 0.0;
        w.dens.rel.insert(left, rel);
        w.pai(&mut all, 0);
        assert_eq!(all[0].info.spurwechsel, asked, "{rel:?}");
    }
}

/// §3.8
#[test]
fn a_lane_change_of_its_own_needs_30_s_since_the_last_and_the_vehicles_leave() {
    let (net, left, right) = two_lanes();
    let mut w = World::new(net);
    let mut all = [changer(&mut w, right, left)];
    all[0].info.spurwechsel_time = 70.5;
    w.pai(&mut all, 0);
    assert_eq!(all[0].info.spurwechsel, 0);
    all[0].info.spurwechsel_time = 69.5;
    all[0].info.spurwechsel_auto = false;
    w.pai(&mut all, 0);
    assert_eq!(all[0].info.spurwechsel, 0);
    all[0].info.spurwechsel_auto = true;
    w.pai(&mut all, 0);
    assert_eq!(all[0].info.spurwechsel, -1);
}

/// §3.8
#[test]
fn the_target_lane_has_to_go_on_for_more_than_20_m() {
    let (net, ids) = road(&[(200.0, 0.0), (200.0, 0.0)], &[-1.75, 1.75]);
    let (left, right) = (ids[0][0], ids[0][1]);
    let mut w = World::new(net);
    w.net.path_mut(ids[1][0]).unwrap().rule.cars_prohibited = true;
    let mut all = [changer(&mut w, right, left)];
    all[0].info.path_pos.z = 170.0;
    w.pai(&mut all, 0);
    assert_eq!(all[0].info.spurwechsel, -1);
    all[0].info.spurwechsel = 0;
    all[0].info.spurwechsel_time = 0.0;
    all[0].info.path_pos.z = 179.0;
    w.pai(&mut all, 0);
    assert_eq!(all[0].info.spurwechsel, 0);
}

/// §3.8
#[test]
fn random_traffic_on_a_lane_closed_to_it_must_leave_whatever_the_densities() {
    let (net, left, right) = two_lanes();
    let mut w = World::new(net);
    w.net.path_mut(left).unwrap().rule.cars_prohibited = true;
    let mut all = [car(&w.net, 8, left, 100.0)];
    assert!(must_leave(&w.net, &w.dens, &all[0].info));
    w.pai(&mut all, 0);
    assert_eq!(all[0].info.spurwechsel, 1);
    all[0].info.spurwechsel = 0;
    all[0].info.veh_type = Driver::Timetable;
    assert!(!must_leave(&w.net, &w.dens, &all[0].info));
    all[0].info.path = right;
    all[0].info.veh_type = Driver::Random;
    assert!(!must_leave(&w.net, &w.dens, &all[0].info));
}

/// §3.8
#[test]
fn the_change_waits_a_second_and_for_nothing_beside_and_then_is_a_switch_of_path() {
    let (net, left, right) = two_lanes();
    let mut w = World::new(net);
    let beside = car(&w.net, 17, left, 101.0);
    let mut all = [changer(&mut w, right, left), beside];
    w.pai(&mut all, 0);
    assert_eq!((all[0].info.spurwechsel, all[0].info.path), (-1, right));
    assert_eq!(all[0].freedist, 500.0 - 5.0);
    w.now += 1.5;
    w.pai(&mut all, 0);
    assert_eq!((all[0].info.spurwechsel, all[0].info.path), (-1, right));
    all[1].info.path_pos.z = 300.0;
    w.pai(&mut all, 0);
    assert_eq!((all[0].info.spurwechsel, all[0].info.path), (0, left));
    assert_eq!(w.dens.moved, [(right, left)]);
    assert_eq!(all[0].info.path_pos.x, 1.75);
}

/// §3.8
#[test]
fn a_timetable_vehicle_steps_to_the_neighbouring_lane_where_its_track_list_does() {
    let (net, left, right) = two_lanes();
    let mut me = car(&net, 8, right, 100.0).info;
    me.veh_type = Driver::Timetable;
    let mut track = TrackList {
        entries: vec![right, left],
        entry: 0,
    };
    me.no_scheduled_spurwechsel = true;
    assert!(!scheduled_change(&net, &mut me, &mut track));
    me.no_scheduled_spurwechsel = false;
    assert!(scheduled_change(&net, &mut me, &mut track));
    assert_eq!((me.path, track.entry), (left, 1));
    assert!(!scheduled_change(&net, &mut me, &mut track));
}

/// §3.6
#[test]
fn the_players_vehicle_reserves_like_any_other_unless_it_flashes_its_headlights() {
    let f = fork();
    let mut w = World::new(f.net.clone());
    let mut me = car(&w.net, 8, f.lead, 190.0).info;
    me.veh_type = Driver::Player;
    me.blinker = 3;
    let none: [PathInfo; 0] = [];
    let out = player_look(&mut w.env(0.05), &none[..], &mut me, false);
    assert_eq!(w.net.reservation(ActorId(8), f.turn), Some(1));
    assert_eq!(w.net.reservation(ActorId(8), f.ahead), None);
    assert_eq!((out.freedist, me.blinker), (500.0, 3));
    me.blinker = 1;
    player_look(&mut w.env(0.05), &none[..], &mut me, true);
    assert_eq!(w.net.reservation(ActorId(8), f.ahead), None);
    assert!(w.net.held_by(ActorId(8)).contains(&f.ahead));
}

/// §3.7
#[test]
fn the_place_across_the_lane_is_carried_onto_the_next_path() {
    let mut net = Network::new();
    let tile = net.tile((0, 0));
    let a = net.add_spline(tile, 1, line(0.0, 0.0, 0.0, 50.0), false, &[lane(2.0)], &[])[0];
    let b = net.add_spline(
        tile,
        2,
        line(3.0, 50.0, 0.0, 50.0),
        false,
        &[lane(-1.0)],
        &[],
    )[0];
    net.post_calc();
    let mut w = World::new(net);
    let mut v = car(&w.net, 8, a, 49.9);
    v.info.path_pos.x = 2.3;
    v.soll.x = 2.0;
    v.info.veloc = 10.0;
    v.mode = PaiMode::Off;
    v.calculate_path(&mut w.env(0.05));
    assert_eq!(v.info.path, b);
    assert!(close(v.info.path_pos.x, -0.7));
    assert!(close(v.soll.x, -1.0));
}

/// §1.5, §3.4
#[test]
fn a_body_driving_against_its_path_lies_behind_its_point_on_the_far_side() {
    let mut net = Network::new();
    let tile = net.tile((0, 0));
    let both = SplinePathSpec {
        reverse: 2,
        ..lane(0.0)
    };
    let p = net.add_spline(tile, 1, line(0.0, 0.0, 0.0, 1000.0), false, &[both], &[])[0];
    net.post_calc();
    let mut w = World::new(net);
    let mut all = [car(&w.net, 8, p, 150.0), car(&w.net, 16, p, 100.0)];
    for v in &mut all {
        v.info.reverse = true;
        v.info.z_b = -3.5;
        v.info.z_f = 1.0;
    }
    w.pai(&mut all, 0);
    assert_eq!((all[0].freedist, all[0].kolltype), (45.5, 1));
}

static PASS_OPTION: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// The lanes of a street with one lane each way are no neighbours to change to.
fn each_way(net: &mut Network, ids: &[Vec<PathId>]) {
    for id in ids.iter().flatten() {
        let p = net.path_mut(*id).unwrap();
        (p.next_l, p.next_r) = (None, None);
    }
}

/// One car against a standing body on the right lane of two; `oncoming`: a third body far
/// ahead on the left lane. Returns whether the car got past, and its nearest to the body
/// sideways while alongside it.
fn pass_run(option: bool, passable: bool, oncoming: bool) -> (bool, f32) {
    let _one = PASS_OPTION.lock().unwrap_or_else(|e| e.into_inner());
    super::passing::AI_PASS.store(option, std::sync::atomic::Ordering::Relaxed);
    let (mut net, left, right) = two_lanes();
    each_way(&mut net, &[vec![left, right]]);
    let mut w = World::new(net);
    let mut me = car(&w.net, 8, right, 100.0);
    me.info.veloc = 8.0;
    let mut bus = car(&w.net, 16, right, 135.0);
    (bus.info.x_l, bus.info.x_r, bus.info.z_b, bus.info.z_f) = (-1.25, 1.25, -6.0, 6.0);
    bus.info.passable = passable;
    let mut other = car(&w.net, 24, left, 220.0);
    other.info.reverse = true;
    other.info.veloc = 12.0;
    other.info.pose.heading = std::f64::consts::PI;
    let mut nearest = f32::MAX;
    for _ in 0..1200 {
        w.net.clear_occupancy();
        w.net.add_occupancy(&mut me.info);
        w.net.add_occupancy(&mut bus.info);
        let mut infos = vec![me.info.clone(), bus.info.clone()];
        if oncoming {
            w.net.add_occupancy(&mut other.info);
            infos.push(other.info.clone());
        }
        me.calculate_pai(&mut w.env(0.05), &infos);
        me.calculate_path(&mut w.env(0.05));
        w.now += 0.05;
        w.frame += 1;
        let dz = me.info.path_pos.z - bus.info.path_pos.z;
        if dz + me.info.z_f > bus.info.z_b && dz + me.info.z_b < bus.info.z_f {
            nearest = nearest.min((me.info.path_pos.x - bus.info.path_pos.x).abs());
        }
        if dz > 40.0 {
            break;
        }
    }
    super::passing::AI_PASS.store(false, std::sync::atomic::Ordering::Relaxed);
    let past = me.info.path_pos.z > bus.info.path_pos.z + 40.0;
    let back = (me.info.path_pos.x - 1.75).abs() < 0.5 && me.pass.is_none();
    (past && back, nearest)
}

/// ClassicOMSI's option (`passing`), not Omsi.exe's.
#[test]
fn with_the_option_a_car_goes_round_a_bus_standing_at_its_stop_and_comes_back() {
    let (done, nearest) = pass_run(true, true, false);
    assert!(done, "{nearest}");
    assert!(nearest > 2.3, "{nearest}");
    assert!(!pass_run(false, true, false).0);
    assert!(!pass_run(true, false, false).0);
    assert!(!pass_run(true, true, true).0);
}

/// A car comes up behind a standing bus of one or two sections with its lights asking to
/// be passed; somebody stands on the other lane for the first `taken` frames. Returns
/// whether the car got past all of it and came back, its nearest sideways while alongside,
/// and how near it came up behind while it waited.
fn pass_train_run(sections: usize, taken: usize) -> (bool, f32, f32) {
    let _one = PASS_OPTION.lock().unwrap_or_else(|e| e.into_inner());
    super::passing::AI_PASS.store(true, std::sync::atomic::Ordering::Relaxed);
    let (mut net, left, right) = two_lanes();
    each_way(&mut net, &[vec![left, right]]);
    let mut w = World::new(net);
    let mut me = car(&w.net, 8, right, 100.0);
    me.info.veloc = 8.0;
    let mut bodies: Vec<Vehicle> = (0..sections)
        .map(|k| {
            let mut b = car(&w.net, 16 + 4 * k as u32, right, 135.0 + 12.5 * k as f32);
            (b.info.x_l, b.info.x_r, b.info.z_b, b.info.z_f) = (-1.25, 1.25, -6.0, 6.0);
            b.info.passable = true;
            b
        })
        .collect();
    let mut other = car(&w.net, 40, left, 220.0);
    other.info.reverse = true;
    other.info.veloc = 12.0;
    other.info.pose.heading = std::f64::consts::PI;
    let front = bodies.last().unwrap().info.path_pos.z;
    let (mut nearest, mut waited) = (f32::MAX, f32::MAX);
    for f in 0..2400 {
        w.net.clear_occupancy();
        w.net.add_occupancy(&mut me.info);
        let mut infos = vec![me.info.clone()];
        for b in &mut bodies {
            w.net.add_occupancy(&mut b.info);
            infos.push(b.info.clone());
        }
        if f < taken {
            w.net.add_occupancy(&mut other.info);
            infos.push(other.info.clone());
        }
        me.calculate_pai(&mut w.env(0.05), &infos);
        me.calculate_path(&mut w.env(0.05));
        w.now += 0.05;
        w.frame += 1;
        for b in &bodies {
            let dz = me.info.path_pos.z - b.info.path_pos.z;
            if dz + me.info.z_f > b.info.z_b && dz + me.info.z_b < b.info.z_f {
                nearest = nearest.min((me.info.path_pos.x - b.info.path_pos.x).abs());
            }
        }
        if f < taken {
            let rear = bodies[0].info.path_pos.z + bodies[0].info.z_b;
            waited = waited.min(rear - (me.info.path_pos.z + me.info.z_f));
        }
        if me.info.path_pos.z > front + 40.0 {
            break;
        }
    }
    super::passing::AI_PASS.store(false, std::sync::atomic::Ordering::Relaxed);
    let past = me.info.path_pos.z > front + 40.0;
    let back = (me.info.path_pos.x - 1.75).abs() < 0.5 && me.pass.is_none();
    (past && back, nearest, waited)
}

/// ClassicOMSI's option (`passing`), not Omsi.exe's.
#[test]
fn with_the_option_a_car_goes_round_both_sections_of_an_articulated_bus() {
    let (done, nearest, _) = pass_train_run(2, 0);
    assert!(done, "{nearest}");
    assert!(nearest > 2.3, "{nearest}");
}

/// ClassicOMSI's option (`passing`), not Omsi.exe's.
#[test]
fn with_the_option_a_car_waits_with_room_to_swing_out_and_passes_when_the_lane_is_free() {
    let (done, nearest, waited) = pass_train_run(1, 600);
    assert!(waited > 10.0, "{waited}");
    assert!(done, "{nearest} {waited}");
    assert!(nearest > 2.3, "{nearest}");
}

/// A car comes up behind a user's vehicle standing with no signal, 19 m before the end of
/// its path; `light`: the next path has a traffic light. Returns the clock when the car went
/// out, if it did, and how long it had stood by then.
fn pass_user_run(light: bool) -> Option<(f64, f64)> {
    let _one = PASS_OPTION.lock().unwrap_or_else(|e| e.into_inner());
    super::passing::AI_PASS.store(true, std::sync::atomic::Ordering::Relaxed);
    let (mut net, ids) = road(&[(160.0, 0.0), (300.0, 0.0)], &[-1.75, 1.75]);
    each_way(&mut net, &ids);
    let mut w = World::new(net);
    if light {
        w.net.path_mut(ids[1][1]).unwrap().light = Some(super::path::LightLink {
            index: 0,
            approach_dist: None,
        });
    }
    let mut me = car(&w.net, 8, ids[0][1], 80.0);
    me.info.veloc = 8.0;
    let mut bus = car(&w.net, 16, ids[0][1], 135.0);
    (bus.info.x_l, bus.info.x_r, bus.info.z_b, bus.info.z_f) = (-1.25, 1.25, -6.0, 6.0);
    bus.info.stands = true;
    let (mut out, mut stood) = (None, None);
    for _ in 0..1200 {
        w.net.clear_occupancy();
        w.net.add_occupancy(&mut me.info);
        w.net.add_occupancy(&mut bus.info);
        let infos = vec![me.info.clone(), bus.info.clone()];
        me.calculate_pai(&mut w.env(0.05), &infos);
        me.calculate_path(&mut w.env(0.05));
        w.now += 0.05;
        w.frame += 1;
        if me.info.veloc.abs() < 0.05 && stood.is_none() {
            stood = Some(w.now);
        }
        if me.pass.is_some() {
            out = Some((w.now, w.now - stood.unwrap_or(w.now)));
            break;
        }
    }
    super::passing::AI_PASS.store(false, std::sync::atomic::Ordering::Relaxed);
    out
}

/// ClassicOMSI's option (`passing`), not Omsi.exe's.
#[test]
fn with_the_option_a_car_goes_round_a_users_standing_vehicle_after_a_wait_but_not_at_a_light() {
    let (_, stood) = pass_user_run(false).expect("it goes out");
    assert!((3.0..5.0).contains(&stood), "{stood}");
    assert_eq!(pass_user_run(true), None);
}

/// ClassicOMSI's option (`passing`), not Omsi.exe's.
#[test]
fn with_the_option_a_car_changes_lane_round_a_standing_bus_where_the_road_has_two_lanes_its_way() {
    let _one = PASS_OPTION.lock().unwrap_or_else(|e| e.into_inner());
    super::passing::AI_PASS.store(true, std::sync::atomic::Ordering::Relaxed);
    let (net, left, right) = two_lanes();
    let mut w = World::new(net);
    let mut me = car(&w.net, 8, right, 100.0);
    me.info.veloc = 8.0;
    let mut bus = car(&w.net, 16, right, 135.0);
    (bus.info.x_l, bus.info.x_r, bus.info.z_b, bus.info.z_f) = (-1.25, 1.25, -6.0, 6.0);
    bus.info.passable = true;
    for _ in 0..1600 {
        w.net.clear_occupancy();
        w.net.add_occupancy(&mut me.info);
        w.net.add_occupancy(&mut bus.info);
        let infos = vec![me.info.clone(), bus.info.clone()];
        me.calculate_pai(&mut w.env(0.05), &infos);
        me.calculate_path(&mut w.env(0.05));
        w.now += 0.05;
        w.frame += 1;
        if me.info.path_pos.z > 175.0 {
            break;
        }
    }
    super::passing::AI_PASS.store(false, std::sync::atomic::Ordering::Relaxed);
    assert_eq!(me.info.path, left);
    assert!(
        me.pass.is_none() && me.info.path_pos.z > 175.0,
        "{}",
        me.info.path_pos.z
    );
}

/// ClassicOMSI's overhead wire (`ai_traffic::omsi_wires`), not Omsi.exe's.
#[test]
fn a_trolleybus_sets_the_wire_switch_ahead_to_the_way_its_track_list_goes() {
    use crate::ai_traffic::omsi_wires::{path_ahead, throw_switches};
    let (net, ids) = road(&[(80.0, 0.0), (80.0, 0.0)], &[0.0]);
    let mut v = car(&net, 8, ids[0][0], 40.0);
    v.track = Some(super::lanes::TrackList {
        entries: vec![ids[0][0], ids[1][0]],
        entry: 0,
    });
    let way = path_ahead(&net, &v);
    let end = *way.last().unwrap();
    assert!(end.y > 120.0 && end.x.abs() < 0.1, "{end:?}");
    let wires = omsi_trolley::WireNet::parse(
        "[trolley_net]\nvoltage 600\n[trolley_section]\nid 1\nlive 1\n\
         [trolley_span]\nsection 1\np 0 0 5.5\np 0 40 5.5\np 0 80 5.5\n\
         [trolley_span]\nsection 1\np 0 80 5.5\np 0 120 5.5\np 0 160 5.5\n\
         [trolley_span]\nsection 1\np 0 80 5.5\np 20 100 5.5\np 40 120 5.5\n\
         [trolley_switch]\npos 0 80 5.5\nmode indicator\ntrigger 8\nsense 10\n",
    );
    wires.set_switch(0, true);
    let at = DVec3::new(0.0, 40.0, 0.0);
    assert_eq!(throw_switches(&wires, &net, &v, at, 8), 1);
    assert!(!wires.switch_branch(0));
    let far = DVec3::new(0.0, -200.0, 0.0);
    assert_eq!(throw_switches(&wires, &net, &v, far, 8), 0);
}
