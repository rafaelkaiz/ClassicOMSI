//! The light the map's lamps throw on the vehicles.
//!
//! Omsi.exe lights nothing with a street lamp itself: it reads the colour the tile's light map
//! has where the vehicle stands (0x61383c) and sets it as the ambient light for all of the
//! vehicle (0x7e6287 to 0x5a9220), inside and out, and for who rides in it (0x6ffea8).

use super::{LM_ATLAS_TILES, LM_TILE_PX};
use crate::{Renderer, Scene};
use glam::{DVec3, Vec3};

/// The light map atlas as the processor keeps it.
#[derive(Default)]
pub(crate) struct LightMapPicture {
    rgba: Vec<u8>,
    pub(crate) revision: u64,
}

impl LightMapPicture {
    const SIDE: usize = (LM_ATLAS_TILES * LM_TILE_PX) as usize;

    pub(crate) fn set_tile(&mut self, slot: (u32, u32), px: &[u8]) {
        self.rgba.resize(Self::SIDE * Self::SIDE * 4, 0);
        let row = LM_TILE_PX as usize * 4;
        let left = slot.0 as usize * row;
        let top = (slot.1 * LM_TILE_PX) as usize;
        for (y, line) in px.chunks_exact(row).enumerate() {
            let o = (top + y) * Self::SIDE * 4 + left;
            self.rgba[o..o + row].copy_from_slice(line);
        }
        self.revision += 1;
    }

    /// The colour (0..1) at `at`, with the atlas lying at `place` (see `set_light_map_place`).
    fn light_at(&self, place: (f64, f64, f64), at: DVec3) -> Option<Vec3> {
        let (x, y, side) = place;
        if side <= 0.0 || self.rgba.is_empty() {
            return None;
        }
        let (u, v) = ((at.x - x) / side, 1.0 - (at.y - y) / side);
        if !(0.0..=1.0).contains(&u) || !(0.0..=1.0).contains(&v) {
            return None;
        }
        let last = Self::SIDE - 1;
        let px = |t: f64| (t * Self::SIDE as f64 - 0.5).clamp(0.0, last as f64);
        let (u, v) = (px(u), px(v));
        let (x0, y0) = (u as usize, v as usize);
        let (x1, y1) = ((x0 + 1).min(last), (y0 + 1).min(last));
        let texel = |x: usize, y: usize| {
            let o = (y * Self::SIDE + x) * 4;
            Vec3::new(
                self.rgba[o] as f32,
                self.rgba[o + 1] as f32,
                self.rgba[o + 2] as f32,
            ) / 255.0
        };
        let (fx, fy) = (u.fract() as f32, v.fract() as f32);
        let top = texel(x0, y0).lerp(texel(x1, y0), fx);
        let bottom = texel(x0, y1).lerp(texel(x1, y1), fx);
        Some(top.lerp(bottom, fy))
    }
}

/// Seven bits a channel, which a parameter's f32 carries exactly.
fn pack(light: Vec3) -> u32 {
    let c = (light.clamp(Vec3::ZERO, Vec3::ONE) * 127.0)
        .round()
        .as_uvec3();
    (c.x << 14) | (c.y << 7) | c.z
}

impl Renderer {
    /// Take over the light map atlas of the renderer this one replaces.
    pub(crate) fn keep_light_map(&self, mut picture: LightMapPicture, place: (f64, f64, f64)) {
        if picture.rgba.is_empty() {
            return;
        }
        let side = LightMapPicture::SIDE as u32;
        self.queue.write_texture(
            self.lights.lm_atlas.as_image_copy(),
            &picture.rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(side * 4),
                rows_per_image: None,
            },
            wgpu::Extent3d {
                width: side,
                height: side,
                depth_or_array_layers: 1,
            },
        );
        picture.revision += 1;
        self.lights.lm_picture.replace(picture);
        self.lights.lm_place.set(place);
    }

    /// Bring the light of vehicles, objects and people up to date: of those that moved, or of all when the light
    /// maps changed.
    pub(crate) fn light_placed(&self, scene: &mut Scene) {
        let picture = self.lights.lm_picture.borrow();
        let place = self.lights.lm_place.get();
        let all = scene.dirty || scene.map_light_revision != picture.revision;
        scene.map_light_revision = picture.revision;
        let light = |scene: &mut Scene, k: usize| {
            let i = &mut scene.instances[k];
            if !i.vehicle_part() && !i.map_lit {
                return;
            }
            let now = picture.light_at(place, i.origin).map(pack);
            if i.map_light != now {
                i.map_light = now;
                Self::mark_changed(scene, k);
            }
        };
        if all {
            (0..scene.instances.len()).for_each(|k| light(scene, k));
            return;
        }
        for n in 0..scene.changed.len() {
            let k = scene.changed[n];
            light(scene, k);
        }
        (scene.uploaded_instances..scene.instances.len()).for_each(|k| light(scene, k));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_vehicle_takes_the_light_maps_colour_where_it_stands() {
        let mut p = LightMapPicture::default();
        let place = (0.0, 0.0, 1500.0);
        assert_eq!(p.light_at(place, DVec3::new(750.0, 750.0, 0.0)), None);
        let n = (LM_TILE_PX * LM_TILE_PX) as usize;
        p.set_tile((2, 0), &[255, 0, 51, 255].repeat(n));
        // the third tile from the west in the northern row
        let lit = p.light_at(place, DVec3::new(750.0, 1350.0, 34.0)).unwrap();
        assert!((lit - Vec3::new(1.0, 0.0, 0.2)).length() < 1e-4);
        assert_eq!(pack(lit), (127 << 14) | 25);
        assert_eq!(
            p.light_at(place, DVec3::new(750.0, 150.0, 34.0)),
            Some(Vec3::ZERO)
        );
        assert_eq!(p.light_at(place, DVec3::new(-10.0, 750.0, 0.0)), None);
        assert_eq!((pack(Vec3::ONE) + 2) as f32 as u32, pack(Vec3::ONE) + 2);
    }
}
