//! AI traffic as Omsi.exe runs it (docs/OMSI_TRAFFIC.md): the path network, its crossings
//! and the reservations of the look ahead. Independent of `ai_traffic` and `traffic`.

mod crossing;
mod network;
mod path;
mod place;
mod rules;

#[cfg(test)]
mod network_tests;

pub use crossing::{CrossingSpan, calc_crossing};
pub use network::{Network, ObjectPathSpec, SplinePathSpec, Tile, object_specs, spline_specs};
pub use path::{
    GroupId, GroupKind, LightLink, Occupancy, PathCrossing, PathGroup, PathId, PathLink,
    PathSegment, Reservation, TYP_FOOT, TYP_RAIL, TYP_ROAD, wrap_pi,
};
pub use place::{ActorId, Actors, Driver, PathInfo, PathPos, Pose};
pub use rules::PathRule;
