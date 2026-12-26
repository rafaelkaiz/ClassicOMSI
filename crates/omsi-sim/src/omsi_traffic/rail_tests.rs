//! Rail vehicles: switches, signal routes and the look ahead for rail
//! (docs/OMSI_TRAFFIC.md §8.2 to §8.4).

use glam::DVec3;

use super::drive_tests::World;
use super::network_tests::{line, object_path};
use super::*;

pub(super) fn rail_lane() -> SplinePathSpec {
    SplinePathSpec {
        typ: TYP_RAIL,
        offset_x: 0.0,
        offset_y: 0.0,
        width: 1.5,
        reverse: 2,
    }
}

/// A track north into a switch at the origin: `straight` (20 m, `switchdir` 0) on to
/// `ahead`, `turn` (a quarter circle of 50 m to the right, `switchdir` 1) on to `branch`.
/// The tracks are 300 m long.
pub(super) struct Junction {
    pub net: Network,
    pub lead: PathId,
    pub straight: PathId,
    pub turn: PathId,
    pub ahead: PathId,
    pub branch: PathId,
    pub switch: usize,
}

pub(super) fn junction() -> Junction {
    let mut net = Network::new();
    let tile = net.tile((0, 0));
    let one = [rail_lane()];
    let lead = net.add_spline(tile, 1, line(0.0, -300.0, 0.0, 300.0), false, &one, &[])[0];
    let mut straight = object_path(0.0, 0.0, 0.0, 20.0);
    let mut turn = object_path(0.0, 0.0, 0.0, 78.539_82);
    turn.radius = 50.0;
    for (p, dir) in [(&mut straight, 0), (&mut turn, 1)] {
        p.typ = TYP_RAIL;
        p.reverse = 2;
        p.switchdir = dir;
    }
    let ids = net.add_object(tile, 2, DVec3::ZERO, 0.0, &[straight, turn], &[], None);
    let ahead = net.add_spline(tile, 3, line(0.0, 20.0, 0.0, 300.0), false, &one, &[])[0];
    let branch = net.add_spline(tile, 4, line(50.0, 50.0, 90.0, 300.0), false, &one, &[])[0];
    net.post_calc();
    let switch = net.add_switch(net.path(ids[0]).unwrap().group);
    Junction {
        net,
        lead,
        straight: ids[0],
        turn: ids[1],
        ahead,
        branch,
        switch,
    }
}

impl Junction {
    pub fn to_branch(&self) -> Vec<PathId> {
        vec![self.lead, self.turn, self.branch]
    }

    pub fn to_ahead(&self) -> Vec<PathId> {
        vec![self.lead, self.straight, self.ahead]
    }

    /// The route from the switch to the branch, and the one straight on.
    fn routes(&mut self) -> (usize, usize) {
        let turn = self.net.add_route(RouteSpec {
            entries: vec![self.turn, self.branch],
            speedlimit: 30.0,
            reverse: None,
            excludes: vec![1],
        });
        let straight = self.net.add_route(RouteSpec {
            entries: vec![self.straight, self.ahead],
            speedlimit: 0.0,
            reverse: None,
            excludes: vec![0],
        });
        (turn, straight)
    }
}

pub(super) fn tram_params() -> VehicleParams {
    VehicleParams {
        vehtype: 2,
        ..VehicleParams::car()
    }
}

/// A timetable tram on `track[0]` at `z`.
pub(super) fn tram(net: &Network, id: u32, track: &[PathId], z: f32) -> Vehicle {
    let info = PathInfo::new(ActorId(id), Driver::Timetable, track[0], z);
    let mut v = Vehicle::new(info, tram_params(), net);
    v.track = Some(TrackList {
        entries: track.to_vec(),
        entry: 0,
    });
    v.place(net);
    v
}

fn blockiert(j: &mut Junction) -> (u8, u8) {
    j.net.refresh_switches();
    let of = |p| j.net.path(p).unwrap().blockiert;
    (of(j.straight), of(j.turn))
}

/// §8.2
#[test]
fn a_switchs_paths_are_closed_with_their_switchdir_plus_10_except_the_one_it_lies_at() {
    let mut j = junction();
    assert_eq!(blockiert(&mut j), (0, 11));
    j.net.set_switch(j.switch, 1.0, false);
    assert_eq!(blockiert(&mut j), (10, 0));
    j.net.set_switch(j.switch, 0.95, false);
    assert_eq!(blockiert(&mut j), (10, 0), "within 0.1 of the position");
    j.net.set_switch(j.switch, 0.5, false);
    assert_eq!(blockiert(&mut j), (10, 11), "between two positions");
}

/// §8.2
#[test]
fn a_switch_asked_only_if_free_is_not_moved_under_a_body() {
    let mut j = junction();
    let mut on_it = PathInfo::new(ActorId(1), Driver::Random, j.straight, 10.0);
    j.net.add_occupancy(&mut on_it);
    assert!(!j.net.set_switch(j.switch, 1.0, true));
    assert_eq!(j.net.rail.switches[j.switch].pos, 0.0);
    assert!(j.net.set_switch(j.switch, 1.0, false));
    j.net.clear_occupancy();
    assert!(j.net.set_switch(j.switch, 0.0, true));
}

/// §8.2
#[test]
fn a_switch_against_a_rail_vehicle_ends_its_free_distance_and_within_10_m_it_sets_it() {
    for (z, set) in [(250.0, false), (287.9, false), (288.1, true)] {
        let mut w = World::new(junction().net);
        let j = junction();
        let mut all = [tram(&w.net, 8, &j.to_branch(), z)];
        w.pai(&mut all, 0);
        let d = 300.0 - z - 2.0;
        let pos = w.net.rail.switches[j.switch].pos;
        assert_eq!(pos == 1.0, set, "{z}");
        assert!((all[0].freedist - d).abs() < 0.01, "{z}");
        assert_eq!(all[0].kolltype, 2, "{z}");
    }
}

/// §8.2
#[test]
fn a_road_vehicle_does_not_set_switches() {
    let j = junction();
    let mut w = World::new(junction().net);
    let mut car = tram(&w.net, 8, &j.to_branch(), 295.0);
    car.info.railroad = false;
    let mut all = [car];
    w.pai(&mut all, 0);
    assert_eq!(w.net.rail.switches[j.switch].pos, 0.0);
}

fn over_the_end(j: &Junction, w: &mut World, track: &[PathId]) -> PathId {
    let mut info = PathInfo::new(ActorId(1), Driver::Timetable, j.lead, 301.0);
    info.railroad = true;
    let mut list = Some(TrackList {
        entries: track.to_vec(),
        entry: 0,
    });
    assert!(check_path(
        &w.net, &w.dens, &mut w.rng, &mut info, &mut list, None
    ));
    info.path
}

/// §8.2
#[test]
fn under_realrail_the_move_takes_the_path_the_switch_lies_at_whatever_the_track_list() {
    let j = junction();
    let mut w = World::new(junction().net);
    assert_eq!(over_the_end(&j, &mut w, &j.to_branch()), j.turn);
    w.net.rail.realrail = true;
    assert_eq!(over_the_end(&j, &mut w, &j.to_branch()), j.straight);
    w.net.set_switch(j.switch, 1.0, false);
    assert_eq!(over_the_end(&j, &mut w, &j.to_ahead()), j.turn);
}

/// §8.2
#[test]
fn under_realrail_the_track_entry_moves_on_only_when_the_switch_agrees_with_the_list() {
    let j = junction();
    let mut net = junction().net;
    net.rail.realrail = true;
    let mut w = World::new(net);
    for (track, entry) in [(j.to_ahead(), 1), (j.to_branch(), 0)] {
        let mut info = PathInfo::new(ActorId(1), Driver::Timetable, j.lead, 301.0);
        let mut list = Some(TrackList {
            entries: track,
            entry: 0,
        });
        check_path(&w.net, &w.dens, &mut w.rng, &mut info, &mut list, None);
        assert_eq!(list.unwrap().entry, entry);
    }
}

/// §8.3
#[test]
fn a_route_knows_its_switches_its_last_switch_and_its_paths_know_the_route() {
    let mut j = junction();
    let r = j.net.add_route(RouteSpec {
        entries: vec![j.lead, j.turn, j.branch],
        speedlimit: 40.0,
        reverse: None,
        excludes: Vec::new(),
    });
    let route = &j.net.rail.routes[r];
    assert_eq!(route.switches, vec![(j.switch, 1)]);
    assert_eq!(route.last_switch, 1);
    assert!(!route.reverse);
    assert_eq!(j.net.path(j.branch).unwrap().routes, vec![(r as u32, 2)]);
}

/// §8.3
#[test]
fn a_route_without_a_direction_starts_against_its_first_path_when_the_second_lies_before() {
    let mut j = junction();
    let r = j.net.add_route(RouteSpec {
        entries: vec![j.ahead, j.straight, j.lead],
        ..RouteSpec::default()
    });
    assert!(j.net.rail.routes[r].reverse);
    let r = j.net.add_route(RouteSpec {
        entries: vec![j.ahead, j.straight],
        reverse: Some(false),
        ..RouteSpec::default()
    });
    assert!(!j.net.rail.routes[r].reverse);
}

/// §8.4
#[test]
fn a_requested_route_first_sets_its_switches_and_the_frame_after_itself() {
    let mut j = junction();
    let (turn, _) = j.routes();
    j.net.update_routes([]);
    assert!(!j.net.rail.routes[turn].set, "nobody asked");
    j.net.rail.routes[turn].requested = true;
    j.net.update_routes([]);
    assert_eq!(j.net.rail.switches[j.switch].pos, 1.0);
    assert!(!j.net.rail.routes[turn].set);
    assert!(!j.net.rail.routes[turn].requested, "asked anew every frame");
    j.net.rail.routes[turn].requested = true;
    j.net.update_routes([]);
    let r = &j.net.rail.routes[turn];
    assert!(r.set && r.open);
}

/// §8.4
#[test]
fn a_route_does_not_move_a_switch_under_a_body() {
    let mut j = junction();
    let (turn, _) = j.routes();
    let mut on_it = PathInfo::new(ActorId(1), Driver::Random, j.straight, 10.0);
    j.net.add_occupancy(&mut on_it);
    for _ in 0..3 {
        j.net.rail.routes[turn].requested = true;
        j.net.update_routes([]);
    }
    assert_eq!(j.net.rail.switches[j.switch].pos, 0.0);
    assert!(!j.net.rail.routes[turn].set);
}

fn set(j: &mut Junction, route: usize) {
    for _ in 0..2 {
        j.net.rail.routes[route].requested = true;
        j.net.update_routes([]);
    }
    assert!(j.net.rail.routes[route].open);
}

/// §8.4
#[test]
fn routes_that_exclude_each_other_are_not_set_together() {
    let mut j = junction();
    let (turn, straight) = j.routes();
    set(&mut j, turn);
    for _ in 0..3 {
        j.net.rail.routes[straight].requested = true;
        j.net.update_routes([]);
    }
    assert!(!j.net.rail.routes[straight].set);
    assert_eq!(j.net.rail.switches[j.switch].pos, 1.0);
}

/// §8.4
#[test]
fn a_set_route_puts_its_speed_limit_on_its_paths() {
    let mut j = junction();
    let (turn, _) = j.routes();
    let free = max_speed(j.net.path(j.branch).unwrap(), 50.0, 1.0, false);
    set(&mut j, turn);
    let seg = j.net.path(j.branch).unwrap();
    assert_eq!(seg.v_temp_max, 30.0);
    assert!(free > 30.0);
    assert_eq!(max_speed(seg, 50.0, 1.0, false), 30.0);
}

/// §8.4
#[test]
fn a_route_is_shut_while_a_car_is_on_it_and_let_go_once_all_are_past_its_last_switch() {
    let mut j = junction();
    let r = j.net.add_route(RouteSpec {
        entries: vec![j.lead, j.turn, j.branch],
        ..RouteSpec::default()
    });
    set(&mut j, r);
    j.net.update_routes([j.lead]);
    let route = &j.net.rail.routes[r];
    assert!(route.set && !route.open && route.occupied);
    j.net.update_routes([j.lead, j.turn]);
    assert!(j.net.rail.routes[r].set, "a car is still before the switch");
    j.net.update_routes([j.turn, j.branch]);
    assert!(!j.net.rail.routes[r].set);
}

/// §8.4
#[test]
fn a_set_route_is_let_go_when_its_train_has_left_it() {
    let mut j = junction();
    let r = j.net.add_route(RouteSpec {
        entries: vec![j.lead, j.turn, j.branch],
        ..RouteSpec::default()
    });
    set(&mut j, r);
    j.net.update_routes([j.lead]);
    j.net.update_routes([]);
    assert!(!j.net.rail.routes[r].set);
}

/// §8.4
#[test]
fn a_set_route_falls_when_one_of_its_switches_is_moved_away() {
    let mut j = junction();
    let (turn, _) = j.routes();
    set(&mut j, turn);
    j.net.set_switch(j.switch, 0.0, false);
    j.net.update_routes([]);
    let r = &j.net.rail.routes[turn];
    assert!(!r.set && !r.open);
}

/// §8.4
#[test]
fn a_signal_shuts_the_first_path_of_its_routes_in_their_direction_until_one_is_open() {
    let mut j = junction();
    let (turn, _) = j.routes();
    assert!(j.net.closed_by_signal(j.turn, false));
    assert!(!j.net.closed_by_signal(j.turn, true), "the other way");
    assert!(!j.net.closed_by_signal(j.branch, false), "not a first path");
    assert!(!j.net.closed_by_signal(j.lead, false), "no route");
    set(&mut j, turn);
    assert!(!j.net.closed_by_signal(j.turn, false));
}

/// §8.4
#[test]
fn a_rail_vehicle_is_stopped_20_m_before_a_signal_and_a_road_vehicle_not_at_all() {
    let mut j = junction();
    j.routes();
    j.net.set_switch(j.switch, 1.0, false);
    j.net.refresh_switches();
    let mut w = World::new(j.net.clone());
    let mut all = [tram(&w.net, 8, &j.to_branch(), 100.0)];
    w.pai(&mut all, 0);
    assert!((all[0].freedist - (198.0 - SIGNAL_MARGIN)).abs() < 0.01);
    assert_eq!(all[0].kolltype, 2);
    let mut car = tram(&w.net, 8, &j.to_branch(), 100.0);
    car.info.railroad = false;
    let mut all = [car];
    w.pai(&mut all, 0);
    assert!(all[0].freedist > 198.0);
}

fn requested(net: &Network) -> Vec<bool> {
    net.rail.routes.iter().map(|r| r.requested).collect()
}

/// §8.4
#[test]
fn a_timetable_train_asks_from_any_distance_for_the_routes_along_its_track() {
    let mut j = junction();
    j.routes();
    let mut w = World::new(j.net.clone());
    let mut all = [tram(&w.net, 8, &j.to_branch(), 5.0)];
    w.pai(&mut all, 0);
    assert_eq!(requested(&w.net), [true, false]);
}

/// §8.4
#[test]
fn random_rail_traffic_asks_for_no_route() {
    let mut j = junction();
    j.routes();
    let mut w = World::new(j.net.clone());
    let mut v = tram(&w.net, 8, &j.to_branch(), 250.0);
    v.info.veh_type = Driver::Random;
    v.track = None;
    let mut all = [v];
    w.pai(&mut all, 0);
    assert_eq!(requested(&w.net), [false, false]);
}

/// §8.4
#[test]
fn a_train_asks_for_nothing_beyond_its_next_stop_until_it_is_about_to_leave() {
    let mut j = junction();
    j.routes();
    let mut w = World::new(j.net.clone());
    let mut v = tram(&w.net, 8, &j.to_branch(), 250.0);
    v.hold_routes_after = Some(0);
    let mut all = [v];
    w.pai(&mut all, 0);
    assert_eq!(requested(&w.net), [false, false]);
    all[0].hold_routes_after = Some(1);
    w.pai(&mut all, 0);
    assert_eq!(requested(&w.net), [true, false]);
}

/// §8.3 (0x68e345..0x68e750)
#[test]
fn routes_made_anew_exclude_those_of_their_signal_and_those_that_turn_their_switch() {
    let mut j = junction();
    let spec = |entries: Vec<PathId>| RouteSpec {
        entries,
        ..RouteSpec::default()
    };
    let specs = [
        spec(vec![j.turn, j.branch]),
        spec(vec![j.straight, j.ahead]),
        spec(vec![j.lead, j.straight]),
        spec(vec![j.ahead]),
        spec(vec![j.ahead]),
    ];
    let signals = [(1, 0), (2, 0), (3, 0), (4, 0), (4, 0)];
    j.net.relink_routes(&specs, &signals);
    let excludes: Vec<_> = j
        .net
        .rail
        .routes
        .iter()
        .map(|r| r.excludes.clone())
        .collect();
    assert_eq!(
        excludes[0],
        [1, 2],
        "the switch lies the other way for both"
    );
    assert_eq!(excludes[1], [0], "sharing a path excludes nothing");
    assert_eq!(excludes[3], [4], "one signal");
    assert_eq!(j.net.path(j.ahead).unwrap().routes.len(), 3);
    j.net.rail.routes[1].set = true;
    j.net.relink_routes(&specs, &signals);
    assert!(j.net.rail.routes[1].set, "a set route stays set");
}
