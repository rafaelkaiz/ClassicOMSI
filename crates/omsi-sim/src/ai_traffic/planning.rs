//! A car's plans: what stands ahead of it, lane changes, going round what stands in
//! the way on the other half of the road.

use super::*;

impl TrafficSim {
    /// May random traffic drive on `lane` at all (`[rule] no_cars`, `trafficdensity 0`)?
    /// Whether car `i` may change onto `lane`: open to cars, open to its own traffic group
    /// (`[rule]` densities per group: a path open to bicycles only counted as open to
    /// everybody, and the trucks of Vlietlanden changed onto the cycle paths beside the
    /// road, #327) and to its `[ai_veh_type]` (`Lane::allows`).
    pub fn open_to(&self, i: usize, lane: usize) -> bool {
        let Some(l) = self.net.lanes.get(lane) else {
            return false;
        };
        lane_open_to(l, &self.cars[i].state)
    }
}

/// The same vehicle/group gates used by route planning also apply to lane changes.
pub fn lane_open_to(lane: &crate::traffic::Lane, state: &AiState) -> bool {
    lane.allows(state.veh_type)
        && match state.traffic_pool.as_ref() {
            Some((pool, defaults)) => lane.pool_density(defaults, *pool) > 0.0,
            None => lane.density > 0.0,
        }
}
