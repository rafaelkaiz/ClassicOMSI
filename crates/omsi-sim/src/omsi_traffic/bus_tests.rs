//! Timetable vehicles: the rules one by one and buses on small hand-built networks and
//! timetables (docs/OMSI_TRAFFIC.md §5.2 to §5.9).

use glam::DVec3;

use super::drive_tests::lane;
use super::network_tests::line;
use super::timetable_tests::{one_tour, pid, simple, track, trip};
use super::*;

const DT: f64 = 0.05;

/// A straight road north of `n` paths of 300 m, path `i` alone on tile (0, i).
pub(super) fn route(n: i32) -> Network {
    let mut net = Network::new();
    for i in 0..n {
        let tile = net.tile((0, i));
        let curve = line(0.0, 300.0 * i as f64, 0.0, 300.0);
        net.add_spline(tile, i as i64 + 1, curve, false, &[lane(0.0)], &[]);
    }
    net.post_calc();
    net
}

/// A station 4 m right of the middle of every stop's path.
pub(super) fn stations_for(tt: &Timetable) -> Vec<Station> {
    let mut out = vec![
        Station {
            id_code: u32::MAX,
            pos: DVec3::splat(1.0e9),
            heading: 0.0,
            anschmiegdist: None,
            side: 1,
        };
        32
    ];
    for s in tt.trips.iter().flat_map(|t| &t.busstops) {
        let y = 300.0 * s.path.unwrap().tile as f64 + 150.0;
        out[s.station as usize].id_code = s.id_code;
        out[s.station as usize].pos = DVec3::new(4.0, y, 0.0);
    }
    out
}

pub(super) struct Sim {
    pub(super) net: Network,
    pub(super) sched: Schedule,
    pub(super) ailist: AiList,
    pub(super) near: NearTiles,
    pub(super) rng: DelphiRandom,
    pub(super) now: f64,
    pub(super) frame: u32,
    pub(super) today: Today,
    pub(super) others: Vec<MainBody>,
    pub(super) centre: (i32, i32),
    pub(super) drawn: bool,
    pub(super) gone: Vec<ActorId>,
}

/// Everybody aboard or at the stops, as the test says.
#[derive(Default)]
struct People {
    wants: bool,
    using: bool,
}

impl Passengers for People {
    fn wants_stop(&self, _bus: ActorId, _station: u32) -> bool {
        self.wants
    }
    fn still_using(&self, _bus: ActorId, _station: u32) -> bool {
        self.using
    }
}

/// A script that never shuts its doors.
struct NoScript;

impl VehicleScript for NoScript {
    fn run(&mut self, _vars: ScriptVars<'_>, _dt: f32) {}
}

impl Sim {
    /// The player on tile `centre`, the clock at `time` on a Monday, day 100.
    pub(super) fn new(tiles: i32, tt: Timetable, centre: (i32, i32), time: f64) -> Sim {
        let stations = stations_for(&tt);
        let ailist = AiList {
            all_veh: vec![VehicleParams::car()],
            groups: vec![AiGroup {
                ident: "buses".into(),
                types: vec![AiType {
                    vehicle: 0,
                    nonused_count: 1,
                }],
            }],
            random_group: 0,
        };
        Sim {
            net: route(tiles),
            sched: Schedule::new(tt, stations, Fleet::default(), 10, 50),
            ailist,
            near: NearTiles::default(),
            rng: DelphiRandom::new(1),
            now: 500.0,
            frame: 0,
            today: Today {
                date: 100,
                weekday: 0,
                holiday: false,
                school_holidays: false,
                time,
            },
            others: Vec::new(),
            centre,
            drawn: true,
            gone: Vec::new(),
        }
    }

    pub(super) fn update_near(&mut self) {
        self.near
            .update(&self.net, &TrafficDensities::default(), self.centre, 11);
    }

    /// One pass of the thread.
    pub(super) fn make(&mut self) -> usize {
        self.update_near();
        self.sched.check_missing(
            &self.net,
            &self.ailist,
            &self.near,
            &self.others,
            &NoPassengers,
            self.today,
            self.now,
            &mut self.rng,
        )
    }

    pub(super) fn step_with(&mut self, pax: &impl Passengers, script: &mut impl VehicleScript) {
        self.update_near();
        self.net.clear_occupancy();
        for o in &mut self.others {
            self.net.add_occupancy(&mut o.info);
        }
        self.sched.occupy(&mut self.net);
        let f = SchedFrame {
            today: self.today,
            now: self.now,
            dt: DT as f32,
            frame: self.frame,
            mue: 1.0,
            users: &[],
        };
        let drawn = self.drawn;
        let gone = self.sched.frame(
            &mut self.net,
            &mut RuleDensities,
            &mut self.rng,
            &self.ailist,
            &self.near,
            &self.others,
            &f,
            pax,
            script,
            &|_| drawn,
        );
        self.gone.extend(gone);
        self.now += DT;
        self.today.time += DT;
        self.frame += 1;
    }

    pub(super) fn step(&mut self) {
        self.step_with(&NoPassengers, &mut InstantDoors);
    }

    /// Frames until `stop` says so, at most `seconds`. Whether it did.
    pub(super) fn run(&mut self, seconds: f64, mut stop: impl FnMut(&Sim) -> bool) -> bool {
        for _ in 0..(seconds / DT) as u32 {
            self.step();
            if stop(self) {
                return true;
            }
        }
        false
    }

    pub(super) fn bus(&self) -> &Bus {
        &self.sched.buses[0]
    }

    pub(super) fn standing(&self) -> bool {
        self.bus().veh.mode == PaiMode::Standing
    }

    pub(super) fn ctx<'a, P: Passengers>(&'a self, pax: &'a P) -> Ctx<'a, P> {
        Ctx {
            tt: &self.sched.tt,
            stations: &self.sched.stations,
            pax,
            today: self.today,
            near: &self.near,
            bodies: &self.others,
        }
    }

    /// A standing body in the way on `path` at `z`.
    pub(super) fn block(&mut self, id: u32, path: PathId, z: f32) {
        let mut info = PathInfo::new(ActorId(id), Driver::Random, path, z);
        info.place(&self.net);
        self.others.push(MainBody {
            info,
            visible: true,
        });
    }
}

/// Track 0 of eight paths; stops on entries 0, 3 and 7, the middle one due at 200 s and
/// leaving at 230 s with this `stopping`; the tour starts at 1000 s.
pub(super) fn middle_stop(stopping: u8) -> Timetable {
    let mut tt = Timetable {
        tracks: vec![track(0, 8)],
        ..Timetable::default()
    };
    let t = trip(
        &tt,
        0,
        800.0,
        &[
            (0, 0, 0.0, 0.0, 0),
            (1, 3, 200.0, 230.0, stopping),
            (2, 7, 750.0, 750.0, 0),
        ],
    );
    tt.trips.push(t);
    one_tour(&mut tt, &[(0, 1000.0)]);
    tt
}

pub(super) const FAR_AWAY: (i32, i32) = (0, 100);

/// §5.2, §5.3, §5.4
#[test]
fn a_bus_is_created_mid_tour_standing_at_the_start_of_the_path_its_timetable_says() {
    let mut sim = Sim::new(8, simple(), (0, 6), 1250.0);
    assert_eq!(sim.make(), 1);
    let b = sim.bus();
    assert!(b.has_path() && b.info_valid);
    assert_eq!(
        (b.veh.info.path, b.veh.info.path_pos.z, b.veh.info.veloc),
        (pid(2), 0.0, 0.0)
    );
    assert_eq!(b.veh.set_soll, 5);
    assert_eq!(b.veh.info.veh_type, Driver::Timetable);
    assert_eq!(b.veh.mode, PaiMode::Driving);
    // the first stop at or beyond its track entry
    assert_eq!((b.track_entry(), b.next_busstop, b.at_station), (2, 1, -1));
    assert_eq!((b.start_day, b.next_busstop_time), (100, 1460.0));
    assert_eq!((b.terminus.as_str(), b.linie.as_str()), ("End 0", "5"));
}

/// §5.4
#[test]
fn a_bus_whose_place_is_on_a_near_tile_is_made_but_stays_off_the_map() {
    let mut sim = Sim::new(8, simple(), (0, 6), 1650.0);
    assert_eq!(sim.make(), 1);
    assert_eq!(sim.bus().track_entry(), 6);
    assert!(!sim.bus().has_path());
    // it never appears on the tiles round the player
    assert!(!sim.run(45.0, |s| s.bus().has_path()));
    assert_eq!(sim.bus().track_entry(), 6);
}

/// §5.5, §5.8
#[test]
fn a_bus_off_the_end_of_its_last_track_starts_its_tour_again_while_the_first_entry_still_runs() {
    let mut sim = Sim::new(8, simple(), (0, 6), 1650.0);
    sim.make();
    // 1700 s: by the clock it is past its last track entry; the entry after the last is
    // the first, and that one runs until 1800 s
    assert!(sim.run(60.0, |s| s.bus().has_path()));
    assert!((sim.today.time - 1700.0).abs() < 0.2, "{}", sim.today.time);
    let b = sim.bus();
    assert_eq!(
        (b.tour_entry, b.veh.info.path, b.next_busstop),
        (0, pid(0), 0)
    );
    assert_eq!(sim.sched.buses.len(), 1);
}

/// §5.8
#[test]
fn off_the_map_past_the_end_of_its_tour_a_bus_is_removed() {
    let mut sim = Sim::new(8, two_trips(3, 1400.0), (0, 5), 1690.0);
    sim.make();
    let b = sim.bus();
    assert_eq!((b.tour_entry, b.track_entry(), b.has_path()), (1, 2, false));
    // 1700 s: past its last track entry, and the tour's first entry is long over
    assert!(sim.run(20.0, |s| s.sched.buses.is_empty()));
    assert!(sim.today.time > 1700.0);
}

/// §5.4
#[test]
fn at_the_very_start_of_its_tour_a_bus_may_appear_on_a_near_tile() {
    let mut sim = Sim::new(8, simple(), (0, 0), 1000.5);
    assert_eq!(sim.make(), 1);
    // `Refresh_SetPosOnNearTile` comes after the first `SetNewPath`
    assert!(!sim.bus().has_path() && sim.bus().set_pos_on_near_tile);
    sim.step();
    assert!(sim.bus().has_path() && !sim.bus().set_pos_on_near_tile);
    assert_eq!(sim.bus().veh.info.path, pid(0));
}

/// §5.4
#[test]
fn a_bus_that_was_visible_the_frame_before_may_be_put_back_on_a_near_tile() {
    let mut sim = Sim::new(8, simple(), FAR_AWAY, 1250.0);
    sim.make();
    sim.run(2.0, |_| false);
    assert!(sim.bus().has_path() && sim.bus().veh.visible);
    sim.centre = (0, 2);
    sim.update_near();
    let Sim { net, sched, .. } = &mut sim;
    sched.buses[0].veh.lose(net, Lost::TileUnloaded);
    sim.step();
    assert!(sim.bus().has_path());
    assert_eq!(sim.bus().veh.info.path_pos.z < 1.0, true);
}

/// §5.4
#[test]
fn a_bus_is_not_placed_within_reach_of_a_visible_vehicle_except_at_the_start_of_a_trip() {
    let mut sim = Sim::new(8, simple(), FAR_AWAY, 1250.0);
    // radius 2.3 + 2 × 2.3: a body 6 m into the path is too near, an unseen one is not
    sim.block(900, pid(2), 6.0);
    sim.make();
    assert!(!sim.bus().has_path());
    sim.others[0].visible = false;
    sim.step();
    assert!(sim.bus().has_path());

    let mut sim = Sim::new(8, simple(), FAR_AWAY, 1000.5);
    sim.block(900, pid(0), 6.0);
    sim.make();
    sim.step();
    assert!(sim.bus().has_path());
}

/// §5.4
#[test]
fn a_bus_gets_no_path_on_a_tile_that_is_not_loaded_or_past_the_end_of_its_track() {
    let mut sim = Sim::new(8, simple(), FAR_AWAY, 1250.0);
    sim.make();
    let ctx_tile = pid(3).tile;
    sim.net.unload_tile(ctx_tile);
    sim.net.post_calc();
    let net = sim.net.clone();
    let mut bus = sim.bus().clone();
    bus.veh.lost = Some(Lost::TileUnloaded);
    bus.set_track_entry(3);
    assert!(!bus.set_new_path(&net, &sim.ctx(&NoPassengers)));
    bus.set_track_entry(8);
    assert!(!bus.set_new_path(&net, &sim.ctx(&NoPassengers)));
    bus.set_track_entry(4);
    assert!(bus.set_new_path(&net, &sim.ctx(&NoPassengers)));
    assert_eq!(bus.veh.info.path, pid(4));
}

/// §5.4
#[test]
fn on_a_two_way_path_it_faces_the_way_its_next_track_entry_lies() {
    let mut net = route(3);
    for i in 0..3 {
        net.path_mut(pid(i)).unwrap().reverse = 2;
    }
    assert!(!driven_against(&net, pid(1), Some(pid(2)), None));
    assert!(driven_against(&net, pid(1), Some(pid(0)), None));
    assert!(driven_against(&net, pid(1), None, Some(pid(2))));
    assert!(!driven_against(&net, pid(1), None, Some(pid(0))));
    assert!(!driven_against(&net, pid(1), None, None));
    net.path_mut(pid(1)).unwrap().reverse = 1;
    assert!(driven_against(&net, pid(1), Some(pid(2)), None));
    net.path_mut(pid(1)).unwrap().reverse = 0;
    assert!(!driven_against(&net, pid(1), Some(pid(0)), None));
}

/// §5.2
#[test]
fn a_tour_gets_no_vehicle_before_it_begins_nor_while_its_place_is_not_loaded() {
    let mut sim = Sim::new(8, simple(), FAR_AWAY, 990.0);
    assert_eq!(sim.make(), 0);
    sim.today.time = 1250.0;
    sim.now += 1.0;
    sim.net.unload_tile(2);
    sim.net.post_calc();
    assert_eq!(sim.make(), 0);
    // the timetable position reaches a loaded tile
    sim.today.time = 1350.0;
    sim.now += 1.0;
    assert_eq!(sim.make(), 1);
    assert_eq!(sim.bus().veh.info.path, pid(3));
}

/// The same with the trips' running time `time_all`.
fn quick(mut tt: Timetable, time_all: f32) -> Timetable {
    for p in tt.trips.iter_mut().flat_map(|t| &mut t.profiles) {
        p.time_all = time_all;
    }
    tt.refresh_all_lines();
    tt
}

fn two_tours() -> Timetable {
    let mut tt = simple();
    let again = tt.lines[0].tours[0].clone();
    tt.lines[0].tours.push(again);
    tt
}

/// §5.2
#[test]
fn the_thread_makes_one_vehicle_per_pass_and_every_missing_one_while_loading() {
    let mut sim = Sim::new(8, two_tours(), FAR_AWAY, 1250.0);
    assert_eq!(sim.make(), 1);
    assert_eq!(sim.sched.buses.len(), 1);
    // the second bus finds the first, seen by now, on its path's start
    sim.sched.buses[0].veh.visible = true;
    assert_eq!(sim.make(), 1);
    assert_eq!(sim.make(), 0);
    assert_eq!((sim.sched.buses[0].tour, sim.sched.buses[1].tour), (0, 1));
    assert!(sim.sched.buses[0].has_path() && !sim.sched.buses[1].has_path());

    let mut sim = Sim::new(8, two_tours(), FAR_AWAY, 1250.0);
    sim.sched.initializing = true;
    assert_eq!(sim.make(), 2);
}

/// §5.2
#[test]
fn with_nothing_to_make_the_thread_sleeps_half_a_second() {
    let mut sim = Sim::new(8, simple(), FAR_AWAY, 990.0);
    assert_eq!(sim.make(), 0);
    sim.today.time = 1250.0;
    sim.now += 0.2;
    assert_eq!(sim.make(), 0);
    sim.now += 0.4;
    assert_eq!(sim.make(), 1);
}

/// §5.2, §5.9
#[test]
fn lines_above_the_schedule_priority_get_no_vehicles() {
    let mut sim = Sim::new(8, simple(), FAR_AWAY, 1250.0);
    sim.sched.tt.lines[0].priority = 3;
    sim.sched.priority = 2;
    assert_eq!(sim.make(), 0);
    sim.sched.priority = 3;
    sim.now += 1.0;
    assert_eq!(sim.make(), 1);
}

/// §5.2
#[test]
fn no_vehicle_for_an_invalid_tour_a_full_list_or_a_tour_without_an_ai_group() {
    let spoil: [fn(&mut Sim); 4] = [
        |s| s.sched.tt.lines[0].tours[0].invalide = true,
        |s| s.sched.max_count = 1,
        |s| s.sched.tt.lines[0].tours[0].aigroup_index = None,
        |s| s.sched.tt.lines[0].tours[0].valid_on.days[0] = false,
    ];
    for f in spoil {
        let mut sim = Sim::new(8, simple(), FAR_AWAY, 1250.0);
        sim.sched.player_vehicles = 1;
        f(&mut sim);
        assert_eq!(sim.make(), 0);
    }
}

/// §5.2, §5.9
#[test]
fn the_tour_the_player_drives_gets_no_ai_vehicle() {
    let mut sim = Sim::new(8, simple(), FAR_AWAY, 1250.0);
    sim.sched.player_takes_tour(0, 0, 0);
    assert!(sim.sched.tt.lines[0].tours[0].has_normal_veh);
    assert_eq!(sim.make(), 0);
}

/// §5.5
#[test]
fn off_the_map_a_bus_advances_along_its_track_by_the_clock() {
    let mut sim = Sim::new(8, simple(), (0, 1), 1150.0);
    sim.make();
    assert_eq!(
        (
            sim.bus().has_path(),
            sim.bus().track_entry(),
            sim.bus().next_busstop
        ),
        (false, 1, 0)
    );
    sim.run(40.0, |_| false);
    assert_eq!((sim.bus().has_path(), sim.bus().track_entry()), (false, 1));
    // 1200 s: entry 2, still near; the stop on entry 1 lies behind
    sim.run(20.0, |_| false);
    assert_eq!(
        (
            sim.bus().has_path(),
            sim.bus().track_entry(),
            sim.bus().next_busstop
        ),
        (false, 2, 1)
    );
    assert_eq!(sim.bus().next_busstop_time, 1460.0);
    // 1300 s: entry 3 is outside the tiles round the player
    assert!(sim.run(100.0, |s| s.bus().has_path()));
    assert!((sim.today.time - 1300.0).abs() < 0.2, "{}", sim.today.time);
    assert_eq!(
        (sim.bus().veh.info.path, sim.bus().veh.info.path_pos.z),
        (pid(3), 0.0)
    );
}

/// §5.4, §2.5
#[test]
fn a_bus_loses_its_path_with_its_tile_and_is_not_removed_for_it() {
    let mut sim = Sim::new(8, simple(), FAR_AWAY, 1250.0);
    sim.make();
    sim.step();
    let tile = sim.bus().veh.info.path.tile;
    let Sim { net, sched, .. } = &mut sim;
    sched.tile_unloading(net, tile);
    net.unload_tile(tile);
    net.post_calc();
    assert!(!sim.bus().has_path());
    sim.run(5.0, |_| false);
    assert_eq!(sim.sched.buses.len(), 1);
    assert!(!sim.bus().has_path());
}

pub(super) fn at_middle_stop(sim: &Sim) -> bool {
    sim.standing() && sim.bus().next_busstop == 1
}

/// §5.6, §5.7
#[test]
fn a_bus_serves_a_timed_stop_and_waits_for_its_departure_time() {
    let mut sim = Sim::new(8, middle_stop(3), FAR_AWAY, 1000.5);
    sim.make();
    assert!(sim.run(200.0, at_middle_stop));
    let arrived = sim.today.time;
    let b = sim.bus();
    assert!(arrived < 1150.0, "{arrived}");
    assert!(b.next_busstop_dist_min < 5.0 && b.at_station == 1);
    assert_eq!(b.veh.info.blinker, 3);
    assert!(b.holds && b.time_to_depart > 80.0);
    // more than 60 s to go: the engine is off after 6 s
    sim.run(5.0, |_| false);
    assert_ne!(sim.bus().engine, -1);
    sim.run(2.0, |_| false);
    assert_eq!(sim.bus().engine, -1);
    assert!(sim.run(200.0, |s| s.bus().engine == 1));
    assert!((sim.today.time - 1210.0).abs() < 0.2, "{}", sim.today.time);
    assert!(sim.run(200.0, |s| s.bus().next_busstop == 2));
    assert!(
        sim.today.time > 1230.0 && sim.today.time < 1230.3,
        "{}",
        sim.today.time
    );
    assert_eq!(
        (sim.bus().veh.mode, sim.bus().prev_busstop),
        (PaiMode::Driving, Some(1))
    );
}

/// §5.7
#[test]
fn a_bus_leaves_an_untimed_stop_early_after_ten_seconds() {
    let mut sim = Sim::new(8, middle_stop(1), FAR_AWAY, 1000.5);
    sim.make();
    assert!(sim.run(200.0, at_middle_stop));
    let arrived = sim.today.time;
    assert!(!sim.bus().holds && sim.bus().time_to_depart > 80.0);
    assert!(sim.run(60.0, |s| s.bus().next_busstop == 2));
    let waited = sim.today.time - arrived;
    assert!(waited > 10.0 && waited < 10.3, "{waited}");
    assert_ne!(sim.bus().engine, -1);
}

/// §5.6, §5.7
#[test]
fn out_of_sight_every_stop_is_held_to_the_timetable() {
    let mut sim = Sim::new(8, middle_stop(1), FAR_AWAY, 1000.5);
    sim.drawn = false;
    sim.make();
    // also the first stop: its departure is the start of the trip, already past
    assert!(sim.run(200.0, at_middle_stop));
    assert!(sim.bus().holds);
    assert!(sim.run(200.0, |s| s.bus().next_busstop == 2));
    assert!(
        sim.today.time > 1230.0 && sim.today.time < 1230.3,
        "{}",
        sim.today.time
    );
}

/// §5.6
#[test]
fn an_early_bus_drives_through_a_stop_on_demand_with_nobody_for_it() {
    let mut sim = Sim::new(8, middle_stop(0), FAR_AWAY, 1000.5);
    sim.make();
    let mut stood = false;
    assert!(sim.run(200.0, |s| {
        stood |= at_middle_stop(s);
        s.bus().next_busstop == 2
    }));
    assert!(!stood);
    // decided at 50 m from the stop
    let z = sim.bus().veh.info.path_pos.z;
    assert!(
        sim.bus().veh.info.path == pid(3) && z > 95.0 && z < 105.0,
        "{z}"
    );
    assert_eq!(sim.bus().prev_busstop, Some(1));
}

/// §5.6
#[test]
fn a_stop_on_demand_is_served_for_a_passenger() {
    let mut sim = Sim::new(8, middle_stop(0), FAR_AWAY, 1000.5);
    sim.make();
    let people = People {
        wants: true,
        using: false,
    };
    let mut ok = false;
    for _ in 0..4000 {
        sim.step_with(&people, &mut InstantDoors);
        if at_middle_stop(&sim) {
            ok = true;
            break;
        }
    }
    assert!(ok);
}

/// §5.6
#[test]
fn a_stop_that_is_never_served_is_passed_and_not_counted_as_the_previous_stop() {
    let mut sim = Sim::new(8, middle_stop(2), FAR_AWAY, 1000.5);
    sim.make();
    assert!(sim.run(200.0, |s| s.bus().next_busstop == 2));
    assert_eq!(sim.bus().prev_busstop, Some(0));
}

fn decision(sim: &Sim, pax: &People, set: impl Fn(&mut Bus)) -> bool {
    let mut b = sim.bus().clone();
    b.next_busstop = 1;
    b.next_busstop_dist_min = 40.0;
    b.time_to_depart = 0.0;
    b.holds = false;
    set(&mut b);
    b.must_stop(&sim.ctx(pax), 30.0)
}

/// §5.6
#[test]
fn must_stop_goes_by_the_stopping_mode() {
    let nobody = People::default();
    let with = |stopping: u8| {
        let mut sim = Sim::new(8, middle_stop(stopping), FAR_AWAY, 1000.5);
        sim.make();
        sim
    };
    assert!(!decision(&with(0), &nobody, |_| {}));
    assert!(decision(&with(1), &nobody, |_| {}));
    assert!(!decision(&with(2), &nobody, |_| {}));
    assert!(!decision(&with(3), &nobody, |_| {}));
    assert!(decision(&with(4), &nobody, |_| {}));
    // never: not even while the stop is far
    assert!(!decision(&with(2), &nobody, |b| b.next_busstop_dist_min = 500.0));
}

/// §5.6
#[test]
fn the_decision_falls_at_fifty_metres_or_the_stations_anschmiegdist() {
    let nobody = People::default();
    let mut sim = Sim::new(8, middle_stop(0), FAR_AWAY, 1000.5);
    sim.make();
    assert!(decision(&sim, &nobody, |b| b.next_busstop_dist_min = 50.5));
    assert!(!decision(&sim, &nobody, |b| b.next_busstop_dist_min = 49.5));
    let mut b = sim.bus().clone();
    b.next_busstop = 1;
    b.next_busstop_dist_min = 60.0;
    assert!(b.must_stop(&sim.ctx(&nobody), 55.0));
    assert!(!b.must_stop(&sim.ctx(&nobody), 70.0));
}

/// §5.6
#[test]
fn an_early_bus_stops_when_more_than_120_s_early_at_a_held_stop_or_20_s_at_a_timed_one() {
    let nobody = People::default();
    let mut sim = Sim::new(8, middle_stop(0), FAR_AWAY, 1000.5);
    sim.make();
    let held = |ttd: f32| {
        decision(&sim, &nobody, |b| {
            b.holds = true;
            b.time_to_depart = ttd;
        })
    };
    assert!(held(121.0) && !held(119.0));
    assert!(!decision(&sim, &nobody, |b| b.time_to_depart = 500.0));
    let mut sim = Sim::new(8, middle_stop(3), FAR_AWAY, 1000.5);
    sim.make();
    assert!(decision(&sim, &nobody, |b| b.time_to_depart = 21.0));
    assert!(!decision(&sim, &nobody, |b| b.time_to_depart = 19.0));
}

/// §5.6
#[test]
fn the_first_and_the_last_stop_of_a_trip_are_always_served() {
    let nobody = People::default();
    let mut sim = Sim::new(8, middle_stop(0), FAR_AWAY, 1000.5);
    sim.make();
    assert!(decision(&sim, &nobody, |b| b.next_busstop = 0));
    assert!(decision(&sim, &nobody, |b| b.next_busstop = 2));
    let somebody = People {
        wants: true,
        using: false,
    };
    assert!(decision(&sim, &somebody, |_| {}));
}

/// §5.6
#[test]
fn a_stop_is_held_when_timed_or_the_last_before_a_smooth_transition_or_out_of_sight() {
    let nobody = People::default();
    let holds = |stopping: u8, set: &dyn Fn(&mut Bus)| {
        let mut sim = Sim::new(8, middle_stop(stopping), FAR_AWAY, 1000.5);
        sim.make();
        let mut b = sim.bus().clone();
        b.next_busstop = 1;
        b.veh.visible = true;
        set(&mut b);
        b.preamble(&sim.ctx(&nobody));
        b.holds
    };
    assert!(!holds(0, &|_| {}));
    assert!(!holds(1, &|_| {}));
    assert!(holds(3, &|_| {}));
    assert!(holds(4, &|_| {}));
    assert!(holds(0, &|b| b.veh.visible = false));
    // leaving service: nothing is held
    assert!(!holds(3, &|b| b.aussetzen_before_tourentry = Some(0)));
    assert!(!holds(3, &|b| b.info_valid = false));
}

/// §5.6
#[test]
fn the_preamble_gives_the_time_to_depart_and_forbids_lane_changes_on_the_stops_path() {
    let mut sim = Sim::new(8, middle_stop(3), FAR_AWAY, 1000.5);
    sim.make();
    let mut b = sim.bus().clone();
    b.preamble(&sim.ctx(&NoPassengers));
    assert!((b.time_to_depart - (-0.5)).abs() < 1e-3);
    assert!(b.veh.info.no_scheduled_spurwechsel);
    b.next_busstop = 1;
    b.set_dep_time(&sim.sched.tt);
    b.preamble(&sim.ctx(&NoPassengers));
    assert!((b.time_to_depart - 229.5).abs() < 1e-3);
    assert!(!b.veh.info.no_scheduled_spurwechsel);
}

/// §5.6, §5.7
#[test]
fn a_bus_serves_the_stop_from_the_queue_behind_another_and_moves_up_when_the_way_clears() {
    let mut sim = Sim::new(8, middle_stop(1), FAR_AWAY, 1000.5);
    sim.make();
    sim.block(900, pid(3), 152.0);
    assert!(sim.run(200.0, at_middle_stop));
    let b = sim.bus();
    // short of the stop point, inside 0.9 × Anschmiegdist, blocked
    assert!(b.next_busstop_dist_min >= 5.0 && b.next_busstop_dist_min < 27.0);
    assert!(b.veh.stop && b.veh.freedist <= 5.0 && b.at_station == 1);
    sim.run(3.0, |_| false);
    assert!(at_middle_stop(&sim));
    // the way clears: doors shut, up to the stop point, the stop still to serve
    sim.others.clear();
    assert!(sim.run(5.0, |s| !s.standing()));
    assert_eq!(sim.bus().next_busstop, 1);
    assert!(sim.run(30.0, at_middle_stop));
    assert!(sim.bus().next_busstop_dist_min < 5.0);
    let arrived = sim.today.time;
    assert!(sim.run(30.0, |s| s.bus().next_busstop == 2));
    assert!(sim.today.time - arrived > 10.0);
}

/// §5.7 (0x7db53b)
#[test]
fn a_bus_that_waits_in_the_queue_with_its_engine_off_starts_it_to_move_up() {
    let mut sim = Sim::new(8, middle_stop(3), FAR_AWAY, 1000.5);
    sim.make();
    sim.block(900, pid(3), 152.0);
    assert!(sim.run(200.0, at_middle_stop));
    sim.run(8.0, |_| false);
    assert!(at_middle_stop(&sim) && sim.bus().next_busstop_dist_min >= 5.0);
    assert_eq!(sim.bus().engine, -1);
    sim.others.clear();
    assert!(sim.run(5.0, |s| !s.standing()));
    sim.step();
    assert_eq!(sim.bus().engine, 1);
}

/// §5.6
#[test]
fn approaching_the_stop_the_bus_keeps_to_the_stops_line_and_indicates_right() {
    let mut tt = middle_stop(1);
    tt.trips[0].busstops[1].x_path = 2.2;
    let mut sim = Sim::new(8, tt, FAR_AWAY, 1000.5);
    sim.make();
    let mut blinked = false;
    assert!(sim.run(200.0, |s| {
        let b = s.bus();
        if b.next_busstop == 1 && b.veh.approach_x.is_some() && !s.standing() {
            blinked |= b.veh.info.blinker == 3;
            assert!(b.next_busstop_dist_min < 30.0);
            assert!((b.veh.approach_x.unwrap() - 1.5).abs() < 1e-4);
        }
        at_middle_stop(s)
    }));
    assert!(blinked);
    // half the body inside the stop's line less 0.3 m: 2.2 − (1.0 − 0.3)
    let x = sim.bus().veh.info.path_pos.x;
    assert!((x - 1.5).abs() < 0.5, "{x}");
    assert_eq!(sim.bus().station_side, 1);
}

/// §5.6 (0x7db1ea..0x7db24c)
#[test]
fn the_script_gets_the_side_of_the_stop_as_the_map_has_it() {
    let mut sim = Sim::new(8, middle_stop(1), FAR_AWAY, 1000.5);
    sim.net.lht = true;
    sim.make();
    assert!(sim.run(200.0, at_middle_stop));
    assert_eq!(sim.bus().station_side, 1);
}

/// §5.6
#[test]
fn the_stop_point_offset_of_the_vehicle_file_is_added_to_the_distance() {
    let mut sim = Sim::new(8, middle_stop(1), FAR_AWAY, 1000.5);
    sim.ailist.all_veh[0].ai_brake_stoppointoffset = -4.0;
    sim.make();
    assert!(sim.run(200.0, at_middle_stop));
    let short = sim.bus().veh.info.path_pos.z;
    let mut sim = Sim::new(8, middle_stop(1), FAR_AWAY, 1000.5);
    sim.make();
    assert!(sim.run(200.0, at_middle_stop));
    let plain = sim.bus().veh.info.path_pos.z;
    assert!(
        plain - short > 2.5 && plain - short < 5.5,
        "{plain} {short}"
    );
}

/// §5.7
#[test]
fn the_doors_stay_open_while_somebody_is_getting_on_or_off() {
    let mut sim = Sim::new(8, middle_stop(1), FAR_AWAY, 1000.5);
    sim.make();
    assert!(sim.run(200.0, at_middle_stop));
    let people = People {
        wants: true,
        using: true,
    };
    for _ in 0..600 {
        sim.step_with(&people, &mut InstantDoors);
    }
    assert!(at_middle_stop(&sim) && sim.bus().at_station == 1);
    assert!(sim.run(1.0, |s| s.bus().next_busstop == 2));
}

/// §5.7
#[test]
fn a_bus_whose_script_never_stores_zero_never_leaves_its_stop() {
    let mut sim = Sim::new(8, middle_stop(1), FAR_AWAY, 1000.5);
    sim.make();
    assert!(sim.run(200.0, at_middle_stop));
    for _ in 0..1200 {
        sim.step_with(&NoPassengers, &mut NoScript);
    }
    // the program asked for the doors to close and waits for the script's 0
    assert!(at_middle_stop(&sim) && sim.bus().at_station == -1);
    sim.step();
    sim.step();
    assert!(!sim.standing() && sim.bus().next_busstop == 2);
}

/// §5.7
#[test]
fn standing_it_indicates_to_the_kerb() {
    for (lht, blinker) in [(false, 3), (true, 2)] {
        let mut sim = Sim::new(8, middle_stop(1), FAR_AWAY, 1000.5);
        sim.net.lht = lht;
        sim.make();
        assert!(sim.run(200.0, |s| s.standing()));
        sim.step();
        assert_eq!(sim.bus().veh.info.blinker, blinker);
    }
}

/// Two trips of 400 s on tracks of four paths, the second beginning on the last path of
/// the first (or elsewhere), stops on the first and last path of each.
fn two_trips(second_from: u32, second_start: f32) -> Timetable {
    let mut tt = Timetable {
        tracks: vec![track(0, 4), track(second_from, 4)],
        ..Timetable::default()
    };
    for (track, id) in [(0, 0), (1, 10)] {
        let t = trip(
            &tt,
            track,
            400.0,
            &[(id, 0, 0.0, 0.0, 0), (id + 1, 3, 350.0, 360.0, 0)],
        );
        tt.trips.push(t);
    }
    one_tour(&mut tt, &[(0, 1000.0), (1, second_start)]);
    tt
}

/// §5.7, §5.8
#[test]
fn at_the_end_of_a_trip_the_bus_waits_at_the_stop_for_a_linked_next_trip() {
    let mut sim = Sim::new(8, two_trips(3, 1300.0), FAR_AWAY, 1000.5);
    sim.make();
    assert!(sim.run(200.0, |s| s.standing() && s.bus().next_busstop == 1));
    assert!(sim.today.time < 1150.0);
    assert!(sim.bus().holds);
    assert_eq!(sim.bus().next_busstop_time, 1300.0);
    // it stands however long, engine off, the old destination up
    assert!(!sim.run(1275.0 - sim.today.time, |s| !s.standing()));
    assert_eq!(
        (sim.bus().engine, sim.bus().terminus.as_str()),
        (-1, "End 0")
    );
    // 20 s before: engine on and the next trip's destination
    sim.run(6.0, |_| false);
    assert_eq!(
        (sim.bus().engine, sim.bus().terminus.as_str()),
        (1, "End 1")
    );
    assert_eq!(sim.bus().tour_entry, 0);
    // leaving, the tour entry changes at once; it never left the map
    let mut lost = false;
    assert!(sim.run(60.0, |s| {
        lost |= !s.bus().has_path();
        s.bus().tour_entry == 1
    }));
    assert!(!lost);
    assert!(
        sim.today.time > 1300.0 && sim.today.time < 1300.3,
        "{}",
        sim.today.time
    );
    let b = sim.bus();
    assert_eq!(
        (b.trip, b.track, b.track_entry(), b.next_busstop),
        (1, Some(1), 0, 0)
    );
    assert_eq!(b.veh.info.path, pid(3));
    assert!(!b.set_pos_on_near_tile);
    // the first stop of the new trip is the same place: served again, then on along the track
    assert!(sim.run(30.0, |s| s.bus().next_busstop == 1));
    assert!(sim.run(60.0, |s| s.bus().veh.info.path == pid(5)));
}

/// §5.5, §5.8
#[test]
fn when_the_next_trip_starts_elsewhere_the_bus_leaves_the_map_and_reappears_at_its_start_time() {
    // the first track ends at a fork: the road goes on, the second track starts on path 6
    let mut sim = Sim::new(8, two_trips(4, 1200.0), FAR_AWAY, 1000.5);
    let side = sim.net.tile((1, 3));
    sim.net.add_spline(
        side,
        50,
        line(0.0, 1200.0, 90.0, 300.0),
        false,
        &[lane(0.0)],
        &[],
    );
    sim.net.post_calc();
    assert_eq!(sim.net.path(pid(3)).unwrap().next.len(), 2);
    sim.sched.tt.tracks[1] = track(4, 4);
    sim.sched.tt.refresh_all_lines();
    assert!(!sim.sched.tt.entry(0, 0, 0).unwrap().smooth_trans);
    sim.make();
    // after its last stop it runs off the end of its track list and is gone from the map
    assert!(sim.run(200.0, |s| s.bus().next_busstop == 2));
    assert!(sim.run(60.0, |s| !s.bus().has_path()));
    assert_eq!((sim.bus().track_entry(), sim.bus().tour_entry), (4, 0));
    assert!(sim.today.time < 1150.0);
    assert!(!sim.run(1199.5 - sim.today.time, |s| s.bus().has_path()
        || s.sched.buses.is_empty()));
    // at the next entry's start time it is put at the start of the new track
    assert!(sim.run(2.0, |s| s.bus().has_path()));
    let b = sim.bus();
    assert!(sim.today.time >= 1200.0 && sim.today.time < 1200.3);
    assert_eq!(
        (b.tour_entry, b.veh.info.path, b.next_busstop),
        (1, pid(4), 0)
    );
}

/// §5.5
#[test]
fn beyond_its_track_a_bus_follows_a_single_link_and_loses_its_path_at_the_next_fork_or_end() {
    // one trip on the first four of eight paths: nothing forks, so it drives on to the end
    let mut tt = two_trips(3, 1300.0);
    tt.lines[0].tours[0].entries.truncate(1);
    let mut sim = Sim::new(8, quick(tt, 100.0), FAR_AWAY, 1000.5);
    sim.make();
    let id = sim.bus().id();
    assert!(sim.run(200.0, |s| s.bus().veh.info.path == pid(5)));
    assert_eq!(sim.bus().track_entry(), 3);
    assert!(sim.run(200.0, |s| s.sched.buses.is_empty()));
    assert_eq!(sim.gone, vec![id]);
}

/// §5.8, §5.2
#[test]
fn at_the_end_of_its_tour_a_bus_is_removed_at_once_and_never_made_again_that_day() {
    let mut sim = Sim::new(8, quick(simple(), 150.0), FAR_AWAY, 1000.5);
    sim.make();
    let id = sim.bus().id();
    assert!(sim.sched.tt.lines[0].tours[0].has_normal_veh);
    assert!(sim.run(300.0, |s| s.bus().next_busstop == 3));
    assert!(sim.bus().has_path());
    // it drives on to the end of its track; the frame it runs off it, it is gone
    let mut off_map_frames = 0;
    assert!(sim.run(60.0, |s| {
        off_map_frames += s.sched.buses.iter().filter(|b| !b.has_path()).count();
        s.sched.buses.is_empty()
    }));
    assert_eq!((off_map_frames, sim.gone.clone()), (0, vec![id]));
    assert!(sim.net.held_by(id).is_empty());
    let tour = &sim.sched.tt.lines[0].tours[0];
    assert!(!tour.has_normal_veh);
    assert_eq!(tour.tag_erledigt, 100);
    // were the clock back inside the tour, its place loaded: its day is done
    sim.today.time = 1100.0;
    sim.now += 1.0;
    assert_eq!(sim.make(), 0);
    sim.sched.tt.lines[0].tours[0].tag_erledigt = 99;
    assert!(sim.sched.tour_missing(&sim.net, 0, 0, &sim.today).is_some());
    sim.sched.tt.lines[0].tours[0].tag_erledigt = 100;
    // the next day it gets a vehicle again
    sim.today.date = 101;
    sim.today.weekday = 1;
    sim.today.time = 1100.0;
    sim.now += 1.0;
    assert_eq!(sim.make(), 1);
    assert_eq!(sim.bus().start_day, 101);
}

/// §5.8
#[test]
fn only_the_last_entry_of_a_tour_ends_it() {
    let mut sim = Sim::new(8, two_trips(3, 1300.0), FAR_AWAY, 1000.5);
    sim.make();
    let mut b = sim.bus().clone();
    b.veh.lost = Some(Lost::EndOfNetwork);
    b.set_track_entry(4);
    b.next_busstop = 2;
    assert!(!sim.sched.not_needed(&b));
    b.tour_entry = 1;
    assert!(sim.sched.not_needed(&b));
    // on the last entry, still on its track: stays
    b.set_track_entry(3);
    assert!(!sim.sched.not_needed(&b));
    // a vehicle told to leave service goes once it has no path
    b.tour_entry = 0;
    b.aussetzen_before_tourentry = Some(1);
    assert!(sim.sched.not_needed(&b));
    b.veh.lost = None;
    assert!(!sim.sched.not_needed(&b));
    // a path-bound vehicle without valid data and without a path
    let mut b = sim.bus().clone();
    b.info_valid = false;
    b.veh.lost = Some(Lost::EndOfNetwork);
    b.path_fixed = false;
    assert!(!sim.sched.not_needed(&b));
    b.path_fixed = true;
    assert!(sim.sched.not_needed(&b));
}

/// §5.8
#[test]
fn a_station_link_tour_ends_once_all_its_stops_are_done() {
    let mut sim = Sim::new(8, simple(), FAR_AWAY, 1000.5);
    sim.make();
    let mut b = sim.bus().clone();
    b.track = None;
    b.next_busstop = 2;
    assert!(!sim.sched.not_needed(&b));
    b.next_busstop = 3;
    assert!(sim.sched.not_needed(&b));
}

/// §5.9
#[test]
fn a_bus_whose_tour_the_player_takes_leaves_service_at_its_next_stop_and_is_removed() {
    let mut sim = Sim::new(8, middle_stop(1), FAR_AWAY, 1000.5);
    sim.sched.depot_termini.insert(0, "Depot".into());
    sim.make();
    let id = sim.bus().id();
    sim.run(2.0, |_| false);
    sim.sched.player_takes_tour(0, 0, 0);
    sim.step();
    let b = sim.bus();
    assert!(b.aussetzen_betriebsfahrt && !b.holds);
    assert_eq!(
        (b.terminus.as_str(), b.linie.as_str(), b.veh.info.veh_type),
        ("Depot", "", Driver::Timetable)
    );
    // it serves its next stop; leaving it, it is random traffic, here off the near tiles
    assert!(sim.run(60.0, |s| s.sched.buses.is_empty()));
    assert_eq!(sim.gone, vec![id]);
    assert!(sim.today.time < 1060.0);
    sim.run(2.0, |_| false);
    assert!(sim.sched.buses.is_empty());
}

/// §5.9
#[test]
fn out_of_service_on_the_near_tiles_it_drives_on_as_random_traffic() {
    let mut sim = Sim::new(8, middle_stop(1), (0, 1), 1000.5);
    sim.make();
    sim.step();
    sim.sched.player_takes_tour(0, 0, 0);
    assert!(sim.run(60.0, |s| s.bus().veh.info.veh_type == Driver::Random));
    assert!(sim.bus().has_path());
    // it goes where its lane leads and is taken off outside the near tiles
    assert!(sim.run(120.0, |s| s.sched.buses.is_empty()));
}

/// §5.9
#[test]
fn a_bus_the_player_hands_over_on_its_track_carries_on_as_a_timetable_bus() {
    let mut sim = Sim::new(8, middle_stop(1), FAR_AWAY, 1250.0);
    sim.make();
    let tt = sim.sched.tt.clone();
    let mut b = sim.bus().clone();
    assert_eq!((b.track_entry(), b.next_busstop), (2, 1));
    b.veh.info.veh_type = Driver::Player;
    b.veh.mode = PaiMode::Off;
    b.veh.info.path = pid(1);
    b.at_station = 0;
    assert!(b.give_to_ai(&tt));
    assert_eq!(
        (b.veh.info.veh_type, b.veh.mode),
        (Driver::Timetable, PaiMode::Standing)
    );
    assert_eq!((b.track_entry(), b.at_station, b.path_fixed), (1, -1, true));
    // beyond the next stop's path, or off the track: a service run to the depot
    b.take_back();
    assert_eq!(
        (b.veh.info.veh_type, b.veh.mode, b.at_station),
        (Driver::Player, PaiMode::Off, 0)
    );
    b.depot_terminus = "Depot".into();
    b.linie = "5".into();
    b.veh.info.path = pid(5);
    assert!(!b.give_to_ai(&tt));
    assert_eq!(
        (b.veh.info.veh_type, b.terminus.as_str(), b.linie.as_str()),
        (Driver::Random, "Depot", "")
    );
}

/// §5.5
/// §5.5, §5.7: at the end of a station link the next trip's destination is not shown yet.
#[test]
fn a_station_link_bus_keeps_its_destination_until_its_next_trip() {
    let link = |from: u32| StnLink {
        entries: (0..4)
            .map(|i| TrackEntry::at(pid(from + i), 300.0 * i as f32))
            .collect(),
        laenge: 900.0,
        busstop_end_trackentry: Some(3),
        visible: true,
    };
    let mut tt = two_trips(3, 1600.0);
    tt.tracks[0] = track(0, 7);
    tt.stn_links = vec![link(0), link(3)];
    let mut t = trip(
        &tt,
        0,
        600.0,
        &[
            (0, 0, 0.0, 0.0, 0),
            (1, 3, 300.0, 300.0, 1),
            (10, 6, 600.0, 600.0, 0),
        ],
    );
    t.track = None;
    t.stn_links = vec![vec![0], vec![1], vec![]];
    t.busstops[2].trackentry = 3;
    t.target = "End 0".into();
    tt.trips[0] = t;
    one_tour(&mut tt, &[(0, 1000.0), (1, 1600.0)]);
    let smooth = &mut tt.lines[0].tours[0].entries[0].smooth_trans;
    *smooth = true;
    let mut sim = Sim::new(8, tt, FAR_AWAY, 1000.5);
    sim.make();
    assert!(sim.run(200.0, |s| s.standing() && s.bus().next_busstop == 1));
    let mut moved = 0.0f64;
    let mut last = sim.bus().veh.pose.pos;
    assert!(sim.run(400.0, |s| {
        let pos = s.bus().veh.pose.pos;
        moved = moved.max(pos.distance(last));
        last = pos;
        s.bus().next_busstop == 2
    }));
    assert!(moved < 2.0, "{moved}");
    assert_eq!(sim.bus().terminus, "End 0");
}

#[test]
fn a_station_link_bus_switches_to_the_link_leaving_the_stop_it_has_done() {
    let link = |from: u32| StnLink {
        entries: (0..4)
            .map(|i| TrackEntry::at(pid(from + i), 300.0 * i as f32))
            .collect(),
        laenge: 900.0,
        busstop_end_trackentry: Some(3),
        visible: true,
    };
    let mut tt = Timetable {
        tracks: vec![track(0, 7)],
        stn_links: vec![link(0), link(3)],
        ..Timetable::default()
    };
    let mut t = trip(
        &tt,
        0,
        600.0,
        &[
            (0, 0, 0.0, 0.0, 0),
            (1, 3, 300.0, 300.0, 1),
            (2, 6, 600.0, 600.0, 0),
        ],
    );
    t.track = None;
    t.stn_links = vec![vec![0], vec![1], vec![]];
    t.busstops[2].trackentry = 3;
    tt.trips.push(t);
    tt.tracks.clear();
    one_tour(&mut tt, &[(0, 1000.0)]);
    let mut sim = Sim::new(8, tt, FAR_AWAY, 1000.5);
    sim.make();
    let b = sim.bus();
    assert_eq!(
        (b.track, b.stnlink, b.track_entry(), b.veh.info.path),
        (None, Some(0), 0, pid(0))
    );
    assert!(sim.run(200.0, |s| s.standing() && s.bus().next_busstop == 1));
    assert_eq!((sim.bus().stnlink, sim.bus().track_entry()), (Some(0), 3));
    assert!(sim.run(30.0, |s| s.bus().next_busstop == 2));
    assert_eq!((sim.bus().stnlink, sim.bus().track_entry()), (Some(1), 0));
    assert!(sim.bus().has_path());
    // the last stop done: the tour is over, the bus goes in the same frame
    assert!(sim.run(200.0, |s| s.sched.buses.is_empty()));
    assert_eq!(sim.gone.len(), 1);
}

/// §5.7, §2.5
#[test]
fn a_timetable_bus_is_never_removed_for_standing_and_its_wait_time_never_counts() {
    let mut sim = Sim::new(8, middle_stop(1), FAR_AWAY, 1000.5);
    sim.make();
    sim.block(900, pid(1), 100.0);
    sim.run(260.0, |_| false);
    let b = sim.bus();
    assert!(b.has_path() && b.veh.stop && b.veh.waittime == 0.0);
}

/// §3.5 step 2
#[test]
fn approaching_a_stop_the_steering_goes_by_the_reference_points_error() {
    let net = route(1);
    let seg = net.path(pid(0)).unwrap();
    let mut info = PathInfo::new(ActorId(1), Driver::Timetable, pid(0), 10.0);
    info.veloc = 3.0;
    let p = VehicleParams::car();
    let mut st = Steering {
        hdg_ist: 5.0,
        ..Steering::default()
    };
    steer(&mut st, &p, seg, &info, 1.0, 10.0, 10.8, 0.05);
    assert!(st.x_diff < 0.9);
    let mut st = Steering {
        hdg_ist: 5.0,
        approaching_busstop: true,
        ..Steering::default()
    };
    steer(&mut st, &p, seg, &info, 1.0, 10.0, 10.8, 0.05);
    assert_eq!(st.x_diff, 1.0);
}

/// §5.1
#[test]
fn after_tiles_change_the_vehicles_follow_the_tracks_as_looked_up_again() {
    let mut sim = Sim::new(8, simple(), FAR_AWAY, 1250.0);
    sim.make();
    sim.sched.tt.tracks[0].entries[5].path = NO_PATH;
    sim.sched.network_changed(&sim.net);
    let list = sim.bus().veh.track.as_ref().unwrap();
    assert_eq!(
        (list.entry, list.entries[4], list.entries[5]),
        (2, pid(4), NO_PATH)
    );
}

#[test]
fn the_stop_target_is_on_the_kerb_side_of_the_lane_whichever_way_it_is_driven() {
    assert!((super::bus::stop_target(2.05, 0.95, false) - 1.1).abs() < 1e-5);
    assert!((super::bus::stop_target(2.05, 0.95, true) + 1.1).abs() < 1e-5);
    assert!((super::bus::stop_target(-2.05, 0.95, true) + 1.1).abs() < 1e-5);
}

#[test]
fn a_bus_short_of_its_new_list_s_first_path_is_put_on_it_by_position() {
    let net = route(3);
    let ids = [PathId { tile: 1, path: 0 }, PathId { tile: 2, path: 0 }];
    let seg = net.path(ids[0]).unwrap();
    let h = seg.heading(0.0);
    let back = glam::DVec3::new(h.sin(), h.cos(), 0.0) * -5.0;
    let pose = super::place::Pose {
        pos: seg.point_at(0.0, 1.0) + back,
        heading: h,
    };
    let (entry, x, z, reverse) = super::bus::entry_by_position(&net, &ids, &pose, 0.0).unwrap();
    assert_eq!((entry, reverse), (0, false));
    assert!((x - 1.0).abs() < 1e-3 && (z + 5.0).abs() < 1e-3);
    let (_, x, z, _) = super::bus::entry_by_position(&net, &ids, &pose, 3.0).unwrap();
    assert!((x - 1.0).abs() < 1e-3 && (z + 2.0).abs() < 1e-3);
    let against = super::place::Pose {
        heading: h + std::f64::consts::PI,
        ..pose
    };
    assert!(super::bus::entry_by_position(&net, &ids, &against, 0.0).is_none());
    let later = [ids[1], ids[0]];
    let far = super::bus::entry_by_position(&net, &later, &pose, 0.0).unwrap();
    assert_eq!(far.0, 0);
    let beyond = super::place::Pose {
        pos: net.path(ids[1]).unwrap().point_at(10.0, 0.0),
        ..pose
    };
    assert_eq!(
        super::bus::entry_by_position(&net, &ids, &beyond, 0.0).map(|e| e.0),
        Some(1)
    );
}

#[test]
fn the_stop_wishes_answer_for_the_people_aboard_at_the_stop_and_at_the_doors() {
    let mut w = super::game::StopWishes::default();
    assert!(!w.wants_stop(ActorId(7), 40) && !w.still_using(ActorId(7), 40));
    w.waiting.insert(40);
    assert!(w.wants_stop(ActorId(7), 40) && !w.wants_stop(ActorId(7), 41));
    w.aboard.insert(8);
    assert!(w.wants_stop(ActorId(8), 41) && !w.wants_stop(ActorId(7), 41));
    w.using.insert(8);
    assert!(w.still_using(ActorId(8), 41) && !w.still_using(ActorId(7), 41));
}

/// §5.9
#[test]
fn a_tour_is_the_players_while_they_drive_it_and_the_ais_again_after() {
    let mut sim = Sim::new(8, simple(), FAR_AWAY, 1250.0);
    sim.sched.set_player_tours(&[(0, 0, 0)]);
    assert_eq!(sim.make(), 0);
    let mut sim = Sim::new(8, simple(), FAR_AWAY, 1250.0);
    sim.sched.set_player_tours(&[(0, 0, 0)]);
    sim.sched.set_player_tours(&[]);
    assert!(!sim.sched.tt.lines[0].tours[0].has_normal_veh);
    assert_eq!(sim.make(), 1);
}

/// `TProgMan` 0x70d160
#[test]
fn after_the_clock_is_set_a_bus_is_where_its_tour_is_then_or_gone() {
    let mut sim = Sim::new(8, simple(), (0, 6), 1250.0);
    sim.make();
    let (id, before) = (sim.bus().id(), sim.bus().veh.info.path);
    sim.today.time = 1100.0;
    sim.sched.time_was_set = true;
    sim.step();
    let b = sim.bus();
    assert!(b.info_valid && b.id() == id);
    assert_ne!((b.has_path(), b.veh.info.path), (true, before));
    assert!(b.track_entry() < 2, "{}", b.track_entry());
    sim.today.time = 80_000.0;
    sim.sched.time_was_set = true;
    sim.step();
    assert!(sim.sched.buses.is_empty());
    assert!(sim.gone.contains(&id));
}

/// §8.6 (0x7e72d7, 0x7e7483) and 0x7e72bd
#[test]
fn after_the_clock_is_set_two_buses_for_one_stop_queue_and_drive() {
    let mut tt = two_tours();
    for (tour, start) in tt.lines[0].tours.iter_mut().zip([1020.0, 1000.0]) {
        tour.entries[0].start_time = start;
    }
    tt.refresh_all_lines();
    let mut sim = Sim::new(8, tt, FAR_AWAY, 1300.0);
    sim.sched.initializing = true;
    assert_eq!(sim.make(), 2);
    sim.sched.initializing = false;
    for b in &mut sim.sched.buses {
        b.veh.mode = PaiMode::Standing;
    }
    sim.today.time = 1131.0;
    sim.sched.time_was_set = true;
    sim.step();
    let at = |i: usize| {
        let info = &sim.sched.buses[i].veh.info;
        300.0 * info.path.tile as f32 + info.path_pos.z
    };
    assert!(at(1) - at(0) > STOP_ORDER_GAP - 1.0, "{} {}", at(0), at(1));
    let driving = |b: &Bus| b.veh.mode == PaiMode::Driving;
    assert!(sim.sched.buses.iter().all(driving));
}

/// 0x7e71fe..0x7e7292, 0x7e737a..0x7e73ba
#[test]
fn a_bus_the_new_time_has_at_the_same_place_is_not_moved() {
    let mut sim = Sim::new(8, simple(), FAR_AWAY, 1130.0);
    sim.sched.initializing = true;
    sim.make();
    sim.sched.initializing = false;
    let b = &mut sim.sched.buses[0];
    assert!(b.has_path());
    b.veh.info.path_pos.z += 20.0;
    b.veh.mode = PaiMode::Standing;
    let (path, z) = (b.veh.info.path, b.veh.info.path_pos.z);
    sim.today.time = 1131.0;
    sim.sched.time_was_set = true;
    sim.step();
    let b = sim.bus();
    assert!(b.has_path() && b.veh.info.path == path);
    assert!((b.veh.info.path_pos.z - z).abs() < 1.0);
    assert_eq!(b.veh.mode, PaiMode::Standing);
}

/// §8.6: the same while the map loads, whichever of the two is made first.
#[test]
fn two_buses_made_on_one_path_for_one_stop_queue_in_the_order_they_leave() {
    for (starts, ahead) in [([1000.0, 1020.0], 0), ([1020.0, 1000.0], 1)] {
        let mut tt = two_tours();
        for (tour, start) in tt.lines[0].tours.iter_mut().zip(starts) {
            tour.entries[0].start_time = start;
        }
        tt.refresh_all_lines();
        let mut sim = Sim::new(8, tt, FAR_AWAY, 1130.0);
        sim.sched.initializing = true;
        assert_eq!(sim.make(), 2);
        sim.sched.initializing = false;
        let z = |s: &Sim, i: usize| {
            let info = &s.sched.buses[i].veh.info;
            300.0 * info.path.tile as f32 + info.path_pos.z
        };
        let behind = 1 - ahead;
        assert_eq!(z(&sim, ahead) - z(&sim, behind), STOP_ORDER_GAP);
        let mut nearest = f32::INFINITY;
        assert!(sim.run(120.0, |s| {
            nearest = nearest.min(z(s, ahead) - z(s, behind));
            s.sched.buses[behind].next_busstop > 0
        }));
        let length = sim.bus().veh.info.radius;
        assert!(nearest > length, "{starts:?}: {nearest} m apart");
    }
}
