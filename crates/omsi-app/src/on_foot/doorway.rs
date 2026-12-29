//! The doors of a bus as a walker goes through them, at the walker's own pace.

use super::*;

/// Half the width of a doorway one walks through, and how far past its threshold the cabin's
/// own corridor still reaches (m).
const DOORWAY: f32 = 0.5;
const CORRIDOR: f32 = 0.3;

/// Where a step in or through a doorway ends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Doorway {
    /// Still in it: the point in the bus's frame and how far through it is (0 → 1).
    Within(glam::Vec2, f32),
    /// Out on the pavement: the point in the bus's frame.
    Out(glam::Vec2),
}

/// A walker's `step` from `at` through the doorway from the threshold `inside` to the place
/// `outside` (all in the bus's frame): at the walker's own pace, both ways. None when the step
/// is the cabin's, or the door is shut with the walker not in it yet.
pub(super) fn doorway_step(
    at: glam::Vec2,
    step: glam::Vec2,
    inside: glam::Vec2,
    outside: glam::Vec2,
    open: bool,
) -> Option<Doorway> {
    let way = outside - inside;
    let len = way.length();
    if len < 0.05 || step.length() < 1e-6 {
        return None;
    }
    let axis = way / len;
    let across = glam::Vec2::new(-axis.y, axis.x);
    let from = at - inside;
    let (along, aside) = (from.dot(axis), from.dot(across));
    if aside.abs() > DOORWAY + 0.1 || along < -0.6 || along > len + 0.2 {
        return None;
    }
    let heading = step.normalize().dot(axis);
    let deep = along > CORRIDOR + 0.01;
    if !deep && !(open && (heading > 0.5 || along > 0.0 && heading < -0.5)) {
        return None;
    }
    let along = along + step.dot(axis);
    if along <= 0.0 && heading < 0.0 {
        return None;
    }
    let aside = (aside + step.dot(across)).clamp(-DOORWAY, DOORWAY);
    let to = inside + axis * along + across * aside;
    Some(if along >= len && heading > 0.0 {
        Doorway::Out(to)
    } else {
        Doorway::Within(to, (along / len).clamp(0.0, 1.0))
    })
}

/// A walker inside `bus` at `local`: along its cabin, and out through its open doors.
pub(super) fn walk_aboard(
    f: &mut OnFoot,
    h: &Humans,
    world: Option<&crate::scene::World>,
    bus: BusId,
    local: glam::Vec3,
    dt64: f64,
) {
    let hd = h
        .cabin_world(bus, local)
        .map(|x| x.1)
        .unwrap_or(0.0)
        .to_radians();
    let (bf, br) = (
        DVec2::new(hd.sin(), hd.cos()),
        DVec2::new(hd.cos(), -hd.sin()),
    );
    let step = glam::Vec2::new((f.vel.dot(br) * dt64) as f32, (f.vel.dot(bf) * dt64) as f32);
    let origin = h.cabin_world(bus, local).map(|x| x.0).unwrap_or(f.pos);
    let to_cabin = |w: DVec3| {
        let d = w.truncate() - origin.truncate();
        local.truncate() + glam::Vec2::new(d.dot(br) as f32, d.dot(bf) as f32)
    };
    let through = h
        .cabin_doors(bus)
        .into_iter()
        .filter(|(inside, ..)| (inside.z - local.z).abs() < 1.2)
        .find_map(|(inside, outside, _, open)| {
            doorway_step(
                local.truncate(),
                step,
                inside.truncate(),
                to_cabin(outside),
                open,
            )
            .map(|to| (inside, outside, to))
        });
    if let Some((inside, outside, to)) = through {
        let ground = world
            .and_then(|w| w.walk_height_near(outside.x, outside.y, outside.z))
            .unwrap_or(outside.z);
        let floor = h.cabin_world(bus, inside).map_or(ground, |x| x.0.z);
        match to {
            Doorway::Within(to, part) => {
                let l = to.extend(inside.z + part * (ground - floor) as f32);
                f.pos = h.cabin_world(bus, l).map_or(f.pos, |x| x.0);
                f.inside = Some((bus, l));
            }
            Doorway::Out(to) => {
                let w = h
                    .cabin_world(bus, to.extend(inside.z))
                    .map_or(outside, |x| x.0);
                f.pos = DVec3::new(w.x, w.y, ground);
                f.inside = None;
                f.footing = None;
            }
        }
        f.lift = 0.0;
        f.vz = 0.0;
    } else if let Some((l, w)) = h.cabin_walk(bus, local, step) {
        f.pos = w;
        f.inside = Some((bus, l));
        f.lift = 0.0;
        f.vz = 0.0;
    }
}

/// A walker on the pavement who walks into an open door: up through the doorway.
pub(super) fn walk_in(f: &mut OnFoot, h: &Humans, dt64: f64) -> bool {
    // on the pavement at an open door, walking into it: up through the doorway
    let entered = h.bus_ids_near(f.pos, 25.0).into_iter().find_map(|bus| {
        h.cabin_doors(bus)
            .into_iter()
            .find_map(|(inside, outside, _, open)| {
                let (wi, hd) = h.cabin_world(bus, inside)?;
                let hd = hd.to_radians();
                let to_bus = |d: DVec2| {
                    glam::Vec2::new(
                        d.dot(DVec2::new(hd.cos(), -hd.sin())) as f32,
                        d.dot(DVec2::new(hd.sin(), hd.cos())) as f32,
                    )
                };
                if !open || (outside.z - f.pos.z).abs() > 1.2 {
                    return None;
                }
                let step = to_bus(f.vel * dt64);
                let way = to_bus(outside.truncate() - wi.truncate());
                let at = to_bus(f.pos.truncate() - wi.truncate());
                if step.dot(way) >= 0.0 {
                    return None;
                }
                match doorway_step(at, step, glam::Vec2::ZERO, way, open)? {
                    Doorway::Within(to, part) => {
                        let rise = part * (f.pos.z - wi.z) as f32;
                        Some((bus, inside + to.extend(rise)))
                    }
                    Doorway::Out(_) => None,
                }
            })
    });
    if let Some((bus, l)) = entered {
        f.pos = h.cabin_world(bus, l).map_or(f.pos, |x| x.0);
        f.inside = Some((bus, l));
        return true;
    }
    false
}
