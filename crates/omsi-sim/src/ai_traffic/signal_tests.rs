//! Light programs that wait for somebody to ask.

use crate::traffic::TrafficLightController;

/// Spandau's `Einm_CharlCh_Polizei`: the main road stays green at 34 s until the side road
/// asks (`[traffic_light_stop] 1 34.0 1`), then the cycle runs on.
#[test]
fn a_held_program_runs_on_when_the_side_road_asks() {
    let mut c = TrafficLightController::from_program(
        vec![
            (vec![(3, 2.0), (6, 51.0), (9, 3.0), (0, 0.0)], None),
            (
                vec![(0, 63.0), (3, 2.0), (6, 11.0), (9, 3.0), (0, 0.0)],
                None,
            ),
        ],
        Some(82.0),
        &[[1.0, 34.0, 1.0]],
        &[],
    );
    c.start(18.04);
    for _ in 0..1000 {
        c.request.fill(false);
        c.advance(0.02);
    }
    assert!((c.time - (34.0 - 1e-5)).abs() < 1e-5, "held at {}", c.time);
    for _ in 0..1000 {
        c.request.fill(false);
        c.request[1] = true;
        c.advance(0.02);
    }
    assert!(c.time > 50.0, "still at {}", c.time);
}

/// A stop on a light number the crossing does not have (light 2 of two) is a stop on light
/// 0, as Omsi.exe builds the program (0x687ffc): it runs on when light 0 is asked rather
/// than wait for good.
#[test]
fn a_stop_on_a_light_past_the_last_is_a_stop_on_light_zero() {
    let mut c = TrafficLightController::from_program(
        vec![
            (vec![(6, 20.0), (9, 3.0), (0, 0.0)], None),
            (vec![(0, 25.0), (6, 10.0), (0, 0.0)], None),
        ],
        Some(40.0),
        &[[2.0, 10.0, 1.0]],
        &[[-1.0, 30.0, 0.0, 35.0]],
    );
    assert_eq!(c.stops[0].light, 0);
    assert_eq!(c.stops[1].light, 0);
    c.start(5.0);
    for _ in 0..500 {
        c.request.fill(false);
        c.advance(0.02);
    }
    assert!(c.held, "nobody asked light 0: held at {}", c.time);
    for _ in 0..100 {
        c.request.fill(false);
        c.request[0] = true;
        c.advance(0.02);
    }
    assert!(c.time > 11.0, "light 0 asked: still at {}", c.time);
}
