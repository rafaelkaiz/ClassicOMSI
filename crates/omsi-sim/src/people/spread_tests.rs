use super::stuck_tests::{Bare, walker_on};
use super::*;

fn net_of(paths: &[(DVec3, DVec3, LaneKind, f32)]) -> Network {
    let mut net = Network::default();
    for &(a, b, kind, density) in paths {
        let mut lane = crate::traffic::LaneBuilder::polyline(vec![a, b], kind, 2.5);
        lane.density = density;
        net.lanes.push(lane);
    }
    net.link(1.5);
    net
}

fn strollers(net: Network, density: f32) -> Vec<(usize, DVec3)> {
    let world = Bare::default();
    let (mut sim, traffic) = walker_on(net, &world);
    sim.people.clear();
    sim.max_people = 100;
    sim.density = density;
    let net = &traffic.net;
    let mut ped = PedNet::build(net);
    for _ in 0..40 {
        sim.populate_on_foot_with(&mut ped, &world, net, 1.0);
    }
    sim.people
        .iter()
        .filter_map(|p| match &p.state {
            State::Strolling(w) => Some((w.legs[w.leg].lane, p.position)),
            _ => None,
        })
        .collect()
}

fn pavements(n: usize, density: f32) -> Vec<(DVec3, DVec3, LaneKind, f32)> {
    (0..n)
        .map(|i| {
            let a = DVec3::new(
                (i % 12) as f64 * 70.0 - 385.0,
                (i / 12) as f64 * 70.0 - 385.0,
                0.0,
            );
            (a, a + DVec3::Y * 40.0, LaneKind::Sidewalk, density)
        })
        .collect()
}

#[test]
fn half_the_pool_strolls_over_the_nine_tiles_one_to_a_path() {
    let all = strollers(net_of(&pavements(144, 1.0)), 1.0);
    assert_eq!(all.len(), 50);
    let mut lanes: Vec<usize> = all.iter().map(|s| s.0).collect();
    lanes.sort_unstable();
    lanes.dedup();
    assert_eq!(lanes.len(), 50, "each on a path of their own");
    let far = all.iter().filter(|s| s.1.length() > 200.0).count();
    assert!(far > 25, "{far} of 50 further than 200 m");
}

#[test]
fn the_map_and_the_hour_say_how_many_stroll() {
    assert_eq!(strollers(net_of(&pavements(4, 1.0)), 1.0).len(), 4);
    assert_eq!(strollers(net_of(&pavements(4, 1.0)), 2.0).len(), 8);
    assert_eq!(strollers(net_of(&pavements(4, 2.0)), 1.0).len(), 8);
    assert_eq!(strollers(net_of(&pavements(4, 1.0)), 0.0).len(), 0);
    assert_eq!(strollers(net_of(&pavements(4, 0.0)), 1.0).len(), 0);
}

#[test]
fn nobody_is_put_on_a_crossing() {
    let mut paths = pavements(2, 1.0);
    let (a, b) = (paths[0].0, paths[0].1);
    let mid = (a + b) / 2.0;
    paths.push((
        mid - DVec3::X * 20.0,
        mid + DVec3::X * 20.0,
        LaneKind::Street,
        1.0,
    ));
    let on: Vec<usize> = strollers(net_of(&paths), 3.0)
        .iter()
        .map(|s| s.0)
        .collect();
    assert_eq!(on, [1, 1, 1]);
}
