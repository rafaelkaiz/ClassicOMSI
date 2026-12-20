//! A car waiting before a crossing lets a pedestrian over; one standing on it does not.

use super::*;

fn crosses(center_x: f64, heading: f64) -> bool {
    let mut net = Network::default();
    for (points, kind) in [
        ([(0.0, 0.0), (0.0, 8.0)], LaneKind::Sidewalk),
        ([(-60.0, 4.0), (60.0, 4.0)], LaneKind::Street),
    ] {
        let points = points.map(|(x, y)| DVec3::new(x, y, 0.0)).to_vec();
        net.lanes
            .push(crate::traffic::LaneBuilder::polyline(points, kind, 2.5));
    }
    net.link(1.5);
    let mut ped = PedNet::build(&net);
    let mut sim = PeopleSim::new(Path::new("/nonexistent"), 0);
    let center = DVec2::new(center_x, 4.0);
    sim.scratch.blocks = vec![Block {
        center,
        half: DVec2::new(1.25, 6.0),
        heading,
        vel: DVec2::ZERO,
        level: 0.0,
    }];
    sim.scratch.file_blocks();
    let over = Leg {
        lane: 0,
        a: 0.0,
        b: 8.0,
    };
    let cars = [(center, DVec2::ZERO, 6.0)];
    sim.may_cross(Some(&mut ped), &net, &over, None, &cars, 1.2, 0.0)
        .is_ok()
}

#[test]
fn a_standing_vehicle_holds_a_pedestrian_only_where_it_covers_the_crossing() {
    assert!(
        crosses(-7.0, std::f64::consts::FRAC_PI_2),
        "it waits a metre before the crossing"
    );
    assert!(
        !crosses(-5.0, std::f64::consts::FRAC_PI_2),
        "its front is over the crossing"
    );
    assert!(crosses(-3.0, 0.0), "it stands across the road beside it");
}

#[test]
fn a_vehicle_with_no_way_round_it_does_not_hold_a_pedestrian_for_good() {
    let mut net = Network::default();
    net.lanes.push(crate::traffic::LaneBuilder::polyline(
        vec![DVec3::new(0.0, 0.0, 0.0), DVec3::new(0.0, 200.0, 0.0)],
        LaneKind::Sidewalk,
        2.5,
    ));
    net.link(1.5);
    let mut world = stuck_tests::Bare::default();
    world.parked = Arc::new(vec![crate::collision::Obb {
        center: DVec2::new(0.0, 8.0),
        half: DVec2::new(60.0, 1.25),
        heading: 0.0,
        z0: 0.0,
        z1: 3.0,
        velocity: DVec2::ZERO,
        mass: 0.0,
        pole: None,
        id: 1,
    }]);
    let (mut sim, traffic) = stuck_tests::walker_on(net, &world);
    let mut walk = |seconds: f32| {
        for _ in 0..(seconds * 15.0) as usize {
            sim.tick_inner(1.0 / 15.0, &world, None, Some(&traffic));
        }
        sim.people[0].position.y
    };
    let waits = walk(10.0);
    assert!(waits < 6.75, "it waits before the vehicle: {waits}");
    let on = walk(20.0);
    assert!(on > 9.25, "it has got past the vehicle: {on}");
}
