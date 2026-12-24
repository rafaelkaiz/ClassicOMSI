//! The departures due each frame put on the road (which are due is omsi-sim's
//! `ScheduleSim`), tours handing their bus on, buses taken off.

use super::*;

impl Schedule {
    /// The timetable given to the traffic once the map has it, and the tours the players
    /// drive, which get no AI vehicle.
    pub fn tick(&mut self, world: &World, traffic: &mut Traffic) {
        traffic.start_omsi_schedule(world, &self.sim);
        traffic.sim.omsi_player_tours(&self.sim.tours_of_players());
    }
}
