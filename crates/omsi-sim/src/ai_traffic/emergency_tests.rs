//! Emergency vehicles run headless (`emergency`): the red light, who goes ahead of whom at a
//! junction, the vehicles it urges on, and its speed.

use super::bus_service::AiTimetable;
use super::emergency::*;
use super::scenario_tests::{Fixture, crossroads, snapshot, street};
use super::*;
use crate::ai_traffic::setup::RandomTypes;
use crate::traffic::{LaneBuilder, LaneKey, TrafficLightController};

/// Traffic on `net` with `lights` light programs of one light each (all green at first).
fn sim(f: &Fixture, mut net: Network, lights: usize) -> TrafficSim {
    net.build_grid();
    net.compute_reach();
    let random = RandomTypes {
        types: Vec::new(),
        groups: Vec::new(),
        group_curves: false,
        group_uvg: Vec::new(),
        uvg_defaults: Vec::new(),
    };
    let ctls = (0..lights)
        .map(|_| TrafficLightController::new(vec![vec![(6, 1000.0)]], 0.0))
        .collect();
    TrafficSim::assemble(
        &f.dir,
        net,
        random,
        ctls,
        HashMap::new(),
        (Vec::new(), Vec::new()),
        Vec::new(),
        (1.0, 0),
        0,
    )
}

/// Light `c` shows `state` from now on (6 green, 0 red).
fn show(t: &mut TrafficSim, c: usize, state: i32) {
    t.lights[c].lights[0] = vec![(state, 1000.0)];
}

/// A car on `lane` at `s` driving at `v` (not slowed down for being placed), with id `id`.
fn car(t: &mut TrafficSim, f: &Fixture, lane: usize, s: f32, id: u64, v: f32) -> u64 {
    let vehicle = VehicleInstance::new(
        f.ty.clone(),
        crate::VehicleHost::new(crate::SimClock::default()),
    );
    t.place_car(
        vehicle,
        LaneKind::Street,
        lane,
        s,
        f.ty.clone(),
        0x9e37 * id + 1,
        None,
        Some(id),
        Some(v),
        None,
    );
    let c = t.cars.iter_mut().find(|c| c.id == id).unwrap();
    c.fresh = 0.0;
    c.state.speed = v;
    id
}

/// The same, its script claiming priority (`TrafficPriority`).
fn siren(t: &mut TrafficSim, f: &Fixture, lane: usize, s: f32, id: u64, v: f32) -> u64 {
    car(t, f, lane, s, id, v);
    set_priority(t, id, true);
    id
}

fn set_priority(t: &mut TrafficSim, id: u64, on: bool) {
    let c = t.cars.iter_mut().find(|c| c.id == id).unwrap();
    c.vehicle
        .set_engine_var("TrafficPriority", if on { 1.0 } else { 0.0 });
    // (a script that reads the warning has it among its variables)
    if c.vehicle.var("TrafficPriorityWarningNeeded").is_none() {
        c.vehicle
            .set_engine_var("TrafficPriorityWarningNeeded", 0.0);
    }
}

fn get(t: &TrafficSim, id: u64) -> &AiCar {
    t.cars
        .iter()
        .find(|c| c.id == id)
        .expect("the car is still there")
}

fn find(t: &TrafficSim, id: u64) -> Option<&AiCar> {
    t.cars.iter().find(|c| c.id == id)
}

fn step(t: &mut TrafficSim) {
    t.tick(super::fixed_step::SIM_DT, None);
}

fn ticks(t: &mut TrafficSim, secs: f32) {
    for _ in 0..(secs / super::fixed_step::SIM_DT).round() as usize {
        step(t);
    }
}

/// Holds car `id` where it is (a queue that does not move on).
fn hold_still(t: &mut TrafficSim, id: u64) {
    if let Some(c) = t.cars.iter_mut().find(|c| c.id == id) {
        c.state.speed = 0.0;
        c.state.max_speed_kmh = 0.0;
    }
}

/// Do two vehicles' bodies overlap?
fn any_overlap(t: &TrafficSim) -> Option<(u64, u64)> {
    let feet = t.footprints();
    for (a, fa) in feet.iter().enumerate() {
        for fb in feet.iter().skip(a + 1) {
            if fa.car != fb.car && fa.overlaps(fb, 0.05) {
                return Some((t.cars[fa.car].id, t.cars[fb.car].id));
            }
        }
    }
    None
}

/// The crossroads (`crossroads`: lanes 0..4 in from the south, west, north and east, 4..8
/// the junction's paths, 8..12 out) with lights: light 0 for the north-south paths, light 1
/// for the east-west ones.
fn signalled_crossroads(exit: f64) -> Network {
    let mut net = crossroads(exit);
    for (l, light) in [(4, 0), (6, 0), (5, 1), (7, 1)] {
        net.lanes[l].traffic_light = Some((light, 0));
    }
    net
}

/// Is car `c` in the middle of the crossroads (its body over the paths' middle 8 m)?
fn in_middle(c: &AiCar) -> bool {
    (4..8).contains(&c.state.lane) && c.state.s + c.state.front > 8.0 && c.state.s - c.tail < 16.0
}

/// Of the cars `ids`, never two on crossing paths in the middle at once.
fn one_movement(t: &TrafficSim) -> bool {
    let middle: Vec<usize> = t
        .cars
        .iter()
        .filter(|c| in_middle(c))
        .map(|c| c.state.lane - 4)
        .collect();
    middle
        .iter()
        .all(|a| middle.iter().all(|b| a == b || (a + 2) % 4 == *b))
}

#[test]
fn it_crosses_its_red_and_so_does_the_car_ahead_of_it() {
    let f = Fixture::new();
    let mut t = sim(&f, signalled_crossroads(150.0), 2);
    show(&mut t, 0, 0);
    let ahead = car(&mut t, &f, 0, 100.0, 2, 8.0);
    let e = siren(&mut t, &f, 0, 70.0, 1, 10.0);
    let follower = car(&mut t, &f, 0, 20.0, 3, 8.0);
    let other = car(&mut t, &f, 2, 100.0, 4, 8.0);
    let mut warned = false;
    for _ in 0..(30.0 / super::fixed_step::SIM_DT) as usize {
        step(&mut t);
        warned |=
            find(&t, e).is_some_and(|c| c.vehicle.var("TrafficPriorityWarningNeeded") == Some(1.0));
        assert!(any_overlap(&t).is_none());
    }
    assert!(warned);
    for id in [e, ahead] {
        assert!(
            find(&t, id).is_none_or(|c| c.state.lane == 8),
            "{id} did not cross the red"
        );
    }
    for id in [follower, other] {
        let c = get(&t, id);
        assert!(
            matches!(c.state.lane, 0 | 2) && c.state.speed < 0.1,
            "car {id} did not keep its red (lane {})",
            c.state.lane
        );
    }
}

#[test]
fn it_urges_on_the_whole_queue_ahead_but_no_one_farther_off() {
    let f = Fixture::new();
    let mut t = sim(&f, signalled_crossroads(300.0), 2);
    show(&mut t, 0, 0);
    let queue = [
        car(&mut t, &f, 0, 116.0, 2, 0.0),
        car(&mut t, &f, 0, 108.0, 3, 0.0),
        car(&mut t, &f, 0, 100.0, 4, 0.0),
    ];
    ticks(&mut t, 5.0);
    let e = siren(&mut t, &f, 0, 20.0, 1, 8.0);
    ticks(&mut t, 0.2);
    assert!(queue.iter().all(|&q| t.emergency.rank(q) == Rank::Normal));
    let mut urged = false;
    for _ in 0..(40.0 / super::fixed_step::SIM_DT) as usize {
        step(&mut t);
        urged |= queue.iter().all(|&q| t.emergency.rank(q) == Rank::Urged);
        assert!(any_overlap(&t).is_none());
    }
    assert!(urged);
    for id in queue.into_iter().chain([e]) {
        assert!(
            find(&t, id).is_none_or(|c| c.state.lane == 8),
            "{id} did not cross the red"
        );
    }
}

#[test]
fn a_car_is_urged_on_for_two_seconds_after_the_siren_is_off() {
    let f = Fixture::new();
    let mut t = sim(&f, two_way(), 0);
    let e = siren(&mut t, &f, 0, 50.0, 1, 8.0);
    let ahead = car(&mut t, &f, 0, 80.0, 2, 8.0);
    ticks(&mut t, 1.0);
    assert_eq!(t.emergency.rank(e), Rank::Siren);
    assert_eq!(t.emergency.rank(ahead), Rank::Urged);
    set_priority(&mut t, e, false);
    ticks(&mut t, URGE_HOLD - 0.2);
    assert_eq!(t.emergency.rank(e), Rank::Normal);
    assert_eq!(t.emergency.rank(ahead), Rank::Urged);
    ticks(&mut t, 0.4);
    assert_eq!(t.emergency.rank(ahead), Rank::Normal);
}

#[test]
fn crossing_traffic_on_green_waits_for_it_and_moves_off_after() {
    let f = Fixture::new();
    let mut t = sim(&f, signalled_crossroads(150.0), 2);
    show(&mut t, 0, 0);
    let e = siren(&mut t, &f, 0, 80.0, 1, 10.0);
    let cross = car(&mut t, &f, 1, 80.0, 2, 8.0);
    let mut held = false;
    let mut e_out_at = None;
    let mut cross_in_at = None;
    for k in 0..(50.0 / super::fixed_step::SIM_DT) as usize {
        step(&mut t);
        assert!(
            one_movement(&t),
            "two crossing movements in the middle at {:.1} s",
            t.time
        );
        assert!(any_overlap(&t).is_none());
        let Some(c) = find(&t, cross) else { break };
        held |= c.state.lane == 1 && c.yielding && c.yield_to == Some(e);
        if cross_in_at.is_none() && c.state.lane == 5 {
            cross_in_at = Some(k);
        }
        if e_out_at.is_none()
            && find(&t, e).is_some_and(|c| c.state.lane == 8 && c.state.s > c.tail + 0.5)
        {
            e_out_at = Some(k);
        }
    }
    assert!(held, "the cross traffic gave way at its green");
    let (e_out, cross_in) = (
        e_out_at.expect("the emergency vehicle got through"),
        cross_in_at.expect("the cross traffic moved off again"),
    );
    assert!(
        cross_in >= e_out,
        "the cross traffic went in before the emergency vehicle was out"
    );
}

#[test]
fn a_car_already_in_the_junction_clears_it_first() {
    let f = Fixture::new();
    let mut t = sim(&f, signalled_crossroads(150.0), 2);
    show(&mut t, 0, 0);
    // a car standing in the middle on the east-west path, across the emergency vehicle's
    let occupant = car(&mut t, &f, 5, 11.0, 2, 0.0);
    let e = siren(&mut t, &f, 0, 118.0, 1, 8.0);
    let mut e_waited = false;
    let hold = (12.0 / super::fixed_step::SIM_DT) as usize;
    for k in 0..(40.0 / super::fixed_step::SIM_DT) as usize {
        if k < hold {
            hold_still(&mut t, occupant);
        } else if k == hold {
            t.cars
                .iter_mut()
                .find(|c| c.id == occupant)
                .unwrap()
                .state
                .max_speed_kmh = 50.0;
        }
        step(&mut t);
        assert!(any_overlap(&t).is_none(), "bodies met at {:.1} s", t.time);
        e_waited |= k < hold && get(&t, e).state.speed < 0.2;
    }
    assert!(
        e_waited,
        "the emergency vehicle waited for the car in the junction"
    );
    assert!(
        find(&t, occupant).is_none_or(|c| c.state.lane == 9),
        "the car in the junction drove out"
    );
    assert!(
        find(&t, e).is_none_or(|c| c.state.lane == 8),
        "the emergency vehicle got through after it"
    );
}

#[test]
fn two_emergency_vehicles_on_crossing_ways_both_get_through() {
    let f = Fixture::new();
    let mut t = sim(&f, crossroads(150.0), 0);
    siren(&mut t, &f, 0, 112.0, 7, 8.0);
    siren(&mut t, &f, 1, 112.0, 4, 8.0);
    for _ in 0..(40.0 / super::fixed_step::SIM_DT) as usize {
        step(&mut t);
        assert!(one_movement(&t), "both in the middle at {:.1} s", t.time);
    }
    for id in [4, 7] {
        assert!(
            find(&t, id).is_none_or(|c| c.state.lane >= 8),
            "{id} got through"
        );
    }
}

#[test]
fn a_timetable_bus_with_traffic_priority_has_no_active_drive() {
    let f = Fixture::new();
    let mut t = sim(&f, signalled_crossroads(150.0), 2);
    show(&mut t, 0, 0);
    let ahead = car(&mut t, &f, 0, 110.0, 2, 6.0);
    let setup = BusSetup {
        route: vec![0, 4, 8],
        stops: Vec::new(),
        number: None,
        hof: None,
        timetable: AiTimetable {
            line: String::new(),
            terminus: String::new(),
            stops: Vec::new(),
        },
    };
    let vehicle = VehicleInstance::new(
        f.ty.clone(),
        crate::VehicleHost::new(crate::SimClock::default()),
    );
    let bus = t.place_car(
        vehicle,
        LaneKind::Street,
        0,
        80.0,
        f.ty.clone(),
        0x77,
        None,
        Some(1),
        Some(8.0),
        Some(setup),
    );
    set_priority(&mut t, bus, true);
    // a car of the random traffic with the same variable is on an active drive
    let e = siren(&mut t, &f, 2, 20.0, 3, 8.0);
    assert!(!active(get(&t, bus)) && active(get(&t, e)));
    for _ in 0..(20.0 / super::fixed_step::SIM_DT) as usize {
        step(&mut t);
        assert_eq!(t.emergency.rank(ahead), Rank::Normal);
        assert!(!get(&t, bus).state.priority_drive);
    }
    assert_eq!(
        get(&t, bus).state.lane,
        0,
        "the timetable bus kept to its red"
    );
}

#[test]
fn it_stands_behind_the_queue_on_a_full_exit() {
    let f = Fixture::new();
    let mut t = sim(&f, crossroads(14.0), 0);
    let front = car(&mut t, &f, 8, 10.0, 2, 0.0);
    let second = car(&mut t, &f, 8, 3.0, 3, 0.0);
    let e = siren(&mut t, &f, 0, 90.0, 1, 8.0);
    for _ in 0..(180.0 / super::fixed_step::SIM_DT) as usize {
        hold_still(&mut t, front);
        hold_still(&mut t, second);
        step(&mut t);
        assert!(any_overlap(&t).is_none());
    }
    let c = get(&t, e);
    assert!(
        c.state.lane == 4 && c.state.speed < 0.1,
        "it does not stand behind the queue (lane {} s {:.1})",
        c.state.lane,
        c.state.s
    );
}

#[test]
fn it_never_crosses_an_occupied_pedestrian_crossing() {
    let f = Fixture::new();
    let mut net = signalled_crossroads(150.0);
    // a footpath of the junction object across the northbound path, 4 m past the middle
    let mut walk = LaneBuilder::arc(
        DVec3::new(-10.0, 4.0, 0.0),
        90.0,
        20.0,
        0.0,
        0.0,
        LaneKind::Sidewalk,
        2.0,
    );
    walk.source = 2;
    walk.key = Some(LaneKey {
        tile: (0, 0),
        id: 1,
        path: 20,
    });
    net.lanes.push(walk);
    let walk = net.lanes.len() - 1;
    net.link(1.5);
    let mut t = sim(&f, net, 2);
    show(&mut t, 0, 0);
    assert!(
        t.net.walks[4].iter().any(|w| w.0 == walk),
        "the footpath crosses the path"
    );
    t.walkers = vec![(walk, 11.75, false)];
    let e = siren(&mut t, &f, 0, 90.0, 1, 10.0);
    for _ in 0..(30.0 / super::fixed_step::SIM_DT) as usize {
        step(&mut t);
        let c = get(&t, e);
        assert!(
            c.state.lane == 0 || (c.state.lane == 4 && c.state.s + c.state.front < 16.0 - 2.0),
            "it drove onto the crossing (lane {} s {:.1})",
            c.state.lane,
            c.state.s
        );
    }
    t.walkers.clear();
    ticks(&mut t, 15.0);
    assert!(
        find(&t, e).is_none_or(|c| c.state.lane == 8),
        "it went on once the crossing was clear"
    );
}

#[test]
fn it_and_the_car_ahead_of_it_have_no_limit_but_their_own() {
    let f = Fixture::new();
    let run = |on: bool| {
        let mut road = street(DVec3::ZERO, 0.0, 3000.0);
        road.speed_limit_kmh = 50.0;
        let mut net = Network {
            lanes: vec![road],
            ..Default::default()
        };
        net.link(1.5);
        let mut t = sim(&f, net, 0);
        let e = car(&mut t, &f, 0, 10.0, 1, 13.0);
        let ahead = car(&mut t, &f, 0, 40.0, 2, 13.0);
        set_priority(&mut t, e, on);
        for c in &mut t.cars {
            c.state.max_speed_kmh = 90.0;
        }
        ticks(&mut t, 110.0);
        [e, ahead].map(|id| get(&t, id).state.speed * 3.6)
    };
    let drive = run(true);
    assert!(drive.iter().all(|&v| v > 60.0), "{drive:?}");
    let plain = run(false);
    assert!(plain.iter().all(|&v| v < 58.0), "{plain:?}");
}

/// An emergency vehicle and four cars at the crossroads, placed in `order` (with fixed ids).
fn emergency_crossroads(f: &Fixture, order: &[usize]) -> TrafficSim {
    let mut t = sim(f, signalled_crossroads(400.0), 2);
    show(&mut t, 0, 0);
    let cars = [
        (0, 80.0, true),
        (0, 120.0, false),
        (1, 110.0, false),
        (2, 115.0, false),
        (3, 100.0, false),
    ];
    for &k in order {
        let (lane, s, e) = cars[k];
        if e {
            siren(&mut t, f, lane, s, 100 + k as u64, 9.0);
        } else {
            car(&mut t, f, lane, s, 100 + k as u64, 7.0);
        }
    }
    t
}

#[test]
fn an_emergency_scene_drives_the_same_at_any_frame_rate_and_in_any_order() {
    let f = Fixture::new();
    let run_at = |fps: f32, order: &[usize]| {
        let mut t = emergency_crossroads(&f, order);
        for _ in 0..(25.0 * fps).round() as usize {
            t.advance(1.0 / fps, None);
        }
        snapshot(&t)
    };
    let a = run_at(60.0, &[0, 1, 2, 3, 4]);
    assert_eq!(a, run_at(30.0, &[0, 1, 2, 3, 4]));
    assert_eq!(a, run_at(144.0, &[0, 1, 2, 3, 4]));
    assert_eq!(a, run_at(60.0, &[4, 2, 0, 3, 1]));
    // (and the emergency vehicle did get through)
    assert!(a.iter().any(|c| c.0 == 100 && c.1 == 8), "{a:?}");
}

#[test]
fn the_warning_is_for_a_vehicle_close_ahead_not_one_far_off() {
    let f = Fixture::new();
    let mut road = street(DVec3::ZERO, 0.0, 1000.0);
    road.speed_limit_kmh = 50.0;
    let mut net = Network {
        lanes: vec![road],
        ..Default::default()
    };
    net.link(1.5);
    let mut t = sim(&f, net, 0);
    let e = siren(&mut t, &f, 0, 100.0, 1, 0.0);
    let ahead = car(&mut t, &f, 0, 200.0, 2, 0.0);
    for _ in 0..10 {
        hold_still(&mut t, e);
        hold_still(&mut t, ahead);
        step(&mut t);
    }
    assert_eq!(
        get(&t, e).vehicle.var("TrafficPriorityWarningNeeded"),
        Some(0.0),
        "a car 95 m ahead"
    );
    t.cars.iter_mut().find(|c| c.id == ahead).unwrap().state.s = 140.0;
    for _ in 0..10 {
        hold_still(&mut t, e);
        hold_still(&mut t, ahead);
        step(&mut t);
    }
    assert_eq!(
        get(&t, e).vehicle.var("TrafficPriorityWarningNeeded"),
        Some(1.0),
        "a car 35 m ahead"
    );
}

/// A road with a lane each way: lane 0 north along x = 0, lane 1 south 3.5 m to the west.
fn two_way() -> Network {
    let mut net = Network {
        lanes: vec![
            street(DVec3::ZERO, 0.0, 1500.0),
            street(DVec3::new(-3.5, 1500.0, 0.0), 180.0, 1500.0),
        ],
        ..Default::default()
    };
    net.link(1.5);
    net
}
#[test]
fn the_players_and_a_lan_players_emergency_vehicles_urge_on_the_car_ahead() {
    let f = Fixture::new();
    for lan in [false, true] {
        let mut t = sim(&f, two_way(), 0);
        let near = car(&mut t, &f, 0, 120.0, 2, 8.0);
        let far = car(&mut t, &f, 0, 240.0, 3, 8.0);
        let bus: PlayerBox = (DVec3::new(0.0, 80.0, 0.0), 0.0, 6.0, 1.25, 8.0);
        if lan {
            t.others = vec![(5, bus)];
            t.other_priority = [5].into_iter().collect();
            step(&mut t);
        } else {
            t.player_priority = true;
            t.tick(super::fixed_step::SIM_DT, Some(bus));
        }
        assert_eq!(t.emergency.rank(near), Rank::Urged);
        assert_eq!(t.emergency.rank(far), Rank::Normal);
    }
}

/// #2431: the cross traffic does not wait for good for an emergency vehicle that stands
/// before the junction.
#[test]
fn a_standing_emergency_vehicle_does_not_keep_the_junction() {
    let f = Fixture::new();
    let mut t = sim(&f, signalled_crossroads(150.0), 2);
    show(&mut t, 0, 0);
    let e = siren(&mut t, &f, 0, 110.0, 1, 0.0);
    let cross = car(&mut t, &f, 1, 60.0, 2, 8.0);
    let mut through_at = None;
    for _ in 0..(40.0 / super::fixed_step::SIM_DT) as usize {
        hold_still(&mut t, e);
        step(&mut t);
        if through_at.is_none() && find(&t, cross).is_none_or(|c| c.state.lane == 9) {
            through_at = Some(t.time);
        }
    }
    let at = through_at.expect("the cross traffic went on its green");
    assert!(at < 20.0, "the cross traffic waited until {at:.1} s");
}

/// A car whose way through the junction meets nothing of the emergency vehicle's (the
/// oncoming traffic going straight on beside it) is not held at its entry.
#[test]
fn a_car_whose_way_meets_nothing_of_its_way_is_not_held() {
    let f = Fixture::new();
    let mut t = sim(&f, crossroads(150.0), 0);
    let e = siren(&mut t, &f, 0, 110.0, 1, 6.0);
    // from the north, straight on south (lane 6 runs beside lane 4 the other way)
    let oncoming = car(&mut t, &f, 2, 120.0, 2, 6.0);
    assert!(
        !t.net.crossings[4].iter().any(|c| c.other == 6),
        "the scene's two ways do not meet"
    );
    let mut held = false;
    for _ in 0..(15.0 / super::fixed_step::SIM_DT) as usize {
        step(&mut t);
        held |= find(&t, oncoming).is_some_and(|c| c.yield_to == Some(e));
    }
    assert!(!held, "the oncoming car waited for the emergency vehicle");
}
