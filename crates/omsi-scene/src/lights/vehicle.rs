//! Vehicle lamp sprites and the lights that illuminate the road.

use glam::{DVec3, Vec3};
use omsi_render::{Beam, Corona, PointLight};
use omsi_sim::VehicleInstance;

/// How far the classic picture's headlight is followed (m), at most: Omsi.exe gives its
/// Direct3D spot four times the declared range, where its light has long gone (the stock low
/// beam's, range 100, is down to 3 per cent of the bumper's at 45 m), and a light that far
/// would take a place in every light-grid cell of the street.
const VANILLA_SPOT_REACH: f32 = 150.0;

/// How far another vehicle's beam is followed (m).
const TRAFFIC_BEAM_REACH: f32 = 75.0;

/// Coronas and point lights of one vehicle in its current state.
pub fn vehicle_lights(
    v: &VehicleInstance,
    coronas: &mut Vec<Corona>,
    lights: &mut Vec<PointLight>,
    // the player's vehicle: Omsi.exe lights the road by its [spotlight] alone (light 3)
    player: bool,
    // a beam a headlamp, not Omsi.exe's one spot
    beams: bool,
    fades: &parking_lot::Mutex<CookieFades>,
) {
    let ty = &v.ty;
    // def index → loaded mesh index (animation transform)
    let value_of = |name: &str| -> f32 {
        let t = name.trim();
        if let Ok(x) = t.parse::<f32>() {
            return x;
        }
        v.var(t).unwrap_or(0.0)
    };
    let mesh_xf = |def_index: usize| -> glam::Mat4 {
        match ty.meshes.iter().position(|m| m.def_index == def_index) {
            Some(i) => v.mesh_local_transform(i),
            None => v.body_rotation(),
        }
    };
    crate::vehicle_model_lights_extend(
        &ty.model,
        &mesh_xf,
        v.position,
        &value_of,
        &v.light_fade,
        coronas,
    );
    // An articulated vehicle is one visual bus, but its rear section has its own
    // `[light_enh_2]`/corona declarations and animated meshes.  The old collector only
    // visited the leading section, which made rear lamps, destination lights and section-
    // local headlights appear dead even though the coupled part was rendered correctly.
    // (a train car running its own scripts reads its own copy of the variables: its head
    // and tail lamps are its own, see `omsi_sim::vehicle::CarRun`)
    for t in &v.trailers {
        let part_mesh_xf = |def_index: usize| -> glam::Mat4 {
            match t.ty.meshes.iter().position(|m| m.def_index == def_index) {
                Some(i) => t.mesh_local_transform(i),
                None => t.body_rotation(),
            }
        };
        let car_value =
            |name: &str| -> f32 { t.run_var(name.trim()).unwrap_or_else(|| value_of(name)) };
        crate::vehicle_model_lights_extend(
            &t.ty.model,
            &part_mesh_xf,
            t.position,
            &car_value,
            &t.light_fade,
            coronas,
        );
    }
    let body = v.body_rotation();
    // headlights: the spotlight selected by Spot_Select
    // (OMSI_SPOT_SELECT=n: that spotlight on, for checking the headlights in a picture)
    let forced = omsi_cfg::flags::OMSI_SPOT_SELECT
        .var()
        .and_then(|s| s.trim().parse::<f32>().ok());
    if let Some(sel) = forced.or_else(|| v.var("Spot_Select")).filter(|_| player) {
        if sel >= 0.0 {
            if let Some(sp) = ty.model.spotlights.get(sel as usize) {
                let vals = sp.values;
                let dl = Vec3::new(vals[3], vals[4], vals[5]).normalize_or_zero();
                let d = body.transform_vector3(dl).normalize_or_zero();
                let origins = spot_origins(
                    &ty.model,
                    ty.def.bounding_box,
                    &vals,
                    &v.light_fade,
                    &value_of,
                );
                // Omsi.exe's one spot, the player's, where the
                // [spotlight] puts it (its light leaves from the vehicle's face, see
                // `push_classic_spot`) - wherever that is: the Karosa B951's full beams stand
                // 5 m up, over its roof
                let total: f32 = origins.iter().map(|o| o.1).sum();
                if beams {
                    let slope = body.transform_vector3(Vec3::Y).z;
                    let beam = if dl.y <= 0.3 {
                        Beam::Whole
                    } else if dipped(&ty.model.spotlights, &vals) {
                        Beam::Dipped { slope }
                    } else {
                        Beam::High { slope }
                    };
                    for (at, share) in &origins {
                        let at = v.position + body.transform_point3(*at).as_dvec3();
                        push_classic_spot(lights, at, d, &vals, *share, at, true);
                        if let Some(l) = lights.last_mut() {
                            l.beam = Some(beam);
                        }
                    }
                } else if total > 0.0 {
                    let face = origins.iter().map(|(at, share)| *at * *share).sum::<Vec3>() / total;
                    let at = Vec3::new(vals[0], face.y, vals[2]);
                    let source = v.position
                        + body
                            .transform_point3(Vec3::new(vals[0], vals[1], vals[2]))
                            .as_dvec3();
                    push_classic_spot(
                        lights,
                        v.position + body.transform_point3(at).as_dvec3(),
                        d,
                        &vals,
                        1.0,
                        source,
                        true,
                    );
                }
            }
        }
    }
    // [spotlight_2] (ClassicOMSI): every spot its variable switches on, the leading vehicle's
    // and its sections', where it is declared - a pair mirrored across the vehicle's axis
    // unless its flag keeps the one lamp - and as bright as a [spotlight] of its colour,
    // shared between the pair, times the variable (0..1)
    let parts = std::iter::once((&ty.model, v.position, body)).chain(
        v.trailers
            .iter()
            .map(|t| (&t.ty.model, t.position, t.body_rotation())),
    );
    for (model, origin, rot) in parts {
        for sp in &model.spotlights_2 {
            for (pos, dir, share) in spotlight_2_lamps(sp, value_of(sp.variable.as_str())) {
                let at = origin + rot.transform_point3(pos).as_dvec3();
                let d = rot.transform_vector3(dir).normalize_or_zero();
                push_classic_spot(lights, at, d, &sp.values, share, at, false);
            }
        }
    }
    // [spotlight_cookie] (ClassicOMSI): lamps with a beam of their own width and height, the
    // leading vehicle's and its sections'
    let parts = std::iter::once((&ty.model, v.position, body)).chain(
        v.trailers
            .iter()
            .map(|t| (&t.ty.model, t.position, t.body_rotation())),
    );
    for (part, (model, origin, rot)) in parts.enumerate() {
        for (k, c) in model.spotlight_cookies.iter().enumerate() {
            let key = (v as *const VehicleInstance as usize, part, k);
            let on = cookie_fade(
                &mut fades.lock(),
                key,
                value_of(c.variable.as_str()).clamp(0.0, 1.0),
                c.fade,
            );
            if on <= 0.0 {
                continue;
            }
            let turn = |name: &Option<String>| name.as_deref().map_or(0.0, |n| value_of(n));
            for (pos, local, share) in cookie_lamps(c, turn(&c.yaw), turn(&c.pitch))
                .iter()
                .copied()
            {
                let at = origin + rot.transform_point3(pos).as_dvec3();
                let d = rot.transform_vector3(local).normalize_or_zero();
                push_cookie(lights, at, d, c, on * share);
            }
        }
    }
    // [interiorlight]s light only the meshes listing them and the passengers (per-instance
    // term, see MeshProps::interior); they do not shine on the outside world.
    let _ = &ty.model.interior_lights;
}

/// The stock buses and nearly every other declare the dipped and the high beam alike but for their
/// range: 100 to 300 and 450 or more. Up to 400 it is the dipped one, unless none is longer.
fn dipped(spots: &[omsi_model::Spotlight], vals: &[f32; 12]) -> bool {
    vals[9] <= 400.0 && (spots.len() == 1 || spots.iter().any(|s| s.values[9] > vals[9]))
}

fn spot_origins(
    model: &omsi_model::Model,
    bounding_box: Option<[f32; 6]>,
    vals: &[f32; 12],
    fades: &[f32],
    value_of: &dyn Fn(&str) -> f32,
) -> Vec<(Vec3, f32)> {
    let dl = Vec3::new(vals[3], vals[4], vals[5]).normalize_or_zero();
    if dl.y > 0.3 {
        let lamps = spot_headlamps(model, fades, value_of);
        if !lamps.is_empty() {
            return lamps;
        }
    }
    // D3D's spot is only a direction: the stock NL202 puts it 3.8 m behind its
    // nose, where the real one lit the dashboard and the windscreen from inside.
    // It shines from the vehicle's front (or rear) face at its own height. The face
    // is where the model's lamps ([light_enh], [light_enh_2]) reach furthest: the
    // AA-FR Agora's spot sits 4 m behind its headlamps, and moved at most 1.5 m it
    // still shone from inside the bus onto its own front. (Within the bounding box;
    // without lamps, the box alone, by at most 1.5 m: a box grown by mirrors, a
    // coupling or a mod's odd bounds threw the light well ahead of the bus.)
    let mut apex = Vec3::new(vals[0], vals[1], vals[2]);
    let lamps: Vec<[f32; 3]> = model
        .meshes
        .iter()
        .flat_map(|m| {
            m.light_enh
                .iter()
                .map(|l| l.pos)
                .chain(m.light_enh_2.iter().map(|l| l.pos))
        })
        .collect();
    let nose = lamps.iter().map(|l| l[1]).reduce(f32::max);
    let tail = lamps.iter().map(|l| l[1]).reduce(f32::min);
    let bb = bounding_box.map(|bb| (bb[4] + bb[1] * 0.5, bb[4] - bb[1] * 0.5));
    if dl.y > 0.3 {
        let face = match (nose.filter(|n| *n > apex.y), bb) {
            (Some(n), Some((front, _))) => Some(n.min(front)),
            (Some(n), None) => Some(n),
            (None, Some((front, _))) => Some(front.min(apex.y + 1.5)),
            (None, None) => None,
        };
        if let Some(face) = face.filter(|f| *f > apex.y) {
            apex.y = face + 0.05;
        } else if let Some(n) = nose.filter(|n| *n + 0.05 < apex.y) {
            // (a spot ahead of the lamps, the Grand Paris-Moulon Citaro's 55 cm: back onto them)
            apex.y = n + 0.05;
        }
    } else if dl.y < -0.3 {
        let face = match (tail.filter(|t| *t < apex.y), bb) {
            (Some(t), Some((_, rear))) => Some(t.max(rear)),
            (Some(t), None) => Some(t),
            (None, Some((_, rear))) => Some(rear.max(apex.y - 1.5)),
            (None, None) => None,
        };
        if let Some(face) = face.filter(|f| *f < apex.y) {
            apex.y = face - 0.05;
        } else if let Some(t) = tail.filter(|t| *t - 0.05 > apex.y) {
            apex.y = t - 0.05;
        }
    }
    // One spot on the vehicle's axis threw one narrow beam: it is split into one
    // per headlamp on that face (within 35 cm of it), as far apart as the mean of
    // their distances from the axis (the outermost are indicators and position
    // lamps). The Agora's headlamps are 1.8 to 2.4 m apart.
    let half_width = bounding_box.map_or(1.25, |bb| (bb[0] * 0.5).min(1.25));
    let on_face: Vec<f32> = lamps
        .iter()
        .filter(|l| (dl.y > 0.3 || dl.y < -0.3) && (l[1] - apex.y).abs() < 0.35)
        .map(|l| (l[0] - apex.x).abs())
        .collect();
    let spread = (on_face.iter().sum::<f32>() / on_face.len().max(1) as f32).min(half_width);
    let sides: &[f32] = if spread > 0.1 { &[-1.0, 1.0] } else { &[0.0] };
    sides
        .iter()
        .map(|side| (apex + Vec3::X * spread * side, 1.0 / sides.len() as f32))
        .collect()
}

/// A `[spotlight_cookie]`'s direction in its vehicle's frame (x right, y ahead, z up),
/// turned by its yaw variable (degrees, to the right about the vehicle's up axis) and then
/// its pitch variable (degrees, up about the lamp's own horizontal axis): a cornering lamp,
/// a levelling one.
fn cookie_direction(dir: Vec3, yaw_deg: f32, pitch_deg: f32) -> Vec3 {
    let d = dir.normalize_or_zero();
    if d == Vec3::ZERO {
        return Vec3::Y;
    }
    let d = glam::Quat::from_rotation_z(-yaw_deg.to_radians()) * d;
    let right = d.cross(Vec3::Z);
    if right.length_squared() < 1e-8 {
        return d;
    }
    glam::Quat::from_axis_angle(right.normalize(), pitch_deg.to_radians()) * d
}

/// At most one cookie pair, without a `Vec` in this per-vehicle, per-frame path.
struct CookieLamps {
    lamps: [(Vec3, Vec3, f32); 2],
    count: usize,
}

impl std::ops::Deref for CookieLamps {
    type Target = [(Vec3, Vec3, f32)];

    fn deref(&self) -> &Self::Target {
        &self.lamps[..self.count]
    }
}

/// A cookie lamp's places and directions in its vehicle's frame (x right, y ahead, z up),
/// with the offsets already applied and each lamp's share of the light. A Sobol flag of 0 asks
/// for a twin across the axis; its place and direction are mirrored, but its offsets are not,
/// so both beams steer the same way.
fn cookie_lamps(c: &omsi_model::SpotlightCookie, yaw_deg: f32, pitch_deg: f32) -> CookieLamps {
    let sides: &[f32] = if c.mirrored { &[1.0, -1.0] } else { &[1.0] };
    let mut lamps = [(Vec3::ZERO, Vec3::Y, 1.0); 2];
    for (lamp, side) in lamps.iter_mut().zip(sides) {
        let pos = Vec3::new(c.pos[0] * side, c.pos[1], c.pos[2]);
        let dir = Vec3::new(c.dir[0] * side, c.dir[1], c.dir[2]);
        *lamp = (
            pos,
            cookie_direction(dir, yaw_deg, pitch_deg),
            1.0 / sides.len() as f32,
        );
    }
    CookieLamps {
        lamps,
        count: sides.len(),
    }
}

/// The light of a `[spotlight_cookie]` at `at` shining along `d`, switched to `on` (0..1).
fn push_cookie(
    lights: &mut Vec<PointLight>,
    at: DVec3,
    d: Vec3,
    c: &omsi_model::SpotlightCookie,
    on: f32,
) {
    let color = [c.color[0] / 255.0, c.color[1] / 255.0, c.color[2] / 255.0];
    let half = |deg: f32| (deg.clamp(1.0, 170.0) * 0.5).to_radians();
    let tan = [half(c.width).tan(), half(c.height).tan()];
    // (the cone round the beam, and inside it the smaller half angle)
    let outer = 1.0 / (1.0 + tan[0] * tan[0] + tan[1] * tan[1]).sqrt();
    let inner = half(c.width.min(c.height)).cos().max(outer);
    lights.push(PointLight {
        position: at,
        radius: classic_spot_reach(c.range),
        color,
        intensity: on,
        direction: d,
        cone: [inner, outer],
        d3d_spot: Some(omsi_render::D3dSpot {
            range: c.range.max(0.1),
            source: at,
            player: false,
        }),
        ..Default::default()
    });
}

/// The `[spotlight_cookie]` lamps' brightness and when it was last worked out, by vehicle,
/// part and lamp (kept by the world the vehicles drive in: `World::cookie_fades`).
pub(crate) type CookieFades =
    std::collections::HashMap<(usize, usize, usize), (f32, std::time::Instant)>;

/// How bright a `[spotlight_cookie]` is now, coming to `target` with its time constant
/// `fade` (s; 0 at once): kept per vehicle and lamp from frame to frame. A lamp seen for the
/// first time is at its target (a picture taken offscreen shows it lit).
fn cookie_fade(fades: &mut CookieFades, key: (usize, usize, usize), target: f32, fade: f32) -> f32 {
    if fade <= 0.0 {
        return target;
    }
    let now = std::time::Instant::now();
    // (lamps of vehicles gone for a while are forgotten)
    if fades.len() > 256 {
        fades.retain(|_, (_, t)| now.duration_since(*t).as_secs_f32() < 5.0);
    }
    let (value, last) = fades.entry(key).or_insert((target, now));
    let dt = now.duration_since(*last).as_secs_f32().min(0.25);
    *value = target + (*value - target) * (-dt / fade).exp();
    *last = now;
    *value
}

/// A `[spotlight_2]`'s lamps in its vehicle's frame - position, direction and share of a
/// spot's light - with its variable at `k`: none when that is off, the lamp and its twin
/// mirrored across the axis unless the flag keeps the one.
fn spotlight_2_lamps(sp: &omsi_model::Spotlight2, k: f32) -> Vec<(Vec3, Vec3, f32)> {
    let k = k.clamp(0.0, 1.0);
    if k <= 0.0 {
        return Vec::new();
    }
    let v = sp.values;
    let sides: &[f32] = if sp.mirrored { &[1.0, -1.0] } else { &[1.0] };
    sides
        .iter()
        .map(|s| {
            (
                Vec3::new(v[0] * s, v[1], v[2]),
                Vec3::new(v[3] * s, v[4], v[5]),
                k / sides.len() as f32,
            )
        })
        .collect()
}

/// How far the classic picture follows a spot of this declared range (see
/// `VANILLA_SPOT_REACH`).
fn classic_spot_reach(range: f32) -> f32 {
    (range.max(0.1) * 4.0).min(VANILLA_SPOT_REACH)
}

/// The classic picture's spot, as Omsi.exe sets up its Direct3D spot light for the
/// `[spotlight]` the script selects (0x708acc): at the spotlight's own place, its colour
/// (0..255, 0x5f3f71) times 0.3 as diffuse light and 0.1 as ambient light, its cone's full
/// angles (degrees to radians, 0x7f1f30) with a falloff of 2, attenuation
/// 1 / (0.2 + (1 / range) d + (40 / range²) d²) (0.01 x 100 / range and 0.004 x (100 /
/// range)²). `source` is the declared position transformed with the vehicle body; `at`
/// stays at the vehicle's face for occlusion (`spot_origins` - the stock NL202's spot
/// is 3.8 m inside the bus). The player's spot is shaded through the camera uniform.
pub(super) fn push_classic_spot(
    lights: &mut Vec<PointLight>,
    at: DVec3,
    d: Vec3,
    vals: &[f32; 12],
    share: f32,
    source: DVec3,
    player: bool,
) {
    let color = [vals[6] / 255.0, vals[7] / 255.0, vals[8] / 255.0];
    // inner and outer cone as full angles (values 10 and 11)
    let (inner, outer) = (vals[10], vals[11]);
    let half = |deg: f32| (deg.clamp(1.0, 179.0) * 0.5).to_radians().cos();
    let cone = [half(inner.min(outer)), half(outer)];
    lights.push(PointLight {
        position: at,
        radius: classic_spot_reach(vals[9]),
        color,
        intensity: share,
        direction: d,
        cone,
        d3d_spot: Some(omsi_render::D3dSpot {
            range: vals[9].max(0.1),
            source,
            player,
        }),
        ..Default::default()
    });
}

type FrontLamp = (Vec3, Vec3, [f32; 3], f32, f32);

/// The foremost lit headlamps: one place a side, or one in the middle.
fn lit_front(
    model: &omsi_model::Model,
    fades: &[f32],
    value_of: &dyn Fn(&str) -> f32,
    lamps: Lamps,
) -> Vec<Vec3> {
    let mut lamps = white_front_lamps(model, fades, value_of, lamps);
    lamps.retain(|l| l.4 >= 0.5);
    let Some(front) = lamps.iter().map(|l| l.0.y).reduce(f32::max) else {
        return Vec::new();
    };
    lamps.retain(|l| l.0.y >= front - 0.4);
    let mut sides = by_side(&lamps);
    if sides.iter().any(|s| s[0].0.x.abs() > 0.2) {
        sides.retain(|s| s[0].0.x.abs() > 0.2);
    }
    sides
        .iter()
        .map(|s| s.iter().map(|l| l.0).sum::<Vec3>() / s.len() as f32)
        .collect()
}

/// An aircraft, or wider than anything on a road: a ship has no type of its own.
fn off_the_road(kind: omsi_vehicle::VehicleKind, size: Option<[f32; 6]>) -> bool {
    kind == omsi_vehicle::VehicleKind::Other(3) || size.is_some_and(|s| s[0] > 3.5)
}

/// The white front lamps that light no road: parking lights and emergency flashes.
fn no_headlamp(variable: &str) -> bool {
    let v = variable.trim().to_ascii_lowercase();
    v.contains("stand") || v.contains("blaulicht") || v.contains("blink")
}

fn lit_lamps(v: &VehicleInstance) -> Vec<Vec3> {
    let def = &v.ty.def;
    let lamps = match def.headlight_beam {
        Some(false) => return Vec::new(),
        Some(true) => Lamps::Told,
        None if off_the_road(def.kind, def.bounding_box) => return Vec::new(),
        None => Lamps::Traffic,
    };
    let value_of = |name: &str| -> f32 {
        let t = name.trim();
        t.parse().unwrap_or_else(|_| v.var(t).unwrap_or(0.0))
    };
    lit_front(&v.ty.model, &v.light_fade, &value_of, lamps)
}

pub(super) fn headlights_lit(v: &VehicleInstance) -> bool {
    !lit_lamps(v).is_empty()
}

/// The beam of another vehicle's lit headlamps, for the pictures that go beyond OMSI 2's one
/// spot light: a single one from between them, as only the player's bus has one a headlamp.
/// None while they are off.
pub(super) fn traffic_beams(v: &VehicleInstance, fade: f32, lights: &mut Vec<PointLight>) {
    let lamps = lit_lamps(v);
    if lamps.is_empty() {
        return;
    }
    let at = lamps.iter().sum::<Vec3>() / lamps.len() as f32;
    let body = v.body_rotation();
    let d = body
        .transform_vector3(Vec3::new(0.0, 1.0, -0.2))
        .normalize_or_zero();
    let vals = [
        0.0, 0.0, 0.0, 0.0, 1.0, -0.2, 255.0, 250.0, 230.0, 60.0, 25.0, 65.0,
    ];
    let bus = v.ty.def.bounding_box.is_some_and(|bb| bb[1] > 8.0);
    let share = fade * if bus { 0.7 } else { 0.3 };
    let source = v.position + body.transform_point3(at + Vec3::Y * 0.1).as_dvec3();
    push_classic_spot(lights, source, d, &vals, share, source, false);
    if let Some(l) = lights.last_mut() {
        l.radius = TRAFFIC_BEAM_REACH;
        l.beam = Some(Beam::Whole);
    }
}

/// Which white front lamps count as headlamps: those that shine straight ahead, also those AI
/// cars carry (lit all round, or turned outwards and up), or any the vehicle has, where its file
/// says it lights the road.
#[derive(Clone, Copy, PartialEq)]
enum Lamps {
    Ahead,
    Traffic,
    Told,
}

fn white_front_lamps(
    model: &omsi_model::Model,
    fades: &[f32],
    value_of: &dyn Fn(&str) -> f32,
    lamps: Lamps,
) -> Vec<FrontLamp> {
    let any_make = lamps != Lamps::Ahead;
    let (ahead, top) = match lamps {
        Lamps::Ahead => (0.8, 1.6),
        Lamps::Traffic => (0.45, 2.2),
        Lamps::Told => (0.45, f32::MAX),
    };
    let mut found = Vec::new();
    let mut li = 0usize;
    for md in &model.meshes {
        for l in &md.light_enh_2 {
            let k = li;
            li += 1;
            let lit = match fades.get(k) {
                Some(f) => *f,
                None => value_of(&l.variable) * l.factor,
            };
            let dir = Vec3::from(l.dir).normalize_or_zero();
            let (hi, lo) = (
                l.color.iter().copied().fold(0.0, f32::max),
                l.color.iter().copied().fold(f32::MAX, f32::min),
            );
            let pos = Vec3::from(l.pos);
            let kind = if any_make { pos.y > 0.0 } else { !l.omni };
            if !kind || dir.y < ahead || hi < 150.0 || lo < 0.6 * hi || !(0.2..top).contains(&pos.z)
            {
                continue;
            }
            if lamps == Lamps::Traffic && no_headlamp(&l.variable) {
                continue;
            }
            let lit = if lit.is_nan() { 0.0 } else { lit };
            found.push((
                pos,
                dir,
                l.color,
                lit,
                lit / if l.factor > 0.0 { l.factor } else { 1.0 },
            ));
        }
    }
    found
}

fn by_side(lamps: &[FrontLamp]) -> Vec<Vec<&FrontLamp>> {
    [
        lamps.iter().filter(|f| f.0.x < -0.2).collect(),
        lamps.iter().filter(|f| f.0.x > 0.2).collect(),
        lamps.iter().filter(|f| f.0.x.abs() <= 0.2).collect(),
    ]
    .into_iter()
    .filter(|s: &Vec<_>| !s.is_empty())
    .collect()
}

fn spot_headlamps(
    model: &omsi_model::Model,
    fades: &[f32],
    value_of: &dyn Fn(&str) -> f32,
) -> Vec<(Vec3, f32)> {
    let mut found = white_front_lamps(model, fades, value_of, Lamps::Ahead);
    let Some(front) = found.iter().map(|f| f.0.y).reduce(f32::max) else {
        return Vec::new();
    };
    let nose = model
        .meshes
        .iter()
        .flat_map(|m| {
            m.light_enh
                .iter()
                .map(|l| l.pos[1])
                .chain(m.light_enh_2.iter().map(|l| l.pos[1]))
        })
        .fold(front, f32::max);
    if front < nose - 0.5 {
        return Vec::new();
    }
    found.retain(|f| f.0.y >= front - 0.4);
    let on = |f: &FrontLamp| f.4 >= 0.5;
    let lit_top = |lamps: &[&FrontLamp]| {
        lamps
            .iter()
            .filter(|f| on(f))
            .map(|f| f.0.z)
            .reduce(f32::max)
    };
    let mut sides = by_side(&found);
    let any_lit = sides.iter().filter_map(|s| lit_top(s)).reduce(f32::max);
    let paired = sides.iter().any(|s| s[0].0.x.abs() > 0.2);
    sides.retain(|s| !(s[0].0.x.abs() <= 0.2 && lit_top(s).is_none() && paired));
    let n = sides.len() as f32;
    sides
        .into_iter()
        .map(|side| {
            let lit: Vec<&FrontLamp> = side.iter().copied().filter(|f| on(f)).collect();
            let set = if !lit.is_empty() {
                lit
            } else if any_lit.is_some() {
                side
            } else {
                let most = side.iter().map(|f| f.4).fold(f32::MIN, f32::max);
                side.into_iter().filter(|f| f.4 >= most - 1e-3).collect()
            };
            let target = lit_top(&set)
                .or(any_lit)
                .unwrap_or_else(|| set.iter().map(|f| f.0.z).fold(f32::MIN, f32::max));
            let best = set
                .iter()
                .map(|f| f.0.z)
                .min_by(|a, b| (a - target).abs().total_cmp(&(b - target).abs()))
                .unwrap_or(target);
            let group: Vec<&FrontLamp> = set
                .into_iter()
                .filter(|f| (f.0.z - best).abs() <= 0.1)
                .collect();
            let dir = group
                .iter()
                .map(|f| f.1)
                .sum::<Vec3>()
                .normalize_or(Vec3::Y);
            (
                group.iter().map(|f| f.0).sum::<Vec3>() / group.len() as f32 + dir * 0.1,
                1.0 / n,
            )
        })
        .collect()
}

#[cfg(test)]
mod cookie_tests {
    use super::*;

    /// A cornering lamp's yaw turns it to the right, a levelling lamp's pitch up.
    #[test]
    fn a_cookie_turns_by_its_yaw_and_pitch() {
        let ahead = Vec3::Y;
        let right = cookie_direction(ahead, 30.0, 0.0);
        assert!(
            right.x > 0.49 && right.x < 0.51 && right.y > 0.86,
            "{right:?}"
        );
        let up = cookie_direction(ahead, 0.0, 10.0);
        assert!(up.z > 0.17 && up.z < 0.18 && up.x.abs() < 1e-5, "{up:?}");
        assert_eq!(cookie_direction(ahead, 0.0, 0.0), ahead);
    }

    /// Sobol's flag of 0 asks for two lamps: their places and directions are mirrored across
    /// the axis, but a cornering offset steers both the same way.
    #[test]
    fn a_sobol_cookie_lights_a_twin_that_steers_the_same_way() {
        let c = omsi_model::SpotlightCookie {
            pos: [0.72, 5.82, 0.68],
            dir: [-0.1, 1.0, 0.0],
            mirrored: true,
            ..Default::default()
        };
        let lamps = cookie_lamps(&c, 10.0, 0.0);
        assert_eq!(lamps.len(), 2);
        assert_eq!(lamps[0].2, 0.5);
        assert_eq!(lamps[0].0.x, -lamps[1].0.x);
        assert_eq!(lamps[0].0.y, lamps[1].0.y);
        assert!(lamps[0].1.x > 0.0 && lamps[1].1.x > 0.0, "both steer right");
        let one = omsi_model::SpotlightCookie {
            mirrored: false,
            ..c
        };
        let one = cookie_lamps(&one, 10.0, 0.0);
        assert_eq!(one.len(), 1, "the ordinary single-lamp case");
        assert_eq!(one[0].2, 1.0, "one lamp keeps the whole brightness");
        assert_eq!(one[0].0.x, c.pos[0]);
        assert!(one[0].1.x > 0.0, "its offsets still steer it");
    }
}

#[cfg(test)]
mod spot_tests {

    #[test]
    fn the_shorter_of_a_buss_spotlights_is_the_dipped_beam() {
        let of = |ranges: &[f32]| -> Vec<bool> {
            let spots: Vec<_> = ranges
                .iter()
                .map(|r| {
                    let mut s = omsi_model::Spotlight::default();
                    s.values[9] = *r;
                    s
                })
                .collect();
            spots
                .iter()
                .map(|s| super::dipped(&spots, &s.values))
                .collect()
        };
        assert_eq!(of(&[500.0, 100.0]), [false, true]);
        assert_eq!(of(&[300.0, 700.0, 900.0]), [true, false, false]);
        assert_eq!(of(&[500.0, 400.0, 350.0]), [false, true, true]);
        assert_eq!(of(&[50.0, 250.0]), [true, false]);
        assert_eq!(of(&[250.0]), [true]);
    }

    /// The classic picture's `[spotlight]` is Omsi.exe's Direct3D spot (0x708acc): one light,
    /// its colour 0..1, its range as declared for the shader's attenuation, its cone's half
    /// angles, as strong by day as by night; a `[spotlight_2]` is lit the same way per pixel.
    #[test]
    fn a_spotlight_is_omsis_direct3d_spot_in_the_classic_picture() {
        let vals = [
            0.0, 2.0, 0.863, 0.0, 1.0, -0.3, 255.0, 255.0, 233.0, 100.0, 30.0, 70.0,
        ];
        let mut lights = Vec::new();
        let source = glam::DVec3::new(0.0, -3.9, 0.0);
        super::push_classic_spot(
            &mut lights,
            glam::DVec3::ZERO,
            glam::Vec3::Y,
            &vals,
            1.0,
            source,
            true,
        );
        assert_eq!(lights.len(), 1);
        let l = &lights[0];
        assert_eq!(
            l.d3d_spot,
            Some(omsi_render::D3dSpot {
                range: 100.0,
                source,
                player: true
            })
        );
        assert_eq!((l.intensity, l.radius), (1.0, super::VANILLA_SPOT_REACH));
        assert_eq!(l.color, [1.0, 1.0, 233.0 / 255.0]);
        assert!(
            (l.cone[0] - 15f32.to_radians().cos()).abs() < 1e-6
                && (l.cone[1] - 35f32.to_radians().cos()).abs() < 1e-6,
            "{:?}",
            l.cone
        );
        // (a short range: four times it, as Direct3D cuts the light off)
        let mut short = vals;
        short[9] = 5.0;
        let mut lights = Vec::new();
        super::push_classic_spot(
            &mut lights,
            glam::DVec3::ZERO,
            glam::Vec3::Y,
            &short,
            0.5,
            glam::DVec3::ZERO,
            false,
        );
        let l = &lights[0];
        assert_eq!(
            (l.radius, l.intensity, l.d3d_spot),
            (
                20.0,
                0.5,
                Some(omsi_render::D3dSpot {
                    range: 5.0,
                    source: glam::DVec3::ZERO,
                    player: false
                })
            )
        );
    }

    /// `[spotlight_2]`: a pair mirrored across the axis sharing the light, or one lamp, as
    /// bright as its variable says, and nothing while that is off.
    #[test]
    fn a_spotlight_2_is_a_mirrored_pair_or_one_lamp() {
        use glam::Vec3;
        let mut sp = omsi_model::Spotlight2 {
            values: [
                0.9, 5.9, 0.65, 0.2, 1.0, -0.3, 255.0, 255.0, 233.0, 200.0, 30.0, 80.0,
            ],
            variable: "lights_fern".into(),
            mirrored: true,
        };
        let pair = super::spotlight_2_lamps(&sp, 1.0);
        assert_eq!(
            pair,
            [
                (Vec3::new(0.9, 5.9, 0.65), Vec3::new(0.2, 1.0, -0.3), 0.5),
                (Vec3::new(-0.9, 5.9, 0.65), Vec3::new(-0.2, 1.0, -0.3), 0.5),
            ]
        );
        assert!(super::spotlight_2_lamps(&sp, 0.0).is_empty());
        assert!(super::spotlight_2_lamps(&sp, -1.0).is_empty());
        sp.mirrored = false;
        assert_eq!(
            super::spotlight_2_lamps(&sp, 0.5),
            [(Vec3::new(0.9, 5.9, 0.65), Vec3::new(0.2, 1.0, -0.3), 0.5)]
        );
        assert_eq!(super::spotlight_2_lamps(&sp, 3.0)[0].2, 1.0);
    }
    #[test]
    fn other_vehicles_shine_from_their_lit_headlamps_alone() {
        use super::Lamps;
        use glam::Vec3;
        let lamp = |x: f32, y: f32| omsi_model::LightEnh2 {
            pos: [x, y, 0.7],
            dir: [0.0, y.signum(), 0.0],
            color: [255.0, 255.0, 240.0],
            variable: "lamp".into(),
            factor: 1.0,
            ..Default::default()
        };
        let model = omsi_model::Model {
            meshes: vec![omsi_model::MeshDef {
                light_enh_2: vec![lamp(-0.6, 2.0), lamp(0.6, 2.0), lamp(0.6, -2.0)],
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(super::lit_front(&model, &[], &|_| 0.0, Lamps::Traffic).is_empty());
        assert_eq!(
            super::lit_front(&model, &[], &|_| 1.0, Lamps::Traffic),
            [Vec3::new(-0.6, 2.0, 0.7), Vec3::new(0.6, 2.0, 0.7)]
        );
        let shone = |change: &dyn Fn(&mut omsi_model::LightEnh2)| {
            let mut model = model.clone();
            model.meshes[0].light_enh_2.iter_mut().for_each(change);
            super::lit_front(&model, &[], &|_| 1.0, Lamps::Traffic).len()
        };
        assert_eq!(shone(&|l| l.omni = true), 2, "lit all round");
        assert_eq!(
            shone(&|l| l.dir = [0.3, 0.7 * l.dir[1], 0.5]),
            2,
            "turned outwards"
        );
        assert_eq!(shone(&|l| l.pos[2] = 1.7), 2, "a tractor's");
        assert_eq!(shone(&|l| l.pos[2] = 8.0), 0, "a ship's");
        assert_eq!(
            shone(&|l| l.variable = "lights_stand".into()),
            0,
            "parking lights"
        );
        assert_eq!(shone(&|l| l.variable = "Blaulicht_3".into()), 0, "flashes");
        assert_eq!(
            shone(&|l| l.variable = "AI_Light_EMS".into()),
            2,
            "an ambulance"
        );
        let mut high = model.clone();
        high.meshes[0].light_enh_2[0].pos[2] = 3.0;
        high.meshes[0].light_enh_2[1].pos[2] = 3.0;
        let told = super::lit_front(&high, &[], &|_| 1.0, Lamps::Told);
        assert_eq!(told.len(), 2, "[headlight_beam] 1");
        use omsi_vehicle::VehicleKind::Other;
        let wide = |w| Some([w, 12.0, 3.0, 0.0, 0.0, 1.5]);
        assert!(super::off_the_road(Other(3), None), "a helicopter");
        assert!(super::off_the_road(Other(0), wide(4.0)), "a small ship");
        assert!(!super::off_the_road(Other(0), wide(2.64)), "a truck");
        assert!(!super::off_the_road(Other(0), None), "a car");
        assert_eq!(shone(&|l| l.color = [255.0, 140.0, 0.0]), 0, "indicators");
    }
    #[test]
    fn a_spotlight_shines_from_its_headlamps() {
        use glam::Vec3;
        let lamp = |x: f32, y: f32, z: f32, variable: &str| omsi_model::LightEnh2 {
            pos: [x, y, z],
            dir: [0.0, 1.0, 0.0],
            color: [255.0, 255.0, 240.0],
            variable: variable.into(),
            factor: 1.0,
            ..Default::default()
        };
        let mesh = |light_enh_2: Vec<omsi_model::LightEnh2>| omsi_model::Model {
            meshes: vec![omsi_model::MeshDef {
                light_enh_2,
                ..Default::default()
            }],
            ..Default::default()
        };
        let model = mesh(vec![
            lamp(-0.8, 5.8, 1.05, "abbl_l"),
            lamp(0.8, 5.8, 1.05, "abbl_r"),
            lamp(-0.8, 5.8, 1.2, "fern"),
            lamp(0.8, 5.8, 1.2, "fern"),
            lamp(-0.7, 5.8, 0.6, "nebel"),
            lamp(0.7, 5.8, 0.6, "nebel"),
            lamp(0.0, 5.8, 1.0, "logo"),
            lamp(-1.1, -5.8, 1.4, "stand"),
            lamp(1.1, -5.8, 1.4, "stand"),
            omsi_model::LightEnh2 {
                color: [255.0, 160.0, 0.0],
                ..lamp(-1.1, 5.8, 1.05, "abbl_l")
            },
        ]);
        let bb = Some([2.5, 12.0, 3.0, 0.0, 0.0, 1.5]);
        let low = [
            0.0, 2.0, 0.76, 0.0, 1.0, -0.3, 255.0, 255.0, 233.0, 100.0, 30.0, 80.0,
        ];
        let at = |model: &omsi_model::Model, on: &[&str], fades: &[f32], vals: &[f32; 12]| {
            let on: Vec<String> = on.iter().map(|s| s.to_string()).collect();
            let mut at = super::spot_origins(model, bb, vals, fades, &|name: &str| {
                if on.iter().any(|o| o == name) {
                    1.0
                } else {
                    0.0
                }
            });
            at.sort_by(|a, b| a.0.x.total_cmp(&b.0.x));
            at
        };
        let near = |got: &[(Vec3, f32)], want: &[(Vec3, f32)]| {
            got.len() == want.len()
                && got
                    .iter()
                    .zip(want)
                    .all(|(g, w)| (g.0 - w.0).length() < 1e-4 && g.1 == w.1)
        };
        let pair = |z: f32| {
            [
                (Vec3::new(-0.8, 5.9, z), 0.5),
                (Vec3::new(0.8, 5.9, z), 0.5),
            ]
        };
        let got = at(&model, &["abbl_l", "abbl_r", "stand"], &[], &low);
        assert!(
            near(&got, &pair(1.05)),
            "low beam, rear markers lit: {got:?}"
        );
        let got = at(&model, &["stand"], &[], &low);
        assert!(near(&got, &pair(1.2)), "rear markers alone: {got:?}");
        let got = at(&model, &["abbl_l", "abbl_r", "nebel"], &[], &low);
        assert!(near(&got, &pair(1.05)), "fog lamps on: {got:?}");
        let got = at(&model, &["abbl_l", "abbl_r", "fern"], &[], &low);
        assert!(near(&got, &pair(1.2)), "full beam: {got:?}");
        let got = at(&model, &["abbl_l"], &[], &low);
        assert!(near(&got, &pair(1.05)), "one bulb out: {got:?}");
        let got = at(&model, &[], &[0.4, 0.4, 0.0, 0.0, 0.0, 0.0, 0.0], &low);
        assert!(near(&got, &pair(1.05)), "low beam fading in: {got:?}");
        let got = at(&model, &["abbl_l", "abbl_r"], &[0.0, 0.0, 1.0, 1.0], &low);
        assert!(
            near(&got, &pair(1.2)),
            "the fades rule over the variables: {got:?}"
        );
        let dim = mesh(vec![
            omsi_model::LightEnh2 {
                factor: 0.3,
                ..lamp(-0.8, 5.8, 1.05, "abbl")
            },
            omsi_model::LightEnh2 {
                factor: 0.3,
                ..lamp(0.8, 5.8, 1.05, "abbl")
            },
            lamp(-0.7, 5.8, 0.6, "drl"),
            lamp(0.7, 5.8, 0.6, "drl"),
        ]);
        let got = at(&dim, &["abbl", "drl"], &[], &low);
        assert!(
            near(&got, &pair(1.05)),
            "a faint headlamp glow over a DRL: {got:?}"
        );
        let rear = [
            0.0, -5.0, 0.76, 0.0, -1.0, -0.3, 255.0, 255.0, 233.0, 100.0, 30.0, 80.0,
        ];
        let got = at(&model, &["abbl_l", "abbl_r"], &[], &rear);
        assert!(
            got.iter()
                .all(|(p, _)| p.z == 0.76 && (p.y + 5.85).abs() < 1e-4),
            "a rear spot keeps its own height: {got:?}"
        );
        let inside = mesh(vec![
            lamp(-0.5, 2.0, 1.0, "x"),
            lamp(0.5, 2.0, 1.0, "x"),
            omsi_model::LightEnh2 {
                color: [255.0, 190.0, 0.0],
                ..lamp(0.9, 5.8, 0.9, "x")
            },
        ]);
        let got = at(&inside, &["x"], &[], &low);
        assert!(
            got.iter()
                .all(|(p, _)| p.z == 0.76 && (p.y - 5.85).abs() < 1e-4),
            "white lamps far behind the nose: {got:?}"
        );
        let got = super::spot_origins(&omsi_model::Model::default(), bb, &low, &[], &|_| 0.0);
        assert!(
            near(&got, &[(Vec3::new(0.0, 3.55, 0.76), 1.0)]),
            "no lamps: {got:?}"
        );
    }
}
