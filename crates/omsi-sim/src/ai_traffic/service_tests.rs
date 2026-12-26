//! Timetable buses at their stops, whole scenes run headless: who gets the berth, who
//! waits for it and where, what is served from behind and what is missed.

use super::bus_service::{AiTimetable, Stop};
use super::*;
use crate::ai_traffic::setup::RandomTypes;
use crate::traffic::LaneBuilder;
use std::sync::atomic::{AtomicUsize, Ordering};

/// A vehicle type with no model and no scripts, in a folder of its own (12 m as a bus,
/// 4.5 m as a car).
pub(crate) struct Fixture {
    dir: std::path::PathBuf,
    pub(crate) ty: Arc<VehicleType>,
}

impl Fixture {
    pub(crate) fn new() -> Fixture {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "omsi-traffic-service-{}-{}",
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

/// The stop of every scene: on the road's lane 0, its point 300 m along.
const STOP_S: f32 = 300.0;
const STOP_ID: i64 = 77;

/// One straight road north, 1.5 km long (lane 0), and the road back beside it (lane 1).
pub(crate) fn road(f: &Fixture) -> TrafficSim {
    let north = LaneBuilder::arc(DVec3::ZERO, 0.0, 1500.0, 0.0, 0.0, LaneKind::Street, 3.0);
    let south = LaneBuilder::arc(
        DVec3::new(-3.5, 1500.0, 0.0),
        180.0,
        1500.0,
        0.0,
        0.0,
        LaneKind::Street,
        3.0,
    );
    let mut net = Network {
        lanes: vec![north, south],
        ..Default::default()
    };
    net.link(1.5);
    net.build_grid();
    net.compute_reach();
    let random = RandomTypes {
        types: Vec::new(),
        groups: Vec::new(),
        group_curves: false,
        group_uvg: Vec::new(),
        uvg_defaults: Vec::new(),
    };
    let mut t = TrafficSim::assemble(
        &f.dir,
        net,
        random,
        Vec::new(),
        HashMap::new(),
        (Vec::new(), Vec::new()),
        Vec::new(),
        (1.0, 0),
        0,
    );
    t.day_time = 8.0 * 3600.0;
    t
}

/// A timetable bus on lane 0 at `s` going `speed`, its trip's one stop leaving at `depart`
/// seconds from now (a stop the trip ends at, served whoever wants it).
fn add_bus(t: &mut TrafficSim, f: &Fixture, id: u64, s: f32, speed: f32, depart: f64) -> u64 {
    let stops = vec![Stop {
        ri: 0,
        s: STOP_S,
        bay: 0.0,
        depart: t.day_time + depart,
        id: STOP_ID,
        side: 0.0,
    }];
    let setup = BusSetup {
        route: vec![0],
        stops,
        number: None,
        hof: None,
        timetable: AiTimetable {
            line: String::new(),
            terminus: String::new(),
            stops: Vec::new(),
        },
    };
    let vehicle = VehicleInstance::new(
        f.ty.clone(),
        crate::VehicleHost::new(crate::SimClock::default()),
    );
    t.place_car(
        vehicle,
        LaneKind::Street,
        0,
        s,
        f.ty.clone(),
        id * 0x101,
        None,
        Some(id),
        Some(speed),
        Some(setup),
    )
}

pub(super) fn add_car(t: &mut TrafficSim, f: &Fixture, id: u64, s: f32, speed: f32) -> u64 {
    let vehicle = VehicleInstance::new(
        f.ty.clone(),
        crate::VehicleHost::new(crate::SimClock::default()),
    );
    t.place_car(
        vehicle,
        LaneKind::Street,
        0,
        s,
        f.ty.clone(),
        id * 0x77,
        None,
        Some(id),
        Some(speed),
        None,
    )
}

fn car(t: &TrafficSim, id: u64) -> &AiCar {
    t.cars.iter().find(|c| c.id == id).expect("on the road")
}

/// What happened to each bus at the stop: where its origin stood each time it opened its
/// doors (m before the stop point), whether it ever held the berth.
#[derive(Debug, Default, Clone)]
struct Log {
    opened_at: Vec<f32>,
    held: bool,
    was_boarding: bool,
}

const SERVE_HERE_LONG_TEST: f32 = 2.5;
