//! A trip's route on the lanes of the network, as far as it needs the network only: how
//! its lanes join, the ways across gaps, where the bus is on it and its stops placed on it.

use super::*;
use crate::ai_traffic::TrafficSim;
use crate::traffic::Network;

/// One-way paths that a route drives the other way - their end lies where the path
/// before it ends, their start where the next one begins - get a lane that way
/// (`Traffic::add_reverse_twins`). OMSI's timetable buses follow their station links
/// and tracks whichever way a path runs: Spandau's line to Kladow and a dozen Novi Sad
/// tracks run over invisible one-way helper streets backwards, and the bus drove them
/// forwards, against its route, and jumped back at their end.
pub fn add_twins(traffic: &mut TrafficSim, steps: &[Step]) {
    let net = &traffic.net;
    let cands: Vec<Option<&Vec<usize>>> = steps
        .iter()
        .map(|st| {
            st.key
                .and_then(|k| net.by_key.get(&k))
                .filter(|c| !c.is_empty())
        })
        .collect();
    let ends = |c: &Vec<usize>| -> Vec<glam::DVec3> {
        c.iter()
            .flat_map(|&l| [net.lanes[l].start(), net.lanes[l].end()])
            .collect()
    };
    let near = |p: glam::DVec3, pts: &[glam::DVec3]| {
        pts.iter()
            .map(|q| (*q - p).truncate().length())
            .fold(f64::MAX, f64::min)
    };
    let mut want = Vec::new();
    for (i, c) in cands.iter().enumerate() {
        // a path that runs both ways has its lanes already
        let Some(c) = c.filter(|c| c.len() == 1) else {
            continue;
        };
        let l = &net.lanes[c[0]];
        let prev = i.checked_sub(1).and_then(|k| cands[k]).map(ends);
        let next = cands.get(i + 1).copied().flatten().map(ends);
        if prev.is_none() && next.is_none() {
            continue;
        }
        let score = |a: glam::DVec3, b: glam::DVec3| {
            prev.as_ref().map(|p| near(a, p)).unwrap_or(0.0)
                + next.as_ref().map(|n| near(b, n)).unwrap_or(0.0)
        };
        let (fwd, bwd) = (score(l.start(), l.end()), score(l.end(), l.start()));
        if bwd + 3.0 < fwd && bwd < 6.0 {
            want.push(c[0]);
        }
    }
    if !want.is_empty() {
        traffic.add_reverse_twins(&want);
    }
}

/// Where a route's lanes do not join and the network has no way between them either,
/// a connector lane across the gap (`Traffic::add_connector`), so that `bridge_gaps`
/// finds a way to drive.
pub fn add_connectors(traffic: &mut TrafficSim, lanes: &[usize]) {
    let net = &traffic.net;
    let holes: Vec<(usize, usize)> = lanes
        .windows(2)
        .filter(|w| !joins(net, w[0], w[1]))
        .filter(|w| {
            let gap = (net.lanes[w[1]].start() - net.lanes[w[0]].end())
                .truncate()
                .length();
            way_between(net, w[0], w[1], (gap * 2.5 + 60.0) as f32).is_none()
        })
        .map(|w| (w[0], w[1]))
        .collect();
    for (a, b) in holes {
        traffic.add_connector(a, b);
    }
}

/// Consecutive route lanes that a vehicle can drive from one into the other: linked, a lane
/// change beside it, or starting (almost) where the first ends.
pub fn joins(net: &Network, a: usize, b: usize) -> bool {
    net.lanes[a].next.contains(&b)
        || net.parallel(a, b)
        || (net.lanes[b].start() - net.lanes[a].end())
            .truncate()
            .length()
            < 2.0
}

/// A station link often runs on past its station: the path search that made it went a
/// few paths beyond the stop - into a turning lane, round a corner - before the next link
/// starts back at the stop on another path (Spandau's links end so in 122 of 505 joins, the
/// extra paths mostly listed with length 0). Driven as listed, the bus turned off, then
/// jumped back and drove on the wrong side or against the traffic. Such a detour is passed
/// over (made `Absent`): where the route does not join, the lane a few steps back that
/// the next one continues from - or the lane a few steps on that continues this one - is
/// where the route really goes.
pub fn skip_detours(net: &Network, slots: &mut [Slot]) {
    const REACH: usize = 8;
    let lane_at = |slots: &[Slot], k: usize| match slots[k] {
        Slot::Lane(l) => Some(l),
        _ => None,
    };
    let mut i = 0;
    while i + 1 < slots.len() {
        let (Some(a), Some(b)) = (lane_at(slots, i), lane_at(slots, i + 1)) else {
            i += 1;
            continue;
        };
        if joins(net, a, b) {
            i += 1;
            continue;
        }
        // back: an earlier lane of the route that `b` continues
        let back = (i.saturating_sub(REACH)..i)
            .rev()
            .find(|&k| lane_at(slots, k).map(|x| joins(net, x, b)).unwrap_or(false));
        // on: a later lane that continues `a`
        let on = (i + 2..(i + 2 + REACH).min(slots.len()))
            .find(|&k| lane_at(slots, k).map(|x| joins(net, a, x)).unwrap_or(false));
        match (back, on) {
            (Some(k), Some(m)) if i - k <= m - i - 1 => slots[k + 1..=i].fill(Slot::Absent),
            (_, Some(m)) => slots[i + 1..m].fill(Slot::Absent),
            (Some(k), None) => slots[k + 1..=i].fill(Slot::Absent),
            (None, None) => {}
        }
        i += 1;
    }
}

/// Where consecutive lanes of a route do not join (a path the timetable file names that
/// the map does not have any more, a junction a mod map edited after its tracks were
/// made), the shortest way between them through the network, when there is one not much
/// longer than the gap: the bus drives it instead of jumping across. Returns the lanes and,
/// for each lane given, its index in them.
pub fn bridge_gaps(net: &Network, lanes: &[usize]) -> (Vec<usize>, Vec<usize>) {
    let mut out: Vec<usize> = Vec::with_capacity(lanes.len());
    let mut index = Vec::with_capacity(lanes.len());
    for (k, &b) in lanes.iter().enumerate() {
        if k > 0 {
            let a = lanes[k - 1];
            if !joins(net, a, b) {
                let gap = (net.lanes[b].start() - net.lanes[a].end())
                    .truncate()
                    .length();
                // `b` is the parallel path of the piece that continues `a` (line 30 after
                // Novostroyki on Chistogorsk steps from path 0 to path 1 of the next piece,
                // 3.75 m to the side): that piece's own path, then a lane change onto `b`,
                // as the route's own lane changes are driven. Stepped across at the joint,
                // the way ahead jumped sideways there, and the bus swerved and stood across
                // the road (#3709).
                if let Some(&n) = net.lanes[a].next.iter().find(|&&n| net.parallel(n, b)) {
                    out.push(n);
                } else if let Some(way) = way_between(net, a, b, (gap * 2.5 + 60.0) as f32) {
                    out.extend(way);
                }
            }
        }
        index.push(out.len());
        out.push(b);
    }
    (out, index)
}

/// The lanes strictly between `a` and `b` on the shortest way from the end of `a` to the
/// start of `b`, if that is at most `max` metres long.
pub(crate) fn way_between(net: &Network, a: usize, b: usize, max: f32) -> Option<Vec<usize>> {
    use std::cmp::Reverse;
    let mut best: HashMap<usize, (f32, usize)> = HashMap::new();
    let mut heap = std::collections::BinaryHeap::new();
    for &n in &net.lanes[a].next {
        heap.push((Reverse(ordered(0.0)), n, a));
    }
    while let Some((Reverse(c), l, from)) = heap.pop() {
        let c = c as f32 / 1000.0;
        if best.contains_key(&l) {
            continue;
        }
        best.insert(l, (c, from));
        if l == b {
            let mut way = Vec::new();
            let mut at = from;
            while at != a {
                way.push(at);
                at = best.get(&at)?.1;
            }
            way.reverse();
            return Some(way);
        }
        let c2 = c + net.lanes[l].length();
        if c2 > max {
            continue;
        }
        for &n in &net.lanes[l].next {
            if !best.contains_key(&n) {
                heap.push((Reverse(ordered(c2)), n, l));
            }
        }
    }
    None
}

/// A distance in millimetres, for ordering.
pub(crate) fn ordered(m: f32) -> u64 {
    (m.max(0.0) * 1000.0) as u64
}
