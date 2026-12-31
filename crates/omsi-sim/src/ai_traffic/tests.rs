use super::*;

#[cfg(test)]
mod parked_lane_tests {
    use super::control::impact_zones;
    use super::*;

    #[test]
    fn vehicle_impact_zones_cover_the_whole_body_with_distinct_front_rear_and_sides() {
        let bb = [2.0, 4.0, 2.0, 0.3, 0.7, 1.0];
        let zones = impact_zones(bb, DVec3::ZERO, 0.0, DVec2::ZERO, 1200.0, 42);
        let samples = [
            DVec2::new(0.3, 2.55),
            DVec2::new(0.3, -1.15),
            DVec2::new(-0.45, 0.7),
            DVec2::new(1.05, 0.7),
        ];
        for point in samples {
            let probe = crate::collision::Obb::point(DVec3::new(point.x, point.y, 1.0), 0.02);
            assert!(zones.iter().any(|zone| zone.overlaps(&probe)), "{point:?}");
        }
        assert!(zones.iter().all(|zone| zone.id == -44));
        assert!(zones[0].center.y > zones[1].center.y);
        assert!(zones[2].center.x < zones[3].center.x);
    }
}

#[cfg(test)]
mod mirror_light_tests {
    use super::{mirror_light_tick, reset_light_runtime, set_mirror_light_clock};
    use crate::traffic::TrafficLightController;

    fn program() -> TrafficLightController {
        TrafficLightController::from_program(
            vec![(vec![(0, 4.0), (6, 4.0)], Some(25.0))],
            Some(8.0),
            &[[0.0, 4.0, 1.0]],
            &[[0.0, 6.0, 1.0, 1.0]],
        )
    }

    fn timed_program() -> TrafficLightController {
        let mut ctl = program();
        ctl.set_time_programs(vec![crate::traffic::TimedProgram {
            from: 7.5 * 3600.0,
            to: 9.0 * 3600.0,
            program: crate::traffic::LightProgram::from_parts(
                vec![(vec![(6, 60.0), (0, 0.0)], None)],
                Some(60.0),
                &[],
                &[],
            ),
        }]);
        ctl
    }

    #[test]
    fn host_hold_survives_missing_local_requests() {
        let mut ctl = program();
        ctl.stops[0].if_request = false;
        ctl.start(4.0);
        set_mirror_light_clock(&mut ctl, 4.0, true);
        for _ in 0..60 {
            mirror_light_tick(&mut ctl, 0.1, 20_000.0);
        }
        assert_eq!(ctl.time, 4.0);
        assert!(ctl.held);
        assert_eq!(ctl.state(0), 6);
    }

    #[test]
    fn unheld_host_clock_crosses_local_stop_and_jump_points() {
        let mut ctl = program();
        ctl.start(3.5);
        set_mirror_light_clock(&mut ctl, 3.5, false);
        mirror_light_tick(&mut ctl, 1.0, 20_000.0);
        assert_eq!(ctl.time, 4.5);
        assert_eq!(ctl.state(0), 6);
        mirror_light_tick(&mut ctl, 2.0, 20_000.0);
        assert_eq!(ctl.time, 6.5);
        assert!(!ctl.held);
    }

    #[test]
    fn first_snapshot_is_not_replaced_by_the_day_time_seed() {
        let mut ctl = program();
        ctl.offset = 0.75;
        set_mirror_light_clock(&mut ctl, 6.5, false);
        mirror_light_tick(&mut ctl, 0.0, 20_000.0);
        assert_eq!(ctl.time, 6.5);
        assert_eq!(ctl.state(0), 6);
    }

    #[test]
    fn a_new_crossing_uses_the_day_clock_until_its_first_snapshot() {
        let mut ctl = program();
        ctl.offset = 0.75;
        mirror_light_tick(&mut ctl, 0.0, 10.0);
        assert_eq!(ctl.time, 2.75);
        set_mirror_light_clock(&mut ctl, 6.5, true);
        mirror_light_tick(&mut ctl, 1.0, 10.0);
        assert_eq!(ctl.time, 6.5);
        assert!(ctl.held);
    }

    #[test]
    fn a_mirrored_crossing_switches_to_the_program_for_the_time_of_day() {
        let mut ctl = timed_program();
        set_mirror_light_clock(&mut ctl, 5.0, false);
        mirror_light_tick(&mut ctl, 0.0, 8.0 * 3600.0);
        assert_eq!(ctl.cycle_len(), 60.0, "08:00 is in the rush-hour window");
        mirror_light_tick(&mut ctl, 0.0, 12.0 * 3600.0);
        assert_eq!(
            ctl.cycle_len(),
            8.0,
            "12:00 is back to the file's own program"
        );
    }

    #[test]
    fn host_seek_release_and_cycle_wrap_replace_interpolation() {
        let mut ctl = program();
        set_mirror_light_clock(&mut ctl, 7.75, false);
        mirror_light_tick(&mut ctl, 0.5, 0.0);
        assert_eq!(ctl.time, 0.25);
        assert_eq!(ctl.state(0), 0);
        set_mirror_light_clock(&mut ctl, 10.5, true);
        mirror_light_tick(&mut ctl, 2.0, 0.0);
        assert_eq!(ctl.time, 2.5);
        set_mirror_light_clock(&mut ctl, 1.5, false);
        mirror_light_tick(&mut ctl, 1.0, 0.0);
        assert_eq!(ctl.time, 2.5);
        assert!(!ctl.held);
        mirror_light_tick(&mut ctl, -1.0, 0.0);
        assert_eq!(ctl.time, 2.5);
    }

    #[test]
    fn returning_to_local_simulation_discards_a_previously_passed_stop() {
        let mut ctl = program();
        ctl.offset = 0.75;
        ctl.start(3.25);
        ctl.request[0] = true;
        ctl.advance(0.0);
        assert!(!ctl.held);
        set_mirror_light_clock(&mut ctl, 4.0, false);
        reset_light_runtime(&mut ctl, 20_000.0);
        assert_eq!(ctl.lights, vec![vec![(0, 4.0), (6, 4.0)]]);
        assert_eq!(ctl.approach, vec![Some(25.0)]);
        assert_eq!(ctl.offset, 0.75);
        assert_eq!(ctl.stops.len(), 2);
        assert_eq!(ctl.request, vec![false]);
        ctl.advance(0.0);
        assert!(ctl.held);
        assert_eq!(ctl.time, 4.0);
    }

    #[test]
    fn returning_to_local_simulation_discards_a_previous_backward_jump() {
        let mut ctl = program();
        ctl.start(5.5);
        ctl.advance(0.5);
        assert_eq!(ctl.time, 1.0);
        set_mirror_light_clock(&mut ctl, 6.0, false);
        reset_light_runtime(&mut ctl, 20_000.0);
        ctl.advance(0.0);
        assert_eq!(ctl.time, 1.0);
        assert!(!ctl.held);
    }

    #[test]
    fn returning_to_local_simulation_rechecks_a_host_hold() {
        let mut ctl = program();
        ctl.stops[0].if_request = false;
        set_mirror_light_clock(&mut ctl, 4.0, true);
        reset_light_runtime(&mut ctl, 20_000.0);
        assert!(!ctl.held);
        ctl.advance(0.5);
        assert!(!ctl.held);
        assert_eq!(ctl.time, 4.5);
    }

    #[test]
    fn a_new_crossing_keeps_its_first_seed_when_returning_to_local_simulation() {
        let mut ctl = program();
        ctl.offset = 0.75;
        reset_light_runtime(&mut ctl, 10.0);
        assert_eq!(ctl.time, 2.75);
        ctl.start(20_000.0);
        ctl.advance(0.5);
        assert_eq!(ctl.time, 3.25);
    }
}

#[cfg(test)]
mod group_density_tests {
    use crate::traffic::pool_density as uvg_density;

    /// Berlin-Spandau's `unsched_vehgroups.txt`: NormalCars 1, Trucks 0, Commercials 1,
    /// Ambulance 1, GDRCars 0.
    const SPANDAU: [i32; 5] = [1, 0, 1, 1, 0];

    #[test]
    fn a_group_off_by_default_drives_where_a_path_asks_for_it() {
        // a Falkensee path: no rule for the normal cars, the GDR cars asked for
        let rules = [(4u16, 1.0f32)];
        assert_eq!(uvg_density(&rules, &SPANDAU, 4), 1.0);
        assert_eq!(uvg_density(&rules, &SPANDAU, 0), 1.0);
        // and nowhere else
        assert_eq!(uvg_density(&[], &SPANDAU, 4), 0.0);
        assert_eq!(uvg_density(&[(0, 0.5)], &SPANDAU, 1), 0.0);
    }

    #[test]
    fn a_default_follows_the_first_group_on_the_path() {
        // commercials (default 1) take the normal cars' density of the path
        assert_eq!(uvg_density(&[(0, 0.4)], &SPANDAU, 2), 0.4);
        assert_eq!(uvg_density(&[(0, 0.0)], &SPANDAU, 2), 0.0);
        assert_eq!(uvg_density(&[], &SPANDAU, 2), 1.0);
        // an own rule wins
        assert_eq!(uvg_density(&[(0, 0.4), (2, 2.0)], &SPANDAU, 2), 2.0);
    }

    #[test]
    fn defaults_naming_each_other_end() {
        assert_eq!(uvg_density(&[], &[1, 3, 2], 1), 0.0);
    }
}

#[cfg(test)]
mod clock_tests {
    use super::super::body_tests::{Fixture, traffic};

    /// (the clock is a double: at 144 frames a second a float lost time after hours)
    #[test]
    fn the_clock_of_the_traffic_keeps_its_pace_after_days() {
        let f = Fixture::new();
        let mut t = traffic(&f, Default::default());
        t.time = 40.0 * 3600.0;
        for _ in 0..1440 {
            t.mirror_tick(1.0 / 144.0);
        }
        assert!((t.time - 40.0 * 3600.0 - 10.0).abs() < 0.01, "{}", t.time);
    }
}
