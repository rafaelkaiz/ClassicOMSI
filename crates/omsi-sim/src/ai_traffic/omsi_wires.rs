//! An AI trolleybus's way through the overhead wire's switches (ClassicOMSI's wire, which
//! OMSI 2 does not have). The poles follow the wires, and at a frog they take the way the
//! switch is set to; nothing else sets it for a vehicle with no driver. So the switches
//! ahead are put to the branch the vehicle's paths follow, before its poles arrive.

use crate::omsi_traffic::{Network, Vehicle};
use glam::DVec3;
use omsi_trolley::WireNet;

/// Switches this far from the vehicle (m) are looked at.
const NEAR: f64 = 70.0;
/// Metres between the points of the way laid ahead of the vehicle, and how far it goes.
const STEP: f32 = 3.0;
const AHEAD: f32 = 90.0;
/// A switch set for a vehicle stays so this long (s), against a contact plate.
const HOLD: f32 = 3.0;

/// The points of the vehicle's way ahead: the rest of its path, then the paths of its track
/// list, each driven from the end nearer the last point.
pub fn path_ahead(net: &Network, v: &Vehicle) -> Vec<DVec3> {
    let mut out: Vec<DVec3> = Vec::with_capacity((AHEAD / STEP) as usize + 2);
    let Some(seg) = net.path(v.info.path) else {
        return out;
    };
    let mut done = 0.0;
    let dir = if v.info.reverse { -1.0 } else { 1.0 };
    let mut z = v.info.path_pos.z.clamp(0.0, seg.length);
    while (0.0..=seg.length).contains(&z) && done < AHEAD {
        out.push(seg.centre(z));
        z += dir * STEP;
        done += STEP;
    }
    let rest = v
        .track
        .iter()
        .flat_map(|t| t.entries.iter().skip(t.entry + 1));
    for id in rest {
        if done >= AHEAD {
            break;
        }
        let (Some(seg), Some(last)) = (net.path(*id), out.last().copied()) else {
            break;
        };
        let back = last.distance(seg.centre(seg.length)) < last.distance(seg.centre(0.0));
        let mut along = 0.0;
        while along <= seg.length && done < AHEAD {
            out.push(seg.centre(if back { seg.length - along } else { along }));
            along += STEP;
            done += STEP;
        }
    }
    out
}

/// Puts the wire's switches near the vehicle to the way its paths go; returns how many moved.
pub fn throw_switches(wires: &WireNet, net: &Network, v: &Vehicle, at: DVec3, who: u64) -> usize {
    let mut path: Option<Vec<DVec3>> = None;
    let mut moved = 0;
    for (i, sw) in wires.switches.iter().enumerate() {
        let frog = wires.nodes[sw.node as usize].pos;
        if (frog - at).truncate().length() > NEAR {
            continue;
        }
        let path = path.get_or_insert_with(|| path_ahead(net, v));
        let was = wires.switch_branch(i);
        if wires
            .route_switch(i, path, HOLD, who)
            .is_some_and(|b| b != was)
        {
            moved += 1;
        }
    }
    moved
}
