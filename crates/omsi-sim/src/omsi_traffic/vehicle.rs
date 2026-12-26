//! What a road vehicle brings to the driving rules (§3.1): the values of its file, the
//! random numbers and the densities the forks and lane changes go by.

use super::network::Network;
use super::path::{PathId, PathSegment};
use super::place::PathInfo;
use super::speed::{Forces, Pedals};

/// The values of the vehicle's file the AI drives by (`TRoadVehicle`, §3.1).
#[derive(Debug, Clone, PartialEq)]
pub struct VehicleParams {
    /// `[type]`: the path `typ` it drives on (also picks `maxDist`, §3.6).
    pub vehtype: u8,
    /// `[ai_veh_type]`: 0 car, 1 taxi, 2 bus, 3 truck (§3.11).
    pub ai_veh_type: u8,
    /// The body's box from its reference point: left, right, back, front (m).
    pub x_l: f32,
    pub x_r: f32,
    pub z_b: f32,
    pub z_f: f32,
    /// The point of the body that follows the path, along the body's axis from its origin
    /// (0x7cf47a): the first axle of the file; the box above is measured from it.
    pub drehpunkt: f32,
    /// From `[rot_pnt_long]` to that point (0x7cf642): the body trails the point by this
    /// much; 0 without (§3.10).
    pub lenkhebel: f32,
    /// The front of the type's box from the body's origin, and `[rot_pnt_long]`: what the
    /// steering goes by (§3.5).
    pub front: f32,
    pub rot_pnt_long: f32,
    pub radius: f32,
    /// The height the body rides over the path (§3.10).
    pub ai_deltaheight: f32,
    pub inv_min_radius: f32,
    pub rowdy_factor_min: f32,
    pub rowdy_factor_max: f32,
    pub ai_brake_a_std: f32,
    pub ai_brake_a_rowvar: f32,
    pub ai_brake_mue_exploit: f32,
    pub ai_brake_final: f32,
    /// `AI_brake_stoppointoffset`: added to the distance to a stop (§5.6).
    pub ai_brake_stoppointoffset: f32,
    /// §5.6: how far the body's middle stands inside the stop's line plus 0.3 m (the file's
    /// value at +0xcc, taken as half the body's width).
    pub stop_inset: f32,
    /// For a vehicle that runs no script (`stand_in`): the acceleration of full throttle, the
    /// deceleration of a full brake pedal and the rolling resistance (m/s²).
    pub accel_max: f32,
    pub brake_max: f32,
    pub roll: f32,
}

impl VehicleParams {
    /// A car 4 m long and 2 m wide whose first axle is at its origin.
    pub fn car() -> VehicleParams {
        VehicleParams {
            vehtype: 0,
            ai_veh_type: 0,
            x_l: -1.0,
            x_r: 1.0,
            z_b: -2.0,
            z_f: 2.0,
            drehpunkt: 0.0,
            lenkhebel: 2.6,
            front: 2.0,
            rot_pnt_long: -1.3,
            radius: 2.3,
            ai_deltaheight: 0.0,
            inv_min_radius: 0.2,
            rowdy_factor_min: 0.0,
            rowdy_factor_max: 0.0,
            ai_brake_a_std: 1.5,
            ai_brake_a_rowvar: 0.5,
            ai_brake_mue_exploit: 0.5,
            ai_brake_final: 0.3,
            ai_brake_stoppointoffset: 0.0,
            stop_inset: 1.0,
            accel_max: 2.5,
            brake_max: 8.0,
            roll: 0.1,
        }
    }

    /// The forces of a vehicle without a script: the module on its own (its tests, a vehicle
    /// file that names no script). In the game every vehicle's script gives them.
    pub fn stand_in(&self, pedals: Pedals) -> Forces {
        Forces {
            drive: pedals.throttle * self.accel_max,
            brake: pedals.brake * self.brake_max + self.roll,
            mass: 1.0,
        }
    }

    /// §3.6 (0x7d97c5): how far the vehicle looks ahead.
    pub fn max_dist(&self, emergency: bool) -> f32 {
        if emergency {
            return 1000.0;
        }
        match self.vehtype {
            0 => 500.0,
            1 => 20.0,
            2 => 1500.0,
            _ => 5000.0,
        }
    }

    /// Copies the box and the type values into the vehicle's place on the network.
    pub fn apply(&self, info: &mut PathInfo) {
        info.x_l = self.x_l;
        info.x_r = self.x_r;
        info.z_b = self.z_b;
        info.z_f = self.z_f;
        info.drehpunkt = self.drehpunkt;
        info.radius = self.radius;
        info.vehtype = self.vehtype;
        info.railroad = self.vehtype == 2;
        info.ai_veh_type = self.ai_veh_type;
    }
}

/// Delphi's `Random`: the generator Omsi.exe draws from.
#[derive(Debug, Clone, PartialEq)]
pub struct DelphiRandom {
    pub seed: u32,
}

impl DelphiRandom {
    pub fn new(seed: u32) -> DelphiRandom {
        DelphiRandom { seed }
    }

    fn next(&mut self) -> u32 {
        self.seed = self.seed.wrapping_mul(0x0808_8405).wrapping_add(1);
        self.seed
    }

    /// `Random(n)`: 0 ≤ result < n; 0 for n ≤ 0.
    pub fn below(&mut self, n: i32) -> i32 {
        let r = self.next() as u64;
        if n <= 0 {
            0
        } else {
            ((r * n as u64) >> 32) as i32
        }
    }

    /// `Random`: 0 ≤ result < 1.
    pub fn unit(&mut self) -> f32 {
        (self.next() as f64 / 4_294_967_296.0) as f32
    }
}

/// §3.1 `AIDens`, `AIDensRel` and the path lines; part 2 keeps them.
pub trait Densities {
    /// `TPathSegment.AIDens[uvg]`.
    fn ai_dens(&self, net: &Network, path: PathId, uvg: u16) -> f32;
    /// `TPathSegment.AIDensRel[uvg]`.
    fn path_rel(&self, path: PathId, uvg: u16) -> f32;
    /// `AIDensRel[uvg]` of the path's line.
    fn line_rel(&self, path: PathId, uvg: u16) -> f32;
    /// §3.8: a vehicle left the line of `from` for the line of `to`.
    fn lane_changed(&mut self, from: PathId, to: PathId, uvg: u16);
}

/// The densities of the paths' rules with nothing counted on them.
#[derive(Debug, Clone, Copy, Default)]
pub struct RuleDensities;

impl Densities for RuleDensities {
    fn ai_dens(&self, net: &Network, path: PathId, uvg: u16) -> f32 {
        net.path(path).map_or(0.0, |p| p.rule.density_of(uvg))
    }

    fn path_rel(&self, _path: PathId, _uvg: u16) -> f32 {
        0.0
    }

    fn line_rel(&self, _path: PathId, _uvg: u16) -> f32 {
        0.0
    }

    fn lane_changed(&mut self, _from: PathId, _to: PathId, _uvg: u16) {}
}

/// §3.11 `CheckIfAIVehTypeFits` (0x71d7f0).
pub fn type_fits(net: &Network, seg: &PathSegment, info: &PathInfo) -> bool {
    if info.vehtype != seg.typ {
        return false;
    }
    if net.ignore_truckflags {
        return true;
    }
    let r = &seg.rule;
    match info.ai_veh_type {
        0 => !r.cars_prohibited,
        1 => !r.cars_prohibited || r.buses_allowed || r.trucks_allowed,
        2 => r.buses_allowed,
        3 => r.trucks_allowed,
        _ => true,
    }
}
