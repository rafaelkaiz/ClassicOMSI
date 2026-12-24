//! Right of way at junctions: what a car crosses on its way, who comes there, and
//! who goes first (the player's bus and the LAN players' vehicles included).

use super::*;

/// The junction lanes each car has claimed this step (by car index) and the room on the
/// exits promised to the cars admitted: (car, metres, odometer reading at the exit) per
/// exit lane. A car admitted into a
/// junction is promised the room it needs on its exit, so that two are not let in for the
/// same space (15 m behind a standing queue take one 10 m bus, not two cars and the bus).
#[derive(Debug, Default)]
pub struct ClaimBook {
    pub lanes: HashMap<usize, Vec<usize>>,
    pub exits: HashMap<usize, Vec<(usize, f32, f32)>>,
}

impl ClaimBook {
    /// Car `i` claims `lanes`.
    pub fn claim(&mut self, i: usize, lanes: &[usize]) {
        for &l in lanes {
            let list = self.lanes.entry(l).or_default();
            if !list.contains(&i) {
                list.push(i);
            }
        }
    }

    /// Car `i` lets its claims of `lanes` and its room on any exit go.
    pub fn release(&mut self, i: usize, lanes: &[usize]) {
        for l in lanes {
            if let Some(list) = self.lanes.get_mut(l) {
                list.retain(|&c| c != i);
            }
        }
        for list in self.exits.values_mut() {
            list.retain(|e| e.0 != i);
        }
    }

    /// Car `i` is promised `need` metres on `exit`.
    pub fn promise(&mut self, i: usize, exit: usize, need: f32, at: f32) {
        for list in self.exits.values_mut() {
            list.retain(|e| e.0 != i);
        }
        self.exits.entry(exit).or_default().push((i, need, at));
    }

    /// What car `i` (`c`) holds as the step begins: its claims, those its tail still
    /// keeps, the room on its exit while it is not on it yet.
    pub fn add_car(&mut self, i: usize, c: &AiCar) {
        for &l in c.reserved.iter().chain(c.tail_claims.iter().map(|t| &t.0)) {
            let list = self.lanes.entry(l).or_default();
            if !list.contains(&i) {
                list.push(i);
            }
        }
        // (only a car still holding its claims is going there: one queued or waiting at a
        // line far back promised nothing)
        if let Some((exit, need, at)) = c
            .exit_claim
            .filter(|e| e.0 != c.state.lane && !c.reserved.is_empty())
        {
            self.exits.entry(exit).or_default().push((i, need, at));
        }
    }
}

/// Where a vehicle meets a crossing lane on its way: its lane in the sequence, the distance
/// from its origin to that lane's start.
#[derive(Debug, Clone)]
pub struct Junction {
    /// (lane, distance from the car's origin to its start) of the junction's lanes on the
    /// car's way; the first is where it has to wait.
    pub lanes: Vec<(usize, f32)>,
    /// The lane after the junction and the distance to its start.
    pub exit: Option<(usize, f32)>,
    /// The car is already on one of the junction's lanes.
    pub inside: bool,
}

/// What a vehicle the AI does not drive means for a car at a meeting place of its junction.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Verdict {
    /// Nothing: through already, far off, standing, or the car goes first.
    Free,
    /// It is in the meeting place, or in the junction and there first: wait (a car that
    /// cannot stop any more still goes).
    Hard,
    /// It has the right of way and comes within the gap the driver would take.
    Ruled,
}

impl TrafficSim {
    /// The lanes of a car's way with their distance from its origin: the current lane (at
    /// minus `s`) and the plan, up to `within` metres.
    pub fn way_lanes(&self, st: &AiState, within: f32) -> Vec<(usize, f32)> {
        // (the plan is walked as far as `within` reaches: it was copied whole first, for
        // each of the several times a car asks every tick)
        let mut out = Vec::with_capacity(8);
        let (first, from, rest): (usize, f32, &mut dyn Iterator<Item = usize>) = match st.change {
            // over on the new lane: its distances count from the same place
            Some(c) => (c.to, c.s_to, &mut st.change_plan.iter().copied()),
            None => (st.lane, st.s, &mut st.upcoming()),
        };
        out.push((first, -from));
        let mut d = self.net.lanes[first].length() - from;
        for l in rest {
            if d > within {
                break;
            }
            out.push((l, d));
            d += self.net.lanes[l].length();
        }
        out
    }
}
