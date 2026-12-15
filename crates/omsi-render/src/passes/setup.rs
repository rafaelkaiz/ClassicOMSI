//! The start of a frame: the test hooks and fallbacks, the frame's modes and targets, and
//! the camera's uniforms.

use super::*;

const AO_PREPASS_REACH: f32 = 250.0;

impl Renderer {
    fn frame_scene_target(
        &mut self,
        temporal_frame: bool,
        scaled: bool,
        width: u32,
        height: u32,
    ) -> Option<(wgpu::TextureView, wgpu::BindGroup)> {
        if temporal_frame {
            // (the picture goes into the upscaler's input, not into the render scale's target)
            self.temporal
                .as_ref()
                .and_then(|d| d.targets.as_ref())
                .map(|t| (t.color_view.clone(), t.color_bg.clone()))
        } else if scaled {
            Some(self.scale_target(width, height))
        } else {
            None
        }
    }

    /// The test hooks and the fallbacks after a GPU error. False: the device is gone and
    /// nothing is drawn.
    pub(crate) fn frame_hooks(
        &mut self,
        scene: &mut Scene,
        env: &FrameEnv,
        with_overlays: bool,
    ) -> bool {
        #[cfg(not(feature = "test-hooks"))]
        let _ = (env, with_overlays);
        // test hook for a lost device (a driver reset): its resources are taken away and
        // the session has to end in order
        #[cfg(feature = "test-hooks")]
        if env.fake_gpu_error == Some("lost")
            && with_overlays
            && self.started.elapsed().as_secs_f32() > 3.0
            && self.device_lost().is_none()
        {
            log::error!("the graphics device was lost (test): OMSI_FAKE_GPU_ERROR=lost");
            self.device.destroy();
            *self
                .errors
                .device_lost
                .lock()
                .unwrap_or_else(|e| e.into_inner()) = Some("test".into());
        }
        // the device is gone: nothing can be drawn, and the readbacks (the exposure meter)
        // would find their buffers taken away - "Error in Buffer::get_mapped_range:
        // Validation Error" ended the game instead of the session ending in order
        if self
            .errors
            .device_lost
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_some()
        {
            return false;
        }
        #[cfg(feature = "test-hooks")]
        if env.fake_gpu_error == Some("frame")
            && self.options.msaa > 1
            && self.started.elapsed().as_secs_f32() > 3.0
        {
            // test hook for the fallback below
            let _ = self.device.tracked_texture(&wgpu::TextureDescriptor {
                label: Some("invalid"),
                size: wgpu::Extent3d {
                    width: 4,
                    height: 4,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 3,
                dimension: wgpu::TextureDimension::D2,
                format: self.format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            });
        }
        if self
            .errors
            .gpu_error
            .load(std::sync::atomic::Ordering::Relaxed)
        {
            self.fall_back_to_single_sample(scene);
        } else if self.options.temporal.is_some()
            && (self.temporal_failed || self.temporal_pipes.is_none())
        {
            self.fall_back_without_upscaler(scene);
        } else if self
            .upscaler_retry
            .is_some_and(|(at, _)| at.elapsed() >= crate::pipelines::errors::OUT_OF_MEMORY_SPELL)
        {
            self.retry_upscaler(scene);
        }
        // the device turning the frames' work away, frame after frame: a resource of the
        // renderer's that could not be made is made again, and if that does not help either,
        // the device is taken for lost (the game starts anew)
        let refused = self
            .errors
            .refused_submits
            .swap(0, std::sync::atomic::Ordering::Relaxed);
        let mut run = self.errors.rejected.get();
        let verdict = run.frame_with_count(refused);
        self.errors.rejected.set(run);
        match verdict {
            crate::pipelines::errors::Rejected::Fine => {}
            crate::pipelines::errors::Rejected::Rebuild => {
                log::error!(
                    "the graphics card refused {} frames in a row: the renderer is built again",
                    crate::pipelines::errors::REJECTED_FRAMES
                );
                self.rebuild_in_place(scene, self.options);
            }
            crate::pipelines::errors::Rejected::Lost => {
                log::error!(
                    "the graphics card still refuses every frame after the renderer was built again: the device is taken for lost"
                );
                *self
                    .errors
                    .device_lost
                    .lock()
                    .unwrap_or_else(|e| e.into_inner()) = Some(format!(
                    "Unknown: {} frames in a row refused, also after a rebuild",
                    crate::pipelines::errors::REJECTED_FRAMES
                ));
                return false;
            }
        }
        true
    }

    /// The frame's modes (render scale, the reflections, the prepass) and the targets they need, the lights, coronas and smoke prepared.
    pub(crate) fn begin_frame<'a>(
        &mut self,
        scene: &mut Scene,
        env: FrameEnv,
        a: FrameArgs<'a>,
        clock: &mut StageClock,
    ) -> FrameCtx<'a> {
        let FrameArgs {
            target,
            width,
            height,
            camera,
            lighting,
            with_overlays,
            exclude_texture,
            projection,
            second_eye,
        } = a;
        // render origin: the camera position rounded to 100 m, kept while the camera stays near it
        if (camera.position - scene.render_origin).abs().max_element() > 200.0 {
            self.set_render_origin(scene, (camera.position / 100.0).floor() * 100.0);
        }
        let ro = scene.render_origin;
        // The window's 3D picture may be drawn smaller (render scale): `width`/`height` are the
        // picture's size, `full_*` the window's (HUD); mirrors keep their own size.
        let (full_w, full_h) = (width, height);
        // With temporal upscaling the window's picture (only it: no mirror, headset eye or
        // texture) is drawn at the upscaler's size; it does what FXAA and the render scale would
        let temporal_frame = with_overlays
            && projection.is_none()
            && self.temporal_window
            && self.texture_aspect.is_none()
            && self.temporal_fits((full_w, full_h))
            && self.temporal_start();
        let (width, height) = if temporal_frame {
            let size = self.temporal_render_size((full_w, full_h));
            self.temporal_targets(size, (full_w, full_h));
            size
        } else if with_overlays && self.temporal_window {
            self.scene_size(full_w, full_h)
        } else if with_overlays && self.options.temporal.is_some() {
            // (a photo, or a triple screen turned on in the menu: no upscaler's picture, and not
            // the render scale either, whose row is hidden while an upscaler is chosen)
            (full_w, full_h)
        } else if with_overlays {
            self.scaled_size(full_w, full_h)
        } else if let Some(s) = self.xr_fsr_scale().filter(|_| projection.is_some()) {
            // (a VR eye with FSR 1: drawn smaller, scaled up to the headset's image)
            (
                ((full_w as f32 * s).round() as u32).max(1),
                ((full_h as f32 * s).round() as u32).max(1),
            )
        } else {
            (full_w, full_h)
        };
        // FXAA where there is no multisampling to smooth the edges: the picture is drawn into a
        // texture of the window's size and smoothed on its way to the window, the HUD after
        let vanilla_fxaa = with_overlays
            && !temporal_frame
            && (width, height) == (full_w, full_h)
            && self.options.fxaa
            && self.options.msaa <= 1
            && !env.no_fxaa;
        let blur = self.driving_blur_amount(with_overlays && projection.is_none());
        // Rain films are drawn after copying the clean current-frame scene. Classic
        // graphics need a sampleable scene target too, even without puddles or scaling.

        // The films look through a copy of the clean picture, in dry weather too (#4222).
        let glass_film = scene.has_film() || lighting.glass_frost > 0.001;
        let glass_on =
            with_overlays && scene.glass_slot.is_some() && glass_film && !env.no_glass_picture;
        // The headset's eyes are the real picture as much as the window is; the first eye is
        // the one that moves the frame clock on, as the window does without VR.
        let xr_view = projection.is_some();

        let lead_view = (with_overlays || xr_view) && !second_eye;

        // Rain reflections belong to all graphics modes. Classic shading uses the same
        // scene/mask targets, then presents their linear colour.
        let puddles_wanted = with_overlays
            && self.puddles.is_some()
            && self.options.reflections
            && self.options.puddle_reflections
            && lighting.puddles > 0
            && lighting.wetness * (1.0 - lighting.snow.clamp(0.0, 1.0)) > 0.05
            && scene.materials.iter().any(|m| m.uniform.params2[2] > 0.0)
            && !env.no_puddle_reflections;
        let reflection_frame = puddles_wanted && self.reflection_pass.is_some();
        let masked_frame = reflection_frame;
        // (the classic picture with the puddles' reflections has its films drawn on its own
        // HDR target and copied from there: the window takes it straight from its present)
        let scaled = (width, height) != (full_w, full_h)
            || vanilla_fxaa
            || (glass_on && !masked_frame)
            || temporal_frame
            || blur > 0.0;
        let scene_target = self.frame_scene_target(temporal_frame, scaled, width, height);
        let aspect = self
            .texture_aspect
            .unwrap_or(width as f32 / height.max(1) as f32);
        let cam_rel = (camera.position - ro).as_vec3();
        let grid = self.prepare_lights(scene, cam_rel);
        self.prepare_coronas(
            scene,
            lighting.night,
            lighting
                .inside
                .as_ref()
                .filter(|v| point_in_vehicle_box(camera.position, v)),
        );
        // (the mirrors draw no smoke, see `encode_main_late`)
        if exclude_texture.is_none() {
            self.prepare_smoke(scene, camera.position);
        }
        // ambient occlusion only for the real picture, not for the mirrors
        let ao_on =
            with_overlays && self.options.ssao && self.plain_ssao_pipeline.is_some() && !env.no_ao;
        let depth_wanted = puddles_wanted
            || glass_on
            || (self.depth_readback && projection.is_none())
            || temporal_frame;
        let prepass_on = ao_on || depth_wanted;

        let prepass_reach = if depth_wanted || env.no_ao_reach {
            f32::MAX
        } else {
            AO_PREPASS_REACH
        };
        // (only the bind group is made again, by `upload_draw_list`: dropping the instance
        // buffers for it wrote every instance's entries again at each render-scale step)
        if prepass_on && self.ensure_ao(width, height) {
            // a new AO texture: the camera bind group must point at it
            scene.camera_bind_group = None;
            self.targets.hdr_targets.clear();
        }
        if masked_frame {
            self.hdr_targets(width, height);
        }
        if glass_on {
            self.prepare_glass_behind(
                scene,
                width,
                height,
                if masked_frame {
                    HDR_FORMAT
                } else {
                    self.format
                },
            );
        }
        let dt = {
            let now = std::time::Instant::now();
            let dt = self
                .last_frame
                .map(|t| (now - t).as_secs_f32())
                .unwrap_or(0.0);
            if lead_view {
                self.last_frame = Some(now);
            }
            dt
        };
        clock.stage(self, "setup", "mirror.setup");
        self.prepare(scene);
        clock.stage(self, "prepare", "mirror.prepare");
        // overlay uniforms/bind groups (rects in pixels → NDC)
        let overlays: Vec<(TextureId, [f32; 4])> = if with_overlays {
            scene.overlays.clone()
        } else {
            Vec::new()
        };
        if with_overlays {
            self.prepare_overlays(scene, full_w, full_h);
        }
        FrameCtx {
            env,
            target,
            camera,
            lighting,
            with_overlays,
            exclude_texture,
            projection,
            second_eye,

            ro,
            full_w,
            temporal_frame,
            width,
            height,
            vanilla_fxaa,
            motion_blur: blur,
            glass_on,
            scaled,
            scene_target,
            aspect,
            cam_rel,
            xr_view,

            lead_view,

            puddles_wanted,
            reflection_frame,
            masked_frame,
            grid,

            ao_on,

            prepass_on,
            prepass_reach,
            dt,
            overlays,
        }
    }

    /// The camera's uniforms, the light maps' place and the sky's. Returns the
    /// view-projection matrix and the uniform.
    pub(crate) fn frame_uniforms(
        &mut self,
        scene: &Scene,
        f: &FrameCtx,
        sh: &ShadowPlan,
    ) -> (Mat4, CameraUniform) {
        let (camera, lighting, ro, cam_rel, aspect) =
            (f.camera, f.lighting, f.ro, f.cam_rel, f.aspect);
        let (lead_view, ao_on, glass_on, shadows) = (f.lead_view, f.ao_on, f.glass_on, sh.shadows);
        let vp_mat = f
            .projection
            .map(|p| {
                p * Mat4::look_to_rh(
                    (camera.position - ro).as_vec3(),
                    camera.forward(),
                    camera.up(),
                )
            })
            .unwrap_or_else(|| camera.view_proj(aspect, ro));
        // (temporal upscaling: the projection moved by this frame's sub-pixel offset)
        self.temporal_pending = None;
        let vp_mat = if f.temporal_frame {
            self.temporal_jitter(scene, f, vp_mat)
        } else {
            vp_mat
        };
        // where the tile light maps lie, relative to the render origin
        {
            let (lx, ly, side) = self.lights.lm_place.get();
            let v: [f32; 4] = [
                (lx - ro.x) as f32,
                (ly - ro.y) as f32,
                side as f32,
                if side > 0.0 { 1.0 } else { 0.0 },
            ];
            self.queue
                .write_buffer(&self.lights.lm_uniform, 0, bytemuck::cast_slice(&v));
        }
        {
            let v = &lighting.vanilla_sky;
            let u = VanillaSkyUniform {
                cloud: [
                    v.cloud_height,
                    v.cloud_size,
                    v.cloud_offset[0],
                    v.cloud_offset[1],
                ],
                haze: [
                    v.fog_range,
                    v.visibility,
                    if v.overcast { 1.0 } else { 0.0 },
                    ro.z as f32,
                ],
                moon: lighting
                    .moon_dir
                    .normalize_or_zero()
                    .extend(crate::sky::MOON_RADIUS)
                    .to_array(),
            };
            self.queue
                .write_buffer(&self.sky.vanilla_sky_buf, 0, bytemuck::bytes_of(&u));
        }
        // the snow track field: the render origin modulo its side (it wraps around the
        // world), and how the roads' snow stands (road_snow.wgsl)
        {
            let side = SNOW_TRACK_SIDE;
            let v: [f32; 8] = [
                ro.x.rem_euclid(side) as f32,
                ro.y.rem_euclid(side) as f32,
                side as f32,
                if lighting.snow_tracks { 1.0 } else { 0.0 },
                lighting
                    .road_snow
                    .map(|r| r.clamp(0.0, 1.0))
                    .unwrap_or(-1.0),
                lighting.snow_fallen.rem_euclid(65536.0) as f32,
                lighting.snow_ruts.clamp(0.0, 1.0),
                0.0,
            ];
            self.queue
                .write_buffer(&self.lights.snow_track_uniform, 0, bytemuck::cast_slice(&v));
        }
        let parts =
            [0, 1].map(|i| part_box(lighting.puddle_parts.get(i), ro, lighting.inside.is_some()));
        let cu = CameraUniform {
            post: [
                0.0,
                lighting
                    .animation_time
                    .unwrap_or_else(|| self.started.elapsed().as_secs_f32()),
                // (z: the roads are kept clear of the snow, `Lighting::roads_clear`)
                if lighting.roads_clear { 1.0 } else { 0.0 },
                // (the sun's height on the screen is read by no shader any more: the close
                // shadow map's share of its half of the atlas)
                self.options.shadow_size.min(SHADOW_CLOSE_MAX) as f32
                    / self.options.shadow_size.max(1) as f32,
            ],
            view_proj: vp_mat.to_cols_array_2d(),
            cam_pos: cam_rel
                .extend(lighting.reflection_strength.clamp(0.0, 1.0))
                .to_array(),
            // (modulo the shaders' PATTERN_PERIOD, 1000 m: the patterns repeat with it, and
            // the whole map coordinate has no precision left for them in 32 bits)
            // (zw: the origin modulo CLOUD_ORIGIN_PERIOD for the sky's clouds, which are
            // drawn over ground points: taken relative to the floating origin, the whole
            // cloud field jumped by the origin's step each time it moved on)
            world_origin: [
                ro.x.rem_euclid(1000.0) as f32,
                ro.y.rem_euclid(1000.0) as f32,
                ro.x.rem_euclid(CLOUD_ORIGIN_PERIOD) as f32,
                ro.y.rem_euclid(CLOUD_ORIGIN_PERIOD) as f32,
            ],
            sun_dir: lighting
                .sun_dir
                .normalize()
                .extend(lighting.sun_intensity)
                .to_array(),
            ambient: lighting
                .ambient
                .extend(lighting.snow.clamp(0.0, 1.0))
                .to_array(),
            fog: lighting.fog_color.extend(lighting.fog_density).to_array(),
            sun_color: lighting
                .sun_color
                .extend(lighting.night_maps.unwrap_or(lighting.night))
                .to_array(),
            sky_color: lighting
                .secondary
                .extend(if lighting.classic { 1.0 } else { 0.0 })
                .to_array(),
            light_grid: f.grid,
            sky: [
                lighting.sun_azimuth,
                lighting.sky_weights[0],
                lighting.sky_weights[1],
                lighting.sky_weights[2],
            ],
            clouds: [
                lighting.cloud_density,
                lighting.cloud_offset[0],
                lighting.cloud_offset[1],
                if ao_on { 1.0 } else { 0.0 },
            ],
            // (w: the heading the sphere maps are laid out by in the headset, see
            // `set_env_heading`; flagged by cam_up.w)
            cam_right: camera
                .right()
                .extend(
                    self.env_heading
                        .get()
                        .map(|h| h.to_radians())
                        .unwrap_or(0.0),
                )
                .to_array(),
            cam_up: camera
                .right()
                .cross(camera.forward())
                .normalize_or_zero()
                .extend(if self.env_heading.get().is_some() {
                    1.0
                } else {
                    0.0
                })
                .to_array(),
            light_view_proj: sh.light_view_proj.to_cols_array_2d(),
            light_view_proj_far: sh.light_view_proj_far.to_cols_array_2d(),
            shadow: [
                if shadows { 1.0 } else { 0.0 },
                1.0 / self.options.shadow_size as f32,
                SHADOW_RANGE,
                lighting.wetness.clamp(0.0, 1.0),
            ],
            inside_a: match lighting.inside {
                Some((o, h, _)) => {
                    let r = (o - ro).as_vec3();
                    [r.x, r.y, r.z, (h as f32).to_radians().sin()]
                }
                None => [0.0; 4],
            },
            inside_b: match lighting.inside {
                Some((_, h, bb)) => [
                    (h as f32).to_radians().cos(),
                    bb[0] * 0.5,
                    bb[1] * 0.5,
                    bb[2] * 0.5,
                ],
                None => [1.0, 0.0, 0.0, 0.0],
            },
            inside_c: match lighting.inside {
                Some(v @ (_, _, bb)) => {
                    let block = !f.env.no_own_vehicle_lamp_block
                        && point_in_vehicle_box(camera.position, &v);
                    [bb[3], bb[4], bb[5], if block { 2.0 } else { 1.0 }]
                }
                None => [0.0; 4],
            },
            flags: [
                if lighting.detail { 1.0 } else { 0.0 },
                0.0,
                // (below zero: the rain films have the clean current picture to look through,
                // see `glass_film`; above zero is an old branch never taken)
                if glass_on { -1.0 } else { 0.0 },
                if shadows { SHADOW_RANGE_CLOSE } else { 0.0 },
            ],
            light_view_proj_close: sh.light_view_proj_close.to_cols_array_2d(),
            wind: [
                lighting.glass_wind.x,
                lighting.glass_wind.y,
                lighting.glass_wind.z,
                1.0 + lighting.rain_lights.clamp(0.0, 1.0),
            ],
            tree_wind: {
                // the gusts drift with the wind: summed over the frames (the wind changes
                // with the weather), in f64 and modulo the shaders' pattern period
                let now = self.started.elapsed().as_secs_f64();
                let (drift, last) = self.tree_gust_drift.get();
                let drift = (drift
                    + lighting.wind.truncate().as_dvec2() * (now - last).clamp(0.0, 1.0))
                .rem_euclid(glam::DVec2::splat(1000.0));
                self.tree_gust_drift.set((drift, now));
                let wind = if lighting.windy_trees {
                    lighting.wind.truncate()
                } else {
                    glam::Vec2::ZERO
                };
                [wind.x, wind.y, drift.x as f32, drift.y as f32]
            },
            inside2_a: parts[0][0],
            inside2_b: parts[0][1],
            inside2_c: parts[0][2],
            inside3_a: parts[1][0],
            inside3_b: parts[1][1],
            inside3_c: parts[1][2],
            lod: [
                self.fsr_mip_bias(f),
                0.0,
                0.0,
                lighting.air_temp.clamp(-40.0, 45.0),
            ],
            glass: glass_uniform(lighting),
            spot: classic_spot(&scene.lights, ro),
        };
        self.queue
            .write_buffer(&self.camera_buf, 0, bytemuck::bytes_of(&cu));
        if let Some(m) = sh.precip {
            self.write_precip_camera(&cu, m);
        }

        // the lightning, which the sound follows
        if lead_view {
            self.tone.lightning.seed_once(lighting.day_seed);
            let storm = crate::lighting::forced_storm()
                .unwrap_or(lighting.storm)
                .clamp(0.0, 1.0);
            self.tone.lightning.step(storm, f.dt);
        }
        self.write_vehicle_dirt(lighting, ro);
        (vp_mat, cu)
    }
}

/// A section coupled behind the player's vehicle as the camera uniform's `inside2_*` and `inside3_*`.
fn part_box(part: Option<&(DVec3, f64, [f32; 6])>, ro: DVec3, inside: bool) -> [[f32; 4]; 3] {
    match part {
        Some((o, h, bb)) => {
            let r = (*o - ro).as_vec3();
            let (s, c) = (*h as f32).to_radians().sin_cos();
            [
                [r.x, r.y, r.z, s],
                [c, bb[0] * 0.5, bb[1] * 0.5, bb[2] * 0.5],
                [bb[3], bb[4], bb[5], if inside { 1.0 } else { 0.0 }],
            ]
        }
        None => [[0.0; 4], [1.0, 0.0, 0.0, 0.0], [0.0; 4]],
    }
}

/// The camera uniform's `glass`: how much frost the cabin's air has grown on the player's
/// panes, and how far its defroster has cleared the windscreen.
fn glass_uniform(lighting: &crate::Lighting) -> [f32; 4] {
    [
        lighting.glass_frost.clamp(0.0, 1.0),
        lighting.glass_defrost.clamp(0.0, 1.0),
        0.0,
        0.0,
    ]
}

/// The camera uniform's `spot`: the player's `[spotlight]`, the one classic player spot
/// (the scene gives the player's alone, as Omsi.exe lights the road by it alone, 0x708acc);
/// none while it is off or in a frame without a player's vehicle.
fn classic_spot(lights: &[crate::PointLight], ro: DVec3) -> [[f32; 4]; 4] {
    let spot = lights.iter().find_map(|l| {
        let s = l.d3d_spot?;
        (s.player && l.intensity > 0.0).then_some((l, s))
    });
    let Some((l, s)) = spot else {
        return [[0.0; 4]; 4];
    };
    let at = (l.position - ro).as_vec3();
    let source = (s.source - ro).as_vec3();
    let d = l.direction.normalize_or_zero();
    let c = l.color;
    [
        [at.x, at.y, at.z, s.range],
        [d.x, d.y, d.z, l.cone[1]],
        [
            c[0] * l.intensity,
            c[1] * l.intensity,
            c[2] * l.intensity,
            l.cone[0],
        ],
        [source.x, source.y, source.z, 0.0],
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{D3dSpot, PointLight};

    #[test]
    fn classic_spot_keeps_the_declared_source_on_a_tilted_vehicle() {
        let origin = DVec3::new(1_000_000.0, -2_000_000.0, 300.0);
        let body = glam::Mat4::from_rotation_z(0.7) * glam::Mat4::from_rotation_x(0.2);
        let source = origin + body.transform_point3(Vec3::new(0.4, 2.0, 0.8)).as_dvec3();
        let face = origin + body.transform_point3(Vec3::new(0.4, 5.9, 0.8)).as_dvec3();
        // Sideways aim and pitch must not be used to reconstruct the vehicle's Y axis.
        let direction = body.transform_vector3(Vec3::new(0.2, 1.0, -0.3).normalize());
        let lamp = PointLight {
            position: face,
            direction,
            over_light_map: true,
            color: [1.0, 0.9, 0.8],
            intensity: 0.5,
            cone: [0.95, 0.8],
            d3d_spot: Some(D3dSpot {
                range: 100.0,
                source,
                player: true,
            }),
            ..Default::default()
        };
        let spot = classic_spot(&[lamp], origin);
        let p = (face - origin).as_vec3();
        let s = (source - origin).as_vec3();
        assert_eq!(spot[0], [p.x, p.y, p.z, 100.0]);
        assert_eq!(spot[3], [s.x, s.y, s.z, 0.0]);
        assert_eq!(spot[2], [0.5, 0.45, 0.4, 0.95]);
        let d = direction.normalize_or_zero();
        assert_eq!(spot[1], [d.x, d.y, d.z, 0.8]);
        // Both positions must be rebased, including a change of render origin.
        let shift = DVec3::new(512.0, -256.0, 16.0);
        let moved = classic_spot(&[lamp], origin + shift);
        assert!((Vec3::from_slice(&moved[3]) - (s - shift.as_vec3())).length() < 1e-4);
    }

    #[test]
    fn classic_spot_ignores_non_player_and_disabled_lights() {
        let player = PointLight {
            over_light_map: true,
            d3d_spot: Some(D3dSpot {
                range: 100.0,
                source: DVec3::ZERO,
                player: true,
            }),
            ..Default::default()
        };
        let other = PointLight {
            d3d_spot: Some(D3dSpot {
                player: false,
                ..player.d3d_spot.unwrap()
            }),
            ..player
        };
        let off = PointLight {
            intensity: 0.0,
            ..player
        };
        assert_eq!(classic_spot(&[], DVec3::ZERO), [[0.0; 4]; 4]);
        assert_eq!(classic_spot(&[other, off], DVec3::ZERO), [[0.0; 4]; 4]);
        assert_eq!(
            classic_spot(&[other, off, player], DVec3::ZERO)[0][3],
            100.0
        );
    }
}
