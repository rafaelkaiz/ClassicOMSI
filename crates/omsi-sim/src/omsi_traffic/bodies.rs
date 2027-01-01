//! Bodies ahead (§3.4): block P on the path occupancy, block V on the player's vehicles.

use glam::DVec2;

use super::lateral::{x_left_max, x_right_max};
use super::look::{LookAhead, PathStep};
use super::network::Network;
use super::path::{GroupId, GroupKind};
use super::place::{ActorId, Actors, Driver, PathInfo, Pose};
use super::speed::closing_factor;

/// §3.4: a body that changes lane widens its box only for those within this speed (m/s).
const WIDEN_SPEED: f32 = 20.0 / 3.6;
/// §3.4: an emergency vehicle pushes on what is this near ahead (m).
pub const PUSH_REACH: f32 = 50.0;
/// §3.4: a pushed vehicle passes the push on this far (m).
pub const PUSH_ON_REACH: f32 = 30.0;

/// What block P carries along the walk besides the free distances.
#[derive(Debug, Clone, PartialEq)]
pub struct BodiesState {
    /// The spline group whose bodies on every lane were already looked at (ebp−0x1ac).
    pub seen_group: Option<GroupId>,
    /// Nothing is beside the vehicle (ebp−0x1db, §3.8).
    pub nothing_beside: bool,
    /// The target speed (km/h), lowered beside a body.
    pub v: f32,
    /// Vehicles an emergency vehicle pushes on: their `getrieben_von_einsatz`.
    pub pushes: Vec<(ActorId, f32)>,
    pub siren: bool,
    pub ai_stdbrems: f32,
    pub dt: f32,
    pub ped: bool,
}

fn indicates_left(blinker: u8) -> bool {
    matches!(blinker, 2 | 4)
}

fn indicates_right(blinker: u8) -> bool {
    matches!(blinker, 3 | 4)
}

/// The span `lo..hi` widened by its own width toward the body's indicator; the body's
/// left is the path's right when it drives against the path.
fn widened(lo: f32, hi: f32, blinker: u8, reverse: bool) -> (f32, f32) {
    let w = hi - lo;
    let (left, right) = (indicates_left(blinker), indicates_right(blinker));
    let (to_min, to_max) = if reverse {
        (right, left)
    } else {
        (left, right)
    };
    (
        if to_min { lo - w } else { lo },
        if to_max { hi + w } else { hi },
    )
}

/// §3.4 block P (0x718b54..0x71a534) for one path of the walk.
pub fn bodies_on_path(
    net: &Network,
    actors: &(impl Actors + ?Sized),
    me: &PathInfo,
    step: &PathStep,
    st: &mut BodiesState,
    out: &mut LookAhead,
) {
    let seg = net.path(step.id).unwrap();
    let Some(group) = net.group(seg.group) else {
        return;
    };
    let all_lanes = group.kind == GroupKind::Spline && st.seen_group != Some(seg.group);
    // (the copy's place on this path)
    let my_z = if step.reverse {
        step.length + step.d + me.z_f
    } else {
        -(step.d + me.z_f)
    };
    let centre = seg.offset_x;
    let xs = [
        step.x,
        x_left_max(seg, me, step.reverse),
        x_right_max(seg, me, step.reverse),
        centre,
    ];
    let changing = me.spurwechsel != 0 || me.rel_pos_error != 0;
    for occ in &group.occupancy {
        if occ.actor == me.id {
            continue;
        }
        let Some(b) = actors.info(occ.actor) else {
            continue;
        };
        if occ.path != step.id && !all_lanes {
            if group.kind == GroupKind::Object && seg.crosses(occ.path) && b.on_crossing {
                crossing_body(me, b, st, out);
            }
            continue;
        }
        let same_way = b.reverse == step.reverse;
        if st.ped && !same_way {
            continue;
        }
        let (mut bmin, mut bmax) = (occ.xmin, occ.xmax);
        if same_way
            && (b.veloc - me.veloc).abs() < WIDEN_SPEED
            && (b.spurwechsel != 0 || b.rel_pos_error != 0 || b.veh_type == Driver::Player)
        {
            (bmin, bmax) = widened(bmin, bmax, b.blinker, b.reverse);
        }
        let in_way = xs.map(|x| {
            let (lo, hi) = if step.reverse {
                (x - me.x_r, x - me.x_l)
            } else {
                (x + me.x_l, x + me.x_r)
            };
            let (lo, hi) = if changing {
                widened(lo, hi, me.blinker, step.reverse)
            } else {
                (lo, hi)
            };
            bmin < hi && bmax > lo
        });
        let [present, left, right, mid] = in_way;
        // (0x7193af..0x7193d1: a body in the way at none of the four places is not looked at)
        if !(present || left || right || mid) {
            continue;
        }
        // (0x719426..0x71957a: alongside, and its reference point the one further on)
        let further = if b.path_pos.z == my_z {
            b.id > me.id
        } else {
            (b.path_pos.z > my_z) != step.reverse
        };
        if my_z > occ.zmin - me.z_f && my_z < occ.zmax + me.z_f && further {
            let (lo, hi) = if step.reverse {
                (xs[0] - me.x_r, xs[0] - me.x_l)
            } else {
                (xs[0] + me.x_l, xs[0] + me.x_r)
            };
            let overlaps = hi > occ.xmin && lo < occ.xmax;
            beside(me, b, overlaps, in_way, st, out);
            continue;
        }
        let mut gap = if step.reverse {
            my_z - me.z_f - occ.zmax
        } else {
            occ.zmin - my_z - me.z_f
        };
        // (0x719950..0x719a16: one that comes the other way is not taken below 0 by it)
        if !same_way && gap > 0.0 {
            gap = (gap - (b.z_f - b.z_b)).max(0.0);
        }
        let eff = gap * closing_factor(same_way, b.veloc, me.veloc);
        // (0x719a9d: what lies beyond the free distance changes nothing)
        if eff > out.freedist {
            continue;
        }
        if eff > 0.0 {
            if present {
                out.freedist = eff;
                out.kolltype = 1;
                out.held_by = ("body ahead", b.id.0);
                push_on(me, b, gap, st);
            }
            if left || b.blinker != 3 {
                out.free_left = eff;
            }
            if right || b.blinker != 2 {
                out.free_right = eff;
            }
            if mid {
                out.free_centre = eff;
            }
        } else if eff > -1.0 {
            if present {
                out.freedist = -1.0;
                out.kolltype = if b.id < me.id { 1 } else { 0 };
                out.held_by = ("body touching", b.id.0);
            }
            if left {
                out.free_left = -1.0;
            }
            if right {
                out.free_right = -1.0;
            }
            if mid {
                out.free_centre = -1.0;
            }
        }
    }
    st.seen_group = Some(seg.group);
}

/// §3.4 "beside the vehicle" (0x719426..0x71989e); `overlaps`: the two boxes as they are
/// overlap across the path.
fn beside(
    me: &PathInfo,
    b: &PathInfo,
    overlaps: bool,
    in_way: [bool; 4],
    st: &mut BodiesState,
    out: &mut LookAhead,
) {
    let [present, left, right, _] = in_way;
    if overlaps && !st.ped {
        if present {
            out.freedist = 0.0;
            out.kolltype = 1;
            out.held_by = ("body beside overlaps", b.id.0);
        }
        if left {
            out.free_left = 0.0;
        }
        if right {
            out.free_right = 0.0;
            // (0x719709 tests the right edge again for the centre)
            out.free_centre = 0.0;
        }
    } else {
        st.nothing_beside = false;
        // (km/h against m/s, as read)
        st.v =
            st.v.min((b.veloc - 10.0).max(5.0))
                .max((1.0 - st.dt * st.ai_stdbrems / 1000.0) * me.veloc);
    }
}

/// §3.4 emergency vehicles push on (0x719b84).
fn push_on(me: &PathInfo, b: &PathInfo, gap: f32, st: &mut BodiesState) {
    if me.emergency && gap < PUSH_REACH {
        st.pushes.push((b.id, gap));
        st.siren = true;
    } else if me.pushed >= 0.0 && gap < PUSH_ON_REACH {
        st.pushes.push((b.id, me.pushed + gap));
        st.siren = true;
    }
}

/// §3.4 a body on a crossing path, in that path's crossing stretch (0x719e8e..0x71a52a).
fn crossing_body(me: &PathInfo, b: &PathInfo, st: &mut BodiesState, out: &mut LookAhead) {
    let (bx, bz) = me.pose.local(b.pose.pos);
    let (mx, mz) = b.pose.local(me.pose.pos);
    // (0x71a3f8: each one's place in the other's frame, multiplied)
    let facing = bx * mx + bz * mz;
    let dist = (bx * bx + bz * bz).sqrt() as f32;
    let (bx, bz, mz) = (bx as f32, bz as f32, mz as f32);
    let gap = dist - b.radius - me.drehpunkt - me.z_f;
    if gap > out.freedist || mz > 0.0 {
        return;
    }
    if st.ped && (dist == 0.0 || mz / dist >= -0.5) {
        return;
    }
    if bx < me.x_l - b.radius - 0.5 && me.blinker != 2 {
        return;
    }
    if bx > me.x_r + b.radius + 0.5 && me.blinker != 3 {
        return;
    }
    // (0x71a0d7..0x71a145: B's speed toward the vehicle, which is behind it: above 0 only
    // while B goes backwards)
    let toward = if dist > 0.0 { b.veloc * mz / dist } else { 0.0 };
    let eff = gap * closing_factor(true, toward, me.veloc);
    if bz > 0.0 {
        out.freedist = eff;
        out.lower_all(eff);
        out.kolltype = 1;
        out.held_by = ("body on another path", b.id.0);
        push_on(me, b, gap, st);
    } else if bz < 0.0 && eff < 0.0 && b.id < me.id && facing < 0.0 {
        out.lower_all(-1.0);
        out.kolltype = 0;
        out.held_by = ("body on another path touching", b.id.0);
    }
}

/// A vehicle the player drives, as block V sees it (§3.4).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UserVehicle {
    pub pose: Pose,
    pub x_l: f32,
    pub x_r: f32,
    pub z_b: f32,
    pub z_f: f32,
    /// Forward speed (m/s).
    pub veloc: f32,
    pub blinker: u8,
    /// It is on a spline's path (not on an object's path or off the network).
    pub on_spline_path: bool,
}

/// A box in the horizontal plane: centre, the direction of its length, half extents.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FlatBox {
    pub centre: DVec2,
    pub axis: DVec2,
    pub half_length: f64,
    pub half_width: f64,
}

impl FlatBox {
    fn corners(&self) -> [DVec2; 4] {
        let side = DVec2::new(self.axis.y, -self.axis.x);
        let (l, w) = (self.axis * self.half_length, side * self.half_width);
        [
            self.centre + l + w,
            self.centre + l - w,
            self.centre - l - w,
            self.centre - l + w,
        ]
    }

    /// Whether the two boxes overlap (separating axes).
    pub fn intersects(&self, other: &FlatBox) -> bool {
        let (a, b) = (self.corners(), other.corners());
        for box_ in [self, other] {
            for axis in [box_.axis, DVec2::new(box_.axis.y, -box_.axis.x)] {
                let span = |c: &[DVec2; 4]| {
                    c.iter()
                        .map(|p| p.dot(axis))
                        .fold((f64::MAX, f64::MIN), |(lo, hi), d| (lo.min(d), hi.max(d)))
                };
                let ((alo, ahi), (blo, bhi)) = (span(&a), span(&b));
                if ahi < blo || bhi < alo {
                    return false;
                }
            }
        }
        true
    }
}

/// §3.6 `CalcAICheckBoxes` (0x7dd31c): `AI_OBB_Large` and `AI_OBB_Small` in the vehicle's
/// own frame (x right, y ahead), ahead of its front.
pub fn check_boxes(
    me: &PathInfo,
    tacho: f32,
    ai_stdbrems: f32,
    inv_lenkradius: f32,
) -> (FlatBox, FlatBox) {
    let v = tacho / 3.6;
    let lens = [v * v / (2.0 * ai_stdbrems) + 1.5, v * v / 10.0 + 1.4];
    let half_w = (me.x_r - me.x_l) / 2.0;
    let mid_x = (me.x_r + me.x_l) / 2.0;
    let make = |len: f32| {
        if inv_lenkradius == 0.0 {
            return FlatBox {
                centre: DVec2::new(mid_x as f64, (me.z_f + len / 2.0) as f64),
                axis: DVec2::Y,
                half_length: (len / 2.0 * 1.1) as f64,
                half_width: (half_w * 1.1) as f64,
            };
        }
        let r = 1.0 / inv_lenkradius;
        let c = DVec2::new(r as f64, me.drehpunkt as f64);
        // (the front corner on the outside of the turn)
        let a = DVec2::new(if r > 0.0 { me.x_l } else { me.x_r } as f64, me.z_f as f64);
        let r_c = (c - a).length();
        let width = r_c - r.abs() as f64 + half_w as f64;
        let half_len = ((me.z_f - me.z_b) / 2.0) as f64;
        let len = len as f64 + 2.0 * half_w as f64 * (half_len - me.drehpunkt as f64) / r_c;
        let radial = (a - c) / r_c;
        let turn = r.signum() as f64;
        let axis = DVec2::new(-radial.y, radial.x) * -turn;
        let centre = a + axis * (len / 2.0) - radial * (width / 2.0);
        FlatBox {
            centre,
            axis,
            half_length: len / 2.0 * 1.1,
            half_width: width / 2.0 * 1.1,
        }
    };
    (make(lens[0]), make(lens[1]))
}

/// A box of the vehicle's frame put in the world.
fn to_world(pose: &Pose, b: &FlatBox) -> FlatBox {
    let (s, c) = pose.heading.sin_cos();
    let turn = |p: DVec2| DVec2::new(p.x * c + p.y * s, -p.x * s + p.y * c);
    FlatBox {
        centre: pose.pos.truncate() + turn(b.centre),
        axis: turn(b.axis),
        ..*b
    }
}

fn user_box(u: &UserVehicle) -> FlatBox {
    to_world(
        &u.pose,
        &FlatBox {
            centre: DVec2::new(
                ((u.x_l + u.x_r) / 2.0) as f64,
                ((u.z_b + u.z_f) / 2.0) as f64,
            ),
            axis: DVec2::Y,
            half_length: ((u.z_f - u.z_b) / 2.0) as f64,
            half_width: ((u.x_r - u.x_l) / 2.0) as f64,
        },
    )
}

/// §3.4 block V (0x7157e0): one of the player's vehicles against the looking vehicle.
/// Lowers `leftfree` and `rightfree` of `me` and the free distances.
pub fn user_vehicle(
    me: &mut PathInfo,
    u: &UserVehicle,
    boxes: &(FlatBox, FlatBox),
    out: &mut LookAhead,
) {
    let ub = user_box(u);
    let hit_l = to_world(&me.pose, &boxes.0).intersects(&ub);
    let hit_s = to_world(&me.pose, &boxes.1).intersects(&ub);
    let (sh, ch) = u.pose.heading.sin_cos();
    let v_o = u.veloc * (u.pose.heading - me.pose.heading).cos() as f32;
    let rel = v_o - me.veloc;
    for pass in 0..2 {
        let (mut xl, mut xr) = (u.x_l, u.x_r);
        if pass == 1 {
            (xl, xr) = widened(xl, xr, u.blinker, false);
        }
        // (rear left, rear right, front left, front right in the looking vehicle's frame)
        let corners = [(xl, u.z_b), (xr, u.z_b), (xl, u.z_f), (xr, u.z_f)].map(|(x, z)| {
            let (x, z) = (x as f64, z as f64);
            let w = u.pose.pos + glam::DVec3::new(x * ch + z * sh, -x * sh + z * ch, 0.0);
            let (lx, lz) = me.pose.local(w);
            (lx as f32, lz as f32)
        });
        let fold = |f: fn(f32, f32) -> f32, pick: fn(&(f32, f32)) -> f32, init: f32| {
            corners.iter().map(pick).fold(init, f)
        };
        let (min_x, max_x) = (
            fold(f32::min, |c| c.0, f32::MAX),
            fold(f32::max, |c| c.0, f32::MIN),
        );
        let (min_z, max_z) = (
            fold(f32::min, |c| c.1, f32::MAX),
            fold(f32::max, |c| c.1, f32::MIN),
        );
        let same_way = corners[2].1 > corners[0].1 && corners[3].1 > corners[1].1;
        let stretch = 2.0 * rel.abs() / 3.6;
        let (rear, front) = if rel >= 0.0 {
            (stretch, 0.0)
        } else {
            (0.0, stretch)
        };
        if max_x >= me.x_l - 3.0
            && min_x <= me.x_r + 3.0
            && (pass == 0 || same_way)
            && min_z < me.z_f + 5.0 + front
            && max_z > me.z_b - 5.0 - rear
        {
            if min_x < me.x_l {
                me.leftfree = me.leftfree.min((max_x - me.x_l).abs());
            }
            if max_x > me.x_r {
                me.rightfree = me.rightfree.min((min_x - me.x_r).abs());
            }
        }
        let ahead = (max_x > me.x_l && min_x < me.x_r && max_z > me.z_f) || hit_s;
        if !ahead || !(same_way || (pass == 0 && hit_l && !u.on_spline_path)) {
            continue;
        }
        let mut gap = (min_z - me.z_f).max(0.0);
        if hit_s && gap < 2.0 {
            gap = 0.0;
        }
        gap *= closing_factor(v_o >= 0.0, v_o, me.veloc);
        if gap < out.freedist && (pass == 0 || gap > 0.7 * me.normbrakedist) {
            out.lower_all(gap);
            out.kolltype = 1;
        }
    }
}
