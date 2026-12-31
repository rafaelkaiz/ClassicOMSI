//! The street mirrored in the panes of the buses round the camera: the scene drawn again
//! from the camera mirrored in the plane of its windows, one picture per side seen.

use crate::joint_boxes::PartBox;
use crate::*;
use glam::{DVec3, Mat4, Quat, Vec3, Vec4};

/// The sides that mirror at once: those that fill the most of the picture.
pub(crate) const PLANES: usize = 4;
const REACH: f64 = 40.0;
/// How far the panes of a bus's ends lie behind what sticks out farthest there, its mirrors and
/// bumpers (m).
const PANE_BEHIND: f32 = 0.5;
/// As wide as a bus is without its mirrors (m).
const WIDEST: f32 = 2.6;
/// The sections that go without the fixed picture.
const BODIES: usize = 8;
/// How far from the side of a bus its panes may lie, seen from within, and how far inside of
/// them its picture begins, so that the wall itself is not in it (m).
const INNER_DEPTH: f32 = 0.35;
const INNER_CUT: f32 = 0.12;
/// How far off (m) what a pane mirrors of the inside lies.
const INNER_REACH: f32 = 2.5;
/// How much a side window and the windscreen mirror of the inside, straight on and along them, as
/// shares of a pane seen from outside.
const INNER_SIDE: [f32; 2] = [1.6, 0.6];
const INNER_FRONT: [f32; 2] = [0.75, 0.2];
/// How far the camera may turn (degrees) and move (m) before a kept picture is drawn again out
/// of its turn.
const KEPT_TURN: f32 = 3.0;
const KEPT_MOVE: f64 = 1.5;
/// How long (s) a side takes to go, and the one that gets its place to come.
const RELIEF: f32 = 0.35;
/// How many times as large as one that mirrors already a side has to be to get its place.
const LARGER: f32 = 1.3;

/// Whether this device's scene shader has the code (`//WR ` lines): not on OpenGL, on phones
/// or on Apple's GPUs, whose compilers and texture units the scene module already fills.
pub fn supported() -> bool {
    !cfg!(any(target_os = "macos", target_os = "ios"))
        && !gl_backend()
        && array_path() == ArrayPath::Storage
}

#[repr(C)]
#[derive(Clone, Copy, Default, bytemuck::Pod, bytemuck::Zeroable)]
struct Uniform {
    /// x: pictures in use, y: bodies in use.
    info: [f32; 4],
    /// Per picture, x: its strength, y: how far from its plane a surface may lie, z: how
    /// far it has come in (a side the camera only just gets to see comes in gradually), w: the
    /// height of the road.
    shares: [[f32; 4]; PLANES],
    /// Per picture, the mirroring bus: its middle and how far it reaches.
    buses: [[f32; 4]; PLANES],
    planes: [[f32; 4]; PLANES],
    view_proj: [[[f32; 4]; 4]; PLANES],
    /// Per section its middle and heading (rad), then half its size and how far the fixed
    /// picture has gone (1 = altogether).
    bodies: [[f32; 4]; 2 * BODIES],
    /// Per picture, x: how far off lies what it shows (m), y: what it mirrors seen straight on
    /// and z: along the pane, as shares of a pane seen from outside, w: 1 = the inside of the
    /// bus, whose dark parts leave the pane clear.
    glass: [[f32; 4]; PLANES],
}

pub(crate) struct WindowReflections {
    pub uniform: wgpu::Buffer,
    pub view: wgpu::TextureView,
    texture: wgpu::Texture,
    /// Drawn into, then copied: a texture cannot be read by the pass that fills it.
    target: Option<TextureId>,
    size: (u32, u32),
    lit: bool,
    /// The plane (render-origin relative) the picture being drawn is cut off at.
    pub clip: Option<Vec4>,
    /// The bus whose panes mirror, left out of its own picture.
    pub skip: Vec<DVec3>,
    /// The only thing in the picture being drawn: the inside of the bus the camera is in.
    pub only: Option<Inside>,
    /// What each picture shows; the shader puts it where the camera and the bus are now.
    kept: [Option<Kept>; PLANES],
    held: [Option<Held>; PLANES],
    /// The sides seen in the last frame that no picture was left for.
    waiting: Vec<Plane>,
    at: Option<std::time::Instant>,
    frame: u64,
}

/// The side a picture is given to.
#[derive(Clone, Copy, Debug)]
struct Held {
    plane: Plane,
    /// How far it has come in (1 = altogether).
    shown: f32,
    /// Of the bus drawn in full detail.
    fine: bool,
}

/// What the panes of a bus mirror towards its inside.
pub(crate) struct Inside {
    sections: Vec<PartBox>,
    /// The instances of the driver, who is in no other picture of the cab.
    driver: Vec<usize>,
    without_driver: bool,
}

impl Inside {
    /// Whether the instance `i` at `origin` is the bus's (not of its outer shell, `outer`), its
    /// driver or somebody in it.
    pub fn holds(&self, i: usize, origin: DVec3, outer: bool) -> bool {
        if self.driver.contains(&i) {
            return !self.without_driver;
        }
        let bus = |s: &PartBox| origin.distance_squared(s.0) < 0.01;
        !outer
            && self
                .sections
                .iter()
                .any(|s| bus(s) || within_walls(origin, s))
    }
}

#[derive(Clone, Copy)]
struct Kept {
    plane: Plane,
    camera: Camera,
    drawn: u64,
    /// Of the mirrored camera, from `origin`.
    view_proj: Mat4,
    origin: DVec3,
}

impl Kept {
    /// Whether the picture is of the side `plane`, which has moved little since.
    fn shows(&self, plane: &Plane) -> bool {
        self.plane.same_side(plane)
    }

    /// Whether the camera has left what the picture can stand for.
    fn stale(&self, camera: &Camera, plane: &Plane) -> bool {
        let (then, now, most) = if plane.inside.is_some() {
            let (then, now) = (self.plane.point, plane.point);
            (self.camera.position - then, camera.position - now, 0.05)
        } else {
            (self.camera.position, camera.position, KEPT_MOVE)
        };
        let turned = self.camera.forward().dot(camera.forward());
        turned < KEPT_TURN.to_radians().cos()
            || then.distance(now) > most
            || (self.camera.fov_deg - camera.fov_deg).abs() > 0.01
    }

    /// The picture's matrix from `origin`; what it shows of the inside of a bus has moved on
    /// with it to `plane`.
    fn view_proj_from(&self, origin: DVec3, plane: &Plane) -> Mat4 {
        if plane.inside.is_some() {
            let then = Mat4::from_translation((self.plane.point - self.origin).as_vec3());
            let turned = Quat::from_rotation_arc(plane.normal, self.plane.normal);
            let now = Mat4::from_translation((origin - plane.point).as_vec3());
            return self.view_proj * then * Mat4::from_quat(turned) * now;
        }
        self.view_proj * Mat4::from_translation((origin - self.origin).as_vec3())
    }
}

/// Gives the pictures to the sides seen (`None`: the inside of the own bus, which goes first,
/// else how large the side is): a side keeps its picture until a clearly larger one wants it, goes
/// gradually and lets that one come gradually. One that has only just come into view and finds a
/// picture free is there at once. Returns the picture and the side in it, for all in use.
fn choose(
    held: &mut [Option<Held>; PLANES],
    waiting: &mut Vec<Plane>,
    sides: &[(Plane, Option<f32>)],
    step: f32,
) -> Vec<(usize, usize)> {
    let mut of = [None; PLANES];
    for k in 0..PLANES {
        of[k] = held[k].and_then(|h| {
            (0..sides.len()).find(|i| !of.contains(&Some(*i)) && h.plane.same_side(&sides[*i].0))
        });
        held[k] = held[k].zip(of[k]).map(|(h, i)| Held {
            plane: sides[i].0,
            ..h
        });
    }
    let sizes: Vec<f32> = (0..sides.len())
        .map(|i| {
            let stays = if of.contains(&Some(i)) { LARGER } else { 1.0 };
            sides[i].1.map_or(f32::INFINITY, |s| s * stays)
        })
        .collect();
    let mut wanted: Vec<usize> = (0..sides.len()).collect();
    wanted.sort_by(|a, b| sizes[*b].total_cmp(&sizes[*a]));
    wanted.truncate(PLANES);
    for k in 0..PLANES {
        let (Some(h), Some(i)) = (&mut held[k], of[k]) else {
            continue;
        };
        let stays = wanted.contains(&i);
        h.shown = (h.shown + if stays { step } else { -step }).clamp(0.0, 1.0);
        if !stays && h.shown <= 0.0 {
            held[k] = None;
            of[k] = None;
        }
    }
    for i in wanted {
        if of.contains(&Some(i)) {
            continue;
        }
        let plane = sides[i].0;
        let going = |k: &usize| of[*k].is_some_and(|o| sides[o].1.is_some());
        let free = (0..PLANES).find(|k| of[*k].is_none()).or_else(|| {
            (0..PLANES)
                .filter(|k| sides[i].1.is_none() && going(k))
                .min_by(|a, b| sizes[of[*a].unwrap_or(i)].total_cmp(&sizes[of[*b].unwrap_or(i)]))
        });
        let Some(k) = free else { continue };
        let waited = sides[i].1.is_some() && waiting.iter().any(|w| w.same_side(&plane));
        of[k] = Some(i);
        held[k] = Some(Held {
            plane,
            shown: if waited { 0.0 } else { 1.0 },
            fine: false,
        });
    }
    *waiting = (0..sides.len())
        .filter(|i| !of.contains(&Some(*i)))
        .map(|i| sides[i].0)
        .collect();
    (0..PLANES).filter_map(|k| of[k].map(|i| (k, i))).collect()
}

/// The bus drawn in full detail, of those in `used` (picture, bus, size): the one that fills the
/// most of the picture, unless the one that was has hardly less.
fn finest(held: &mut [Option<Held>; PLANES], used: &[(usize, usize, f32)]) -> Option<usize> {
    let whole = |bus: usize| -> f32 { used.iter().filter(|u| u.1 == bus).map(|u| u.2).sum() };
    let largest = used
        .iter()
        .map(|u| u.1)
        .max_by(|a, b| whole(*a).total_cmp(&whole(*b)));
    let was = used
        .iter()
        .find(|u| held[u.0].is_some_and(|h| h.fine))
        .map(|u| u.1);
    let fine = was
        .filter(|w| largest.is_none_or(|l| whole(l) <= whole(*w) * LARGER))
        .or(largest);
    for (k, bus, _) in used {
        if let Some(h) = &mut held[*k] {
            h.fine = Some(*bus) == fine;
        }
    }
    fine
}

/// The pictures to draw in this frame, of those in use: the new and the stale ones, and by turns
/// the oldest of the others, on the low level in every other frame.
fn due(
    kept: &[Option<Kept>; PLANES],
    used: &[(usize, Plane)],
    camera: &Camera,
    level: u8,
    frame: u64,
) -> Vec<usize> {
    let mut out: Vec<usize> = used
        .iter()
        .filter(|(k, side)| kept[*k].is_none_or(|p| !p.shows(side) || p.stale(camera, side)))
        .map(|(k, _)| *k)
        .collect();
    if out.is_empty() {
        let oldest = used
            .iter()
            .filter_map(|(k, _)| kept[*k].map(|p| (p.drawn, *k)))
            .min();
        let rest = if level == 1 { 2 } else { 1 };
        let last = used.iter().filter_map(|(k, _)| kept[*k]).map(|p| p.drawn);
        if last.max().is_none_or(|l| frame >= l + rest) {
            out.extend(oldest.map(|(_, k)| k));
        }
    }
    out
}

impl WindowReflections {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("window reflections"),
            size: std::mem::size_of::<Uniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let (texture, view) = pictures(device, format, (1, 1));
        Self {
            uniform,
            view,
            texture,
            target: None,
            size: (1, 1),
            lit: false,
            clip: None,
            skip: Vec::new(),
            only: None,
            kept: [None; PLANES],
            held: [None; PLANES],
            waiting: Vec::new(),
            at: None,
            frame: 0,
        }
    }
}

fn pictures(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    (width, height): (u32, u32),
) -> (wgpu::Texture, wgpu::TextureView) {
    let texture = device.tracked_texture(&wgpu::TextureDescriptor {
        label: Some("window reflections"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: PLANES as u32,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(wgpu::TextureViewDimension::D2Array),
        ..Default::default()
    });
    (texture, view)
}

/// The picture's size for a level (1 low, 2 medium, 3 high) in a window of `w` x `h`.
fn picture_size(level: u8, w: u32, h: u32) -> (u32, u32) {
    let rows = match level {
        1 => 360,
        2 => 720,
        _ => 1440,
    }
    .min(h.max(1));
    let cols = (w as f32 * rows as f32 / h.max(1) as f32).round() as u32;
    (cols.max(1), rows)
}

/// The smallest thing drawn (as `Lighting::min_obj_size`) and how far, for a level.
fn detail(level: u8) -> (f32, f32) {
    match level {
        1 => (0.05, 250.0),
        2 => (0.025, 600.0),
        _ => (0.013, 1500.0),
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Plane {
    pub point: DVec3,
    pub normal: Vec3,
    /// Half the face's width and height.
    pub half: [f32; 2],
    /// How far from the plane the body's surfaces may lie: an end is rounder than a flank.
    pub depth: f32,
    /// The face of the bus the camera is in, seen from within (its section and its side).
    pub inside: Option<(usize, u8)>,
}

impl Plane {
    /// Whether both are the same side of a bus, which has moved little.
    fn same_side(&self, other: &Plane) -> bool {
        if self.inside.is_some() || other.inside.is_some() {
            return self.inside == other.inside;
        }
        self.normal.dot(other.normal) > 0.98 && self.point.distance(other.point) < KEPT_MOVE
    }

    /// How large the face is in the picture of `view_proj` (made at `eye`): the solid angle of
    /// what is in it.
    fn size_in(&self, view_proj: Mat4, eye: DVec3) -> f32 {
        const ACROSS: i32 = 9;
        const UP: i32 = 3;
        let across = Vec3::Z.cross(self.normal) * self.half[0];
        let up = Vec3::Z * self.half[1];
        let middle = (self.point - eye).as_vec3();
        let part = 4.0 * self.half[0] * self.half[1] / (ACROSS * UP) as f32;
        let mut size = 0.0;
        for i in 0..ACROSS {
            for j in 0..UP {
                let x = (2 * i + 1) as f32 / ACROSS as f32 - 1.0;
                let z = (2 * j + 1) as f32 / UP as f32 - 1.0;
                let p = middle + across * x + up * z;
                let c = view_proj * p.extend(1.0);
                if c.w > 0.0 && c.x.abs() <= c.w && c.y.abs() <= c.w {
                    let far = p.length().max(1.0);
                    size += part * -p.dot(self.normal) / far.powi(3);
                }
            }
        }
        size.max(0.0)
    }

    fn ahead(&self, p: DVec3) -> f64 {
        (p - self.point).dot(self.normal.as_dvec3())
    }

    /// Whether both lie in one plane, as the flanks of a coupled bus that stands straight.
    fn level_with(&self, other: &Plane) -> bool {
        self.normal.dot(other.normal) > 0.9998 && self.ahead(other.point).abs() < 0.1
    }

    /// Whether the face can be in the picture of `view_proj` (made at `origin`).
    fn in_view(&self, view_proj: Mat4, origin: DVec3) -> bool {
        let across = Vec3::Z.cross(self.normal) * (self.half[0] + 0.5);
        let up = Vec3::Z * (self.half[1] + 0.5);
        let middle = (self.point - origin).as_vec3();
        let seen = [across + up, across - up, up - across, -across - up]
            .map(|c| view_proj * (middle + c).extend(1.0));
        ![
            |p: &Vec4| p.x > p.w,
            |p: &Vec4| p.x < -p.w,
            |p: &Vec4| p.y > p.w,
            |p: &Vec4| p.y < -p.w,
        ]
        .iter()
        .any(|out| seen.iter().all(out))
    }
}

/// A section without what sticks out of its walls.
fn walls((origin, heading, mut bb): PartBox) -> PartBox {
    bb[0] = bb[0].min(WIDEST);
    bb[1] = (bb[1] - 2.0 * PANE_BEHIND).max(1.0);
    (origin, heading, bb)
}

/// Whether `p` is in a section between its walls, not beside them where its mirrors stick out.
pub fn within_walls(p: DVec3, section: &PartBox) -> bool {
    let (origin, heading, mut bb) = *section;
    bb[0] = bb[0].min(WIDEST);
    point_in_vehicle_box(p, &(origin, heading, bb))
}

/// The sides of a bus (its sections front to rear) that `eye` looks at: the flank of each
/// section, the nearest first, and an end.
pub(crate) fn planes_seen(eye: DVec3, sections: &[PartBox]) -> Vec<Plane> {
    let sections: Vec<PartBox> = sections.iter().map(|s| walls(*s)).collect();
    if sections.iter().any(|s| point_in_vehicle_box(eye, s)) {
        return Vec::new();
    }
    let nearest = |faces: Vec<Plane>| {
        faces
            .into_iter()
            .filter(|f| f.ahead(eye) > 0.05)
            .min_by(|a, b| {
                a.point
                    .distance_squared(eye)
                    .total_cmp(&b.point.distance_squared(eye))
            })
    };
    let last = sections.len().saturating_sub(1);
    let (mut flanks, mut ends) = (Vec::new(), Vec::new());
    for (i, section) in sections.iter().enumerate() {
        let (right, ahead, centre) = frame(section);
        let bb = section.2;
        let face = |axis: DVec3, half: f32, width: f32, depth: f32| Plane {
            point: centre + axis * half as f64,
            normal: axis.as_vec3(),
            half: [width * 0.5, bb[2] * 0.5],
            depth,
            inside: None,
        };
        let away = distance_to(eye, section);
        flanks.extend(
            [right, -right]
                .map(|side| (away, face(side, bb[0] * 0.5, bb[1], 0.5)))
                .into_iter()
                .filter(|(_, f)| f.ahead(eye) > 0.05),
        );
        if i == 0 {
            ends.push(face(ahead, bb[1] * 0.5, bb[0], 1.0));
        }
        if i == last {
            ends.push(face(-ahead, bb[1] * 0.5, bb[0], 1.0));
        }
    }
    flanks.sort_by(|a, b| a.0.total_cmp(&b.0));
    let flanks = flanks.into_iter().map(|(_, f)| f);
    flanks.chain(nearest(ends)).collect()
}

/// The walls round `eye` in the bus it is in, seen from within: the flanks of its section, the
/// front of the first and the rear of the last, then the flanks of the other sections that do
/// not lie in one plane with those.
fn walls_round(eye: DVec3, view_proj: Mat4, sections: &[PartBox]) -> Vec<Plane> {
    let Some(i) = sections.iter().position(|s| within_walls(eye, s)) else {
        return Vec::new();
    };
    let face = |i: usize, side: u8| {
        let section = walls(sections[i]);
        let (right, ahead, centre) = frame(&section);
        let [wide, long, high, ..] = section.2;
        let (axis, half, width, depth) = match side {
            0 => (right, wide, long, INNER_DEPTH),
            1 => (-right, wide, long, INNER_DEPTH),
            2 => (ahead, long, wide, 1.0),
            _ => (-ahead, long, wide, 1.0),
        };
        Plane {
            point: centre + axis * half as f64 * 0.5,
            normal: -axis.as_vec3(),
            half: [width * 0.5, high * 0.5],
            depth,
            inside: Some((i, side)),
        }
    };
    let mut faces = vec![
        face(i, 0),
        face(i, 1),
        face(0, 2),
        face(sections.len() - 1, 3),
    ];
    for other in (0..sections.len()).filter(|k| *k != i) {
        faces.extend([face(other, 0), face(other, 1)]);
    }
    faces.retain(|p| p.ahead(eye) > 0.05 && p.in_view(view_proj, eye));
    let mut out: Vec<Plane> = Vec::new();
    for p in faces {
        if !out.iter().any(|q| q.level_with(&p)) {
            out.push(p);
        }
    }
    out
}

/// Of the sides `eye` looks at those in the picture of `view_proj` (made at `eye`): one for all
/// that lie in one plane, as the flanks of a coupled bus that stands straight.
fn sides_shown(eye: DVec3, view_proj: Mat4, sections: &[PartBox]) -> Vec<Plane> {
    let mut out: Vec<Plane> = Vec::new();
    for p in planes_seen(eye, sections) {
        if p.in_view(view_proj, eye) && !out.iter().any(|q| q.level_with(&p)) {
            out.push(p);
        }
    }
    out
}

/// The buses that can mirror, of `buses` (how strongly, and the sections), the nearest to the
/// camera first: those with a side in the picture and within reach (measured to their
/// sides), but not the one it is in.
pub fn mirroring_buses(
    camera: &Camera,
    buses: impl IntoIterator<Item = (f32, Vec<PartBox>)>,
) -> Vec<(f32, Vec<PartBox>)> {
    let view_proj = camera.view_proj(2.4, camera.position);
    let mut near: Vec<(f64, (f32, Vec<PartBox>))> = buses
        .into_iter()
        .filter(|(_, sections)| {
            planes_seen(camera.position, sections)
                .iter()
                .any(|p| p.in_view(view_proj, camera.position))
        })
        .map(|b| (distance_to_bus(camera.position, &b.1), b))
        .filter(|(away, _)| *away < REACH)
        .collect();
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    near.into_iter().map(|(_, b)| b).collect()
}

/// A section's right and forward axes and the middle of its box.
fn frame((origin, heading, bb): &PartBox) -> (DVec3, DVec3, DVec3) {
    let (s, c) = heading.to_radians().sin_cos();
    let (right, ahead) = (DVec3::new(c, -s, 0.0), DVec3::new(s, c, 0.0));
    let centre = *origin + right * bb[3] as f64 + ahead * bb[4] as f64 + DVec3::Z * bb[5] as f64;
    (right, ahead, centre)
}

fn distance_to(eye: DVec3, section: &PartBox) -> f64 {
    let (right, ahead, centre) = frame(section);
    let d = eye - centre;
    let out = |along: f64, size: f32| (along.abs() - size as f64 * 0.5).max(0.0);
    DVec3::new(
        out(d.dot(right), section.2[0]),
        out(d.dot(ahead), section.2[1]),
        out(d.z, section.2[2]),
    )
    .length()
}

/// A sphere round a bus, from the render origin.
fn reach(sections: &[PartBox], origin: DVec3) -> Vec4 {
    let middles: Vec<DVec3> = sections.iter().map(|s| frame(s).2).collect();
    let middle = middles.iter().sum::<DVec3>() / middles.len().max(1) as f64;
    let radius = middles
        .iter()
        .zip(sections)
        .map(|(m, s)| m.distance(middle) as f32 + s.2[1] * 0.5 + 2.0)
        .fold(0.0, f32::max);
    (middle - origin).as_vec3().extend(radius)
}

/// How much a bus `away` from the camera (m) shows of what it mirrors instead of the fixed
/// picture.
fn nearness(away: f64) -> f32 {
    (((REACH - away) / 8.0) as f32).clamp(0.0, 1.0)
}

/// The bodies without the fixed picture: the players' bus the camera is in, then those of
/// `mirroring` (the bus and how far its sides have come in).
fn bare_bodies(
    lighting: &Lighting,
    mirroring: &[(usize, f32)],
    eye: DVec3,
    origin: DVec3,
) -> ([[f32; 4]; 2 * BODIES], usize) {
    let mirroring = mirroring.iter().flat_map(|(i, shown)| {
        let sections = &lighting.mirroring_buses[*i].1;
        let bare = nearness(distance_to_bus(eye, sections)) * shown;
        sections.iter().map(move |s| (s, bare))
    });
    let own = lighting.own_buses.iter().map(|s| (s, 1.0));
    let mut out = [[0.0; 4]; 2 * BODIES];
    let mut n = 0;
    for (section, bare) in own.chain(mirroring).take(BODIES) {
        let middle = (frame(section).2 - origin).as_vec3();
        let half = Vec3::new(section.2[0], section.2[1], section.2[2]) * 0.5 + 0.25;
        out[2 * n] = middle.extend(section.1.to_radians() as f32).to_array();
        out[2 * n + 1] = half.extend(bare).to_array();
        n += 1;
    }
    (out, n)
}

fn distance_to_bus(eye: DVec3, sections: &[PartBox]) -> f64 {
    sections
        .iter()
        .map(|s| distance_to(eye, s))
        .fold(f64::MAX, f64::min)
}

/// The field of view of a mirrored picture: wider than the window's, so that a pane at the
/// window's edge finds what it mirrors.
fn widened(fov_deg: f32) -> f32 {
    ((fov_deg.to_radians() * 0.5).tan() * 1.12)
        .atan()
        .to_degrees()
        * 2.0
}

/// The camera mirrored in a plane. Its picture is the mirror image turned left to right: a
/// camera cannot be left-handed, and the faces keep their winding.
pub(crate) fn mirrored(camera: &Camera, plane: &Plane) -> Camera {
    let n = plane.normal;
    let turn = |v: Vec3| v - n * (2.0 * v.dot(n));
    let f = turn(camera.forward());
    let u = turn(camera.up());
    let mut out = Camera {
        position: camera.position - n.as_dvec3() * (2.0 * plane.ahead(camera.position)),
        yaw: f.x.atan2(f.y).to_degrees(),
        pitch: f.z.clamp(-1.0, 1.0).asin().to_degrees(),
        roll: 0.0,
        ..*camera
    };
    let (r0, u0) = (out.right(), out.up());
    out.roll = u.dot(r0).atan2(u.dot(u0)).to_degrees();
    out
}

/// `view_proj` with its near plane laid on `plane` (what is ahead of it is kept).
pub(crate) fn clipped(view_proj: Mat4, plane: Vec4) -> Mat4 {
    let inverse = view_proj.inverse();
    let mut scale = f32::MAX;
    for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
        let corner = inverse.project_point3(Vec3::new(x, y, 0.0)).extend(1.0);
        let ahead = plane.dot(corner);
        if ahead > 1e-3 {
            scale = scale.min((view_proj * corner).w / ahead);
        }
    }
    if scale == f32::MAX {
        return view_proj;
    }
    let mut rows = view_proj.transpose();
    rows.z_axis = rows.w_axis - plane * scale;
    rows.transpose()
}

impl Renderer {
    /// The pictures the panes mirror this frame, drawn before the window's.
    pub(crate) fn draw_window_reflections(
        &mut self,
        scene: &mut Scene,
        width: u32,
        height: u32,
        camera: &Camera,
        lighting: &Lighting,
    ) {
        let level = lighting.window_reflections.min(3);
        let mut sides: Vec<(Plane, Option<usize>, f32)> = Vec::new();
        if level > 0 && supported() {
            let origin = camera.position;
            let view_proj = camera.view_proj(width as f32 / height.max(1) as f32, origin);
            if lighting.interior_reflections {
                let inner = walls_round(origin, view_proj, &lighting.own_buses);
                sides.extend(inner.into_iter().map(|p| (p, None, 0.0)));
            }
            for (i, (share, sections)) in lighting.mirroring_buses.iter().enumerate() {
                let strong = share * nearness(distance_to_bus(origin, sections));
                let shown = sides_shown(origin, view_proj, sections);
                sides.extend(
                    shown
                        .into_iter()
                        .map(|p| (p, Some(i), p.size_in(view_proj, origin) * strong)),
                );
            }
        }
        let now = std::time::Instant::now();
        let since = self.window_reflections.at.replace(now);
        let step = since.map_or(0.0, |t| (now - t).as_secs_f32().min(0.1) / RELIEF);
        if sides.is_empty() {
            let mut shown = Uniform::default();
            if level > 0 && supported() {
                let (bodies, n) = bare_bodies(lighting, &[], camera.position, scene.render_origin);
                shown.bodies = bodies;
                shown.info[1] = n as f32;
            }
            self.window_reflections.kept = [None; PLANES];
            self.window_reflections.held = [None; PLANES];
            self.window_reflections.waiting.clear();
            self.show_window_reflections(shown);
            return;
        }
        let size = picture_size(level, width, height);
        if self.window_reflections.size != size || self.window_reflections.target.is_none() {
            let (texture, view) = pictures(&self.device, self.format, size);
            self.window_reflections.texture = texture;
            self.window_reflections.view = view;
            self.window_reflections.size = size;
            self.window_reflections.kept = [None; PLANES];
            if let Some(old) = self.window_reflections.target.take() {
                self.free_texture(scene, old);
            }
            self.window_reflections.target = Some(self.add_render_texture(scene, size.0, size.1));
            scene.camera_bind_group = None;
        }
        let Some(target) = self.window_reflections.target else {
            return;
        };
        if (camera.position - scene.render_origin).abs().max_element() > 200.0 {
            self.set_render_origin(scene, (camera.position / 100.0).floor() * 100.0);
        }
        let mut light = lighting.clone();
        light.shadows = self.options.mirror_shadows && lighting.shadows;
        light.window_reflections = 0;
        let aspect = width as f32 / height.max(1) as f32;
        let wants: Vec<(Plane, Option<f32>)> = sides
            .iter()
            .map(|(p, bus, size)| (*p, bus.map(|_| *size)))
            .collect();
        let state = &mut self.window_reflections;
        let chosen = choose(&mut state.held, &mut state.waiting, &wants, step);
        let of_buses: Vec<(usize, usize, f32)> = chosen
            .iter()
            .filter_map(|(k, i)| sides[*i].1.map(|bus| (*k, bus, sides[*i].2)))
            .collect();
        let fine = finest(&mut state.held, &of_buses);
        let held = state.held;
        let come_in = |k: usize| held[k].map_or(1.0, |h| h.shown);
        let mut mirroring: Vec<(usize, f32)> = Vec::new();
        for (k, bus, _) in &of_buses {
            match mirroring.iter_mut().find(|m| m.0 == *bus) {
                Some(m) => m.1 = m.1.max(come_in(*k)),
                None => mirroring.push((*bus, come_in(*k))),
            }
        }
        let used: Vec<(usize, Plane)> = chosen.iter().map(|(k, i)| (*k, sides[*i].0)).collect();
        let kept = &self.window_reflections.kept;
        let frame = self.window_reflections.frame + 1;
        let due = due(kept, &used, camera, level, frame);
        self.window_reflections.frame = frame;
        if !due.is_empty() {
            self.show_window_reflections(Uniform::default());
        }
        let mut shown = Uniform::default();
        for ((k, plane), (_, side)) in used.iter().zip(&chosen) {
            let k = *k;
            let bus = sides[*side].1;
            let (share, sections) = match bus {
                Some(i) => (
                    lighting.mirroring_buses[i].0,
                    &lighting.mirroring_buses[i].1,
                ),
                None => (1.0, &lighting.own_buses),
            };
            let (min_size, far) = match bus {
                Some(_) if bus == fine => detail(level),
                Some(_) => detail(1),
                None => (0.0, 40.0),
            };
            let origin = scene.render_origin;
            let d = plane.normal.dot((plane.point - origin).as_vec3());
            let cut = plane.normal.extend(-d);
            let inner = if bus.is_none() { INNER_CUT } else { 0.0 };
            if due.contains(&k) {
                light.min_obj_size = lighting.min_obj_size.max(min_size);
                self.window_reflections.skip.clear();
                if bus.is_some() {
                    self.window_reflections.skip = sections.iter().map(|s| s.0).collect();
                } else {
                    self.window_reflections.only = Some(Inside {
                        sections: sections.clone(),
                        driver: lighting.own_driver.clone(),
                        without_driver: lighting.hide_driver_reflection,
                    });
                }
                let mut eye = mirrored(camera, plane);
                eye.far = camera.far.min(far);
                eye.fov_deg = widened(camera.fov_deg);
                self.window_reflections.clip = Some(cut - Vec4::W * inner);
                self.render_to_texture(scene, target, &eye, &light, aspect);
                self.window_reflections.clip = None;
                self.window_reflections.only = None;
                self.keep_window_reflection(scene, target, k as u32);
                self.window_reflections.kept[k] = Some(Kept {
                    plane: *plane,
                    camera: *camera,
                    drawn: frame,
                    view_proj: eye.view_proj(aspect, origin),
                    origin,
                });
            }
            let Some(picture) = self.window_reflections.kept[k] else {
                continue;
            };
            shown.planes[k] = cut.to_array();
            shown.view_proj[k] = picture.view_proj_from(origin, plane).to_cols_array_2d();
            let share = share * nearness(distance_to_bus(camera.position, sections)) * come_in(k);
            let road = (plane.point.z - origin.z) as f32 - plane.half[1] - 0.3;
            let full = if bus.is_none() { 0.15 } else { 0.8 };
            let come = (plane.ahead(camera.position) / full).clamp(0.0, 1.0) as f32;
            shown.shares[k] = [share, plane.depth, come, road];
            shown.buses[k] = reach(sections, origin).to_array();
            shown.glass[k] = match plane.inside {
                None => [20.0, 1.0, 1.0, 0.0],
                Some((_, side)) => {
                    let [base, rim] = if side == 2 { INNER_FRONT } else { INNER_SIDE };
                    [INNER_REACH, base, rim, 1.0]
                }
            };
        }
        self.window_reflections.skip.clear();
        for k in 0..PLANES {
            if !used.iter().any(|(u, _)| *u == k) {
                self.window_reflections.kept[k] = None;
            }
        }
        shown.info[0] = used.iter().map(|(k, _)| k + 1).max().unwrap_or(0) as f32;
        let (bodies, n) = bare_bodies(lighting, &mirroring, camera.position, scene.render_origin);
        shown.bodies = bodies;
        shown.info[1] = n as f32;
        self.show_window_reflections(shown);
    }

    fn keep_window_reflection(&self, scene: &Scene, target: TextureId, layer: u32) {
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("window reflection"),
            });
        let from = &scene.textures[target];
        encoder.copy_texture_to_texture(
            from.texture.as_image_copy(),
            wgpu::TexelCopyTextureInfo {
                texture: &self.window_reflections.texture,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: 0,
                    y: 0,
                    z: layer,
                },
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::Extent3d {
                width: from.size.0,
                height: from.size.1,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit([encoder.finish()]);
    }

    fn show_window_reflections(&mut self, shown: Uniform) {
        let lit = shown.info[0] + shown.info[1] > 0.0;
        if lit || self.window_reflections.lit {
            self.queue.write_buffer(
                &self.window_reflections.uniform,
                0,
                bytemuck::bytes_of(&shown),
            );
        }
        self.window_reflections.lit = lit;
    }
}

#[cfg(test)]
#[path = "window_reflections_tests.rs"]
mod tests;
