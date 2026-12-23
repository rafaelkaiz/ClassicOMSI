//! The target speed and the pedals (§3.2, §3.5).

use super::path::PathSegment;
use super::vehicle::VehicleParams;

/// §3.2: the AI plans this much above the limit.
pub const OVER_LIMIT: f32 = 1.1;
/// §3.2: and this much more for the rowdiest driver.
pub const ROWDY_SHARE: f32 = 0.2;
/// §3.2: the speed a vehicle eases to at the end of the network (km/h).
pub const END_OF_NETWORK_KMH: f32 = 50.0;
/// §3.5: the vehicle aims to stop this far short (m).
pub const STOP_SHORT: f32 = 1.0;

/// §3.2 `TPathSegment.GetMaxSpeed` (0x712010), km/h. `maxspeed` is the map's.
pub fn max_speed(seg: &PathSegment, maxspeed: f32, kurven_a_max: f32, ignore_limits: bool) -> f32 {
    let mut v = match seg.typ {
        2 => 160.0,
        3 => 360.0,
        _ if ignore_limits => 200.0,
        _ => maxspeed,
    };
    if !ignore_limits {
        if let Some(limit) = seg.rule.speedlimit.filter(|l| *l > 0.0) {
            v = limit;
        }
    }
    let factor = if seg.curve.radius == 0.0 {
        10000.0
    } else {
        3.6 * (seg.curve.radius.abs() as f32).sqrt()
    };
    v = v.min(kurven_a_max.sqrt() * factor);
    if seg.v_temp_max > 0.0 {
        v = v.min(seg.v_temp_max);
    }
    v
}

/// §3.2 blocks E and T: the speed the vehicle plans on a path with that limit.
pub fn planned(limit: f32, rowdy_factor: f32) -> f32 {
    limit * OVER_LIMIT * (1.0 + ROWDY_SHARE * rowdy_factor)
}

/// §3.2 block T: the speed now that still brakes down to `v_next` (km/h) `d` metres on.
pub fn braking_curve(v_next: f32, ai_stdbrems: f32, d: f32) -> f32 {
    3.6 * ((v_next / 3.6).powi(2) + 2.0 * ai_stdbrems * d).sqrt()
}

/// §3.2: `_kurven_a_max` of the driving look ahead (0x7da2c3).
pub fn kurven_a_max_driving(mue: f32) -> f32 {
    (0.3 * 9.81 * mue).min(1.5)
}

/// §3.5 `ai_stdbrems` (0x7d952a..0x7d978d): the deceleration the AI plans with.
pub fn ai_stdbrems(p: &VehicleParams, tacho: f32, mue: f32, rowdy_factor: f32, eilig: bool) -> f32 {
    let t = tacho.abs() / 20.0 + 1.0;
    if eilig {
        return (9.81 * mue).min(t.min(3.0) * p.ai_brake_a_std);
    }
    let r = rowdy_factor.max(0.0);
    (9.81 * mue * (p.ai_brake_mue_exploit + (1.0 - p.ai_brake_mue_exploit) * r))
        .min(t.min(1.0 + rowdy_factor * p.ai_brake_a_rowvar) * p.ai_brake_a_std)
}

/// §3.5 (0x7da277): braking distance at the planned deceleration plus a second.
pub fn normbrakedist(tacho: f32, ai_stdbrems: f32) -> f32 {
    let v = tacho / 3.6;
    v * v / ai_stdbrems + v
}

/// §3.4 the closing factor (0x7156e0): how much further than the gap the vehicle drives
/// before it catches the other up. Speeds in m/s.
pub fn closing_factor(same_way: bool, v_other: f32, v_me: f32) -> f32 {
    let (v_me, v_other) = (v_me.abs(), v_other.abs());
    if v_me == 0.0 || v_other == 0.0 {
        return 1.0;
    }
    let closing = if same_way {
        v_me - v_other
    } else {
        v_me + v_other
    };
    let mut f = if closing <= 0.1 * v_me {
        10.0
    } else {
        v_me / closing
    };
    for v in [v_me, v_other] {
        if v < 5.0 {
            f = (1.0 - v / 5.0) + (v / 5.0) * f;
        }
    }
    f
}

/// §3.5 (0x7da3c8): the speed (km/h) that stops 1 m short of the free distance.
pub fn speed_for_freedist(freedist: f32, ai_stdbrems: f32) -> f32 {
    3.6 * ((freedist - STOP_SHORT).max(0.0) * ai_stdbrems).sqrt()
}

/// §3.5 (0x7db6f9): `PAI_Stop` after this tick.
pub fn stop_rule(stopped: bool, freedist: f32, kolltype: i32, v: f32) -> bool {
    if (freedist < 2.0 && kolltype >= 1) || v < 1.5 {
        true
    } else if freedist > 3.0 && v > 4.0 {
        false
    } else {
        stopped
    }
}

/// §3.5 (0x7db79e): slower while the direction of travel is askew (degrees).
pub fn askew_limit(v: f32, hdg_ist: f32, veloc: f32) -> f32 {
    if hdg_ist == 0.0 {
        return v;
    }
    v.min((200.0 / hdg_ist.abs()).max(10.0)).max(veloc)
}

/// `throttle` and `bremspedal`, both 0..1.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Pedals {
    pub throttle: f32,
    pub brake: f32,
}

/// §3.5: `q`, the speed against its target.
pub fn speed_ratio(tacho: f32, v: f32) -> f32 {
    if v < 1.0 { tacho } else { tacho / v }
}

/// §3.5 pedals (0x7db8ce..0x7dc57c) from `q`.
pub fn pedals(
    p: &VehicleParams,
    last: Pedals,
    q: f32,
    stopped: bool,
    eilig: bool,
    rowdy_factor: f32,
    dt: f32,
) -> Pedals {
    if stopped {
        return Pedals {
            throttle: 0.0,
            brake: p.ai_brake_final,
        };
    }
    let mut brake = (2.0 * (q - 1.05)).clamp(0.0, 0.7);
    let throttle = if brake < 0.1 {
        let t_max = if eilig {
            1.0
        } else {
            0.85 * (1.0 + 0.15 * rowdy_factor)
        };
        (10.0 * (1.0 - q)).clamp(0.0, t_max).min(last.throttle + dt)
    } else {
        0.0
    };
    if q > 2.0 {
        brake = 1.0;
    }
    Pedals { throttle, brake }
}

/// §3.10 step 3 (0x7df33a..0x7df48f): what the vehicle's script made of the pedals, summed
/// over the parts of the train. `drive`: the drive torque × 2 / the first axle's wheel
/// diameter (N, against the way of travel when negative); `brake`: the type's rolling
/// resistance, the script's brake force and every wheel's positive brake force (N); `mass`
/// in kg.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Forces {
    pub drive: f32,
    pub brake: f32,
    pub mass: f32,
}

impl Forces {
    /// The force along the way of travel (0x7df48f..0x7df503): at a standstill the brake
    /// only takes from the drive, never turns it round.
    pub fn net(&self, veloc: f32) -> f32 {
        if veloc == 0.0 {
            let f = self.drive - sign(self.drive) * self.brake;
            if sign(f) == sign(self.drive) { f } else { 0.0 }
        } else {
            self.drive - sign(veloc) * self.brake
        }
    }
}

fn sign(x: f32) -> f32 {
    if x > 0.0 {
        1.0
    } else if x < 0.0 {
        -1.0
    } else {
        0.0
    }
}

/// §3.10 step 3 (0x7df529..0x7df5ff): the speed after `dt` under the acceleration `a`
/// (m/s²). `mue` limits the change (not scaled by `dt`, as read); a change that is no
/// number comes out as the lower limit, as the comparisons of the executable leave it; a
/// change of sign stops at 0.
pub fn integrate(veloc: f32, a: f32, mue: f32, dt: f32) -> f32 {
    let limit = 9.81 * mue;
    let dv = a * dt;
    let dv = if dv.is_nan() {
        -limit
    } else {
        dv.clamp(-limit, limit)
    };
    let next = veloc + dv;
    if veloc != 0.0 && sign(next) != sign(veloc) {
        0.0
    } else {
        next
    }
}
