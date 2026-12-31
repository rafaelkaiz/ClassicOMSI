//! Pedestrians and the stops' people (docs/OMSI_TRAFFIC.md §6.2 to §6.6, §6.9, §1.7).

use glam::DVec3;

use super::look_tests::{body, crossroads_of, look};
use super::network_tests::line;
use super::people::{THK_FREE, THK_FRONT, THK_FRONT_FRONT, THK_TOO_CLOSE};
use super::stops::{RANGE, RANGE_FIXED};
use super::timetable_tests::simple;
use super::*;

pub(super) const DT: f64 = 0.05;

pub(super) fn foot(offset_x: f32, reverse: u8) -> SplinePathSpec {
    SplinePathSpec {
        typ: TYP_FOOT,
        offset_x,
        offset_y: 0.0,
        width: 2.0,
        reverse,
    }
}

pub(super) fn road() -> SplinePathSpec {
    SplinePathSpec {
        typ: TYP_ROAD,
        offset_x: 0.0,
        offset_y: 0.0,
        width: 3.0,
        reverse: 0,
    }
}

pub(super) fn day(time: f64) -> Today {
    Today {
        date: 100,
        weekday: 0,
        holiday: false,
        school_holidays: false,
        time,
    }
}

pub(super) struct Town {
    pub(super) net: Network,
    pub(super) dens: TrafficDensities,
    pub(super) near: NearTiles,
    pub(super) people: People,
    pub(super) rng: DelphiRandom,
    pub(super) now: f64,
    pub(super) time: f64,
    pub(super) frame: u32,
    pub(super) centre: (i32, i32),
    pub(super) cars: Vec<MainBody>,
    pub(super) buses: Vec<BusView>,
    pub(super) tt: Option<Timetable>,
    pub(super) tour_vehicles: Vec<TourVehicle>,
    pub(super) drawn: bool,
    pub(super) player: Option<DVec3>,
    /// The paths of every tile, in the order of the lanes.
    pub(super) paths: Vec<Vec<PathId>>,
}

/// A strip running north through the tiles (0, 0), (0, 1), …, 300 m on each, with the
/// lanes given, and a pool of `pool` people; the player on tile (0, `centre`).
pub(super) fn town(tiles: i32, lanes: &[SplinePathSpec], pool: usize, centre: i32) -> Town {
    let mut net = Network::new();
    let paths = (0..tiles)
        .map(|k| {
            let tile = net.tile((0, k));
            let curve = line(0.0, 300.0 * k as f64, 0.0, 300.0);
            net.add_spline(tile, k as i64 + 1, curve, false, lanes, &[])
        })
        .collect();
    net.post_calc();
    let mut dens = TrafficDensities::new(vec![VehGroup::new(0)]);
    dens.rebuild(&net);
    let mut rng = DelphiRandom::new(7);
    let people = People::new(pool, 1000, 11, &mut rng);
    let mut t = Town {
        net,
        dens,
        near: NearTiles::default(),
        people,
        rng,
        now: 100.0,
        time: 0.0,
        frame: 0,
        centre: (0, centre),
        cars: Vec::new(),
        buses: Vec::new(),
        tt: None,
        tour_vehicles: Vec::new(),
        drawn: true,
        player: None,
        paths,
    };
    t.settle();
    t
}

impl Town {
    /// Two updates of the near tiles: none is newly near when the people next run.
    pub(super) fn settle(&mut self) {
        self.near.update(&self.net, &self.dens, self.centre, 11);
        self.near.update(&self.net, &self.dens, self.centre, 11);
    }

    pub(super) fn step_with(&mut self, tickets: &mut dyn Tickets) {
        self.near.update(&self.net, &self.dens, self.centre, 11);
        self.dens.clear_counts();
        for c in &self.cars {
            self.dens.count(&self.net, &c.info);
        }
        self.people.count(&self.net, &mut self.dens);
        self.dens.calculate_all(&self.net);
        self.net.clear_occupancy();
        for c in &mut self.cars {
            self.net.add_occupancy(&mut c.info);
        }
        self.people.occupy(&mut self.net);
        let f = PeopleFrame {
            now: self.now,
            dt: DT as f32,
            frame: self.frame,
            buses: &self.buses,
            tt: self.tt.as_ref(),
            today: day(self.time),
            tour_vehicles: &self.tour_vehicles,
            player: self.player,
        };
        let drawn = self.drawn;
        self.people.frame(
            &mut self.net,
            &mut self.dens,
            &self.near,
            &mut self.rng,
            &self.cars,
            &f,
            tickets,
            &|_| drawn,
        );
        self.now += DT;
        self.time += DT;
        self.frame += 1;
    }

    pub(super) fn step(&mut self) {
        self.step_with(&mut NoTickets);
    }

    pub(super) fn run(&mut self, seconds: f64) {
        for _ in 0..(seconds / DT).round() as u32 {
            self.step();
        }
    }

    /// Puts person `i` on `path` at `z`, in the middle of it.
    pub(super) fn walker(&mut self, i: usize, path: PathId, z: f32, reverse: bool) {
        let x = self.net.path(path).unwrap().offset_x;
        let p = &mut self.people.persons[i];
        p.info.path = path;
        p.info.path_pos.z = z;
        p.info.path_pos.x = x;
        p.info.reverse = reverse;
        p.soll_x = x;
        p.has_path = true;
        p.place(&self.net);
    }

    pub(super) fn count(&self, mode: ModeEx) -> usize {
        let is = |p: &&Person| p.mode_ex == mode;
        self.people.persons.iter().filter(is).count()
    }
}

/// A stop 1.5 m right of the road at `y` with three places on the pavement, the first a
/// seat.
pub(super) fn stop_at(id: u32, name: &str, y: f64) -> Stop {
    let mut s = Stop::new(id, name, 0, DVec3::new(1.5, y, 0.0), 0.0);
    s.preset_max = 3.0;
    s.preset_min = 3.0;
    s.preset_aussteiger = 1.0;
    s.set_places(
        (0..3)
            .map(|k| WaitPlace {
                pos: DVec3::new(5.0, y - 1.0 + k as f64, 0.0),
                heading: -1.5,
                sitting: k == 0,
                tile: 0,
            })
            .collect(),
    );
    s
}

/// A road with a two-way footpath on its right and the stops A, B and C beside it.
pub(super) fn stops_town(pool: usize) -> Town {
    let mut t = town(1, &[road(), foot(5.0, 2)], pool, 0);
    let stops = vec![
        stop_at(0, "A", 60.0),
        stop_at(1, "B", 160.0),
        stop_at(2, "C", 260.0),
    ];
    t.people.set_stops(stops, &t.net, None);
    t
}

/// §6.2
#[test]
fn the_pool_is_made_once_and_everybody_starts_as_a_pedestrian_without_a_path() {
    let mut t = town(3, &[foot(5.0, 2)], 12, 1);
    assert_eq!(t.people.persons.len(), 12);
    for p in &t.people.persons {
        assert!(p.in_pool() && !p.renderme);
        assert!((0.9..=1.3).contains(&p.max_speed), "{}", p.max_speed);
        let b = &p.info;
        assert_eq!((b.x_l, b.x_r, b.z_b, b.z_f), (-0.35, 0.35, -0.25, 0.25));
    }
    t.run(120.0);
    assert_eq!(t.people.persons.len(), 12);
}

/// §6.2
#[test]
fn at_most_half_the_pool_walks_the_footpaths() {
    let mut t = town(5, &[foot(5.0, 0)], 4, 2);
    let mut most = 0;
    for _ in 0..4000 {
        t.step();
        most = most.max(t.people.walkers());
    }
    assert_eq!(most, 2);
}

/// §6.3
#[test]
fn a_person_appears_a_metre_into_a_footpath_start_at_a_random_place_across_it() {
    let mut t = town(5, &[foot(5.0, 0)], 2, 2);
    t.step();
    let p = t.people.persons.iter().find(|p| p.walks()).expect("placed");
    assert_eq!(p.info.path, t.paths[1][0]);
    assert!((1.0..1.02).contains(&p.info.path_pos.z));
    assert!((p.info.path_pos.x - 5.0).abs() <= 0.825);
    assert_eq!(p.soll_x, p.info.path_pos.x);
    assert_eq!(p.dist_timer, 0.0);
}

/// §6.3
#[test]
fn a_tile_turning_near_gets_its_pedestrians() {
    let mut t = town(6, &[road(), foot(5.0, 0)], 2, 2);
    t.dens.act_passenger = 0.0;
    t.step();
    assert_eq!(t.people.walkers(), 0);
    t.dens.act_passenger = 1.0;
    t.centre = (0, 3);
    t.step();
    let new_tile = t.net.tile_at((0, 4)).unwrap();
    let p = t.people.persons.iter().find(|p| p.walks()).expect("placed");
    assert_eq!(p.info.path, t.paths[4][1]);
    assert!(p.info.path.tile == new_tile && p.info.path_pos.z < 0.02);
}

/// §6.3
#[test]
fn nobody_appears_while_the_footpaths_line_carries_its_share() {
    let mut t = town(5, &[foot(5.0, 0)], 4, 2);
    t.dens.act_passenger = 0.0;
    t.run(60.0);
    assert_eq!(t.people.walkers(), 0);
}

/// §6.3
#[test]
fn a_visible_vehicle_too_near_takes_the_path_away_again() {
    for (visible, placed) in [(true, 0), (false, 1)] {
        let mut t = town(5, &[foot(5.0, 0)], 2, 2);
        let mut info = body(&t.net, 1, t.paths[1][0], 1.0);
        info.path_pos.x = 5.0;
        info.place(&t.net);
        t.cars.push(MainBody { info, visible });
        t.step();
        assert_eq!(t.people.walkers(), placed, "{visible}");
    }
}

/// §6.3
#[test]
fn a_one_way_footpath_that_ends_takes_the_person_back_to_the_pool() {
    let mut t = town(1, &[foot(5.0, 0)], 2, 0);
    t.dens.act_passenger = 0.0;
    t.walker(0, t.paths[0][0], 297.0, false);
    t.run(5.0);
    assert!(t.people.persons[0].in_pool());
    assert!(t.net.held_by(ActorId(1000)).is_empty());
}

/// §6.3
#[test]
fn a_two_way_footpath_that_ends_turns_the_person_round() {
    let mut t = town(1, &[foot(5.0, 2)], 2, 0);
    t.walker(0, t.paths[0][0], 297.0, false);
    t.run(6.0);
    let p = &t.people.persons[0];
    assert!(p.walks() && p.info.reverse);
    assert!(p.info.path_pos.z < 300.0 && p.info.path_pos.z > 290.0);
}

/// §6.3, §6.10
#[test]
fn a_pedestrian_on_a_tile_that_is_no_longer_near_or_is_unloaded_loses_the_path() {
    let mut t = town(5, &[foot(5.0, 2)], 2, 1);
    t.dens.act_passenger = 0.0;
    t.walker(0, t.paths[0][0], 150.0, false);
    t.walker(1, t.paths[1][0], 150.0, false);
    t.step();
    assert_eq!(t.people.walkers(), 2);
    let tile = t.paths[1][0].tile;
    t.people.tile_unloading(&mut t.net, tile);
    assert!(t.people.persons[1].in_pool() && t.people.persons[0].walks());
    t.centre = (0, 2);
    t.step();
    assert!(t.people.persons[0].in_pool());
}

/// §6.4
#[test]
fn a_pedestrian_walks_at_their_own_speed_along_the_path() {
    let mut t = town(1, &[foot(5.0, 0)], 2, 0);
    t.dens.act_passenger = 0.0;
    t.walker(0, t.paths[0][0], 10.0, false);
    t.run(20.0);
    let p = &t.people.persons[0];
    assert_eq!((p.act_speed, p.state), (p.max_speed, 1));
    let walked = p.info.path_pos.z - 10.0;
    assert!((walked - 20.0 * p.max_speed).abs() < 0.3, "{walked}");
    assert!((p.pos.y - p.info.path_pos.z as f64).abs() < 1e-3 && p.renderme);
}

/// §6.4
#[test]
fn a_pedestrian_keeps_the_place_across_the_path_they_were_given() {
    let mut t = town(1, &[foot(5.0, 0)], 2, 0);
    t.dens.act_passenger = 0.0;
    t.walker(0, t.paths[0][0], 10.0, false);
    t.people.persons[0].soll_x = 5.6;
    t.run(1.0);
    let x = t.people.persons[0].info.path_pos.x;
    assert!(x > 5.05 && x < 5.6, "{x}");
    t.run(30.0);
    assert!((t.people.persons[0].info.path_pos.x - 5.6).abs() < 0.02);
}

/// §3.7 (0x720708..0x72076c)
#[test]
fn a_pedestrian_keeps_the_place_across_the_path_onto_the_next_path() {
    let mut t = town(2, &[foot(5.0, 0)], 2, 0);
    t.dens.act_passenger = 0.0;
    let (first, second) = (t.paths[0][0], t.paths[1][0]);
    t.net.path_mut(second).unwrap().offset_x = -3.0;
    t.walker(0, first, 299.5, false);
    t.people.persons[0].info.path_pos.x = 5.3;
    t.people.persons[0].soll_x = 5.3;
    t.run(1.0);
    let p = &t.people.persons[0];
    assert_eq!(p.info.path, second);
    assert!(
        (p.info.path_pos.x + 2.7).abs() < 0.02,
        "{}",
        p.info.path_pos.x
    );
    assert!((p.soll_x + 2.7).abs() < 1e-3, "{}", p.soll_x);
}

/// §6.4, §3.4
#[test]
fn a_pedestrian_stops_behind_a_slower_one_and_walks_through_one_coming_the_other_way() {
    let mut t = town(1, &[foot(5.0, 2)], 4, 0);
    t.dens.act_passenger = 0.0;
    t.walker(1, t.paths[0][0], 10.0, false);
    t.walker(0, t.paths[0][0], 12.0, false);
    t.walker(2, t.paths[0][0], 40.0, true);
    t.people.persons[1].max_speed = 1.3;
    t.people.persons[0].max_speed = 0.9;
    t.people.persons[2].max_speed = 1.3;
    let (mut held, mut met) = (0, false);
    for _ in 0..300 {
        t.step();
        let p = &t.people.persons;
        held += (p[1].soll_speed == 0.0) as u32;
        met |= (p[2].info.path_pos.z - p[0].info.path_pos.z).abs() < 0.1;
        assert_eq!(p[2].soll_speed, 1.3);
    }
    let z = |i: usize| t.people.persons[i].info.path_pos.z;
    assert!(held > 0 && met);
    assert!(z(0) - z(1) < 1.0 && z(2) < z(1));
}

/// The town on the crossroads of the look ahead's tests.
fn at_crossroads(typ_a: u8, typ_b: u8) -> (Town, PathId, PathId, PathId) {
    let c = crossroads_of(typ_a, typ_b);
    let mut t = town(1, &[foot(500.0, 0)], 2, 0);
    t.net = c.net;
    t.dens.rebuild(&t.net);
    t.dens.act_passenger = 0.0;
    t.near = NearTiles::default();
    t.settle();
    (t, c.lead_a, c.a, c.lead_b)
}

/// §6.4, §1.7
#[test]
fn a_pedestrian_waits_for_a_car_that_reserved_the_crossing_first() {
    let (mut t, lead_a, a, lead_b) = at_crossroads(TYP_FOOT, TYP_ROAD);
    let car = body(&t.net, 1, lead_b, 78.0);
    look(&mut t.net, std::slice::from_ref(&car), 0);
    t.cars.push(MainBody {
        info: car,
        visible: false,
    });
    t.walker(0, lead_a, 90.0, false);
    t.run(30.0);
    let p = &t.people.persons[0];
    let stretch = t.net.path(a).unwrap().crossing_min;
    assert_eq!((p.act_speed, p.state), (0.0, 1));
    assert!(p.info.path == lead_a || p.info.path_pos.z + 0.25 < stretch);
    t.net.release(ActorId(1));
    t.cars.clear();
    t.run(30.0);
    assert!(t.people.persons[0].info.path != lead_a || t.people.persons[0].in_pool());
}

/// §6.4, §1.7
#[test]
fn a_car_waits_for_a_pedestrian_who_reserved_the_crossing_first() {
    let (mut t, lead_a, a, lead_b) = at_crossroads(TYP_ROAD, TYP_FOOT);
    t.walker(0, lead_b, 95.0, false);
    for _ in 0..8 {
        t.step();
    }
    let all = vec![
        body(&t.net, 1, lead_a, 78.0),
        t.people.persons[0].info.clone(),
    ];
    assert_eq!(look(&mut t.net, &all, 0).koll, Koll::Crossing(a));
}

/// §6.4
#[test]
fn a_pedestrian_stands_at_once_before_a_closed_footpath() {
    let mut t = town(2, &[foot(5.0, 0)], 2, 0);
    t.dens.act_passenger = 0.0;
    let next = t.paths[1][0];
    t.net.path_mut(next).unwrap().blockiert = 1;
    t.walker(0, t.paths[0][0], 295.0, false);
    t.run(20.0);
    let p = &t.people.persons[0];
    assert_eq!((p.act_speed, p.state, p.kolltype), (0.0, 0, 2));
    assert!(p.info.path == t.paths[0][0] && p.info.path_pos.z > 299.0);
}

/// §6.9
#[test]
fn a_person_walks_straight_at_a_target_and_stops_short_of_it_with_waitbeforeend() {
    let mut rng = DelphiRandom::new(1);
    for (wait, rest, mode) in [
        (false, 0.0, Mode::AtTarget),
        (true, 0.7, Mode::WaitBeforeTarget),
    ] {
        let mut p = Person::new(ActorId(1), &mut rng);
        p.target = DVec3::new(3.0, 4.0, 0.0);
        p.wait_before_end = wait;
        p.mode_ex = ModeEx::WalkingToBusPre;
        let mut frames = 0;
        while p.mode != mode && frames < 1000 {
            p.walk_to_target(0.05);
            frames += 1;
        }
        let left = p.pos.distance(p.target);
        assert!((left - rest).abs() < 0.08, "{wait}: {left}");
        let direct = (5.0 - rest as f32) / p.max_speed / 0.05;
        assert!((frames as f32) < direct + 25.0, "{frames}");
        assert_eq!(p.act_speed, 0.0);
    }
}

/// §6.9
#[test]
fn a_person_walking_to_a_target_stops_behind_somebody_within_60_cm_ahead() {
    let mut t = stops_town(2);
    for p in &mut t.people.persons {
        p.my_station = Some(0);
        p.mode_ex = ModeEx::WalkingToBusPre;
        p.mode = Mode::WalkToTarget;
    }
    let check = |dy: f64, heading: f64, set: &dyn Fn(&mut Person), want: u8| {
        let mut people = t.people.clone();
        people.persons[1].pos = DVec3::new(0.0, dy, 0.0);
        people.persons[1].heading = heading;
        set(&mut people.persons[1]);
        assert_eq!(people.collision_of(0), want, "{dy} {heading}");
    };
    check(0.5, 0.0, &|_| {}, THK_FRONT);
    check(0.7, 0.0, &|_| {}, THK_FREE);
    check(-0.5, 0.0, &|_| {}, THK_TOO_CLOSE);
    check(0.5, 3.0, &|_| {}, THK_FRONT_FRONT);
    check(0.5, 3.0, &|p| p.sub = SubMode::WaitForTicketBuy, THK_FRONT);
    check(0.5, 3.0, &|p| p.collision = THK_FRONT, THK_FREE);
    check(0.5, 0.0, &|p| p.mode = Mode::Stop, THK_FREE);
    let elsewhere = |p: &mut Person| {
        p.my_station = Some(1);
        p.my_bus = Some(ActorId(9));
    };
    check(0.5, 0.0, &elsewhere, THK_FREE);
    check(0.5, 0.0, &|p| p.my_station = Some(1), THK_FRONT);
    check(0.5, 0.0, &|p| p.pos.z = 2.0, THK_FREE);
    let mut people = t.people.clone();
    people.persons[1].pos = DVec3::new(0.3, 0.4, 0.0);
    people.persons[1].heading = -1.2;
    assert_eq!(people.collision_of(0), THK_FRONT_FRONT);
    let mut people = t.people.clone();
    people.persons[0].mode_ex = ModeEx::WalkingToBus;
    people.persons[1].pos = DVec3::new(0.0, 0.5, 0.0);
    assert_eq!(people.collision_of(0), THK_FREE);
}

/// §6.9
#[test]
fn a_blocked_person_stands_and_outside_turns_100_degrees_aside_from_somebody_facing() {
    let mut rng = DelphiRandom::new(1);
    let mut p = Person::new(ActorId(1), &mut rng);
    p.target = DVec3::new(0.0, 10.0, 0.0);
    p.mode_ex = ModeEx::WalkingToBusPre;
    for _ in 0..40 {
        p.walk_to_target(0.05);
    }
    assert_eq!(p.act_speed, p.max_speed);
    p.collision = THK_FRONT;
    for _ in 0..20 {
        p.walk_to_target(0.05);
    }
    assert!(p.act_speed == 0.0 && p.heading.abs() < 1e-6);
    p.collision = THK_FRONT_FRONT;
    for _ in 0..20 {
        p.walk_to_target(0.05);
    }
    assert!(p.act_speed == 0.0 && (p.heading + 1.745).abs() < 1e-6);
}

/// §6.5
#[test]
fn a_stop_coming_into_range_is_filled_at_once_with_people_put_on_its_waiting_places() {
    let mut t = stops_town(10);
    t.step();
    assert_eq!(t.people.at_stop(0), 3);
    assert_eq!(t.count(ModeEx::WaitingForBus), 9);
    let mut ys: Vec<f64> = t
        .people
        .persons
        .iter()
        .filter(|p| p.my_station == Some(0))
        .map(|p| {
            assert_eq!((p.pos.x, p.heading, p.mode), (5.0, -1.5, Mode::Stop));
            assert_eq!(p.state, if p.pos.y == 59.0 { 2 } else { 0 });
            p.pos.y
        })
        .collect();
    ys.sort_by(f64::total_cmp);
    assert_eq!(ys, [59.0, 60.0, 61.0]);
    assert!(t.people.stops[0].taken.iter().all(|t| *t));
    assert_eq!(t.people.persons.len(), 10);
}

/// §6.5
#[test]
fn a_person_put_at_a_stop_without_a_timetable_has_no_destination_and_1_to_20_km_to_ride() {
    let mut t = stops_town(9);
    t.step();
    for p in &t.people.persons {
        assert!((1.0..20.0).contains(&p.way_to_go) && p.target_station.is_none());
    }
}

/// §6.5
#[test]
fn the_wanted_count_is_the_presets_mean_times_the_factors_capped_by_the_waiting_places() {
    let mut s = stop_at(0, "A", 0.0);
    s.preset_max = 10.0;
    s.preset_min = 6.0;
    s.random_factor = 1.25;
    s.refresh_wanted(0.5, 50.0, 0.8);
    assert_eq!(s.wanted, 2);
    s.refresh_wanted(1.0, 100.0, 1.0);
    assert_eq!(s.wanted, 3);
    s.set_places(Vec::new());
    s.refresh_wanted(1.0, 100.0, 1.0);
    assert_eq!(s.wanted, 0);
}

/// §6.5
#[test]
fn the_random_factor_spreads_by_the_presets_range_over_their_sum() {
    let mut rng = DelphiRandom::new(3);
    let mut s = stop_at(0, "A", 0.0);
    s.preset_max = 6.0;
    s.preset_min = 2.0;
    let (mut lo, mut hi) = (f32::MAX, f32::MIN);
    for _ in 0..500 {
        s.draw_random_factor(&mut rng);
        lo = lo.min(s.random_factor);
        hi = hi.max(s.random_factor);
    }
    assert!((0.5..0.52).contains(&lo) && (1.48..=1.5).contains(&hi));
    s.preset_max = 0.0;
    s.draw_random_factor(&mut rng);
    assert_eq!(s.random_factor, 1.0);
}

/// §6.5
#[test]
fn after_the_first_fill_a_stop_takes_one_person_a_frame_once_10_to_15_s_have_passed() {
    let mut t = stops_town(10);
    t.people.pass_factor = 40.0;
    t.step();
    assert_eq!(t.people.at_stop(0), 1);
    t.people.pass_factor = 100.0;
    t.run(9.9);
    assert_eq!(t.people.at_stop(0), 1);
    let mut grew = Vec::new();
    for k in 0..120 {
        let before = t.people.at_stop(0);
        t.step();
        if t.people.at_stop(0) > before {
            assert_eq!(t.people.at_stop(0), before + 1);
            grew.push(k);
        }
    }
    assert_eq!(grew.len(), 2);
    assert!(grew[0] >= 2 && grew[1] <= 104, "{grew:?}");
}

/// §6.5
#[test]
fn on_its_first_run_a_stop_takes_anybody_walking_and_later_only_people_not_drawn() {
    for (first_run, taken) in [(true, vec![0, 1]), (false, vec![1])] {
        let mut t = stops_town(2);
        t.walker(0, t.paths[0][1], 150.0, false);
        t.people.persons[0].renderme = true;
        t.people.stops[0].first_run = first_run;
        t.people.stops[0].wanted = 3;
        t.people.add_missing(0, false, &t.net, &mut t.rng);
        let got: Vec<usize> = (0..2)
            .filter(|i| t.people.persons[*i].my_station == Some(0))
            .collect();
        assert_eq!(got, taken, "{first_run}");
        assert!(!t.people.stops[0].first_run);
    }
}

/// §6.5
#[test]
fn a_stop_takes_people_out_of_a_bus_that_is_not_drawn_but_never_out_of_the_players() {
    for (player, taken) in [(false, true), (true, false)] {
        let mut t = stops_town(1);
        t.people.stops[0].first_run = false;
        t.people.stops[0].wanted = 1;
        let state = t.people.buses.entry(ActorId(5)).or_default();
        state.player = player;
        state.seat_taken = vec![true, false, false];
        let p = &mut t.people.persons[0];
        p.mode_ex = ModeEx::SittingInBus;
        p.in_world = false;
        p.my_bus = Some(ActorId(5));
        p.seat_bus = Some(0);
        t.people.add_missing(0, false, &t.net, &mut t.rng);
        assert_eq!(t.people.persons[0].my_station == Some(0), taken, "{player}");
        assert_eq!(t.people.buses[&ActorId(5)].seat_taken[0], !taken);
    }
}

/// §6.5, §6.10
#[test]
fn a_stop_that_leaves_the_near_tiles_or_whose_tile_is_unloaded_sends_its_people_to_the_pool() {
    for unload in [false, true] {
        let mut t = stops_town(10);
        t.run(1.0);
        assert_eq!(t.count(ModeEx::WaitingForBus), 9);
        if unload {
            t.people.tile_unloading(&mut t.net, 0);
        } else {
            t.centre = (5, 5);
            t.step();
        }
        assert!(t.people.persons.iter().all(|p| p.in_pool()), "{unload}");
        assert!(t.people.stops.iter().all(|s| s.taken.iter().all(|t| !*t)));
    }
}

/// §6.5
#[test]
fn a_call_weighs_fully_from_4_min_before_to_20_min_after_and_fades_over_15_and_40() {
    for (timediff, factor) in [
        (1000.0, 0.0),
        (900.0, 0.0),
        (570.0, 0.5),
        (240.0, 1.0),
        (0.0, 1.0),
        (-1200.0, 1.0),
        (-1800.0, 0.5),
        (-2400.0, 0.0),
    ] {
        let got = short_time_factor(timediff);
        assert!((got - factor).abs() < 1e-6, "{timediff}");
    }
}

/// The stops A, B and C of the trip of `simple()`: departures 1150, 1460 and 1750.
pub(super) fn timetable_stops() -> (Vec<Stop>, Timetable) {
    let tt = simple();
    let mut stops = vec![
        stop_at(0, "A", 60.0),
        stop_at(1, "B", 160.0),
        stop_at(2, "C", 260.0),
    ];
    refresh_schedule(&mut stops, &tt);
    (stops, tt)
}

/// §6.5
#[test]
fn a_stop_lists_the_calls_of_the_tours_at_it_but_not_where_they_do_not_stop() {
    let (mut stops, mut tt) = timetable_stops();
    let call = StopCall {
        line: 0,
        tour: 0,
        entry: 0,
        busstop: 1,
        time: 1460.0,
    };
    assert_eq!(stops[1].calls, [call]);
    tt.trips[0].profiles[0].stop_times[1].stopping = 2;
    refresh_schedule(&mut stops, &tt);
    assert!(stops[1].calls.is_empty());
    assert_eq!(stops[0].calls.len(), 1);
}

/// §6.5
#[test]
fn a_destination_is_every_later_stop_reached_by_the_trips_terminus_or_a_stop_from_it_on() {
    let (stops, _) = timetable_stops();
    let names = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(
        stops[0].termini,
        [
            Terminus {
                target: "B".into(),
                pretarget: "A".into(),
                pretargetdist: 900.0,
                termini: names(&["End 0", "B", "C"]),
            },
            Terminus {
                target: "C".into(),
                pretarget: "B".into(),
                pretargetdist: 900.0,
                termini: names(&["End 0", "C"]),
            },
        ]
    );
    assert_eq!(stops[1].termini.len(), 1);
    assert!(stops[2].termini.is_empty());
}

/// §6.5
#[test]
fn a_tour_counts_for_the_stops_from_15_min_before_it_begins() {
    let tt = simple();
    assert_ne!(tt.check_tour_time(0, 0, &day(500.0)).0, 0);
    assert_eq!(tt.check_tour_time_from(0, 0, &day(500.0), 900.0).0, 0);
    assert_ne!(tt.check_tour_time_from(0, 0, &day(50.0), 900.0).0, 0);
}

/// §6.5
#[test]
fn a_call_counts_by_its_time_until_the_tours_vehicle_has_done_it() {
    let (mut stops, tt) = timetable_stops();
    let names: Vec<String> = stops.iter().map(|s| s.name.clone()).collect();
    let weights = [0.0, 1.0, 3.0];
    let on_tour = |next_busstop| TourVehicle {
        line: 0,
        tour: 0,
        tour_entry: 0,
        next_busstop,
        aussetzen: None,
    };
    let s = &mut stops[0];
    let mut factor = |time: f64, vehicles: &[TourVehicle]| {
        s.refresh_arrivals(&tt, &day(time), vehicles, &names, &weights);
        s.time_factor()
    };
    assert_eq!(factor(50.0, &[]), 0.0);
    assert!((factor(580.0, &[]) - 0.5).abs() < 1e-4);
    assert_eq!(factor(910.0, &[]), 1.0);
    assert_eq!(factor(1200.0, &[]), 0.0);
    assert_eq!(factor(1200.0, &[on_tour(0)]), 1.0);
    assert_eq!(factor(1200.0, &[on_tour(1)]), 0.0);
    assert_eq!(factor(910.0, &[on_tour(1)]), 0.0);
}

/// §6.5
#[test]
fn destinations_are_weighted_by_the_alighting_preset_and_the_ride_time_and_sum_to_one() {
    let (mut stops, tt) = timetable_stops();
    let names: Vec<String> = stops.iter().map(|s| s.name.clone()).collect();
    stops[0].refresh_arrivals(&tt, &day(1000.0), &[], &names, &[0.0, 1.0, 3.0]);
    let a = &stops[0].alighting;
    let (b, c) = (200.0 / 900.0, 3.0 * 500.0 / 900.0);
    assert_eq!((a[0].target.as_str(), a[1].target.as_str()), ("B", "C"));
    assert!((a[0].probability - b / (b + c)).abs() < 1e-5);
    assert!((a[1].probability - c / (b + c)).abs() < 1e-5);
    assert_eq!(a[0].departure, 1150.0);
    let mut rng = DelphiRandom::new(5);
    let to_c = (0..1000)
        .filter(|_| stops[0].draw_destination(&mut rng).unwrap().0 == "C")
        .count();
    assert!((840..930).contains(&to_c), "{to_c}");
}

/// §6.5
#[test]
fn a_trip_that_gives_a_stops_alighting_preset_overrides_the_stations() {
    let (mut stops, mut tt) = timetable_stops();
    let names: Vec<String> = stops.iter().map(|s| s.name.clone()).collect();
    for t in &mut tt.trips {
        for b in &mut t.busstops {
            if names.get(b.station as usize).is_some_and(|n| n == "C") {
                b.aussteiger = Some(0.0);
            }
        }
    }
    stops[0].refresh_arrivals(&tt, &day(1000.0), &[], &names, &[0.0, 1.0, 3.0]);
    let a = &stops[0].alighting;
    assert!((a[0].probability - 1.0).abs() < 1e-5 && a[1].probability == 0.0);
}

/// §6.5
#[test]
fn the_gather_point_is_a_metre_to_the_kerb_and_a_metre_on_and_places_count_on_that_side() {
    let mut s = stop_at(0, "A", 60.0);
    assert_eq!(s.gotopoint(false), DVec3::new(2.5, 61.0, 0.0));
    assert_eq!(s.gotopoint(true), DVec3::new(0.5, 61.0, 0.0));
    let at = |x: f64, y: f64| DVec3::new(1.5 + x, 60.0 + y, 0.0);
    assert!(s.in_reach(false, at(9.0, 9.0)) && s.in_reach(false, at(2.0, -29.0)));
    assert!(!s.in_reach(false, at(-2.0, 0.0)) && !s.in_reach(false, at(2.0, 11.0)));
    assert!(!s.in_reach(false, at(2.0, -31.0)) && !s.in_reach(false, at(11.0, 0.0)));
    assert!(s.in_reach(true, at(-2.0, 0.0)));
    s.side = 2;
    assert!(s.in_reach(false, at(-2.0, 0.0)) && s.in_reach(false, at(2.0, 0.0)));
}

/// §6.5
#[test]
fn the_stops_footpath_is_the_nearest_one_on_the_pavements_side() {
    let t = town(1, &[foot(-1.0, 2), road(), foot(6.0, 2)], 0, 0);
    let (left, right) = (t.paths[0][0], t.paths[0][2]);
    let mut s = Stop::new(0, "A", 0, DVec3::new(1.5, 100.0, 0.0), 0.0);
    assert_eq!(s.find_pax_path(&t.net, false), Some(right));
    assert_eq!(s.find_pax_path(&t.net, true), Some(left));
    s.side = 1;
    assert_eq!(s.find_pax_path(&t.net, false), Some(left));
    s.side = 2;
    assert_eq!(s.find_pax_path(&t.net, false), Some(left));
    s.side = 0;
    s.heading = std::f64::consts::PI;
    assert_eq!(s.find_pax_path(&t.net, false), Some(left));
    let none = town(1, &[road()], 0, 0);
    assert_eq!(s.find_pax_path(&none.net, false), None);
}

/// §6.6
#[test]
fn a_stop_is_in_range_within_60_m_and_within_30_m_of_a_vehicle_fixed_to_its_path() {
    for (pathfixed, range) in [(false, RANGE), (true, RANGE_FIXED)] {
        for (off, inside) in [(-1.0, true), (1.0, false)] {
            let mut t = stops_town(0);
            let mut b = super::passengers_tests::bus(1, 60.0 - (range + off) as f64, Some("C"));
            b.pathfixed = pathfixed;
            b.pose.pos.x = 1.5;
            t.buses.push(b);
            t.step();
            let state = &t.people.buses[&ActorId(1)];
            assert_eq!(state.mystations == [0], inside, "{pathfixed} {off}");
            assert_eq!(state.mystation == Some(0), inside);
            assert_eq!(t.people.stops[0].next_buses.len(), inside as usize);
        }
    }
}

/// §6.6
#[test]
fn a_bus_is_near_within_2_m_across_the_stop_and_its_length_less_5_m_along_it() {
    let s = stop_at(0, "A", 60.0);
    let at = |x: f64, y: f64| DVec3::new(1.5 + x, 60.0 + y, 0.0);
    assert!(s.is_near(at(-1.9, 24.0)) && s.is_near(at(1.9, -24.0)));
    assert!(!s.is_near(at(-2.1, 0.0)) && !s.is_near(at(0.0, 26.0)));
}

/// §6.6
#[test]
fn the_bus_is_the_last_one_offered_that_shows_a_terminus_of_the_destination() {
    let (mut stops, _) = timetable_stops();
    let s = &mut stops[0];
    s.next_buses = (1..=4)
        .map(|id| NextBus {
            bus: ActorId(id),
            near: false,
        })
        .collect();
    let shows = |id: ActorId| match id.0 {
        1 => Some("X"),
        2 => Some("C"),
        3 => Some("End 0"),
        _ => None,
    };
    assert_eq!(s.next_bus(Some(0), &shows).unwrap().bus, ActorId(3));
    assert_eq!(s.next_bus(None, &shows).unwrap().bus, ActorId(1));
    s.next_buses.truncate(1);
    assert_eq!(s.next_bus(Some(1), &shows), None);
}

/// §6.5 (0x61d2bd..0x61d302): a destination is named by the trip's own stop list, so a stop
/// whose object is not loaded, and has no name yet, is still a destination by its name.
#[test]
fn a_destination_takes_the_name_the_trip_gives_its_stop() {
    let mut tt = simple();
    for (b, name) in tt.trips[0].busstops.iter_mut().zip(["A", "B", "C"]) {
        b.name = name.to_string();
    }
    let mut stops = vec![
        stop_at(0, "A", 60.0),
        stop_at(1, "", 160.0),
        stop_at(2, "", 260.0),
    ];
    refresh_schedule(&mut stops, &tt);
    let targets: Vec<&str> = stops[0].termini.iter().map(|t| t.target.as_str()).collect();
    assert_eq!(targets, ["B", "C"]);
}

#[test]
fn the_people_sitting_in_a_bus_are_told_by_their_seats() {
    let mut rng = DelphiRandom::new(1);
    let mut people = People::new(4, 100, 11, &mut rng);
    let bus = ActorId(7);
    for (p, (mode, seat)) in people.persons.iter_mut().zip([
        (ModeEx::SittingInBus, Some(3)),
        (ModeEx::SittingInBus, Some(0)),
        (ModeEx::WalkingInBusToPlace, Some(5)),
        (ModeEx::SittingInBus, None),
    ]) {
        p.mode_ex = mode;
        p.my_bus = Some(bus);
        p.seat_bus = seat;
    }
    let sitting = people.sitting();
    assert_eq!(sitting.get(&bus), Some(&vec![3, 0]));
    assert_eq!(sitting.len(), 1);
}

#[test]
fn the_people_walking_in_a_bus_are_told_by_the_link_they_took_last() {
    let mut rng = DelphiRandom::new(1);
    let mut people = People::new(4, 100, 11, &mut rng);
    let bus = ActorId(7);
    for (p, (mode, aboard)) in people.persons.iter_mut().zip([
        (Mode::WalkToPathTarget, true),
        (Mode::WaitOnPath, true),
        (Mode::WalkToPathTarget, false),
        (Mode::WalkToPathTarget, true),
    ]) {
        p.mode = mode;
        p.in_world = !aboard;
        p.my_bus = Some(bus);
        p.pt_from = Some(2);
        p.pt = Some(3);
    }
    people.persons[3].pt_from = None;
    assert_eq!(people.walking().get(&bus), Some(&vec![(None, 2, 3)]));
}

/// §6.7: who does not get on waits on.
#[test]
fn whom_the_players_bus_leaves_behind_waits_at_the_same_place_again() {
    let mut t = stops_town(60);
    t.player = Some(t.people.stops[0].pos);
    t.step();
    let waiting = |p: &Person| p.mode_ex == ModeEx::WaitingForBus && p.my_station == Some(0);
    let i = t.people.persons.iter().position(waiting).unwrap();
    let (seat, count) = (t.people.persons[i].seat_stn, t.people.at_stop(0));
    let target = t.people.persons[i].target_station.clone();
    let here = (t.people.persons[i].pos, 0.0);
    t.people.hand_over(&mut t.net, i);
    assert_eq!(t.people.at_stop(0), count);
    t.run(5.0);
    assert!(
        t.people
            .take_back(i, 0, seat, here, target.clone(), &mut DelphiRandom::new(1))
    );
    assert_eq!(t.people.at_stop(0), count);
    t.player = Some(t.people.stops[0].pos + DVec3::new(0.0, 61.0, 0.0));
    t.run(2.0);
    let p = &t.people.persons[i];
    assert!(waiting(p) && p.seat_stn == seat && p.target_station == target);
    assert_eq!(t.people.at_stop(0), count);
}

/// 0x62ea94
#[test]
fn whom_the_players_bus_leaves_behind_waits_where_they_stand_at_a_full_stop() {
    let mut t = stops_town(60);
    t.player = Some(t.people.stops[0].pos);
    t.step();
    let waiting = |p: &Person| p.mode_ex == ModeEx::WaitingForBus && p.my_station == Some(0);
    let i = t.people.persons.iter().position(waiting).unwrap();
    let (seat, count) = (t.people.persons[i].seat_stn, t.people.at_stop(0));
    t.people.hand_over(&mut t.net, i);
    t.people.stops[0].taken.fill(true);
    let here = (t.people.stops[0].pos + DVec3::new(1.0, 2.0, 0.0), 0.5);
    let mut rng = DelphiRandom::new(1);
    assert!(t.people.take_back(i, 0, seat, here, None, &mut rng));
    t.run(2.0);
    let p = &t.people.persons[i];
    assert!(waiting(p) && p.seat_stn.is_none() && !p.in_pool());
    assert_eq!((p.pos, p.heading), here);
    assert_eq!(t.people.at_stop(0), count);
}

/// §6.8 (0x62d802..0x62d888)
#[test]
fn a_stop_does_not_fill_again_for_the_players_bus_while_it_stands_there() {
    let mut t = stops_town(60);
    t.player = Some(t.people.stops[0].pos);
    t.step();
    let hand_over = |t: &mut Town| {
        let waiting = |p: &Person| p.mode_ex == ModeEx::WaitingForBus && p.my_station == Some(0);
        let ids: Vec<usize> = (0..t.people.persons.len())
            .filter(|i| waiting(&t.people.persons[*i]))
            .collect();
        for i in &ids {
            t.people.hand_over(&mut t.net, *i);
        }
        ids.len()
    };
    assert_eq!(hand_over(&mut t), 3);
    for _ in 0..1200 {
        t.step();
        assert_eq!(hand_over(&mut t), 0);
    }
    assert_eq!(t.people.at_stop(0), 3);
    t.player = Some(t.people.stops[0].pos + DVec3::new(0.0, 61.0, 0.0));
    t.step();
    assert!(t.people.at_stop(0) <= 1);
    t.run(20.0);
    assert_eq!(t.people.at_stop(0), 3);
}
