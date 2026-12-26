//! Whole scenes for the body's side of the traffic, run headless: the planner keeping to
//! its body (`body_link`) and the bodies keeping out of the scenery (`scenery`).

use super::*;
use crate::ai_traffic::setup::RandomTypes;
use crate::traffic::{BODY_MAX_LEAD, BODY_SLACK, LaneBuilder};
use std::sync::atomic::{AtomicUsize, Ordering};

/// A vehicle type with no model and no scripts, in a folder of its own.
pub(super) struct Fixture {
    dir: std::path::PathBuf,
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

pub(super) fn car(t: &TrafficSim, id: u64) -> &AiCar {
    t.cars
        .iter()
        .find(|c| c.id == id)
        .expect("the car is there")
}

/// 120 m north, a right turn of radius `r` over 90°, 200 m east.
pub(super) fn turn(r: f64) -> Network {
    let a = LaneBuilder::arc(DVec3::ZERO, 0.0, 120.0, 0.0, 0.0, LaneKind::Street, 3.0);
    let bend = LaneBuilder::arc(
        a.end(),
        0.0,
        r * std::f64::consts::FRAC_PI_2,
        r,
        0.0,
        LaneKind::Street,
        3.0,
    );
    let c = LaneBuilder::arc(bend.end(), 90.0, 200.0, 0.0, 0.0, LaneKind::Street, 3.0);
    Network {
        lanes: vec![a, bend, c],
        ..Default::default()
    }
}

/// A box of the scenery from the road up to 3 m, `half` its half extents, turned `heading`
/// degrees.
fn block(center: DVec2, half: DVec2, heading: f64) -> crate::collision::Obb {
    crate::collision::Obb {
        center,
        half,
        heading: heading.to_radians(),
        z0: -0.5,
        z1: 3.0,
        ..crate::collision::Obb::point(DVec3::ZERO, 0.0)
    }
}

fn with_scenery(t: &mut TrafficSim, boxes: &[crate::collision::Obb]) {
    let mut world = crate::collision::CollisionWorld::default();
    for b in boxes {
        world.add(*b);
    }
    t.occluders = Some(Arc::new(world));
}

/// How deep car `id`'s body is in `o` (m, 0 clear).
fn depth_in(t: &TrafficSim, id: u64, o: &crate::collision::Obb) -> f64 {
    let c = car(t, id);
    let me = crate::collision::Obb::vehicle(
        c.vehicle.position.truncate(),
        c.vehicle.heading,
        c.state.front as f64,
        c.state.rear as f64,
        c.half_width as f64,
    );
    let mut o = *o;
    (o.z0, o.z1) = (f64::MIN, f64::MAX);
    me.contact(&o).map(|c| c.depth).unwrap_or(0.0)
}

/// The looks along the way and the steps taken back run on the traffic's own steps: a
/// scene with scenery in it drives the same at any frame rate.
#[test]
fn the_scenery_watch_drives_the_same_at_any_frame_rate() {
    let f = Fixture::new();
    let run_at = |fps: f32| {
        let mut t = traffic(&f, turn(10.0));
        with_scenery(
            &mut t,
            &[
                block(DVec2::new(0.0, 100.0), DVec2::new(3.0, 0.3), 0.0),
                block(DVec2::new(0.75, 70.0), DVec2::new(0.1, 0.1), 0.0),
            ],
        );
        add_car(&mut t, &f, 0, 20.0, 0x31, Some(10.0));
        add_car(&mut t, &f, 0, 5.0, 0x32, Some(10.0));
        for _ in 0..(12.0 * fps).round() as usize {
            t.advance(1.0 / fps, None);
        }
        let mut v: Vec<_> = t
            .cars
            .iter()
            .map(|c| {
                (
                    c.id,
                    c.state.lane,
                    c.state.s,
                    c.state.speed,
                    c.state.nudge_at(c.state.odometer),
                )
            })
            .collect();
        v.sort_by_key(|x| x.0);
        v
    };
    let slow = run_at(30.0);
    assert_eq!(slow, run_at(60.0));
    assert_eq!(slow, run_at(144.0));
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
    let bus = add_car(&mut t, &f, 0, 10.0, 42, Some(0.0));
    let other = add_car(&mut t, &f, 0, 50.0, 43, Some(0.0));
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

/// A contact of the bus with the car as the bus hands it on (vehicle/drive.rs): a crash -
/// closing at 0.4 m/s or more, a kilojoule or more, not touching the frame before - with its
/// energy, any lighter one as a push with none.
#[allow(clippy::too_many_arguments)]
fn contact(
    key: i64,
    t: &TrafficSim,
    id: u64,
    d: DVec2,
    closing: f64,
    bus_mass: f64,
    car_mass: f64,
    touching: bool,
) -> crate::vehicle::DynamicImpact {
    let energy = 0.5 * bus_mass * car_mass / (bus_mass + car_mass) * closing * closing;
    let crash = closing >= crate::rigid::CRASH_SPEED as f64 && energy >= 1000.0 && !touching;
    crate::vehicle::DynamicImpact {
        obstacle_id: key,
        point: car(t, id).vehicle.position,
        push: d.extend(0.0),
        speed: closing as f32,
        energy: if crash { energy as f32 } else { 0.0 },
        mass: bus_mass as f32,
    }
}
