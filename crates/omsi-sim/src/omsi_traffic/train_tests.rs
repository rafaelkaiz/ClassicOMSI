//! Coupled sets, bogies and rail vehicles on small hand-built tracks
//! (docs/OMSI_TRAFFIC.md §8.5 to §8.8, and the scenes of §8).

use glam::DVec3;
use omsi_geometry::SplineCurve;

use super::bus_tests::Sim;
use super::drive_tests::{World, car};
use super::look_tests::crossroads_of;
use super::network_tests::line;
use super::rail_tests::{Junction, junction, rail_lane, tram, tram_params};
use super::timetable_tests::{one_tour, pid, track, trip};
use super::*;

const K: f32 = 3.5;
const GAP: f32 = 11.0;
const ON_SCREEN: TileState = TileState {
    near: true,
    drawn: true,
};

fn files(file: &str) -> Option<Couples> {
    let to = |name: &str, turned| Some((name.to_string(), turned));
    Some(match file {
        "a" => Couples {
            front: None,
            back: to("b", false),
        },
        "b" => Couples {
            front: to("a", false),
            back: to("c", true),
        },
        "c" => Couples {
            front: to("d", true),
            back: to("b", true),
        },
        "d" => Couples {
            front: to("c", true),
            back: to("e", false),
        },
        _ => return None,
    })
}

/// §8.5
#[test]
fn a_train_is_made_from_the_couple_entries_towards_both_ends_whichever_car_is_asked_for() {
    let want = [
        ("a", false),
        ("b", false),
        ("c", true),
        ("d", false),
        ("e", false),
    ];
    for first in ["a", "b"] {
        let cars = consist(first, &files);
        let got: Vec<(&str, bool)> = cars.iter().map(|c| (c.file.as_str(), c.reversed)).collect();
        assert_eq!(got, want, "{first}");
    }
}

/// §8.5
#[test]
fn a_car_without_couple_entries_is_a_train_of_one() {
    let cars = consist("e", &files);
    assert_eq!(cars.len(), 1);
    assert!(!cars[0].reversed);
}

/// A car 10 m long with its couplings 5.5 m either side and bogies 3.5 m either side.
fn long_car() -> TrainCar {
    TrainCar {
        params: VehicleParams {
            z_b: -5.0,
            z_f: 5.0,
            radius: 5.4,
            ..tram_params()
        },
        spec: CarSpec {
            coupling_front: 5.5,
            coupling_back: -5.5,
            bogies: Some(BogieSpec {
                k: K,
                ..BogieSpec::default()
            }),
        },
        reversed: false,
        model: 0,
    }
}

struct Set {
    lead: Vehicle,
    train: Train,
}

impl Set {
    /// `cars` front to rear, the last one's rear bogie on `track[0]` at `z`.
    fn new(w: &mut World, cars: &[TrainCar], track: &[PathId], z: f32) -> (Set, bool) {
        let mut lead = tram(&w.net, 8, track, z);
        lead.params = cars[0].params.clone();
        lead.params.apply(&mut lead.info);
        let mut next = 100;
        let mut train = Train::make(cars, &w.net, || {
            next += 1;
            ActorId(next)
        });
        let ok = train.lay_out(&mut w.net, &w.dens, &mut w.rng, &mut lead);
        (Set { lead, train }, ok)
    }

    /// The cars' places along their paths, front to rear.
    fn zs(&self) -> Vec<f32> {
        std::iter::once(&self.lead)
            .chain(self.train.tail.iter().map(|c| &c.veh))
            .map(|v| v.info.path_pos.z)
            .collect()
    }

    fn vehicles(&self) -> Vec<&Vehicle> {
        std::iter::once(&self.lead)
            .chain(self.train.tail.iter().map(|c| &c.veh))
            .collect()
    }

    fn states(&self) -> Vec<&CarState> {
        std::iter::once(&self.train.lead)
            .chain(self.train.tail.iter().map(|c| &c.state))
            .collect()
    }

    /// One frame of 50 ms: the signal manager when `routes`, the leading car's AI and move,
    /// the cars behind.
    fn frame(&mut self, w: &mut World, routes: bool) {
        w.net.clear_occupancy();
        let mut infos = Vec::new();
        if self.lead.lost.is_none() {
            w.net.add_occupancy(&mut self.lead.info);
            infos.push(self.lead.info.clone());
        }
        for c in &mut self.train.tail {
            if c.veh.lost.is_none() {
                w.net.add_occupancy(&mut c.veh.info);
                infos.push(c.veh.info.clone());
            }
        }
        if routes {
            let paths = self.train.paths(&self.lead);
            w.net.update_routes(paths);
        } else {
            w.net.refresh_switches();
        }
        let mut env = w.env(0.05);
        if self.lead.lost.is_none() {
            self.lead.calculate_pai(&mut env, &infos);
            self.lead.calculate_path(&mut env);
        }
        self.train.step(&mut env, &mut self.lead, &|_| ON_SCREEN);
        w.now += 0.05;
        w.frame += 1;
    }

    fn run(
        &mut self,
        w: &mut World,
        seconds: f32,
        routes: bool,
        mut stop: impl FnMut(&Set) -> bool,
    ) {
        for _ in 0..(seconds / 0.05) as u32 {
            self.frame(w, routes);
            if stop(self) {
                return;
            }
        }
    }
}

fn three_on_the_lead(z: f32) -> (Junction, World, Set) {
    let j = junction();
    let mut w = World::new(junction().net);
    let cars = [long_car(), long_car(), long_car()];
    let (set, ok) = Set::new(&mut w, &cars, &j.to_branch(), z);
    assert!(ok);
    (j, w, set)
}

/// §8.6
#[test]
fn the_place_given_is_the_last_cars_and_the_cars_ahead_stand_coupling_on_coupling() {
    let (_, _, set) = three_on_the_lead(0.0);
    assert_eq!(set.zs(), [K + 2.0 * GAP, K + GAP, K]);
    let pos: Vec<f32> = set.states().iter().map(|s| s.train_pos).collect();
    assert_eq!(pos, [2.0 * GAP, GAP, 0.0]);
    assert_eq!(set.train.length(), 2.0 * GAP);
    assert!(set.vehicles().iter().all(|v| v.lost.is_none()));
}

/// §8.6
#[test]
fn a_car_turned_round_couples_with_its_other_ends() {
    let j = junction();
    let mut w = World::new(junction().net);
    let mut cars = [long_car(), long_car(), long_car()];
    for c in &mut cars {
        c.spec.coupling_front = 6.0;
        c.spec.coupling_back = -5.0;
    }
    cars[1].reversed = true;
    let (set, _) = Set::new(&mut w, &cars, &j.to_branch(), 0.0);
    assert_eq!(set.zs(), [K + 22.0, K + 12.0, K]);
}

/// §8.6
#[test]
fn the_bogies_stand_k_either_side_and_the_last_car_is_given_by_its_rear_bogie() {
    let (_, _, set) = three_on_the_lead(0.0);
    let of = |s: &CarState| {
        let b = s.bogies.as_ref().unwrap();
        [b.pair[0].info.path_pos.z, b.pair[1].info.path_pos.z]
    };
    let states = set.states();
    assert_eq!(of(states[2]), [2.0 * K, 0.0]);
    assert_eq!(of(states[0]), [2.0 * K + 2.0 * GAP, 2.0 * GAP]);
}

/// §8.6
#[test]
fn the_bogies_of_a_car_turned_round_change_places() {
    let j = junction();
    let mut w = World::new(junction().net);
    let mut cars = [long_car(), long_car()];
    cars[0].reversed = true;
    let (set, _) = Set::new(&mut w, &cars, &j.to_branch(), 0.0);
    let b = set.train.lead.bogies.as_ref().unwrap();
    assert_eq!(
        [b.pair[0].info.path_pos.z, b.pair[1].info.path_pos.z],
        [GAP, GAP + 2.0 * K]
    );
}

/// §8.6
#[test]
fn a_train_that_does_not_fit_on_the_network_has_no_path() {
    let j = junction();
    let mut w = World::new(junction().net);
    let cars = [long_car(), long_car(), long_car()];
    let (set, ok) = Set::new(&mut w, &cars, &[j.branch], 290.0);
    assert!(!ok);
    assert!(set.vehicles().iter().all(|v| v.lost.is_some()));
}

/// §8.6
#[test]
fn the_cars_behind_take_the_speed_of_the_car_ahead_and_move_by_themselves() {
    let (_, mut w, mut set) = three_on_the_lead(0.0);
    set.lead.info.veloc = 10.0;
    set.train
        .step(&mut w.env(0.05), &mut set.lead, &|_| ON_SCREEN);
    assert_eq!(set.zs(), [K + 2.0 * GAP, K + GAP + 0.5, K + 0.5]);
    assert!(set.train.tail.iter().all(|c| c.veh.info.veloc == 10.0));
    let b = set.train.tail[1].state.bogies.as_ref().unwrap();
    assert_eq!(b.pair[1].info.path_pos.z, 0.5);
}

/// §8.6
#[test]
fn when_the_leading_car_loses_its_path_so_do_the_cars_behind() {
    let (_, mut w, mut set) = three_on_the_lead(0.0);
    set.lead.lost = Some(Lost::TileUnloaded);
    set.train
        .step(&mut w.env(0.05), &mut set.lead, &|_| ON_SCREEN);
    assert!(
        set.train
            .tail
            .iter()
            .all(|c| c.veh.lost == Some(Lost::TileUnloaded))
    );
}

fn waiting_bus(net: &Network, id: u32, path: PathId, z: f32, departs: f32) -> Bus {
    let mut b = Bus::new(ActorId(id), tram_params(), net, 0, 0, 100);
    b.veh.lost = None;
    b.veh.info.path = path;
    b.veh.info.path_pos.z = z;
    b.path_fixed = true;
    b.next_busstop_id_code = 7;
    b.next_busstop_time = departs;
    b
}

/// §8.6
#[test]
fn two_vehicles_for_one_stop_on_one_path_stand_18_m_apart_in_the_order_they_leave() {
    let j = junction();
    let bus = |id, z, departs| waiting_bus(&j.net, id, j.lead, z, departs);
    let (mut me, mut later) = (bus(1, 100.0, 500.0), bus(2, 95.0, 600.0));
    assert!(me.keep_stop_order(&mut later));
    assert_eq!(later.veh.info.path_pos.z, 100.0 - STOP_ORDER_GAP);
    let (mut me, mut sooner) = (bus(1, 100.0, 500.0), bus(2, 104.0, 400.0));
    assert!(!me.keep_stop_order(&mut sooner));
    assert_eq!(me.veh.info.path_pos.z, 104.0 - STOP_ORDER_GAP);
    let (mut me, mut far) = (bus(1, 100.0, 500.0), bus(2, 130.0, 400.0));
    me.keep_stop_order(&mut far);
    assert_eq!(
        (me.veh.info.path_pos.z, far.veh.info.path_pos.z),
        (100.0, 130.0)
    );
    let (mut me, mut elsewhere) = (bus(1, 100.0, 500.0), bus(2, 95.0, 600.0));
    elsewhere.next_busstop_id_code = 8;
    assert!(!me.keep_stop_order(&mut elsewhere));
    assert_eq!(elsewhere.veh.info.path_pos.z, 95.0);
}

/// §8.7
#[test]
fn reversing_turns_every_car_where_it_stands_and_the_last_car_leads() {
    let (_, _, mut set) = three_on_the_lead(0.0);
    let before = set.zs();
    set.train.reverse(&mut set.lead);
    assert_eq!(set.zs(), [before[2], before[1], before[0]]);
    assert_eq!(set.lead.info.id, ActorId(8), "the train keeps its ID");
    assert!(set.train.reversed);
    assert!(set.vehicles().iter().all(|v| v.info.reverse));
    assert!(set.states().iter().all(|s| s.reversed));
    let pos: Vec<f32> = set.states().iter().map(|s| s.train_pos).collect();
    assert_eq!(pos, [0.0, GAP, 2.0 * GAP]);
    let b = set.train.lead.bogies.as_ref().unwrap();
    assert!(b.reset && b.pair.iter().all(|x| x.info.reverse));
    set.train.reverse(&mut set.lead);
    assert_eq!(set.zs(), before);
    assert!(!set.train.reversed && !set.lead.info.reverse);
}

/// §8.7
#[test]
fn a_reversed_train_drives_back_the_way_it_came() {
    let (j, mut w, mut set) = three_on_the_lead(100.0);
    set.train.reverse(&mut set.lead);
    set.lead.track = Some(TrackList {
        entries: vec![j.lead],
        entry: 0,
    });
    set.train.retrack(&set.lead);
    let before = set.zs();
    set.run(&mut w, 10.0, false, |_| false);
    let after = set.zs();
    assert!(after[0] < before[0] - 5.0);
    for i in 0..3 {
        assert!((before[i] - after[i] - (before[0] - after[0])).abs() < 0.01);
    }
}

/// §8.8
#[test]
fn the_noise_steps_by_a_cosine_between_powers_of_sines() {
    let at = |i: f32| ((i + 0.3_f32).powi(2) * 10000.0).sin().powi(3);
    assert!((noise(3, 0.3, 4.0) - at(4.0)).abs() < 1e-6);
    assert!((noise(3, 0.3, 4.5) - (at(4.0) + at(5.0)) / 2.0).abs() < 1e-6);
    let quarter = (1.0 + (std::f32::consts::PI / 4.0).cos()) / 2.0;
    let want = quarter * at(4.0) + (1.0 - quarter) * at(5.0);
    assert!((noise(3, 0.3, 4.25) - want).abs() < 1e-6);
}

/// §8.8
#[test]
fn the_oscillator_turns_round_its_target_and_decays() {
    let mut o = Osc { x: 1.0, w: 0.0 };
    o.step(
        (0.0, 0.0),
        2.0,
        0.0,
        std::f32::consts::PI / 2.0,
        false,
        None,
    );
    assert!((o.x + 1.0).abs() < 1e-5 && o.w.abs() < 1e-5);
    let mut o = Osc { x: 3.0, w: 0.0 };
    o.step(
        (1.0, 0.0),
        1.0,
        0.0,
        std::f32::consts::PI / 2.0,
        false,
        None,
    );
    assert!((o.x - 1.0).abs() < 1e-5 && (o.w - 2.0).abs() < 1e-5);
    let mut o = Osc { x: 1.0, w: 0.0 };
    o.step(
        (0.0, 0.0),
        1.0,
        0.5,
        2.0 * std::f32::consts::PI,
        false,
        None,
    );
    let left = (-0.5 * std::f32::consts::PI).exp();
    assert!((o.x - left).abs() < 1e-5);
}

/// §8.8
#[test]
fn the_oscillator_sits_on_its_target_on_reset() {
    let mut o = Osc { x: 5.0, w: 5.0 };
    o.step((1.0, 4.0), 2.0, 0.1, 0.05, true, None);
    assert_eq!(o, Osc { x: 1.0, w: 2.0 });
}

/// §8.8
#[test]
fn at_a_limit_the_oscillator_is_held_and_thrown_back_with_a_tenth_of_its_speed() {
    let limits = Limits {
        lo: -FLANGE_PLAY,
        hi: FLANGE_PLAY,
        v_lo: 0.0,
        v_hi: 0.0,
        e: 0.1,
    };
    let mut o = Osc { x: 0.0, w: -0.02 };
    o.step((0.0, 0.0), 1.0, 0.0, 1.0, false, Some(&limits));
    assert_eq!(o.x, FLANGE_PLAY);
    let w = -0.02 * 1.0_f32.cos();
    assert!((o.w + 0.1 * w).abs() < 1e-6 && o.w > 0.0);
    let mut o = Osc { x: 0.0, w: 0.02 };
    o.step((0.0, 0.0), 1.0, 0.0, 1.0, false, Some(&limits));
    assert_eq!(o.x, -FLANGE_PLAY);
    assert!(o.w < 0.0);
}

/// §8.8
#[test]
fn sinus_gives_the_offset_in_curves_and_the_wave_number_of_the_hunting() {
    let s = BogieSpec::from_file(K, Some([0.5, 1.5, 0.15, 0.2]), None);
    assert!((s.ysoll_faktor - 2.5).abs() < 1e-6);
    assert!((s.omega - 0.4_f32.sqrt()).abs() < 1e-6);
    assert_eq!((s.k, s.d), (K, 0.2));
    let none = BogieSpec::from_file(K, None, None);
    assert_eq!((none.ysoll_faktor, none.omega), (0.0, 0.0));
}

/// §8.8
#[test]
fn rail_enh_is_read_in_the_order_of_the_record() {
    let e = RailEnh::from_values(&[0.0, 1.0, 12.0, 0.004, 3.0, 25.0, 0.006, 2.0]);
    assert!(e.no_fade);
    assert_eq!((e.wave_y, e.amp_y, e.exp_y), (12.0, 0.004, 3));
    assert_eq!((e.wave_h, e.amp_h, e.exp_h), (25.0, 0.006, 2));
}

/// A track north of 100 m, a curve of 100 m radius and 200 m to the right, 100 m more.
fn curved() -> (Network, Vec<PathId>, SplineCurve) {
    let mut net = Network::new();
    let tile = net.tile((0, 0));
    let (mut at, mut heading) = (DVec3::ZERO, 0.0);
    let (mut ids, mut curve) = (Vec::new(), None);
    for (i, (length, radius)) in [(100.0, 0.0), (200.0, 100.0), (100.0, 0.0)]
        .iter()
        .enumerate()
    {
        let c = SplineCurve {
            start: at,
            radius: *radius,
            ..line(at.x, at.y, heading, *length)
        };
        at = c.end_point();
        heading = c.heading_at(*length);
        ids.push(net.add_spline(tile, i as i64 + 1, c, false, &[rail_lane()], &[])[0]);
        if i == 1 {
            curve = Some(c);
        }
    }
    net.post_calc();
    (net, ids, curve.unwrap())
}

/// One car alone with its reference point on the curve at `z`.
fn car_on_the_curve(spec: BogieSpec, z: f32) -> (World, Set, SplineCurve) {
    let (net, ids, curve) = curved();
    let mut w = World::new(net);
    let mut one = long_car();
    one.spec.bogies = Some(spec);
    let (set, ok) = Set::new(&mut w, &[one], &ids[1..], z - K);
    assert!(ok);
    (w, set, curve)
}

/// §8.8
#[test]
fn a_two_bogie_car_on_a_curve_sits_between_its_bogies() {
    let spec = BogieSpec {
        k: K,
        ..BogieSpec::default()
    };
    let (mut w, mut set, curve) = car_on_the_curve(spec, 100.0);
    let by_its_own_place = set.lead.pose;
    set.train
        .step(&mut w.env(0.05), &mut set.lead, &|_| ON_SCREEN);
    let pose = set.lead.pose;
    let (front, rear) = (
        curve.point_at(100.0 + K as f64),
        curve.point_at(100.0 - K as f64),
    );
    assert!(pose.pos.distance((front + rear) / 2.0) < 1e-4);
    let inside = 100.0 - (100.0_f64.powi(2) - (K as f64).powi(2)).sqrt();
    assert!((pose.pos.distance(curve.point_at(100.0)) - inside).abs() < 1e-3);
    assert!((pose.heading - by_its_own_place.heading).abs() < 1e-4);
    assert!(pose.roll.abs() < 1e-6 && pose.pitch.abs() < 1e-6);
    assert_eq!(set.lead.info.pose.pos, pose.pos);
}

/// §8.8
#[test]
fn on_a_tile_that_is_not_drawn_the_car_stays_where_its_own_place_puts_it() {
    let spec = BogieSpec {
        k: K,
        ..BogieSpec::default()
    };
    let (mut w, mut set, _) = car_on_the_curve(spec, 100.0);
    let before = set.lead.pose;
    let off = TileState {
        near: false,
        drawn: false,
    };
    set.lead.moving = 1.0;
    set.train.step(&mut w.env(0.05), &mut set.lead, &|_| off);
    assert_eq!(set.lead.pose, before);
    let b = set.train.lead.bogies.as_ref().unwrap();
    assert_eq!(
        b.pair[1].info.path_pos.z,
        100.0 - K + 1.0,
        "the bogies still move"
    );
}

/// §8.8
#[test]
fn in_a_curve_the_wheel_sets_run_against_the_flange_after_the_reset_on_near_tiles_only() {
    let spec = BogieSpec::from_file(K, Some([0.5, 1.5, 0.15, 0.2]), None);
    for (near, x) in [(true, FLANGE_PLAY), (false, 0.0)] {
        let (mut w, mut set, _) = car_on_the_curve(spec, 100.0);
        let tile = TileState { near, drawn: true };
        for _ in 0..2 {
            set.train.step(&mut w.env(0.05), &mut set.lead, &|_| tile);
        }
        let b = set.train.lead.bogies.as_ref().unwrap();
        assert_eq!(b.pair[0].info.path_pos.x.abs(), x, "{near}");
    }
}

/// §8.8
#[test]
fn the_tracks_irregularities_move_the_bogies_sideways_and_up_and_fade_out_at_its_ends() {
    let spec = BogieSpec {
        k: K,
        ..BogieSpec::default()
    };
    let (mut w, mut set, _) = car_on_the_curve(spec, K);
    let path = set.lead.info.path;
    w.net.path_mut(path).unwrap().rail_enh = Some(RailEnh {
        no_fade: false,
        wave_y: 8.0,
        amp_y: 0.004,
        exp_y: 1,
        wave_h: 8.0,
        amp_h: 0.005,
        exp_h: 1,
    });
    set.train
        .step(&mut w.env(0.05), &mut set.lead, &|_| ON_SCREEN);
    let rear = &set.train.lead.bogies.as_ref().unwrap().pair[1];
    assert_eq!(
        (rear.info.path_pos.x, rear.height),
        (0.0, 0.0),
        "at the start"
    );
    let (mut widest, mut highest) = (0.0_f32, 0.0_f32);
    for _ in 0..200 {
        set.lead.moving = 0.5;
        set.train
            .step(&mut w.env(0.05), &mut set.lead, &|_| ON_SCREEN);
        let rear = &set.train.lead.bogies.as_ref().unwrap().pair[1];
        widest = widest.max(rear.info.path_pos.x.abs());
        highest = highest.max(rear.height.abs());
    }
    assert!(widest > 0.001 && widest <= 0.004 + 1e-6);
    assert!(highest > 0.001 && highest <= 0.005 + 1e-6);
}

/// §8.2 scene
#[test]
fn a_tram_takes_the_branch_its_track_list_says_and_sets_the_switch_for_it() {
    for (to_branch, from) in [(true, 0.0), (false, 1.0)] {
        let j = junction();
        let mut w = World::new(junction().net);
        w.net.set_switch(j.switch, from, false);
        let track = if to_branch {
            j.to_branch()
        } else {
            j.to_ahead()
        };
        let (mut set, _) = Set::new(&mut w, &[long_car()], &track, 200.0);
        let goal = *track.last().unwrap();
        set.run(&mut w, 120.0, false, |s| s.lead.info.path == goal);
        assert_eq!(set.lead.info.path, goal);
        assert_eq!(w.net.rail.switches[j.switch].pos, 1.0 - from);
        let b = set.train.lead.bogies.as_ref().unwrap();
        assert!(b.pair.iter().all(|x| x.info.path != j.ahead || !to_branch));
    }
}

/// §8.6 scene
#[test]
fn a_coupled_set_keeps_its_car_spacing_through_a_switch_and_a_curve() {
    let (j, mut w, mut set) = three_on_the_lead(150.0);
    let mut worst = 0.0_f64;
    set.run(&mut w, 200.0, false, |s| {
        let v = s.vehicles();
        for pair in v.windows(2) {
            let d = pair[0].pose.pos.distance(pair[1].pose.pos);
            worst = worst.max((d - GAP as f64).abs());
        }
        let last = v[2];
        last.info.path == j.branch && last.info.path_pos.z > 50.0
    });
    let last = &set.train.tail[1].veh;
    assert_eq!(last.info.path, j.branch, "the whole train took the branch");
    assert!(last.info.path_pos.z > 50.0);
    assert!(worst < 0.1, "{worst}");
    let zs = set.zs();
    assert!((zs[0] - zs[1] - GAP).abs() < 0.01 && (zs[1] - zs[2] - GAP).abs() < 0.01);
}

/// §8.4 scene
#[test]
fn a_train_stops_20_m_before_a_closed_signal_and_goes_on_once_its_route_is_set() {
    let mut j = junction();
    let route = j.net.add_route(RouteSpec {
        entries: vec![j.turn, j.branch],
        speedlimit: 30.0,
        reverse: None,
        excludes: Vec::new(),
    });
    let mut w = World::new(j.net.clone());
    let (mut set, _) = Set::new(&mut w, &[long_car()], &j.to_branch(), 20.0);
    set.frame(&mut w, false);
    assert!(w.net.rail.routes[route].requested, "280 m before it");
    set.run(&mut w, 90.0, false, |_| false);
    let short = 300.0 - (set.lead.info.path_pos.z + 5.0);
    assert_eq!(set.lead.info.path, j.lead);
    assert!(set.lead.info.veloc == 0.0);
    assert!(
        (SIGNAL_MARGIN..SIGNAL_MARGIN + 3.0).contains(&short),
        "{short}"
    );
    assert_eq!(w.net.rail.switches[j.switch].pos, 0.0);
    set.run(&mut w, 120.0, true, |s| s.lead.info.path == j.branch);
    assert_eq!(set.lead.info.path, j.branch);
    assert_eq!(w.net.rail.switches[j.switch].pos, 1.0);
    assert_eq!(w.net.path(j.branch).unwrap().v_temp_max, 30.0);
    assert!(!w.net.rail.routes[route].set, "let go behind the train");
}

/// §1.6 scene: between a tram and a car the first reservation decides.
#[test]
fn a_tram_and_a_car_at_a_crossing_go_in_the_order_they_reserved_it() {
    for tram_first in [true, false] {
        let c = crossroads_of(TYP_RAIL, TYP_ROAD);
        let mut w = World::new(crossroads_of(TYP_RAIL, TYP_ROAD).net);
        let t = tram(&w.net, 8, &[c.lead_a, c.a], 70.0);
        let k = car(&w.net, 16, c.lead_b, 70.0);
        let crossing = if tram_first { [c.a, c.b] } else { [c.b, c.a] };
        let mut all = if tram_first { [t, k] } else { [k, t] };
        let mut entered = [None, None];
        let mut nearest = f64::MAX;
        let mut frame = 0;
        w.run(&mut all, 90.0, |all| {
            frame += 1;
            for i in 0..2 {
                if entered[i].is_none() && all[i].info.path == crossing[i] {
                    entered[i] = Some(frame);
                }
            }
            if all.iter().all(|v| v.lost.is_none()) {
                nearest = nearest.min(all[0].info.pose.pos.distance(all[1].info.pose.pos));
            }
            all.iter().all(|v| v.lost.is_some())
        });
        let (Some(first), Some(second)) = (entered[0], entered[1]) else {
            panic!("{tram_first}: {entered:?}");
        };
        assert!(first < second, "{tram_first}");
        assert!(nearest > 3.0, "{tram_first}: {nearest}");
    }
}

/// Four two-way tracks of 300 m north, path `i` alone on tile (0, i).
fn rail_route(n: i32) -> Network {
    let mut net = Network::new();
    for i in 0..n {
        let tile = net.tile((0, i));
        let curve = line(0.0, 300.0 * i as f64, 0.0, 300.0);
        net.add_spline(tile, i as i64 + 1, curve, false, &[rail_lane()], &[]);
    }
    net.post_calc();
    net
}

/// A trip north over four tracks and, with the other `trainrev`, one back over them.
fn there_and_back() -> Timetable {
    let back = Track {
        entries: (0..4)
            .map(|i| TrackEntry::at(pid(3 - i), 300.0 * i as f32))
            .collect(),
        laenge: 1200.0,
    };
    let mut tt = Timetable {
        tracks: vec![track(0, 4), back],
        ..Timetable::default()
    };
    let stops = |id| [(id, 0, 0.0, 0.0, 0), (id + 1, 3, 350.0, 360.0, 0)];
    let north = trip(&tt, 0, 400.0, &stops(0));
    let mut south = trip(&tt, 1, 400.0, &stops(10));
    south.trainrev = true;
    tt.trips = vec![north, south];
    one_tour(&mut tt, &[(0, 1000.0), (1, 1400.0)]);
    tt
}

fn y(v: &Vehicle) -> f64 {
    v.info.pose.pos.y
}

/// §8.7 scene
#[test]
fn a_timetable_train_turns_round_for_a_trip_with_the_other_trainrev_and_drives_back() {
    let mut sim = Sim::new(4, there_and_back(), (0, 100), 1300.0);
    sim.net = rail_route(4);
    let cars = vec![long_car(), long_car(), long_car()];
    sim.ailist.all_veh[0] = cars[0].params.clone();
    sim.sched.consists.insert(0, cars);
    assert_eq!(sim.make(), 1);
    sim.step();
    let bus = sim.bus();
    let train = bus.train.as_ref().unwrap();
    assert_eq!(bus.veh.info.path, pid(3));
    assert!(!train.reversed && train.tail.len() == 2);
    assert!(train.tail.iter().all(|c| c.veh.lost.is_none()));
    assert!(y(&bus.veh) > y(&train.tail[0].veh) && y(&train.tail[0].veh) > y(&train.tail[1].veh));
    assert_eq!(sim.sched.main_bodies().len(), 3);

    assert!(
        sim.run(150.0, |s| s.bus().trip == 1),
        "the second trip begins"
    );
    let bus = sim.bus();
    let train = bus.train.as_ref().unwrap();
    assert!(train.reversed && bus.veh.info.reverse);
    assert!(y(&bus.veh) < y(&train.tail[0].veh) && y(&train.tail[0].veh) < y(&train.tail[1].veh));
    assert_eq!(bus.veh.track.as_ref().unwrap().entries[0], pid(3));

    assert!(
        sim.run(300.0, |s| s.bus().veh.info.path == pid(1)),
        "it drives back"
    );
    let bus = sim.bus();
    let train = bus.train.as_ref().unwrap();
    assert!(train.tail.iter().all(|c| c.veh.lost.is_none()));
    assert!((y(&train.tail[0].veh) - y(&bus.veh) - GAP as f64).abs() < 0.05);
    assert!((y(&train.tail[1].veh) - y(&train.tail[0].veh) - GAP as f64).abs() < 0.05);
}
