//! Modern: the light a lit saloon's ceiling and walls throw back into it. The lamps
//! (`[interiorlight]`) light only the meshes that name them, as in OMSI 2; this reaches the
//! rest.

use glam::DVec3;

use crate::PointLight;
use crate::lighting::GpuPointLight;

/// A section of the player's vehicle: its origin, heading (degrees) and `[boundingbox]`.
pub(crate) type Section = (DVec3, f64, [f32; 6]);

/// How much of a lamp's light comes back.
const SHARE: f32 = 0.25;
const MOST: usize = crate::MAX_LAMPS_PER_MESH as usize;

/// A lamp's place in the section's box, grown by a hand for the lamps set into the ceiling.
fn holds(s: &Section, p: DVec3) -> bool {
    let [w, l, h, x, y, z] = s.2;
    crate::point_in_vehicle_box(p, &(s.0, s.1, [w + 0.4, l + 0.4, h + 0.4, x, y, z]))
}

/// Lay the lit lamps in `sections` behind the frame's lights, each once however many meshes
/// name it. Returns their lamp code (`LAMP_CODE_STRIDE`), 0 without any.
pub(crate) fn append(
    lamps: &[PointLight],
    sections: &[Section],
    ro: DVec3,
    out: &mut Vec<GpuPointLight>,
) -> f32 {
    if sections.is_empty() {
        return 0.0;
    }
    let mut lit: Vec<&PointLight> = Vec::new();
    for l in lamps.iter().filter(|l| l.intensity > 0.0) {
        if lit.len() < MOST
            && sections.iter().any(|s| holds(s, l.position))
            && !lit
                .iter()
                .any(|o| o.position.distance_squared(l.position) < 1e-4)
        {
            lit.push(l);
        }
    }
    if lit.is_empty() {
        return 0.0;
    }
    let first = out.len() as u32;
    out.extend(lit.iter().map(|l| {
        let mut g = crate::lighting::gpu_light(l, (l.position - ro).as_vec3());
        g.color[3] *= SHARE;
        g
    }));
    (first * crate::LAMP_CODE_STRIDE + lit.len() as u32) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lamp(x: f64, y: f64, z: f64, intensity: f32) -> PointLight {
        PointLight {
            position: DVec3::new(x, y, z),
            radius: 100.0,
            core: 1.4,
            intensity,
            ..Default::default()
        }
    }

    #[test]
    fn the_lit_lamps_of_the_bus_are_laid_down_once_each() {
        let bus = [(
            DVec3::new(100.0, 0.0, 0.0),
            90.0,
            [2.5, 12.0, 3.0, 0.0, 0.0, 1.5],
        )];
        let lamps = [
            lamp(105.0, 0.0, 2.9, 1.0),
            lamp(105.0, 0.0, 2.9, 1.0),
            lamp(95.0, 0.0, 2.9, 0.0),
            lamp(95.5, 0.5, 2.9, 1.0),
            lamp(100.0, 5.0, 2.9, 1.0),
        ];
        let mut out = Vec::new();
        let code = append(&lamps, &bus, DVec3::ZERO, &mut out) as u32;
        assert_eq!(code, 2);
        assert_eq!(out[1].pos[0], 95.5);
        assert_eq!(append(&lamps, &[], DVec3::ZERO, &mut out), 0.0);
        assert_eq!(append(&lamps[2..3], &bus, DVec3::ZERO, &mut out), 0.0);
        assert_eq!(out.len(), 2);
    }
}
