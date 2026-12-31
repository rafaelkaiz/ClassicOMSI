//! The AI cars and what the simulation keeps about them, and the helpers that put a
//! vehicle on its way.

use super::*;

/// What makes a new car a timetable bus (`Traffic::create_car`).
pub struct BusSetup {
    pub stops: Vec<super::bus_service::Stop>,
    /// Fleet number and registration (`number`, `ident` string variables).
    pub number: Option<(String, String)>,
    pub hof: Option<Arc<omsi_vehicle::Hof>>,
    pub timetable: super::bus_service::AiTimetable,
}

pub struct AiCar {
    /// Stable id for references from other systems (passengers).
    pub id: u64,
    /// The random seed it was made with and its paint scheme.
    pub seed: u64,
    pub scheme: Option<usize>,
    pub state: AiState,
    pub vehicle: VehicleInstance,
    /// The body following the way `state` lays out.
    pub body: AiBody,
    /// Seconds this car has been standing still without a stop of its own: a red light or
    /// a queue is seconds, a jam that never clears grows without bound.
    pub stopped: f32,
    /// A timetable bus: its trip's stops, the doors, the layover, the people aboard (see
    /// `bus_service`). Everything else about it is this car's.
    pub bus: Option<Box<BusService>>,
    /// Half the vehicle's width (m).
    pub half_width: f32,
    /// Seconds of steps its scripts have not been run for yet: they run once a frame (see
    /// `TrafficSim::scripts_due`), with all the time since they last ran.
    pub script_owed: f32,
}

impl AiCar {
    /// A timetable bus (in service or on its way off after its trip).
    pub fn is_bus(&self) -> bool {
        self.bus.is_some()
    }

    /// Bound to rails (a train, a tram).
    pub fn is_rail(&self) -> bool {
        self.vehicle.ty.def.is_rail()
    }

    /// A train (`is_train`), which asks a level crossing from far off.
    pub fn is_train(&self) -> bool {
        is_train(&self.vehicle.ty.def)
    }

    /// Boarding at a stop: the script is told to open the doors (`AI_Scheduled_AtStation`).
    pub fn at_station(&self) -> bool {
        self.bus.as_ref().map(|b| b.at_station()).unwrap_or(false)
    }

    /// The side's doors to open at the stop it is boarding at (`AI_Scheduled_AtStation_Side`).
    pub fn at_station_side(&self) -> f32 {
        self.bus
            .as_ref()
            .map(|b| b.at_station_side())
            .unwrap_or(0.0)
    }

    /// Standing at one of its stops (doors open, waiting for the departure, pulling out).
    pub fn at_stop(&self) -> bool {
        self.bus.as_ref().map(|b| b.at_stop()).unwrap_or(false)
    }

    pub fn trip_done(&self) -> bool {
        self.bus.as_ref().map(|b| b.trip_done()).unwrap_or(false)
    }

    /// The next stop: (route index, distance along that lane).
    pub fn next_stop(&self) -> Option<(usize, f32)> {
        self.bus.as_ref()?.stops.front().map(|s| (s.ri, s.s))
    }

    /// Seconds it will still stand at its stop.
    pub fn standing_for(&self, day_time: f64) -> f32 {
        self.bus
            .as_ref()
            .map(|b| b.standing_for(day_time))
            .unwrap_or(0.0)
    }
}

/// The player's vehicle as the traffic sees it: centre, heading (deg), half length, half
/// width, speed along the heading (m/s, negative when reversing).
pub type PlayerBox = (DVec3, f64, f32, f32, f32);

/// A train: a `.ovh` of `[type] 2` (the A3 underground, the OHE railcar, the regional
/// trains). A tram is rail-bound too but no train: it plans its way as a car does, and asks
/// the lights on its rails within its own search range (`ai_search_range`).
pub fn is_train(def: &omsi_vehicle::Vehicle) -> bool {
    matches!(def.kind, omsi_vehicle::VehicleKind::Other(2))
}

/// The player's rail vehicle on the track, set before each `tick`: the rail lane, the
/// distance along it, whether it faces the lane's direction, and whether it is a train.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayerRail {
    pub lane: usize,
    pub s: f32,
    pub along: bool,
    pub train: bool,
}

/// `[boundingbox]` of a vehicle that gives none.
pub const DEFAULT_BOX: [f32; 6] = [2.5, 12.0, 3.0, 0.0, 0.0, 1.5];

/// The bodies of a vehicle and of the parts coupled to it, where they stand.
pub fn vehicle_bodies(v: &VehicleInstance) -> Vec<crate::collision::Obb> {
    let mut out = vec![crate::collision::Obb::from_box(
        v.ty.def.bounding_box.unwrap_or(DEFAULT_BOX),
        v.position,
        v.body_heading(),
    )];
    for t in &v.trailers {
        out.push(crate::collision::Obb::from_box(
            t.ty.def.bounding_box.unwrap_or(DEFAULT_BOX),
            t.position,
            t.body_heading(),
        ));
    }
    out
}

/// The vehicle's extent from its origin: (to the front bumper, to the rear bumper, half
/// the width) from its `[boundingbox]`.
pub fn extents(ty: &VehicleType, length: f32) -> (f32, f32, f32) {
    let (front, rear, width) = match ty.def.bounding_box {
        Some(bb) if bb[1] > 1.0 => (
            bb[1] * 0.5 + bb[4],
            bb[1] * 0.5 - bb[4],
            (bb[0] * 0.5).max(0.5),
        ),
        // without a `[boundingbox]` the model's own box, as Omsi.exe takes it (0x7b5da4):
        // the Berlin S-Bahn's cars, 18 m long, counted as 12 m ones
        _ => match ty.model_box() {
            Some((lo, hi)) if hi.y - lo.y > 1.0 => {
                (hi.y.max(0.5), (-lo.y).max(0.5), (hi.x.max(-lo.x)).max(0.5))
            }
            _ => (length * 0.5, length * 0.5, 0.9),
        },
    };
    if crate::vehicle::body_reversed(&ty.def, false) {
        (rear, front, width)
    } else {
        (front, rear, width)
    }
}

/// Recognize AI bicycles by their vehicle files, not their mass: motorcycles can be
/// lighter than the 0.3-ton stock bicycles (#2959). Keep the stock HC/HH20 Fahrrad
/// and Bicycle names compatible, including the generic bike.ovh filename.
pub fn is_bicycle(def: &omsi_vehicle::Vehicle) -> bool {
    let path = def.path.to_string_lossy().to_ascii_lowercase();
    path.rsplit(['/', '\\']).take(2).any(|part| {
        part.contains("fahrrad")
            || part.contains("bicycle")
            || part.contains("bicicleta")
            || matches!(part, "bike" | "bike.ovh")
    })
}

#[cfg(test)]
mod bicycle_tests {
    use super::is_bicycle;
    use omsi_vehicle::Vehicle;

    #[test]
    fn stock_bicycles_are_identified_independently_of_mass() {
        for path in [
            "Vehicles/HC_Fahrrad/HC_Fahrrad.ovh",
            "Vehicles/HH20_Fahrrad/fahrrad.ovh",
            "Vehicles/Bicycle/bike.ovh",
            "Vehicles/Bicicleta/bicicleta.ovh",
            "Vehicles\\Bicycle\\bike.ovh",
        ] {
            let def = Vehicle {
                path: path.into(),
                mass: 0.3,
                ..Default::default()
            };
            assert!(is_bicycle(&def), "{path}");
        }
    }

    #[test]
    fn lightweight_motorcycles_and_cars_are_not_bicycles() {
        for (path, mass) in [
            ("Vehicles/Motorcycles/Honda_CG_125.ovh", 0.125),
            ("Vehicles/Motorcycles/Road_Bike_125.ovh", 0.15),
            ("Vehicles/Motorcycles/Scooter.ovh", 0.3),
            ("Vehicles/Sedan/sedan.ovh", 0.95),
            ("/home/Bike/OMSI/Vehicles/Sedan/sedan.ovh", 0.95),
            (
                "C:\\Bicycle\\OMSI\\Vehicles\\Motorcycles\\scooter.ovh",
                0.125,
            ),
            ("/games/Fahrrad/OMSI/Vehicles/Sedan/sedan.ovh", 0.95),
        ] {
            let def = Vehicle {
                path: path.into(),
                mass,
                ..Default::default()
            };
            assert!(!is_bicycle(&def), "{path} ({mass} t)");
        }
    }
}
