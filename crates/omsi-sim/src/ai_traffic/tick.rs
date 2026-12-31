//! One step of the traffic simulation: who is where, the light requests, every car's
//! plan and its drive, then the bodies and scripts on the workers.

use super::*;

impl TrafficSim {
    /// Advance all cars.
    /// `player`: (centre, heading in degrees, half length, half width, speed) of the
    /// player's vehicle.
    pub fn tick(&mut self, dt: f32, player: Option<PlayerBox>) {
        self.lamp_dt += dt;
        if self.mirror {
            self.mirror_tick(dt);
            return;
        }
        self.omsi_tick(dt, player);
    }
}
