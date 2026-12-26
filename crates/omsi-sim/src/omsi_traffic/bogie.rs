//! `CalcBoogies` (0x7dd8b0, §8.8): a rail car's two bogies, each on its own path, and the
//! body between them.

use glam::DVec3;

use super::drive::BodyPose;
use super::lanes::{TrackList, check_path};
use super::network::Network;
use super::place::PathInfo;
use super::vehicle::{DelphiRandom, Densities};

/// §8.8: the wheel set's play either side of the track's centre (m, 0x7de9e0).
pub const FLANGE_PLAY: f32 = 0.009;
/// §8.8: the restitution of the flange (0x7dddaf).
pub const FLANGE_BOUNCE: f32 = 0.1;

/// A path's `rail_enh` (§8.8): the track's irregularities.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct RailEnh {
    pub no_fade: bool,
    pub wave_y: f32,
    pub amp_y: f32,
    pub exp_y: i32,
    pub wave_h: f32,
    pub amp_h: f32,
    pub exp_h: i32,
}

impl RailEnh {
    /// The eight values of `[rail_enh]`, taken in the record's order from +0x00 (§8.8).
    pub fn from_values(v: &[f32; 8]) -> RailEnh {
        RailEnh {
            no_fade: v[1] != 0.0,
            wave_y: v[2],
            amp_y: v[3],
            exp_y: v[4] as i32,
            wave_h: v[5],
            amp_h: v[6],
            exp_h: v[7] as i32,
        }
    }
}

/// What the vehicle file gives `CalcBoogies` (0x7cc43d..0x7cc869).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct BogieSpec {
    /// `[boogies]`: each bogie's distance from the car's reference point.
    pub k: f32,
    pub ysoll_faktor: f32,
    /// Per metre.
    pub omega: f32,
    pub d: f32,
    /// `[rail_body_osc]`: the coupling of the accelerations, then ω and d of roll, pitch and
    /// height.
    pub body: [f32; 7],
}

impl BogieSpec {
    /// From `[boogies]`, `[sinus]` (r, g, c, d) and `[rail_body_osc]`.
    pub fn from_file(boogies: f32, sinus: Option<[f32; 4]>, body: Option<[f32; 7]>) -> BogieSpec {
        let [r, g, c, d] = sinus.unwrap_or_default();
        let lever = r * (g / 2.0);
        BogieSpec {
            k: boogies,
            ysoll_faktor: if c == 0.0 { 0.0 } else { lever / c },
            omega: if lever == 0.0 {
                0.0
            } else {
                (c / lever).max(0.0).sqrt()
            },
            d,
            body: body.unwrap_or_default(),
        }
    }
}

/// §8.8 the noise (0x7f1fec): cosine steps between `sin((i + seed)² × 10000)ⁿ`.
pub fn noise(n: i32, seed: f32, u: f32) -> f32 {
    let i = u.trunc();
    let t = u - i;
    let at = |i: f32| ((i + seed).powi(2) * 10000.0).sin().powi(n);
    let c = (std::f32::consts::PI * t).cos();
    ((1.0 + c) * at(i) + (1.0 - c) * at(i + 1.0)) / 2.0
}

/// §8.8: the fade of the irregularities towards a path's two ends.
fn fade(z: f32, length: f32, wave: f32) -> f32 {
    let f = |a: f32| (1.0 - (std::f32::consts::PI * (2.0 * a / wave).min(1.0)).cos()) / 2.0;
    f(z).min(f(length - z))
}

/// §8.8: one of the two irregularities at `z` of a path, before its amplitude's fade.
fn irregularity(z: f32, wave: f32, exp: i32, seed: f32, warp: f32) -> f32 {
    let u = z / wave;
    noise(exp, seed, noise(1, seed + 30000.0, u) * warp + u + 20.0)
}

/// The limits of an [`Osc`]: where they lie, how fast they move, the restitution.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Limits {
    pub lo: f32,
    pub hi: f32,
    pub v_lo: f32,
    pub v_hi: f32,
    pub e: f32,
}

/// §8.8 the oscillator (0x7f2d04): `x` and `w`, the velocity over ω.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Osc {
    pub x: f32,
    pub w: f32,
}

impl Osc {
    /// One step `h` towards the target (`x0`, `v0`). Without ω it has no motion of its own
    /// and sits on the target (Omsi.exe divides by ω there).
    pub fn step(
        &mut self,
        (x0, v0): (f32, f32),
        omega: f32,
        d: f32,
        h: f32,
        reset: bool,
        limits: Option<&Limits>,
    ) {
        if omega == 0.0 {
            *self = Osc { x: x0, w: 0.0 };
            return;
        }
        if reset {
            *self = Osc {
                x: x0,
                w: v0 / omega,
            };
            return;
        }
        let (x, w) = (self.x - x0, self.w - v0 / omega);
        let r = x.hypot(w) * (-d * h / 2.0).exp();
        let phi = w.atan2(x) + omega * h;
        self.x = r * phi.cos() + x0;
        self.w = r * phi.sin() + v0 / omega;
        let Some(l) = limits else { return };
        if self.x > l.hi {
            self.x = l.hi;
            self.w = l.v_hi / omega + (-l.e * (self.w - l.v_hi / omega)).max(0.0);
        }
        if self.x < l.lo {
            self.x = l.lo;
            self.w = l.v_lo / omega + (-l.e * (self.w - l.v_lo / omega)).min(0.0);
        }
    }
}

/// One bogie (`Boogies[i]`): its own place on the network and its hunting state.
#[derive(Debug, Clone, PartialEq)]
pub struct Bogie {
    pub info: PathInfo,
    pub track: Option<TrackList>,
    /// `pathPos.y`: its height over the helper curve.
    pub height: f32,
    pub osc: Osc,
    /// The track's lateral offset under it at the last move.
    pub y_track: f32,
}

/// The body's own motion (`wagenkasten_*`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct BodyMotion {
    pub roll: Osc,
    pub pitch: Osc,
    pub height: Osc,
    pub last_pos: Option<DVec3>,
    pub velocity: DVec3,
}

/// The two bogies of a car and its body's motion.
#[derive(Debug, Clone, PartialEq)]
pub struct Bogies {
    pub spec: BogieSpec,
    /// 0 the car's own front bogie, 1 its rear one.
    pub pair: [Bogie; 2],
    pub body: BodyMotion,
    /// `boogies_reset`.
    pub reset: bool,
}

/// Where a tile stands for `CalcBoogies`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TileState {
    /// `isnearkachel`: the irregularities and the hunting run.
    pub near: bool,
    /// `renderMe`: the body is placed between the bogies.
    pub drawn: bool,
}

impl Bogies {
    /// §8.6 (0x7dce44): puts the two bogies `k` behind and ahead of the car's place. For
    /// the train's last car (`as_last`) the place given is that of its rear bogie, and the
    /// car moves `k` forward.
    pub fn set(
        spec: BogieSpec,
        car: &mut PathInfo,
        track: &Option<TrackList>,
        reversed: bool,
        as_last: bool,
        net: &Network,
    ) -> Bogies {
        let s = if car.reverse { -1.0 } else { 1.0 };
        if as_last {
            car.path_pos.z += s * spec.k;
        }
        let height = net.path(car.path).map_or(0.0, |p| p.offset_y);
        let at = |dz: f32| {
            let mut info = car.clone();
            info.railroad = true;
            info.path_pos.z += dz;
            Bogie {
                info,
                track: track.clone(),
                height,
                osc: Osc::default(),
                y_track: 0.0,
            }
        };
        let (front, rear) = (at(s * spec.k), at(-s * spec.k));
        Bogies {
            spec,
            pair: if reversed {
                [rear, front]
            } else {
                [front, rear]
            },
            body: BodyMotion::default(),
            reset: true,
        }
    }

    /// §8.7: the train turns round under the car.
    pub fn turn_round(&mut self) {
        for b in &mut self.pair {
            b.info.reverse = !b.info.reverse;
        }
        self.reset = true;
    }

    /// §8.8 `CalcBoogies`: moves both bogies `ds` on and, on a drawn tile, gives the body's
    /// pose. `Err` when a bogie ran off the network: the car loses its path.
    #[allow(clippy::too_many_arguments)]
    pub fn calc(
        &mut self,
        net: &Network,
        dens: &impl Densities,
        rng: &mut DelphiRandom,
        ds: f32,
        dt: f32,
        tile: TileState,
        reversed: bool,
    ) -> Result<Option<BodyPose>, ()> {
        let (spec, reset) = (self.spec, self.reset);
        for b in &mut self.pair {
            let s = if b.info.reverse { -1.0 } else { 1.0 };
            b.info.path_pos.z += s * ds;
            if tile.near {
                b.hunt(net, &spec, s, ds, reset);
            }
            if !check_path(net, dens, rng, &mut b.info, &mut b.track, None) {
                return Err(());
            }
        }
        self.reset = false;
        if !tile.drawn {
            return Ok(None);
        }
        Ok(self.body(net, dt, reversed, reset))
    }

    /// §8.8: the body on the middle of the two bogies, with its own roll, pitch and height.
    fn body(&mut self, net: &Network, dt: f32, reversed: bool, reset: bool) -> Option<BodyPose> {
        let mut points = [DVec3::ZERO; 2];
        let mut cant = 0.0;
        for (p, b) in points.iter_mut().zip(&self.pair) {
            let seg = net.path(b.info.path)?;
            let (z, x) = (b.info.path_pos.z as f64, b.info.path_pos.x as f64);
            *p = seg.curve.offset_point(z, x, b.height as f64);
            let s = if b.info.reverse { -1.0 } else { 1.0 };
            cant += s * seg.curve.cant_at(z) / 100.0 / 2.0;
        }
        if reversed {
            cant = -cant;
        }
        let pos = (points[0] + points[1]) / 2.0;
        let line = points[0] - points[1];
        let heading = line.x.atan2(line.y);
        let pitch = -line.z.atan2(line.truncate().length());
        let m = &mut self.body;
        let mut accel = DVec3::ZERO;
        if let Some(last) = m
            .last_pos
            .filter(|l| (pos - *l).length() < 200.0 && dt > 0.0)
        {
            let v = (pos - last) / dt as f64;
            accel = v - m.velocity;
            m.velocity = v;
        }
        m.last_pos = Some(pos);
        let (sh, ch) = heading.sin_cos();
        let (mut a_x, mut a_z) = (
            (accel.x * ch - accel.y * sh) as f32,
            (accel.x * sh + accel.y * ch) as f32,
        );
        if a_x.abs() > 10.0 || a_z.abs() > 10.0 || accel.z.abs() > 10.0 {
            (a_x, a_z) = (0.0, 0.0);
        }
        let [k, w_roll, d_roll, w_pitch, d_pitch, w_height, d_height] = self.spec.body;
        if w_roll != 0.0 {
            m.roll.w += a_x / w_roll * k;
        }
        if w_pitch != 0.0 {
            m.pitch.w += a_z / w_pitch * k;
        }
        m.roll
            .step((cant.atan() as f32, 0.0), w_roll, d_roll, dt, reset, None);
        m.pitch
            .step((pitch as f32, 0.0), w_pitch, d_pitch, dt, reset, None);
        m.height
            .step((pos.z as f32, 0.0), w_height, d_height, dt, reset, None);
        Some(BodyPose {
            pos: DVec3::new(pos.x, pos.y, m.height.x as f64),
            heading,
            pitch: m.pitch.x as f64,
            roll: -m.roll.x as f64,
        })
    }
}

impl Bogie {
    /// §8.8 step 2: the track's irregularities under the bogie and its hunting between the
    /// rails, on a near tile.
    fn hunt(&mut self, net: &Network, spec: &BogieSpec, s: f32, ds: f32, reset: bool) {
        let Some(seg) = net.path(self.info.path) else {
            return;
        };
        let (z, id) = (self.info.path_pos.z, self.info.path);
        let key = (id.tile + id.path) as f32;
        let enh = seg.rail_enh.unwrap_or_default();
        let faded = |v: f32| {
            if enh.no_fade {
                v
            } else {
                v * fade(z, seg.length, enh.wave_y)
            }
        };
        let last = self.y_track;
        self.y_track = if enh.amp_y > 0.0 {
            faded(irregularity(z, enh.wave_y, enh.exp_y, key / 10000.0, 0.75)) * enh.amp_y
        } else {
            0.0
        };
        let y_soll = self.y_track - s * spec.ysoll_faktor * seg.curvature() as f32;
        let drift = if ds == 0.0 {
            0.0
        } else {
            (self.y_track - last) / ds
        };
        let limits = Limits {
            lo: self.y_track - FLANGE_PLAY,
            hi: self.y_track + FLANGE_PLAY,
            v_lo: drift,
            v_hi: drift,
            e: FLANGE_BOUNCE,
        };
        self.osc
            .step((y_soll, 0.0), spec.omega, spec.d, ds, reset, Some(&limits));
        self.info.path_pos.x = s * self.osc.x;
        let h = if enh.amp_h > 0.0 {
            faded(irregularity(z, enh.wave_h, enh.exp_h, key / 9000.0, 0.55)) * enh.amp_h
        } else {
            0.0
        };
        self.height = h + seg.offset_y;
    }
}
