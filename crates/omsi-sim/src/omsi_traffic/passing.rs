//! ClassicOMSI's option "AI cars pass standing buses": not in Omsi.exe, whose AI never
//! goes round anything through another lane (§3.9). Off, nothing here runs.
//!
//! A random car coming up behind a timetable bus that stands at its stop, or behind a
//! player's vehicle that stands with its hazard lights or its kerb-side indicator on, takes
//! the neighbouring lane for the length of that vehicle, if that lane is empty along the way
//! and beyond it and the paths' rules do not forbid overtaking. The way is the splines
//! ahead as far as they go on without a fork, a light or a crossing.

use std::sync::atomic::{AtomicBool, Ordering};

use super::network::Network;
use super::path::{GroupKind, PathId, TYP_ROAD};
use super::place::{ActorId, Actors, Driver, PathInfo};

pub static AI_PASS: AtomicBool = AtomicBool::new(false);
static LOGGED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Room the passing car needs before the standing vehicle to swing out (m).
const MIN_GAP: f32 = 10.0;
const MAX_GAP: f32 = 40.0;
/// A car that may pass the standing vehicle ahead stops this much sooner behind it (m).
pub const SWING_ROOM: f32 = 10.0;
/// Way left after the standing vehicle to come back (m).
const RETURN_ROOM: f32 = 20.0;
/// How far behind the car the other lane has to be empty (m).
const BEHIND: f32 = 15.0;
/// The other lane has to be empty this far past the place the car comes back (m).
const CLEAR: f32 = 80.0;
/// The other lane lies this far to the side (m).
const LANE_STEP: std::ops::RangeInclusive<f32> = 2.5..=4.5;
const MARGIN: f32 = 0.3;
/// The car's rear this far past the vehicle's front ends the pass (m).
const PAST: f32 = 2.0;
const LONGEST: f64 = 60.0;
/// Sections of one vehicle stand this near behind one another (m).
const COUPLED: f32 = 3.0;

/// One path of the way, with the lane beside it.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Leg {
    path: PathId,
    lane: PathId,
    /// The car drives the path against its direction.
    rev: bool,
    /// Where the path begins along the way (m).
    start: f32,
    length: f32,
    /// The lateral place on the path while passing.
    x: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Pass {
    legs: Vec<Leg>,
    pub of: ActorId,
    pub since: f64,
}

impl Pass {
    /// The lateral target on `path`.
    pub fn x(&self, path: PathId) -> Option<f32> {
        self.legs.iter().find(|l| l.path == path).map(|l| l.x)
    }

    /// Where a body's reference point is along the way.
    fn at(&self, b: &PathInfo) -> Option<f32> {
        at(&self.legs, b)
    }
}

fn at(legs: &[Leg], b: &PathInfo) -> Option<f32> {
    let l = legs.iter().find(|l| l.path == b.path)?;
    Some(
        l.start
            + if l.rev {
                l.length - b.path_pos.z
            } else {
                b.path_pos.z
            },
    )
}

/// The pass of this look: the one under way while it holds, else a new one if `ahead`, the
/// body the last look was held by, may be passed now.
pub fn update(
    net: &Network,
    actors: &(impl Actors + ?Sized),
    me: &PathInfo,
    pass: Option<Pass>,
    ahead: (&'static str, u32),
    now: f64,
) -> Option<Pass> {
    if !AI_PASS.load(Ordering::Relaxed) {
        return None;
    }
    match pass {
        Some(p) => goes_on(actors, me, &p, now).then_some(p),
        None if ahead.0 == "body ahead" => match begin(net, actors, me, ActorId(ahead.1), now) {
            Ok(p) => Some(p),
            Err(why) => {
                if !why.is_empty() {
                    let s = now as u64;
                    if LOGGED.swap(s, Ordering::Relaxed) / 5 != s / 5 {
                        log::info!("omsi pass: {} stays behind {}: {why}", me.id.0, ahead.1);
                    }
                }
                None
            }
        },
        None => None,
    }
}

/// The body the look was held by is one `me` may pass once the other lane is free.
pub fn waits_to_pass(
    actors: &(impl Actors + ?Sized),
    me: &PathInfo,
    ahead: (&'static str, u32),
) -> bool {
    AI_PASS.load(Ordering::Relaxed)
        && ahead.0 == "body ahead"
        && me.veh_type == Driver::Random
        && !me.railroad
        && !me.emergency
        && actors.info(ActorId(ahead.1)).is_some_and(|b| b.passable)
}

fn goes_on(actors: &(impl Actors + ?Sized), me: &PathInfo, p: &Pass, now: f64) -> bool {
    let Some(b) = actors.info(p.of) else {
        return false;
    };
    let (Some(mine), Some(its)) = (p.at(me), p.at(b)) else {
        return false;
    };
    if now - p.since > LONGEST {
        return false;
    }
    let behind = mine + me.z_f < its + b.z_b;
    if behind && b.veloc.abs() > 1.0 {
        return false;
    }
    mine + me.z_b - (its + b.z_f) < PAST
}

/// The splines ahead of `me` that have a lane beside them, up to `far` metres of way.
fn way(net: &Network, me: &PathInfo, far: f32) -> (Vec<Leg>, &'static str) {
    let mut legs: Vec<Leg> = Vec::new();
    let mut end = "far enough";
    let (mut path, mut rev, mut start) = (me.path, me.reverse, 0.0);
    while start < far && legs.len() < 64 {
        let Some(seg) = net.path(path) else {
            break;
        };
        let Some(group) = net.group(seg.group) else {
            break;
        };
        end = if group.kind != GroupKind::Spline {
            "the way runs into a junction object"
        } else if seg.rule.overtaking_prohib {
            "the map forbids overtaking"
        } else if seg.light.is_some() {
            "a light"
        } else if !seg.crossings.is_empty() {
            "a crossing"
        } else {
            ""
        };
        if !end.is_empty() {
            break;
        }
        let left = if rev { 1.0 } else { -1.0 };
        let side = if net.lht { -left } else { left };
        let beside = group
            .paths
            .iter()
            .filter(|id| **id != path)
            .filter_map(|id| net.path(*id).map(|s| (*id, s)))
            .find(|(_, s)| {
                s.typ == TYP_ROAD && LANE_STEP.contains(&((s.offset_x - seg.offset_x) * side))
            });
        let Some((lane, other)) = beside else {
            end = "no lane beside";
            break;
        };
        legs.push(Leg {
            path,
            lane,
            rev,
            start,
            length: seg.length,
            x: other.offset_x,
        });
        start += seg.length;
        let links = seg.links_ahead(rev);
        let [link] = links else {
            end = if links.is_empty() {
                "the street ends"
            } else {
                "a fork"
            };
            break;
        };
        if legs.iter().any(|l| l.path == link.path) {
            break;
        }
        rev = rev != link.rev;
        path = link.path;
        end = "far enough";
    }
    (legs, end)
}

/// The front section of the standing train `first` is the rear of: the passable bodies that
/// stand within `COUPLED` ahead of one another on the way.
fn front_of_train<'a>(
    net: &Network,
    actors: &'a (impl Actors + ?Sized),
    legs: &[Leg],
    me: ActorId,
    mut of: ActorId,
    mut b: &'a PathInfo,
) -> (ActorId, &'a PathInfo) {
    for _ in 0..4 {
        let Some(front) = at(legs, b).map(|z| z + b.z_f) else {
            break;
        };
        let next = legs.iter().find_map(|l| {
            let group = net.path(l.path).and_then(|s| net.group(s.group))?;
            group.occupancy.iter().find_map(|o| {
                if o.path != l.path || o.actor == me || o.actor == of {
                    return None;
                }
                let lo = if l.rev {
                    l.start + l.length - o.zmax
                } else {
                    l.start + o.zmin
                };
                let n = actors.info(o.actor)?;
                ((front - 1.0..front + COUPLED).contains(&lo) && n.passable).then_some((o.actor, n))
            })
        });
        let Some((id, n)) = next else {
            break;
        };
        of = id;
        b = n;
    }
    (of, b)
}

fn begin(
    net: &Network,
    actors: &(impl Actors + ?Sized),
    me: &PathInfo,
    of: ActorId,
    now: f64,
) -> Result<Pass, &'static str> {
    if me.veh_type != Driver::Random || me.railroad || me.emergency || me.spurwechsel != 0 {
        return Err("");
    }
    let first = actors.info(of).ok_or("")?;
    if !first.passable {
        return Err("");
    }
    let (mut legs, end) = way(net, me, 400.0);
    let (Some(mine), Some(rear)) = (at(&legs, me), at(&legs, first)) else {
        return Err(end);
    };
    let (of, b) = front_of_train(net, actors, &legs, me.id, of, first);
    let Some(its) = at(&legs, b) else {
        return Err(end);
    };
    if legs.iter().find(|l| l.path == b.path).map(|l| l.rev) != Some(b.reverse) {
        return Err("it faces the other way");
    }
    let gap = rear + first.z_b - (mine + me.z_f);
    if !(MIN_GAP..=MAX_GAP).contains(&gap) {
        return Err(if gap < MIN_GAP {
            "too near to swing out"
        } else {
            ""
        });
    }
    let back = its + b.z_f + PAST + (me.z_f - me.z_b) + RETURN_ROOM;
    let whole = legs.last().map_or(0.0, |l| l.start + l.length);
    if whole < back {
        return Err("the way ends too soon");
    }
    let keep = legs
        .iter()
        .position(|l| l.start >= back + CLEAR)
        .unwrap_or(legs.len());
    legs.truncate(keep);
    let half = (me.x_r - me.x_l) / 2.0 + MARGIN;
    for l in &legs {
        let lane = net.path(l.lane).ok_or("")?;
        let group = net.group(lane.group).ok_or("")?;
        let taken = group.occupancy.iter().any(|o| {
            if o.actor == me.id || o.actor == of || o.xmax <= l.x - half || o.xmin >= l.x + half {
                return false;
            }
            let (lo, hi) = if l.rev {
                (l.start + l.length - o.zmax, l.start + l.length - o.zmin)
            } else {
                (l.start + o.zmin, l.start + o.zmax)
            };
            hi > mine - BEHIND && lo < back + CLEAR
        });
        if taken {
            return Err("the lane is taken");
        }
        if lane.reservations.iter().any(|r| r.actor != me.id) {
            return Err("the lane is reserved");
        }
    }
    let last = legs.last().ok_or("")?;
    let lane = net.path(last.lane).ok_or("")?;
    for link in lane.links_ahead(last.rev) {
        let p = net.path(link.path).ok_or("")?;
        let g = net.group(p.group).ok_or("")?;
        if !p.reservations.is_empty() || g.occupancy.iter().any(|o| o.path == link.path) {
            return Err("somebody comes beyond the way");
        }
    }
    Ok(Pass {
        legs,
        of,
        since: now,
    })
}
