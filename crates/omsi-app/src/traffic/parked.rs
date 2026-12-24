//! Parked cars: beside which lanes they stand, cars parking in a free space and parked
//! cars pulling out.

use super::*;
use crate::scene::World;

impl Traffic {
    /// The cars that have finished parking (the simulation takes them off, see
    /// `TrafficSim::take_parked`): the parked object stands in their place from now on
    /// (shown by the view: `TrafficEvent::ParkedReturned`), and their renders go back to the
    /// world at the next sync.
    pub(crate) fn settle_parked(&mut self, world: &World) {
        while let Some((c, p)) = self.sim.take_parked() {
            if let Some(instances) = world.take_returning_parked(p.key) {
                self.events.push(TrafficEvent::ParkedReturned { instances });
                self.sim.space_taken_back(&p);
            }
            if omsi_cfg::flags::OMSI_DEBUG_TRAFFIC.is_set() {
                log::info!("car {} has parked (space {})", c.id, p.key);
            }
            self.drop_sounds(c.id);
            self.events.push(TrafficEvent::Retired { id: c.id });
        }
    }
}
