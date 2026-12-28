//! `TPathSegment`, `TPathGroup` and their records (§1.1).

use glam::{DVec2, DVec3};
use omsi_geometry::SplineCurve;

use super::place::ActorId;
use super::rules::PathRule;

/// §1.7: the path types.
pub const TYP_ROAD: u8 = 0;
pub const TYP_FOOT: u8 = 1;
pub const TYP_RAIL: u8 = 2;

/// `TPathID = (kachel, path)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PathId {
    pub tile: u32,
    pub path: u32,
}

/// `TPathGroupID = (kachel, pathgroup)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct GroupId {
    pub tile: u32,
    pub group: u32,
}

/// `TPathLink = (nextpath, nextrev)`: `rev` when the two meet start to start or end to end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PathLink {
    pub path: PathId,
    pub rev: bool,
}

/// `TPathCrossing = (other, parallel)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PathCrossing {
    pub other: PathId,
    pub parallel: bool,
}

/// `TPathReservation = (PathInfo, typ)`, §1.6.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reservation {
    pub actor: ActorId,
    pub typ: u8,
}

/// The light of the path's object a `[use_traffic_light]` names (§1.3); part 4 fills the rest.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LightLink {
    pub index: u32,
    /// `approachdist`: the light is asked for from this far (§1.6).
    pub approach_dist: Option<f32>,
}

/// `TPathGroup.platztest`: 1 for a spline's group, 3 for an object's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupKind {
    Spline,
    Object,
}

/// `TPathBelegung`: a body on one of the group's paths this frame (§1.5).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Occupancy {
    pub actor: ActorId,
    pub path: PathId,
    pub xmin: f32,
    pub xmax: f32,
    pub zmin: f32,
    pub zmax: f32,
}

#[derive(Debug, Clone)]
pub struct PathGroup {
    pub kind: GroupKind,
    pub parent_id: i64,
    /// Its parent is an object with `[surface]`: its people stand on what lies under them.
    pub surfaced: bool,
    pub paths: Vec<PathId>,
    pub occupancy: Vec<Occupancy>,
    pub crossed: bool,
}

#[derive(Debug, Clone)]
pub struct PathSegment {
    pub parent_id: i64,
    pub parent_path: u32,
    pub typ: u8,
    /// Offsets from the helper curve's axis: x to the right, y up (0 for object paths).
    pub offset_x: f32,
    pub offset_y: f32,
    pub width: f32,
    pub length: f32,
    /// 0 forward, 1 against the path, 2 both ways.
    pub reverse: u8,
    pub next: Vec<PathLink>,
    pub previous: Vec<PathLink>,
    pub next_l: Option<PathId>,
    pub next_r: Option<PathId>,
    pub group: GroupId,
    pub group_path: u32,
    pub blinker: i8,
    pub switchdir: i8,
    pub crossingproblem: bool,
    /// §1.5: written each frame from the light; 0 without one.
    pub blockiert: u8,
    pub light: Option<LightLink>,
    /// `anforderung`: set by a look ahead, taken by the light (§1.5, §1.6).
    pub request: bool,
    pub rule: PathRule,
    pub parallel: Vec<PathId>,
    pub crossings: Vec<PathCrossing>,
    pub crossing_min: f32,
    pub crossing_max: f32,
    pub reservations: Vec<Reservation>,
    /// `v_temp_max` (km/h): the speed limit of the signal route last set over it, 0 none (§8.4).
    pub v_temp_max: f32,
    /// §8.3: the signal routes the path is in, each with its index among the route's paths.
    pub routes: Vec<(u32, u32)>,
    /// The track's irregularities (§8.8).
    pub rail_enh: Option<super::bogie::RailEnh>,
    /// The helper spline: the path runs along it at its offsets.
    pub curve: SplineCurve,
}

/// An angle brought into −π..π.
pub fn wrap_pi(a: f64) -> f64 {
    (a + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI
}

impl PathSegment {
    /// Signed curvature of the helper curve (1/m, positive turning right).
    pub fn curvature(&self) -> f64 {
        if self.curve.radius == 0.0 {
            0.0
        } else {
            1.0 / self.curve.radius
        }
    }

    /// World point `z` metres along the path and `x` metres to the right of the helper's axis.
    pub fn point_at(&self, z: f32, x: f32) -> DVec3 {
        self.curve
            .offset_point(z as f64, x as f64, self.offset_y as f64)
    }

    /// World point on the path's own centre line.
    pub fn centre(&self, z: f32) -> DVec3 {
        self.point_at(z, self.offset_x)
    }

    /// Heading of the path at `z`, radians clockwise from north.
    pub fn heading(&self, z: f32) -> f64 {
        self.curve.heading_at(z as f64).to_radians()
    }

    /// Metres along the helper curve of the point nearest to `p` (horizontal), within the path.
    pub fn project(&self, p: DVec2) -> f32 {
        self.project_free(p).clamp(0.0, self.length)
    }

    /// The same, also before the path's start (negative) and beyond its end.
    pub fn project_free(&self, p: DVec2) -> f32 {
        let c = &self.curve;
        let start = c.start.truncate();
        let dir = SplineCurve::dir(c.heading_deg);
        let z = if c.radius == 0.0 {
            (p - start).dot(dir)
        } else {
            let r = c.radius.abs();
            let turn = c.radius.signum();
            let right = DVec2::new(dir.y, -dir.x);
            let centre = start + right * r * turn;
            let (a, b) = (start - centre, p - centre);
            let ang = (a.x * b.y - a.y * b.x).atan2(a.dot(b));
            -turn * ang * r
        };
        z as f32
    }

    /// §1.6 `GetCrossing(other, onlynotparallel = false)`.
    pub fn crosses(&self, other: PathId) -> bool {
        self.crossings.iter().any(|c| c.other == other)
    }

    /// The links a body leaves the path by, driving with (`reverse` false) or against it.
    pub fn links_ahead(&self, reverse: bool) -> &[PathLink] {
        if reverse { &self.previous } else { &self.next }
    }
}
