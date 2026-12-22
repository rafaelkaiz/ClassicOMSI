//! Lane changes as Omsi.exe's random traffic makes them (docs/OMSI_TRAFFIC.md §3.7, §3.8):
//! nothing prepares a turn and nobody overtakes; a vehicle moves over of its own accord
//! only to a lane whose chain is less than half as full as its own and that is emptier
//! where it is, at most every 30 s (`OMSI_TRAFFIC_LANES`).

use super::*;
use crate::traffic::{Lane, NO_DENSITY_FILL, load_group};

/// A vehicle changes lane of its own accord at most this often (s).
pub const CHANGE_EVERY: f32 = 30.0;
/// The lane beside has to go on at least this far (m).
pub const SIDE_AT_LEAST: f32 = 20.0;
/// How full a side counts where there is no lane to move to.
const NO_LANE: f32 = 1000.0;

/// The traffic changes lane this way, unless `OMSI_TRAFFIC_LANES` is 0. The tests of the
/// earlier lane changes build their traffic without it.
pub fn asked() -> bool {
    !cfg!(test) && omsi_cfg::flags::OMSI_TRAFFIC_LANES.var() != Some("0")
}

/// How full a lane is: (its line, the lane itself), each the vehicles on it over the
/// density the map gives it.
pub type Fullness = (f32, f32);

/// The side to move to (1 left, 2 right), from how full this lane and the ones beside are.
pub fn side_to_take(own: Fullness, left: Option<Fullness>, right: Option<Fullness>) -> Option<i32> {
    let (dl, rl) = left.unwrap_or((NO_LANE, NO_LANE));
    let (dr, rr) = right.unwrap_or((NO_LANE, NO_LANE));
    if dl < dr {
        (dl < own.0 / 2.0 && rl < own.1).then_some(1)
    } else {
        (dr < own.0 / 2.0 && rr < own.1).then_some(2)
    }
}

impl TrafficSim {
    /// How full `lane` is for car state `st`'s traffic group: its chain (the run of road
    /// between two forks, as the choice at a fork counts it, `chain_load`) and the lane alone.
    fn fullness(&self, st: &AiState, lane: usize) -> Fullness {
        let pool = st.traffic_pool.as_ref();
        let group = load_group(pool.map(|p| p.0));
        let density = |l: &Lane| match pool {
            Some((p, defaults)) => l.pool_density(defaults, *p),
            None => l.density,
        };
        let d = density(&self.net.lanes[lane]);
        let own = if d > 0.0 {
            self.net.lane_load(lane, group) as f32 / d
        } else {
            NO_DENSITY_FILL
        };
        (self.net.chain_fill(lane, group, &density), own)
    }

    /// The lane change car `i` makes of its own accord by Omsi.exe's rule: (lane, side,
    /// false - it is never an overtake).
    pub fn density_wish(&self, i: usize, by_lane: &ByLane) -> Option<(usize, i32, bool)> {
        let car = &self.cars[i];
        let st = &car.state;
        if st.change.is_some()
            || !st.route.is_empty()
            || car.passing.is_some()
            || car
                .sideways
                .last
                .is_some_and(|(_, t)| self.time - t < CHANGE_EVERY)
        {
            return None;
        }
        let lane = &self.net.lanes[st.lane];
        let beside = |side: Option<usize>| {
            let l = side.filter(|&l| self.open_to(i, l) && self.net.lanes[l].density > 0.0)?;
            let s = self.net.beside_s(st.lane, l, st.s);
            (self.net.lanes[l].length() - s > SIDE_AT_LEAST).then(|| (l, s))
        };
        let (left, right) = (beside(lane.left), beside(lane.right));
        let full = |side: Option<(usize, f32)>| side.map(|(l, _)| self.fullness(st, l));
        let dir = side_to_take(self.fullness(st, st.lane), full(left), full(right))?;
        let (to, s) = if dir == 1 { left? } else { right? };
        self.lane_clear(i, to, s, 20.0, 50.0, by_lane)
            .then_some((to, dir, false))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_moves_only_to_a_lane_less_than_half_as_full_and_emptier_here() {
        assert_eq!(side_to_take((4.0, 2.0), Some((1.0, 1.0)), None), Some(1));
        assert_eq!(side_to_take((4.0, 2.0), None, Some((1.0, 1.0))), Some(2));
        assert_eq!(side_to_take((4.0, 2.0), Some((2.5, 1.0)), None), None);
        assert_eq!(side_to_take((4.0, 2.0), Some((1.0, 2.0)), None), None);
        assert_eq!(
            side_to_take((4.0, 2.0), Some((1.5, 1.0)), Some((1.0, 1.0))),
            Some(2)
        );
        assert_eq!(side_to_take((4.0, 2.0), None, None), None);
        assert_eq!(side_to_take((1.0, 1.0), Some((0.6, 0.0)), None), None);
    }
}
