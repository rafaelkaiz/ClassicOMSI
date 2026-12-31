//! The traffic without a world: a network made up here, a vehicle type of two small files and
//! cars put where a test wants them.

use super::*;
use crate::ai_traffic::setup::RandomTypes;
use crate::traffic::LaneBuilder;
use std::sync::atomic::{AtomicUsize, Ordering};

/// A vehicle type with no model and no scripts, in a folder of its own.
pub(super) struct Fixture {
    pub dir: std::path::PathBuf,
    pub ty: Arc<VehicleType>,
}

impl Fixture {
    pub fn new() -> Fixture {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "omsi-traffic-body-{}-{}",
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
    net.link(1.5);
    net.build_grid();
    net.compute_reach();
    let random = RandomTypes {
        types: Vec::new(),
        groups: Vec::new(),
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
        (1.0, 0),
        0,
    )
}

pub(super) fn add_car(t: &mut TrafficSim, f: &Fixture, lane: usize, s: f32, speed: f32) -> u64 {
    let mut vehicle = VehicleInstance::new(
        f.ty.clone(),
        crate::VehicleHost::new(crate::SimClock::default()),
    );
    let (at, heading) = t.net.lanes[lane].at(s);
    vehicle.position = at;
    vehicle.heading = heading as f64;
    let id = t.next_id;
    t.next_id += 1;
    let i = t.push_outside_car(id, vehicle, None);
    let state = &mut t.cars[i].state;
    (state.lane, state.s, state.speed) = (lane, s, speed);
    id
}

pub(super) fn car(t: &TrafficSim, id: u64) -> &AiCar {
    t.cars
        .iter()
        .find(|c| c.id == id)
        .expect("the car is there")
}

#[test]
fn a_stop_request_fires_the_trigger_on_the_timetable_bus_only() {
    let mut f = Fixture::new();
    let scripted = crate::timetable_run::tests::script_test_vehicle(
        "{trigger:int_haltewunsch}\n1 (S.L.stop_seen)\n{end}\n",
        "stop_seen\n",
        "",
    );
    Arc::get_mut(&mut f.ty).unwrap().program = scripted.ty.program.clone();
    let lane = LaneBuilder::arc(DVec3::ZERO, 0.0, 1000.0, 0.0, 0.0, LaneKind::Street, 3.0);
    let mut t = traffic(
        &f,
        Network {
            lanes: vec![lane],
            ..Default::default()
        },
    );
    let bus = add_car(&mut t, &f, 0, 10.0, 0.0);
    let other = add_car(&mut t, &f, 0, 50.0, 0.0);
    t.request_stop(bus);
    assert_eq!(
        car(&t, bus).vehicle.var("stop_seen"),
        Some(1.0),
        "the bus's script hears its stop request"
    );
    assert_ne!(
        car(&t, other).vehicle.var("stop_seen"),
        Some(1.0),
        "another car's script does not"
    );
}
