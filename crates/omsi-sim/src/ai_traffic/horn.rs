//! The AI drivers' horn (`ev_AI_Horn`, a trigger of the vehicle's script): presentation
//! only, it decides nothing - no claim, no stop, no speed depends on it.
//!
//! A driver honks as an annoyed driver does, in two situations:
//! 1. Somebody stops or brakes sharply right in front of him: he is still doing more than
//!    10 km/h and the vehicle ahead is suddenly closer than 0.3 times his braking distance
//!    (with a second of reaction, (v)²/a + v), or he has to brake harder than any driver
//!    brakes by choice for the vehicle ahead. One short honk. This is where Omsi.exe's own
//!    condition comes from: its AI tick (FUN_007d9128, asm 0x7db3a8-0x7db426) triggers
//!    `ev_AI_Horn` when the speed is over 10 km/h, the distance to the obstacle is below
//!    0.3 times the braking distance (v/3.6)²/a + v/3.6 and a second has passed since the
//!    last honk - but only while a flag (TPathInfo+0x108) is set that its look-ahead clears
//!    at its start (0x716b27) and nothing ever sets, so in 2.3.004 the AI never honks.
//!    Taken as it is, it would sound behind every leader at an ordinary following
//!    distance; here it needs the leader to be closing in fast or braking hard.
//! 2. He has stood a long time behind a vehicle that does not move with nothing lawful to
//!    explain it - no red light, no right of way it waits for, no queue that moves or
//!    stands at a light or junction further on, no bus at its stop: a car or a bus that
//!    just stands. After a patience of his own (20-45 s, a timetable bus's driver longer)
//!    he honks, and again every 15-30 s while it lasts.
//!
//! The one honked at, if he stands there because something blocks him in turn, may honk
//! back once (four times in ten) half a second to a second and a half later. Nobody honks
//! more often than every `HORN_COOLDOWN` seconds, and rail vehicles never do. All the
//! chances are drawn from the car's seed and its own count of honks, never from a clock or
//! a shared generator, so a run is the same at any frame rate and in any order of the cars.

use super::*;

/// Below this speed (m/s, 10 km/h) nobody honks at a sharp stop ahead.
pub const HORN_MIN_SPEED: f32 = 10.0 / 3.6;
/// The share of his braking distance within which a sharp stop ahead makes him honk.
pub const HORN_SHARE: f32 = 0.3;
/// Braking harder than this (m/s²) for the vehicle ahead is an emergency stop.
pub const HORN_EMERGENCY: f32 = 5.0;

/// A driver's horn: when he last honked, how often, and how long he has stood stuck.
#[derive(Debug, Clone, Copy)]
pub struct Horn {
    pub last: f32,
    pub honks: u32,
    /// Seconds stuck behind a vehicle that just stands.
    pub stuck: f32,
    /// When the next honk at it is due (sim time), once the first has sounded.
    pub again: f32,
    /// A sharp stop ahead was seen the step before (one honk per stop).
    pub sharp: bool,
    /// When he answers a honk (sim time), and how many honks he has been given.
    pub reply_at: Option<f32>,
    pub honked_at: u32,
}

impl Default for Horn {
    fn default() -> Horn {
        Horn {
            last: f32::MIN,
            honks: 0,
            stuck: 0.0,
            again: f32::MAX,
            sharp: false,
            reply_at: None,
            honked_at: 0,
        }
    }
}

/// Omsi.exe's braking distance with a second of reaction (m) at `v` m/s with deceleration
/// `a` (m/s²).
pub fn braking_distance(v: f32, a: f32) -> f32 {
    v * v / a.max(0.5) + v
}

/// Situation 1: is the vehicle `gap` m ahead, at `lead_v` m/s and braking at `lead_acc`, a
/// sharp stop in front of a driver at `v` m/s who brakes at `a` and is braking at `acc`?
pub fn sharp_stop(v: f32, a: f32, acc: f32, gap: f32, lead_v: f32, lead_acc: f32) -> bool {
    if v <= HORN_MIN_SPEED {
        return false;
    }
    let close = gap < HORN_SHARE * braking_distance(v, a) && (v - lead_v > 2.0 || lead_acc < -3.0);
    close || (acc < -HORN_EMERGENCY && gap < 30.0)
}

/// Seconds a driver (`seed`) stands stuck before he honks the first time.
pub fn patience(seed: u64, honk_factor: f32, bus: bool) -> f32 {
    let p = 20.0 + 25.0 * random::draw(seed, 1);
    (if bus { p * 1.5 } else { p }) * honk_factor
}

/// Seconds until he honks again (his `n`-th honk).
pub fn repeat(seed: u64, honk_factor: f32, n: u32) -> f32 {
    (15.0 + 15.0 * random::draw(seed, 100 + n as u64)) * honk_factor
}

impl TrafficSim {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sharp_stop_ahead_is_closing_in_or_hard_braking_within_the_share() {
        // 12 m/s, braking at 3: braking distance 60 m, its share 18 m
        assert!(sharp_stop(12.0, 3.0, 0.0, 15.0, 0.0, -6.0));
        // following at an ordinary distance, the leader as fast: no honk
        assert!(!sharp_stop(12.0, 3.0, 0.0, 15.0, 12.0, 0.0));
        // far enough
        assert!(!sharp_stop(12.0, 3.0, 0.0, 25.0, 0.0, -6.0));
        // under 10 km/h nobody honks
        assert!(!sharp_stop(2.5, 3.0, -6.0, 3.0, 0.0, -6.0));
        // an emergency stop for the vehicle ahead
        assert!(sharp_stop(8.0, 3.0, -6.0, 20.0, 7.0, 0.0));
    }

    #[test]
    fn draws_are_the_drivers_own() {
        for s in 0..200u64 {
            let p = patience(s, 1.0, false);
            assert!((20.0..=45.0).contains(&p));
            assert!(patience(s, 1.0, true) > p);
            assert!((15.0..=30.0).contains(&repeat(s, 1.0, 3)));
        }
    }

    use super::super::scenario_tests::{Fixture, add_car, street, traffic};
    use crate::traffic::TrafficLightController;

    fn road(f: &Fixture) -> TrafficSim {
        let mut net = Network {
            lanes: vec![street(DVec3::ZERO, 0.0, 600.0)],
            ..Default::default()
        };
        net.link(1.5);
        traffic(f, net)
    }

    fn put(t: &mut TrafficSim, f: &Fixture, s: f32, seed: u64, v: f32) -> u64 {
        let id = add_car(t, f, 0, s, seed, Some(v));
        let c = t.cars.iter_mut().find(|c| c.id == id).unwrap();
        c.fresh = 0.0;
        c.state.speed = v;
        id
    }

    fn stand(t: &mut TrafficSim, id: u64) {
        let c = t.cars.iter_mut().find(|c| c.id == id).unwrap();
        c.state.speed = 0.0;
        c.state.max_speed_kmh = 0.0;
    }
}
