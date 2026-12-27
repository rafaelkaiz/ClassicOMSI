//! Which textures of the AI's vehicles are kept whole: those of a set some vehicle of which
//! is big enough on the screen to show more than a reduced texture holds. The others give
//! their finest levels back, and get them again through the texture budget's restores when a
//! vehicle of theirs comes near (`docs/OMSI_TEXTURES.md` has Omsi.exe's rule, which this
//! follows by the size on the screen but in pixels, so that nothing drawn loses detail).

use super::*;

/// A vehicle whose sphere is at least this many pixels high, over its
/// `[tex_detail_factor]`, is drawn from its whole textures.
const WHOLE_FROM_PIXELS: f32 = omsi_texture::gpu::REDUCED_SIDE as f32;
/// How long no vehicle has needed a texture whole before it is reduced.
const UNWANTED_FOR: std::time::Duration = std::time::Duration::from_secs(10);
/// Textures reduced in one look at most.
const REDUCTIONS_A_LOOK: usize = 1;

/// A vehicle of the AI in a look: the set it is drawn with, how far it is from the camera and
/// its model's `[tex_detail_factor]`.
pub struct VehicleSeen<'a> {
    pub set: &'a VehicleKey,
    pub distance: f32,
    pub tex_detail: f32,
}

/// Whether a sphere of `radius` at `distance` shows more than a reduced texture holds, in a
/// picture `height` pixels high with a vertical field of view of `fov_y` radians.
pub(super) fn needs_whole(
    radius: f32,
    distance: f32,
    tex_detail: f32,
    fov_y: f32,
    height: f32,
) -> bool {
    let size = 2.0 * radius / (distance.max(0.01) * fov_y.max(1e-3));
    size * height >= WHOLE_FROM_PIXELS * tex_detail.max(1e-3)
}

/// How many of its finest levels a `w` x `h` texture of `levels` levels gives back to be
/// at most `side` a side (halves of whole 4x4 blocks only, for the compressed ones).
pub(super) fn levels_over(w: u32, h: u32, levels: u32, side: u32) -> u32 {
    let (mut w, mut h, mut n) = (w, h, 0);
    while w.max(h) > side && n + 1 < levels && (w / 2) % 4 == 0 && (h / 2) % 4 == 0 {
        w /= 2;
        h /= 2;
        n += 1;
    }
    n
}

impl World {
    /// One look, four times a second: the textures of the sets no vehicle in `seen` needs
    /// whole are reduced once that has lasted `UNWANTED_FOR`, and those reduced that one
    /// needs now are let through to the budget's restores. The player's own stay whole.
    /// Returns how many were reduced.
    pub fn vehicle_texture_look(
        &self,
        renderer: &Renderer,
        scene: &mut Scene,
        seen: &[VehicleSeen],
        fov_y: f32,
        height: f32,
    ) -> usize {
        if omsi_cfg::flags::OMSI_DEBUG_WHOLE_TEXTURES.is_set() {
            return 0;
        }
        let mut wanted: hashbrown::HashSet<PathBuf> = hashbrown::HashSet::new();
        {
            let sets = self.vehicle_gpu.lock();
            let mut radii: HashMap<&VehicleKey, f32> = HashMap::new();
            for v in seen {
                let Some(set) = sets.get(v.set) else {
                    continue;
                };
                let radius = *radii.entry(v.set).or_insert_with(|| {
                    set.meshes
                        .iter()
                        .filter_map(|(id, _)| scene.meshes.get(*id))
                        .filter(|m| m.bounds_radius > 0.0)
                        .map(|m| m.bounds_center.length() + m.bounds_radius)
                        .fold(0.0f32, f32::max)
                });
                if needs_whole(radius, v.distance, v.tex_detail, fov_y, height) {
                    wanted.extend(set.textures.iter().cloned());
                }
            }
        }
        let now = std::time::Instant::now();
        let player = self.player_textures.lock();
        let vehicles = self.vehicle_textures.lock();
        let mut gpu = self.gpu.lock();
        for (p, e) in gpu.vehicle_restores.iter_mut().filter(|(_, e)| e.far) {
            let hold = !wanted.contains(p);
            if e.hold && !hold {
                e.retry_after = now;
            }
            e.hold = hold;
        }
        let mut unwanted = self.vehicle_unwanted.lock();
        unwanted.retain(|p, _| vehicles.contains_key(p) && !wanted.contains(p));
        let mut drops = renderer.begin_level_drops();
        let mut shrunk: Vec<TextureId> = Vec::new();
        for (path, (id, _)) in vehicles.iter() {
            if shrunk.len() >= REDUCTIONS_A_LOOK {
                break;
            }
            if wanted.contains(path)
                || player.contains(path)
                || gpu.vehicle_restores.contains_key(path)
                || path.to_string_lossy().ends_with("#bump")
            {
                continue;
            }
            let since = *unwanted.entry(path.clone()).or_insert(now);
            if now.duration_since(since) < UNWANTED_FOR {
                continue;
            }
            let Some((w, h, levels)) = renderer.texture_levels(scene, *id) else {
                continue;
            };
            let n = levels_over(w, h, levels, omsi_texture::gpu::REDUCED_SIDE);
            if n == 0 {
                continue;
            }
            let before = scene.texture_bytes_of(*id);
            if renderer.drop_top_levels_in(&mut drops, scene, *id, n) {
                gpu.track_far_vehicle_texture(path, *id, (w, h), before);
                shrunk.push(*id);
            }
        }
        renderer.finish_level_drops(drops);
        drop((unwanted, gpu, vehicles, player));
        renderer.rebind_textures(scene, &shrunk);
        if omsi_cfg::flags::OMSI_PROFILE.is_set() && now.elapsed().as_secs_f64() > 0.001 {
            log::info!(
                "vehicle textures: {} reduced in {:.1} ms",
                shrunk.len(),
                now.elapsed().as_secs_f64() * 1000.0
            );
        }
        shrunk.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_vehicle_small_on_the_screen_does_not_need_its_whole_textures() {
        // a bus (6 m sphere) in a 1080 pixel picture with a 45 degree view
        let fov = 45f32.to_radians();
        assert!(needs_whole(6.0, 30.0, 1.0, fov, 1080.0));
        assert!(!needs_whole(6.0, 80.0, 1.0, fov, 1080.0));
        // its model asks for detail from twice as far, a bigger picture from farther too
        assert!(needs_whole(6.0, 80.0, 0.5, fov, 1080.0));
        assert!(needs_whole(6.0, 80.0, 1.0, fov, 1440.0));
        // zoomed in, a far one is big again
        assert!(needs_whole(6.0, 200.0, 1.0, 10f32.to_radians(), 1080.0));
    }

    #[test]
    fn a_texture_gives_back_levels_down_to_the_reduced_side() {
        assert_eq!(levels_over(2048, 2048, 12, 256), 3);
        assert_eq!(levels_over(2048, 512, 12, 256), 3);
        assert_eq!(levels_over(256, 256, 9, 256), 0);
        // (no chain to fall back on, and no half of a 4x4 block)
        assert_eq!(levels_over(1024, 1024, 1, 256), 0);
        assert_eq!(levels_over(1000, 1000, 10, 256), 1);
    }
}
