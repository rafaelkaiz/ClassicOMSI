//! A pedestrian keeps to the height of the path they walk, as Omsi.exe has them: up the
//! stairs of a footbridge and over it, not along the road below.

use super::stuck_tests::{Bare, walker_on};
use super::*;

#[test]
fn a_pedestrian_climbs_the_footbridge_their_path_leads_over() {
    let mut net = Network::default();
    net.lanes.push(crate::traffic::LaneBuilder::polyline(
        vec![
            DVec3::new(0.0, 0.0, 0.1),
            DVec3::new(0.0, 10.0, 0.1),
            DVec3::new(0.0, 22.0, 6.0),
            DVec3::new(0.0, 80.0, 6.0),
        ],
        LaneKind::Sidewalk,
        2.5,
    ));
    net.link(1.5);
    let world = Bare::default();
    let (mut sim, traffic) = walker_on(net, &world);
    let mut z = sim.people[0].position.z;
    for _ in 0..15 * 60 {
        sim.tick_inner(1.0 / 15.0, &world, None, Some(&traffic));
        let p = sim.people[0].position;
        assert!(
            (p.z - z).abs() < 0.4,
            "from {z:.2} to {:.2} at y {:.1}",
            p.z,
            p.y
        );
        z = p.z;
        if p.y > 40.0 {
            break;
        }
    }
    let p = sim.people[0].position;
    assert!(p.y > 40.0, "still at y {:.1}", p.y);
    assert!((p.z - 6.0).abs() < 0.05, "at height {:.2}", p.z);
}

#[test]
fn a_vehicle_under_the_footbridge_does_not_push_who_walks_over_it() {
    let mut net = Network::default();
    net.lanes.push(crate::traffic::LaneBuilder::polyline(
        vec![DVec3::new(0.0, 0.0, 6.0), DVec3::new(0.0, 80.0, 6.0)],
        LaneKind::Sidewalk,
        2.5,
    ));
    net.link(1.5);
    let mut world = Bare::default();
    world.parked = Arc::new(vec![crate::collision::Obb::from_box(
        [2.5, 12.0, 3.0, 0.0, 0.0, 1.5],
        DVec3::new(0.5, 20.0, 0.0),
        90.0,
    )]);
    let (mut sim, traffic) = walker_on(net, &world);
    for _ in 0..15 * 40 {
        sim.tick_inner(1.0 / 15.0, &world, None, Some(&traffic));
        let p = sim.people[0].position;
        assert!(p.x.abs() < 1.0, "pushed to x {:.1} at y {:.1}", p.x, p.y);
        if p.y > 35.0 {
            assert!((p.z - 6.0).abs() < 0.05, "at height {:.2}", p.z);
            return;
        }
    }
    panic!("still at y {:.1}", sim.people[0].position.y);
}

#[test]
fn somebody_on_a_path_keeps_its_height_over_a_floor_further_than_a_step() {
    use super::mirror::figure_height;
    assert_eq!(figure_height(1.5, Some(0.0), true, false), 1.5);
    assert_eq!(figure_height(0.1, Some(0.25), true, false), 0.25);
    assert_eq!(figure_height(1.5, Some(0.0), false, false), 0.0);
    assert_eq!(figure_height(1.5, None, true, false), 1.5);
    assert_eq!(figure_height(0.2, Some(0.64), true, false), 0.64);
    assert_eq!(figure_height(0.2, Some(6.0), true, false), 0.2);
    assert_eq!(figure_height(6.2, Some(4.3), true, true), 4.3);
    assert_eq!(figure_height(6.2, Some(4.3), true, false), 6.2);
}
