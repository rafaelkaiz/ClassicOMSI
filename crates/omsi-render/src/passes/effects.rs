//! The passes over the finished main picture: the puddles' reflections,
//! the lamps' light in the fog, the rain films on the panes and the classic graphics'
//! reflections presented.

use super::*;

impl Renderer {
    /// The puddles' reflections; true when the puddles' picture
    /// was drawn this frame.
    pub(crate) fn encode_scene_reflections(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        scene: &Scene,
        f: &FrameCtx,
        plan: &DrawPlan,
        cu: &CameraUniform,
        timers: &mut PassTimers,
    ) -> bool {
        let (width, height, camera, lighting) = (f.width, f.height, f.camera, f.lighting);
        let (main_batches, cab_batches) = (&plan.main_batches, &plan.cab_batches);
        // Weather alone is insufficient: leave the allocation and reflection passes out when
        // the visible batches contain no moisture-tagged surface (a showroom, bare terrain).
        let puddles_on = f.puddles_wanted
            && main_batches
                .iter()
                .any(|b| scene.materials[b.material as usize].uniform.params2[2] > 0.0)
            && self.prepare_puddle_reflections(
                width,
                height,
                camera,
                f.aspect,
                f.projection,
                cu,
                lighting,
                f.ro,
            );
        if puddles_on {
            // (the vehicle the camera is in is drawn into the puddles' picture as well)
            self.encode_puddle_reflections(
                encoder,
                width,
                height,
                scene,
                [main_batches, cab_batches],
                &plan.list,
                lighting,
                camera,
                timers.set.as_ref(),
                &mut timers.timed,
            );
        }
        puddles_on
    }

    // the lamps' light in the weather's fog and the sun's shafts between the shadows
    // (before the rain on the panes, which writes the prepass depth),
    // over the picture before its glow and metering (the window's picture; the mirrors
    // go without)

    /// The rain films on the panes, over a copy of the clean current picture.
    pub(crate) fn encode_rain_film(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        scene: &Scene,
        f: &FrameCtx,
        plan: &DrawPlan,
        puddles_on: bool,
    ) {
        let rain_batches = &plan.rain_batches;
        let (width, height, masked_frame) = (f.width, f.height, f.masked_frame);
        let scene_view = f.scene_view();
        // (no film in sight - the camera outside, the films culled: no copy to make)
        if f.glass_on && !rain_batches.is_empty() {
            let hdr = masked_frame.then(|| &self.targets.hdr_targets[&(width, height)]);
            let view = hdr.map_or(scene_view, |h| {
                h.puddles
                    .as_ref()
                    .filter(|_| puddles_on)
                    .map_or(&h.view, |p| &p.view)
            });
            let behind = self.targets.glass_picture.as_ref().unwrap();
            encoder.copy_texture_to_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: view.texture(),
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::TexelCopyTextureInfo {
                    texture: behind.texture(),
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
            );
            // (the smaller levels, for the blur through a wet pane: `glass_mips`)
            if let Some(mips) = self.targets.glass_mips.as_ref() {
                mips.encode(encoder);
            }
            let drawn = picture_view(view);
            let colours = [
                Some(wgpu::RenderPassColorAttachment {
                    view: &drawn,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                }),
                hdr.map(|h| wgpu::RenderPassColorAttachment {
                    view: &h.mask,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                }),
            ];
            self.encode_solid_blends(encoder, scene, &plan.cab_batches);
            let pipes = &self.main_pass(f.reflection_frame).rain_pipelines;
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("rain on current scene"),
                color_attachments: &colours[..if hdr.is_some() { 2 } else { 1 }],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.targets.ao.as_ref().unwrap().depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_bind_group(0, scene.camera_bind_group.as_ref().unwrap(), &[]);
            encode_batches(&mut pass, scene, rain_batches, |pipe| &pipes[pipe as usize]);
        }
    }

    fn encode_solid_blends(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        scene: &Scene,
        cab_batches: &[Batch],
    ) {
        let solid = |b: &Batch| {
            pipe_kind(b.pipe) == PIPE_BLEND
                && scene
                    .materials
                    .get(b.material as usize)
                    .is_some_and(|m| !m.uniform.is_glass_pane())
        };
        if !cab_batches.iter().any(solid) {
            return;
        }
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("solid blends depth"),
            color_attachments: &[],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &self.targets.ao.as_ref().unwrap().depth_view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_bind_group(0, scene.camera_bind_group.as_ref().unwrap(), &[]);
        encode_batches_filtered(&mut pass, scene, cab_batches, solid, |pipe| {
            &self.solid_depth_pipelines[usize::from(pipe & 2 != 0)]
        });
    }

    /// The classic graphics' picture with the puddles' reflections, presented (and the
    /// HUD over it at full size).
    pub(crate) fn encode_classic_present(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        scene: &Scene,
        f: &FrameCtx,
        puddles_on: bool,
    ) {
        let (width, height) = (f.width, f.height);
        let overlays = &f.overlays;
        if f.reflection_frame {
            let h = &self.targets.hdr_targets[&(width, height)];
            let bg = h
                .puddles
                .as_ref()
                .filter(|_| puddles_on)
                .map_or(&h.classic_bg, |p| &p.classic_bg);
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("classic reflections present"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: f.scene_view(),
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.scale.copy_pipeline);
            pass.set_bind_group(0, bg, &[]);
            pass.draw(0..3, 0..1);
            if !overlays.is_empty() && !f.scaled {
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
