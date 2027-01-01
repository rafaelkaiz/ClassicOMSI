//! When a timetable bus has arrived at its stop (§5.6).

use super::bus_tests::{FAR_AWAY, Sim, at_middle_stop, middle_stop};
use super::timetable_tests::pid;

/// §5.6 (0x7daece..0x7daf40)
#[test]
fn a_bus_in_a_queue_that_does_not_head_the_stops_way_has_not_arrived() {
    let mut sim = Sim::new(8, middle_stop(1), FAR_AWAY, 1000.5);
    sim.make();
    sim.block(900, pid(3), 152.0);
    assert!(sim.run(200.0, |s| {
        let b = s.bus();
        b.next_busstop == 1 && b.next_busstop_dist_min < 27.0
    }));
    assert!(!sim.standing());
    sim.sched.stations[1].heading += std::f64::consts::FRAC_PI_2;
    sim.run(20.0, |_| false);
    let b = sim.bus();
    assert!(b.veh.stop && b.veh.freedist <= 5.0);
    assert!(!sim.standing());
    sim.sched.stations[1].heading -= std::f64::consts::FRAC_PI_2;
    assert!(sim.run(5.0, at_middle_stop));
}

/// §5.6 (0x7daedb)
#[test]
fn a_stop_with_a_short_reach_is_reached_within_it() {
    let mut sim = Sim::new(8, middle_stop(1), FAR_AWAY, 1000.5);
    sim.make();
    sim.sched.stations[1].anschmiegdist = Some(4.5);
    assert!(sim.run(200.0, at_middle_stop));
    assert!(sim.bus().next_busstop_dist_min < 4.5);
}
