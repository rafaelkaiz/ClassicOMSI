//! An AI vehicle knocked off its route by the player (OMSI 2's accident, manual 2.11): it
//! slides and turns on its locked wheels and stays where it ends up until it is cleared.

use super::*;

/// m/s² (about 0.7 g on locked wheels) and deg/s².
const LOOSE_FRICTION: f64 = 7.0;
const LOOSE_YAW_FRICTION: f64 = 120.0;
/// m/s, deg/s, m: a bus at speed sends a car flying, but not out of the loaded world.
const LOOSE_MAX_SPEED: f64 = 25.0;
const LOOSE_MAX_YAW_RATE: f64 = 120.0;
const LOOSE_MAX_OFFSET: f64 = 60.0;

impl AiBody {
    /// A plate of the body's length and width turns by 12 (r × n) Δv / (L² + W²) rad/s. Only
    /// a loose body turns: on its route the driver holds the heading.
    pub fn collision_spin(&mut self, lever: DVec2, direction: DVec2, delta_v: f32, width: f32) {
        if !self.loose || !lever.is_finite() || !direction.is_finite() || !delta_v.is_finite() {
            return;
        }
        let n = direction.normalize_or_zero();
        let length = (self.front_long - self.rear_long).abs().max(1.0) as f64 + 1.5;
        let width = width.max(1.0) as f64;
        // (counter-clockwise positive, while the heading turns clockwise)
        let omega = 12.0 * (lever.x * n.y - lever.y * n.x) * delta_v as f64
            / (length * length + width * width);
        self.impact_yaw_rate = (self.impact_yaw_rate - omega.to_degrees())
            .clamp(-LOOSE_MAX_YAW_RATE, LOOSE_MAX_YAW_RATE);
    }

    pub fn set_loose(&mut self, loose: bool) {
        if self.loose && !loose {
            self.impact_offset = DVec2::ZERO;
            self.impact_velocity = DVec2::ZERO;
            self.impact_yaw = 0.0;
            self.impact_yaw_rate = 0.0;
        }
        self.loose = loose;
    }

    pub fn is_loose(&self) -> bool {
        self.loose
    }

    /// m/s on the ground: how fast a blow still moves the body off its way (the slide of a
    /// loose car, the recoil of one on its route), on top of its own driving.
    pub fn impact_velocity(&self) -> DVec2 {
        self.impact_velocity
    }

    pub(super) fn max_impact_speed(&self) -> f64 {
        if self.loose { LOOSE_MAX_SPEED } else { 12.0 }
    }

    /// The steps of `settle_collision` for a loose body: it slides and turns on its locked
    /// wheels until they hold it, and nothing draws it back to its route.
    pub(super) fn settle_loose(&mut self, steps: usize, step: f64) {
        self.slide_loose(steps, step);
        self.position.x += self.impact_offset.x;
        self.position.y += self.impact_offset.y;
    }

    /// How far a loose body has slid from where it was hit and how far it has turned (deg),
    /// `dt` on: for a car whose place comes from outside this body. Zero while it is not
    /// loose.
    pub fn slide(&mut self, dt: f32) -> (DVec2, f64) {
        if !self.loose {
            return (DVec2::ZERO, 0.0);
        }
        if dt > 0.0 {
            let steps = (dt / 0.015).ceil().clamp(1.0, 20.0) as usize;
            self.slide_loose(steps, (dt / steps as f32).min(0.25) as f64);
        }
        (self.impact_offset, self.impact_yaw)
    }

    fn slide_loose(&mut self, steps: usize, step: f64) {
        for _ in 0..steps {
            let v = self.impact_velocity.length();
            let dv = (LOOSE_FRICTION * step).min(v);
            if v > 0.0 {
                self.impact_velocity -= self.impact_velocity / v * dv;
            }
            self.impact_offset += self.impact_velocity * step;
            let r = self.impact_yaw_rate;
            let dr = (LOOSE_YAW_FRICTION * step).min(r.abs());
            self.impact_yaw_rate = r - r.signum() * dr;
            self.impact_yaw = (self.impact_yaw + self.impact_yaw_rate * step).rem_euclid(360.0);
        }
        self.impact_offset = self.impact_offset.clamp_length_max(LOOSE_MAX_OFFSET);
    }
}

/// A body that lay on a slope with `heading` (radians clockwise from north), `pitch` (nose
/// up) and `roll` (right side down), after sliding `slid` over that slope and turning
/// `spun` degrees: how far up it has come, and its pitch and roll now.
pub fn on_its_slope(
    heading: f64,
    pitch: f64,
    roll: f64,
    slid: DVec2,
    spun: f64,
) -> (f64, f64, f64) {
    let axes = |h: f64| {
        let (s, c) = h.sin_cos();
        (DVec2::new(s, c), DVec2::new(c, -s))
    };
    let (ahead, right) = axes(heading);
    let rise = ahead * pitch.tan() - right * roll.tan();
    let (ahead, right) = axes(heading + spun.to_radians());
    (
        rise.dot(slid),
        rise.dot(ahead).atan(),
        (-rise.dot(right)).atan(),
    )
}

#[cfg(test)]
mod tests {
    use super::super::tests::golf;
    use super::*;

    #[test]
    fn a_car_knocked_across_a_slope_stays_on_it() {
        // facing north up a 10 % slope
        let pitch = 0.1f64.atan();
        let (up, p, r) = on_its_slope(0.0, pitch, 0.0, DVec2::new(0.0, 3.0), 0.0);
        assert!((up - 0.3).abs() < 1e-9 && (p - pitch).abs() < 1e-9 && r.abs() < 1e-9);
        // pushed 2 m down the slope and turned to face east: lower, level along its length,
        // its left side (uphill) up
        let (up, p, r) = on_its_slope(0.0, pitch, 0.0, DVec2::new(1.0, -2.0), 90.0);
        assert!((up + 0.2).abs() < 1e-9 && p.abs() < 1e-9, "{up} {p}");
        assert!((r - pitch).abs() < 1e-9, "{r}");
        // turned right round: nose down by as much
        let (_, p, r) = on_its_slope(0.0, pitch, 0.0, DVec2::ZERO, 180.0);
        assert!((p + pitch).abs() < 1e-9 && r.abs() < 1e-9);
        // on the level nothing changes
        assert_eq!(
            on_its_slope(1.0, 0.0, 0.0, DVec2::new(4.0, 2.0), 70.0).0,
            0.0
        );
    }

    #[test]
    fn a_loose_car_slides_off_its_path_and_stays_there() {
        let mut body = AiBody::new(&golf(), MotionKind::Road);
        body.place(&|_| DVec3::ZERO, None, None, 0.0);
        body.set_loose(true);
        let dv = body.collision_impulse(DVec2::new(1.0, 0.0), 10.0, 12_000.0, 1_000.0);
        assert!(dv > 9.0, "the car takes the bus's blow: {dv}");
        body.collision_spin(DVec2::new(0.0, 2.0), DVec2::new(1.0, 0.0), dv, 1.8);
        assert!(
            body.impact_yaw_rate > 0.0,
            "hit at the front from the left, it turns clockwise"
        );
        for _ in 0..300 {
            body.step(0.02, 0.0, &|_| DVec3::ZERO, None, None);
        }
        assert!(
            body.impact_velocity.length() < 1e-9,
            "stopped by its locked wheels"
        );
        let x = body.position.x;
        assert!(x > 5.0, "it slid off its path: {x:.2} m");
        assert!(
            body.impact_yaw > 10.0 && body.impact_yaw < 350.0,
            "turned {:.1} deg",
            body.impact_yaw
        );
        for _ in 0..100 {
            body.step(0.02, 0.0, &|_| DVec3::ZERO, None, None);
        }
        assert_eq!(body.position.x, x, "nothing draws a loose car back");
        body.set_loose(false);
        body.step(0.02, 0.0, &|_| DVec3::ZERO, None, None);
        assert!(
            body.position.x.abs() < 1e-6,
            "cleared, it stands on its way again"
        );
        assert_eq!(body.impact_yaw, 0.0);
    }

    #[test]
    fn a_car_on_its_route_does_not_spin() {
        let mut body = AiBody::new(&golf(), MotionKind::Road);
        body.place(&|_| DVec3::ZERO, None, None, 0.0);
        body.collision_spin(DVec2::new(0.0, 2.0), DVec2::new(1.0, 0.0), 5.0, 1.8);
        assert_eq!(body.impact_yaw_rate, 0.0);
    }
}
