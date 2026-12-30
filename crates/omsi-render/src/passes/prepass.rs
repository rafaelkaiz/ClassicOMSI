//! The passes of the prepass command buffer: the depth prepass with the ambient
//! occlusion.

use super::*;

impl Renderer {
    // --- depth prepass + ambient occlusion (single-sampled, camera projection)
    pub(crate) fn encode_depth_prepass(
        &self,
        prepass_encoder: &mut wgpu::CommandEncoder,
        scene: &Scene,
        f: &FrameCtx,
        prepass_batches: &[Batch],
        cut: Option<&[Batch]>,
        timers: &mut PassTimers,
    ) {
        let (camera, aspect, width, height, ao_on) =
            (f.camera, f.aspect, f.width, f.height, f.ao_on);
        if f.prepass_on {
            // Depth-only and temporal views do not always run SSAO.
            // Its uniform is read only by the SSAO/blur passes below.
            if ao_on {
                let proj = f.projection.unwrap_or_else(|| {
                    Mat4::perspective_rh(
                        camera.fov_deg.to_radians(),
                        aspect,
                        camera.depth_far(),
                        camera.near,
                    )
                });
                let u = SsaoUniform {
                    inv_proj: proj.inverse().to_cols_array_2d(),
                    params: [
                        1.0,
                        1.4,
                        width.div_ceil(2) as f32,
                        height.div_ceil(2) as f32,
                    ],
                    shift: [proj.z_axis.x, proj.z_axis.y, 0.0, 0.0],
                };
                self.queue
                    .write_buffer(&self.ao_buf, 0, bytemuck::bytes_of(&u));
            }
            let ao = self.targets.ao.as_ref().unwrap();
            // temporal upscaling: the same depth, and each pixel's motion written beside it
            let motion = if f.temporal_frame {
                self.temporal_pipes
                    .as_ref()
                    .zip(self.temporal.as_ref())
                    .and_then(|(p, d)| Some((p, d.targets.as_ref()?, &d.prev_models.as_ref()?.1)))
            } else {
                None
            };
            let motion_target = [motion.map(|(_, t, _)| wgpu::RenderPassColorAttachment {
                view: &t.motion_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })];
            {
                let mut pass = prepass_encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("depth prepass"),
                    color_attachments: if motion.is_some() {
                        &motion_target[..]
                    } else {
                        &[]
                    },
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &ao.depth_view,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(0.0),
                            store: wgpu::StoreOp::Store,
                        }),
                        stencil_ops: None,
                    }),
                    timestamp_writes: pass_timer(
                        timers.set.as_ref(),
                        &mut timers.timed,
                        "depth prepass",
                    ),
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_bind_group(0, scene.camera_bind_group.as_ref().unwrap(), &[]);
                if let Some((p, _, bg)) = motion {
                    // (the sky's motion first, where nothing covers it)
                    pass.set_bind_group(3, bg, &[]);
                    pass.set_pipeline(&p.sky);
                    pass.draw(0..3, 0..1);
                }
                encode_batches(&mut pass, scene, prepass_batches, |pipe| match motion {
                    Some((p, _, _)) => &p.prepass[pipe as usize],
                    None => &self.prepass_pipelines[pipe as usize],
                });
            }
            let whole = ao.whole.as_ref().zip(cut).filter(|_| ao_on);
            if let Some((whole, cut)) = whole {
                prepass_encoder.copy_texture_to_texture(
                    ao.depth_tex.as_image_copy(),
                    whole.depth.as_image_copy(),
                    whole.depth.size(),
                );
                let mut pass = prepass_encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("ssao depth"),
                    color_attachments: &[],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &whole.view,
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
                encode_batches(&mut pass, scene, cut, |pipe| {
                    &self.prepass_pipelines[pipe as usize]
                });
            }
            let (ssao_bg, blur_bg) = match whole {
                Some((whole, _)) => (&whole.ssao_bg, &whole.blur_bg),
                None => (&ao.ssao_bg, &ao.blur_bg),
            };
            for (pipe, bg, target, pass_label) in [
                (&self.plain_ssao_pipeline, ssao_bg, &ao.ao_view, "ssao"),
                (
                    &self.plain_blur_pipeline,
                    blur_bg,
                    &ao.blur_view,
                    "ssao blur",
                ),
            ] {
                let Some(pipe) = pipe.as_ref().filter(|_| ao_on) else {
                    break;
                };
                let mut pass = prepass_encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("ssao"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: target,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::WHITE),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: pass_timer(
                        timers.set.as_ref(),
                        &mut timers.timed,
                        pass_label,
                    ),
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_pipeline(pipe);
                pass.set_bind_group(0, bg, &[]);
                pass.draw(0..3, 0..1);
            }
        }
    }
}
