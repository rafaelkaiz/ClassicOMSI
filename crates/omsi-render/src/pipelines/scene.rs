//! The scene shader, its bind group layouts and the main pass's mesh pipelines; the depth
//! prepass drawn with the same vertex shader.

use super::common::*;
use crate::*;

/// The scene shader and what every pipeline drawing meshes with it shares.
#[derive(Clone)]
pub(crate) struct SceneBase {
    pub shader: wgpu::ShaderModule,
    pub shadow_layout: wgpu::BindGroupLayout,
    pub camera_layout: wgpu::BindGroupLayout,
    pub lm_atlas: wgpu::Texture,
    pub lm_uniform: wgpu::Buffer,
    pub snow_track: wgpu::Buffer,
    pub snow_track_uniform: wgpu::Buffer,
    pub material_layout: wgpu::BindGroupLayout,
    pub corona_layout: wgpu::BindGroupLayout,
    layout: wgpu::PipelineLayout,
    pub vertex_layout: wgpu::VertexBufferLayout<'static>,
    bias: i32,
    /// The mip bias a road surface samples its texture with, from the player's anisotropic
    /// setting (`road_mip_bias`).
    road_mip_bias: f64,
    pub(crate) trees: &'static [(&'static str, f64)],
}

/// The mip bias a road surface samples its texture with, from the player's anisotropic
/// setting: 0 at 16x, one level sharper for each halving, held at two levels (4x). Thin lane
/// paint in a road's texture is what a low setting mips into the asphalt first (see
/// `road_mip_bias` in `shaders/scene/02_bindings.wgsl`); the sharper level stands in for the
/// anisotropic taps the hardware would take at 16x. 16x itself is left alone.
pub(crate) fn road_mip_bias(anisotropy: u16) -> f64 {
    let missing = 16.0f64 / f64::from(anisotropy.clamp(1, 16));
    -(missing.log2().min(2.0))
}

const VERTEX_ATTRIBUTES: [wgpu::VertexAttribute; 3] =
    wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2];

/// GL's program key includes the override map's iteration order. Defaults need no
/// entry at all: fewer entries avoid recompiling equivalent ANGLE programs.
fn compact_gl_constants(constants: &mut Vec<(&str, f64)>) {
    constants.retain(|(name, value)| match *name {
        "ALPHA_TEST" => *value != 1.0,
        "ALPHA_TO_COVERAGE" => *value != 0.0,
        _ => true,
    });
}

impl SceneBase {
    pub(crate) fn new(
        device: &wgpu::Device,
        adapter_name: &str,
        options: &RenderOptions,
    ) -> SceneBase {
        // DX12 expands the shared vertex helper while retaining the packed interface.
        log::info!("renderer: compiling the scene shaders");
        let source = if adapter_name.ends_with(" (Dx12)") {
            log::info!("renderer: DX12 direct optimized scene vertex path");
            scene_shader_dx12(array_path())
        } else if adapter_name.ends_with(" (Vulkan)")
            && device.limits().max_inter_stage_shader_variables >= 12
        {
            // Packing unrelated varyings is a suspected Vulkan regression.
            // Restore the previous interface.
            log::info!("renderer: Vulkan original classic varying interface");
            classic_unpacked_varyings(scene_shader_for(false, array_path()))
        } else {
            scene_shader_source(GL_BACKEND.load(std::sync::atomic::Ordering::Relaxed))
        };
        let shader = compile_shader(
            device,
            wgpu::ShaderModuleDescriptor {
                label: Some("omsi"),
                source: wgpu::ShaderSource::Wgsl(source.into()),
            },
        );
        let shadow_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("shadow camera"),
            entries: &[
                uniform_entry(0, wgpu::ShaderStages::VERTEX_FRAGMENT),
                array_layout_entry(1, wgpu::ShaderStages::VERTEX, true),
                array_layout_entry(2, wgpu::ShaderStages::VERTEX, true),
                array_layout_entry(10, wgpu::ShaderStages::VERTEX, false),
            ],
        });
        let camera_entries = camera_layout_entries(array_path());
        let camera_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("camera"),
            entries: &camera_entries,
        });
        let lm_atlas = device.tracked_texture(&wgpu::TextureDescriptor {
            label: Some("light map atlas"),
            size: wgpu::Extent3d {
                width: LM_ATLAS_TILES * LM_TILE_PX,
                height: LM_ATLAS_TILES * LM_TILE_PX,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let lm_uniform = uniform_buffer(device, "light map atlas place", 16);
        let snow_track = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("snow track field"),
            // (a token until the roads' snow first sends it ruts or tracks: the 16 MB field is
            // made then, see `set_snow_track_rows` - not in a session without snow, nor where
            // the device does not draw it)
            size: SNOW_TRACK_TOKEN,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let snow_track_uniform = uniform_buffer(device, "snow track field place", 32);
        let material_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("material"),
            entries: &material_layout_entries(),
        });
        // coronas: camera group + a corona texture group
        let corona_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("corona"),
            entries: &[float_texture_entry(0), sampler_entry(1)],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("omsi"),
            bind_group_layouts: &[Some(&camera_layout), Some(&material_layout)],
            immediate_size: 0,
        });
        let vertex_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Vertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &VERTEX_ATTRIBUTES,
        };
        let bias: i32 = omsi_cfg::flags::OMSI_SURFACE_BIAS.parse().unwrap_or(-24);
        SceneBase {
            shader,
            shadow_layout,
            camera_layout,
            lm_atlas,
            lm_uniform,
            snow_track,
            snow_track_uniform,
            material_layout,
            corona_layout,
            layout,
            vertex_layout,
            bias,
            road_mip_bias: road_mip_bias(options.anisotropy),
            trees: if options.detailed_trees
                && !GL_BACKEND.load(std::sync::atomic::Ordering::Relaxed)
            {
                &[("DETAILED_TREES", 1.0)]
            } else {
                &[]
            },
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn pipeline(
        &self,
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        fs: &str,
        blend: Option<wgpu::BlendState>,
        depth_write: bool,
        cull: bool,
        bias: i32,
        alpha_to_coverage: bool,
        pbr: bool,
        dirt: bool,
        samples: u32,
        film: bool,
    ) -> wgpu::RenderPipeline {
        let use_alpha_to_coverage = alpha_to_coverage && samples > 1;
        let mut constants: Vec<(&str, f64)> = [
            ("ALPHA_TEST", if alpha_to_coverage { 1.0 } else { 0.0 }),
            (
                "ALPHA_TO_COVERAGE",
                if use_alpha_to_coverage { 1.0 } else { 0.0 },
            ),
            ("ROAD_MIP_BIAS", self.road_mip_bias),
        ]
        .into_iter()
        // only when off (they default to on): wgpu's GL program cache keys on the constants in
        // HashMap order, so each extra one made ANGLE recompile identical programs (#4580)
        .chain((!pbr).then_some(("RICH", 0.0)))
        .chain((!dirt).then_some(("DIRT", 0.0)))
        .chain(film.then_some(("FILM", 1.0)))
        .chain(self.trees.iter().copied())
        .collect();
        if crate::gl_backend() {
            compact_gl_constants(&mut constants);
        }
        compile_pipeline(
            device,
            &wgpu::RenderPipelineDescriptor {
                label: Some("omsi"),
                layout: Some(&self.layout),
                vertex: wgpu::VertexState {
                    module: &self.shader,
                    entry_point: Some(if fs == "fs_surface_depth" {
                        "vs_depth"
                    } else {
                        "vs_main"
                    }),
                    buffers: &[self.vertex_layout.clone()],
                    compilation_options: wgpu::PipelineCompilationOptions {
                        constants: if fs == "fs_surface_depth" {
                            &[]
                        } else {
                            self.trees
                        },
                        ..Default::default()
                    },
                },
                primitive: one_sided_primitive(cull),
                // Reversed Z: the near plane is 1 and the far plane 0, so nearer means
                // greater. The depth bias keeps its meaning (negative = towards the viewer)
                // only if its sign is turned around with the axis.
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(depth_write),
                    depth_compare: Some(wgpu::CompareFunction::GreaterEqual),
                    stencil: Default::default(),
                    bias: wgpu::DepthBiasState {
                        constant: -bias,
                        slope_scale: if bias != 0 {
                            -bias.signum() as f32 * 2.0
                        } else {
                            0.0
                        },
                        clamp: 0.0,
                    },
                }),
                multisample: wgpu::MultisampleState {
                    count: samples,
                    mask: !0,
                    alpha_to_coverage_enabled: use_alpha_to_coverage,
                },
                fragment: Some(wgpu::FragmentState {
                    module: &self.shader,
                    entry_point: Some(fs),
                    targets: &color_targets_for(
                        format,
                        blend,
                        if fs == "fs_surface_depth" {
                            wgpu::ColorWrites::empty()
                        } else {
                            wgpu::ColorWrites::ALL
                        },
                        fs != "fs_surface_depth",
                    ),
                    // Only cutouts and painted terrain keep their discard; opaque and blended
                    // materials retain early depth testing. (A blend that writes depth writes it
                    // where it is invisible too: Omsi.exe draws `[matl_alpha] 2` with the alpha
                    // test off, and content hides things under invisible covers, #2059.)
                    compilation_options: wgpu::PipelineCompilationOptions {
                        constants: &constants,
                        ..Default::default()
                    },
                }),
                multiview_mask: None,
                cache: crate::pipeline_cache::get(device).as_ref(),
            },
        )
    }

    pub(crate) const PIPELINES: usize = PIPE_KINDS as usize * 16;

    /// Whether the pipeline at `index` is compiled with its own shader: the one with the PBR
    /// code and the road dirt always; those without the PBR code (see `pipe_code`), with and
    /// without the road dirt, only where `plain` (not on GL, see `plain_variants`) and the
    /// kind shades (not the depth-only surface kind). The other slots share
    /// their `twin_of`.
    pub(crate) fn compiled_at(index: usize, plain: bool) -> bool {
        let pipe = index as u8;
        let bits = pipe & (PIPE_PLAIN | PIPE_DIRT);
        bits == PIPE_DIRT || (plain && pipe_kind(pipe) != PIPE_SURFACE_DEPTH && bits != 0)
    }

    pub(crate) fn twin_of(index: usize) -> usize {
        index & !(PIPE_PLAIN as usize) | PIPE_DIRT as usize
    }

    /// The pipeline at `index` of the ones per `pipe_code` (kind, then road dirt, plain, culled,
    /// then surface bias): the kind decides blending and the depth write.
    pub(crate) fn pipeline_at_for(
        &self,
        device: &wgpu::Device,
        f: wgpu::TextureFormat,
        fs: &str,
        samples: u32,
        index: usize,
        film: bool,
    ) -> wgpu::RenderPipeline {
        let kind = pipe_kind(index as u8);
        let (no_pbr, dirt, cull, surface) = (
            index & PIPE_PLAIN as usize != 0,
            index & PIPE_DIRT as usize != 0,
            index & 2 != 0,
            index & 1 != 0,
        );
        let blend = matches!(kind, PIPE_BLEND | PIPE_BLEND_NO_WRITE | PIPE_TERRAIN_PAINT)
            .then_some(wgpu::BlendState::ALPHA_BLENDING);
        let depth_write = kind != PIPE_BLEND_NO_WRITE && kind != PIPE_TERRAIN_PAINT;
        self.pipeline(
            device,
            f,
            if kind == PIPE_SURFACE_DEPTH {
                "fs_surface_depth"
            } else {
                fs
            },
            blend,
            depth_write,
            cull,
            if surface { self.bias } else { 0 },
            kind == PIPE_ALPHA_TEST,
            !no_pbr,
            dirt,
            samples,
            film,
        )
    }
}

/// The depth-only pass's pipelines and depth prefilling inside the main pass.
pub(crate) struct Prepass {
    pub pipelines: [wgpu::RenderPipeline; 6],
    pub solid: [wgpu::RenderPipeline; 2],
}

const PREPASS_SOLID: u8 = 3;

pub(crate) fn prepass(device: &wgpu::Device, scene: &SceneBase) -> Prepass {
    let make_prepass = prepass_builder(device, scene);
    let pipelines = [
        make_prepass(0, false),
        make_prepass(0, true),
        make_prepass(1, false),
        make_prepass(1, true),
        make_prepass(2, false),
        make_prepass(2, true),
    ];
    let solid = [
        make_prepass(PREPASS_SOLID, false),
        make_prepass(PREPASS_SOLID, true),
    ];

    Prepass { pipelines, solid }
}

fn prepass_builder<'a>(
    device: &'a wgpu::Device,
    scene: &'a SceneBase,
) -> impl Fn(u8, bool) -> wgpu::RenderPipeline + 'a {
    let prepass_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("prepass"),
        bind_group_layouts: &[Some(&scene.camera_layout), Some(&scene.material_layout)],
        immediate_size: 0,
    });
    // the prepass culls exactly as the main pass does: a back face that wrote depth
    // here would hide what the main pass then draws behind it
    move |kind: u8, cull: bool| {
        let fragment = match kind {
            0 => "fs_depth",
            1 => "fs_depth_test",
            2 => "fs_depth_transmap",
            PREPASS_SOLID => "fs_depth_solid",
            _ => unreachable!(),
        };
        depth_pipeline(device, scene, &prepass_pl, fragment, cull)
    }
}

fn depth_pipeline(
    device: &wgpu::Device,
    scene: &SceneBase,
    layout: &wgpu::PipelineLayout,
    fragment: &str,
    cull: bool,
) -> wgpu::RenderPipeline {
    compile_pipeline(
        device,
        &wgpu::RenderPipelineDescriptor {
            label: Some("depth prepass"),
            layout: Some(layout),
            vertex: wgpu::VertexState {
                module: &scene.shader,
                // (the place and the cut-out's coverage only: see `vs_depth`)
                entry_point: Some("vs_depth"),
                buffers: &[scene.vertex_layout.clone()],
                compilation_options: Default::default(),
            },
            primitive: one_sided_primitive(cull),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::GreaterEqual),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &scene.shader,
                entry_point: Some(fragment),
                targets: &[],
                compilation_options: wgpu::PipelineCompilationOptions {
                    constants: scene.trees,
                    ..Default::default()
                },
            }),
            multiview_mask: None,
            cache: crate::pipeline_cache::get(device).as_ref(),
        },
    )
}

#[cfg(test)]
#[path = "scene_constants_tests.rs"]
mod tests;

#[cfg(test)]
mod road_mip_bias_tests {
    /// A road's thin lane paint is what a low anisotropic setting mips into the asphalt first:
    /// the surface shader samples one mip level sharper for each halving of the setting, held
    /// at two, and nothing at 16x (where the hardware's own taps keep the paint).
    #[test]
    fn the_missing_anisotropic_taps_are_replaced_by_two_mip_levels_at_most() {
        use super::road_mip_bias;
        assert_eq!(road_mip_bias(16), 0.0);
        assert_eq!(road_mip_bias(8), -1.0);
        assert_eq!(road_mip_bias(4), -2.0);
        assert_eq!(road_mip_bias(2), -2.0);
        assert_eq!(road_mip_bias(1), -2.0);
        // (a value outside the setting's range is held to it, never sharpened past 4x)
        assert_eq!(road_mip_bias(32), 0.0);
        assert_eq!(road_mip_bias(0), -2.0);
    }
}
