use crate::lighting::GpuPointLight;
use glam::{DVec3, Mat4, Vec3};

/// The glass between two positions of a wiper blade (its ends, in the vehicle's frame) and how
/// wet it is along each: 0 just wiped, 1 as wet as the glass the blade does not reach.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WipeStrip {
    pub from: [Vec3; 2],
    pub to: [Vec3; 2],
    pub wet: [f32; 2],
}

/// The wiped glass of one vehicle of the traffic.
#[derive(Clone, Debug)]
pub struct PaneWipes {
    pub id: u64,
    pub position: DVec3,
    pub rotation: Mat4,
    pub strips: Vec<WipeStrip>,
}

/// Lay the wiped glass behind the frame's lights, which every pane's shader can read: a header
/// for each vehicle (centre and radius, first strip and count), then the strips. Returns where
/// the headers start and how many there are.
pub(crate) fn append(wipes: &[PaneWipes], ro: DVec3, out: &mut Vec<GpuPointLight>) -> [f32; 2] {
    let base = out.len();
    let mut first = base + wipes.len();
    let at = |w: &PaneWipes, p: Vec3| (w.position - ro).as_vec3() + w.rotation.transform_vector3(p);
    for w in wipes {
        let ends = || w.strips.iter().flat_map(|s| s.from.into_iter().chain(s.to));
        let (mut lo, mut hi) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
        for p in ends() {
            lo = lo.min(p);
            hi = hi.max(p);
        }
        let radius = if w.strips.is_empty() {
            0.0
        } else {
            (hi - lo).length() * 0.5 + 0.3
        };
        let centre = if w.strips.is_empty() {
            Vec3::ZERO
        } else {
            (lo + hi) * 0.5
        };
        out.push(GpuPointLight {
            pos: at(w, centre).extend(radius).to_array(),
            color: [first as f32, w.strips.len() as f32, 0.0, 0.0],
            dir: [0.0; 4],
            extra: [0.0; 4],
        });
        first += w.strips.len();
    }
    for w in wipes {
        for s in &w.strips {
            out.push(GpuPointLight {
                pos: at(w, s.from[0]).extend(s.wet[0]).to_array(),
                color: at(w, s.from[1]).extend(s.wet[1]).to_array(),
                dir: at(w, s.to[0]).extend(0.0).to_array(),
                extra: at(w, s.to[1]).extend(0.0).to_array(),
            });
        }
    }
    [base as f32, wipes.len() as f32]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_strips_follow_the_lights_in_the_render_frame() {
        let strip = |x: f32| WipeStrip {
            from: [Vec3::new(x, 5.0, 1.0), Vec3::new(x, 5.0, 2.0)],
            to: [Vec3::new(x + 0.2, 5.0, 1.0), Vec3::new(x + 0.2, 5.0, 2.0)],
            wet: [0.0, 0.5],
        };
        let bus = |id, strips| PaneWipes {
            id,
            position: DVec3::new(1010.0, 0.0, 0.0),
            rotation: Mat4::from_rotation_z(std::f32::consts::FRAC_PI_2),
            strips,
        };
        let mut out = vec![bytemuck::Zeroable::zeroed(); 3];
        let head = append(
            &[
                bus(1, vec![strip(0.0), strip(0.2)]),
                bus(2, vec![strip(0.4)]),
            ],
            DVec3::new(1000.0, 0.0, 0.0),
            &mut out,
        );
        assert_eq!(head, [3.0, 2.0]);
        assert_eq!(out.len(), 3 + 2 + 3);
        assert_eq!(out[3].color[..2], [5.0, 2.0]);
        assert_eq!(out[4].color[..2], [7.0, 1.0]);
        let p = Vec3::from_slice(&out[5].pos);
        assert!((p - Vec3::new(5.0, 0.0, 1.0)).length() < 1e-4, "{p}");
        assert_eq!((out[5].pos[3], out[5].color[3]), (0.0, 0.5));
        assert!(out[3].pos[3] > 0.5);
    }
}
