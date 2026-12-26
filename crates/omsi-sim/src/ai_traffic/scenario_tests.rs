//! Whole traffic scenes run headless, for the ways traffic used to lock up: four cars at
//! a junction without priorities, a queue beyond a junction, a side road at a busy main
//! road, a queue moving off at a green light.

use super::*;
use crate::ai_traffic::setup::RandomTypes;
use crate::traffic::{LaneBuilder, LaneKey};
use std::sync::atomic::{AtomicUsize, Ordering};

/// A vehicle type with no model and no scripts, in a folder of its own.
pub(super) struct Fixture {
    pub(super) dir: std::path::PathBuf,
    pub(super) ty: Arc<VehicleType>,
}

impl Fixture {
    pub(super) fn new() -> Fixture {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "omsi-traffic-scenario-{}-{}",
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

pub(super) fn traffic(f: &Fixture, mut net: Network) -> TrafficSim {
    net.build_grid();
    net.compute_reach();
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

pub(super) fn add_car(
    t: &mut TrafficSim,
    f: &Fixture,
    lane: usize,
    s: f32,
    seed: u64,
    speed: Option<f32>,
) -> u64 {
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
        speed,
        None,
    )
}

pub(super) fn street(start: DVec3, heading: f64, length: f64) -> crate::traffic::Lane {
    LaneBuilder::arc(start, heading, length, 0.0, 0.0, LaneKind::Street, 3.0)
}

/// A junction object (one key, a path per direction) where four straight roads meet,
/// 150 m of road before each of its paths and `exit` m after: lanes 0..4 the roads in
/// (from the south, west, north, east), 4..8 the junction's paths, 8..12 the roads out.
/// Without priorities: whoever comes first goes first.
pub(super) fn crossroads(exit: f64) -> Network {
    let half = 12.0;
    let o = 1.75;
    // (start of the junction path, heading) north, east, south, west bound
    let dirs = [
        (DVec3::new(o, -half, 0.0), 0.0),
        (DVec3::new(-half, -o, 0.0), 90.0),
        (DVec3::new(-o, half, 0.0), 180.0),
        (DVec3::new(half, o, 0.0), 270.0),
    ];
    let back = |p: DVec3, h: f64, d: f64| {
        let r = h.to_radians();
        p - DVec3::new(r.sin() * d, r.cos() * d, 0.0)
    };
    let mut lanes = Vec::new();
    for &(p, h) in &dirs {
        lanes.push(street(back(p, h, 150.0), h, 150.0));
    }
    for (k, &(p, h)) in dirs.iter().enumerate() {
        let mut l = street(p, h, 2.0 * half);
        l.source = 2;
        l.key = Some(LaneKey {
            tile: (0, 0),
            id: 1,
            path: k as u16,
        });
        lanes.push(l);
    }
    for k in 0..4 {
        let end = lanes[4 + k].end();
        lanes.push(street(end, dirs[k].1, exit));
    }
    let mut net = Network {
        lanes,
        ..Default::default()
    };
    net.link(1.5);
    net
}

pub(super) fn run(t: &mut TrafficSim, secs: f32) {
    for _ in 0..(secs / 0.05) as usize {
        t.tick(0.05, None);
    }
}

/// The car's front, metres past the junction's middle along its own road (+ = through).
pub(super) fn past_middle(t: &TrafficSim, id: u64) -> Option<f64> {
    let c = t.cars.iter().find(|c| c.id == id)?;
    let h = c.vehicle.heading.to_radians();
    let fwd = DVec2::new(h.sin(), h.cos());
    Some(c.vehicle.position.truncate().dot(fwd) + c.state.front as f64)
}

/// A main road west to east (lane 0 in, the junction's path 1, lane 2 out) and a side road
/// from the south (lane 3) whose path through the junction (4) crosses it, `[rule]`
/// priorities as the stock maps set them.
pub(super) fn side_road() -> Network {
    let key = |path: u16| {
        Some(LaneKey {
            tile: (0, 0),
            id: 2,
            path,
        })
    };
    let main_in = street(DVec3::new(-200.0, 0.0, 0.0), 90.0, 190.0);
    let mut main_j = street(DVec3::new(-10.0, 0.0, 0.0), 90.0, 20.0);
    let main_out = street(DVec3::new(10.0, 0.0, 0.0), 90.0, 300.0);
    let side_in = street(DVec3::new(0.0, -110.0, 0.0), 0.0, 100.0);
    let mut side_j = street(DVec3::new(0.0, -10.0, 0.0), 0.0, 20.0);
    let side_out = street(DVec3::new(0.0, 10.0, 0.0), 0.0, 300.0);
    main_j.source = 2;
    main_j.key = key(0);
    main_j.priority = 192.0;
    side_j.source = 2;
    side_j.key = key(1);
    side_j.priority = 64.0;
    let mut net = Network {
        lanes: vec![main_in, main_j, main_out, side_in, side_j, side_out],
        ..Default::default()
    };
    net.link(1.5);
    net
}

/// When the side road's car (waiting at its line) gets across a main road whose queue
/// crawls past at `v` m/s, a new car put on whenever the last has moved `spacing` m on
/// (None: not within `secs`).
fn side_road_crossing(v: f32, spacing: f32, secs: f32) -> Option<f32> {
    let f = Fixture::new();
    let mut t = traffic(&f, side_road());
    let me = add_car(&mut t, &f, 3, 80.0, 0x99, Some(0.0));
    let mut seed = 0x1234;
    // the queue along the whole main road already
    for (lane, len) in [(0usize, 190.0f32), (1, 20.0), (2, 300.0)] {
        let mut s = 3.0;
        while s < len - 3.0 {
            seed += 0x101;
            add_car(&mut t, &f, lane, s, seed, Some(v));
            s += spacing;
        }
    }
    let mut time = 0.0f32;
    while time < secs {
        if !t
            .cars
            .iter()
            .any(|c| c.state.lane == 0 && c.state.s < spacing)
        {
            seed += 0x101;
            add_car(&mut t, &f, 0, 2.0, seed, Some(v));
        }
        for c in t.cars.iter_mut().filter(|c| c.id != me) {
            c.state.max_speed_kmh = v * 3.6;
        }
        t.tick(0.05, None);
        time += 0.05;
        if t.cars
            .iter()
            .find(|c| c.id == me)
            .is_none_or(|c| c.state.lane == 5 || (c.state.lane == 4 && c.state.s > 15.0))
        {
            return Some(time);
        }
    }
    None
}

/// When the car on a lane that runs into another (lane 1 joining lane 0, both going on as
/// lane 2) gets onto the lane beyond the joint while lane 0's queue rolls past at `v` m/s,
/// a car every `spacing` m (None: not within `secs`).
fn zip_merge(v: f32, spacing: f32, secs: f32) -> Option<f32> {
    let f = Fixture::new();
    let main = LaneBuilder::polyline(
        vec![DVec3::ZERO, DVec3::new(0.0, 150.0, 0.0)],
        LaneKind::Street,
        3.0,
    );
    let side = LaneBuilder::polyline(
        vec![DVec3::new(17.32, 120.0, 0.0), DVec3::new(0.0, 150.0, 0.0)],
        LaneKind::Street,
        3.0,
    );
    let on = LaneBuilder::polyline(
        vec![DVec3::new(0.0, 150.0, 0.0), DVec3::new(0.0, 450.0, 0.0)],
        LaneKind::Street,
        3.0,
    );
    let mut net = Network {
        lanes: vec![main, side, on],
        ..Default::default()
    };
    net.link(1.5);
    let mut t = traffic(&f, net);
    let side_len = t.net.lanes[1].length();
    let me = add_car(&mut t, &f, 1, side_len - 12.0, 0x5a, Some(0.0));
    let mut seed = 0x700;
    for (lane, len) in [(0usize, 150.0f32), (2, 300.0)] {
        let mut s = 3.0;
        while s < len - 3.0 {
            seed += 0x101;
            add_car(&mut t, &f, lane, s, seed, Some(v));
            s += spacing;
        }
    }
    let mut time = 0.0f32;
    while time < secs {
        if !t
            .cars
            .iter()
            .any(|c| c.state.lane == 0 && c.state.s < spacing)
        {
            seed += 0x101;
            add_car(&mut t, &f, 0, 2.0, seed, Some(v));
        }
        for c in t.cars.iter_mut().filter(|c| c.id != me) {
            c.state.max_speed_kmh = v * 3.6;
        }
        t.tick(0.05, None);
        time += 0.05;
        if t.cars
            .iter()
            .find(|c| c.id == me)
            .is_none_or(|c| c.state.lane == 2)
        {
            return Some(time);
        }
    }
    None
}

/// `way_lanes` as it was: the plan copied whole, then walked.
fn way_lanes_reference(
    t: &TrafficSim,
    st: &crate::traffic::AiState,
    within: f32,
) -> Vec<(usize, f32)> {
    let mut out = vec![(st.lane, -st.s)];
    let mut d = t.net.lanes[st.lane].length() - st.s;
    let plan: Vec<usize> = match st.change {
        Some(c) => std::iter::once(c.to)
            .chain(st.change_plan.iter().copied())
            .collect(),
        None => st.upcoming().collect(),
    };
    if let Some(c) = st.change {
        out.clear();
        out.push((c.to, -c.s_to));
        d = t.net.lanes[c.to].length() - c.s_to;
        for &l in plan.iter().skip(1) {
            if d > within {
                break;
            }
            out.push((l, d));
            d += t.net.lanes[l].length();
        }
        return out;
    }
    for l in plan {
        if d > within {
            break;
        }
        out.push((l, d));
        d += t.net.lanes[l].length();
    }
    out
}

/// The way's lanes come out as before, for cars on their way through a junction and for
/// a car halfway over into another lane.
#[test]
fn way_lanes_are_what_they_were() {
    let f = Fixture::new();
    let mut t = traffic(&f, crossroads(150.0));
    for k in 0..4 {
        add_car(
            &mut t,
            &f,
            k,
            100.0 + 10.0 * k as f32,
            0x77 + k as u64,
            Some(8.0),
        );
    }
    let mut checked = 0;
    for _ in 0..200 {
        t.tick(0.05, None);
        for c in &t.cars {
            let mut changing = c.state.clone();
            changing.change = Some(crate::traffic::LaneChange {
                to: (c.state.lane + 4) % t.net.lanes.len(),
                t: 0.3,
                length: 20.0,
                s_to: 3.0,
                dir: 1,
                wait: 0.0,
                bypass: false,
            });
            changing.change_plan = vec![8, 9, 10];
            for st in [&c.state, &changing] {
                for within in [0.0, 30.0, 60.0, 100.0, 200.0, 1000.0] {
                    assert_eq!(t.way_lanes(st, within), way_lanes_reference(&t, st, within));
                    checked += 1;
                }
            }
        }
    }
    assert!(checked > 1000);
}

/// Every car of the scene as it stands: id, lane, distance along it and speed.
pub(super) fn snapshot(t: &TrafficSim) -> Vec<(u64, usize, f32, f32)> {
    let mut v: Vec<_> = t
        .cars
        .iter()
        .map(|c| (c.id, c.state.lane, c.state.s, c.state.speed))
        .collect();
    v.sort_by_key(|x| x.0);
    v
}

/// Four cars at a crossroads without priorities and one queued behind them, placed in
/// `order` (with fixed ids, so that only their places in the list differ).
fn busy_crossroads(f: &Fixture, order: &[usize]) -> TrafficSim {
    let mut t = traffic(f, crossroads(150.0));
    let cars = [(0, 135.0), (1, 135.0), (2, 135.0), (3, 135.0), (0, 120.0)];
    for &k in order {
        let (lane, s) = cars[k];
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
            0x51 + k as u64 * 0x1000,
            None,
            Some(100 + k as u64),
            Some(4.0),
            None,
        );
    }
    t
}

#[test]
fn a_lane_heading_alone_is_the_heading_of_its_point() {
    for (radius, heading) in [(0.0, 33.0), (25.0, 0.0), (40.0, 90.0), (12.0, 271.0)] {
        let lane = LaneBuilder::arc(
            DVec3::new(5.0, -3.0, 1.0),
            heading,
            120.0,
            radius,
            0.0,
            LaneKind::Street,
            3.0,
        );
        let mut s = -15.0f32;
        while s < lane.length() + 15.0 {
            assert_eq!(
                lane.heading_ext(s).to_bits(),
                lane.at_ext(s).1.to_bits(),
                "radius {radius} at {s}"
            );
            s += 0.37;
        }
    }
}

#[test]
fn the_order_the_cars_stand_in_the_list_decides_nothing() {
    let f = Fixture::new();
    let run = |order: &[usize]| {
        let mut t = busy_crossroads(&f, order);
        for _ in 0..1000 {
            t.advance(SIM_DT_TEST, None);
        }
        snapshot(&t)
    };
    let a = run(&[0, 1, 2, 3, 4]);
    assert_eq!(a, run(&[4, 3, 2, 1, 0]));
    assert_eq!(a, run(&[2, 4, 0, 3, 1]));
}

const SIM_DT_TEST: f32 = super::fixed_step::SIM_DT;
