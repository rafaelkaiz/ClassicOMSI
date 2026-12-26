//! The way at forks and lane changes (§3.7, §3.8).

use super::look::LookAhead;
use super::network::Network;
use super::path::{PathId, PathLink, PathSegment, TYP_RAIL};
use super::place::{Driver, PathInfo};
use super::vehicle::{DelphiRandom, Densities, type_fits};

/// §3.7: a walk sees this many forks; the next one is the end of the network for it.
pub const MAX_FORKS: u8 = 5;
/// §3.8: seconds between two lane changes of the vehicle's own choosing.
pub const CHANGE_EVERY: f64 = 30.0;
/// §3.8: seconds between asking for a lane change and making it.
pub const CHANGE_WAIT: f64 = 1.0;
/// §3.8: the target lane has to go on this far for the decision (m).
pub const CHANGE_ROOM: f32 = 20.0;
/// §3.8: waiting to change, the vehicle stops this far before the target lane ends (m).
pub const CHANGE_STOP: f32 = 5.0;

/// The paths a timetable vehicle follows (part 5 makes it): `entries[entry]` is the path
/// it is on.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TrackList {
    pub entries: Vec<PathId>,
    pub entry: usize,
}

impl TrackList {
    pub fn next(&self) -> Option<PathId> {
        self.entries.get(self.entry + 1).copied()
    }
}

/// §3.7 `SwitchPath` (0x71ef1c): which of `links` the body takes at the end of `from`.
/// `counter` is the fork counter of this walk; the choice is kept in `forks`. For a
/// timetable vehicle `track_entry` is where the walk is on its track list and moves on.
#[allow(clippy::too_many_arguments)]
pub fn switch_path(
    net: &Network,
    dens: &impl Densities,
    rng: &mut DelphiRandom,
    me: &PathInfo,
    from: PathId,
    links: &[PathLink],
    forks: &mut [Option<(PathId, i32)>; 5],
    counter: &mut u8,
    track: Option<(&TrackList, &mut usize)>,
) -> Option<usize> {
    if links.len() <= 1 {
        if let (Some(link), Some((list, entry))) = (links.first(), track) {
            if list.entries.get(*entry + 1) == Some(&link.path) {
                *entry += 1;
            }
        }
        return (!links.is_empty()).then_some(0);
    }
    if *counter >= MAX_FORKS {
        return None;
    }
    let k = *counter as usize;
    *counter += 1;
    if let Some((path, idx)) = forks[k] {
        if path == from && idx >= 0 && (idx as usize) < links.len() && me.veh_type != Driver::Player
        {
            if let Some((list, entry)) = track {
                if list.entries.get(*entry + 1) == Some(&links[idx as usize].path) {
                    *entry += 1;
                }
            }
            return Some(idx as usize);
        }
    }
    let seg_of = |l: &PathLink| net.path(l.path);
    let choice: Option<usize> = match me.veh_type {
        Driver::Player => {
            let wanted = me.blinker.max(1) as i8;
            links
                .iter()
                .position(|l| seg_of(l).is_some_and(|s| s.blinker.max(1) == wanted))
                .or_else(|| {
                    links
                        .iter()
                        .position(|l| seg_of(l).is_some_and(|s| s.blinker == 0))
                })
        }
        Driver::Timetable => track.and_then(|(list, entry)| {
            let want = list.entries.get(*entry + 1)?;
            let i = links.iter().position(|l| l.path == *want)?;
            *entry += 1;
            Some(i)
        }),
        Driver::Random => {
            let mut best: Option<(usize, f32)> = None;
            for (i, l) in links.iter().enumerate() {
                let Some(s) = seg_of(l) else { continue };
                if dens.ai_dens(net, l.path, me.uvg) <= 0.0 || !type_fits(net, s, me) {
                    continue;
                }
                let rel = dens.line_rel(l.path, me.uvg);
                if best.is_none_or(|(_, b)| rel < b) {
                    best = Some((i, rel));
                }
            }
            // (`Random(High(links))`, 0x71f7d3: never the last link)
            Some(best.map_or_else(|| rng.below(links.len() as i32 - 1) as usize, |(i, _)| i))
        }
    };
    forks[k] = Some((from, choice.map_or(-1, |i| i as i32)));
    choice
}

/// §8.2 (0x71f019, 0x71f9fb): under `realrail` the move takes the link a switch is set to,
/// a random one if it is set to none.
fn switch_link(net: &Network, rng: &mut DelphiRandom, links: &[PathLink]) -> Option<usize> {
    if !net.rail.realrail || links.len() <= 1 {
        return None;
    }
    let sw = net.switch_at(links[0].path)?;
    let pos = net.rail.switches[sw].pos.round() as i32;
    let set_to = |l: &PathLink| net.path(l.path).is_some_and(|s| s.switchdir as i32 == pos);
    Some(
        links
            .iter()
            .position(set_to)
            .unwrap_or_else(|| rng.below(links.len() as i32) as usize),
    )
}

/// §2.5 `CheckPath` (0x7207c8), the real move: onto the next paths while the reference
/// point is past the end of its path. The lateral place is kept against the lane's
/// middle, mirrored where the link turns the direction round, and the target `soll_x` is
/// moved by the difference of the two lanes' offsets (0x720708..0x72076c). False when it ran off the network; `info` is then
/// left on its last path.
pub fn check_path(
    net: &Network,
    dens: &impl Densities,
    rng: &mut DelphiRandom,
    info: &mut PathInfo,
    track: &mut Option<TrackList>,
    mut soll_x: Option<&mut f32>,
) -> bool {
    for _ in 0..16 {
        let Some(seg) = net.path(info.path) else {
            return true;
        };
        let z = info.path_pos.z;
        let forward = if z > seg.length && !info.reverse {
            true
        } else if z < 0.0 && info.reverse {
            false
        } else {
            return true;
        };
        let links = seg.links_ahead(!forward);
        let mut entry = track.as_ref().map_or(0, |t| t.entry);
        let choice = if let Some(i) = switch_link(net, rng, links) {
            if track.as_ref().and_then(|t| t.entries.get(entry + 1)) == Some(&links[i].path) {
                entry += 1;
            }
            Some(i)
        } else {
            let mut counter = 0;
            let mut forks = info.forks;
            let list = track.as_ref().map(|t| (t, &mut entry));
            let path = info.path;
            let c = switch_path(
                net,
                dens,
                rng,
                info,
                path,
                links,
                &mut forks,
                &mut counter,
                list,
            );
            info.forks = forks;
            c
        };
        if let Some(t) = track {
            t.entry = entry;
        }
        let next = choice
            .and_then(|i| links.get(i).copied())
            .and_then(|link| Some((link, net.path(link.path)?)));
        let Some((link, next)) = next else {
            return false;
        };
        let over = if forward { z - seg.length } else { -z };
        let reverse = info.reverse != link.rev;
        info.path_pos.z = if reverse { next.length - over } else { over };
        let side = if link.rev { -1.0 } else { 1.0 };
        info.path_pos.x = (info.path_pos.x - seg.offset_x) * side + next.offset_x;
        if let Some(x) = soll_x.as_deref_mut() {
            *x += next.offset_x - seg.offset_x;
        }
        info.reverse = reverse;
        info.path = link.path;
    }
    true
}

/// The lane to the body's left (`left`) or right on `seg`, as it drives it.
pub fn neighbour(seg: &PathSegment, reverse: bool, left: bool) -> Option<PathId> {
    if left != reverse {
        seg.next_l
    } else {
        seg.next_r
    }
}

/// §3.8 block H: whether the lane beside `seg` on that side is one the vehicle could use.
pub fn usable_neighbour(
    net: &Network,
    dens: &impl Densities,
    me: &PathInfo,
    seg: &PathSegment,
    reverse: bool,
    left: bool,
) -> bool {
    neighbour(seg, reverse, left).is_some_and(|id| {
        net.path(id)
            .is_some_and(|n| type_fits(net, n, me) && dens.ai_dens(net, id, me.uvg) > 0.0)
    })
}

/// What the walk found for the lane change blocks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LaneRoom {
    /// `distL`, `distR`: from the front to where the lane on that side ends (m).
    pub dist_l: f32,
    pub dist_r: f32,
    /// Nothing is beside the vehicle (§3.4).
    pub nothing_beside: bool,
}

/// §3.8 block X (0x71b083): random traffic on a lane that is not for it must leave.
pub fn must_leave(net: &Network, dens: &impl Densities, me: &PathInfo) -> bool {
    me.veh_type == Driver::Random
        && me.spurwechsel == 0
        && net.path(me.path).is_some_and(|seg| {
            dens.ai_dens(net, me.path, me.uvg) <= 0.0 || !type_fits(net, seg, me)
        })
}

/// §3.8 block Y (0x71b1a3..0x71b5ae): asks for a lane change by the density rule.
pub fn decide_change(
    net: &Network,
    dens: &impl Densities,
    me: &mut PathInfo,
    room: &LaneRoom,
    must_leave: bool,
    now: f64,
) {
    if me.railroad || net.path(me.path).is_none_or(|s| s.typ == TYP_RAIL) {
        return;
    }
    let wants = must_leave
        || (me.spurwechsel_auto && me.spurwechsel == 0 && now - me.spurwechsel_time > CHANGE_EVERY);
    if !wants || !(room.dist_l > CHANGE_ROOM || room.dist_r > CHANGE_ROOM) {
        return;
    }
    let seg = net.path(me.path).unwrap();
    let d = dens.line_rel(me.path, me.uvg);
    let r = dens.path_rel(me.path, me.uvg);
    let side = |left: bool, dist: f32| match neighbour(seg, me.reverse, left) {
        None => (1000.0, 1000.0),
        Some(_) if dist <= CHANGE_ROOM => (2.0 * d, 2.0 * r),
        Some(n) => (dens.line_rel(n, me.uvg), dens.path_rel(n, me.uvg)),
    };
    let (dl, rl) = side(true, room.dist_l);
    let (dr, rr) = side(false, room.dist_r);
    let ask = if dl < dr {
        ((dl < d / 2.0 && rl < r) || must_leave).then_some(-1)
    } else {
        ((dr < d / 2.0 && rr < r) || must_leave).then_some(1)
    };
    if let Some(side) = ask {
        me.spurwechsel = side;
        me.spurwechsel_time = now;
    }
}

/// §3.8 block AA (0x71b8a0..0x71be38): waits, or switches to the neighbouring lane. True
/// when the vehicle changed path.
pub fn execute_change(
    net: &Network,
    dens: &mut impl Densities,
    me: &mut PathInfo,
    room: &LaneRoom,
    now: f64,
    out: &mut LookAhead,
) -> bool {
    let left = match me.spurwechsel {
        -1 => true,
        1 => false,
        _ => return false,
    };
    let dist = if left { room.dist_l } else { room.dist_r };
    if dist <= 1.0 {
        return false;
    }
    if now - me.spurwechsel_time < CHANGE_WAIT || !room.nothing_beside {
        out.lower_all(dist - CHANGE_STOP);
        return false;
    }
    let Some(to) = net
        .path(me.path)
        .and_then(|seg| neighbour(seg, me.reverse, left))
    else {
        return false;
    };
    dens.lane_changed(me.path, to, me.uvg);
    me.path = to;
    me.spurwechsel = 0;
    true
}

/// §3.8 block W (0x71ac91..0x71b013): a timetable vehicle steps to the neighbouring lane
/// where its track list does. True when it changed path.
pub fn scheduled_change(net: &Network, me: &mut PathInfo, track: &mut TrackList) -> bool {
    if me.veh_type != Driver::Timetable || me.railroad || me.no_scheduled_spurwechsel {
        return false;
    }
    let (Some(seg), Some(next)) = (net.path(me.path), track.next()) else {
        return false;
    };
    if seg.next_l != Some(next) && seg.next_r != Some(next) {
        return false;
    }
    me.path = next;
    track.entry += 1;
    true
}
