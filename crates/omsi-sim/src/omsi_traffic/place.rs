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
