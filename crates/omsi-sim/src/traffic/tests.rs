//! The traffic network's and the AI cars' tests (`super`: `crate::traffic`).

#[test]
fn platform_side_selects_the_correct_visit_on_a_two_way_route() {
    let out = LaneBuilder::polyline(
        vec![DVec3::new(0.0, 0.0, 0.0), DVec3::new(100.0, 0.0, 0.0)],
        LaneKind::Street,
        3.0,
    );
    let back = LaneBuilder::polyline(
        vec![DVec3::new(100.0, 6.0, 0.0), DVec3::new(0.0, 6.0, 0.0)],
        LaneKind::Street,
        3.0,
    );
    let mut net = Network {
        lanes: vec![out, back],
        ..Default::default()
    };
    // North of both lanes: right of the westbound lane, left of the eastbound.
    let stop = DVec3::new(50.0, 8.0, 0.0);
    let at = |net: &Network, side| {
        net.project_stop_on_route_side(&[0, 1], stop, Some(25.0), 0, side)
            .unwrap()
            .0
    };
    assert_eq!(at(&net, 0), 1);
    assert_eq!(at(&net, 1), 0);
    assert_eq!(at(&net, 2), 1);
    net.left_hand = true;
    assert_eq!(at(&net, 0), 0);
    assert_eq!(at(&net, 1), 1);
    assert_eq!(at(&net, 2), 1);
    assert_eq!(
        net.project_stop_on_route_side(&[0, 1], stop, Some(25.0), 2, 1)
            .unwrap()
            .0,
        1
    );
    // A central platform is left of both directions: choose the nearest lane.
    let central = DVec3::new(50.0, 2.0, 0.0);
    net.left_hand = false;
    for side in [1, 2] {
        assert_eq!(
            net.project_stop_on_route_side(&[0, 1], central, Some(25.0), 0, side)
                .unwrap()
                .0,
            0
        );
    }
}

#[test]
fn platform_side_uses_the_local_tangent_on_a_curve() {
    let lane = LaneBuilder::arc(DVec3::ZERO, 0.0, 30.0, 40.0, 0.0, LaneKind::Street, 3.0);
    let (point, heading) = lane.at(15.0);
    let h = (heading as f64).to_radians();
    let right = DVec3::new(h.cos(), -h.sin(), 0.0);
    let net = Network {
        lanes: vec![lane],
        ..Default::default()
    };
    let (_, s, lat) = net
        .project_stop_on_route_side(&[0], point - right * 4.0, Some(25.0), 0, 1)
        .unwrap();
    assert!((s - 15.0).abs() < 1.0);
    assert!((lat + 4.0).abs() < 0.2);
}

use super::*;

#[test]
fn arc_height_change_and_object_gradients_have_distinct_units() {
    let start = DVec3::new(3.0, 4.0, 5.0);
    let linear = LaneBuilder::arc(start, 20.0, 20.0, 30.0, 0.2, LaneKind::Street, 3.0);
    assert!((linear.points[5].z - 5.1).abs() < 1e-12);
    assert!((linear.end().z - 5.2).abs() < 1e-12);
    let graded = LaneBuilder::arc_with_gradients(
        start,
        20.0,
        20.0,
        30.0,
        0.06,
        -0.04,
        LaneKind::Street,
        3.0,
    );
    assert!((graded.points[5].z - 5.35).abs() < 1e-12);
    assert!((graded.end().z - 5.2).abs() < 1e-12);
    assert_eq!(linear.headings, graded.headings);
    assert_eq!(linear.curvature, graded.curvature);
    for (a, b) in linear.points.iter().zip(&graded.points) {
        assert_eq!(a.truncate(), b.truncate());
    }
}

#[test]
fn path_rules_open_lanes_by_vehicle_type() {
    let mut l = LaneBuilder::polyline(
        vec![DVec3::ZERO, DVec3::new(0.0, 50.0, 0.0)],
        LaneKind::Street,
        3.0,
    );
    // no rules: cars and taxis, no AI buses or trucks (Omsi.exe 0x71d714)
    assert!(l.allows(0) && l.allows(1) && !l.allows(2) && !l.allows(3) && l.allows(-1));
    l.rule_trucks = true;
    assert!(l.allows(0) && l.allows(3) && !l.allows(2));
    l.no_cars = true;
    assert!(!l.allows(0) && l.allows(1) && l.allows(3));
    l.rule_trucks = false;
    assert!(!l.allows(0) && !l.allows(1));
    l.rule_bus = true;
    assert!(!l.allows(0) && l.allows(1) && l.allows(2) && !l.allows(3));
}

/// Einm_erzgebirgs.sco's "Main" light: red and yellow 2 s, green 11 s, yellow 3 s,
/// red for the rest of the 38 s cycle.
fn erzgebirgs() -> TrafficLightController {
    TrafficLightController::from_program(
        vec![(vec![(3, 2.0), (6, 11.0), (9, 3.0), (0, 0.0)], None)],
        Some(38.0),
        &[],
        &[],
    )
}

#[test]
fn a_light_shows_every_aspect_for_its_time_at_any_frame_rate() {
    for dt in [1.0 / 144.0, 1.0 / 30.0, 0.1, 0.25] {
        let mut c = erzgebirgs();
        c.start(0.0);
        // (aspect, seconds) as the lamps show it over two cycles
        let mut seen: Vec<(Aspect, f32)> = Vec::new();
        let mut t = 0.0f32;
        while t < 76.0 {
            let a = TrafficLightController::aspect(c.state(0));
            match seen.last_mut() {
                Some(last) if last.0 == a => last.1 += dt,
                _ => seen.push((a, dt)),
            }
            c.advance(dt);
            t += dt;
        }
        let order: Vec<Aspect> = seen.iter().map(|s| s.0).collect();
        assert_eq!(
            &order[..5],
            &[
                Aspect::RedYellow,
                Aspect::Green,
                Aspect::Yellow,
                Aspect::Red,
                Aspect::RedYellow
            ],
            "dt {dt}"
        );
        let tol = dt + 1e-3;
        assert!(
            (seen[0].1 - 2.0).abs() <= tol,
            "red-yellow {} at dt {dt}",
            seen[0].1
        );
        assert!(
            (seen[1].1 - 11.0).abs() <= tol,
            "green {} at dt {dt}",
            seen[1].1
        );
        assert!(
            (seen[2].1 - 3.0).abs() <= tol,
            "yellow {} at dt {dt}",
            seen[2].1
        );
        assert!(
            (seen[3].1 - 22.0).abs() <= tol,
            "red {} at dt {dt}",
            seen[3].1
        );
    }
}

#[test]
fn stock_state_codes_mean_what_the_lamp_scripts_show() {
    assert_eq!(TrafficLightController::lamps(0), (true, false, false));
    assert_eq!(TrafficLightController::lamps(3), (true, true, false));
    assert_eq!(TrafficLightController::lamps(6), (false, false, true));
    assert_eq!(TrafficLightController::lamps(9), (false, true, false));
    assert_eq!(TrafficLightController::lamps(12), (false, false, false));
    assert!(
        TrafficLightController::allows_go(6)
            && !TrafficLightController::allows_go(9)
            && !TrafficLightController::allows_go(3)
    );
    assert!(TrafficLightController::allows_go(8));
    // the clock starts from the time of day: two crossings with one cycle run in step
    let (mut a, mut b) = (erzgebirgs(), erzgebirgs());
    a.start(8.0 * 3600.0 + 10.0);
    b.start(8.0 * 3600.0 + 10.0);
    assert_eq!(a.time, b.time);
    // 28 810 s = 758 cycles and 6 s: green
    assert!((a.time - 6.0).abs() < 1e-6);
    assert_eq!(a.state(0), 6);
}

#[test]
fn a_level_crossing_waits_for_its_train() {
    // bue_falks_ohe.sco: road green until a train asks at light 0 (stop at 1 s), barrier
    // down while it is still there (stop at 16 s)
    let mut c = TrafficLightController::from_program(
        vec![
            (vec![(0, 15.0), (6, 4.0), (0, 1.0)], None),
            (vec![(6, 2.0), (9, 12.0), (0, 5.0), (3, 1.0)], None),
        ],
        Some(22.0),
        &[[0.0, 1.0, 1.0], [0.0, 16.0, 0.0]],
        &[],
    );
    c.start(0.0);
    for _ in 0..600 {
        c.advance(0.1);
    }
    assert!(
        (c.time - (1.0 - 1e-5)).abs() < 1e-6 && c.held,
        "holding at {}",
        c.time
    );
    assert_eq!(c.state(1), 6, "road green while no train comes");
    c.request[0] = true;
    let mut t = 0.0;
    while t < 20.0 {
        c.advance(0.1);
        t += 0.1;
    }
    assert!(
        (c.time - (16.0 - 1e-5)).abs() < 1e-6 && c.held,
        "the train is still there: holding at {}",
        c.time
    );
    assert_eq!(c.state(0), 6);
    assert_eq!(c.state(1), 0, "road red while the train passes");
    c.request[0] = false;
    c.advance(1.0);
    assert!((c.time - 17.0).abs() < 1e-3, "{}", c.time);
}

#[test]
fn a_bus_phase_is_skipped_when_no_bus_comes() {
    // Kreuz_Heerstr_Pillnitzer_Reimer.sco: the bus light 3 jumps from 51.5 to 61.5 s
    let mut c = TrafficLightController::from_program(
        vec![(
            vec![(0, 52.0), (3, 2.0), (6, 4.0), (9, 3.0), (0, 0.0)],
            Some(10.0),
        )],
        Some(64.0),
        &[],
        &[[0.0, 51.5, 1.0, 61.5]],
    );
    c.start(50.0);
    c.advance(2.0);
    assert!((c.time - 62.0).abs() < 1e-3, "jumped: {}", c.time);
    c.start(0.0);
    c.time = 50.0;
    c.request[0] = true;
    c.advance(3.0);
    assert!((c.time - 53.0).abs() < 1e-3);
    assert_eq!(c.state(0), 3, "the bus gets its phase");
}

#[test]
fn a_rest_loop_holds_while_nobody_asks() {
    // win-4.sco (#1722): main green 2-12 s, jumping back from 12 to 2 while no bus
    // asks at the bus light; a bus sends it on through yellow.
    let mut c = TrafficLightController::from_program(
        vec![
            (
                vec![(3, 2.0), (6, 10.0), (9, 3.0), (0, 7.0), (9, 3.0), (0, 1.0)],
                None,
            ),
            (vec![(0, 16.0), (6, 6.0), (0, 1.0)], None),
        ],
        Some(37.0),
        &[],
        &[
            [1.0, 12.0, 1.0, 2.0],
            [1.0, 22.0, 1.0, 2.0],
            [1.0, 22.0, 0.0, 18.0],
            [1.0, 2.0, 0.0, 12.0],
            [1.0, 7.0, 0.0, 12.0],
        ],
    );
    c.time = 3.0;
    for _ in 0..1200 {
        c.advance(0.1);
        assert_eq!(
            c.state(0),
            6,
            "the main road left its green at {:.1} s with nobody asking",
            c.time
        );
    }
    c.request[1] = true;
    let mut saw_bus_green = false;
    for _ in 0..300 {
        c.advance(0.1);
        saw_bus_green |= c.state(1) == 6;
    }
    assert!(saw_bus_green, "a bus asking gets its green");
}

#[test]
fn a_backwards_jump_replays_its_phase_once() {
    // win-wit.sco and similar crossings use a small rewind to extend a green. Taking
    // that jump again on every pass locked the whole program in that stretch.
    let mut c = TrafficLightController::from_program(
        vec![(vec![(0, 2.0), (3, 2.0), (6, 4.0), (9, 2.0), (0, 0.0)], None)],
        Some(12.0),
        &[],
        &[[0.0, 8.0, 0.0, 4.0]],
    );
    c.time = 7.9;
    c.request[0] = true;
    for _ in 0..50 {
        c.advance(0.1);
    }
    assert_eq!(c.state(0), 9, "the clock left the replayed green");
}

#[test]
fn coincident_skips_wait_for_any_of_their_lights() {
    let p = |s: [i32; 9]| -> Vec<(i32, f32)> {
        s.into_iter()
            .zip([3.0, 10.0, 3.0, 3.0, 10.0, 3.0, 3.0, 10.0, 3.0])
            .collect()
    };
    for asking in [3, 4] {
        let mut c = TrafficLightController::from_program(
            vec![
                (p([3, 6, 9, 0, 0, 0, 0, 0, 0]), Some(20.0)),
                (p([6, 6, 6, 6, 6, 9, 0, 0, 0]), None),
                (p([6, 6, 6, 6, 6, 9, 0, 0, 0]), None),
                (p([0, 0, 0, 0, 0, 0, 3, 6, 9]), Some(20.0)),
                (p([0, 0, 0, 0, 0, 0, 3, 6, 9]), None),
                (p([0, 0, 0, 3, 6, 9, 0, 0, 0]), Some(14.0)),
            ],
            Some(48.0),
            &[],
            &[
                [3.0, 32.0, 1.0, 48.0],
                [4.0, 32.0, 1.0, 48.0],
                [5.0, 16.0, 1.0, 32.0],
                [5.0, 0.0, 0.0, 16.0],
                [5.0, 5.0, 0.0, 16.0],
                [5.0, 10.0, 0.0, 16.0],
                [0.0, 13.0, 0.0, 8.0],
            ],
        );
        c.start(0.0);
        c.request[asking] = true;
        let mut green = false;
        for _ in 0..600 {
            c.advance(0.1);
            green |= c.state(asking) == 6;
        }
        assert!(green, "light {asking} asking alone never got its green");
    }
}

#[test]
fn simultaneous_inactive_events_do_not_stall_the_cycle() {
    let mut c = TrafficLightController::from_program(
        vec![(vec![(0, 4.0), (6, 16.0)], None); 2],
        Some(20.0),
        &[[0.0, 4.0, 0.0]],
        &[[1.0, 4.0, 0.0, 12.0]],
    );
    c.start(0.0);
    c.advance(5.0);
    assert_eq!(c.time, 5.0);
    assert_eq!(c.state(0), 6);
    for _ in 0..40 {
        c.advance(1.0);
    }
    assert_eq!(c.time, 5.0, "the clock completes later cycles too");
    assert!(!c.held);
}

#[test]
fn jump_to_zero_at_cycle_boundary_does_not_freeze_the_program() {
    // Grand Paris-Moulon's TCSP17 ends its 84 s cycle with a request-conditioned jump
    // from 84 to 0, and also jumps from 64 to 0 when no light-4 request is present.
    // The jump at 64 lands on the cycle-boundary jump. That second jump makes no progress
    // and must only be processed once, so the bus light can reach its next green.
    let mut lights = vec![Vec::new(); 7];
    lights[2] = vec![
        (0, 29.0),
        (6, 12.0),
        (9, 2.0),
        (0, 25.0),
        (6, 12.0),
        (9, 2.0),
        (0, 1.0),
    ];
    let mut c = TrafficLightController::from_program(
        lights.into_iter().map(|p| (p, None)).collect(),
        Some(84.0),
        &[],
        &[[4.0, 64.0, 1.0, 0.0], [4.0, 84.0, 1.0, 0.0]],
    );
    c.time = 63.9;
    c.advance(0.2);
    assert!(
        (c.time - 0.1).abs() < 1e-5,
        "controller clock froze at {}",
        c.time
    );

    c.advance(29.0);
    assert_eq!(c.state(2), 6, "the bus light reaches its next green");
}

#[test]
fn simultaneous_inactive_events_do_not_hide_a_later_active_jump() {
    let mut c = TrafficLightController::from_program(
        vec![(vec![(0, 4.0), (6, 16.0)], None); 3],
        Some(20.0),
        &[[0.0, 4.0, 0.0]],
        &[[1.0, 4.0, 0.0, 9.0], [2.0, 4.0, 0.0, 12.0]],
    );
    c.request[2] = true;
    c.start(0.0);
    c.advance(5.0);
    assert_eq!(
        c.time, 13.0,
        "take the jump and consume the remaining second"
    );
    assert!(!c.held);
}

#[test]
fn a_stop_before_the_step_stops_the_clock() {
    // The step would cross the active stop at 4 s and the jump at 8 s. The stop is a
    // barrier just before it, before either point.
    let mut c = TrafficLightController::from_program(
        vec![(vec![(0, 4.0), (6, 16.0)], None); 2],
        Some(20.0),
        &[[0.0, 4.0, 0.0]],
        &[[1.0, 8.0, 0.0, 12.0]],
    );
    c.time = 3.9;
    c.request[0] = true;
    c.request[1] = true;
    c.advance(10.0);
    assert!((c.time - (4.0 - 1e-5)).abs() < 1e-6);
    assert!(c.held);
    // Once the request goes, the stop is behind the clock and the jump is taken.
    c.request[0] = false;
    c.advance(10.0);
    assert!(c.time > 12.0, "clock at {}", c.time);
    assert!(!c.held);
}

#[test]
fn a_stop_after_a_changeover_is_not_skipped() {
    // The step starts in red-and-yellow and crosses the stop in green. The clock must
    // neither freeze in the changeover nor skip the stop: it holds just before 6 s.
    let mut c = TrafficLightController::from_program(
        vec![(vec![(3, 2.0), (6, 8.0)], None)],
        Some(10.0),
        &[[0.0, 6.0, 0.0]],
        &[],
    );
    c.time = 1.9;
    c.request[0] = true;
    c.advance(5.0);
    assert!((c.time - (6.0 - 1e-5)).abs() < 1e-6, "held at {}", c.time);
    assert!(c.held);
    assert_eq!(c.state(0), 6);
}

#[test]
fn a_stop_on_the_first_green_after_red_yellow_holds_at_the_stop() {
    // Red 20 s, red-and-yellow 20-22 s, green 22-30 s: the stop at 22.0 is green at its
    // own time but the instant before it is red-and-yellow, so it must hold at 22.0
    // rather than freeze the changeover.
    let mut c = TrafficLightController::from_program(
        vec![(vec![(0, 20.0), (3, 2.0), (6, 8.0)], None)],
        Some(30.0),
        &[[0.0, 22.0, 0.0]],
        &[],
    );
    c.time = 21.0;
    c.request[0] = true;
    c.advance(2.0);
    assert_eq!(c.time, 22.0);
    assert!(c.held);
    assert_eq!(c.state(0), 6, "held in green, not the red-yellow before it");
    c.advance(1.0);
    assert_eq!(c.time, 22.0, "the exact stop keeps holding");
    assert!(c.held);
    assert_eq!(c.state(0), 6);
    c.request[0] = false;
    c.advance(1.0);
    assert!(!c.held);
    assert!((c.time - 23.0).abs() < 1e-6, "clock at {}", c.time);
}

#[test]
fn a_stop_within_the_margin_of_the_first_green_holds_at_the_stop() {
    let mut c = TrafficLightController::from_program(
        vec![(vec![(0, 20.0), (3, 2.0), (6, 8.0)], None)],
        Some(30.0),
        &[[0.0, 22.0, 0.0]],
        &[],
    );
    c.time = 22.0 - 5e-7;
    c.request[0] = true;
    c.advance(0.5);
    assert_eq!(c.time, 22.0);
    assert!(c.held);
    assert_eq!(c.state(0), 6);
}

#[test]
fn a_stop_inside_red_yellow_is_passed() {
    let mut c = TrafficLightController::from_program(
        vec![(vec![(0, 20.0), (3, 2.0), (6, 8.0)], None)],
        Some(30.0),
        &[[0.0, 21.0, 0.0]],
        &[],
    );
    c.time = 20.5;
    c.request[0] = true;
    c.advance(1.0);
    assert!(!c.held);
    assert!((c.time - 21.5).abs() < 1e-6, "clock at {}", c.time);
}

#[test]
fn a_stop_holds_just_before_it_on_a_long_cycle() {
    // At 300 s an f32 step is about 3e-5 s: state_at must stay in f64, or the 1e-5
    // margin rounds back onto the stop and shows the yellow after it.
    let mut c = TrafficLightController::from_program(
        vec![(vec![(6, 300.0), (9, 3.0), (0, 97.0)], None)],
        Some(400.0),
        &[[0.0, 300.0, 0.0]],
        &[],
    );
    c.time = 299.0;
    c.request[0] = true;
    c.advance(2.0);
    assert!(c.held);
    assert!((c.time - (300.0 - 1e-5)).abs() < 1e-9, "held at {}", c.time);
    assert_eq!(c.state(0), 6);
}

#[test]
fn a_stop_does_not_move_the_clock_back_inside_its_hold_margin() {
    let mut c = TrafficLightController::from_program(
        vec![(vec![(0, 4.0), (6, 16.0)], None)],
        Some(20.0),
        &[[0.0, 4.0, 0.0]],
        &[],
    );
    c.time = 4.0 - 5e-6;
    c.request[0] = true;
    c.advance(1.0);
    assert_eq!(c.time, 4.0 - 5e-6);
    assert!(c.held);
}

#[test]
fn a_held_stop_stays_held_through_a_zero_or_tiny_step() {
    let mut c = TrafficLightController::from_program(
        vec![(vec![(0, 4.0), (6, 16.0)], None)],
        Some(20.0),
        &[[0.0, 4.0, 0.0]],
        &[],
    );
    c.time = 3.9;
    c.request[0] = true;
    c.advance(0.2);
    assert!(c.held);
    c.advance(0.0);
    assert!(c.held, "the network snapshot still says held");
    c.advance(5e-6);
    assert!(c.held, "a step shorter than the margin keeps the hold");
    c.request[0] = false;
    c.advance(0.0);
    assert!(!c.held, "the request is gone: release even on a zero step");
}

#[test]
fn a_jump_at_a_stop_time_goes_first() {
    let mut c = TrafficLightController::from_program(
        vec![(vec![(0, 4.0), (6, 16.0)], None); 2],
        Some(20.0),
        &[[0.0, 4.0, 0.0]],
        &[[1.0, 4.0, 0.0, 12.0]],
    );
    c.time = 3.9;
    c.request[0] = true;
    c.advance(0.2);
    assert!(
        (c.time - (4.0 - 1e-5)).abs() < 1e-6,
        "the active stop holds while its jump is not asked"
    );
    assert!(c.held);
    c.request[1] = true;
    c.advance(0.2);
    assert!(c.time > 12.0, "clock at {}", c.time);
    assert!(!c.held);
}

#[test]
fn simultaneous_stops_release_and_are_checked_on_the_next_cycle() {
    let mut c = TrafficLightController::from_program(
        vec![(vec![(0, 4.0), (6, 16.0)], None); 3],
        Some(20.0),
        &[[0.0, 4.0, 0.0], [1.0, 4.0, 0.0], [2.0, 4.0, 0.0]],
        &[],
    );
    c.request[2] = true;
    c.start(0.0);
    c.advance(5.0);
    assert!((c.time - (4.0 - 1e-5)).abs() < 1e-6);
    assert!(c.held);
    c.advance(5.0);
    assert!(
        (c.time - (4.0 - 1e-5)).abs() < 1e-6,
        "an active stop remains held next frame"
    );
    c.request[2] = false;
    c.advance(5.0);
    assert!((c.time - (9.0 - 1e-5)).abs() < 1e-6);
    assert!(!c.held);
    c.advance(12.0);
    assert!((c.time - (1.0 - 1e-5)).abs() < 1e-6);
    c.request[2] = true;
    c.advance(4.0);
    assert!(
        (c.time - (4.0 - 1e-5)).abs() < 1e-6,
        "the active stop is found again after wrapping"
    );
    assert!(c.held);
}

#[test]
fn many_simultaneous_inactive_events_consume_the_frame_time() {
    let mut c = TrafficLightController::new(vec![vec![(0, 4.0), (6, 16.0)]], 20.0);
    c.stops = vec![
        LightStop {
            light: 0,
            time: 4.0,
            if_request: false,
            jump_to: None,
        };
        33
    ];
    c.start(4.0);
    c.advance(0.25);
    assert_eq!(
        c.time, 4.25,
        "the inactive group must not exhaust the event budget"
    );
    assert_eq!(c.state(0), 6);
    assert!(!c.held);
}

#[test]
fn a_shallow_crossing_is_a_long_meeting_place() {
    // one junction object (source 2, same key): a straight lane and two lanes crossing
    // it, one square, one at 20°
    let key = |path: u16| {
        Some(LaneKey {
            tile: (0, 0),
            id: 1,
            path,
        })
    };
    let mut a = LaneBuilder::arc(
        DVec3::new(0.0, -20.0, 0.0),
        0.0,
        40.0,
        0.0,
        0.0,
        LaneKind::Street,
        3.0,
    );
    let mut b = LaneBuilder::arc(
        DVec3::new(20.0, 0.0, 0.0),
        270.0,
        40.0,
        0.0,
        0.0,
        LaneKind::Street,
        3.0,
    );
    let h = 20f64.to_radians();
    let mut c = LaneBuilder::arc(
        DVec3::new(-20.0 * h.sin(), -20.0 * h.cos(), 0.0),
        20.0,
        40.0,
        0.0,
        0.0,
        LaneKind::Street,
        3.0,
    );
    for (l, k) in [(&mut a, 0), (&mut b, 1), (&mut c, 2)] {
        l.source = 2;
        l.key = key(k);
    }
    let mut net = Network {
        lanes: vec![a, b, c],
        ..Default::default()
    };
    net.link(1.5);
    let square = net.crossings[0]
        .iter()
        .find(|x| x.other == 1)
        .expect("square crossing");
    let shallow = net.crossings[0]
        .iter()
        .find(|x| x.other == 2)
        .expect("shallow crossing");
    assert!((square.at - 20.0).abs() < 0.5 && (shallow.at - 20.0).abs() < 0.5);
    // square: the bodies touch within a car's width or so of the point
    assert!(square.before <= 3.0 && square.after <= 3.0, "{square:?}");
    // at 20° the centre lines stay within 2.6 m for 2.6 / sin 20° ≈ 7.6 m either side
    assert!(shallow.before >= 7.0 && shallow.after >= 7.0, "{shallow:?}");
}

/// A junction object of two paths: a straight one north (path 0) and one from the east
/// crossing it square (path 1), with `[blockpath]`/`[crossingproblem]` as given.
fn two_paths(crossing_problem: bool, block: bool) -> Network {
    let key = |path: u16| {
        Some(LaneKey {
            tile: (0, 0),
            id: 1,
            path,
        })
    };
    let mut a = LaneBuilder::arc(
        DVec3::new(0.0, -20.0, 0.0),
        0.0,
        40.0,
        0.0,
        0.0,
        LaneKind::Street,
        3.0,
    );
    let mut b = LaneBuilder::arc(
        DVec3::new(20.0, 0.0, 0.0),
        270.0,
        40.0,
        0.0,
        0.0,
        LaneKind::Street,
        3.0,
    );
    for (l, k) in [(&mut a, 0), (&mut b, 1)] {
        l.source = 2;
        l.key = key(k);
    }
    a.crossing_problem = crossing_problem;
    if block {
        a.blocks = vec![1];
    }
    let mut net = Network {
        lanes: vec![a, b],
        ..Default::default()
    };
    net.link(1.5);
    net
}

#[test]
fn a_crossing_problem_makes_the_whole_of_both_lanes_the_meeting_place() {
    let plain = two_paths(false, false);
    let c = plain.crossings[1][0];
    assert!(c.other_before <= 3.0 && c.other_after <= 3.0, "{c:?}");
    // (either lane flagged: seen from both)
    let flagged = two_paths(true, false);
    for (l, len) in [(0usize, 40.0f32), (1, 40.0)] {
        let c = flagged.crossings[l][0];
        assert!(
            (c.at - c.before).abs() < 0.01 && (c.at + c.after - len).abs() < 0.01,
            "{c:?}"
        );
        assert!(
            (c.other_at - c.other_before).abs() < 0.01
                && (c.other_at + c.other_after - len).abs() < 0.01,
            "{c:?}"
        );
    }
}

#[test]
fn a_blockpath_has_no_effect_as_in_omsi() {
    // two paths that do not cross: a blockpath between them adds no meeting place
    let key = |path: u16| {
        Some(LaneKey {
            tile: (0, 0),
            id: 1,
            path,
        })
    };
    let mut a = LaneBuilder::arc(
        DVec3::new(0.0, -20.0, 0.0),
        0.0,
        40.0,
        0.0,
        0.0,
        LaneKind::Street,
        3.0,
    );
    let mut b = LaneBuilder::arc(
        DVec3::new(10.0, -20.0, 0.0),
        0.0,
        40.0,
        0.0,
        0.0,
        LaneKind::Street,
        3.0,
    );
    for (l, k) in [(&mut a, 0), (&mut b, 1)] {
        l.source = 2;
        l.key = key(k);
    }
    a.blocks = vec![1];
    let mut net = Network {
        lanes: vec![a, b],
        ..Default::default()
    };
    net.link(1.5);
    assert!(net.crossings[0].is_empty() && net.crossings[1].is_empty());
    // and a crossing pair keeps its geometric meeting place
    let blocked = two_paths(false, true);
    assert_eq!(blocked.crossings[0], two_paths(false, false).crossings[0]);
}

#[test]
fn two_turns_sweeping_past_each_other_meet_where_they_pass() {
    // two gentle bends of one junction object from opposite sides, bowing towards each
    // other: 1.5 m apart at their middles, never crossing
    let key = |path: u16| {
        Some(LaneKey {
            tile: (0, 0),
            id: 1,
            path,
        })
    };
    let arc = |x: f64, y: f64, h: f64| {
        LaneBuilder::arc(
            DVec3::new(x, y, 0.0),
            h,
            25.0 * 0.824,
            25.0,
            0.0,
            LaneKind::Street,
            3.0,
        )
    };
    let net_of = |dy: f64| {
        let mut a = arc(-10.0, -2.84, 66.4);
        let mut b = arc(10.0, 2.84 + dy, 246.4);
        for (l, k) in [(&mut a, 0), (&mut b, 1)] {
            l.source = 2;
            l.key = key(k);
        }
        let mut net = Network {
            lanes: vec![a, b],
            ..Default::default()
        };
        net.link(1.5);
        net
    };
    let net = net_of(0.0);
    let c = net.crossings[0]
        .iter()
        .find(|c| c.other == 1)
        .expect("a meeting place where they pass");
    assert!(
        !c.merge && (c.at - net.lanes[0].length() * 0.5).abs() < 2.0,
        "{c:?}"
    );
    // bends well apart do not meet
    assert!(net_of(5.0).crossings[0].is_empty());
}

/// A two-light program with stops in several kinds of phase: in the changeover (a light in
/// red-and-yellow) a request does not hold the clock; in the green, all red or a flashing
/// rest it does.
#[test]
fn stop_points_hold_only_where_traffic_goes() {
    // light 0: green 0-30 s, yellow 3 s, red; light 1: red to 36 s, red-and-yellow 36-38 s,
    // green 38-50 s, yellow, red
    let program = || {
        vec![
            (vec![(6, 30.0), (9, 3.0), (0, 0.0)], None),
            (
                vec![(0, 36.0), (3, 2.0), (6, 12.0), (9, 3.0), (0, 0.0)],
                None,
            ),
        ]
    };
    let run = |stop_at: f32, seconds: f32| {
        let mut ctl = TrafficLightController::from_program(
            program(),
            Some(60.0),
            &[[1.0, stop_at, 0.0]],
            &[],
        );
        ctl.time = 34.5;
        ctl.request[1] = true;
        let steps = (seconds / 0.05) as usize;
        for _ in 0..steps {
            ctl.advance(0.05);
        }
        ctl
    };
    let in_changeover = run(37.0, 6.0);
    assert!(!in_changeover.held, "held at {:.2} s", in_changeover.time);
    assert!(in_changeover.time > 40.0);
    assert_eq!(in_changeover.state(1), 6, "light 1 went on to green");
    let in_green = run(42.0, 12.0);
    assert!(in_green.held, "a request in the green holds it");
    assert!((in_green.time - 42.0).abs() < 1e-3, "{:.2}", in_green.time);
    // all red (both lights red at 34 s) and a dark rest hold too
    let all_red = run(34.8, 6.0);
    assert!(
        all_red.held && (all_red.time - 34.8).abs() < 1e-3,
        "{:.2}",
        all_red.time
    );
    let mut dark_rest = TrafficLightController::from_program(
        vec![(vec![(13, 20.0), (0, 0.0)], None)],
        Some(40.0),
        &[[0.0, 5.0, 0.0]],
        &[],
    );
    dark_rest.time = 4.0;
    dark_rest.request[0] = true;
    for _ in 0..80 {
        dark_rest.advance(0.05);
    }
    assert!(
        dark_rest.held && (dark_rest.time - 5.0).abs() < 1e-3,
        "{:.2}",
        dark_rest.time
    );
}

/// A jump to a time beyond the cycle goes on at the start of the next cycle.
#[test]
fn jumps_beyond_the_cycle_restart_it() {
    // a 90 s cycle that flashes yellow (13) for its first 15 s; at 80 s, unasked, it jumps
    // to 97 s. Wrapped round that would be 7 s, still flashing; it must be 0.
    let program = vec![(vec![(13, 15.0), (6, 60.0), (9, 3.0), (0, 0.0)], None)];
    let mut ctl =
        TrafficLightController::from_program(program, Some(90.0), &[], &[[0.0, 80.0, 1.0, 97.0]]);
    ctl.time = 79.0;
    for _ in 0..12 {
        ctl.advance(0.25);
    }
    assert!((ctl.time - 2.0).abs() < 1e-3, "clock at {:.2} s", ctl.time);
    assert_eq!(ctl.state(0), 13);
    // a jump inside the cycle still lands where it says
    let mut inside = TrafficLightController::from_program(
        vec![(vec![(6, 60.0), (0, 0.0)], None)],
        Some(90.0),
        &[],
        &[[0.0, 80.0, 1.0, 10.0]],
    );
    inside.time = 79.5;
    inside.advance(1.0);
    assert!((inside.time - 10.5).abs() < 1e-3, "{:.2}", inside.time);
}

#[test]
fn two_quiet_jumps_at_the_cycle_start_let_the_clock_run_on() {
    // A 127 s cycle with two day jumps at 0 s, each taken while its detector light is
    // empty (to 15 s, past the night flashing), and one at 87 s past the cycle's end. At
    // night both detectors are occupied: neither jump fires and the clock runs through the
    // flashing from 0 s, frame after frame, instead of standing at 0.
    let lights = vec![
        (vec![(0, 127.0)], None),
        (vec![(0, 127.0)], None),
        (vec![(13, 15.0), (6, 112.0)], None),
    ];
    let jumps = [
        [0.0, 0.0, 1.0, 15.0],
        [1.0, 0.0, 1.0, 15.0],
        [2.0, 87.0, 0.0, 130.0],
    ];
    let mut night = TrafficLightController::from_program(lights.clone(), Some(127.0), &[], &jumps);
    night.request = vec![true, true, false];
    night.time = 126.0;
    for _ in 0..60 {
        night.advance(0.1);
    }
    assert!(
        (night.time - 5.0).abs() < 1e-3,
        "the night clock stood at {:.2} s",
        night.time
    );
    assert_eq!(night.state(2), 13, "the flashing runs at night");
    // by day the empty detectors take their jump at 0 s straight past the flashing
    let mut day = TrafficLightController::from_program(lights, Some(127.0), &[], &jumps);
    day.time = 126.0;
    day.advance(2.0);
    assert!(
        (day.time - 16.0).abs() < 1e-3,
        "the day clock went on at {:.2} s",
        day.time
    );
}

/// win-4.sco ("Hauptbahnhof 4", #3092): the program as the file has it, lights 0 Main,
/// 1 Bus, 2 Bus2, 3 Green, 4 Ped, and its thirteen jumps.
fn win4() -> TrafficLightController {
    TrafficLightController::from_program(
        vec![
            (
                vec![(3, 2.0), (6, 10.0), (9, 3.0), (0, 7.0), (9, 3.0), (0, 1.0)],
                None,
            ),
            (vec![(0, 16.0), (6, 6.0), (0, 1.0)], Some(5.0)),
            (vec![(0, 26.0), (6, 10.0)], Some(40.0)),
            (vec![(6, 1.0)], Some(6.0)),
            (vec![(6, 22.0), (0, 1.0)], Some(0.0)),
        ],
        Some(37.0),
        &[],
        &[
            [1.0, 12.0, 1.0, 2.0],
            [2.0, 12.0, 1.0, 2.0],
            [1.0, 22.0, 1.0, 2.0],
            [1.0, 22.0, 0.0, 18.0],
            [2.0, 12.0, 0.0, 22.0],
            [1.0, 2.0, 0.0, 12.0],
            [1.0, 7.0, 0.0, 12.0],
            [2.0, 2.0, 0.0, 22.0],
            [2.0, 7.0, 0.0, 22.0],
            [2.0, 12.0, 0.0, 22.0],
            [2.0, 17.0, 0.0, 22.0],
            [2.0, 31.0, 0.0, 27.0],
            [2.0, 35.0, 0.0, 27.0],
        ],
    )
}

#[test]
fn win4_gives_each_bus_light_its_green_when_it_asks_alone() {
    // (the second bus light's request jumps to 22 s, where the first one's "nobody asks:
    // back to 2 s" waits: landing on it is not a second visit, #3092)
    for asking in [1usize, 2] {
        let mut c = win4();
        c.time = 3.0;
        c.request[asking] = true;
        let mut green_at = None;
        for i in 0..400 {
            c.advance(0.1);
            if green_at.is_none() && c.state(asking) == 6 {
                green_at = Some(i as f32 * 0.1);
            }
        }
        let t = green_at.unwrap_or(f32::INFINITY);
        assert!(
            t < 40.0,
            "light {asking} asking alone waited {t} s for its green"
        );
        assert_ne!(
            c.state(0),
            6,
            "the main road stays green over a waiting bus (light {asking})"
        );
    }
    // with nobody asking the main road rests on its green
    let mut c = win4();
    c.time = 3.0;
    for _ in 0..1800 {
        c.advance(0.1);
        assert_eq!(
            c.state(0),
            6,
            "the main road left its green with nobody asking"
        );
    }
}

#[test]
fn a_door_program_without_green_holds_its_stop_in_state_four() {
    let mut c = TrafficLightController::new(vec![vec![(0, 1.0), (4, 2.0), (0, 1.0)]], 4.0);
    c.stops = vec![LightStop {
        light: 0,
        time: 1.5,
        if_request: false,
        jump_to: None,
    }];
    c.start(0.0);
    c.request[0] = true;
    c.advance(3.0);
    assert!((c.time - (1.5 - 1e-5)).abs() < 1e-6);
    assert_eq!(c.state(0), 4);
    assert!(c.held);
    let mut gdr = TrafficLightController::new(vec![vec![(0, 1.0), (4, 2.0), (8, 1.0)]], 4.0);
    gdr.stops = c.stops.clone();
    gdr.start(0.0);
    gdr.request[0] = true;
    gdr.advance(3.0);
    assert!(
        !gdr.held,
        "green with yellow (state 8) is a go phase: the changeover to it is not held"
    );
}

#[test]
fn a_crossing_runs_the_program_the_time_of_day_calls_for() {
    use crate::traffic::{Aspect, LightProgram, TimedProgram, TrafficLightController};
    // (green 20 s, red the rest of the 40 s cycle; the rush hour's green is 40 of 60)
    let day = LightProgram::from_parts(
        vec![(vec![(6, 20.0), (0, 0.0)], None)],
        Some(40.0),
        &[],
        &[],
    );
    let rush = LightProgram::from_parts(
        vec![(vec![(6, 40.0), (0, 0.0)], None)],
        Some(60.0),
        &[],
        &[],
    );
    let night = LightProgram::from_parts(vec![(vec![(9, 2.0)], None)], Some(2.0), &[], &[]);
    let mut c = TrafficLightController::from_program(
        vec![(vec![(6, 20.0), (0, 0.0)], None)],
        Some(40.0),
        &[],
        &[],
    );
    let h = |h: f64| h * 3600.0;

    // no window, no change: the file's own program runs all day, as it always did
    assert!(!c.select_time_program(h(3.0)));
    assert_eq!(c.cycle_len(), 40.0);

    c.set_time_programs(vec![
        TimedProgram {
            from: h(7.5),
            to: h(9.0),
            program: rush,
        },
        TimedProgram {
            from: h(22.0),
            to: h(5.0),
            program: night,
        },
    ]);
    // 08:00: the rush hour's longer green
    assert!(
        c.select_time_program(h(8.0)),
        "08:00 is in the rush hour window"
    );
    assert_eq!(c.cycle_len(), 60.0);
    assert_eq!(TrafficLightController::aspect(c.state(0)), Aspect::Green);
    // within the same window nothing changes over, whatever the minute
    assert!(!c.select_time_program(h(8.5)));
    // 12:00: back to the file's own program
    assert!(c.select_time_program(h(12.0)));
    assert_eq!(c.cycle_len(), 40.0);
    // 23:00 until 05:00: the night program, across midnight
    assert!(c.select_time_program(h(23.0)));
    assert_eq!(c.cycle_len(), 2.0);
    assert_eq!(
        TrafficLightController::aspect(c.state(0)),
        Aspect::Yellow,
        "the night program's flashing yellow"
    );
    assert!(
        !c.select_time_program(h(4.0)),
        "04:00 is still the same night window"
    );
    assert!(
        c.select_time_program(h(6.0)),
        "06:00 is the file's own program again"
    );
    assert_eq!(c.cycle_len(), 40.0);
    // and it runs: the clock moves on inside the chosen program
    let mut seen = Vec::new();
    for _ in 0..100 {
        seen.push(TrafficLightController::aspect(c.state(0)));
        c.advance(0.5);
    }
    assert!(
        seen.contains(&Aspect::Red),
        "the day program ran a full cycle"
    );
}
