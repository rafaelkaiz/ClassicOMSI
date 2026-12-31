//! The timetable in memory, its time lookups and the vehicle assignment
//! (docs/OMSI_TRAFFIC.md §5.1 to §5.4).

use super::*;

pub(super) fn pid(path: u32) -> PathId {
    PathId {
        tile: path,
        path: 0,
    }
}

/// A track of `n` paths of 300 m, path `i` on tile `i`.
pub(super) fn track(from: u32, n: u32) -> Track {
    Track {
        entries: (0..n)
            .map(|i| TrackEntry::at(pid(from + i), 300.0 * i as f32))
            .collect(),
        laenge: 300.0 * n as f32,
    }
}

/// A stop of a track trip on entry `trackentry`: (arrival, departure, `stopping`).
pub(super) fn stop(id: u32, trackentry: usize, path: PathId) -> Busstop {
    Busstop {
        id_code: id,
        station: id as i32,
        path: Some(path),
        dist: 300.0 * trackentry as f32 + 150.0,
        trackentry,
        x_path: 0.7,
        name: String::new(),
        aussteiger: None,
    }
}

/// A trip on track `track` with these stops and one profile.
pub(super) fn trip(
    tt: &Timetable,
    track: usize,
    time_all: f32,
    stops: &[(u32, usize, f32, f32, u8)],
) -> Trip {
    let entries = &tt.tracks[track].entries;
    Trip {
        target: format!("End {track}"),
        linie: "5".into(),
        trainrev: false,
        profiles: vec![Profile {
            time_all,
            stop_times: stops
                .iter()
                .map(|s| StopTime {
                    arr_time: s.2,
                    dep_time: s.3,
                    stopping: s.4,
                })
                .collect(),
        }],
        busstops: stops
            .iter()
            .map(|s| stop(s.0, s.1, entries[s.1].path))
            .collect(),
        track: Some(track),
        stn_links: Vec::new(),
    }
}

/// One line with one tour of these (trip, start time) entries, on AI group 0.
pub(super) fn one_tour(tt: &mut Timetable, entries: &[(usize, f32)]) {
    let mut tour = Tour::new("1", "buses");
    tour.aigroup_index = Some(0);
    tour.entries = entries
        .iter()
        .map(|(trip, start)| TourEntry {
            trip: *trip,
            start_time: *start,
            ..TourEntry::default()
        })
        .collect();
    tt.lines.push(Line {
        name: "5".into(),
        userallowed: true,
        priority: 1,
        tours: vec![tour],
    });
    tt.refresh_all_lines();
}

/// Track 0 of eight paths, a trip of 800 s with stops on entries 1, 4 and 7, a tour that
/// starts at 1000 s.
pub(super) fn simple() -> Timetable {
    let mut tt = Timetable {
        tracks: vec![track(0, 8)],
        ..Timetable::default()
    };
    let t = trip(
        &tt,
        0,
        800.0,
        &[
            (0, 1, 150.0, 150.0, 0),
            (1, 4, 450.0, 460.0, 0),
            (2, 7, 750.0, 750.0, 0),
        ],
    );
    tt.trips.push(t);
    one_tour(&mut tt, &[(0, 1000.0)]);
    tt
}

/// Two trips, the second on a track that begins on the last path of the first.
fn linked() -> Timetable {
    let mut tt = Timetable {
        tracks: vec![track(0, 4), track(3, 4), track(20, 4)],
        ..Timetable::default()
    };
    for (track, id) in [(0, 0), (1, 10), (2, 20)] {
        let t = trip(
            &tt,
            track,
            400.0,
            &[(id, 0, 0.0, 0.0, 0), (id + 1, 3, 350.0, 360.0, 0)],
        );
        tt.trips.push(t);
    }
    one_tour(&mut tt, &[(0, 1000.0), (1, 2000.0), (2, 3000.0)]);
    tt
}

fn monday(time: f64) -> Today {
    Today {
        date: 100,
        weekday: 0,
        holiday: false,
        school_holidays: false,
        time,
    }
}

/// §5.1
#[test]
fn the_tour_entry_at_a_time_is_the_last_one_that_has_started() {
    let tt = linked();
    assert_eq!(tt.tour_entry_at(0, 0, 999.0), None);
    assert_eq!(tt.tour_entry_at(0, 0, 1000.0), Some(0));
    assert_eq!(tt.tour_entry_at(0, 0, 1999.0), Some(0));
    assert_eq!(tt.tour_entry_at(0, 0, 2000.0), Some(1));
    assert_eq!(tt.tour_entry_at(0, 0, 90000.0), Some(2));
}

/// §5.1
#[test]
fn the_track_entry_at_a_time_goes_by_one_even_speed_whatever_the_stop_times() {
    let tt = simple();
    // 2400 m in 800 s: 3 m/s, a path every 100 s
    assert_eq!(tt.track_entry_at(0, 0, 0, 1000.0), Some(0));
    assert_eq!(tt.track_entry_at(0, 0, 0, 1099.0), Some(0));
    assert_eq!(tt.track_entry_at(0, 0, 0, 1250.0), Some(2));
    assert_eq!(tt.track_entry_at(0, 0, 0, 1455.0), Some(4));
    assert_eq!(tt.track_entry_at(0, 0, 0, 1699.0), Some(6));
    // from the start of the last entry on it counts as past the end
    assert_eq!(tt.track_entry_at(0, 0, 0, 1701.0), Some(8));
}

/// §5.1
#[test]
fn past_the_end_the_track_entry_is_the_last_with_a_smooth_transition_and_one_beyond_without() {
    let tt = linked();
    assert!(tt.entry(0, 0, 0).unwrap().smooth_trans);
    assert!(!tt.entry(0, 0, 1).unwrap().smooth_trans);
    assert_eq!(tt.track_entry_at(0, 0, 0, 1900.0), Some(3));
    assert_eq!(tt.track_entry_at(0, 0, 1, 2900.0), Some(4));
}

/// §5.1
#[test]
fn a_smooth_transition_is_the_next_track_beginning_on_the_last_path_of_this_one() {
    let tt = linked();
    assert!(tt.have_smooth_trans(0, 1));
    assert!(!tt.have_smooth_trans(1, 2));
    assert!(!tt.have_smooth_trans(0, 9));
}

/// §5.1
#[test]
fn station_link_trips_join_smoothly_at_the_same_stop() {
    let mut tt = Timetable::default();
    let link_trip = |a: u32, b: u32| Trip {
        busstops: vec![stop(a, 0, pid(a)), stop(b, 0, pid(b))],
        ..Trip::default()
    };
    tt.trips = vec![link_trip(1, 2), link_trip(2, 3), link_trip(4, 5)];
    assert!(tt.have_smooth_trans(0, 1));
    assert!(!tt.have_smooth_trans(1, 2));
}

/// §5.1
#[test]
fn the_last_entry_of_a_tour_never_has_a_smooth_transition_and_end_times_add_the_running_time() {
    let mut tt = linked();
    // a tour that ends where it began
    tt.tracks[2] = track(3, 4);
    tt.tracks[2].entries[3].path = pid(0);
    tt.refresh_all_lines();
    let e = &tt.lines[0].tours[0].entries;
    assert_eq!(e[0].end_time, 1400.0);
    assert!(e[0].smooth_trans && !e[2].smooth_trans);
    assert!(tt.have_smooth_trans(e[2].trip, e[0].trip));
}

/// §5.1
#[test]
fn the_next_stop_at_a_time_is_the_first_that_departs_more_than_a_second_from_now() {
    let tt = simple();
    assert_eq!(tt.next_busstop_from_time(0, 0, 0, 1100.0), Some(0));
    assert_eq!(tt.next_busstop_from_time(0, 0, 0, 1150.5), Some(0));
    assert_eq!(tt.next_busstop_from_time(0, 0, 0, 1151.5), Some(1));
    assert_eq!(tt.next_busstop_from_time(0, 0, 0, 1461.5), Some(2));
    // every stop gone: one beyond the last without a smooth transition
    assert_eq!(tt.next_busstop_from_time(0, 0, 0, 1790.0), Some(3));
    let linked = linked();
    assert_eq!(linked.next_busstop_from_time(0, 0, 0, 1900.0), Some(1));
}

/// §5.1
#[test]
fn the_last_departure_before_a_smooth_transition_is_the_start_of_the_next_trip() {
    let tt = linked();
    assert_eq!(tt.busstop_time(0, 0, 0, 0, true), Some(1000.0));
    assert_eq!(tt.busstop_time(0, 0, 0, 1, false), Some(1350.0));
    assert_eq!(tt.busstop_time(0, 0, 0, 1, true), Some(2000.0));
    assert_eq!(tt.busstop_time(0, 0, 1, 1, true), Some(2360.0));
}

fn link_tt() -> Timetable {
    let link = |from: u32, end: Option<usize>| StnLink {
        entries: (0..4)
            .map(|i| TrackEntry::at(pid(from + i), 100.0 * i as f32))
            .collect(),
        laenge: 300.0,
        busstop_end_trackentry: end,
        visible: true,
    };
    let mut tt = Timetable {
        stn_links: vec![link(0, Some(3)), link(3, None)],
        ..Timetable::default()
    };
    tt.trips.push(Trip {
        profiles: vec![Profile {
            time_all: 300.0,
            stop_times: [(0.0, 10.0), (110.0, 120.0), (220.0, 220.0)]
                .iter()
                .map(|(a, d)| StopTime {
                    arr_time: *a,
                    dep_time: *d,
                    stopping: 0,
                })
                .collect(),
        }],
        busstops: vec![stop(0, 0, pid(0)), stop(1, 3, pid(3)), stop(2, 3, pid(6))],
        stn_links: vec![vec![0], vec![1], vec![]],
        ..Trip::default()
    });
    one_tour(&mut tt, &[(0, 1000.0)]);
    tt
}

/// §5.1
#[test]
fn on_station_links_the_vehicle_runs_each_link_evenly_from_departure_to_arrival() {
    let tt = link_tt();
    let at = |t: f64| tt.stn_link_entry_at(0, 0, 0, t).unwrap();
    // before the first departure: the first link, entry 0
    assert_eq!(
        (
            at(1005.0).next_busstop,
            at(1005.0).stnlink,
            at(1005.0).entry
        ),
        (0, Some(0), 0)
    );
    // 300 m in 100 s from 10 s on: 150 m at 60 s
    assert_eq!(
        (
            at(1060.0).next_busstop,
            at(1060.0).stnlink,
            at(1060.0).entry
        ),
        (1, Some(0), 1)
    );
    // from the arrival on: the link's `busstop_end_trackentry`
    assert_eq!(at(1115.0).entry, 3);
    // the second link has none: its last entry
    assert_eq!((at(1170.0).stnlink, at(1170.0).entry), (Some(1), 1));
    assert_eq!((at(1220.5).next_busstop, at(1220.5).entry), (2, 3));
    // every stop gone: no link
    assert_eq!(at(1300.0).stnlink, None);
}

/// §5.2
#[test]
fn a_tour_is_valid_while_the_clock_is_between_its_first_start_and_its_last_end() {
    let tt = simple();
    assert_eq!(tt.check_tour_time(0, 0, &monday(999.0)), (4, 96));
    assert_eq!(tt.check_tour_time(0, 0, &monday(1000.0)), (0, 100));
    assert_eq!(tt.check_tour_time(0, 0, &monday(1800.0)), (0, 100));
    assert_eq!(tt.check_tour_time(0, 0, &monday(1801.0)).0, 4);
}

/// §5.2
#[test]
fn a_tour_of_yesterday_still_running_after_midnight_has_yesterday_as_its_start_day() {
    let mut tt = simple();
    tt.lines[0].tours[0].entries[0].start_time = 86000.0;
    tt.refresh_all_lines();
    assert_eq!(tt.check_tour_time(0, 0, &monday(300.0)), (1, 99));
}

/// §5.2
#[test]
fn a_tour_does_not_run_on_a_day_that_is_not_ticked() {
    let mut tt = simple();
    let now = monday(1200.0);
    tt.lines[0].tours[0].valid_on = ValidOn::from_mask(0b01_0111_1110);
    assert_eq!(tt.check_tour_time(0, 0, &now).0, 2);
    // yesterday's tour goes by yesterday's weekday (Sunday)
    tt.lines[0].tours[0].entries[0].start_time = 86000.0;
    tt.refresh_all_lines();
    tt.lines[0].tours[0].valid_on = ValidOn::from_mask(0b11_0100_0000);
    assert_eq!(tt.check_tour_time(0, 0, &monday(300.0)).0, 1);
    tt.lines[0].tours[0].valid_on = ValidOn::from_mask(0b11_0000_0001);
    assert_eq!(tt.check_tour_time(0, 0, &monday(300.0)).0, 3);
}

/// §5.2
#[test]
fn on_a_holiday_only_the_holiday_tick_counts_and_school_holidays_need_their_own() {
    let mut tt = simple();
    let holiday = Today {
        holiday: true,
        ..monday(1200.0)
    };
    tt.lines[0].tours[0].valid_on = ValidOn::from_mask(0b11_0111_1111);
    assert_eq!(tt.check_tour_time(0, 0, &holiday).0, 2);
    tt.lines[0].tours[0].valid_on = ValidOn::from_mask(0b11_1000_0000);
    assert_eq!(tt.check_tour_time(0, 0, &holiday).0, 0);
    let school_holidays = Today {
        school_holidays: true,
        ..monday(1200.0)
    };
    // bit 8: school days only
    tt.lines[0].tours[0].valid_on = ValidOn::from_mask(0b01_0111_1111);
    assert_eq!(tt.check_tour_time(0, 0, &school_holidays).0, 2);
    assert_eq!(tt.check_tour_time(0, 0, &monday(1200.0)).0, 0);
}

/// §5.2
#[test]
fn a_running_tour_answers_5_unless_its_present_path_is_on_a_loaded_tile() {
    let tt = simple();
    let mut net = Network::new();
    for i in 0..8 {
        net.tile((0, i));
    }
    // 1250 s: entry 2, tile 2
    assert_eq!(tt.place_at(0, 0, 1250.0), Some(pid(2)));
    assert_eq!(tt.check_tour_actual_valid(0, 0, &monday(1250.0), &net).0, 0);
    net.unload_tile(2);
    assert_eq!(tt.check_tour_actual_valid(0, 0, &monday(1250.0), &net).0, 5);
    assert_eq!(tt.check_tour_actual_valid(0, 0, &monday(1350.0), &net).0, 0);
}

/// §5.2
#[test]
fn a_station_link_trip_needs_a_visible_link_to_have_a_place() {
    let mut tt = link_tt();
    assert_eq!(tt.place_at(0, 0, 1060.0), Some(pid(1)));
    tt.stn_links[0].visible = false;
    assert_eq!(tt.place_at(0, 0, 1060.0), None);
}

/// §5.4
#[test]
fn tiles_are_loaded_on_a_square_of_at_least_two_tiles_round_the_centre() {
    assert_eq!(loaded_radius(1), 2);
    assert_eq!(loaded_radius(4), 4);
    assert!(tile_wanted((2, -2), 1) && !tile_wanted((3, 0), 1));
    assert!(tile_wanted((4, 4), 4));
    // unloaded only beyond R + 1
    assert!(!tile_unwanted((3, 3), 1) && tile_unwanted((0, 4), 1));
}

/// §5.1
#[test]
fn stops_without_times_lie_by_distance_between_the_trip_start_and_its_end() {
    let p = profile_times(
        600.0,
        3000.0,
        &[0.0, 1000.0, 2500.0],
        &[ManualTime::default(); 3],
    );
    let t: Vec<(f32, f32)> = p
        .stop_times
        .iter()
        .map(|s| (s.arr_time, s.dep_time))
        .collect();
    assert_eq!(t, vec![(0.0, 0.0), (200.0, 200.0), (500.0, 500.0)]);
    assert_eq!(p.time_all, 600.0);
}

/// §5.1
#[test]
fn manual_times_anchor_the_stops_between_them() {
    let m = |arr, dep| ManualTime {
        arr,
        dep,
        stopping: 3,
    };
    let manual = [
        m(None, Some(60.0)),
        m(None, None),
        m(Some(400.0), Some(460.0)),
        m(None, None),
    ];
    let p = profile_times(900.0, 4000.0, &[0.0, 1000.0, 2000.0, 3000.0], &manual);
    let s = &p.stop_times;
    // the first stop: its departure is manual, its arrival no later
    assert_eq!((s[0].arr_time, s[0].dep_time), (60.0, 60.0));
    // between the departure at 60 and the arrival at 400
    assert_eq!((s[1].arr_time, s[1].dep_time), (230.0, 230.0));
    assert_eq!((s[2].arr_time, s[2].dep_time), (400.0, 460.0));
    // after the last manual stop: from its departure to the end of the trip
    assert_eq!(s[3].arr_time, 680.0);
    assert_eq!(s[3].stopping, 3);
}

/// §5.1
#[test]
fn a_manual_arrival_alone_departs_no_earlier_and_a_manual_departure_arrives_no_later() {
    let manual = [
        ManualTime::default(),
        ManualTime {
            arr: Some(100.0),
            ..ManualTime::default()
        },
        ManualTime {
            dep: Some(500.0),
            ..ManualTime::default()
        },
    ];
    let p = profile_times(600.0, 3000.0, &[0.0, 1000.0, 2000.0], &manual);
    assert_eq!(
        (p.stop_times[1].arr_time, p.stop_times[1].dep_time),
        (100.0, 100.0)
    );
    assert_eq!(
        (p.stop_times[2].arr_time, p.stop_times[2].dep_time),
        (500.0, 500.0)
    );
}

fn data() -> omsi_timetable::TimetableData {
    use omsi_timetable as ot;
    let link = |from, to, end: f64| ot::StnLink {
        length: 600.0,
        from_id: from,
        to_id: to,
        params: [1.5, 2.5, 20.0, 30.0, 0.0, end],
        entries: (0..3)
            .map(|i| ot::StnLinkEntry {
                values: [
                    from as f64 * 10.0 + i as f64,
                    0.0,
                    7.0,
                    200.0,
                    -1.0,
                    0.0,
                    0.0,
                ],
            })
            .collect(),
    };
    let stop = |id| ot::BusStopEntry {
        name: format!("S{id}"),
        object_id: id,
        ..Default::default()
    };
    ot::TimetableData {
        bus_stops: vec![stop(11), stop(12), stop(13)],
        stn_links: vec![link(11, 12, 2.0), link(12, 13, 1.0)],
        trips: vec![ot::Trip {
            name: "out".into(),
            terminus: "Town".into(),
            line: "7".into(),
            stations: vec![11, 12, 13],
            profiles: vec![ot::TripProfile {
                name: "Standard".into(),
                factor: 4.0,
                other_stopping: vec![(1, 3)],
                ..Default::default()
            }],
            ..Default::default()
        }],
        lines: vec![ot::Line {
            name: "7".into(),
            priority: 2,
            tours: vec![ot::Tour {
                number: "01".into(),
                ai_group: "Depot".into(),
                extra: "287".into(),
                trips: vec![ot::TourTrip {
                    trip: "out".into(),
                    profile: 0,
                    departure: 600.0,
                }],
            }],
            ..Default::default()
        }],
        ..Default::default()
    }
}

/// §5.1
#[test]
fn the_parsed_timetable_becomes_tours_trips_links_stops_and_times() {
    let tt = build_timetable(
        &data(),
        &|t| (t == 7).then_some((0, 0)),
        &["cars".into(), "depot".into()],
    );
    let tour = &tt.lines[0].tours[0];
    assert_eq!((tt.lines[0].priority, tour.aigroup_index), (2, Some(1)));
    assert!(
        tour.valid_on.days[0]
            && !tour.valid_on.days[5]
            && tour.valid_on.no_hols
            && !tour.valid_on.hols
    );
    let e = tour.entries[0];
    assert_eq!(
        (e.start_time, e.end_time, e.smooth_trans),
        (36000.0, 36240.0, false)
    );
    let trip = &tt.trips[0];
    assert_eq!((trip.target.as_str(), trip.track), ("Town", None));
    assert_eq!(trip.stn_links, vec![vec![0], vec![1], vec![]]);
    let s = &trip.busstops;
    assert_eq!((s[0].trackentry, s[0].x_path, s[0].station), (0, 1.5, 0));
    assert_eq!((s[1].trackentry, s[1].x_path, s[1].dist), (2, 2.5, 600.0));
    assert_eq!((s[2].trackentry, s[2].station), (1, 2));
    let times = &trip.profiles[0].stop_times;
    assert_eq!((times[1].arr_time, times[1].stopping), (120.0, 3));
    assert_eq!(times[2].dep_time, 240.0);
    let link = &tt.stn_links[0];
    assert_eq!((link.laenge, link.busstop_end_trackentry), (600.0, Some(2)));
    assert_eq!(link.entries[2].dist, 400.0);
    assert_eq!(link.entries[0].path, NO_PATH);
}

/// §5.1
#[test]
fn the_saved_paths_are_looked_up_again_when_tiles_come_and_go() {
    let mut tt = build_timetable(&data(), &|t| (t == 7).then_some((0, 0)), &[]);
    let mut net = Network::new();
    let tile = net.tile((0, 0));
    let lanes = [super::drive_tests::lane(0.0)];
    for id in [110, 111, 112, 120] {
        let curve = super::network_tests::line(0.0, id as f64, 0.0, 100.0);
        net.add_spline(tile, id, curve, false, &lanes, &[]);
    }
    net.post_calc();
    tt.resolve(&net);
    let found = net.find_path(tile, 112, 0);
    assert!(found.is_some());
    assert_eq!(Some(tt.stn_links[0].entries[2].path), found);
    assert_eq!(tt.trips[0].busstops[1].path, found);
    assert_eq!(tt.stn_links[1].entries[1].path, NO_PATH);
    net.unload_tile(tile);
    tt.resolve(&net);
    assert_eq!(tt.stn_links[0].entries[2].path, NO_PATH);
}

fn depot() -> (AiList, Fleet) {
    let ailist = AiList {
        all_veh: vec![VehicleParams::car(); 3],
        groups: vec![
            AiGroup {
                ident: "cars".into(),
                types: vec![AiType {
                    vehicle: 0,
                    nonused_count: 1,
                }],
            },
            AiGroup {
                ident: "depot".into(),
                types: vec![
                    AiType {
                        vehicle: 1,
                        nonused_count: 2,
                    },
                    AiType {
                        vehicle: 2,
                        nonused_count: 2,
                    },
                ],
            },
        ],
        random_group: 0,
    };
    let fleet = Fleet {
        files: vec![
            "car.bus".into(),
            "vehicles\\sd\\sd200.bus".into(),
            "vehicles\\sd\\sd202.bus".into(),
        ],
        numbers: vec![
            vec![vec![]],
            vec![
                vec!["1001".into(), "1002".into()],
                vec!["2001".into(), "2002".into()],
            ],
        ],
        ..Fleet::default()
    };
    (ailist, fleet)
}

fn depot_tt(tours: usize) -> Timetable {
    let mut tt = simple();
    tt.lines[0].tours[0].aigroup = "depot".into();
    tt.lines[0].tours[0].aigroup_index = Some(1);
    for i in 1..tours {
        let mut t = tt.lines[0].tours[0].clone();
        t.name = format!("{}", i + 1);
        tt.lines[0].tours.push(t);
    }
    tt
}

/// §5.3
#[test]
fn a_number_given_to_a_tour_by_the_assignment_file_is_its_vehicle() {
    let (ailist, mut fleet) = depot();
    let mut tt = depot_tt(2);
    let rv = RvFile {
        start_date: 90,
        end_date: 110,
        line: "5".into(),
        number_tour: vec![("2002".into(), "2".into()), ("2002".into(), "1".into())],
        ..RvFile::default()
    };
    let mut rng = DelphiRandom::new(3);
    fleet.refresh_reservations(&mut tt, &ailist, &[rv.clone()], 100, &mut rng);
    // a number is given out once
    assert_eq!(
        tt.lines[0].tours[1].vehicle_nr_reservation.as_deref(),
        Some("2002")
    );
    assert_eq!(tt.lines[0].tours[0].vehicle_nr_reservation, None);
    let got = fleet.veh_and_number(&tt, &ailist, 0, 1, &|_| false, &mut rng);
    assert_eq!(got, Some((2, Some("2002".into()))));
    // out of its dates the record does nothing
    let mut tt = depot_tt(2);
    let mut fleet = depot().1;
    fleet.refresh_reservations(&mut tt, &ailist, &[rv], 111, &mut rng);
    assert_eq!(tt.lines[0].tours[1].vehicle_nr_reservation, None);
}

/// §5.3
#[test]
fn onlytypes_gives_every_tour_of_the_line_a_free_number_of_those_types() {
    let (ailist, mut fleet) = depot();
    let mut tt = depot_tt(3);
    let rv = RvFile {
        start_date: 0,
        end_date: 1000,
        line: "5".into(),
        types_line: vec!["vehicles\\sd\\sd202.bus".into()],
        propability: 1.0,
        ..RvFile::default()
    };
    let mut rng = DelphiRandom::new(3);
    fleet.refresh_reservations(&mut tt, &ailist, &[rv], 100, &mut rng);
    let mut got: Vec<Option<String>> = tt.lines[0]
        .tours
        .iter()
        .map(|t| t.vehicle_nr_reservation.clone())
        .collect();
    got.sort();
    // two numbers of the type for three tours: the third draws from the whole group
    assert_eq!(got, vec![None, Some("2001".into()), Some("2002".into())]);
    let free = tt.lines[0]
        .tours
        .iter()
        .position(|t| t.vehicle_nr_reservation.is_none())
        .unwrap();
    let (veh, number) = fleet
        .veh_and_number(&tt, &ailist, 0, free, &|_| false, &mut rng)
        .unwrap();
    assert_eq!(veh, 1);
    assert!(matches!(number.as_deref(), Some("1001" | "1002")));
}

/// §5.3
#[test]
fn types_prefered_reserves_with_its_probability_only() {
    let (ailist, mut fleet) = depot();
    let mut tt = depot_tt(2);
    let rv = RvFile {
        start_date: 0,
        end_date: 1000,
        line: "5".into(),
        types_line: vec!["vehicles\\sd\\sd200.bus".into()],
        propability: 0.0,
        ..RvFile::default()
    };
    let mut rng = DelphiRandom::new(3);
    fleet.refresh_reservations(&mut tt, &ailist, &[rv], 100, &mut rng);
    assert!(
        tt.lines[0]
            .tours
            .iter()
            .all(|t| t.vehicle_nr_reservation.is_none())
    );
    let c = omsi_timetable::CarUse {
        valid: (19890101, 19891231),
        line: "5".into(),
        only_types: vec!["Vehicles\\A.bus".into()],
        types_prefered: Some((0.4, vec!["Vehicles\\B.bus".into()])),
        ..Default::default()
    };
    let rv = RvFile::from_car_use(&c, |d| d - 19890000);
    assert_eq!(
        (rv.start_date, rv.end_date, rv.propability),
        (101, 1231, 0.4)
    );
    assert_eq!(rv.types_line, vec!["vehicles\\a.bus", "vehicles\\b.bus"]);
}

/// §5.3
#[test]
fn a_depot_group_gives_only_numbers_that_nobody_carries_or_has_reserved() {
    let (ailist, fleet) = depot();
    let mut tt = depot_tt(2);
    tt.lines[0].tours[1].vehicle_nr_reservation = Some("1001".into());
    let mut rng = DelphiRandom::new(9);
    for _ in 0..40 {
        let (veh, number) = fleet
            .veh_and_number(
                &tt,
                &ailist,
                0,
                0,
                &|n| n == "2001" || n == "1002",
                &mut rng,
            )
            .unwrap();
        assert_eq!((veh, number.as_deref()), (2, Some("2002")));
    }
    // nothing free: no vehicle
    let none = fleet.veh_and_number(&tt, &ailist, 0, 0, &|_| true, &mut rng);
    assert_eq!(none, None);
}

/// §5.3
#[test]
fn a_group_without_numbers_draws_a_type_by_its_counts() {
    let (ailist, fleet) = depot();
    let mut tt = depot_tt(1);
    tt.lines[0].tours[0].aigroup_index = Some(0);
    let mut rng = DelphiRandom::new(9);
    assert_eq!(
        fleet.veh_and_number(&tt, &ailist, 0, 0, &|_| false, &mut rng),
        Some((0, None))
    );
    tt.lines[0].tours[0].aigroup_index = None;
    assert_eq!(
        fleet.veh_and_number(&tt, &ailist, 0, 0, &|_| false, &mut rng),
        None
    );
}

/// §5.1: before any tile is loaded no entry has a path; two tracks then still differ.
#[test]
fn tracks_whose_tiles_are_not_loaded_join_smoothly_only_where_their_files_name_one_path() {
    let named = |id: i64, path: u32| TrackEntry {
        key: Some(PathKey {
            coord: (0, 0),
            parent_id: id,
            parent_path: path,
        }),
        path: NO_PATH,
        dist: 0.0,
    };
    let mut tt = linked();
    tt.tracks[0].entries = vec![named(7, 0), named(8, 1)];
    tt.tracks[1].entries = vec![named(8, 0), named(9, 0)];
    assert!(!tt.have_smooth_trans(0, 1));
    tt.tracks[1].entries[0] = named(8, 1);
    assert!(tt.have_smooth_trans(0, 1));
}

/// §6.5: the listed weight counts with the stop's own tile not loaded.
#[test]
fn people_go_to_stops_far_beyond_the_loaded_tiles() {
    let mut d = data();
    d.bus_stops[1].params[0] = 10.0;
    d.bus_stops[2].params[0] = 30.0;
    d.trips[0].profiles[0].factor = 40.0;
    let tt = build_timetable(&d, &|t| (t == 7).then_some((0, 0)), &["depot".into()]);
    let mut stops: Vec<super::stops::Stop> = (11..14)
        .map(|id| super::stops::Stop::new(id, &format!("S{id}"), 0, glam::DVec3::ZERO, 0.0))
        .collect();
    super::stops::refresh_schedule(&mut stops, &tt);
    let names: Vec<String> = stops.iter().map(|s| s.name.clone()).collect();
    stops[0].refresh_arrivals(&tt, &monday(36_000.0), &[], &names, &[0.0, 10.0, 0.0]);
    let shares: Vec<(&str, f32)> = stops[0]
        .alighting
        .iter()
        .map(|a| (a.target.as_str(), a.probability))
        .collect();
    assert_eq!(shares, [("S12", 0.25), ("S13", 0.75)]);
}
