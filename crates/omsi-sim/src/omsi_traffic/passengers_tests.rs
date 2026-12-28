//! Boarding, riding and getting off (docs/OMSI_TRAFFIC.md §6.6 to §6.11, §5.6, §5.7).

use std::collections::HashMap;

use glam::DVec3;

use super::people_tests::{Town, stops_town};
use super::timetable_tests::simple;
use super::*;

/// A standing bus on the road at `y`, heading north: two places for passengers, an entry
/// on its right 1 m ahead of its middle and an exit 1 m behind.
pub(super) fn bus(id: u32, y: f64, target: Option<&str>) -> BusView {
    let seat = |x: f64, y: f64, flag: u8| Seat {
        pos: DVec3::new(x, y, 1.0),
        heading: 0.0,
        flag,
    };
    BusView {
        id: ActorId(id),
        pose: Pose {
            pos: DVec3::new(0.0, y, 0.0),
            heading: 0.0,
        },
        x_l: -1.25,
        x_r: 1.25,
        veloc: 0.0,
        pathfixed: true,
        player: false,
        ai_drives: false,
        rail: false,
        target: target.map(str::to_string),
        pass_off: None,
        kmcounter: 10.0,
        cabin: Cabin {
            seats: vec![seat(0.5, -2.0, 1), seat(0.5, -3.0, 0), seat(-0.5, 4.0, 3)],
            entries: vec![DVec3::new(1.25, 1.0, 0.3)],
            entries_prop: vec![EntryProp::default()],
            exits: vec![DVec3::new(1.25, -1.0, 0.3)],
            stamper: None,
            ticket_sale: None,
            has_path_points: true,
            ..Default::default()
        },
        entries_open: [1.0; 8],
        exits_open: [1.0; 8],
        drawn: true,
    }
}

/// Stop A filled and its three people waiting, all going to "C" by way of "B".
fn waiting_for_c() -> Town {
    let mut t = stops_town(3);
    t.people.stops[1].set_places(Vec::new());
    t.people.stops[2].set_places(Vec::new());
    t.people.stops[0].termini = vec![Terminus {
        target: "C".into(),
        pretarget: "B".into(),
        pretargetdist: 100.0,
        termini: vec!["C".into(), "End".into()],
    }];
    t.run(0.1);
    assert_eq!(t.count(ModeEx::WaitingForBus), 3);
    for p in &mut t.people.persons {
        p.target_station = Some("C".into());
        p.termini_index = Some(0);
        p.pre_target = "B".into();
        p.pre_dist = 100.0;
    }
    t
}

/// Two people aboard bus 1 at stop A, on their places.
fn riding() -> Town {
    let mut t = waiting_for_c();
    t.buses.push(bus(1, 60.0, Some("C")));
    t.run(25.0);
    assert_eq!(t.count(ModeEx::SittingInBus), 2);
    t
}

/// §6.6
#[test]
fn a_stop_offers_only_buses_heading_its_way_that_are_not_ending_there() {
    let offered = |t: &Town| t.people.stops[0].next_buses.clone();
    let mut t = stops_town(0);
    t.buses.push(bus(1, 60.0, Some("C")));
    t.step();
    let near = NextBus {
        bus: ActorId(1),
        near: true,
    };
    assert_eq!(offered(&t), [near]);
    assert!(!t.people.buses[&ActorId(1)].all_get_off);
    t.buses[0].pose.pos.y = 34.0;
    t.step();
    assert!(!offered(&t)[0].near);
    t.buses[0].pose.heading = std::f64::consts::PI;
    t.step();
    assert!(offered(&t).is_empty());
    let state = &t.people.buses[&ActorId(1)];
    assert_eq!(
        (state.mystation, state.mystations.as_slice()),
        (None, &[0][..])
    );
    for (target, pass_off) in [(None, None), (Some("A"), None), (Some("C"), Some("A"))] {
        let mut t = stops_town(0);
        let mut b = bus(1, 60.0, target);
        b.pass_off = pass_off.map(str::to_string);
        t.buses.push(b);
        t.step();
        assert!(t.people.buses[&ActorId(1)].all_get_off, "{target:?}");
        assert_eq!(offered(&t).len(), pass_off.is_some() as usize);
    }
}

/// §6.7
#[test]
fn a_free_place_is_drawn_among_seats_and_standing_places_alike_and_none_is_no_boarding() {
    let b = bus(1, 0.0, None);
    let mut state = BusState::default();
    let mut rng = DelphiRandom::new(9);
    let mut got = vec![
        random_free_seat(&b.cabin, &mut state, &mut rng),
        random_free_seat(&b.cabin, &mut state, &mut rng),
    ];
    got.sort();
    assert_eq!(got, [Some(0), Some(1)]);
    assert_eq!(random_free_seat(&b.cabin, &mut state, &mut rng), None);
    assert_eq!(state.seat_taken, [true, true, false]);
}

/// §6.7
#[test]
fn the_door_is_the_nearest_entry_that_is_open_or_has_a_button_and_sells_to_a_buyer() {
    let mut b = bus(1, 0.0, None);
    b.cabin.entries = vec![
        DVec3::new(1.25, 4.0, 0.0),
        DVec3::new(1.25, 0.0, 0.0),
        DVec3::new(1.25, -4.0, 0.0),
    ];
    b.cabin.entries_prop = vec![EntryProp::default(); 3];
    let at = DVec3::new(2.0, -3.0, 0.0);
    assert_eq!(nearest_entry(&b, at, false), 2);
    b.entries_open[2] = 0.4;
    assert_eq!(nearest_entry(&b, at, false), 1);
    b.cabin.entries_prop[2].withbutton = true;
    assert_eq!(nearest_entry(&b, at, false), 2);
    b.cabin.entries_prop[2].noticketsale = true;
    assert_eq!(nearest_entry(&b, at, true), 1);
    b.cabin.entries_prop[1].noticketsale = true;
    b.cabin.entries_prop[0].noticketsale = true;
    assert_eq!(nearest_entry(&b, at, true), 2);
    b.entries_open = [0.0; 8];
    b.cabin.entries_prop[2].withbutton = false;
    assert_eq!(nearest_entry(&b, at, false), 0);
}

/// §6.6, §6.7
#[test]
fn people_board_only_a_bus_that_shows_a_terminus_of_their_destination() {
    let mut t = waiting_for_c();
    t.buses.push(bus(1, 60.0, Some("X")));
    t.run(20.0);
    assert_eq!(t.count(ModeEx::WaitingForBus), 3);
    assert!(t.people.persons.iter().all(|p| p.my_bus.is_none()));
    t.buses[0].target = Some("End".into());
    t.run(20.0);
    assert_eq!(t.count(ModeEx::SittingInBus), 2);
}

/// §6.7
#[test]
fn people_board_only_with_a_free_place_and_wait_before_a_shut_door_asking_for_it() {
    let mut t = waiting_for_c();
    let mut b = bus(1, 60.0, Some("C"));
    b.entries_open = [0.0; 8];
    t.buses.push(b);
    t.run(20.0);
    assert_eq!(t.count(ModeEx::WalkingToBus), 2);
    assert_eq!(t.count(ModeEx::WalkingToBusPre), 1);
    assert_eq!(t.people.buses[&ActorId(1)].entries_req[0], 1.0);
    let at = t.people.persons.iter().find_map(|p| p.my_station);
    let at = t.people.stops[at.unwrap()].id_code;
    assert!(t.people.still_using(ActorId(1), at) && !t.people.still_using(ActorId(2), at));
    assert_eq!(t.people.buses[&ActorId(1)].seat_taken, [true, true, false]);
    let door = DVec3::new(1.25, 61.0, 0.3);
    for p in &t.people.persons {
        assert!(p.in_world && p.seat_stn.is_none());
        if p.mode_ex == ModeEx::WalkingToBus {
            assert!(p.pos.truncate().distance(door.truncate()) > 0.6);
        }
    }
    assert!(t.people.stops[0].taken.iter().all(|t| !*t));
    t.buses[0].entries_open = [1.0; 8];
    t.run(10.0);
    assert_eq!(t.count(ModeEx::SittingInBus), 2);
    assert_eq!(t.count(ModeEx::WalkingToBusPre), 1);
    for p in t.people.persons.iter().filter(|p| !p.in_world) {
        let seat = t.buses[0].cabin.seats[p.seat_bus.unwrap()];
        assert_eq!(
            (p.pos, p.state, p.ticket),
            (seat.pos, 2 * (seat.flag & 1), 0)
        );
        assert_eq!((p.my_bus, p.enter_bus_at), (Some(ActorId(1)), 10.0));
    }
    t.buses[0].pose.pos.y = 130.0;
    t.buses[0].veloc = 8.0;
    t.run(10.0);
    assert_eq!(t.count(ModeEx::WaitingForBus), 1);
    assert_eq!(t.people.at_stop(0), 1);
}

/// §6.7
#[test]
fn people_go_to_the_gather_point_for_a_bus_rolling_in_and_to_the_door_once_it_is_slow() {
    let mut t = waiting_for_c();
    let mut b = bus(1, 33.0, Some("C"));
    b.veloc = 2.5;
    t.buses.push(b);
    t.run(15.0);
    assert_eq!(t.count(ModeEx::WalkingToBusPre), 3);
    let gather = t.people.stops[0].gotopoint(false);
    for p in &t.people.persons {
        assert!(p.pos.distance(gather) < 2.5, "{}", p.pos.distance(gather));
    }
    t.buses[0].pose.pos.y = 60.0;
    t.buses[0].veloc = 3.5;
    t.step();
    assert_eq!(t.count(ModeEx::WalkingToBusPre), 3);
    t.buses[0].veloc = 2.9;
    t.step();
    assert_eq!(t.count(ModeEx::WalkingToBus), 2);
    t.buses[0].veloc = 3.0;
    t.step();
    assert_eq!(t.count(ModeEx::WalkingToBus), 0);
    assert!(t.people.buses[&ActorId(1)].seat_taken.iter().all(|t| !*t));
}

/// §6.7
#[test]
fn people_at_the_gather_point_go_back_to_a_waiting_place_when_the_bus_is_gone() {
    let mut t = waiting_for_c();
    let mut b = bus(1, 33.0, Some("C"));
    b.veloc = 2.5;
    t.buses.push(b);
    t.run(5.0);
    t.buses[0].pose.pos.y = 200.0;
    t.step();
    assert_eq!(t.count(ModeEx::WalkingToBusstop), 3);
    t.run(15.0);
    assert_eq!(t.count(ModeEx::WaitingForBus), 3);
    assert!(t.people.stops[0].taken.iter().all(|t| *t));
}

/// §6.8
#[test]
fn aboard_a_person_counts_for_their_stop_until_the_bus_is_out_of_its_range() {
    let mut t = riding();
    assert_eq!(t.people.at_stop(0), 3);
    t.buses[0].pose.pos.y = 89.0;
    t.step();
    assert_eq!(t.people.at_stop(0), 3);
    t.buses[0].pose.pos.y = 91.0;
    t.step();
    assert_eq!(t.people.at_stop(0), 1);
}

/// §6.8
#[test]
fn passing_the_stop_before_the_destination_draws_how_far_they_ride_before_getting_up() {
    let mut t = riding();
    t.buses[0].pose.pos.y = 110.0;
    t.buses[0].kmcounter = 10.05;
    t.step();
    assert!(t.people.persons.iter().all(|p| !p.pre_reached));
    t.buses[0].pose.pos.y = 140.0;
    t.buses[0].kmcounter = 10.08;
    t.step();
    for p in t.people.persons.iter().filter(|p| !p.in_world) {
        assert!(p.pre_reached && p.enter_bus_at == 10.08);
        assert!((0.02..=0.08).contains(&p.way_to_go), "{}", p.way_to_go);
        assert_eq!(p.mode_ex, ModeEx::SittingInBus);
    }
    t.buses[0].pose.pos.y = 200.0;
    t.buses[0].kmcounter = 10.17;
    t.step();
    assert_eq!(t.count(ModeEx::WalkingInBusToExit), 2);
    let state = &t.people.buses[&ActorId(1)];
    assert!(state.haltewunsch && state.exits_req[0] == 1.0);
    assert!(state.seat_taken.iter().all(|t| !*t));
    t.step();
    assert!(t.people.buses[&ActorId(1)].rl_exit_req);
}

/// §6.8
#[test]
fn they_alight_at_their_destination_through_an_open_exit_and_walk_away_on_its_footpath() {
    let mut t = riding();
    t.buses[0].pose.pos.y = 235.0;
    t.buses[0].kmcounter = 10.2;
    t.buses[0].veloc = 5.0;
    t.buses[0].exits_open = [0.0; 8];
    t.run(10.0);
    assert_eq!(t.count(ModeEx::WalkingInBusToExit), 2);
    t.buses[0].pose.pos.y = 260.0;
    t.buses[0].veloc = 0.0;
    t.run(5.0);
    assert_eq!(t.count(ModeEx::WalkingInBusToExit), 2);
    assert!(t.people.wants_stop(ActorId(1), 99) && t.people.still_using(ActorId(1), 99));
    t.buses[0].exits_open = [1.0; 8];
    let mut out = 0;
    for _ in 0..200 {
        t.step();
        for p in t.people.persons.iter().filter(|p| p.walks()) {
            if p.dist_timer > 9.99 {
                out += 1;
                assert_eq!(p.info.path, t.paths[0][1]);
                assert!((p.pos.y - 259.0).abs() < 0.2 && (p.pos.x - 1.25).abs() < 0.2);
                assert!((p.soll_x - 5.0).abs() <= 0.825);
                assert!(p.my_bus.is_none() && p.my_station.is_none() && p.in_world);
            }
        }
    }
    assert_eq!(out, 2);
    assert!(!t.people.still_using(ActorId(1), 99));
    t.run(20.0);
    let away: Vec<&Person> = t.people.persons.iter().filter(|p| p.walks()).collect();
    assert_eq!(away.len(), 2);
    for p in away {
        assert!((p.info.path_pos.z - 259.0).abs() > 10.0);
        assert!((p.info.path_pos.x - p.soll_x).abs() < 0.05);
    }
}

/// §6.8, `GetPosRelPath` (0x5ab384): beyond the footpath's end they stand where the door is.
#[test]
fn who_alights_beyond_the_footpaths_end_stays_at_the_door() {
    let mut t = riding();
    t.buses[0].pose.pos.y = 235.0;
    t.buses[0].kmcounter = 10.2;
    t.buses[0].exits_open = [0.0; 8];
    t.run(10.0);
    t.people.stops[2].pos.y = 295.0;
    t.buses[0].pose.pos.y = 303.0;
    t.run(5.0);
    assert_eq!(t.count(ModeEx::WalkingInBusToExit), 2);
    t.buses[0].exits_open = [1.0; 8];
    let mut out = 0;
    for _ in 0..200 {
        t.step();
        for p in t.people.persons.iter().filter(|p| p.walks()) {
            if p.dist_timer > 9.99 {
                out += 1;
                assert_eq!(p.info.path, t.paths[0][1]);
                assert!(
                    (p.info.path_pos.z - 302.0).abs() < 0.2,
                    "{}",
                    p.info.path_pos.z
                );
                assert!((p.pos.y - 302.0).abs() < 0.2, "{}", p.pos.y);
            }
        }
    }
    assert_eq!(out, 2);
}

/// §6.8
#[test]
fn everybody_gets_up_in_a_bus_on_a_service_run_or_at_the_stop_it_shows() {
    for target in [None, Some("B")] {
        let mut t = riding();
        t.buses[0].target = target.map(str::to_string);
        t.buses[0].pose.pos.y = 100.0;
        t.step();
        assert_eq!(t.count(ModeEx::SittingInBus), 2, "{target:?}");
        t.buses[0].pose.pos.y = 140.0;
        t.step();
        assert_eq!(t.count(ModeEx::WalkingInBusToExit), 2, "{target:?}");
    }
}

/// §6.8
#[test]
fn a_rider_without_a_destination_gets_up_after_the_way_drawn_for_them() {
    let mut t = riding();
    for p in &mut t.people.persons {
        p.target_station = None;
        p.way_to_go = 1.5;
    }
    t.buses[0].pose.pos.y = 110.0;
    t.buses[0].kmcounter = 11.4;
    t.step();
    assert_eq!(t.count(ModeEx::SittingInBus), 2);
    t.buses[0].kmcounter = 11.6;
    t.step();
    assert_eq!(t.count(ModeEx::WalkingInBusToExit), 2);
}

/// §6.10
#[test]
fn a_removed_bus_returns_its_people_to_the_pool() {
    let mut t = riding();
    t.dens.act_passenger = 0.0;
    t.buses.clear();
    t.step();
    let pool = |t: &Town| t.people.persons.iter().filter(|p| p.in_pool()).count();
    assert_eq!(pool(&t), 3);
    assert!(t.people.buses.is_empty());
    for p in &t.people.persons {
        assert!(p.my_bus.is_none() && p.in_world && p.seat_bus.is_none());
        assert!(!p.in_pool() || !p.renderme);
    }
}

/// §6.10
#[test]
fn a_person_run_over_is_back_in_the_pool_and_their_waiting_place_is_free() {
    let mut t = stops_town(4);
    t.people.stops[1].set_places(Vec::new());
    t.people.stops[2].set_places(Vec::new());
    t.run(0.1);
    assert_eq!(t.people.at_stop(0), 3);
    let free = (0..4)
        .find(|i| t.people.persons[*i].my_station.is_none())
        .unwrap();
    t.walker(free, t.paths[0][1], 200.0, false);
    let waits = (0..4).find(|i| t.people.persons[*i].my_station == Some(0));
    t.people.run_over(&mut t.net, waits.unwrap());
    t.people.run_over(&mut t.net, free);
    assert_eq!(t.people.persons.iter().filter(|p| p.in_pool()).count(), 2);
    assert_eq!(t.people.stops[0].taken.iter().filter(|t| **t).count(), 2);
}

/// §6.10
#[test]
fn people_are_drawn_with_the_tile_they_are_on_and_aboard_with_the_bus() {
    let mut t = riding();
    t.dens.act_passenger = 0.0;
    t.step();
    let seen = |t: &Town| t.people.persons.iter().filter(|p| p.renderme).count();
    assert_eq!(seen(&t), 3);
    t.buses[0].drawn = false;
    t.step();
    assert_eq!(seen(&t), 1);
    t.buses[0].drawn = true;
    t.drawn = false;
    t.step();
    assert_eq!(seen(&t), 2);
}

/// §5.6, §5.7
#[test]
fn a_timetable_bus_sees_who_waits_at_its_stop_and_who_is_still_using_its_doors() {
    let mut t = waiting_for_c();
    assert!(t.people.wants_stop(ActorId(1), 0) && !t.people.wants_stop(ActorId(1), 1));
    assert!(!t.people.still_using(ActorId(1), 0));
    let mut b = bus(1, 60.0, Some("C"));
    b.entries_open = [0.0; 8];
    b.cabin.seats[2].flag = 0;
    t.buses.push(b);
    t.run(20.0);
    assert!(t.people.still_using(ActorId(1), 0) && !t.people.still_using(ActorId(1), 1));
    t.buses[0].entries_open = [1.0; 8];
    t.run(10.0);
    assert_eq!(t.count(ModeEx::SittingInBus), 3);
    assert!(!t.people.wants_stop(ActorId(1), 0) && !t.people.still_using(ActorId(1), 0));
}

/// One sale takes 40 frames.
#[derive(Default)]
struct Desk {
    frames: HashMap<ActorId, u32>,
    sold: u32,
}

impl Tickets for Desk {
    fn ticket_type(&mut self, _bus: &BusView, _rng: &mut DelphiRandom) -> u8 {
        3
    }

    fn ready(&self, _bus: ActorId) -> bool {
        true
    }

    fn sale(&mut self, _bus: ActorId, buyer: ActorId, _sub: SubMode, _dt: f32) -> SubMode {
        let n = self.frames.entry(buyer).or_default();
        *n += 1;
        if *n < 40 {
            SubMode::WaitForChange
        } else {
            self.sold += 1;
            SubMode::FinishedBuyingTicket
        }
    }
}

/// §6.8, §6.11
#[test]
fn in_the_players_bus_people_buy_at_the_desk_one_at_a_time_and_then_walk_to_their_place() {
    let mut t = waiting_for_c();
    let mut b = bus(1, 60.0, Some("C"));
    b.player = true;
    b.pathfixed = false;
    b.cabin.ticket_sale = Some(DVec3::new(0.3, 3.0, 0.3));
    t.buses.push(b);
    let mut desk = Desk::default();
    let (mut most, mut walked_inside) = (0, false);
    for _ in 0..1200 {
        t.step_with(&mut desk);
        let buying = |p: &&Person| !matches!(p.sub, SubMode::None | SubMode::WaitForTicketBuy);
        let at_desk = t.people.persons.iter().filter(buying).count();
        most = most.max(at_desk);
        let holder = t.people.buses[&ActorId(1)].ticket_passenger;
        assert_eq!(holder.is_some(), at_desk == 1);
        let inside = |p: &Person| p.mode == Mode::WalkToPathTarget;
        walked_inside |= t.people.persons.iter().any(inside);
    }
    assert_eq!((most, desk.sold), (1, 2));
    assert!(walked_inside);
    assert_eq!(t.count(ModeEx::SittingInBus), 2);
}

/// §6.8, §6.11
#[test]
fn stamping_takes_a_second_and_with_the_ai_driving_the_players_bus_nobody_needs_a_ticket() {
    struct Stamps;
    impl Tickets for Stamps {
        fn ticket_type(&mut self, _bus: &BusView, _rng: &mut DelphiRandom) -> u8 {
            2
        }
        fn ready(&self, _bus: ActorId) -> bool {
            true
        }
        fn sale(&mut self, _b: ActorId, _p: ActorId, sub: SubMode, _dt: f32) -> SubMode {
            sub
        }
    }
    for (ai_drives, stamps) in [(false, true), (true, false)] {
        let mut t = waiting_for_c();
        let mut b = bus(1, 60.0, Some("C"));
        b.player = true;
        b.ai_drives = ai_drives;
        b.cabin.stamper = Some(DVec3::new(0.3, 2.0, 0.3));
        t.buses.push(b);
        let mut frames = 0;
        for _ in 0..1200 {
            t.step_with(&mut Stamps);
            let stamping = |p: &&Person| p.sub == SubMode::Stamp;
            frames += t.people.persons.iter().filter(stamping).count();
        }
        assert_eq!(t.count(ModeEx::SittingInBus), 2);
        if stamps {
            assert!((38..=44).contains(&frames), "{frames}");
        } else {
            assert_eq!(frames, 0);
        }
    }
}

/// §6.5, §6.6, §6.8
#[test]
fn a_stop_fills_before_an_arrival_with_people_bound_for_later_stops_and_not_after_it() {
    let mut t = stops_town(12);
    let tt = simple();
    let stops = std::mem::take(&mut t.people.stops);
    t.people.set_stops(stops, &t.net, Some(&tt));
    t.tt = Some(tt);
    t.time = 50.0;
    t.run(1.0);
    assert_eq!(t.people.at_stop(0), 0);
    t.time = 1150.0 - 500.0;
    t.run(20.0);
    assert_eq!((t.people.stops[0].wanted, t.people.at_stop(0)), (1, 1));
    t.time = 1150.0 - 240.0;
    t.run(20.0);
    assert_eq!((t.people.stops[0].wanted, t.people.at_stop(0)), (3, 3));
    assert_eq!(t.people.at_stop(2), 0);
    for p in t.people.persons.iter().filter(|p| p.my_station == Some(0)) {
        let to = p.target_station.as_deref().unwrap();
        assert!(to == "B" || to == "C");
        let k = p.termini_index.unwrap();
        assert_eq!(t.people.stops[0].termini[k].target, to);
        assert_eq!(p.pre_target, if to == "B" { "A" } else { "B" });
    }
    t.buses.push(bus(1, 60.0, Some("End 0")));
    t.run(25.0);
    assert_eq!(t.count(ModeEx::SittingInBus), 2);
    t.buses[0].pose.pos.y = 200.0;
    t.time = 1200.0;
    t.run(30.0);
    assert_eq!(t.people.stops[0].wanted, 0);
    assert_eq!(t.people.at_stop(0), 1);
}

/// §6.2
#[test]
fn whatever_happens_the_pool_neither_grows_nor_shrinks() {
    let mut t = stops_town(30);
    let tt = simple();
    let stops = std::mem::take(&mut t.people.stops);
    t.people.set_stops(stops, &t.net, Some(&tt));
    t.tt = Some(tt);
    t.time = 800.0;
    let mut ids: Vec<u32> = t.people.persons.iter().map(|p| p.id().0).collect();
    ids.sort();
    for k in 0..6000 {
        if k == 2000 {
            t.buses.push(bus(1, 60.0, Some("End 0")));
        }
        if k == 3000 {
            t.buses[0].pose.pos.y = 260.0;
        }
        if k == 5000 {
            t.buses.clear();
        }
        t.step();
        assert_eq!(t.people.persons.len(), 30);
        assert!(t.people.walkers() <= 15);
    }
    let mut after: Vec<u32> = t.people.persons.iter().map(|p| p.id().0).collect();
    after.sort();
    assert_eq!(ids, after);
}

/// §6.8, §6.9 mode 5
#[test]
fn to_the_exit_they_walk_the_path_points_of_the_bus_one_after_the_other() {
    let mut t = riding();
    let cabin = &mut t.buses[0].cabin;
    cabin.points = vec![
        DVec3::new(0.0, -2.0, 0.0),
        DVec3::new(0.0, -1.0, 0.0),
        DVec3::new(1.25, -1.0, 0.0),
    ];
    cabin.routes = vec![
        vec![(1, vec![1, 2])],
        vec![(0, vec![0]), (2, vec![2])],
        vec![(1, vec![1, 0])],
    ];
    cabin.exit_points = vec![Some(2)];
    assert_eq!(
        cabin.nearest_point(DVec3::new(0.5, -3.0, 0.4), true),
        Some(0)
    );
    assert_eq!(
        cabin.nearest_point(DVec3::new(0.5, -3.0, -0.4), true),
        Some(0)
    );
    assert_eq!(
        (cabin.route_next(0, 2), cabin.route_next(2, 2)),
        (Some(1), None)
    );
    t.buses[0].pose.pos.y = 235.0;
    t.buses[0].kmcounter = 10.2;
    t.buses[0].exits_open = [0.0; 8];
    t.run(0.1);
    let up = |t: &Town| -> Vec<Person> {
        let all = t.people.persons.iter();
        all.filter(|p| p.mode_ex == ModeEx::WalkingInBusToExit)
            .cloned()
            .collect()
    };
    assert_eq!(up(&t).len(), 2);
    assert!(
        up(&t)
            .iter()
            .all(|p| matches!(p.pt, Some(0 | 1)) && p.pt_target == Some(2))
    );
    let mut corner = 0;
    for _ in 0..400 {
        t.step();
        for p in up(&t) {
            assert!(p.pos.x < 0.05 || p.pos.y > -1.05, "{:?}", p.pos);
            corner += (p.pt == Some(2) && p.pos.x < 0.3) as u32;
        }
    }
    assert!(corner > 0);
    let door = DVec3::new(1.25, -1.0, 0.0);
    let waits =
        |p: &Person| p.pt == Some(2) && p.mode == Mode::WaitOnPath && p.pos.distance(door) < 0.75;
    assert!(up(&t).iter().any(waits));
    assert!(up(&t).iter().all(|p| p.pos.distance(door) < 2.5));
}

/// 0x61ee44, after the clock is set
#[test]
fn after_the_clock_is_set_every_stop_gives_its_people_back_and_starts_afresh() {
    let mut t = waiting_for_c();
    t.people.reset_passengers();
    assert_eq!(t.count(ModeEx::WaitingForBus), 0);
    assert!(t.people.stops.iter().all(|s| !s.active));
    assert!(t.people.stops[0].taken.iter().all(|x| !x));
    t.run(0.1);
    assert!(t.people.stops[0].active);
}
