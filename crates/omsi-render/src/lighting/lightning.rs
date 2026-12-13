//! Thunder: when a thunderstorm stands over the place, strikes come at the rate its activity
//! gives, and each is heard by the speed of sound. The classic picture draws no flashes.
//!
//! Numbers: an active storm cell makes some ten flashes a minute within sight.

/// The speed of sound (m/s).
pub(crate) const SOUND_SPEED: f32 = 343.0;
/// Flashes a minute within sight of the strongest storm.
const FLASHES_PER_MINUTE: f32 = 10.0;

/// A strike for the sound: seconds until the thunder is heard, and the distance (m).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Strike {
    pub(crate) delay: f32,
    pub(crate) distance: f32,
    /// Towards the flash: horizontal unit vector (where the thunder comes from).
    pub(crate) dir: [f32; 2],
}

/// `OMSI_STORM=activity`: the forced storm activity.
pub(crate) fn forced_storm() -> Option<f32> {
    omsi_cfg::flags::OMSI_STORM
        .var()
        .and_then(|v| v.split(',').next()?.trim().parse().ok())
}

pub(crate) struct Lightning {
    seeded: Option<u32>,
    rng: u64,
    /// Seconds to the next strike.
    wait: f32,
    /// Seconds since the last strike (negative: none under way).
    age: f32,
    /// Strikes not yet taken by the sound.
    pub(crate) strikes: Vec<Strike>,
}

impl Lightning {
    pub(crate) fn new(seed: u64) -> Lightning {
        let mut l = Lightning {
            seeded: None,
            rng: seed | 1,
            wait: 5.0,
            age: -1.0,
            strikes: Vec::new(),
        };
        l.wait = l.next_wait(0.5);
        l
    }

    /// Take the day's seed (again when the day or the session's changes): the flashes of a
    /// place and day come in the same order in every replay of it (when the frames are the
    /// same: each client steps them by its own frame times).
    pub(crate) fn seed_once(&mut self, day_seed: u32) {
        if self.seeded != Some(day_seed) {
            self.seeded = Some(day_seed);
            self.rng = (u64::from(day_seed) ^ 0x9e37_79b9_7f4a_7c15)
                .wrapping_mul(0x2545_F491_4F6C_DD1D)
                | 1;
            self.wait = self.next_wait(0.5);
        }
    }

    fn rand(&mut self) -> f32 {
        // xorshift64*
        self.rng ^= self.rng >> 12;
        self.rng ^= self.rng << 25;
        self.rng ^= self.rng >> 27;
        ((self.rng.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 40) as f32) / 16_777_216.0
    }

    fn next_wait(&mut self, storm: f32) -> f32 {
        // exponential waiting time at the storm's rate (activity to the 1.5 power: a weak
        // cell flashes rarely)
        let rate = FLASHES_PER_MINUTE / 60.0 * storm.max(0.05).powf(1.5);
        -(1.0 - self.rand()).max(1e-4).ln() / rate
    }

    fn strike(&mut self) {
        let az = self.rand() * std::f32::consts::TAU;
        // storms are seen from 1 to 12 km, mostly the middle distances
        let u = self.rand();
        let distance = 900.0 + 11_000.0 * u * u;
        self.age = 0.0;
        self.strikes.push(Strike {
            delay: distance / SOUND_SPEED,
            distance,
            dir: [az.cos(), az.sin()],
        });
    }

    /// Carry the storm on by `dt` seconds at activity `storm` (0..1).
    pub(crate) fn step(&mut self, storm: f32, dt: f32) {
        if storm < 0.12 {
            self.age = -1.0;
            self.wait = self.wait.max(2.0);
            return;
        }
        if self.age < 0.0 {
            self.wait -= dt;
            if self.wait <= 0.0 {
                self.strike();
                self.wait = self.next_wait(storm);
            }
        } else {
            self.age += dt;
        }
        if self.age > 0.8 {
            self.age = -1.0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(l: &mut Lightning, storm: f32, minutes: f32) -> Vec<Strike> {
        for _ in 0..(minutes * 60.0 * 60.0) as usize {
            l.step(storm, 1.0 / 60.0);
        }
        std::mem::take(&mut l.strikes)
    }

    #[test]
    fn no_storm_no_thunder() {
        assert!(run(&mut Lightning::new(3), 0.05, 10.0).is_empty());
    }

    #[test]
    fn a_strong_storm_strikes_at_its_rate() {
        let strikes = run(&mut Lightning::new(11), 0.9, 10.0);
        // some ten a minute at full activity, a little fewer at 0.9 (activity^1.5)
        assert!((50..140).contains(&strikes.len()), "{}", strikes.len());
        for s in &strikes {
            assert!(s.distance >= 900.0 && s.distance <= 12_000.0, "{s:?}");
            assert!((s.delay - s.distance / SOUND_SPEED).abs() < 1e-3);
            assert!((s.dir[0].hypot(s.dir[1]) - 1.0).abs() < 1e-4);
        }
    }

    #[test]
    fn the_day_seed_repeats_the_storm() {
        let places = |l: &mut Lightning| -> Vec<f32> {
            run(l, 0.8, 5.0).iter().map(|s| s.distance).collect()
        };
        let mut a = Lightning::new(1);
        let mut b = Lightning::new(99);
        a.seed_once(4242);
        b.seed_once(4242);
        assert_eq!(places(&mut a), places(&mut b));
        // (the same seed again does not turn it; another one does)
        a.seed_once(4242);
        assert_eq!(places(&mut a), places(&mut b));
        a.seed_once(7);
        assert_ne!(places(&mut a), places(&mut b));
    }
}
