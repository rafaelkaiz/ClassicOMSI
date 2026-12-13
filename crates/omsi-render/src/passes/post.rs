//! The scaled picture's way up to the window.

use super::*;

impl Renderer {
    /// FSR 1 scales this view's picture up: asked for and built, the window's picture or an
    /// eye's (not a mirror's, nor with FXAA), drawn smaller than its target.
    pub(crate) fn fsr_draws(&self, f: &FrameCtx) -> bool {
        self.options.fsr1
            && (f.with_overlays || f.xr_view)
            && !f.vanilla_fxaa
            && f.motion_blur <= 0.0
            && f.scene_target.is_some()
            && f.width < f.full_w
            && f.height < f.target.texture().height()
            && self.scale.fsr.is_some()
    }

    /// The textures' mip bias for this view (`CameraUniform::lod`): log2 of the scale while
    /// FSR 1 scales its picture up (-0.58 at 67 %, -1 at 50 %), as AMD advises for FSR 1;
    /// else 0. (The standard upscaler keeps the textures as they were: its sharpening does
    /// its part, and the picture it gives is unchanged.)
    pub(crate) fn fsr_mip_bias(&self, f: &FrameCtx) -> f32 {
        if f.temporal_frame {
            return self.temporal_textures_bias(f.width, f.full_w);
        }
        let off =
            omsi_cfg::flags::OMSI_NO_FSR_MIP_BIAS.is_set() || self.scale.fsr_mip_bias_off.get();
        if !off && self.fsr_draws(f) {
            (f.width as f32 / f.full_w.max(1) as f32)
                .log2()
                .clamp(-1.0, 0.0)
        } else {
            0.0
        }
    }

    // --- the smaller picture scaled up to the window, the HUD on top at full size;
    // the smaller the picture, the more it is sharpened
    pub(crate) fn encode_upscale(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        scene: &Scene,
        f: &FrameCtx,
        timers: &mut PassTimers,
    ) {
        let (width, height, full_w) = (f.width, f.height, f.full_w);
        let overlays = &f.overlays;
        if f.temporal_frame {
            // the upscaler takes the picture from here, after this frame's submit, and draws
            // the HUD after it (`temporal_present`)
            self.temporal_end_of_scene(encoder, scene);
            return;
        }
        if let Some((_, bg)) = &f.scene_target {
            // Opt-in FSR1 experiment. Use the existing scene scale setting for quality.
            // Leave mirrors, offscreen views, FXAA and the default path untouched.
            let full_h = f.target.texture().height();
            let fsr = self.fsr_draws(f);
            // (RCAS: the slider's whole range onto 0..0.8 of AMD's lobe, `fsr1_rcas_strength`;
            // a picture FSR does not draw - a mirror, FXAA - keeps the standard
            // upscaler's own sharpening: the slider is RCAS's, and at its default the
            // standard one's CAS ringed round the trees)
            let sharpen = if fsr {
                crate::fsr1_rcas_strength(self.options.fsr_sharpness)
            } else {
                ((1.0 - width as f32 / full_w as f32) * 2.0).clamp(0.0, 0.8)
            };
            self.queue.write_buffer(
                &self.scale.upscale_buf,
                0,
                bytemuck::cast_slice(&[
                    width as f32,
                    height as f32,
                    sharpen,
                    if f.vanilla_fxaa { 1.0 } else { 0.0 },
                    f.motion_blur,
                    0.0,
                    0.0,
                    0.0,
                ]),
            );
            if fsr {
                // At sharpness 0 RCAS gives its input back (its lobe is 0): EASU then draws
                // the window's picture itself - a full-screen pass and its intermediate saved.
                let sharpened = sharpen > 0.0;
                let size = (full_w, full_h);
                let mut cached = self.scale.fsr_target.borrow_mut();
                // (the sizes no view drew at for two seconds go: a resized window's old one,
                // 33 MB at 4K, stayed for as long as two other sizes did not take its place)
                let now = std::time::Instant::now();
                cached.retain(|t| {
                    t.size == size || now.duration_since(t.used.get()).as_secs_f32() < 2.0
                });
                if sharpened && !cached.iter().any(|t| t.size == size) {
                    let texture = self.device.tracked_texture(&wgpu::TextureDescriptor {
                        label: Some("FSR1 EASU full-resolution intermediate"),
                        size: wgpu::Extent3d {
                            width: full_w,
                            height: full_h,
                            depth_or_array_layers: 1,
                        },
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format: self
                            .scale
                            .fsr
                            .as_ref()
                            .map_or(self.format, |p| p.mid_format),
                        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                            | wgpu::TextureUsages::TEXTURE_BINDING,
                        view_formats: &[],
                    });
                    let view = texture.create_view(&Default::default());
                    let bind_group = self.picture_group(&view);
                    // (three sizes at most: the window, a VR eye, a panel)
                    if cached.len() >= 3 {
                        cached.remove(0);
                    }
                    cached.push(FsrTarget {
                        size,
                        used: std::cell::Cell::new(now),
                        _texture: texture,
                        view,
                        bind_group,
                    });
                }
                let intermediate = sharpened.then(|| {
                    cached
                        .iter()
                        .find(|t| t.size == size)
                        .expect("FSR1 intermediate initialized")
                });
                if let Some(t) = intermediate {
                    t.used.set(now);
                }
                // (OMSI_FSR_RAW_INPUT: the scene through a view that is not sRGB)
                let raw_bg = self
                    .scale
                    .fsr
                    .as_ref()
                    .filter(|p| p.raw_input)
                    .and_then(|_| f.scene_target.as_ref())
                    .map(|(view, _)| {
                        let mut kept = self.scale.fsr_raw_bg.borrow_mut();
                        if kept.as_ref().is_none_or(|(t, _)| t != view.texture()) {
                            let raw = view.texture().create_view(&wgpu::TextureViewDescriptor {
                                format: Some(self.format.remove_srgb_suffix()),
                                ..Default::default()
                            });
                            *kept = Some((view.texture().clone(), self.picture_group(&raw)));
                        }
                        kept.as_ref().expect("made above").1.clone()
                    });
                // The HUD is composed on the finished picture, never upscaled or sharpened.
                let draw_overlays = |pass: &mut wgpu::RenderPass| {
                    if !overlays.is_empty() {
                        pass.set_pipeline(&self.overlay_pipeline_1x);
                        for (k, _) in overlays.iter().enumerate() {
                            if let Some((_, _, bg, _)) = scene.overlay_res.get(k) {
                                pass.set_bind_group(0, bg, &[]);
                                pass.draw(0..6, 0..1);
                            }
                        }
                    }
                };
                // EASU reconstructs edges from the low-resolution, tone-mapped image.
                {
                    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("FSR1 EASU"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: intermediate.map_or(f.target, |t| &t.view),
                            depth_slice: None,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                                store: wgpu::StoreOp::Store,
                            },
                        })],
                        depth_stencil_attachment: None,
                        timestamp_writes: pass_timer(
                            timers.set.as_ref(),
                            &mut timers.timed,
                            "FSR1 EASU",
                        ),
                        occlusion_query_set: None,
                        multiview_mask: None,
                    });
                    let p = self.scale.fsr.as_ref().expect("FSR1 pipelines");
                    pass.set_pipeline(if intermediate.is_some() {
                        &p.easu_mid
                    } else {
                        &p.easu
                    });
                    pass.set_bind_group(0, raw_bg.as_ref().unwrap_or(bg), &[]);
                    pass.draw(0..3, 0..1);
                    if intermediate.is_none() {
                        draw_overlays(&mut pass);
                    }
                }
                // RCAS sharpens the reconstructed full-size picture.
                if let Some(intermediate) = intermediate {
                    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("FSR1 RCAS"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: f.target,
                            depth_slice: None,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                                store: wgpu::StoreOp::Store,
                            },
                        })],
                        depth_stencil_attachment: None,
                        timestamp_writes: pass_timer(
                            timers.set.as_ref(),
                            &mut timers.timed,
                            "FSR1 RCAS",
                        ),
                        occlusion_query_set: None,
                        multiview_mask: None,
                    });
                    pass.set_pipeline(&self.scale.fsr.as_ref().expect("FSR1 pipelines").rcas);
                    pass.set_bind_group(0, &intermediate.bind_group, &[]);
                    pass.draw(0..3, 0..1);
                    draw_overlays(&mut pass);
                }
                return;
            }
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("upscale"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: f.target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: pass_timer(timers.set.as_ref(), &mut timers.timed, "upscale"),
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.scale.upscale_pipeline);
            pass.set_bind_group(0, bg, &[]);
            pass.draw(0..3, 0..1);
            if !overlays.is_empty() {
                pass.set_pipeline(&self.overlay_pipeline_1x);
                for (k, _) in overlays.iter().enumerate() {
                    if let Some((_, _, bg, _)) = scene.overlay_res.get(k) {
                        pass.set_bind_group(0, bg, &[]);
                        pass.draw(0..6, 0..1);
                    }
                }
            }
        }
    }
}
