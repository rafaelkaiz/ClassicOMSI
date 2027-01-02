//! The size-keyed targets a picture is drawn into: depth, multisampled colour and depth,
//! ambient occlusion, the HDR picture of the reflections, the render scale's smaller targets and the
//! glass's copy of the picture behind it - made on first use and let go of when unused.

use crate::*;

/// High-range colour targets of a picture with the wet roads' reflections, for one size: the
/// multisampled one the scene is drawn into and the single-sampled one it resolves into.
pub(crate) struct HdrTargets {
    pub(crate) msaa_view: Option<wgpu::TextureView>,
    pub(crate) view: wgpu::TextureView,
    /// The screen mask (`MASK_FORMAT`), multisampled and resolved like the picture.
    pub(crate) mask_msaa: Option<wgpu::TextureView>,
    pub(crate) mask: wgpu::TextureView,

    /// Presents the picture's linear colour.
    pub(crate) classic_bg: wgpu::BindGroup,
    /// Allocated only when wet roads need scene reflections in the main view.
    pub(crate) puddles: Option<puddles::Targets>,
}

/// The textures of the ambient-occlusion pass for one target size.
pub(crate) struct AoTargets {
    pub(crate) size: (u32, u32),
    pub(crate) depth_view: wgpu::TextureView,
    /// (the texture itself, to read the depth back for the photo mode)
    pub(crate) depth_tex: wgpu::Texture,
    pub(crate) ao_view: wgpu::TextureView,
    pub(crate) blur_view: wgpu::TextureView,

    pub(crate) ssao_bg: wgpu::BindGroup,
    pub(crate) blur_bg: wgpu::BindGroup,
    pub(crate) whole: Option<WholeDepth>,
}

/// The prepass depth with the parts the shared prefill leaves out, for the ambient occlusion.
pub(crate) struct WholeDepth {
    pub(crate) depth: wgpu::Texture,
    pub(crate) view: wgpu::TextureView,
    pub(crate) ssao_bg: wgpu::BindGroup,
    pub(crate) blur_bg: wgpu::BindGroup,
}

impl Renderer {
    /// The smaller colour target of the render scale for this size, with its bind group.
    pub(crate) fn scale_target(&mut self, w: u32, h: u32) -> (wgpu::TextureView, wgpu::BindGroup) {
        self.targets
            .target_use
            .insert((w, h), std::time::Instant::now());
        if let Some(t) = self.targets.scale_targets.get(&(w, h)) {
            return t.clone();
        }
        self.evict_targets();
        let tex = self.device.tracked_texture(&wgpu::TextureDescriptor {
            label: Some("scaled scene"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &picture_view_formats(self.format),
        });
        let view = tex.create_view(&Default::default());
        let bg = self.picture_group(&view);
        self.targets
            .scale_targets
            .insert((w, h), (view.clone(), bg.clone()));
        (view, bg)
    }

    pub(crate) fn picture_group(&self, view: &wgpu::TextureView) -> wgpu::BindGroup {
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("scene picture"),
            layout: &self.scale.upscale_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.scale.upscale_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.tone.post_sampler),
                },
            ],
        })
    }

    /// The scene's slot for the picture behind the glass (black until a frame is drawn).
    pub(crate) fn glass_slot(&self, scene: &mut Scene) -> TextureId {
        if let Some(id) = scene.glass_slot {
            return id;
        }
        scene.textures.push(GpuTexture::showing(
            self.black_texture.texture.clone(),
            self.black_texture.view.clone(),
            (1, 1),
        ));
        let id = scene.textures.len() - 1;
        scene.glass_slot = Some(id);
        id
    }

    /// Refraction reads a copy made before drawing films, avoiding rain/wiper feedback.
    pub(crate) fn prepare_glass_behind(
        &mut self,
        scene: &mut Scene,
        width: u32,
        height: u32,
        format: wgpu::TextureFormat,
    ) {
        let Some(id) = scene.glass_slot else { return };
        if self.targets.glass_picture.as_ref().is_none_or(|v| {
            v.texture().width() != width
                || v.texture().height() != height
                || v.texture().format() != format
        }) {
            let tex = self.device.tracked_texture(&wgpu::TextureDescriptor {
                label: Some("picture behind glass"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: crate::glass_mips::glass_mip_levels(width, height, format),
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::COPY_DST
                    | wgpu::TextureUsages::COPY_SRC
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            });
            // (the copy keeps smaller levels for the wet panes' blur)
            self.targets.glass_mips = (tex.mip_level_count() > 1)
                .then(|| crate::glass_mips::GlassMips::new(&self.device, &tex));
            self.targets.glass_picture = Some(tex.create_view(&Default::default()));
        }
        let view = self.targets.glass_picture.as_ref().unwrap();
        if scene.textures[id].view != *view {
            scene.textures[id] =
                GpuTexture::showing(view.texture().clone(), view.clone(), (width, height));
            self.rebind_textures(scene, &[id]);
        }
    }

    pub(crate) fn ensure_ao(&mut self, w: u32, h: u32) -> bool {
        if self
            .targets
            .ao
            .as_ref()
            .map(|a| a.size == (w, h))
            .unwrap_or(false)
        {
            return false;
        }
        let size = wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        };
        let depth = self.device.tracked_texture(&wgpu::TextureDescriptor {
            label: Some("prepass depth"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            // (copied from: by the puddles, and read back for the photo mode's depth of field)
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        // the AO itself at half size: four times fewer pixels, and the blur hides the rest
        let half = wgpu::Extent3d {
            width: w.div_ceil(2),
            height: h.div_ceil(2),
            depth_or_array_layers: 1,
        };
        let mk = |label: &str| {
            self.device.tracked_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: half,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                // r the occlusion, g the view depth (m) it was worked out at: the main
                // pass upsamples it by depth, not bilinearly (see `ao_at` in shader.wgsl)
                format: wgpu::TextureFormat::Rg16Float,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
        };
        let ao = mk("ssao");
        let blur = mk("ssao blur");
        let depth_view = depth.create_view(&Default::default());
        let ao_view = ao.create_view(&Default::default());
        let blur_view = blur.create_view(&Default::default());

        // the SSAO pass reads no AO texture, but the layout wants one: bind the blur target
        let ssao_bg = self.ao_bind_group("ssao", &depth_view, &blur_view);
        let blur_bg = self.ao_bind_group("ssao blur", &depth_view, &ao_view);
        self.targets.ao = Some(AoTargets {
            size: (w, h),
            depth_view,
            depth_tex: depth.clone(),
            ao_view,
            blur_view,

            ssao_bg,
            blur_bg,
            whole: None,
        });
        true
    }

    fn ao_bind_group(
        &self,
        label: &str,
        depth: &wgpu::TextureView,
        ao: &wgpu::TextureView,
    ) -> wgpu::BindGroup {
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(label),
            layout: &self.ao_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.ao_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(depth),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(ao),
                },
            ],
        })
    }

    pub(crate) fn ensure_whole_depth(&mut self) {
        let Some(ao) = self.targets.ao.as_ref().filter(|a| a.whole.is_none()) else {
            return;
        };
        let depth = self.device.tracked_texture(&wgpu::TextureDescriptor {
            label: Some("ssao depth"),
            size: ao.depth_tex.size(),
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let view = depth.create_view(&Default::default());
        let whole = WholeDepth {
            ssao_bg: self.ao_bind_group("ssao", &view, &ao.blur_view),
            blur_bg: self.ao_bind_group("ssao blur", &view, &ao.ao_view),
            depth,
            view,
        };
        if let Some(ao) = &mut self.targets.ao {
            ao.whole = Some(whole);
        }
    }

    /// Before a new size's targets are made: let go of the sizes nobody asked for lately
    /// (dragging the window's edge made a full set per frame, and the old caches, cleared
    /// only past a dozen entries, could hold gigabytes meanwhile), and past a handful of
    /// sizes the least recently used (the window, the scaled picture and the mirrors are
    /// asked for every frame they are drawn).
    pub(crate) fn evict_targets(&mut self) {
        self.evict_targets_unused_for(std::time::Duration::from_millis(250));
    }

    /// Drop idle size-keyed targets under memory pressure without changing render options.
    pub fn trim_idle_render_targets(&mut self) {
        self.evict_targets_unused_for(std::time::Duration::from_secs(1));
    }

    /// Reclaim stale size-keyed allocations before shrinking scene textures under pressure.
    pub fn trim_targets_for_budget(&mut self, scene: &Scene, limit: u64) {
        use std::time::Duration;
        if self.targets.evicted_at.elapsed() < Duration::from_secs(1)
            || !self
                .targets
                .target_use
                .values()
                .any(|t| t.elapsed() >= Duration::from_secs(1))
        {
            return;
        }
        let memory = self.gpu_memory(scene);
        let cap = memory.cap(limit);
        let pressure = cap > 0 && memory.total() >= cap.saturating_sub(128 << 20);
        self.evict_targets_unused_for(Duration::from_secs(if pressure { 1 } else { 5 }));
    }

    fn evict_targets_unused_for(&mut self, stale: std::time::Duration) {
        const KEEP: usize = 10;
        let now = std::time::Instant::now();
        self.targets.evicted_at = now;
        let mut uses: Vec<((u32, u32), std::time::Instant)> = self
            .targets
            .target_use
            .iter()
            .map(|(k, t)| (*k, *t))
            .collect();
        uses.sort_by_key(|(_, t)| std::cmp::Reverse(*t));
        let keep: std::collections::HashSet<(u32, u32)> = uses
            .iter()
            .filter(|(_, t)| now.duration_since(*t) < stale)
            .take(KEEP)
            .map(|(k, _)| *k)
            .collect();
        self.targets.target_use.retain(|k, _| keep.contains(k));
        self.targets.scale_targets.retain(|k, _| keep.contains(k));
        self.targets.msaa_targets.retain(|k, _| keep.contains(k));
        self.targets.hdr_targets.retain(|k, _| keep.contains(k));
    }

    /// The multisampled colour (`color`: where the pass draws into it) and depth attachments
    /// for a target of this size. The colour is made the first time it is asked for: a
    /// picture with reflections draws into a multisampled target of its own and only the depth is
    /// used, and a colour of the window's size was made for nothing (130 MB at 4K with 4x).
    pub(crate) fn msaa_targets(
        &mut self,
        w: u32,
        h: u32,
        color: bool,
    ) -> (Option<wgpu::TextureView>, wgpu::TextureView) {
        self.targets
            .target_use
            .insert((w, h), std::time::Instant::now());
        if !self.targets.msaa_targets.contains_key(&(w, h)) {
            self.evict_targets();
        } else if self.targets.evicted_at.elapsed() > std::time::Duration::from_secs(1) {
            self.evict_targets_unused_for(std::time::Duration::from_secs(5));
        }
        let size = wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        };
        let make_color = || {
            self.device
                .tracked_texture(&wgpu::TextureDescriptor {
                    label: Some("msaa colour"),
                    size,
                    mip_level_count: 1,
                    sample_count: self.options.msaa,
                    dimension: wgpu::TextureDimension::D2,
                    format: picture_format(self.format),
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        if let Some(t) = self.targets.msaa_targets.get_mut(&(w, h)) {
            if color && t.0.is_none() {
                t.0 = Some(make_color());
            }
            return t.clone();
        }
        let depth = self.device.tracked_texture(&wgpu::TextureDescriptor {
            label: Some("msaa depth"),
            size,
            mip_level_count: 1,
            sample_count: self.options.msaa,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let t = (
            color.then(make_color),
            depth.create_view(&Default::default()),
        );
        self.targets.msaa_targets.insert((w, h), t.clone());
        t
    }

    /// The colour targets of the pictures with puddle reflections for this size.
    pub(crate) fn hdr_targets(&mut self, w: u32, h: u32) -> bool {
        self.targets
            .target_use
            .insert((w, h), std::time::Instant::now());
        if self.targets.hdr_targets.contains_key(&(w, h)) {
            return false;
        }
        self.evict_targets();
        let target = |label: &str, tw: u32, th: u32, format: wgpu::TextureFormat, samples: u32| {
            let usage = if samples > 1 {
                wgpu::TextureUsages::RENDER_ATTACHMENT
            } else {
                wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_SRC
            };
            self.device
                .tracked_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d {
                        width: tw.max(1),
                        height: th.max(1),
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: samples,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage,
                    view_formats: &if format.is_srgb() {
                        picture_view_formats(format)
                    } else {
                        Vec::new()
                    },
                })
                .create_view(&Default::default())
        };
        let msaa_view = (self.options.msaa > 1).then(|| {
            target(
                "reflections msaa",
                w,
                h,
                picture_format(self.format),
                self.options.msaa,
            )
        });
        let view = target("picture with reflections", w, h, self.format, 1);
        let mask_msaa = (self.options.msaa > 1)
            .then(|| target("screen mask msaa", w, h, MASK_FORMAT, self.options.msaa));
        let mask = target("screen mask", w, h, MASK_FORMAT, 1);
        let classic_bg = self.picture_group(&view);
        self.targets.hdr_targets.insert(
            (w, h),
            HdrTargets {
                msaa_view,
                view,
                mask_msaa,
                mask,

                classic_bg,
                puddles: None,
            },
        );
        true
    }

    #[allow(dead_code)]
    pub(crate) fn ensure_depth(&mut self, w: u32, h: u32) {
        if let Some((_, _, dw, dh)) = &self.targets.depth {
            if *dw == w && *dh == h {
                return;
            }
        }
        let tex = self.device.tracked_texture(&wgpu::TextureDescriptor {
            label: Some("depth"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let view = tex.create_view(&Default::default());
        self.targets.depth = Some((tex, view, w, h));
    }
}

/// The size-keyed targets (see targets.rs): made on first use, let go of when unused.
pub(crate) struct Targets {
    pub(crate) depth: Option<(wgpu::Texture, wgpu::TextureView, u32, u32)>,
    /// Multisampled colour and depth targets per size (the window, each mirror).
    pub(crate) msaa_targets: HashMap<(u32, u32), (Option<wgpu::TextureView>, wgpu::TextureView)>,
    /// Screen-space ambient occlusion: depth prepass and AO textures of the window's size.
    pub(crate) ao: Option<AoTargets>,

    /// The HDR targets per size.
    pub(crate) hdr_targets: HashMap<(u32, u32), HdrTargets>,
    pub(crate) scale_targets: HashMap<(u32, u32), (wgpu::TextureView, wgpu::BindGroup)>,
    pub(crate) triple_targets: Option<((u32, u32), Vec<(wgpu::TextureView, wgpu::BindGroup)>)>,
    /// Full-resolution current scene before rain films, in its original colour format.
    pub(crate) glass_picture: Option<wgpu::TextureView>,
    /// What makes the smaller levels of `glass_picture` (the wet panes' blur).
    pub(crate) glass_mips: Option<crate::glass_mips::GlassMips>,
    /// When each size of the size-keyed targets (scale, MSAA, HDR) was last asked for.
    pub(crate) target_use: HashMap<(u32, u32), std::time::Instant>,
    pub(crate) evicted_at: std::time::Instant,
}

/// Full-sized EASU output kept between frames, recreated when the window size changes.
/// Reuse matters on low-memory cards: allocating this each frame causes VRAM churn.
pub(crate) struct FsrTarget {
    pub(crate) size: (u32, u32),
    /// When a picture of this size last went through it (a size not seen for a while - the
    /// window's before a resize - is let go).
    pub(crate) used: std::cell::Cell<std::time::Instant>,
    pub(crate) _texture: wgpu::Texture,
    pub(crate) view: wgpu::TextureView,
    pub(crate) bind_group: wgpu::BindGroup,
}

/// The render scale: the pipelines that scale the 3D picture up to the window or copy a panel, and the governor's factor.
pub(crate) struct Upscale {
    /// Render scale: the pipeline that scales the 3D picture up to the window, its
    /// parameters, and the smaller targets per size (with their bind groups).
    pub(crate) upscale_pipeline: wgpu::RenderPipeline,
    pub(crate) fsr: Option<crate::pipelines::upscale::Fsr1>,
    /// FSR 1's full-sized intermediate pictures by size (the window's, a VR eye's, a
    /// triple-screen panel's: a few, kept, not made anew each frame).
    pub(crate) fsr_target: std::cell::RefCell<Vec<FsrTarget>>,
    /// FSR 1's passes were refused by the driver once (`set_upscaler`): not tried again.
    pub(crate) fsr_refused: bool,
    /// What `set_upscaler` was last asked for (at the start: the settings'), FSR 1, its
    /// sharpening and the render scale: see `Renderer::upscaler_asked`.
    pub(crate) upscaler_asked: (bool, f32, f32),
    /// OMSI_FSR_RAW_INPUT: the scene picture it was made for and the bind group reading it
    /// through a view that is not sRGB (made again only for a new picture, not each frame).
    pub(crate) fsr_raw_bg: std::cell::RefCell<Option<(wgpu::Texture, wgpu::BindGroup)>>,
    /// FSR 1 without its mip bias (OMSI_NO_FSR_MIP_BIAS; the tests compare with it).
    pub(crate) fsr_mip_bias_off: std::cell::Cell<bool>,
    pub(crate) copy_pipeline: wgpu::RenderPipeline,
    /// Triple screen: a panel's picture copied 1:1 to its place in the window.
    pub(crate) panel_pipeline: wgpu::RenderPipeline,
    pub(crate) upscale_layout: wgpu::BindGroupLayout,
    pub(crate) upscale_buf: wgpu::Buffer,
    /// The game's frame-rate governor on top of the render scale (1 = none; see
    /// `set_dynamic_scale`).
    pub(crate) dynamic_scale: std::cell::Cell<f32>,
}
