//! Vehicles driving over small hand-built networks (docs/OMSI_TRAFFIC.md §3).

use super::drive_tests::{World, car, road};
use super::*;

/// The gap from the front of `a` to the rear of `b`, both on one path.
fn gap(a: &Vehicle, b: &Vehicle) -> f32 {
    (b.info.path_pos.z + b.info.z_b) - (a.info.path_pos.z + a.info.z_f)
}

fn follower_and_standing_leader(visible: bool) -> (World, [Vehicle; 2]) {
    let (net, ids) = road(&[(1000.0, 0.0)], &[0.0]);
    let w = World::new(net);
    let mut all = [
        car(&w.net, 8, ids[0][0], 100.0),
        car(&w.net, 9, ids[0][0], 300.0),
    ];
    all[0].visible = visible;
    all[1].mode = PaiMode::Off;
    (w, all)
}

/// §3.5, §3.9
#[test]
fn a_car_follows_another_and_stops_between_one_and_two_metres_behind_it() {
    let (mut w, mut all) = follower_and_standing_leader(true);
    let mut top = 0.0f32;
    w.run(&mut all, 90.0, |all| {
        top = top.max(all[0].tacho);
        false
    });
    assert!(top > 50.0 && top < 58.0, "{top}");
    assert_eq!(all[0].info.veloc, 0.0);
    assert!(all[0].stop && all[0].info.waitmode);
    let g = gap(&all[0], &all[1]);
    assert!(g > 1.0 && g < 2.0, "{g}");
    assert_eq!(all[0].info.path_pos.x, 0.0);
}

/// §3.5, §3.10
#[test]
fn out_of_sight_it_stops_one_metre_behind() {
    let (mut w, mut all) = follower_and_standing_leader(false);
    w.run(&mut all, 90.0, |_| false);
    let g = gap(&all[0], &all[1]);
    assert!((g - 1.0).abs() < 0.05, "{g}");
}

/// §3.2
#[test]
fn a_car_slows_for_a_curve_and_speeds_up_after_it() {
    let (net, ids) = road(&[(300.0, 0.0), (60.0, 30.0), (300.0, 0.0)], &[0.0]);
    let (lead, bend, after) = (ids[0][0], ids[1][0], ids[2][0]);
    let mut w = World::new(net);
    let mut all = [car(&w.net, 8, lead, 10.0)];
    let limit = planned(3.6 * (1.5f32 * 30.0).sqrt(), 0.0);
    let (mut before, mut entering, mut in_bend, mut leaving) = (0.0f32, 0.0f32, 999.0f32, 0.0f32);
    w.run(&mut all, 120.0, |all| {
        let v = &all[0];
        let z = v.info.path_pos.z;
        if v.info.path == lead && z < 150.0 {
            before = before.max(v.tacho);
        } else if v.info.path == bend {
            if entering == 0.0 {
                entering = v.tacho;
            }
            in_bend = in_bend.min(v.tacho);
        } else if v.info.path == after {
            leaving = leaving.max(v.tacho);
        }
        v.lost.is_some()
    });
    assert!(before > 50.0, "{before}");
    assert!(
        entering < limit * 1.2 && entering > limit * 0.8,
        "{entering} {limit}"
    );
    assert!(in_bend < limit * 1.1, "{in_bend}");
    assert!(leaving > 50.0, "{leaving}");
    assert_eq!(all[0].lost, Some(Lost::EndOfNetwork));
}

/// §3.2, §2.5
#[test]
fn a_car_reaches_the_end_of_the_network_at_50_kmh_and_is_reported_lost() {
    let (mut net, ids) = road(&[(600.0, 0.0)], &[0.0]);
    net.maxspeed = 80.0;
    let mut w = World::new(net);
    let mut all = [car(&w.net, 8, ids[0][0], 10.0)];
    let mut top = 0.0f32;
    let mut stood = false;
    w.run(&mut all, 120.0, |all| {
        top = top.max(all[0].tacho);
        stood |= all[0].stop;
        all[0].lost.is_some()
    });
    assert!(top > 80.0, "{top}");
    assert!(!stood);
    assert_eq!(all[0].lost, Some(Lost::EndOfNetwork));
    assert!(
        all[0].tacho > 46.0 && all[0].tacho < 60.0,
        "{}",
        all[0].tacho
    );
    assert!(w.net.held_by(ActorId(8)).is_empty());
    let frozen = all[0].info.path_pos;
    w.run(&mut all, 1.0, |_| false);
    assert_eq!(all[0].info.path_pos, frozen);
}

/// §3.8
#[test]
fn a_car_changes_to_the_lane_whose_line_is_less_than_half_as_full() {
    let (net, ids) = road(&[(1000.0, 0.0)], &[-1.75, 1.75]);
    let (left, right) = (ids[0][0], ids[0][1]);
    let mut w = World::new(net);
    w.dens.rel.insert(right, (1.0, 1.0));
    w.dens.rel.insert(left, (0.3, 0.3));
    let mut all = [car(&w.net, 8, right, 10.0)];
    all[0].info.spurwechsel_auto = true;
    let (mut asked, mut switched) = (None, None);
    let mut indicated = false;
    let start = w.now;
    let mut clock = start;
    w.run(&mut all, 25.0, |all| {
        clock += 0.05;
        let i = &all[0].info;
        if asked.is_none() && i.spurwechsel == -1 {
            asked = Some(clock - start);
        }
        if switched.is_none() && i.path == left {
            switched = Some(clock - start);
        }
        indicated |= i.path == left && i.blinker == 2;
        false
    });
    let (asked, switched) = (asked.unwrap(), switched.unwrap());
    assert!(asked < 0.1, "{asked}");
    assert!(
        switched - asked >= 1.0 && switched - asked < 1.5,
        "{switched}"
    );
    assert!(indicated);
    assert_eq!(w.dens.moved, [(right, left)]);
    let i = &all[0].info;
    assert_eq!(
        (i.path, i.spurwechsel, i.rel_pos_error, i.blinker),
        (left, 0, 0, 0)
    );
    assert!((i.path_pos.x + 1.75).abs() < 0.2, "{}", i.path_pos.x);
    assert!(all[0].steering.hdg_ist.abs() < 1.0);
}

/// §3.8
#[test]
fn a_timetable_vehicle_switches_lane_where_its_track_list_says() {
    let (net, ids) = road(&[(150.0, 0.0), (400.0, 0.0)], &[-1.75, 1.75]);
    let (a_right, b_left, b_right) = (ids[0][1], ids[1][0], ids[1][1]);
    let mut w = World::new(net);
    w.dens.rel.insert(a_right, (1.0, 1.0));
    w.dens.rel.insert(b_right, (1.0, 1.0));
    let mut bus = car(&w.net, 3, a_right, 10.0);
    bus.info.veh_type = Driver::Timetable;
    bus.track = Some(TrackList {
        entries: vec![a_right, b_right, b_left],
        entry: 0,
    });
    let mut all = [bus];
    let mut seen = vec![a_right];
    let mut switched_at = None;
    w.run(&mut all, 30.0, |all| {
        let i = &all[0].info;
        if seen.last() != Some(&i.path) {
            seen.push(i.path);
            if i.path == b_left {
                switched_at = Some(i.path_pos.z);
            }
        }
        false
    });
    assert_eq!(seen, [a_right, b_right, b_left]);
    assert!(switched_at.unwrap() < 2.0);
    assert_eq!(all[0].track.as_ref().unwrap().entry, 2);
    assert!((all[0].info.path_pos.x + 1.75).abs() < 0.2);
    assert!(w.dens.moved.is_empty());
}
