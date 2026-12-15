//! The data the shaders read, laid out as they declare it: the vertex, and the uniforms of
//! the camera, the lamps in the fog and the AO.

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct CameraUniform {
    pub(crate) view_proj: [[f32; 4]; 4],
    pub(crate) cam_pos: [f32; 4],
    /// World-space render origin modulo 1000 m (the procedural patterns' period), added back
    /// for procedural patterns that must not jump when the floating origin moves to the next
    /// 100 m cell.
    pub(crate) world_origin: [f32; 4],
    pub(crate) sun_dir: [f32; 4],
    pub(crate) ambient: [f32; 4],
    pub(crate) fog: [f32; 4],
    pub(crate) sun_color: [f32; 4],
    pub(crate) sky_color: [f32; 4],
    pub(crate) light_grid: [f32; 4],
    pub(crate) sky: [f32; 4],
    pub(crate) cam_right: [f32; 4],
    pub(crate) cam_up: [f32; 4],
    pub(crate) clouds: [f32; 4],
    pub(crate) light_view_proj: [[f32; 4]; 4],
    pub(crate) light_view_proj_far: [[f32; 4]; 4],
    pub(crate) shadow: [f32; 4],
    /// y seconds since start, z sun ndc x, w sun ndc y
    pub(crate) post: [f32; 4],
    /// The player's vehicle as a box the weather does not reach into: origin (render-origin
    /// relative) and sin(heading); cos(heading) and the half extents; the box centre offset
    /// and whether there is one.
    pub(crate) inside_a: [f32; 4],
    pub(crate) inside_b: [f32; 4],
    pub(crate) inside_c: [f32; 4],
    /// x procedural detail texturing (0/1), y soft shadow penumbra (0/1), z aerial
    /// perspective strength, w the close shadow cascade's half range
    pub(crate) flags: [f32; 4],
    /// The close shadow cascade (right half of the near map).
    pub(crate) light_view_proj_close: [[f32; 4]; 4],
    /// The player's vehicle's velocity (m/s, world) and 1 plus the share of the houses' windows
    /// lit in a downpour (`Lighting::rain_lights`): the airstream the rain on its glass meets
    /// (see `Lighting::glass_wind`).
    pub(crate) wind: [f32; 4],
    /// Windy trees: xy the weather's wind (m/s, world; 0 with the setting off), zw how far
    /// the air has carried the gusts since the start (m, modulo the shaders' PATTERN_PERIOD).
    pub(crate) tree_wind: [f32; 4],
    /// The rear section of the player's articulated vehicle as `inside_*` (w of the third
    /// 0 without one): the weather stays out of it as well (#1967: it snowed and rained in
    /// the back of an articulated bus). Last, so that the shaders that do not read it can
    /// leave it out of their copy of this struct.
    pub(crate) inside2_a: [f32; 4],
    pub(crate) inside2_b: [f32; 4],
    pub(crate) inside2_c: [f32; 4],
    /// The section behind it, of a bi-articulated bus, as `inside2_*`.
    pub(crate) inside3_a: [f32; 4],
    pub(crate) inside3_b: [f32; 4],
    pub(crate) inside3_c: [f32; 4],
    /// x: the textures' mip bias - negative (log2 of the scale) while FSR 1 scales the picture
    /// up, as AMD advises for it: its textures as detailed as the window's size wants, not
    /// the smaller picture's (letters, gauges and signs came out soft); 0 otherwise.
    /// y, z: free.
    /// w: the air's temperature (degC, `Lighting::air_temp`): the wet panes' film.
    pub(crate) lod: [f32; 4],
    /// x frost on the player's bus's panes (0..1), y how far its defroster has cleared the
    /// windscreen (0..1); drawn on the same metric pane frame as the rain drops.
    pub(crate) glass: [f32; 4],
    /// The classic picture's headlight, Omsi.exe's one Direct3D spot light (the player's
    /// `[spotlight]`, see the scene shader's `classic_spot`): [0] xyz where its light leaves
    /// from (render-origin relative), w its declared range (0: none); [1] xyz its direction,
    /// w the cosine of half its outer cone; [2] rgb its colour, w the cosine of half its inner
    /// cone; [3] xyz the declared spotlight's position (render-origin relative), used for
    /// its cone and attenuation; [0] remains at the vehicle's face for occlusion.
    /// (Every shader's copy of this struct carries it, read or not - see the test
    /// `shaders_validate_and_match_the_uniforms`.)
    pub(crate) spot: [[f32; 4]; 4],
}

/// The period the sky's cloud patterns repeat with (m): 5 x the cloud field (14 km), 8 x
/// its billow detail (8.75 km) and 28 x the high layer's (2.5 km) - the render origin is
/// taken modulo this for them, which keeps centimetres of precision in 32 bits.
pub(crate) const CLOUD_ORIGIN_PERIOD: f64 = 70000.0;

/// The vehicles' road dirt and the glass their wipers have swept (`VehicleDirt` in
/// shaders/scene/11_vehicle_dirt.wgsl).
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct VehicleDirtUniform {
    /// `vehicle_dirt::pack_all`: x how many, then their rows.
    pub(crate) dirt_n: [f32; 4],
    pub(crate) dirt:
        [[f32; 4]; crate::vehicle_dirt::DIRT_VEHICLES * crate::vehicle_dirt::DIRT_ROWS],
    /// The glass the vehicles' wipers have swept (`vehicle_dirt::pack_all`).
    pub(crate) wipe: [[f32; 4]; crate::vehicle_dirt::WIPE_FIELDS * crate::vehicle_dirt::WIPE_ROWS],
    /// Which bodies reach each cell of a grid over them (`vehicle_dirt::DirtGrid`).
    pub(crate) dirt_grid: [f32; 4],
    pub(crate) dirt_cells:
        [[u32; 4]; crate::vehicle_dirt::GRID_CELLS * crate::vehicle_dirt::GRID_CELLS / 2],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct SsaoUniform {
    pub(crate) inv_proj: [[f32; 4]; 4],
    pub(crate) params: [f32; 4],
    /// xy: the projection's off-centre shift (0 for the window's own symmetric frustum;
    /// a headset eye or a triple screen's side panel has one)
    pub(crate) shift: [f32; 4],
}

/// Temporal upscaling's motion vectors: `Motion` in `temporal/motion.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct MotionUniform {
    pub(crate) vp: [[f32; 4]; 4],
    pub(crate) vp_prev: [[f32; 4]; 4],
    pub(crate) vp_prev_here: [[f32; 4]; 4],
    pub(crate) vp_inv: [[f32; 4]; 4],
    pub(crate) params: [f32; 4],
    pub(crate) origin_delta: [f32; 4],
}
