//! Emergency vehicles on an active drive, and the traffic making way for them.
//!
//! A vehicle is on an active drive while its script sets `TrafficPriority` above a half
//! (Omsi.exe reads it so every tick, 0x7d531b) and it is no timetable vehicle - a timetable
//! bus's scripts use the variable for something else. The player's vehicle and a LAN
//! player's are emergency vehicles by the same variable of theirs.
//!
//! Omsi.exe has the cars in front of one drive on as if they had priority themselves,
//! through red lights and over the limit; nobody pulls over. Here the drivers do what the
//! road traffic rules ask of them instead:
//! - only the vehicles on the emergency vehicle's actual way ahead react - its lane and the
//!   parallel lanes of the same carriageway, within `horizon` of its front - not a road that
//!   only runs nearby; a car is let go once the emergency vehicle has passed it;
//! - they make way (`emergency_way`, through the one owner of sideways moves, `lateral`): on a
//!   road of several lanes the innermost lane moves inward and the others outward, which
//!   opens a corridor between the innermost lane and the one beside it; on a road of one lane
//!   the car moves to the kerb, within its lane. The whole move is checked first (bodies,
//!   people, scenery); the car rolls at walking pace while it moves over and then waits. A
//!   car in a junction or on a ring drives on and clears the way;
//! - the emergency vehicle takes the corridor once the bodies have made room (`corridor`),
//!   and goes round a car standing aside for it on a road of one lane over the other half of
//!   the road, waiting for the oncoming traffic like anybody else (`planning::plan_pass`);
//! - a junction it comes to (within `RESERVE_REACH`, or one it is in) is kept for it: the
//!   lanes of the junction's object and those crossing them (`Reservation`). Whoever has
//!   not claimed a way through it yet waits at the entry - but for the vehicles ahead of it
//!   on its way, which lead it through (and cross with it), and the traffic on a ring. It
//!   may cross against a red light on the movement kept for it, at `CRAWL` at most; it still
//!   waits for whoever is in the junction already or has decided to go, for people on the
//!   crossing and for room on its exit, however long that takes. The junction is kept until
//!   its rear (its last section's) is out, or until it turns away, goes or the network
//!   changes.
//! - its speed: the limit times `EMERGENCY_LIMIT_FACTOR`, at most `EMERGENCY_LIMIT_PLUS`
//!   km/h over it, within its own top speed (`AiState::priority_drive`).
//!
//! Everything is worked out once at the start of a step from where everybody stands then
//! (`emergency_begin_step`), so neither the order the cars plan in nor the frame rate
//! changes who makes way.

use super::*;

/// The cars ahead react within the emergency vehicle's speed times this many seconds ...
pub const HORIZON_TIME: f32 = 6.0;
/// ... plus this many metres, ...
pub const HORIZON_EXTRA: f32 = 20.0;
/// ... at least and at most this far from its front (m).
pub const HORIZON_MIN: f32 = 30.0;
pub const HORIZON_MAX: f32 = 100.0;
/// A car moving over for an emergency vehicle rolls at this speed at most (m/s).
pub const WALK: f32 = 1.0;

/// Is car `c` an emergency vehicle on an active drive (see the module)?
pub fn active(c: &AiCar) -> bool {
    !c.is_bus() && c.vehicle.var("TrafficPriority").is_some_and(|v| v > 0.5)
}

/// How far ahead of an emergency vehicle at `speed` m/s the cars react (m from its front).
pub fn horizon(speed: f32) -> f32 {
    (speed.max(0.0) * HORIZON_TIME + HORIZON_EXTRA).clamp(HORIZON_MIN, HORIZON_MAX)
}

/// An emergency vehicle on an active drive as this step sees it.
#[derive(Debug, Clone)]
pub struct Siren {
    pub id: u64,
    /// Its index among the cars (None: the player's vehicle or a LAN player's).
    pub car: Option<usize>,
    /// Its way ahead: (lane, from its front to the lane's start - negative for the lane it
    /// is on). The player's covers every branch it may take.
    pub way: Vec<(usize, f32)>,
    pub speed: f32,
    pub stopped: f32,
    /// The AI drives it (the player's vehicle and a LAN player's stand where their drivers
    /// stop them: for a light, at a stop).
    pub ai: bool,
    /// Where across its lane it will be (m, + right), and the corridor it can take there.
    pub lateral: f32,
    pub corridor: Option<f32>,
    pub half_width: f32,
    /// From its front to its rear, the last section's included (m).
    pub length: f32,
    pub pos: DVec3,
    /// How far its body reaches behind its origin (m), and its odometer (the player's: 0).
    pub tail: f32,
    pub odometer: f32,
}

impl Siren {}

/// What a car is asked this step: to make way for siren `from`, whose front is `gap` m
/// behind its rear (negative alongside). `side`: 0 on the siren's own way, -1 / 1 on the
/// lanes to its left / right; `adjacent`: right beside it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Request {
    pub from: u64,
    pub gap: f32,
    pub side: i8,
    pub adjacent: bool,
}

/// A junction kept for an emergency vehicle (see the module).
#[derive(Debug, Clone)]
pub struct Reservation {
    pub owner: u64,
    pub object: ((i32, i32), i64),
    /// The lanes kept (sorted): the object's, and those crossing them.
    pub group: Vec<usize>,
    /// The owner's way through it.
    pub movement: Vec<usize>,
    /// It crosses against a stop aspect: at `CRAWL` until the reservation ends.
    pub crawl: bool,
    /// Its body has been on the lanes kept, and since where it is off them (odometer, or for
    /// the player's vehicle where it stood).
    pub entered: bool,
    pub left_at: Option<f32>,
    pub left_pos: Option<DVec3>,
    /// The vehicles ahead of it on its way, which lead it through (ids).
    pub leaders: Vec<u64>,
}

#[derive(Debug, Default)]
pub struct Emergency {
    /// This step's emergency vehicles, by id.
    pub sirens: Vec<Siren>,
    /// Who makes way for whom this step (by car id).
    pub requests: HashMap<u64, Request>,
    pub reservations: Vec<Reservation>,
    /// The emergency vehicles that cross against a stop aspect this step (ids).
    pub ran_red: Vec<u64>,
    /// (car, siren): let go because the siren stood behind it (`STUCK_RELEASE`), until the
    /// siren has passed it.
    released: Vec<(u64, u64)>,
    /// The lanes of each junction object, for `lanes_generation` `generation`.
    objects: HashMap<((i32, i32), i64), Vec<usize>>,
    generation: u64,
}

impl Emergency {
    pub fn siren(&self, id: u64) -> Option<&Siren> {
        self.sirens
            .binary_search_by_key(&id, |s| s.id)
            .ok()
            .map(|k| &self.sirens[k])
    }
}

impl TrafficSim {}
