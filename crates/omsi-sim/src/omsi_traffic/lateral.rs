//! Where the vehicle keeps across its lane and how it steers there (§3.3, §3.5).

use super::path::PathSegment;
use super::place::PathInfo;
use super::vehicle::VehicleParams;

/// §3.3: the body keeps this far inside its lane's edge (m).
pub const EDGE_MARGIN: f32 = 0.2;

/// §3.3 `GetXLeftMax` (0x71ce00): the leftmost place of the reference point on `seg`, for
/// a body driving it with (`reverse` false) or against it. In the path's x.
pub fn x_left_max(seg: &PathSegment, me: &PathInfo, reverse: bool) -> f32 {
    edge(seg, me, reverse, true)
}

/// §3.3 `GetXRightMax` (0x71cf2c).
pub fn x_right_max(seg: &PathSegment, me: &PathInfo, reverse: bool) -> f32 {
    edge(seg, me, reverse, false)
}

fn edge(seg: &PathSegment, me: &PathInfo, reverse: bool, left: bool) -> f32 {
    let half = seg.width / 2.0;
    let body = if left { -me.x_l } else { me.x_r };
    if half < EDGE_MARGIN + body {
        return seg.offset_x;
    }
    let out = half - body - EDGE_MARGIN;
    // (the body's left is the path's right when it drives against the path)
    if left != reverse {
        seg.offset_x - out
    } else {
        seg.offset_x + out
    }
}

/// §3.1 `RelPosError` (0x716c7a): −1 when the reference point is left of its lane, +1 right
/// of it, seen from the body.
pub fn rel_pos_error(seg: &PathSegment, me: &PathInfo) -> i8 {
    let half = seg.width / 2.0;
    let e = if me.path_pos.x < seg.offset_x - half {
        -1
    } else if me.path_pos.x > seg.offset_x + half {
        1
    } else {
        0
    };
    if me.reverse { -e } else { e }
}

/// §3.3 block O: the lateral shift a path of signed radius `r` (as driven; 0 straight) asks
/// for, with the lever `1.5 × z_F`.
pub fn curve_offset(r: f32, lever: f32, lht: bool) -> f32 {
    if r == 0.0 || (r < 0.0) != lht {
        return 0.0;
    }
    r.signum() * ((r * r + lever * lever).sqrt() - r.abs())
}

/// §3.3 block O: the weight of a path that reaches from `from` to `to` metres ahead of the
/// front (the integral of `1 − u` over its part within the lever).
pub fn curve_weight(from: f32, to: f32, lever: f32) -> f32 {
    let a = (to / lever).clamp(0.0, 1.0);
    let b = (from / lever).clamp(0.0, 1.0);
    (a - b) * (1.0 - (a + b) / 2.0)
}

/// §3.3 block AB (0x71bf39): the side of its lane where the vehicle sees further.
pub fn einordnen(present: f32, left: f32, right: f32, centre: f32) -> i8 {
    if centre > present {
        0
    } else if left > present {
        -1
    } else if right > present {
        1
    } else {
        0
    }
}

/// §3.3 the target x (0x7da4c6..0x7da596), before the curve offset.
pub fn target_x(seg: &PathSegment, me: &PathInfo) -> f32 {
    match (me.blinker, me.einordnen) {
        (2, _) => x_left_max(seg, me, me.reverse),
        (3, _) => x_right_max(seg, me, me.reverse),
        (_, -1) => x_left_max(seg, me, me.reverse),
        (_, 1) => x_right_max(seg, me, me.reverse),
        _ => seg.offset_x,
    }
}

/// §3.5 "held back sideways" (0x7dbb54): the target x beside a user vehicle. Returns the
/// target and whether it is still more than 0.5 m away.
pub fn held_back(me: &PathInfo, soll_x: f32, last_soll_x: f32) -> (f32, bool) {
    let x = me.path_pos.x;
    let (to_left, to_right, margin) = if me.reverse {
        (me.rightfree, me.leftfree, 2.0)
    } else {
        (me.leftfree, me.rightfree, 1.0)
    };
    let mut soll = soll_x;
    if x - soll > to_left {
        soll = (x - to_left + margin).min(last_soll_x);
    } else if soll - x > to_right {
        soll = (x + to_right - margin).max(last_soll_x);
    }
    let held = soll != soll_x && (soll - x).abs() > 0.5;
    (soll, held)
}

/// The steering state of §3.5; angles in degrees.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Steering {
    pub hdg_soll: f32,
    /// The direction of travel relative to the path.
    pub hdg_ist: f32,
    pub inv_lenk_r_soll: f32,
    pub inv_lenk_r_ist: f32,
    pub x_diff: f32,
    /// `PAI_approaching_busstop` (§5.6): steps 2, 5 and 7 differ.
    pub approaching_busstop: bool,
}

/// §3.5 steering (0x7dc0dc..0x7dcb18), steps 2 to 8.
/// `v` is the target speed and `tacho` the present one (km/h), `veloc` m/s.
#[allow(clippy::too_many_arguments)]
pub fn steer(
    st: &mut Steering,
    p: &VehicleParams,
    seg: &PathSegment,
    me: &PathInfo,
    soll_x: f32,
    v: f32,
    tacho: f32,
    dt: f32,
) {
    let s = if me.reverse { -1.0 } else { 1.0 };
    let x = me.path_pos.x;
    st.x_diff = soll_x - x;
    if !st.approaching_busstop {
        st.x_diff -= s * st.hdg_ist.to_radians().sin() * p.front;
    }
    st.hdg_soll = st.x_diff.signum()
        * s
        * (20.0 * st.x_diff.abs())
            .min(20.0)
            .min(4000.0 / me.veloc.abs().max(1.0).powi(2));
    if matches!(p.vehtype, 2 | 3) {
        st.hdg_ist = 0.0;
        return;
    }
    let d = (st.hdg_soll - st.hdg_ist).clamp(-80.0, 80.0);
    let big_v = if st.approaching_busstop {
        tacho.abs()
    } else {
        tacho.abs().max(v)
    };
    let k = if big_v == 0.0 {
        p.inv_min_radius
    } else {
        (20.0 / (big_v * big_v)).min(p.inv_min_radius)
    };
    st.inv_lenk_r_soll =
        d.signum() * (d.abs().to_radians().tan() / (p.front - p.rot_pnt_long)).min(k);
    let r = seg.curve.radius as f32;
    let curvature = if r == 0.0 { 0.0 } else { s / (r - x) };
    st.inv_lenk_r_soll += curvature;
    st.inv_lenk_r_ist = st.inv_lenk_r_soll;
    if st.approaching_busstop && st.hdg_ist.abs() > 10.0 && d.abs() > 10.0 && st.hdg_ist * d < 0.0 {
        st.hdg_ist = st.hdg_soll;
    }
    st.hdg_ist += (st.inv_lenk_r_ist - curvature) * me.veloc * dt * 180.0 / std::f32::consts::PI;
}
