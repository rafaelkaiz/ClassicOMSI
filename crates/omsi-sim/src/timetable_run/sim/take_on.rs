//! A tour's bus taking its next trip on where it stands: the route from there onto the
//! trip, its stops, its line and destination. omsi-app's `schedule` turns a train round
//! first (that moves its renders); the rest is the timetable's.

use super::*;
use glam::DVec3;

impl ScheduleSim {}

/// How far from the tour's bus the next trip may begin for it to be put there (`TourWay::Hop`):
/// a stand's other side, not another part of the map.
const HOP_REACH: f64 = 60.0;

/// How the tour's bus gets onto its next trip from where it stands (`tour_way`).
pub enum TourWay {
    /// The lanes up to the trip's section (none when it stands on it), and the lane of the
    /// section it joins.
    Drive(Vec<usize>, usize),
    /// No way, but the start of the section's lane `.0` lies within `HOP_REACH`, at `.1`
    /// (London's termini): the bus may be put there where nobody sees it.
    Hop(usize, DVec3),
    /// Neither: the bus is let go.
    Lost,
}

/// How the tour's bus `ci` gets onto the next trip's `section` from where it stands: the
/// section itself when it stands on it, else the shortest way from its lane onto one of the
/// section's first lanes (round a terminal loop), else across a stand (`TourWay::Hop`). The
/// game asks it first, so that it looks for a player who would see the bus jump only when
/// there is a jump: the sight tests cost, and a tour's hand-over has a way almost always.
pub fn tour_way(traffic: &TrafficSim, ci: usize, section: &[usize]) -> TourWay {
    let car = &traffic.cars[ci];
    let (lane0, s0) = (car.state.lane, car.state.s);
    if let Some(r) = tour_entry(section, lane0) {
        return TourWay::Drive(Vec::new(), r);
    }
    let net = &traffic.net;
    let mut best: Option<(f32, Vec<usize>, usize)> = None;
    for t in 0..section.len().min(TOUR_ENTRY_LANES) {
        if let Some(p) = net.shortest_path(lane0, section[t]) {
            let len = p[..p.len() - 1]
                .iter()
                .map(|&l| net.lanes[l].length())
                .sum::<f32>()
                - s0;
            if len < 400.0 && best.as_ref().map(|b| len < b.0).unwrap_or(true) {
                best = Some((len, p, t));
            }
        }
    }
    if let Some((_, p, t)) = best {
        return TourWay::Drive(p[..p.len() - 1].to_vec(), t);
    }
    // a stand whose arrival track ends a few metres from where the next trip begins, with
    // no road between: the bus stands its layover at the trip's start. Let go, it drove off
    // and vanished, and another bus came out a minute before the departure (#3955).
    if car.is_rail() {
        return TourWay::Lost;
    }
    let at = car.vehicle.position;
    section
        .iter()
        .take(TOUR_ENTRY_LANES)
        .enumerate()
        .map(|(t, &l)| (t, net.lanes[l].start()))
        .map(|(t, p)| (t, p, (p - at).truncate().length()))
        .min_by(|a, b| a.2.total_cmp(&b.2))
        .filter(|&(.., d)| d < HOP_REACH)
        .map_or(TourWay::Lost, |(t, p, _)| TourWay::Hop(t, p))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai_traffic::bus_service::{AiTimetable, Phase};
    use crate::ai_traffic::model::BusSetup;
    use crate::ai_traffic::service_tests::{Fixture, road};
    use crate::timetable_run::sim::boards::tests::{no_world, schedule, tours};
    use crate::traffic::{LaneBuilder, LaneKind, Network};

    /// Tour 1 at 10:00 (its bus out) and 10:30; its bus has set down 500 m before the
    /// 10:30 trip's first stop.
    const DEPART: f64 = 37_800.0;
    const SET_DOWN: f32 = 100.0;

    fn tour_sim() -> ScheduleSim {
        let mut sim = schedule();
        tours(&mut sim, &[(36_000.0, "1", None), (DEPART, "1", Some(0))]);
        sim.departures[0].spawned = true;
        sim
    }

    /// The 10:30 trip on lane 0, its first stop at `first`, its last at 1400 m.
    fn placing(first: f32) -> Placing {
        Placing {
            trip_name: "1".into(),
            stations: vec![42, 43],
            departure: DEPART,
            leave: vec![DEPART, DEPART + 600.0],
            steps: vec![Step {
                key: None,
                leg: 0,
                length: 1500.0,
            }],
            station_steps: vec![Some(0), Some(0)],
            slots: vec![Slot::Lane(0)],
            leg: 0,
            frac: 0.0,
            at: 0,
            start: 0,
            end: 1,
            section: vec![0],
            start_index: 0,
            s: first,
            stops: vec![
                (0, first, 0.0, DEPART, 42, 0.0),
                (0, 1400.0, 0.0, DEPART + 600.0, 43, 0.0),
            ],
            served: vec![false, false],
        }
    }

    /// The 10:30 trip on the southbound lane (1), which begins 3.5 m beside the end of the
    /// northbound one with no road between them, as at a London stand.
    fn placing_back(first: f32) -> Placing {
        Placing {
            section: vec![1],
            slots: vec![Slot::Lane(1)],
            ..placing(first)
        }
    }
}
