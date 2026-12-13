//! Point lights, coronas and smoke: what the frame's lights are, their grid on the GPU,
//! the lamps that cast shadows, and the light map tiles.

use crate::*;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct GpuPointLight {
    pub(crate) pos: [f32; 4],
    pub(crate) color: [f32; 4],
    /// Spot direction and cosine of the outer cone (-2 = a point light).
    pub(crate) dir: [f32; 4],
    /// Cosine of the inner cone, unused, a Direct3D spot's range (negative for the player's,
    /// 0 any other light), the radius.
    pub(crate) extra: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct GpuCorona {
    pub(crate) pos: [f32; 3],
    pub(crate) size: f32,
    pub(crate) color: [f32; 4],
    pub(crate) dir: [f32; 4],
    /// xyz: the up axis; w: rotating mode
    pub(crate) up: [f32; 4],
    /// x: inner cone cosine, y: z offset, z: flags
    pub(crate) extra: [f32; 4],
}

/// A point light in world space (`[maplight]`, `[interiorlight]`, headlights).
#[derive(Debug, Clone, Copy)]
pub struct PointLight {
    pub position: DVec3,
    pub radius: f32,
    pub color: [f32; 3],
    pub intensity: f32,
    /// A spot light's direction (zero = a point light) and the cosines of its inner and
    /// outer cone.
    pub direction: Vec3,
    pub cone: [f32; 2],
    /// A lamp in a housing - a street lamp's head, a platform's light (`[maplight]`).
    pub housed: bool,
    /// It lights a light-mapped surface too: a lamp that is not in the light map.
    pub over_light_map: bool,
    /// The distance an interior lamp shines at its full strength at (`[interiorlight]`).
    pub core: f32,
    /// A classic-picture spot with Direct3D's attenuation (the player's is vertex-lit).
    pub d3d_spot: Option<D3dSpot>,
}

/// A classic spot's source can lie inside the bus while `PointLight::position` stays at
/// its face for occlusion. Keep the actual source, not a setback along the beam direction:
/// the beam need not follow the vehicle's axis, especially on slopes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct D3dSpot {
    pub range: f32,
    pub source: DVec3,
    /// The player's `[spotlight]`, shaded through the camera uniform instead of the grid.
    pub player: bool,
}

impl Default for PointLight {
    fn default() -> Self {
        Self {
            position: DVec3::ZERO,
            radius: 0.0,
            color: [1.0; 3],
            intensity: 1.0,
            direction: Vec3::ZERO,
            cone: [1.0, 0.0],
            housed: false,
            over_light_map: false,
            core: 0.0,
            d3d_spot: None,
        }
    }
}

/// One particle of a `[smoke]` system (exhaust, boiling coolant, wheel spray, chimneys).
///
/// Omsi.exe draws its puffs (0x5a4180: fog and lighting off, blended over the scene, depth
/// tested but not written) as squares facing the screen, each turned by its own angle and
/// moved a tenth of a metre towards the eye in depth (0x5a2b5c), and lets them sink on
/// through the road, which cuts every one off in a straight line where it goes in. Under a
/// wheel's spray - dozens of fresh puffs a second, falling in - that is a stack of bright
/// bands across the road. Here a puff that knows its `ground` fades out over its lowest
/// part into it instead (see `vs_main` in corona.wgsl).
#[derive(Debug, Clone, Copy, Default)]
pub struct SmokeParticle {
    pub position: DVec3,
    /// Half its width (m).
    pub size: f32,
    pub color: [f32; 3],
    pub alpha: f32,
    /// The angle its picture is turned by about the line of sight (radians).
    pub spin: f32,
    /// How far its depth is moved towards the eye (m), its place and size on the screen
    /// kept: Omsi.exe's 0.1 for every `[smoke]` particle (0x5a1d54 sets it, 0x5a2b5c
    /// subtracts it from the view depth it projects the depth at).
    pub z_offset: f32,
    /// World z of the ground under it (the road its vehicle stands on): it fades out
    /// towards it, and one wholly under it is left out. `None`: drawn as it is.
    pub ground: Option<f64>,
}

/// How high over its ground a smoke puff of half width `size` fades out into it (m): a fifth
/// of its drawn radius, between 6 and 25 cm - enough that no line shows where the road
/// meets it, little enough that a wheel's spray, all but a few tens of centimetres of which
/// is under the road, still shows as the mist round the tyres Omsi.exe draws.
pub(crate) fn smoke_ground_fade(size: f32) -> f32 {
    (0.2 * 0.9 * size).clamp(0.06, 0.25)
}

/// The corona shader's sprite for a smoke particle (`extra.w` 3: the smoke branch of
/// `vs_main`): `dir` the cosine and sine of its spin, `up` its ground (relative to the
/// render origin `ro`, `up.y` 1 when it has one), its z offset and how high the fade into
/// the ground reaches. `None` for a puff too faint or small to draw, or wholly under its
/// ground.
pub(crate) fn smoke_sprite(p: &SmokeParticle, ro: DVec3) -> Option<GpuCorona> {
    if !(p.alpha > 0.002 && p.size > 0.0) {
        return None;
    }
    // (drawn at 0.9 of its size, see `vs_main`)
    if p.ground
        .is_some_and(|g| p.position.z + (p.size * 0.9) as f64 <= g)
    {
        return None;
    }
    let (sin, cos) = p.spin.sin_cos();
    let ground = p.ground.filter(|g| g.is_finite());
    Some(GpuCorona {
        pos: (p.position - ro).as_vec3().to_array(),
        size: p.size,
        color: [p.color[0], p.color[1], p.color[2], p.alpha.clamp(0.0, 1.0)],
        dir: [cos, sin, 0.0, 0.0],
        up: [
            ground.map(|g| (g - ro.z) as f32).unwrap_or(0.0),
            if ground.is_some() { 1.0 } else { 0.0 },
            p.z_offset.max(0.0),
            smoke_ground_fade(p.size),
        ],
        extra: [-2.0, 0.0, 0.0, 3.0],
    })
}

/// The light map atlas: tiles a side and pixels a tile.
pub const LM_ATLAS_TILES: u32 = 5;
pub const LM_TILE_PX: u32 = 256;

/// The snow track field (road_snow.wgsl): texels a side, and the metres it spans before it
/// wraps around (12.5 cm a texel), in tiles of `SNOW_TRACK_TILE` texels a side. It is a
/// storage buffer, tile after tile, each row after row, a texel an RGBA8 word: the scene's
/// fragment stage reads sixteen textures already, the most a device gives by default.
pub const SNOW_TRACK_TEXELS: u32 = 2048;
pub const SNOW_TRACK_TILE: u32 = 256;
pub const SNOW_TRACK_SIDE: f64 = 256.0;
/// The snow track field's buffer before the roads' snow first needs it (bytes).
pub(crate) const SNOW_TRACK_TOKEN: u64 = 16;

/// Whether this device draws the roads' built-up snow (road_snow.wgsl) - the one gate for
/// all of it: the camera group's layout and bind group (the field, binding 20), the scene
/// shader (road_snow_off.wgsl in its place), the field's buffer (a token one without it) and
/// the game's side (`omsi_scene::road_snow::enabled`: no field kept, no frame's work, and
/// the season's WinterSnowfall road textures as before). Known once the device is open.
pub fn road_snow_supported() -> bool {
    road_snow_supported_on(
        gl_backend(),
        omsi_cfg::flags::OMSI_GL_TEXTURE_UNITS.is_set(),
        array_path(),
    )
}

/// `road_snow_supported` on a device that is OpenGL (`gl`) or takes its layout (`gl_units`,
/// `OMSI_GL_TEXTURE_UNITS`) and reads its arrays as `path` has them: not on OpenGL, whose
/// sixteen texture units the scene's groups fill already and where the field might have no
/// storage buffer to live in, nor where the fragment stage has no storage buffers at all.
pub(crate) fn road_snow_supported_on(gl: bool, gl_units: bool, path: ArrayPath) -> bool {
    !gl && !gl_units && path != ArrayPath::NoStorage
}

/// A light corona sprite (`[light_enh]`, `[light_enh_2]`).
#[derive(Debug, Clone, Copy)]
pub struct Corona {
    pub position: DVec3,
    pub size: f32,
    pub color: [f32; 3],
    /// 0..2 (a `[light_enh_2]` fading variable of 2 is double brightness).
    pub brightness: f32,
    /// Facing direction (zero = omnidirectional) and cosine of the visibility half-cone
    /// (the outer cone: where it begins to be seen).
    pub direction: Vec3,
    pub cone_cos: f32,
    /// Cosine of the inner cone (full brightness); below `cone_cos` = no inner cone.
    pub inner_cos: f32,
    /// `[light_enh_2]` rotating: 0 a flat sprite facing `direction`, 1 turned to the viewer
    /// about `up`, 2 turned to the viewer about every axis (a billboard).
    pub rotating: u8,
    pub up: Vec3,
    /// How far the spot is moved from its place towards the viewer (m), so that a lamp
    /// inside its housing still shows; negative = the old default (half its size, at most
    /// half a metre).
    pub z_offset: f32,
    /// `[light_enh_2]` parameter bits: 1 star, 2 no fog, 4 only effects.
    pub flags: u8,
    /// Its picture: 0 the standard glow, else one registered with
    /// [`Renderer::set_corona_texture`] (a light's own `bitmap`, the fog cone's picture).
    pub texture: u16,
    /// A light's cone in the fog rather than its glow (OMSI's `light_cone.bmp` fan, see
    /// corona.wgsl): `size` is the fan's radius, `cone_cos` and `inner_cos` hold the outer
    /// and inner half angles (radians), `beam_width` the fog's visibility (m).
    pub beam: bool,
    pub beam_width: f32,
    /// The halo round a light in fog: a billboard of `size`, pulled
    /// towards the viewer, seen from in front of the light; the angles and the visibility
    /// travel as for a cone.
    pub halo: bool,
}

impl Default for Corona {
    fn default() -> Self {
        Corona {
            position: DVec3::ZERO,
            size: 0.1,
            color: [1.0; 3],
            brightness: 0.0,
            direction: Vec3::ZERO,
            cone_cos: -1.0,
            inner_cos: -2.0,
            rotating: 2,
            up: Vec3::Z,
            z_offset: -1.0,
            flags: 0,
            texture: 0,
            beam: false,
            beam_width: 0.0,
            halo: false,
        }
    }
}

pub(crate) const LIGHT_CELL: f32 = 25.0;

pub(crate) const LIGHT_GRID_SIDE: usize = 64;
/// (32: a depot or a bus interior with many lamps lost the farthest past 16 in a cell)
pub(crate) const LIGHT_CELL_CAP: usize = 32;
/// The lights a cell holds for the classic picture: Omsi.exe lights a draw with at most the
/// eight Direct3D lights nearest it, and the classic shader working through a cell's 32
/// for every pixel of a city at night halved the frame rate on small graphics chips (#1467).
pub(crate) const VANILLA_CELL_CAP: usize = 8;

/// How strongly light `l` (at `p`, radius `r`) lights a point `d2` (squared metres) away -
/// the classic shader's falloff - by which a full grid cell keeps its strongest lights.
fn cell_strength(intensity: f32, color: [f32; 3], r: f32, d2: f32) -> f32 {
    let r0 = r * 0.125;
    let d = d2.sqrt();
    intensity
        * (color[0] + color[1] + color[2])
        * (r0 * r0 / d2.max(0.01)).min(1.0)
        * (1.0 - d / r.max(0.01)).max(0.0)
}

/// A light that `point_lights` applies even where `map_k` is 0: a spot (`dir.w >= -1.5`,
/// whose cone factor replaces the map's share), or a non-housed vanilla point, the classic
/// headlight stand-in (`dir.x = 1`, `dir.w = -2`). A road light-mapped in the classic picture
/// takes none of the map's lamps, so these go first in every cell and the shader can stop at
/// the first lamp that does take `map_k` (#3723, `06_lights.wgsl`).
fn classic_road_light(l: &PointLight) -> bool {
    l.direction.length_squared() > 1e-6 || (l.over_light_map && !l.housed)
}

/// A light as the shaders read it, at `p` relative to the render origin.
pub(crate) fn gpu_light(l: &PointLight, p: Vec3) -> GpuPointLight {
    let spot = l.direction.length_squared() > 1e-6;
    let dir = if spot {
        l.direction.normalize().extend(l.cone[1]).to_array()
    } else if l.over_light_map {
        // (a vehicle's headlight stand-in: lights a light-mapped road too, see
        // shader.wgsl point_lights)
        [1.0, 0.0, 0.0, -2.0]
    } else if l.housed {
        // (z: a housed lamp, see `PointLight::housed`)
        [0.0, 0.0, -1.0, -2.0]
    } else {
        [0.0, 0.0, 0.0, -2.0]
    };
    // A Direct3D spot's declared range; negative for the player's, shaded through the
    // camera uniform instead of the grid. Other spots use `position` as their source.
    let extra = match l.d3d_spot.filter(|_| spot) {
        Some(s) => [
            l.cone[0],
            0.0,
            if s.player { -s.range } else { s.range },
            l.radius,
        ],
        None => [l.cone[0], l.core, 0.0, l.radius],
    };
    GpuPointLight {
        pos: [p.x, p.y, p.z, l.radius],
        color: [l.color[0], l.color[1], l.color[2], l.intensity],
        dir,
        extra,
    }
}

impl Renderer {
    /// Upload this frame's point lights into the light grid around the camera. Returns the
    /// grid origin (render-origin relative).
    pub(crate) fn prepare_lights(&self, scene: &mut Scene, cam_rel: Vec3) -> [f32; 4] {
        let ro = scene.render_origin;
        let side = LIGHT_GRID_SIDE;
        let half = side as f32 * LIGHT_CELL * 0.5;
        // snapped to whole cells, so that the grid stays the same while nothing moves
        let origin = [
            ((cam_rel.x - half) / LIGHT_CELL).floor() * LIGHT_CELL,
            ((cam_rel.y - half) / LIGHT_CELL).floor() * LIGHT_CELL,
        ];
        let mut gpu_lights: Vec<GpuPointLight> =
            Vec::with_capacity(scene.interior_lights.len() + scene.lights.len().max(1));
        // the vehicles' interior lamps first, at the indices their meshes name (they are in
        // no grid cell: only those meshes look them up)
        for l in &scene.interior_lights {
            gpu_lights.push(gpu_light(l, (l.position - ro).as_vec3()));
        }
        // The grid is made in a room kept all unused but for the cells the last one filled,
        // which are cleared first: half a megabyte set and compared twice a frame (the
        // window's picture and a mirror's) for the few thousand cells lamps reach.
        let cells = side * side;
        let mut grid = std::mem::take(&mut scene.grid_scratch);
        if grid.len() != cells * LIGHT_CELL_CAP {
            grid.clear();
            grid.resize(cells * LIGHT_CELL_CAP, u32::MAX);
            scene.grid_filled.clear();
        }
        for &c in &scene.grid_filled {
            let base = c as usize * LIGHT_CELL_CAP;
            grid[base..base + LIGHT_CELL_CAP].fill(u32::MAX);
        }
        scene.grid_filled.clear();
        let mut counts = std::mem::take(&mut scene.grid_counts);
        counts.clear();
        counts.resize(cells, 0);
        let mut strength = std::mem::take(&mut scene.grid_strength);
        strength.resize(cells * LIGHT_CELL_CAP, 0.0);
        let cap = VANILLA_CELL_CAP;
        let squares = omsi_cfg::flags::OMSI_LIGHT_GRID_SQUARES.is_set();
        // The classic shader walks a cell until an empty slot. A light-mapped road takes no
        // light from the map's lamps, so it can stop at the first one - but spots and the
        // classic headlight stand-ins still light it. Keep the two groups in their
        // camera-distance order within themselves (stable partition), and use that order both
        // for the GPU list and for the grid's indices.
        let mut order = Vec::with_capacity(scene.lights.len());
        let mut map_lamps = Vec::new();
        for (i, l) in scene.lights.iter().enumerate() {
            if classic_road_light(l) {
                order.push(i);
            } else {
                map_lamps.push(i);
            }
        }
        let road_light_inputs = order.len();
        order.extend(map_lamps);
        let mut road_light_end = 0u32;
        let mut replaced_cells: Vec<usize> = Vec::new();
        // A rejected candidate must not scan the entire full cell again.
        let mut weakest = vec![0u8; cells];
        let weakest_of = |strength: &[f32], base: usize| {
            (0..cap)
                .min_by(|&a, &b| strength[base + a].total_cmp(&strength[base + b]))
                .unwrap() as u8
        };
        for (pos, &i) in order.iter().enumerate() {
            let l = &scene.lights[i];
            if !(l.radius > 0.0 && l.intensity > 0.0) {
                continue;
            }
            let p = (l.position - ro).as_vec3();
            let x0 = ((p.x - l.radius - origin[0]) / LIGHT_CELL).floor();
            let x1 = ((p.x + l.radius - origin[0]) / LIGHT_CELL).floor();
            let y0 = ((p.y - l.radius - origin[1]) / LIGHT_CELL).floor();
            let y1 = ((p.y + l.radius - origin[1]) / LIGHT_CELL).floor();
            if x1 < 0.0 || y1 < 0.0 || x0 >= side as f32 || y0 >= side as f32 {
                continue;
            }
            let idx = gpu_lights.len() as u32;
            gpu_lights.push(gpu_light(l, p));
            if pos < road_light_inputs {
                road_light_end = gpu_lights.len() as u32;
            }
            // Keep the same cell coverage and light ranking, but prepare the
            // light's invariant data once, and the Y distance once per row.
            let radius2 = l.radius * l.radius;
            let spot = l.direction.length_squared() > 1e-6 || classic_road_light(l);
            for y in (y0.max(0.0) as usize)..=(y1.min(side as f32 - 1.0) as usize) {
                let row_y = origin[1] + (y as f32 + 0.5) * LIGHT_CELL;
                let cy = (row_y - p.y).abs() - LIGHT_CELL * 0.5;
                let dy2 = cy.max(0.0).powi(2);
                if dy2 >= radius2 && !squares {
                    continue;
                }
                for x in (x0.max(0.0) as usize)..=(x1.min(side as f32 - 1.0) as usize) {
                    // (its light at the cell's middle, or at its nearest point when the
                    // light stands in the cell)
                    let cx = (origin[0] + (x as f32 + 0.5) * LIGHT_CELL - p.x)
                        .abs()
                        .max(0.0)
                        - LIGHT_CELL * 0.5;
                    let d2 = cx.max(0.0).powi(2) + dy2;
                    if d2 >= radius2 && !squares {
                        continue;
                    }
                    let cell = y * side + x;
                    let n = counts[cell] as usize;
                    // (a spot - a headlight - counts as strong: it is the player's or a car's
                    // own light, which Omsi.exe gives a light of its own; past half the cell,
                    // a junction full of traffic would leave its street lamps out)
                    let base = cell * LIGHT_CELL_CAP;
                    // A vehicle's light keeps its place ahead of the map's lamps: they cannot
                    // push it past the point where the classic shader stops for a road.
                    let s = if spot
                        && strength[base..base + n]
                            .iter()
                            .filter(|&&x| x == f32::MAX)
                            .take(cap / 2)
                            .count()
                            < cap / 2
                    {
                        f32::MAX
                    } else {
                        cell_strength(l.intensity, l.color, l.radius, d2)
                    };
                    if n < cap {
                        if n == 0 {
                            scene.grid_filled.push(cell as u32);
                        }
                        grid[base + n] = idx;
                        strength[base + n] = s;
                        counts[cell] += 1;
                        if n + 1 == cap {
                            weakest[cell] = weakest_of(&strength, base);
                        }
                    } else if strength[base + weakest[cell] as usize] < s {
                        // Keep the same light ranking and first-minimum tie breaking.
                        let k = weakest[cell] as usize;
                        grid[base + k] = idx;
                        strength[base + k] = s;
                        weakest[cell] = weakest_of(&strength, base);
                        replaced_cells.push(cell);
                    } else if omsi_cfg::flags::OMSI_DEBUG_LIGHT_GRID.is_set() {
                        log::info!(
                            "light grid: cell ({x}, {y}) full, light at ({:.1}, {:.1}) radius {:.0} {} left out",
                            p.x,
                            p.y,
                            l.radius,
                            if l.direction.length_squared() > 0.5 {
                                "spot"
                            } else {
                                "point"
                            }
                        );
                    }
                }
            }
        }
        replaced_cells.sort_unstable();
        replaced_cells.dedup();
        for cell in replaced_cells {
            let base = cell * LIGHT_CELL_CAP;
            let n = counts[cell] as usize;
            // Re-partition surviving entries so classic_road_lights (< road_light_end) stay
            // ahead of map lamps even after an in-place eviction.
            grid[base..base + n].sort_by_key(|&g| g >= road_light_end);
        }
        scene.grid_counts = counts;
        scene.grid_strength = strength;
        // An empty grid contributes no light. Interior lamps use separate
        // indices, and all grid shaders already treat a zero cell size as off.
        // Still clear and upload the buffers normally to keep reactivation safe.
        let cell_size = if scene.grid_filled.is_empty() {
            0.0
        } else {
            LIGHT_CELL
        };
        self.send_lights(scene, gpu_lights, grid);
        [origin[0], origin[1], cell_size, side as f32]
    }

    /// Send the frame's lights and their grid to the GPU: only what differs from what the
    /// buffers hold is written (most lights and most cells stand still).
    fn send_lights(&self, scene: &mut Scene, mut gpu_lights: Vec<GpuPointLight>, grid: Vec<u32>) {
        if gpu_lights.is_empty() {
            gpu_lights.push(GpuPointLight {
                pos: [0.0; 4],
                color: [0.0; 4],
                dir: [0.0; 4],
                extra: [0.0; 4],
            });
        }
        let lbytes: &[u8] = bytemuck::cast_slice(&gpu_lights);
        let cells = LIGHT_GRID_SIDE * LIGHT_GRID_SIDE;
        let mut rebuilt = false;
        match &scene.light_buf {
            Some(b) if b.size() >= lbytes.len() as u64 => {
                // (only the lights from the first that changed to the last: most stand still)
                let unit = std::mem::size_of::<GpuPointLight>();
                let old = &scene.last_lights;
                let first = (0..lbytes.len() / unit).find(|k| {
                    old.get(k * unit..(k + 1) * unit) != Some(&lbytes[k * unit..(k + 1) * unit])
                });
                if let Some(first) = first {
                    let last = (first..lbytes.len() / unit)
                        .rev()
                        .find(|k| {
                            old.get(k * unit..(k + 1) * unit)
                                != Some(&lbytes[k * unit..(k + 1) * unit])
                        })
                        .unwrap_or(first);
                    b.write(
                        &self.queue,
                        (first * unit) as u64,
                        &lbytes[first * unit..(last + 1) * unit],
                    );
                }
            }
            _ => {
                let cap = (lbytes.len() * 2).max(64 * std::mem::size_of::<GpuPointLight>());
                let b = GpuArray::new(&self.device, "lights", cap as u64, 16, false);
                b.write(&self.queue, 0, lbytes);
                scene.light_buf = Some(b);
                rebuilt = true;
            }
        }
        if scene.grid_buf.is_none() || scene.last_grid.len() != grid.len() {
            let b = GpuArray::new(
                &self.device,
                "light grid",
                (grid.len() * 4) as u64,
                4,
                false,
            );
            b.write(&self.queue, 0, bytemuck::cast_slice(&grid));
            scene.grid_buf = Some(b);
            scene.last_grid.clone_from(&grid);
            scene.grid_sent.clone_from(&scene.grid_filled);
            rebuilt = true;
        } else if let Some(b) = &scene.grid_buf {
            // Only the cells that differ from what the buffer holds are sent: those either
            // grid has lamps in, compared, in runs of neighbouring cells.
            let mut marks = std::mem::take(&mut scene.grid_marks);
            marks.clear();
            marks.resize(cells, false);
            for &c in scene.grid_sent.iter().chain(&scene.grid_filled) {
                marks[c as usize] = true;
            }
            let mut runs: Vec<(usize, usize)> = Vec::new();
            for (c, m) in marks.iter().enumerate() {
                let r = c * LIGHT_CELL_CAP..(c + 1) * LIGHT_CELL_CAP;
                if !*m || grid[r.clone()] == scene.last_grid[r.clone()] {
                    continue;
                }
                scene.last_grid[r.clone()].copy_from_slice(&grid[r]);
                // (a gap of a few unchanged cells is sent along rather than starting another
                // write: each makes a staging buffer of its own)
                match runs.last_mut() {
                    Some(run) if c - run.1 <= 8 => run.1 = c + 1,
                    _ => runs.push((c, c + 1)),
                }
            }
            if runs.len() > 32 {
                runs = vec![(runs[0].0, runs[runs.len() - 1].1)];
            }
            for (a, z) in runs {
                let r = a * LIGHT_CELL_CAP..z * LIGHT_CELL_CAP;
                b.write(
                    &self.queue,
                    (r.start * 4) as u64,
                    bytemuck::cast_slice(&scene.last_grid[r]),
                );
            }
            scene.grid_marks = marks;
            scene.grid_sent.clone_from(&scene.grid_filled);
        }
        scene.last_lights.clear();
        scene.last_lights.extend_from_slice(lbytes);
        scene.grid_scratch = grid;
        if rebuilt {
            self.rebuild_camera_bind_group(scene);
        }
    }

    /// Upload this frame's smoke particles, farthest first (they are blended over each other).
    pub(crate) fn prepare_smoke(&self, scene: &mut Scene, eye: DVec3) {
        let ro = scene.render_origin;
        // (the order is sorted as keys with the sprite's place in the list, the sprites
        // gathered after: sorting the 80-byte sprites themselves moved them about many
        // times over, for the window's picture and again for each mirror; a stable sort of
        // the same keys gives the same order)
        let (mut sprites, mut order, mut data) = std::mem::take(&mut scene.smoke_scratch);
        sprites.clear();
        sprites.extend(scene.smoke.iter().filter_map(|p| {
            smoke_sprite(p, ro).map(|g| (-(p.position - eye).length_squared(), g))
        }));
        order.clear();
        order.extend(sprites.iter().enumerate().map(|(i, (d, _))| (*d, i as u32)));
        order.sort_by(|a, b| a.0.total_cmp(&b.0));
        data.clear();
        data.extend(order.iter().map(|&(_, i)| sprites[i as usize].1));
        scene.smoke_count = data.len() as u32;
        self.upload_smoke(scene, &data);
        scene.smoke_scratch = (sprites, order, data);
    }

    /// The sorted smoke sprites into the smoke buffer, grown when they do not fit.
    pub(crate) fn upload_smoke(&self, scene: &mut Scene, data: &[GpuCorona]) {
        if data.is_empty() {
            return;
        }
        let bytes: &[u8] = bytemuck::cast_slice(data);
        match &scene.smoke_buf {
            Some(b) if b.size() as usize >= bytes.len() => {
                // (compared with what the smoke buffer holds: compared with the coronas'
                // bytes, which it never equals, it was written again every frame)
                if scene.smoke_sent != bytes {
                    self.queue.write_buffer(b, 0, bytes);
                }
            }
            _ => {
                let b = self.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("smoke"),
                    size: (bytes.len() * 2) as u64,
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                self.queue.write_buffer(&b, 0, bytes);
                scene.smoke_buf = Some(b);
            }
        }
        scene.smoke_sent.clear();
        scene.smoke_sent.extend_from_slice(bytes);
    }

    /// Put a tile's light map into its place of the atlas (`slot`: column from the west, row
    /// from the north, 0..5); a picture of another size is scaled to 256 px.
    pub fn set_light_map_tile(&self, slot: (u32, u32), img: Option<&omsi_texture::Image>) {
        let n = LM_TILE_PX as usize;
        let mut px = vec![0u8; n * n * 4];
        if let Some(img) = img.filter(|i| i.width > 0 && i.height > 0) {
            for y in 0..n {
                for x in 0..n {
                    let sx = x * img.width as usize / n;
                    let sy = y * img.height as usize / n;
                    let o = (sy * img.width as usize + sx) * 4;
                    px[(y * n + x) * 4..(y * n + x) * 4 + 4].copy_from_slice(&img.rgba[o..o + 4]);
                }
            }
        }
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.lights.lm_atlas,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: slot.0 * LM_TILE_PX,
                    y: slot.1 * LM_TILE_PX,
                    z: 0,
                },
                aspect: wgpu::TextureAspect::All,
            },
            &px,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(LM_TILE_PX * 4),
                rows_per_image: None,
            },
            wgpu::Extent3d {
                width: LM_TILE_PX,
                height: LM_TILE_PX,
                depth_or_array_layers: 1,
            },
        );
    }

    /// Write whole rows of a tile of the snow track field (road_snow.wgsl): tile `tile`
    /// (column + row * tiles a side), its rows from `row` on, `rgba` holding them (each
    /// `SNOW_TRACK_TILE` texels of 4 bytes; rows along world y, see the shader).
    pub fn set_snow_track_rows(&self, tile: u32, row: u32, rgba: &[u8]) {
        if !road_snow_supported() {
            return; // (a token buffer: see `road_snow_supported`)
        }
        let per_side = SNOW_TRACK_TEXELS / SNOW_TRACK_TILE;
        let row_bytes = (SNOW_TRACK_TILE * 4) as usize;
        let rows = (rgba.len() / row_bytes) as u32;
        if tile >= per_side * per_side || rows == 0 || row + rows > SNOW_TRACK_TILE {
            return;
        }
        let offset = ((tile * SNOW_TRACK_TILE + row) * SNOW_TRACK_TILE * 4) as u64;
        // (the field made the first time the roads' snow has something for it: a session
        // without snow keeps the token, 16 MB of the card less)
        let full = SNOW_TRACK_TEXELS as u64 * SNOW_TRACK_TEXELS as u64 * 4;
        if self.lights.snow_track.borrow().size() < full {
            *self.lights.snow_track.borrow_mut() =
                self.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("snow track field"),
                    size: full,
                    usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
            self.lights
                .snow_track_made
                .set(self.lights.snow_track_made.get() + 1);
        }
        self.queue.write_buffer(
            &self.lights.snow_track.borrow(),
            offset,
            &rgba[..rows as usize * row_bytes],
        );
    }

    /// Where the light map atlas lies: its south-west corner (world x, y) and its side (m).
    pub fn set_light_map_place(&self, x: f64, y: f64, side: f64) {
        self.lights.lm_place.set((x, y, side));
    }

    /// Register picture `id` for coronas (`Corona::texture`): a light's own bitmap, whose
    /// brightness is the glow's shape.
    pub fn set_corona_texture(&mut self, id: u16, img: &omsi_texture::Image) {
        let t = upload_texture(&self.device, &self.queue, img, true);
        let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("corona picture"),
            layout: &self.lights.corona_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&t.view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.lights.corona_sampler),
                },
            ],
        });
        let i = id as usize;
        if self.lights.corona_textures.len() <= i {
            self.lights.corona_textures.resize_with(i + 1, || None);
        }
        self.lights.corona_textures[i] = Some(bg);
    }

    /// How many of its caller's numbered corona pictures and cookie pictures this renderer
    /// has been handed (as `set_corona_texture` / `set_cookie_picture`). The numbers are the
    /// same for every renderer of the process; a renderer of its own - a second session's,
    /// one made again after a lost device - starts at none and so is handed them all.
    pub fn pictures_taken(&self) -> usize {
        self.lights.pictures_taken
    }

    /// See [`Renderer::pictures_taken`].
    pub fn set_pictures_taken(&mut self, taken: usize) {
        self.lights.pictures_taken = taken;
    }

    /// The picture of a smoke particle: the game's `Texture/rauch.tga` (OMSI's default
    /// for every `[smoke]`), alpha as its mask.
    pub fn set_smoke_texture(&mut self, img: &omsi_texture::Image) {
        let t = upload_texture(&self.device, &self.queue, img, true);
        self.lights.smoke_bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("smoke"),
            layout: &self.lights.corona_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&t.view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.lights.corona_sampler),
                },
            ],
        });
    }

    /// Upload this frame's coronas.
    /// `cab`: the box of the vehicle the camera is in, whose own flares Omsi.exe draws
    /// after the vehicle (0x6f0a2c -> 0x6f07bc), the others before it (0x6f0400/0x6f0418).
    pub(crate) fn prepare_coronas(
        &self,
        scene: &mut Scene,
        night: f32,
        cab: Option<&(DVec3, f64, [f32; 6])>,
    ) {
        let ro = scene.render_origin;
        // (its lamps sit on the skin of its box: half a metre round it is the vehicle's)
        let cab = cab.map(|&(o, h, mut bb)| {
            for v in &mut bb[..3] {
                *v += 1.0;
            }
            (o, (h as f32).to_radians().sin_cos(), bb)
        });
        let late = |c: &Corona| {
            cab.as_ref()
                .is_some_and(|(o, sc, bb)| point_in_turned_box(c.position, *o, *sc, bb))
        };
        // (the sort key taken once: a rainy day lights some 4 000 of them)
        let mut order: Vec<(u32, &Corona)> = scene
            .coronas
            .iter()
            .filter(|c| c.brightness > 0.001)
            .map(|c| ((late(c) as u32) << 16 | c.texture as u32, c))
            .collect();
        order.sort_by_key(|e| e.0);
        let mut runs: Vec<(u16, u32, u32, bool)> = Vec::new();
        for (k, &(key, c)) in order.iter().enumerate() {
            let l = key >> 16 != 0;
            match runs.last_mut() {
                Some(r) if r.0 == c.texture && r.3 == l => r.2 += 1,
                _ => runs.push((c.texture, k as u32, 1, l)),
            }
        }
        let order: Vec<&Corona> = order.into_iter().map(|(_, c)| c).collect();
        if omsi_cfg::flags::OMSI_DEBUG_CONES.is_set() {
            log::info!(
                "coronas: {} in {} runs {:?}, {} beams",
                order.len(),
                runs.len(),
                runs,
                order.iter().filter(|c| c.beam).count()
            );
        }
        scene.corona_runs = runs;
        let data: Vec<GpuCorona> = order
            .into_iter()
            .map(|c| {
                let p = (c.position - ro).as_vec3();
                // (a raindrop's streak keeps its own level; a snowflake, -3, is scaled as a
                // light's corona is, as it always was in the classic picture)
                let b = if (c.cone_cos < -1.5 && c.cone_cos > -2.5) || c.beam || c.halo {
                    c.brightness
                } else {
                    // the original: ((1 - ambient)^2 + 0.8) 0.6 times the light's
                    // brightness (the shader takes the viewing angle and clamps it to 1)
                    c.brightness * (night * night + 0.8) * 0.6
                };
                GpuCorona {
                    pos: p.to_array(),
                    size: c.size,
                    color: [c.color[0], c.color[1], c.color[2], b],
                    dir: [c.direction.x, c.direction.y, c.direction.z, c.cone_cos],
                    up: [c.up.x, c.up.y, c.up.z, c.rotating as f32],
                    extra: [
                        c.inner_cos,
                        if c.beam || c.halo {
                            c.beam_width
                        } else {
                            c.z_offset
                        },
                        c.flags as f32,
                        if c.beam {
                            1.0
                        } else if c.halo {
                            2.0
                        } else {
                            0.0
                        },
                    ],
                }
            })
            .collect();
        scene.corona_count = data.len() as u32;
        if data.is_empty() {
            return;
        }
        let bytes: &[u8] = bytemuck::cast_slice(&data);
        match &scene.corona_buf {
            Some(b) if b.size() as usize >= bytes.len() => {
                if bytemuck::cast_slice::<GpuCorona, u8>(&scene.corona_sent) == bytes {
                    return;
                }
                self.queue.write_buffer(b, 0, bytes);
            }
            _ => {
                let b = self.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("coronas"),
                    size: (bytes.len() * 2) as u64,
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                self.queue.write_buffer(&b, 0, bytes);
                scene.corona_buf = Some(b);
            }
        }
        scene.corona_sent = data;
    }
}

/// The lights' resources beside the scene's grid: coronas, smoke, snowfall, cookies, the tile light maps and the lamps in the fog.
pub(crate) struct LightRes {
    pub(crate) corona_bind_group: wgpu::BindGroup,
    /// The snowfall's parameters (snow.wgsl `SnowParams`) and their bind group.
    pub(crate) snow_buf: wgpu::Buffer,
    pub(crate) snow_bind_group: wgpu::BindGroup,
    /// The rainfall's (rain.wgsl `RainParams`).
    pub(crate) rain_buf: wgpu::Buffer,
    pub(crate) rain_bind_group: wgpu::BindGroup,
    /// The smoke texture (`Texture/rauch.tga`, see [`Renderer::set_smoke_texture`]).
    pub(crate) smoke_bind_group: wgpu::BindGroup,
    /// The coronas' pictures besides the standard glow (index = `Corona::texture`; entry 0
    /// unused).
    pub(crate) corona_textures: Vec<Option<wgpu::BindGroup>>,
    /// How far this renderer has come through the numbered corona and cookie pictures its
    /// caller keeps (see [`Renderer::pictures_taken`]).
    pub(crate) pictures_taken: usize,

    pub(crate) corona_layout: wgpu::BindGroupLayout,
    pub(crate) corona_sampler: wgpu::Sampler,

    /// The tile light maps (`.map.LM.bmp`) of the 5x5 tiles around the camera, north up, and
    /// where that square lies (world x, y of its south-west corner, its side in metres).
    pub(crate) lm_atlas: wgpu::Texture,
    pub(crate) lm_atlas_view: wgpu::TextureView,
    pub(crate) lm_uniform: wgpu::Buffer,
    pub(crate) lm_place: std::cell::Cell<(f64, f64, f64)>,
    /// The snow track field around the camera (road_snow.wgsl) and its place and state: a
    /// token until the roads' snow first sends it rows, the field from then on, and how many
    /// times it was made (a scene's camera bind group is made again when it changes).
    pub(crate) snow_track: std::cell::RefCell<wgpu::Buffer>,
    pub(crate) snow_track_made: std::cell::Cell<u32>,
    pub(crate) snow_track_uniform: wgpu::Buffer,
}

#[cfg(test)]
mod road_snow_gate_tests {
    use super::*;

    /// The roads' built-up snow is drawn only where the device can read its field: never
    /// on OpenGL nor on its layout, nor without storage buffers in the fragment stage.
    #[test]
    fn the_road_snow_gate_leaves_out_opengl_and_devices_without_storage() {
        for path in [
            ArrayPath::Storage,
            ArrayPath::VertexTextures,
            ArrayPath::NoStorage,
        ] {
            assert!(
                !road_snow_supported_on(true, false, path),
                "{path:?} on OpenGL"
            );
            assert!(
                !road_snow_supported_on(false, true, path),
                "{path:?} with OMSI_GL_TEXTURE_UNITS"
            );
            assert_eq!(
                road_snow_supported_on(false, false, path),
                path != ArrayPath::NoStorage,
                "{path:?}"
            );
        }
    }

    /// The fallback: the OpenGL scene module takes road_snow_off.wgsl and reads nothing of
    /// the field, the supported one road_snow.wgsl and the field (binding 20); and the camera
    /// group's layout holds the field exactly when the gate says it is drawn, so the shader
    /// and the layout never disagree.
    #[test]
    fn the_scene_shader_and_the_layout_follow_the_road_snow_gate() {
        let gl = crate::shaders::scene_shader_text(true);
        assert!(
            !gl.contains("snow_track_px") && !gl.contains("@binding(20)"),
            "the OpenGL module reads the field"
        );
        assert!(
            gl.contains("fn road_snow_dynamic()") && !gl.contains("snow_track.state"),
            "the OpenGL module draws the built-up snow"
        );
        let native = crate::shaders::scene_shader_text(false);
        assert_eq!(
            native.contains("@group(0) @binding(20) var<storage, read> snow_track_px"),
            road_snow_supported()
        );
        for path in [
            ArrayPath::Storage,
            ArrayPath::VertexTextures,
            ArrayPath::NoStorage,
        ] {
            let has_field = camera_layout_entries(path).iter().any(|e| e.binding == 20);
            assert_eq!(has_field, road_snow_supported(), "{path:?}");
        }
    }
}
