//! How much random traffic the map makes now, of which kinds, and the dice.

use super::*;

impl TrafficSim {
    pub fn rand(&mut self) -> u64 {
        let mut x = self.rng;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.rng = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    pub fn rand_f(&mut self) -> f64 {
        (self.rand() >> 11) as f64 / (1u64 << 53) as f64
    }

    /// Group `g`'s density now from `extended_trafficdens.txt`: its scale times its curve for
    /// today (the day of the week, or a public holiday; in school holidays or not). None
    /// where the file gives the group no curve for today.
    pub fn extended_density(&self, g: usize) -> Option<f32> {
        let e = self.extended.get(g)?.as_ref()?;
        let day = omsi_map::extended_dens::day_number(self.weekday, self.holidays.0);
        e.density(day, self.holidays.1, self.hour())
    }

    pub(super) fn has_extended(&self) -> bool {
        self.extended.iter().any(Option::is_some)
    }

    /// The hour of the day (0 .. 24).
    fn hour(&self) -> f32 {
        (self.day_time.rem_euclid(86400.0) / 3600.0) as f32
    }
}
