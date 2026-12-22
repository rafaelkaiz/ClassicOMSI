//! Braking and following as Omsi.exe's AI does them (docs/OMSI_TRAFFIC.md §3.4, §3.5): the
//! free distance to what is ahead gives a target speed, and the speed against that target
//! works the pedals. In place of the driver model's own terms for the car ahead and the
//! stop point (`OMSI_TRAFFIC_BRAKING`).

use super::Lead;
use crate::omsi_traffic::{closing_factor, speed_for_freedist, speed_ratio};

/// `AI_brake_A_std`: the deceleration a driver of no particular temper plans with (m/s²).
pub const PLANNED_BRAKE: f32 = 1.5;
/// What the full brake pedal gives (m/s²), and the pedal while standing (`AI_brake_final`).
pub const FULL_BRAKE: f32 = 8.0;
pub const STANDING_PEDAL: f32 = 0.3;
/// The most throttle the AI gives.
pub const MOST_THROTTLE: f32 = 0.85;

/// The traffic brakes and follows this way.
pub fn asked() -> bool {
    omsi_cfg::flags::OMSI_TRAFFIC_BRAKING.is_set()
}

/// The free distance (m) ahead of a car's front: to the stop point `stop` m from its
/// origin, and to the car ahead, whose gap counts for more the less this one closes on it.
pub fn free_distance(v: f32, front: f32, lead: Option<Lead>, stop: Option<f32>) -> Option<f32> {
    let behind = lead.map(|l| l.gap * closing_factor(true, l.speed.max(0.0), v));
    let line = stop.map(|d| d - front);
    match (behind, line) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    }
}

/// The acceleration (m/s²) of a car at `v` m/s with `freedist` m free ahead: `free` is what
/// it would do on an open road, `pull` its most acceleration.
pub fn accel(v: f32, free: f32, pull: f32, freedist: f32) -> f32 {
    let target = speed_for_freedist(freedist, PLANNED_BRAKE);
    let stops = freedist < 2.0 || target < 1.5;
    let stays = v < 0.05 && !(freedist > 3.0 && target > 4.0);
    if stops || stays {
        return -STANDING_PEDAL * FULL_BRAKE;
    }
    let q = speed_ratio(v * 3.6, target);
    if q > 2.0 {
        return -FULL_BRAKE;
    }
    let brake = (2.0 * (q - 1.05)).clamp(0.0, 0.7);
    if brake >= 0.1 {
        return -brake * FULL_BRAKE;
    }
    let throttle = (10.0 * (1.0 - q)).clamp(0.0, MOST_THROTTLE) / MOST_THROTTLE;
    free.min(pull * throttle - brake * FULL_BRAKE)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lead(gap: f32, speed: f32) -> Lead {
        Lead {
            gap,
            speed,
            acc: 0.0,
        }
    }

    #[test]
    fn a_car_ahead_that_drives_as_fast_leaves_ten_times_its_gap_free() {
        let far = free_distance(10.0, 2.0, Some(lead(8.0, 10.0)), None).unwrap();
        assert!((far - 80.0).abs() < 0.01);
        let standing = free_distance(10.0, 2.0, Some(lead(8.0, 0.0)), None).unwrap();
        assert!((standing - 8.0).abs() < 0.01);
        assert_eq!(free_distance(10.0, 2.0, None, Some(30.0)), Some(28.0));
        assert_eq!(
            free_distance(10.0, 2.0, Some(lead(80.0, 0.0)), Some(30.0)),
            Some(28.0)
        );
        assert_eq!(free_distance(10.0, 2.0, None, None), None);
    }

    #[test]
    fn the_brake_comes_on_above_the_target_speed() {
        let target = speed_for_freedist(51.0, PLANNED_BRAKE) / 3.6;
        assert!((target - 75.0f32.sqrt()).abs() < 0.01);
        assert!(accel(target * 0.8, 1.0, 1.2, 51.0) > 0.9);
        assert_eq!(accel(target, 1.0, 1.2, 51.0), 0.0);
        let firm = accel(target * 1.2, 1.0, 1.2, 51.0);
        assert!((firm + 0.3 * FULL_BRAKE).abs() < 0.01, "{firm}");
        assert_eq!(accel(target * 1.5, 1.0, 1.2, 51.0), -0.7 * FULL_BRAKE);
        assert_eq!(accel(target * 2.1, 1.0, 1.2, 51.0), -FULL_BRAKE);
    }

    #[test]
    fn it_stands_two_metres_short_and_sets_off_again_with_three_free() {
        assert!(accel(1.0, 1.0, 1.2, 1.5) < 0.0);
        assert!(accel(0.0, 1.0, 1.2, 2.5) < 0.0);
        assert!(accel(0.0, 1.0, 1.2, 6.0) > 0.0);
        assert!(accel(1.0, 1.0, 1.2, 2.5) >= 0.0);
    }

    #[test]
    fn a_car_stops_before_its_line_without_a_full_brake() {
        let (mut v, mut room, dt) = (13.9f32, 150.0f32, 0.05);
        let mut hardest = 0.0f32;
        for _ in 0..2000 {
            let a = accel(v, 0.0, 1.2, room);
            hardest = hardest.min(a);
            let next = (v + a * dt).max(0.0);
            room -= (v + next) * 0.5 * dt;
            v = next;
        }
        assert_eq!(v, 0.0);
        assert!(room > 0.5 && room < 3.5, "stood {room} m short");
        assert!(hardest > -0.7 * FULL_BRAKE - 0.01, "braked at {hardest}");
    }
}
