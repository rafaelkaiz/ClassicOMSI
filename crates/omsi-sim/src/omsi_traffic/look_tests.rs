//! The look ahead and its reservations (docs/OMSI_TRAFFIC.md §1.6, §1.7).

use glam::DVec3;

use super::network_tests::{line, object_path};
use super::*;

/// A crossroads object: path `a` runs north and `b` east, 20 m each, crossing in their
/// middles; a 100 m spline path leads into each (`lead_a`, `lead_b`).
pub(super) struct Crossroads {
    pub(super) net: Network,
    pub(super) lead_a: PathId,
    pub(super) a: PathId,
    pub(super) lead_b: PathId,
    pub(super) b: PathId,
}

pub(super) fn crossroads_of(typ_a: u8, typ_b: u8) -> Crossroads {
    let mut net = Network::new();
    let tile = net.tile((0, 0));
    let lane = |typ| SplinePathSpec {
        typ,
        offset_x: 0.0,
        offset_y: 0.0,
        width: 3.0,
        reverse: 0,
    };
    let lead_a = net.add_spline(
        tile,
        1,
        line(0.0, -110.0, 0.0, 100.0),
        false,
        &[lane(typ_a)],
        &[],
    )[0];
    let lead_b = net.add_spline(
        tile,
        2,
        line(-110.0, 0.0, 90.0, 100.0),
        false,
        &[lane(typ_b)],
        &[],
    )[0];
    let mut north = object_path(0.0, -10.0, 0.0, 20.0);
    north.typ = typ_a;
    let mut east = object_path(-10.0, 0.0, 90.0, 20.0);
    east.typ = typ_b;
    let ids = net.add_object(tile, 3, DVec3::ZERO, 0.0, &[north, east], &[], None);
    net.post_calc();
    Crossroads {
        net,
        lead_a,
        a: ids[0],
        lead_b,
        b: ids[1],
    }
}

fn crossroads() -> Crossroads {
    crossroads_of(TYP_ROAD, TYP_ROAD)
}

const LOOK: LookRequest = LookRequest {
    max_dist: 500.0,
    reserve_paths: true,
    ped: false,
};

pub(super) fn body(net: &Network, id: u32, path: PathId, z: f32) -> PathInfo {
    let mut b = PathInfo::new(ActorId(id), Driver::Random, path, z);
    b.place(net);
    b
}

pub(super) fn look(net: &mut Network, all: &[PathInfo], me: usize) -> LookAhead {
    street_conditions(net, all, &all[me], &LOOK, &mut NoHooks)
}

/// `x` 20 m before `a` on its lead-in and `y` 20 m before `b`; `y` has looked first.
fn two_arriving(c: &mut Crossroads) -> Vec<PathInfo> {
    let all = vec![
        body(&c.net, 1, c.lead_a, 78.0),
        body(&c.net, 2, c.lead_b, 78.0),
    ];
    look(&mut c.net, &all, 1);
    all
}

/// §1.6
#[test]
fn a_spline_path_in_reach_is_reserved_with_type_0_and_an_object_path_with_type_1() {
    let mut c = crossroads();
    let mut all = vec![body(&c.net, 1, c.lead_a, 1.0)];
    look(&mut c.net, &all, 0);
    assert_eq!(c.net.reservation(ActorId(1), c.lead_a), Some(0));
    assert_eq!(c.net.held_by(ActorId(1)), [c.lead_a]);
    all[0].path_pos.z = 78.0;
    let out = look(&mut c.net, &all, 0);
    assert_eq!(c.net.reservation(ActorId(1), c.a), Some(1));
    assert_eq!(c.net.held_by(ActorId(1)), [c.a]);
    assert_eq!((out.freedist, out.koll), (500.0, Koll::Free));
    assert_eq!(out.steps[1].d, 20.0);
}

/// §1.6
#[test]
fn without_reservepaths_the_paths_are_only_listed() {
    let mut c = crossroads();
    let me = body(&c.net, 1, c.lead_a, 78.0);
    let req = LookRequest {
        reserve_paths: false,
        ..LOOK
    };
    street_conditions(&mut c.net, &[me.clone()][..], &me, &req, &mut NoHooks);
    assert_eq!(c.net.reservation(ActorId(1), c.a), None);
    assert_eq!(c.net.held_by(ActorId(1)), [c.a]);
}

/// §1.6
#[test]
fn the_reach_is_five_seconds_of_speed_and_at_least_50_m() {
    for (veloc, z, reserved) in [
        (0.0, 47.0, false),
        (0.0, 49.0, true),
        (12.0, 37.0, false),
        (12.0, 39.0, true),
    ] {
        let mut c = crossroads();
        let mut me = body(&c.net, 1, c.lead_a, z);
        me.veloc = veloc;
        look(&mut c.net, &[me], 0);
        assert_eq!(
            c.net.reservation(ActorId(1), c.a).is_some(),
            reserved,
            "{veloc} m/s, {z}"
        );
    }
}

/// §1.6
#[test]
fn reservations_are_taken_back_and_made_again_at_every_look_ahead() {
    let mut c = crossroads();
    let mut all = vec![body(&c.net, 1, c.lead_a, 78.0)];
    look(&mut c.net, &all, 0);
    look(&mut c.net, &all, 0);
    assert_eq!(c.net.path(c.a).unwrap().reservations.len(), 1);
    all[0].path_pos.z = 20.0;
    look(&mut c.net, &all, 0);
    assert_eq!(c.net.reservation(ActorId(1), c.a), None);
    assert!(c.net.held_by(ActorId(1)).is_empty());
    all[0].path_pos.z = 78.0;
    look(&mut c.net, &all, 0);
    c.net.release(ActorId(1));
    assert!(c.net.path(c.a).unwrap().reservations.is_empty());
    assert!(c.net.held_by(ActorId(1)).is_empty());
}

/// §1.6
#[test]
fn a_body_gives_way_to_a_counted_reservation_2_m_before_the_crossing_stretch() {
    let mut c = crossroads();
    c.net.path_mut(c.a).unwrap().crossing_min = 8.5;
    let all = two_arriving(&mut c);
    assert_eq!(c.net.reservation(ActorId(2), c.b), Some(1));
    let out = look(&mut c.net, &all, 0);
    assert_eq!((out.freedist, out.koll), (26.5, Koll::Crossing(c.a)));
    assert!(c.net.held_by(ActorId(1)).is_empty());
}

/// §1.6: whoever reserves first holds the crossing; nothing breaks the tie later.
#[test]
fn the_first_to_reserve_goes_and_the_other_waits_at_the_start_of_its_path() {
    let mut c = crossroads();
    let all = two_arriving(&mut c);
    let x = look(&mut c.net, &all, 0);
    let y = look(&mut c.net, &all, 1);
    assert_eq!((x.freedist, x.koll), (20.0, Koll::Crossing(c.a)));
    assert_eq!(y.koll, Koll::Free);
}

/// §1.6
#[test]
fn a_reservation_of_a_body_behind_does_not_count() {
    let mut c = crossroads();
    let mut all = two_arriving(&mut c);
    all[1].pose.pos = all[0].pose.pos - DVec3::new(3.0, 5.0, 0.0);
    assert_eq!(look(&mut c.net, &all, 0).koll, Koll::Free);
    assert_eq!(c.net.reservation(ActorId(1), c.a), Some(1));
}

/// §1.6: in the other's frame this body has z < −|x|.
#[test]
fn a_reservation_of_a_body_this_one_is_behind_does_not_count() {
    let mut c = crossroads();
    let mut all = two_arriving(&mut c);
    all[1].pose = Pose {
        pos: all[0].pose.pos + DVec3::new(1.0, 15.0, 0.0),
        heading: 0.0,
    };
    assert_eq!(look(&mut c.net, &all, 0).koll, Koll::Free);
}

/// §1.6
#[test]
fn with_crossingproblem_on_either_path_every_reservation_counts() {
    for on_a in [true, false] {
        let mut c = crossroads();
        let marked = if on_a { c.a } else { c.b };
        c.net.path_mut(marked).unwrap().crossingproblem = true;
        let mut all = two_arriving(&mut c);
        all[1].pose.pos = all[0].pose.pos - DVec3::new(3.0, 5.0, 0.0);
        assert_eq!(look(&mut c.net, &all, 0).koll, Koll::Crossing(c.a));
    }
}

/// §1.6
#[test]
fn the_path_with_the_higher_rule_priority_goes_first() {
    for (prio_a, goes) in [(192, true), (128, false), (64, false)] {
        let mut c = crossroads();
        c.net.path_mut(c.a).unwrap().rule.priority = prio_a;
        let all = two_arriving(&mut c);
        assert_eq!(
            look(&mut c.net, &all, 0).koll == Koll::Free,
            goes,
            "{prio_a}"
        );
    }
}

/// §1.6: indicator value 2 marks the turn across in right-hand traffic, 3 in left-hand.
#[test]
fn a_path_without_indicator_goes_before_a_crossing_path_marked_as_turning_across() {
    for (lht, blinker_b, blinker_a, goes) in [
        (false, 2, 0, true),
        (false, 2, 1, true),
        (false, 2, 2, false),
        (false, 3, 0, false),
        (true, 3, 0, true),
        (true, 2, 0, false),
    ] {
        let mut c = crossroads();
        c.net.lht = lht;
        c.net.path_mut(c.a).unwrap().blinker = blinker_a;
        c.net.path_mut(c.b).unwrap().blinker = blinker_b;
        let all = two_arriving(&mut c);
        let free = look(&mut c.net, &all, 0).koll == Koll::Free;
        assert_eq!(free, goes, "lht {lht}, b {blinker_b}, a {blinker_a}");
    }
}

/// §1.6
#[test]
fn a_road_path_never_goes_before_a_rail_path_by_the_indicator_rule() {
    let mut c = crossroads_of(TYP_ROAD, TYP_RAIL);
    c.net.path_mut(c.b).unwrap().blinker = 2;
    let all = two_arriving(&mut c);
    assert_eq!(look(&mut c.net, &all, 0).koll, Koll::Crossing(c.a));
}

/// §1.6
#[test]
fn an_emergency_vehicle_has_the_right_of_way() {
    let mut c = crossroads();
    let mut all = two_arriving(&mut c);
    all[0].emergency = true;
    assert_eq!(look(&mut c.net, &all, 0).koll, Koll::Free);
}

/// §1.6: only the player's vehicle notes that an emergency vehicle holds the crossing path.
#[test]
fn a_pushed_vehicle_goes_unless_it_is_the_player_meeting_an_emergency_vehicle() {
    for (driver, other_emergency, goes) in [
        (Driver::Random, true, true),
        (Driver::Player, false, true),
        (Driver::Player, true, false),
    ] {
        let mut c = crossroads();
        let mut all = two_arriving(&mut c);
        all[0].pushed = 0.0;
        all[0].veh_type = driver;
        all[1].emergency = other_emergency;
        let free = look(&mut c.net, &all, 0).koll == Koll::Free;
        assert_eq!(free, goes, "{driver:?}, {other_emergency}");
    }
}

/// §1.6
#[test]
fn a_body_in_its_crossing_stretch_reserves_with_type_2_and_stops_even_the_priority_path() {
    let mut c = crossroads();
    c.net.path_mut(c.a).unwrap().rule.priority = 192;
    let mut all = vec![body(&c.net, 1, c.lead_a, 78.0), body(&c.net, 2, c.b, 5.0)];
    c.net.add_occupancy(&mut all[1]);
    assert!(all[1].on_crossing);
    look(&mut c.net, &all, 1);
    assert_eq!(c.net.reservation(ActorId(2), c.b), Some(2));
    assert_eq!(look(&mut c.net, &all, 0).koll, Koll::Crossing(c.a));
}

/// §1.6
#[test]
fn a_body_already_in_the_crossing_stretch_does_not_stop_for_a_reservation() {
    let mut c = crossroads();
    let mut all = two_arriving(&mut c);
    all[0] = body(&c.net, 1, c.a, 3.0);
    c.net.add_occupancy(&mut all[0]);
    assert!(all[0].on_crossing);
    let out = look(&mut c.net, &all, 0);
    assert_eq!(out.koll, Koll::Free);
    assert_eq!(c.net.reservation(ActorId(1), c.a), Some(0));
}

/// §1.6
#[test]
fn the_current_path_is_let_go_once_the_rear_is_past_the_crossing_stretch() {
    for (z, held) in [(13.4, true), (13.6, false)] {
        let mut c = crossroads();
        c.net.path_mut(c.a).unwrap().crossing_max = 11.5;
        let all = vec![body(&c.net, 1, c.a, z)];
        look(&mut c.net, &all, 0);
        assert_eq!(c.net.reservation(ActorId(1), c.a).is_some(), held, "{z}");
    }
}

/// §1.7
#[test]
fn a_pedestrian_skips_crossing_footpaths_and_waits_for_a_car() {
    let ped = LookRequest {
        max_dist: 10.0,
        reserve_paths: true,
        ped: true,
    };
    for (typ_b, koll_is_free) in [(TYP_FOOT, true), (TYP_ROAD, false)] {
        let mut c = crossroads_of(TYP_FOOT, typ_b);
        let all = vec![
            body(&c.net, 1, c.lead_a, 96.0),
            body(&c.net, 2, c.lead_b, 78.0),
        ];
        look(&mut c.net, &all, 1);
        let out = street_conditions(&mut c.net, &all[..], &all[0], &ped, &mut NoHooks);
        assert_eq!(out.koll == Koll::Free, koll_is_free, "{typ_b}");
    }
}

/// §1.7
#[test]
fn a_car_gives_way_to_a_pedestrian_who_reserved_the_footpath_first() {
    let mut c = crossroads_of(TYP_ROAD, TYP_FOOT);
    let all = two_arriving(&mut c);
    assert_eq!(look(&mut c.net, &all, 0).koll, Koll::Crossing(c.a));
}

/// §1.6
#[test]
fn a_closed_path_ahead_ends_the_free_distance_at_its_start() {
    for state in [1, 2, 3, 4] {
        let mut c = crossroads();
        c.net.path_mut(c.a).unwrap().blockiert = state;
        let all = vec![body(&c.net, 1, c.lead_a, 78.0)];
        let out = look(&mut c.net, &all, 0);
        assert_eq!(
            (out.freedist, out.koll),
            (20.0, Koll::Closed(c.a)),
            "{state}"
        );
        assert_eq!(c.net.reservation(ActorId(1), c.a), None);
    }
}

/// §1.6
#[test]
fn a_red_path_the_front_has_reached_stops_only_the_player() {
    for (driver, state, closed) in [
        (Driver::Random, 1, false),
        (Driver::Timetable, 3, false),
        (Driver::Player, 1, true),
        (Driver::Random, 2, true),
    ] {
        let mut c = crossroads();
        c.net.path_mut(c.a).unwrap().blockiert = state;
        let mut all = vec![body(&c.net, 1, c.a, 0.0)];
        all[0].veh_type = driver;
        let out = look(&mut c.net, &all, 0);
        assert_eq!(out.koll == Koll::Closed(c.a), closed, "{driver:?} {state}");
    }
}

/// §1.6
#[test]
fn an_emergency_vehicle_drives_through_a_closed_path_with_its_siren() {
    for pushed in [false, true] {
        let mut c = crossroads();
        c.net.path_mut(c.a).unwrap().blockiert = 1;
        let mut all = vec![body(&c.net, 1, c.lead_a, 78.0)];
        all[0].emergency = !pushed;
        all[0].pushed = if pushed { 0.0 } else { -1.0 };
        let out = look(&mut c.net, &all, 0);
        assert_eq!((out.koll, out.siren), (Koll::Free, true));
    }
}

/// §1.6
#[test]
fn a_light_is_asked_for_within_its_approach_distance_and_on_every_rail_path() {
    let mut c = crossroads();
    c.net.path_mut(c.a).unwrap().light = Some(LightLink {
        index: 0,
        approach_dist: Some(30.0),
    });
    let mut all = vec![body(&c.net, 1, c.lead_a, 60.0)];
    look(&mut c.net, &all, 0);
    assert!(!c.net.path(c.a).unwrap().request);
    all[0].path_pos.z = 78.0;
    look(&mut c.net, &all, 0);
    assert!(c.net.path(c.a).unwrap().request);
    let mut rail = crossroads_of(TYP_RAIL, TYP_ROAD);
    let all = vec![body(&rail.net, 1, rail.lead_a, 78.0)];
    look(&mut rail.net, &all, 0);
    assert!(rail.net.path(rail.a).unwrap().request);
}

/// §1.6
#[test]
fn the_walk_goes_no_further_than_the_path_that_reaches_max_dist() {
    let mut c = crossroads();
    let me = body(&c.net, 1, c.lead_a, 50.0);
    let req = LookRequest {
        max_dist: 10.0,
        ..LOOK
    };
    let out = street_conditions(&mut c.net, &[me.clone()][..], &me, &req, &mut NoHooks);
    assert_eq!(out.steps.len(), 1);
    assert_eq!(out.freedist, 10.0);
}

/// §1.6: a body driving against its path leaves it by `previous`.
#[test]
fn a_body_driving_against_its_path_walks_the_previous_links() {
    let mut c = crossroads();
    let mut me = body(&c.net, 1, c.a, 5.0);
    me.reverse = true;
    me.place(&c.net);
    let out = street_conditions(&mut c.net, &[me.clone()][..], &me, &LOOK, &mut NoHooks);
    let walked: Vec<(PathId, bool, f32)> =
        out.steps.iter().map(|s| (s.id, s.reverse, s.d)).collect();
    assert_eq!(walked, [(c.a, true, -17.0), (c.lead_a, true, 3.0)]);
}

/// §1.6
#[test]
fn random_traffic_looks_ahead_on_every_eighth_frame_by_its_id() {
    let c = crossroads();
    let mut me = body(&c.net, 13, c.lead_a, 0.0);
    let due: Vec<u32> = (0..20).filter(|f| due_this_frame(&me, *f)).collect();
    assert_eq!(due, [5, 13]);
    me.veh_type = Driver::Timetable;
    assert!((0..20).all(|f| due_this_frame(&me, f)));
}

/// §1.6, for part 3: a hook chooses the way at a fork and may shorten the free distance.
#[test]
fn hooks_choose_the_link_and_see_every_path_of_the_walk() {
    struct Second(Vec<PathId>);
    impl LookHooks for Second {
        fn choose_link(
            &mut self,
            _: &Network,
            _: &PathInfo,
            _: &PathStep,
            links: &[PathLink],
        ) -> Option<usize> {
            links.len().checked_sub(1)
        }
        fn on_path(&mut self, _: &Network, _: &PathInfo, step: &PathStep, out: &mut LookAhead) {
            self.0.push(step.id);
            out.freedist = out.freedist.min(step.d + 40.0);
        }
    }
    let mut net = Network::new();
    let tile = net.tile((0, 0));
    let fork = [
        object_path(0.0, 0.0, 0.0, 10.0),
        object_path(0.0, 10.0, -20.0, 10.0),
        object_path(0.0, 10.0, 20.0, 10.0),
    ];
    let ids: Vec<PathId> = fork
        .iter()
        .enumerate()
        .map(|(i, p)| net.add_object(tile, i as i64, DVec3::ZERO, 0.0, &[*p], &[], None)[0])
        .collect();
    net.post_calc();
    let me = body(&net, 1, ids[0], 2.0);
    let mut hooks = Second(Vec::new());
    let out = street_conditions(&mut net, &[me.clone()][..], &me, &LOOK, &mut hooks);
    assert_eq!(hooks.0, [ids[0], ids[2]]);
    assert_eq!(out.freedist, 36.0);
}
