//! A pavement path the map gives one direction is walked that way only, as Omsi.exe does:
//! a signalled crossing with one path for each way is not entered from its far end.

use super::*;
use crate::traffic::{LaneBuilder, LaneKey};

fn path(net: &mut Network, id: i64, both: bool, from: (f64, f64), to: (f64, f64)) {
    let points = [from, to].map(|(x, y)| DVec3::new(x, y, 0.0)).to_vec();
    let back: Vec<DVec3> = points.iter().rev().copied().collect();
    for points in [Some(points), both.then_some(back)].into_iter().flatten() {
        let mut lane = LaneBuilder::polyline(points, LaneKind::Sidewalk, 2.0);
        lane.key = Some(LaneKey {
            tile: (0, 0),
            id,
            path: 0,
        });
        net.lanes.push(lane);
    }
}

fn ways_on(net: &Network, ped: &PedNet, came: &Leg) -> Vec<Leg> {
    let node = ped.end_node(net, came).unwrap();
    (0..8)
        .map(|pick| ped.next_leg(net, node, came, pick).unwrap())
        .collect()
}

#[test]
fn a_one_way_crossing_is_walked_in_its_direction_only() {
    let mut net = Network::default();
    path(&mut net, 1, true, (0.0, -20.0), (0.0, 0.0));
    path(&mut net, 2, false, (0.0, 0.0), (0.0, 10.0));
    path(&mut net, 3, true, (0.0, 10.0), (0.0, 30.0));
    path(&mut net, 4, true, (0.0, 10.0), (15.0, 10.0));
    net.link(1.5);
    let ped = PedNet::build(&net);
    assert!(one_way(&net, 2));
    assert!((0..net.lanes.len()).all(|l| l == 2 || !one_way(&net, l)));

    let up_to_it = Leg {
        lane: 0,
        a: 0.0,
        b: net.lanes[0].length(),
    };
    assert!(
        ways_on(&net, &ped, &up_to_it)
            .iter()
            .all(|l| l.lane == 2 && l.b > l.a)
    );
    let from_far_side = Leg {
        lane: 4,
        a: 0.0,
        b: net.lanes[4].length(),
    };
    let on = ways_on(&net, &ped, &from_far_side);
    assert!(on.iter().all(|l| l.lane != 2), "{on:?}");
}
