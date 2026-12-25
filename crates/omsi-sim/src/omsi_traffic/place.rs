//! `TPathInfo`: a vehicle's or pedestrian's place on the network (§1.1).

use glam::DVec3;

use super::network::Network;
use super::path::PathId;

/// A vehicle's `IDCode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ActorId(pub u32);

/// `veh_type`: who drives it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Driver {
    Player,
    Timetable,
    Random,
}

/// `absposition`: where the body is in the world; heading in radians clockwise from north.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pose {
    pub pos: DVec3,
    pub heading: f64,
}

impl Pose {
    /// `p` in this body's frame: x to the right, z ahead.
    pub fn local(&self, p: DVec3) -> (f64, f64) {
        let d = p - self.pos;
        let (s, c) = self.heading.sin_cos();
        (d.x * c - d.y * s, d.x * s + d.y * c)
    }
}

/// `pathPos`: x across (from the helper curve's axis, to the right), z along the path.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PathPos {
    pub x: f32,
    pub z: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PathInfo {
    pub id: ActorId,
    pub veh_type: Driver,
    /// Vehicle group index (densities).
    pub uvg: u16,
    pub railroad: bool,
    pub path_pos: PathPos,
    pub path: PathId,
    /// Driving against the path's direction.
    pub reverse: bool,
    /// Heading relative to the path.
    pub hdg: f32,
    pub veloc: f32,
    /// The body's box: left, right, back, front of the reference point.
    pub x_l: f32,
    pub x_r: f32,
    pub z_b: f32,
    pub z_f: f32,
    pub pose: Pose,
    pub blinker: u8,
    /// §1.5: the body overlaps its path's crossing stretch.
    pub on_crossing: bool,
    /// `einsatzfahrzeug`.
    pub emergency: bool,
    /// `martinshorn`.
    pub siren: f32,
    /// `getrieben_von_einsatz`: ≥ 0 while an emergency vehicle behind pushes it on.
    pub pushed: f32,
    /// §3.4: the clock (s) when it was last pushed on; it lapses 2 s later.
    pub pushed_time: f64,
    /// `waitmode`: 1 while the AI holds the vehicle still (§3.5).
    pub waitmode: bool,
    /// §3.3: −1 keep to the left of the lane, 0 middle, 1 right.
    pub einordnen: i8,
    /// §3.7: `nextpathID[5]` and `nextpath[5]`, the choice made at the forks ahead.
    pub forks: [Option<(PathId, i32)>; 5],
    /// `Spurwechsel`: −1 to `next_l`, +1 to `next_r`, 0 none (§3.8).
    pub spurwechsel: i8,
    /// `SpurwechselTime`: the clock (s) when the lane change was asked for.
    pub spurwechsel_time: f64,
    pub spurwechsel_auto: bool,
    pub no_scheduled_spurwechsel: bool,
    /// §3.4: room beside (m), lowered only for user vehicles.
    pub leftfree: f32,
    pub rightfree: f32,
    /// §3.1: −1 left of its lane, +1 right of it, in the body's own frame.
    pub rel_pos_error: i8,
    pub rowdy_factor: f32,
    /// §3.5: braking distance at the present speed plus a second.
    pub normbrakedist: f32,
    /// `drehpunkt`: the pivot along the body's axis.
    pub drehpunkt: f32,
    /// The body's bounding radius (§3.4, crossing paths).
    pub radius: f32,
    /// `vehtype`: the path `typ` it drives on; `ai_veh_type`: 0 car, 1 taxi, 2 bus, 3 truck.
    pub vehtype: u8,
    pub ai_veh_type: u8,
    /// ClassicOMSI's own (`passing`): it stands where a car may go round it.
    pub passable: bool,
    /// ClassicOMSI's own (`passing`): a user's vehicle standing with no signal; a car goes
    /// round it after waiting behind it.
    pub stands: bool,
    /// ClassicOMSI's own (`passing`): the look of a car that is going round a body, which
    /// takes a user's vehicle as wide as it is.
    pub rounding: bool,
}

impl PathInfo {
    /// A body 4 m long and 2 m wide standing on `path` at `z`, heading along it.
    pub fn new(id: ActorId, veh_type: Driver, path: PathId, z: f32) -> PathInfo {
        PathInfo {
            id,
            veh_type,
            uvg: 0,
            railroad: false,
            path_pos: PathPos { x: 0.0, z },
            path,
            reverse: false,
            hdg: 0.0,
            veloc: 0.0,
            x_l: -1.0,
            x_r: 1.0,
            z_b: -2.0,
            z_f: 2.0,
            pose: Pose {
                pos: DVec3::ZERO,
                heading: 0.0,
            },
            blinker: 0,
            on_crossing: false,
            emergency: false,
            siren: 0.0,
            pushed: -1.0,
            pushed_time: 0.0,
            waitmode: false,
            einordnen: 0,
            forks: [None; 5],
            spurwechsel: 0,
            spurwechsel_time: 0.0,
            spurwechsel_auto: false,
            no_scheduled_spurwechsel: false,
            leftfree: 100.0,
            rightfree: 100.0,
            rel_pos_error: 0,
            rowdy_factor: 0.0,
            normbrakedist: 0.0,
            drehpunkt: 0.0,
            radius: 2.3,
            vehtype: 0,
            ai_veh_type: 0,
            passable: false,
            stands: false,
            rounding: false,
        }
    }

    /// Sets `pose` from the place on the path (the body's pose proper is §3.10).
    pub fn place(&mut self, net: &Network) {
        let Some(seg) = net.path(self.path) else {
            return;
        };
        let turn = if self.reverse {
            std::f64::consts::PI
        } else {
            0.0
        };
        self.pose = Pose {
            pos: seg.point_at(self.path_pos.z, self.path_pos.x),
            heading: seg.heading(self.path_pos.z) + turn + self.hdg as f64,
        };
    }

    /// Where the reference point is along its path in the direction it drives.
    pub fn travelled(&self, length: f32) -> f32 {
        if self.reverse {
            length - self.path_pos.z
        } else {
            self.path_pos.z
        }
    }
}

/// The other bodies a look ahead reads through the reservations it meets (§1.6).
pub trait Actors {
    fn info(&self, id: ActorId) -> Option<&PathInfo>;
}

impl Actors for [PathInfo] {
    fn info(&self, id: ActorId) -> Option<&PathInfo> {
        self.iter().find(|i| i.id == id)
    }
}

impl Actors for Vec<PathInfo> {
    fn info(&self, id: ActorId) -> Option<&PathInfo> {
        self.as_slice().info(id)
    }
}

impl Actors for hashbrown::HashMap<ActorId, PathInfo> {
    fn info(&self, id: ActorId) -> Option<&PathInfo> {
        self.get(&id)
    }
}
