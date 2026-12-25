//! ClassicOMSI's option "AI cars pass standing buses": not in Omsi.exe, whose AI never
//! goes round anything through another lane (§3.9). Off, nothing here runs.
//!
//! A random car behind a timetable bus standing at its stop, or behind a user's vehicle
//! standing with its hazard lights or its kerb-side indicator on, takes the lane beside for
//! the length of that vehicle; behind a user's vehicle standing with no signal it does so
//! after waiting three seconds, unless that vehicle waits before a light or a junction. The
//! rules are those of the pass ClassicOMSI's earlier traffic had: the way has to reach past
//! the vehicle before a fork, a light or a crossing, the paths' rules must not forbid
//! overtaking, the other lane has to be empty beside the way, and nobody on it may get to
//! the place the car comes back before the car does.

use std::sync::atomic::{AtomicBool, Ordering};

use super::network::Network;
use super::path::{GroupKind, PathId, PathSegment, TYP_ROAD};
use super::place::{ActorId, Actors, Driver, PathInfo};
use glam::DVec2;

pub static AI_PASS: AtomicBool = AtomicBool::new(false);
static LOGGED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Room the passing car needs before the standing vehicle to swing out (m).
const MIN_GAP: f32 = 6.0;
const MAX_GAP: f32 = 40.0;
/// A car that may pass the standing vehicle ahead stops this much sooner behind it (m).
pub const SWING_ROOM: f32 = 12.0;
/// Way left after the standing vehicle to come back (m).
const RETURN_ROOM: f32 = 5.0;
/// The other lane has to be empty this far behind the car and past the place it comes
/// back (m).
const NEAR: f32 = 6.0;
/// The way kept beyond that place (m).
const FAR: f32 = 30.0;
/// A user's vehicle standing without a signal is passed after this wait behind it (s).
const WAIT: f64 = 3.0;
/// What stands this near before a light, a crossing or a fork waits there (m).
const QUEUE: f32 = 25.0;
/// The passing car speeds up at this rate to this speed (m/s², m/s).
const PASS_ACCEL: f32 = 1.2;
const PASS_SPEED: f32 = 8.0;
/// Seconds to spare before somebody on the other lane is there.
const SPARE: f32 = 2.5;
/// The other lane lies this far to the side (m).
const LANE_STEP: std::ops::RangeInclusive<f32> = 2.5..=6.5;
/// Somebody on the other lane who faces the car comes at least this fast (m/s), even one
/// who stands: it may set off.
const ONCOMING: f32 = 10.0;
/// How far beyond the way the other lane is searched for somebody coming (m).
const SIGHT: f32 = 250.0;
/// The room kept to the side of a body while passing it (m).
const CLEAR: f32 = 0.5;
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

/// The look ahead was held by a body standing in the way.
pub fn held(ahead: (&'static str, u32)) -> bool {
    matches!(ahead.0, "body ahead" | "body on another path")
}

/// Where a body is along the way and whether it faces the way's direction: by its path
/// where that is one of the way's, else by its place in the world over one of them.
fn place(net: &Network, legs: &[Leg], b: &PathInfo) -> Option<(f32, bool)> {
    if let Some(l) = legs.iter().find(|l| l.path == b.path) {
        return Some((at(legs, b)?, l.rev == b.reverse));
    }
    let pos = b.pose.pos.truncate();
    let (s, c) = b.pose.heading.sin_cos();
    legs.iter().find_map(|l| {
        let seg = net.path(l.path)?;
        let z = seg.project_free(pos);
        if !(0.0..=seg.length).contains(&z) {
            return None;
        }
        let h = seg.heading(z);
        let off = pos - seg.centre(z).truncate();
        if off.dot(DVec2::new(h.cos(), -h.sin())).abs() > 2.5 {
            return None;
        }
        let with = DVec2::new(h.sin(), h.cos()).dot(DVec2::new(s, c)) > 0.0;
        Some((
            l.start + if l.rev { l.length - z } else { z },
            with != l.rev,
        ))
    })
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
    waited: f64,
) -> Option<Pass> {
    if !AI_PASS.load(Ordering::Relaxed) {
        return None;
    }
    match pass {
        Some(p) => match goes_on(net, actors, me, &p, now) {
            Ok(()) => Some(p),
            Err(why) => {
                log::debug!("omsi pass: {} ends: {why}", me.id.0);
                None
            }
        },
        None if held(ahead) => match begin(net, actors, me, ActorId(ahead.1), now, waited) {
            Ok(p) => {
                log::info!(
                    "omsi pass: {} goes round {} at ({:.0}, {:.0})",
                    me.id.0,
                    ahead.1,
                    me.pose.pos.x,
                    me.pose.pos.y
                );
                Some(p)
            }
            Err(why) => {
                if !why.is_empty() {
                    log::debug!(
                        "omsi pass: {} behind {} at ({:.0}, {:.0}): {why}",
                        me.id.0,
                        ahead.1,
                        me.pose.pos.x,
                        me.pose.pos.y
                    );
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

/// Where the road has a lane of its own direction beside, the car asks for Omsi's lane
/// change (§3.8) to get round the body the look was held by: −1 left, 1 right.
pub fn change_round(
    net: &Network,
    actors: &(impl Actors + ?Sized),
    me: &PathInfo,
    ahead: (&'static str, u32),
    waited: f64,
    tried: i8,
) -> Option<i8> {
    if !AI_PASS.load(Ordering::Relaxed)
        || ahead.0 != "body ahead"
        || me.veh_type != Driver::Random
        || me.railroad
        || me.emergency
        || me.spurwechsel != 0
    {
        return None;
    }
    let b = actors.info(ActorId(ahead.1))?;
    if !may_be_passed(net, b) || (!b.passable && waited < WAIT) {
        return None;
    }
    let seg = net.path(me.path)?;
    let first = if tried == 0 { !net.lht } else { tried > 0 };
    [first, !first].into_iter().find_map(|left| {
        let id = super::lanes::neighbour(seg, me.reverse, left)?;
        (net.path(id)?.typ == TYP_ROAD).then_some(if left { -1 } else { 1 })
    })
}

/// The body the look was held by is one `me` may pass once the other lane is free.
pub fn waits_to_pass(
    net: &Network,
    actors: &(impl Actors + ?Sized),
    me: &PathInfo,
    ahead: (&'static str, u32),
) -> bool {
    AI_PASS.load(Ordering::Relaxed)
        && held(ahead)
        && me.veh_type == Driver::Random
        && !me.railroad
        && !me.emergency
        && actors.info(ActorId(ahead.1)).is_some_and(|b| {
            (b.pose.heading - me.pose.heading).cos() > 0.5 && may_be_passed(net, b)
        })
}

fn goes_on(
    net: &Network,
    actors: &(impl Actors + ?Sized),
    me: &PathInfo,
    p: &Pass,
    now: f64,
) -> Result<(), &'static str> {
    let b = actors.info(p.of).ok_or("the body is gone")?;
    let mine = p.at(me).ok_or("the car left the way")?;
    let (its, _) = place(net, &p.legs, b).ok_or("the body left the way")?;
    if now - p.since > LONGEST {
        return Err("it took too long");
    }
    let behind = mine + me.z_f < its + b.z_b;
    if behind && b.veloc.abs() > 1.0 {
        return Err("the body drives on");
    }
    if mine + me.z_b - (its + b.z_f) < PAST {
        Ok(())
    } else {
        Err("past it")
    }
}

/// How far to the right of `a` the path `b` runs beside it (m): paths of an object, each
/// with a line of its own. `b` runs beside the middle of `a`, parallel to it, and where it
/// also reaches the ends of `a` it keeps its distance.
fn apart(a: &PathSegment, b: &PathSegment) -> Option<f32> {
    let at = |part: f32| {
        let z = a.length * part;
        let p = a.centre(z);
        let zb = b.project_free(p.truncate());
        if !(0.0..=b.length).contains(&zb) {
            return None;
        }
        let h = a.heading(z);
        let to = (b.centre(zb) - p).truncate();
        if to.dot(DVec2::new(h.sin(), h.cos())).abs() > 0.5 || (b.heading(zb) - h).sin().abs() > 0.2
        {
            return None;
        }
        Some(to.dot(DVec2::new(h.cos(), -h.sin())) as f32)
    };
    let mid = at(0.5)?;
    [0.1, 0.9]
        .into_iter()
        .filter_map(at)
        .all(|s| (s - mid).abs() < 0.6)
        .then_some(mid)
}

/// The paths ahead of `me` that have a lane beside them, up to `far` metres ahead of it.
fn way(net: &Network, me: &PathInfo, far: f32) -> (Vec<Leg>, &'static str) {
    let mut legs: Vec<Leg> = Vec::new();
    let mut end = "far enough";
    let (mut path, mut rev, mut start) = (me.path, me.reverse, 0.0);
    let far = far
        + net.path(path).map_or(0.0, |s| {
            if rev {
                s.length - me.path_pos.z
            } else {
                me.path_pos.z
            }
        });
    while start < far && legs.len() < 64 {
        let Some(seg) = net.path(path) else {
            break;
        };
        let Some(group) = net.group(seg.group) else {
            break;
        };
        end = if seg.rule.overtaking_prohib {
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
        let spline = group.kind == GroupKind::Spline;
        let beside = group
            .paths
            .iter()
            .filter(|id| **id != path)
            .filter_map(|id| net.path(*id).map(|s| (*id, s)))
            .filter(|(_, s)| s.typ == TYP_ROAD)
            .find_map(|(id, s)| {
                let step = if spline {
                    s.offset_x - seg.offset_x
                } else {
                    apart(seg, s)?
                };
                LANE_STEP
                    .contains(&(step * side))
                    .then_some((id, seg.offset_x + step))
            });
        let beside = beside.or_else(|| {
            let tile = net.tiles.get(path.tile as usize)?;
            tile.paths.iter().enumerate().find_map(|(i, s)| {
                let id = PathId {
                    tile: path.tile,
                    path: i as u32,
                };
                if s.typ != TYP_ROAD || s.group == seg.group {
                    return None;
                }
                let step = apart(seg, s)?;
                LANE_STEP
                    .contains(&(step * side))
                    .then_some((id, seg.offset_x + step))
            })
        });
        let Some((lane, x)) = beside else {
            end = "no lane beside";
            break;
        };
        legs.push(Leg {
            path,
            lane,
            rev,
            start,
            length: seg.length,
            x,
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

/// `b` stands before a light, a crossing or a fork: it waits there, it is not in the way.
fn waits_there(net: &Network, b: &PathInfo) -> bool {
    let (legs, end) = way(net, b, b.z_f + QUEUE);
    if !matches!(end, "a light" | "a crossing" | "a fork") {
        return false;
    }
    match at(&legs, b) {
        Some(its) => legs.last().map_or(0.0, |l| l.start + l.length) - (its + b.z_f) < QUEUE,
        None => true,
    }
}

fn may_be_passed(net: &Network, b: &PathInfo) -> bool {
    b.passable || (b.stands && !waits_there(net, b))
}

/// Seconds to drive `dist` metres out on the other lane from the speed `v`.
fn pass_time(dist: f32, v: f32) -> f32 {
    let v = v.max(0.0);
    let top = v.max(PASS_SPEED);
    let t_acc = (top - v) / PASS_ACCEL;
    let d_acc = (v + top) / 2.0 * t_acc;
    let drive = if dist <= d_acc {
        ((v * v + 2.0 * PASS_ACCEL * dist.max(0.0)).sqrt() - v) / PASS_ACCEL
    } else {
        t_acc + (dist - d_acc) / top
    };
    drive + if v < 0.5 { 1.0 } else { 0.0 }
}

/// How much further out than the middle of the lane beside the car must drive to clear
/// `body` by `room` (m): the body may stand askew or off the middle of its lane.
fn reach(net: &Network, legs: &[Leg], body: &PathInfo, room: f32) -> Option<f32> {
    let pos = body.pose.pos.truncate();
    let (s, c) = body.pose.heading.sin_cos();
    let (fwd, right) = (DVec2::new(s, c), DVec2::new(c, -s));
    legs.iter().find_map(|l| {
        let seg = net.path(l.path)?;
        let z = seg.project_free(pos);
        if !(0.0..=seg.length).contains(&z) {
            return None;
        }
        let h = seg.heading(z);
        let across = DVec2::new(h.cos(), -h.sin());
        let axis = seg.point_at(z, 0.0).truncate();
        if (pos - axis).dot(across).abs() > 6.0 {
            return None;
        }
        let side = (l.x - seg.offset_x).signum();
        let far = [
            (body.x_l, body.z_b),
            (body.x_l, body.z_f),
            (body.x_r, body.z_b),
            (body.x_r, body.z_f),
        ]
        .into_iter()
        .map(|(x, z)| (pos + right * x as f64 + fwd * z as f64 - axis).dot(across) as f32 * side)
        .fold(f32::MIN, f32::max);
        Some((far + room - l.x * side).max(0.0))
    })
}

fn begin(
    net: &Network,
    actors: &(impl Actors + ?Sized),
    me: &PathInfo,
    of: ActorId,
    now: f64,
    waited: f64,
) -> Result<Pass, &'static str> {
    if me.veh_type != Driver::Random || me.railroad || me.emergency || me.spurwechsel != 0 {
        return Err("");
    }
    let first = actors.info(of).ok_or("")?;
    if !first.passable && !(first.stands && waited >= WAIT) {
        return Err("");
    }
    if !first.passable && waits_there(net, first) {
        return Err("it waits before a light or a junction");
    }
    if net
        .path(me.path)
        .is_some_and(|s| s.next_l.is_some() || s.next_r.is_some())
    {
        return Err("");
    }
    let (mut legs, end) = way(net, me, 400.0);
    let (Some(mine), Some((rear, _))) = (at(&legs, me), place(net, &legs, first)) else {
        return Err(end);
    };
    let (of, b) = front_of_train(net, actors, &legs, me.id, of, first);
    let Some((its, with)) = place(net, &legs, b) else {
        return Err(end);
    };
    if !with {
        return Err("it faces the other way");
    }
    let gap = rear + first.z_b - (mine + me.z_f);
    if !(MIN_GAP..=MAX_GAP).contains(&gap) {
        log::debug!(
            "omsi pass: {} is {gap:.1} m behind {} at {:.1} m/s, waited {waited:.0} s",
            me.id.0,
            first.id.0,
            me.veloc
        );
        return Err(if gap < MIN_GAP {
            "too near to swing out"
        } else {
            ""
        });
    }
    let back = its + b.z_f + PAST + (me.z_f - me.z_b);
    let whole = legs.last().map_or(0.0, |l| l.start + l.length);
    if whole < back + RETURN_ROOM {
        return Err("the way ends too soon");
    }
    let t_need = pass_time(back + RETURN_ROOM - mine, me.veloc) + SPARE;
    let keep = legs
        .iter()
        .position(|l| l.start >= back + FAR)
        .unwrap_or(legs.len());
    legs.truncate(keep);
    let room = (me.x_r - me.x_l) / 2.0 + CLEAR;
    let extra = [first, b]
        .into_iter()
        .filter_map(|body| reach(net, &legs, body, room))
        .fold(0.0f32, f32::max);
    for l in legs.iter_mut() {
        let (Some(seg), Some(lane)) = (net.path(l.path), net.path(l.lane)) else {
            continue;
        };
        if extra > (lane.width / 2.0 - (me.x_r - me.x_l) / 2.0).max(0.0) + 0.3 {
            return Err("no room beside it");
        }
        l.x += (l.x - seg.offset_x).signum() * extra;
    }
    let home = legs
        .iter()
        .rfind(|l| l.start <= back)
        .and_then(|l| {
            let seg = net.path(l.path)?;
            let z = (back - l.start).clamp(0.0, l.length);
            Some(seg.centre(if l.rev { l.length - z } else { z }).truncate())
        })
        .ok_or("")?;
    let half = (me.x_r - me.x_l) / 2.0 + MARGIN;
    let mut others: Vec<(ActorId, Option<(f32, f32)>)> = Vec::new();
    for l in &legs {
        let lane = net.path(l.lane).ok_or("")?;
        let group = net.group(lane.group).ok_or("")?;
        let mine_seg = net.path(l.path).ok_or("")?;
        let same = mine_seg.group == lane.group;
        let lined = same && group.kind == GroupKind::Spline;
        for o in &group.occupancy {
            let along = if lined {
                if !(o.xmax > l.x - half && o.xmin < l.x + half) {
                    continue;
                }
                if l.rev {
                    (l.start + l.length - o.zmax, l.start + l.length - o.zmin)
                } else {
                    (l.start + o.zmin, l.start + o.zmax)
                }
            } else {
                let Some(b) = actors.info(o.actor) else {
                    continue;
                };
                let pos = b.pose.pos.truncate();
                let z = mine_seg.project_free(pos);
                if !(0.0..=mine_seg.length).contains(&z) {
                    continue;
                }
                let h = mine_seg.heading(z);
                let off = (pos - mine_seg.centre(z).truncate()).dot(DVec2::new(h.cos(), -h.sin()));
                if (off as f32 - (l.x - mine_seg.offset_x)).abs() > half + 1.0 {
                    continue;
                }
                let a = l.start + if l.rev { l.length - z } else { z };
                let h = (o.zmax - o.zmin) / 2.0;
                (a - h, a + h)
            };
            others.push((o.actor, Some(along)));
        }
        others.extend(lane.reservations.iter().map(|r| (r.actor, None)));
    }
    let mut open: Vec<(PathId, bool, f32)> = legs
        .last()
        .map(|l| (l.lane, l.rev, 0.0))
        .into_iter()
        .collect();
    let mut walked = 0;
    while let Some((id, rev, far)) = open.pop() {
        walked += 1;
        let Some(lane) = net.path(id) else {
            continue;
        };
        for link in lane.links_ahead(rev) {
            let (Some(p), true) = (net.path(link.path), walked < 48) else {
                continue;
            };
            if let Some(g) = net.group(p.group) {
                others.extend(
                    g.occupancy
                        .iter()
                        .filter(|o| o.path == link.path)
                        .map(|o| (o.actor, None)),
                );
            }
            others.extend(p.reservations.iter().map(|r| (r.actor, None)));
            if far + p.length < SIGHT {
                open.push((link.path, rev != link.rev, far + p.length));
            }
        }
    }
    for (id, along) in others {
        if id == me.id || id == of || id == first.id {
            continue;
        }
        if along.is_some_and(|(lo, hi)| hi > mine + me.z_b - NEAR && lo < back + NEAR) {
            return Err("the lane is taken");
        }
        let Some(o) = actors.info(id) else {
            continue;
        };
        let to = home - o.pose.pos.truncate();
        let d = to.length();
        let (s, c) = o.pose.heading.sin_cos();
        if d > 1.0 && DVec2::new(s, c).dot(to / d) < 0.3 {
            continue;
        }
        if d as f32 / o.veloc.abs().max(ONCOMING) < t_need {
            return Err("somebody comes on the other lane");
        }
    }
    Ok(Pass {
        legs,
        of,
        since: now,
    })
}
