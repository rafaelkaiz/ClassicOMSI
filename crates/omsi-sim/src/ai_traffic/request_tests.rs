//! Who asks a light for green, and from how far: a car standing at the line, a train
//! coming to a level crossing, a bus waiting beside one.

use super::scenario_tests::{Fixture, street, traffic};
use super::*;
use crate::traffic::LaneBuilder;

/// A road of `before` m to a light path of 10 m (light 0 of program 0), and a road on.
fn road_to_light(before: f64) -> Network {
    let mut lanes = vec![street(DVec3::new(0.0, -before, 0.0), 0.0, before)];
    let mut lit = street(DVec3::ZERO, 0.0, 10.0);
    lit.traffic_light = Some((0, 0));
    lanes.push(lit);
    lanes.push(street(DVec3::new(0.0, 10.0, 0.0), 0.0, 200.0));
    let mut net = Network {
        lanes,
        ..Default::default()
    };
    net.link(1.5);
    net
}

/// A track of `before` m to a crossing path of 8 m with light 0, and a track on.
fn track_to_crossing(before: f64) -> Network {
    let rail = |start: DVec3, length: f64| {
        LaneBuilder::arc(start, 0.0, length, 0.0, 0.0, LaneKind::Rail, 1.435)
    };
    let mut lit = rail(DVec3::ZERO, 8.0);
    lit.traffic_light = Some((0, 0));
    let lanes = vec![
        rail(DVec3::new(0.0, -before, 0.0), before),
        lit,
        rail(DVec3::new(0.0, 8.0, 0.0), 300.0),
    ];
    let mut net = Network {
        lanes,
        ..Default::default()
    };
    net.link(1.5);
    net
}

/// A track of `pieces` pieces of 25 m each to the crossing path of 8 m with light 0, and a
/// track on: the lanes in order, the crossing at `pieces`.
fn pieced_track(pieces: usize) -> Network {
    let rail = |start: DVec3, length: f64| {
        LaneBuilder::arc(start, 0.0, length, 0.0, 0.0, LaneKind::Rail, 1.435)
    };
    let before = 25.0 * pieces as f64;
    let mut lanes: Vec<crate::traffic::Lane> = (0..pieces)
        .map(|k| rail(DVec3::new(0.0, 25.0 * k as f64 - before, 0.0), 25.0))
        .collect();
    let mut lit = rail(DVec3::ZERO, 8.0);
    lit.traffic_light = Some((0, 0));
    lanes.push(lit);
    lanes.push(rail(DVec3::new(0.0, 8.0, 0.0), 300.0));
    let mut net = Network {
        lanes,
        ..Default::default()
    };
    net.link(1.5);
    net
}

/// One light, red for a long while, asking `approach` m before its line.
fn program(approach: Option<f32>) -> TrafficLightController {
    let mut c = TrafficLightController::new(vec![vec![(0, 400.0), (6, 20.0)]], 0.0);
    c.approach = vec![approach];
    c
}

/// A vehicle of its own type file: `head` is what the file says before its model.
fn vehicle_type(f: &Fixture, name: &str, head: &str) -> Arc<VehicleType> {
    let path = f.dir.join(name);
    std::fs::write(&path, format!("{head}[model]\nmodel.cfg\n")).unwrap();
    Arc::new(VehicleType::load_ai(&f.dir, &path).unwrap())
}

/// Put a vehicle of `ty` on `lane` with its front `gap` m before the end of that lane,
/// at `speed`.
fn place_front(
    t: &mut TrafficSim,
    ty: &Arc<VehicleType>,
    kind: LaneKind,
    lane: usize,
    gap: f32,
    speed: f32,
    seed: u64,
) -> u64 {
    let vehicle = VehicleInstance::new(
        ty.clone(),
        crate::VehicleHost::new(crate::SimClock::default()),
    );
    let id = t.place_car(
        vehicle,
        kind,
        lane,
        0.0,
        ty.clone(),
        seed,
        None,
        None,
        Some(speed),
        None,
    );
    let len = t.net.lanes[lane].length();
    let c = t.cars.iter_mut().find(|c| c.id == id).unwrap();
    c.state.s = len - gap - c.state.front;
    // (its way ahead from there, as it would have planned it driving up)
    c.state.plan_next(&t.net);
    id
}

/// Whether light 0 is asked after one step with the cars as they are.
fn asked(t: &mut TrafficSim) -> bool {
    t.tick(0.02, None);
    t.lights[0].request[0]
}

/// A track of 700 m forking into two crossing paths, light 0 straight on and light 1 on
/// the branch to the right.
fn forked_track() -> Network {
    let rail = |start: DVec3, length: f64, radius: f64| {
        LaneBuilder::arc(start, 0.0, length, radius, 0.0, LaneKind::Rail, 1.435)
    };
    let mut straight = rail(DVec3::ZERO, 10.0, 0.0);
    straight.traffic_light = Some((0, 0));
    let mut branch = rail(DVec3::ZERO, 10.0, 60.0);
    branch.traffic_light = Some((0, 1));
    let mut net = Network {
        lanes: vec![
            rail(DVec3::new(0.0, -700.0, 0.0), 700.0, 0.0),
            straight,
            branch,
        ],
        ..Default::default()
    };
    net.link(1.5);
    net
}

fn junction_with_a_second_light(cross_traffic_joins: bool) -> Network {
    let path = |start: DVec3, n: u16, light: (usize, usize)| {
        let mut lane = street(start, 0.0, 10.0);
        lane.source = 2;
        lane.key = Some(crate::traffic::LaneKey {
            tile: (0, 0),
            id: 10,
            path: n,
        });
        lane.traffic_light = Some(light);
        lane
    };
    let mut lanes = vec![
        street(DVec3::new(0.0, -100.0, 0.0), 0.0, 100.0),
        path(DVec3::ZERO, 0, (0, 0)),
        path(DVec3::new(0.0, 10.0, 0.0), 1, (0, 1)),
        street(DVec3::new(0.0, 20.0, 0.0), 0.0, 200.0),
    ];
    if cross_traffic_joins {
        lanes.push(street(DVec3::new(0.0, -30.0, 0.0), 0.0, 40.0));
    }
    let mut net = Network {
        lanes,
        ..Default::default()
    };
    net.link(1.5);
    net
}
