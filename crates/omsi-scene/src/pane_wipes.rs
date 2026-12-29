//! The wipers of the traffic's buses clear the rain ClassicOMSI lays on their windscreens.
//! OMSI 2 keeps the glass of a bus of the AI dry, so there is nothing of it to follow here.

use glam::{DVec3, Mat4, Vec3};
use omsi_render::{PaneWipes, Scene, WipeStrip};
use omsi_sim::vehicle::{VehicleType, wiper_blades};
use std::collections::HashMap;

/// How far apart the kept positions of a blade are (m, at its middle).
const STEP: f32 = 0.2;
const MAX_POSITIONS: usize = 16;
/// Beyond this distance no drops are drawn (`pane_rain`).
pub const NEAR: f64 = 80.0;
/// The nearest buses whose wipers clear their glass.
const MAX_BUSES: usize = 8;

fn middle(e: [Vec3; 2]) -> Vec3 {
    (e[0] + e[1]) * 0.5
}

/// Where a blade has passed: its positions in the order of its stroke, with how wet the glass
/// is there again.
#[derive(Default)]
struct BladeTrack {
    positions: Vec<([Vec3; 2], f32)>,
    at: f32,
}

impl BladeTrack {
    fn advance(&mut self, ends: [Vec3; 2], refill: f32) {
        for (_, wet) in &mut self.positions {
            *wet = (*wet + refill).min(1.0);
        }
        let m = middle(ends);
        let Some(last) = self.positions.len().checked_sub(1) else {
            self.positions.push((ends, 1.0));
            return;
        };
        let mid = |k: usize| middle(self.positions[k].0);
        if last == 0 {
            if m.distance(mid(0)) > 0.02 {
                self.positions[0].1 = 0.0;
                self.positions.push((ends, 0.0));
                self.at = 1.0;
            }
            return;
        }
        let (mut now, mut best) = (0.0, f32::INFINITY);
        for k in 0..last {
            let (a, b) = (mid(k), mid(k + 1));
            let along = (m - a).dot(b - a) / a.distance_squared(b).max(1e-6);
            let t = along.clamp(0.0, 1.0);
            let d = m.distance_squared(a.lerp(b, t));
            if d < best {
                best = d;
                now = k as f32
                    + if (k == 0 && along < 0.0) || (k + 1 == last && along > 1.0) {
                        along
                    } else {
                        t
                    };
            }
        }
        let (lo, hi) = (self.at.min(now), self.at.max(now));
        for (k, (_, wet)) in self.positions.iter_mut().enumerate() {
            if (lo..=hi).contains(&(k as f32)) && hi - lo > 1e-3 {
                *wet = 0.0;
            }
        }
        if now > last as f32 {
            self.reach(ends, true);
            now = (self.positions.len() - 1) as f32;
        } else if now < 0.0 {
            self.reach(ends, false);
            now = 0.0;
        }
        self.at = now;
    }

    /// The blade stands beyond its last (or first) known position.
    fn reach(&mut self, ends: [Vec3; 2], forwards: bool) {
        let n = self.positions.len();
        let (end, before) = if forwards { (n - 1, n - 2) } else { (0, 1) };
        let apart = middle(self.positions[end].0).distance(middle(self.positions[before].0));
        if apart < STEP || n >= MAX_POSITIONS {
            self.positions[end] = (ends, 0.0);
        } else if forwards {
            self.positions.push((ends, 0.0));
        } else {
            self.positions.insert(0, (ends, 0.0));
        }
    }

    fn strips(&self) -> impl Iterator<Item = WipeStrip> + '_ {
        self.positions
            .windows(2)
            .filter(|w| w[0].1 < 1.0 || w[1].1 < 1.0)
            .map(|w| WipeStrip {
                from: w[0].0,
                to: w[1].0,
                wet: [w[0].1, w[1].1],
            })
    }
}

/// The wipers of the traffic near the camera.
#[derive(Default)]
pub struct PaneWipers {
    buses: HashMap<u64, Vec<BladeTrack>>,
    seen: Vec<(f64, PaneWipes)>,
    time: f64,
    refill: f32,
}

impl PaneWipers {
    /// Start a frame at the traffic's time `now` (s) while it rains `rain` (0..1).
    pub fn begin(&mut self, now: f64, rain: f32) {
        let dt = (now - self.time).clamp(0.0, 1.0) as f32;
        self.time = now;
        self.refill = rain * (0.09 + rain * 0.10) * dt;
        self.seen.clear();
    }

    /// A bus `distance` m from the camera; `mesh` gives a mesh's transform about `position`.
    pub fn follow(
        &mut self,
        id: u64,
        ty: &VehicleType,
        distance: f64,
        (position, rotation): (DVec3, Mat4),
        mesh: impl Fn(usize) -> Option<Mat4>,
    ) {
        if distance > NEAR {
            return;
        }
        let blades = wiper_blades::blades(ty);
        if blades.is_empty() {
            return;
        }
        let tracks = self.buses.entry(id).or_default();
        tracks.resize_with(blades.len(), Default::default);
        let back = rotation.inverse();
        for (blade, track) in blades.iter().zip(tracks.iter_mut()) {
            if let Some(m) = mesh(blade.mesh) {
                let ends = blade.ends.map(|p| (back * m).transform_point3(p));
                track.advance(ends, self.refill);
            }
        }
        let strips = tracks.iter().flat_map(|t| t.strips()).collect();
        let wipes = PaneWipes {
            id,
            position,
            rotation,
            strips,
        };
        self.seen.push((distance, wipes));
    }

    /// Hand the frame's wiped glass to the scene and forget the buses that have gone.
    pub fn finish(&mut self, scene: &mut Scene) {
        let seen = &self.seen;
        self.buses
            .retain(|id, _| seen.iter().any(|(_, w)| w.id == *id));
        self.seen.retain(|(_, w)| !w.strips.is_empty());
        self.seen.sort_by(|a, b| a.0.total_cmp(&b.0));
        self.seen.truncate(MAX_BUSES);
        scene.pane_wipes.clear();
        scene.pane_wipes.extend(self.seen.drain(..).map(|(_, w)| w));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arc(deg: f32) -> [Vec3; 2] {
        let (s, c) = deg.to_radians().sin_cos();
        [0.3, 1.0].map(|r| Vec3::new(c * r, 0.0, s * r))
    }

    fn sweep(t: &mut BladeTrack, from: f32, to: f32, refill: f32) {
        for k in 0..=30 {
            t.advance(arc(from + (to - from) * k as f32 / 30.0), refill);
        }
    }

    #[test]
    fn a_blade_clears_its_whole_stroke_and_the_rain_wets_it_again() {
        let mut t = BladeTrack::default();
        t.advance(arc(0.0), 0.0);
        assert_eq!(t.strips().count(), 0);
        sweep(&mut t, 0.0, 90.0, 0.0);
        let strips: Vec<_> = t.strips().collect();
        assert!((4..MAX_POSITIONS).contains(&strips.len()));
        assert!(strips.iter().all(|s| s.wet == [0.0, 0.0]));
        assert!(strips[0].from[1].distance(arc(0.0)[1]) < 1e-4);
        assert!(strips.last().unwrap().to[1].distance(arc(90.0)[1]) < 1e-3);
        for _ in 0..5 {
            t.advance(arc(90.0), 0.1);
        }
        assert!(t.strips().all(|s| (s.wet[0] - 0.5).abs() < 1e-4));
        let known = t.positions.len();
        sweep(&mut t, 90.0, 0.0, 0.01);
        assert_eq!(t.positions.len(), known);
        assert!(t.positions[0].1 < t.positions[known - 1].1);
        for _ in 0..200 {
            t.advance(arc(0.0), 0.1);
        }
        assert_eq!(t.strips().count(), 0);
    }

    #[test]
    fn a_bus_met_in_the_middle_of_a_stroke_learns_both_ends() {
        let mut t = BladeTrack::default();
        sweep(&mut t, 45.0, 90.0, 0.0);
        sweep(&mut t, 90.0, 0.0, 0.0);
        let ends: Vec<f32> = t.positions.iter().map(|p| p.0[1].z).collect();
        assert!(ends.windows(2).all(|w| w[0] < w[1]), "{ends:?}");
        assert!(ends[0].abs() < 1e-3 && (ends[ends.len() - 1] - 1.0).abs() < 1e-3);
    }
}
