use super::planning::lane_open_to;
use super::*;

#[cfg(test)]
mod reaction_factor_tests {
    use super::model::scale_reaction;

    #[test]
    fn factor_one_leaves_the_drawn_reaction_untouched() {
        for r in [0.2_f32, 0.3, 0.8, 1.1] {
            assert_eq!(scale_reaction(r, 1.0), r);
        }
    }

    #[test]
    fn a_smaller_factor_shortens_it_down_to_the_pull_out_wait() {
        assert!((scale_reaction(0.8, 0.5) - 0.4).abs() < 1e-6);
        // (0.6 x 0.5 = 0.3 would be under the floor: held at it)
        assert!((scale_reaction(0.6, 0.5) - crate::ai_motion::PULL_OUT_WAIT).abs() < 1e-6);
    }

    #[test]
    fn a_reaction_drawn_under_the_floor_is_never_raised() {
        assert!((scale_reaction(0.3, 0.5) - 0.3).abs() < 1e-6);
        assert!((scale_reaction(0.3, 0.75) - 0.3).abs() < 1e-6);
    }

    #[test]
    fn a_larger_factor_lengthens_it() {
        assert!((scale_reaction(0.8, 2.0) - 1.6).abs() < 1e-6);
        assert!((scale_reaction(0.3, 2.0) - 0.6).abs() < 1e-6);
    }

    #[test]
    fn a_factor_that_is_not_a_number_changes_nothing() {
        assert_eq!(scale_reaction(0.8, f32::NAN), 0.8);
        assert_eq!(scale_reaction(0.8, f32::INFINITY), 0.8);
    }
}

#[cfg(test)]
mod honk_factor_tests {}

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
mod junction_arrival_tests {
    use crate::traffic::AiState;
}

#[cfg(test)]
mod group_density_tests {
    use crate::traffic::pool_density as uvg_density;
    use glam::DVec2;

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
mod way_user_tests {
    use super::*;
    use crate::traffic::{Crossing, LaneBuilder};

    fn street(start: DVec3, heading: f64, length: f64, radius: f64) -> crate::traffic::Lane {
        LaneBuilder::arc(start, heading, length, radius, 0.0, LaneKind::Street, 3.0)
    }

    /// A road north (lane 0) forking into straight on (1) and a left turn (2).
    fn fork() -> Network {
        let a = street(DVec3::ZERO, 0.0, 50.0, 0.0);
        let b = street(a.end(), 0.0, 20.0, 0.0);
        let mut c = street(a.end(), 0.0, 15.7, -10.0);
        c.turn = 1;
        let mut net = Network {
            lanes: vec![a, b, c],
            ..Default::default()
        };
        net.link(1.5);
        net.build_grid();
        net
    }

    /// A side road's car 15 m before the meeting place with the main road the bus drives on.
    fn side_road_car(speed: f32) -> AiState {
        let mut st = AiState::new(0, 0.0, 1);
        st.speed = speed;
        st.accept_gap = 5.0;
        st
    }

    /// Two lanes running into one (lane 0 from the south, lane 1 slanting in from the
    /// south-east) and on as lane 2.
    fn joint() -> Network {
        let main = LaneBuilder::polyline(
            vec![DVec3::ZERO, DVec3::new(0.0, 50.0, 0.0)],
            LaneKind::Street,
            3.0,
        );
        let side = LaneBuilder::polyline(
            vec![DVec3::new(30.0, 20.0, 0.0), DVec3::new(0.0, 50.0, 0.0)],
            LaneKind::Street,
            3.0,
        );
        let on = LaneBuilder::polyline(
            vec![DVec3::new(0.0, 50.0, 0.0), DVec3::new(0.0, 120.0, 0.0)],
            LaneKind::Street,
            3.0,
        );
        let mut net = Network {
            lanes: vec![main, side, on],
            ..Default::default()
        };
        net.link(1.5);
        net.build_grid();
        net
    }
}

#[cfg(test)]
mod signal_entry_tests {
    use super::*;
    use crate::traffic::{LaneBuilder, LaneKey};

    fn lane(id: Option<i64>, light: Option<(usize, usize)>) -> crate::traffic::Lane {
        let mut lane = LaneBuilder::arc(DVec3::ZERO, 0.0, 20.0, 0.0, 0.0, LaneKind::Street, 3.0);
        lane.source = 2;
        lane.key = id.map(|id| LaneKey {
            tile: (0, 0),
            id,
            path: 0,
        });
        lane.traffic_light = light;
        lane
    }

    #[test]
    fn a_signal_does_not_require_scenery_identity() {
        let mut net = Network {
            lanes: vec![lane(None, None), lane(None, Some((0, 1)))],
            ..Default::default()
        };
        let way = [(0, -5.0), (1, 15.0)];
        assert_eq!(entry_light(&net, &way, 1), Some((0, 1)));
        net.lanes[1].source = 1;
        net.lanes[1].key = Some(LaneKey {
            tile: (0, 0),
            id: 10,
            path: 0,
        });
        assert_eq!(entry_light(&net, &way, 1), Some((0, 1)));
    }

    #[test]
    fn junction_interior_deduplication_keeps_the_next_junction_signal() {
        let net = Network {
            lanes: vec![
                lane(Some(10), Some((0, 0))),
                lane(Some(10), Some((0, 1))),
                lane(Some(11), Some((1, 0))),
            ],
            ..Default::default()
        };
        let way = [(0, -5.0), (1, 15.0), (2, 35.0)];
        assert_eq!(entry_light(&net, &way, 0), Some((0, 0)));
        assert_eq!(entry_light(&net, &way, 1), None);
        assert_eq!(entry_light(&net, &way, 2), Some((1, 0)));
    }

    #[test]
    fn a_second_light_of_the_same_object_needs_room_between_the_stop_lines() {
        // two paths of one crossing object, both lit; the car came in through lane 0's.
        let mut net = Network {
            lanes: vec![lane(Some(10), Some((0, 0))), lane(Some(10), Some((0, 1)))],
            ..Default::default()
        };
        net.prev = vec![Vec::new(), vec![0]];
        // a stop-line stub: the second line 0.9 m past the first lies under the car
        assert_eq!(entry_light(&net, &[(0, -5.0), (1, -4.1)], 1), None);
        // a real lane to drive up in (a footpath's second line 20 m in): it holds
        assert_eq!(entry_light(&net, &[(0, -5.0), (1, 15.0)], 1), Some((0, 1)));
    }
}

#[cfg(test)]
mod lane_permission_tests {
    use super::*;
    use crate::traffic::LaneBuilder;

    #[test]
    fn lane_changes_follow_type_and_pool_permissions() {
        let mut lane = LaneBuilder::arc(DVec3::ZERO, 0.0, 20.0, 0.0, 0.0, LaneKind::Street, 3.0);
        let mut state = AiState::new(0, 0.0, 1);
        lane.no_cars = true;
        lane.rule_bus = true;
        assert!(!lane_open_to(&lane, &state));
        state.veh_type = 1;
        assert!(
            lane_open_to(&lane, &state),
            "taxis may use an explicitly open bus lane"
        );
        state.veh_type = 2;
        assert!(lane_open_to(&lane, &state));
        state.traffic_pool = Some((2, vec![1, 1, 1].into()));
        lane.group_density = vec![(2, 0.0)];
        assert!(!lane_open_to(&lane, &state));
        lane.group_density = vec![(2, 0.5)];
        lane.density = 0.0;
        assert!(
            lane_open_to(&lane, &state),
            "the specific pool rule matches route-planning semantics"
        );
        lane.group_density.clear();
        state.traffic_pool = Some((2, vec![1, 1, 0].into()));
        assert!(
            !lane_open_to(&lane, &state),
            "disabled default groups remain closed without a path override"
        );
    }
}

/// The traffic simulation on its own: no world, no renderer, a network made up here and a
/// vehicle type of two small files. `TrafficSim::assemble` and `TrafficSim::place_car` are the
/// parts of `Traffic::new` and `Traffic::create_car` that need neither.
#[cfg(test)]
mod headless_tests {
    use super::*;
    use crate::ai_traffic::setup::RandomTypes;
    use crate::traffic::LaneBuilder;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// A vehicle type with no model and no scripts, in a folder of its own.
    struct Fixture {
        dir: std::path::PathBuf,
        ty: Arc<VehicleType>,
    }

    impl Fixture {
        fn new() -> Fixture {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let dir = std::env::temp_dir().join(format!(
                "omsi-traffic-headless-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("car.bus"), "[model]\nmodel.cfg\n[mass]\n7\n").unwrap();
            std::fs::write(dir.join("model.cfg"), "").unwrap();
            let ty = Arc::new(VehicleType::load_ai(&dir, &dir.join("car.bus")).unwrap());
            Fixture { dir, ty }
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    /// A straight street north: `lengths` metres of lanes one after the other, ending in a
    /// dead end.
    fn road(lengths: &[f64]) -> Network {
        let mut lanes: Vec<crate::traffic::Lane> = Vec::new();
        let mut start = DVec3::ZERO;
        for &len in lengths {
            let l = LaneBuilder::arc(start, 0.0, len, 0.0, 0.0, LaneKind::Street, 3.0);
            start = l.end();
            lanes.push(l);
        }
        let mut net = Network {
            lanes,
            ..Default::default()
        };
        net.link(1.5);
        net
    }

    fn traffic(f: &Fixture, net: Network) -> TrafficSim {
        let random = RandomTypes {
            types: Vec::new(),
            groups: Vec::new(),
            group_curves: false,
            group_uvg: Vec::new(),
            uvg_defaults: Vec::new(),
        };
        TrafficSim::assemble(
            &f.dir,
            net,
            random,
            Vec::new(),
            HashMap::new(),
            (Vec::new(), Vec::new()),
            Vec::new(),
            (1.0, 0),
            0,
        )
    }

    /// A random car of the fixture's type on `lane` at `s` (as `create_car` puts one, without
    /// its picture and the ground under it).
    fn add_car(t: &mut TrafficSim, f: &Fixture, lane: usize, s: f32, seed: u64) -> u64 {
        let vehicle = VehicleInstance::new(
            f.ty.clone(),
            crate::VehicleHost::new(crate::SimClock::default()),
        );
        t.place_car(
            vehicle,
            LaneKind::Street,
            lane,
            s,
            f.ty.clone(),
            seed,
            None,
            None,
            None,
            None,
        )
    }

    fn car(t: &TrafficSim, id: u64) -> &AiCar {
        t.cars.iter().find(|c| c.id == id).unwrap()
    }

    #[test]
    fn the_same_start_makes_the_same_traffic() {
        let run = || {
            let f = Fixture::new();
            let mut t = traffic(&f, road(&[200.0, 200.0]));
            for (k, s) in [15.0, 45.0, 80.0].into_iter().enumerate() {
                add_car(&mut t, &f, 0, s, 7 + k as u64 * 0x9E37_79B9);
            }
            for _ in 0..200 {
                t.tick(0.05, None);
            }
            t.cars
                .iter()
                .map(|c| (c.id, c.state.lane, c.state.s, c.state.speed))
                .collect::<Vec<_>>()
        };
        assert_eq!(run(), run());
    }
}
