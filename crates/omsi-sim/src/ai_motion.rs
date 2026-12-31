//! What a blow does to an AI vehicle (OMSI 2's accident, manual 2.11): knocked off its route by
//! the player it slides and turns on its locked wheels and stays where it ends up until it is
//! cleared. Its place on the road comes from the traffic (`omsi_traffic`).

use glam::DVec2;
use omsi_vehicle::Vehicle;

/// m/s² (about 0.7 g on locked wheels) and deg/s².
const LOOSE_FRICTION: f64 = 7.0;
const LOOSE_YAW_FRICTION: f64 = 120.0;
/// m/s, deg/s, m: a bus at speed sends a car flying, but not out of the loaded world.
const LOOSE_MAX_SPEED: f64 = 25.0;
const LOOSE_MAX_YAW_RATE: f64 = 120.0;
const LOOSE_MAX_OFFSET: f64 = 60.0;

/// The line the vehicle turns about (`[rot_pnt_long]`, normally the rear axle) and the
/// distance from it to the front axle: (rotation point, wheelbase), both in metres along
/// the body.
pub fn rotation_point(def: &Vehicle) -> (f32, f32) {
    let front = def.axles.iter().map(|a| a.long).fold(f32::MIN, f32::max);
    let rear = def.axles.iter().map(|a| a.long).fold(f32::MAX, f32::min);
    if def.axles.is_empty() {
        return (-1.3, 2.6);
    }
    // a rotation point at (or in front of) the front axle is a file without one
    let rot = if def.axles.len() >= 2 && def.rot_pnt_long < front - 0.5 {
        def.rot_pnt_long
    } else {
        rear
    };
    (rot, (front - rot).max(0.8))
}

#[derive(Debug, Clone)]
pub struct AiBody {
    /// Between the outer axles (m).
    axles: f64,
    /// Front wheel angle (deg, + = right).
    pub steer: f32,
    loose: bool,
    /// How far it has slid and turned since it was hit (m, deg), and how fast it still does.
    offset: DVec2,
    velocity: DVec2,
    yaw: f64,
    yaw_rate: f64,
}

impl AiBody {
    pub fn new(def: &Vehicle) -> AiBody {
        let front = def.axles.iter().map(|a| a.long).fold(f32::MIN, f32::max);
        let rear = def.axles.iter().map(|a| a.long).fold(f32::MAX, f32::min);
        let axles = if def.axles.len() >= 2 {
            front - rear
        } else {
            rotation_point(def).1
        };
        AiBody {
            axles: axles as f64,
            steer: 0.0,
            loose: false,
            offset: DVec2::ZERO,
            velocity: DVec2::ZERO,
            yaw: 0.0,
            yaw_rate: 0.0,
        }
    }

    /// Give a loose vehicle a velocity impulse in world space. `closing_speed` is how fast the
    /// two came together along `direction`, `striker` the mass (kg) of the vehicle that hit
    /// this one, `mass` this one's: the change of speed is the impulse of the blow over this
    /// mass, (1 + e) m1 / (m1 + m2) v - the rigid model's restitution, given back only by a
    /// real blow (above 1 m/s). On its route the driver holds it.
    pub fn collision_impulse(
        &mut self,
        direction: DVec2,
        closing_speed: f32,
        striker: f32,
        mass: f32,
    ) -> f32 {
        if !self.loose
            || !direction.is_finite()
            || !closing_speed.is_finite()
            || !striker.is_finite()
            || !mass.is_finite()
            || closing_speed <= 0.0
            || striker <= 0.0
            || mass <= 0.0
        {
            return 0.0;
        }
        let e = if closing_speed > 1.0 {
            crate::rigid::RESTITUTION
        } else {
            0.0
        };
        let dv = (1.0 + e) * striker / (striker + mass) * closing_speed;
        self.velocity = (self.velocity + direction.normalize_or_zero() * dv as f64)
            .clamp_length_max(LOOSE_MAX_SPEED);
        dv
    }

    /// A plate of the body's length and width turns by 12 (r × n) Δv / (L² + W²) rad/s. Only
    /// a loose body turns: on its route the driver holds the heading.
    pub fn collision_spin(&mut self, lever: DVec2, direction: DVec2, delta_v: f32, width: f32) {
        if !self.loose || !lever.is_finite() || !direction.is_finite() || !delta_v.is_finite() {
            return;
        }
        let n = direction.normalize_or_zero();
        let length = self.axles.abs().max(1.0) + 1.5;
        let width = width.max(1.0) as f64;
        // (counter-clockwise positive, while the heading turns clockwise)
        let omega = 12.0 * (lever.x * n.y - lever.y * n.x) * delta_v as f64
            / (length * length + width * width);
        self.yaw_rate =
            (self.yaw_rate - omega.to_degrees()).clamp(-LOOSE_MAX_YAW_RATE, LOOSE_MAX_YAW_RATE);
    }

    pub fn set_loose(&mut self, loose: bool) {
        if self.loose && !loose {
            self.offset = DVec2::ZERO;
            self.velocity = DVec2::ZERO;
            self.yaw = 0.0;
            self.yaw_rate = 0.0;
        }
        self.loose = loose;
    }

    pub fn is_loose(&self) -> bool {
        self.loose
    }

    /// m/s on the ground: how fast a loose vehicle slides, on top of its own driving.
    pub fn impact_velocity(&self) -> DVec2 {
        self.velocity
    }

    /// How far a loose body has slid from where it was hit and how far it has turned (deg),
    /// `dt` on. Zero while it is not loose.
    pub fn slide(&mut self, dt: f32) -> (DVec2, f64) {
        if self.loose && dt > 0.0 {
            let steps = (dt / 0.015).ceil().clamp(1.0, 20.0) as usize;
            let step = (dt / steps as f32).min(0.25) as f64;
            for _ in 0..steps {
                let v = self.velocity.length();
                if v > 0.0 {
                    self.velocity -= self.velocity / v * (LOOSE_FRICTION * step).min(v);
                }
                self.offset += self.velocity * step;
                let r = self.yaw_rate;
                self.yaw_rate = r - r.signum() * (LOOSE_YAW_FRICTION * step).min(r.abs());
                self.yaw = (self.yaw + self.yaw_rate * step).rem_euclid(360.0);
            }
            self.offset = self.offset.clamp_length_max(LOOSE_MAX_OFFSET);
        }
        (self.offset, self.yaw)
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
    use super::*;
    use omsi_vehicle::Axle;

    fn golf() -> Vehicle {
        let mut v = Vehicle {
            mass: 1.0,
            moment_of_inertia: [1.49, 0.40, 1.56],
            cog_height: 0.4,
            rot_pnt_long: -1.304,
            inv_min_turn_radius: 0.1904,
            ..Default::default()
        };
        v.axles = vec![
            Axle {
                long: 1.21,
                max_width: 1.606,
                spring: 40.0,
                damper: 2.0,
                wheel_diameter: 0.503,
                ..Default::default()
            },
            Axle {
                long: -1.304,
                max_width: 1.606,
                spring: 50.0,
                damper: 2.0,
                wheel_diameter: 0.503,
                ..Default::default()
            },
        ];
        v
    }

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
        let mut body = AiBody::new(&golf());
        body.set_loose(true);
        let dv = body.collision_impulse(DVec2::new(1.0, 0.0), 10.0, 12_000.0, 1_000.0);
        assert!(dv > 9.0, "the car takes the bus's blow: {dv}");
        body.collision_spin(DVec2::new(0.0, 2.0), DVec2::new(1.0, 0.0), dv, 1.8);
        assert!(
            body.yaw_rate > 0.0,
            "hit at the front from the left, it turns clockwise"
        );
        for _ in 0..300 {
            body.slide(0.02);
        }
        assert!(
            body.velocity.length() < 1e-9,
            "stopped by its locked wheels"
        );
        let (slid, turned) = body.slide(0.0);
        assert!(slid.x > 5.0, "it slid off its path: {:.2} m", slid.x);
        assert!(turned > 10.0 && turned < 350.0, "turned {turned:.1} deg");
        for _ in 0..100 {
            body.slide(0.02);
        }
        assert_eq!(body.slide(0.0), (slid, turned), "nothing draws it back");
        body.set_loose(false);
        assert_eq!(body.slide(0.02), (DVec2::ZERO, 0.0), "cleared");
    }

    #[test]
    fn a_heavier_striker_gives_the_ai_a_stronger_blow() {
        let hit = |striker: f32| {
            let mut body = AiBody::new(&golf());
            body.set_loose(true);
            body.collision_impulse(DVec2::Y, 5.0, striker, 1_000.0)
        };
        assert!(hit(12_000.0) > hit(1_000.0));
    }

    #[test]
    fn a_car_on_its_route_is_held_by_its_driver() {
        let mut body = AiBody::new(&golf());
        assert_eq!(
            body.collision_impulse(DVec2::Y, 5.0, 12_000.0, 1_000.0),
            0.0
        );
        body.collision_spin(DVec2::new(0.0, 2.0), DVec2::new(1.0, 0.0), 5.0, 1.8);
        assert_eq!((body.velocity, body.yaw_rate), (DVec2::ZERO, 0.0));
        assert_eq!(body.slide(0.1), (DVec2::ZERO, 0.0));
    }
}
