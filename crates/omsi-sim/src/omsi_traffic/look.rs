//! `TTrafficPathManager.GetStreetConditions` (0x716a4c, §1.6): the walk over the paths
//! ahead, closed paths, and the crossing reservations. Speeds, bodies ahead and lane
//! changes (§3) hook in through [`LookHooks`].

use super::network::Network;
use super::path::{GroupKind, PathId, PathLink, PathSegment, TYP_FOOT, TYP_RAIL, TYP_ROAD};
use super::place::{Actors, Driver, PathInfo};

/// §1.6: a body stops this far before a crossing stretch (0x71c448).
pub const STOP_BEFORE: f32 = 2.0;
/// §1.6: the reservation reach, seconds of the present speed (0x71c684).
pub const REACH_SECONDS: f32 = 5.0;
/// §1.6: the least reservation reach (0x71c688).
pub const REACH_METRES: f32 = 50.0;
/// A walk over paths of no length stops here.
const MAX_STEPS: usize = 4096;

/// §1.6 throttle (0x7169c8): random traffic looks ahead on every eighth frame, by its ID.
pub fn due_this_frame(info: &PathInfo, frame: u32) -> bool {
    info.veh_type != Driver::Random || info.id.0 & 7 == frame & 7
}

/// The arguments of `GetStreetConditions` this part uses.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LookRequest {
    pub max_dist: f32,
    /// `reservepaths`: make the reservations, not only the list of held paths.
    pub reserve_paths: bool,
    /// `ped`: a pedestrian looks.
    pub ped: bool,
}

/// Why the free distance ends where it does (`kolltype`, as far as §1.6 sets it).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Koll {
    Free,
    /// A closed path (a light).
    Closed(PathId),
    /// Giving way before a crossing stretch.
    Crossing(PathId),
}

/// What the look ahead hands back; part 3 adds the targets.
#[derive(Debug, Clone, PartialEq)]
pub struct LookAhead {
    /// From the body's front to the next reason to stop (m); `max_dist` when none.
    pub freedist: f32,
    pub koll: Koll,
    /// The body drove through a closed path as an emergency vehicle: `martinshorn` = 1.
    pub siren: bool,
    /// The paths walked, the current one first.
    pub steps: Vec<PathStep>,
}

/// One path of the walk.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PathStep {
    pub id: PathId,
    /// The body will drive it against its direction.
    pub reverse: bool,
    /// From the body's front to the path's near end (m); negative on the current path.
    pub d: f32,
    pub length: f32,
    /// The current path.
    pub first: bool,
}

/// What part 3 adds to the walk.
pub trait LookHooks {
    /// §3.7 `SwitchPath` on the copy: which of `links` the body takes at the end of `from`.
    fn choose_link(
        &mut self,
        _net: &Network,
        _me: &PathInfo,
        _from: &PathStep,
        links: &[PathLink],
    ) -> Option<usize> {
        (!links.is_empty()).then_some(0)
    }

    /// Called for every path of the walk after its closed-path and crossing checks
    /// (blocks O, P, T of §3); `out.freedist` may be lowered.
    fn on_path(&mut self, _net: &Network, _me: &PathInfo, _step: &PathStep, _out: &mut LookAhead) {}
}

/// Takes the first link at every fork and adds nothing.
pub struct NoHooks;

impl LookHooks for NoHooks {}

/// §1.6: releases the body's reservations, walks the paths ahead of it up to
/// `req.max_dist` and makes the reservations again. `me` is read as it stands; the caller
/// writes the result back (free distance, siren).
pub fn street_conditions(
    net: &mut Network,
    actors: &(impl Actors + ?Sized),
    me: &PathInfo,
    req: &LookRequest,
    hooks: &mut impl LookHooks,
) -> LookAhead {
    net.release(me.id);
    let mut out = LookAhead {
        freedist: req.max_dist,
        koll: Koll::Free,
        siren: false,
        steps: Vec::new(),
    };
    let Some(seg) = net.path(me.path) else {
        return out;
    };
    let mut step = PathStep {
        id: me.path,
        reverse: me.reverse,
        d: -(me.travelled(seg.length) + me.z_f),
        length: seg.length,
        first: true,
    };
    while out.steps.len() < MAX_STEPS {
        out.steps.push(step);
        if closed_path(net, me, &step, &mut out)
            || crossing_block(net, actors, me, req, &step, &mut out)
        {
            break;
        }
        hooks.on_path(net, me, &step, &mut out);
        if step.d + step.length >= req.max_dist {
            break;
        }
        let seg = net.path(step.id).unwrap();
        let links = seg.links_ahead(step.reverse);
        let Some(link) = hooks
            .choose_link(net, me, &step, links)
            .and_then(|i| links.get(i).copied())
        else {
            break;
        };
        let Some(next) = net.path(link.path) else {
            break;
        };
        step = PathStep {
            id: link.path,
            reverse: step.reverse != link.rev,
            d: step.d + step.length,
            length: next.length,
            first: false,
        };
    }
    out
}

/// §1.6 lights (0x717619, 0x717a85): a closed path ends the walk at its near end, unless an
/// emergency vehicle drives through. Also asks for the path's light.
fn closed_path(net: &mut Network, me: &PathInfo, step: &PathStep, out: &mut LookAhead) -> bool {
    let seg = net.path_mut(step.id).unwrap();
    let asks = seg
        .light
        .and_then(|l| l.approach_dist)
        .is_some_and(|a| step.d < a);
    if asks || seg.typ == TYP_RAIL {
        seg.request = true;
    }
    let closed = seg.blockiert == 2
        || (matches!(seg.blockiert, 1 | 3 | 4) && (step.d > 0.0 || me.veh_type == Driver::Player));
    if !closed {
        return false;
    }
    if me.emergency || me.pushed >= 0.0 {
        out.siren = true;
        return false;
    }
    if step.d < out.freedist {
        out.freedist = step.d;
        out.koll = Koll::Closed(step.id);
    }
    true
}

/// §1.6: does the body on `s` go before whoever holds the crossing path `p`? `rank`: 2 when
/// an emergency vehicle reserved `p`, 1 when one pushed on by it did (0x71823b..0x718375).
pub(super) fn right_of_way(
    me: &PathInfo,
    s: &PathSegment,
    p: &PathSegment,
    rank: u8,
    lht: bool,
) -> bool {
    if me.emergency {
        return true;
    }
    if me.pushed >= 0.0 && rank != 2 {
        return true;
    }
    if rank == 0 && s.rule.priority > p.rule.priority {
        return true;
    }
    let across = if lht { 3 } else { 2 };
    s.blinker <= 1 && p.blinker == across && !(p.typ == TYP_RAIL && s.typ == TYP_ROAD)
}

/// §1.6 block N (0x717d94..0x7186cd): the crossing check and the reservation of one path
/// of the walk. True when the body gives way there, which ends the walk.
fn crossing_block(
    net: &mut Network,
    actors: &(impl Actors + ?Sized),
    me: &PathInfo,
    req: &LookRequest,
    step: &PathStep,
    out: &mut LookAhead,
) -> bool {
    let s = net.path(step.id).unwrap();
    let entry = if step.reverse {
        (s.length - s.crossing_max + STOP_BEFORE).min(s.length)
    } else {
        (s.crossing_min - STOP_BEFORE).max(0.0)
    };
    let reach = (REACH_SECONDS * me.veloc).max(REACH_METRES);
    let mut near = reach > step.d + entry;
    if step.first && near {
        near = if me.reverse {
            me.path_pos.z - me.z_f >= s.crossing_min
        } else {
            me.path_pos.z + me.z_b <= s.crossing_max
        };
    }
    let group = net.group(s.group).unwrap();
    let mut check = near && group.kind == GroupKind::Object;
    let mut pass = true;
    if check {
        for &pid in &group.paths {
            let Some(p) = net.path(pid) else { continue };
            if !s.crosses(pid) || (req.ped && p.typ == TYP_FOOT) {
                continue;
            }
            let (mut counted, mut taken, mut rank) = (false, false, 0u8);
            for r in &p.reservations {
                let Some(other) = actors.info(r.actor) else {
                    continue;
                };
                if !s.crossingproblem && !p.crossingproblem {
                    let (_, other_z) = me.pose.local(other.pose.pos);
                    let (my_x, my_z) = other.pose.local(me.pose.pos);
                    if other_z <= 0.0 || -my_x.abs() > my_z {
                        continue;
                    }
                }
                counted = true;
                if r.typ == 2 {
                    taken = true;
                    break;
                }
                if me.veh_type == Driver::Player {
                    if other.emergency {
                        rank = rank.max(2);
                    } else if other.pushed >= 0.0 {
                        rank = rank.max(1);
                    }
                }
            }
            if counted && !right_of_way(me, s, p, rank, net.lht) {
                check = false;
                pass = false;
            }
            if pass && taken {
                pass = false;
            }
        }
    }
    if step.d + entry >= out.freedist {
        return false;
    }
    let on = step.first && me.on_crossing;
    if !on && !pass {
        out.freedist = step.d + entry;
        out.koll = Koll::Crossing(step.id);
        return true;
    }
    if check || near {
        let typ = match (check, on) {
            (true, true) => 2,
            (true, false) => 1,
            (false, _) => 0,
        };
        net.hold(me.id, step.id, req.reserve_paths.then_some(typ));
    }
    false
}
