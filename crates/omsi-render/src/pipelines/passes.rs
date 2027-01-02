//! The main pass's pipelines for each of the two ways the scene is drawn: into the target,
//! and with the puddles' reflections.

use super::coronas::{ALPHA_BLEND, Coronas, Precip, SCREEN};
use super::parallel::{Job, compile_all};
use super::scene::SceneBase;
use super::sky::SkyPipelineBase;
use crate::*;

/// What the main pass's pipelines are made from.
pub(crate) struct PassKit<'a> {
    pub device: &'a wgpu::Device,
    pub scene: &'a SceneBase,
    pub coronas: &'a Coronas,
    pub snow: &'a Precip,
    pub rain: &'a Precip,
    pub sky: &'a SkyPipelineBase,
    pub msaa: u32,
}

/// The fragment entry points (and the coronas' blending) of one way of drawing.
#[derive(Clone, Copy)]
struct PassShaders<'a> {
    scene: &'a str,
    corona: &'a str,
    corona_blend: wgpu::BlendState,
    smoke: &'a str,
    snow: &'a str,
    rain: &'a str,
    sky: &'a str,
}

pub(crate) struct Passes {
    pub pass: PassPipelines,

    pub reflection_pass: Option<PassPipelines>,
}

pub(crate) fn reflections_wanted(options: &RenderOptions) -> bool {
    !options.preview_only
        && options.reflections
        && options.puddle_reflections
        && !gl_backend()
        && !sixteen_texture_units()
}

type Made = Option<wgpu::RenderPipeline>;

fn one(made: &mut impl Iterator<Item = Made>) -> wgpu::RenderPipeline {
    made.next().flatten().expect("a pipeline of the main pass")
}

/// GL compiles one pipeline at a time (ANGLE on WARP took 14 min instead of 2): the plain
/// variants would nearly triple its startup, so there every slot takes the full shader.
/// The DX12 A/B can request the same sharing for its FXC/WARP pixel readback. The isolated
/// native FXC tests still compile the rich and plain sources independently; avoiding
/// their Cartesian product here keeps the renderer gate about pixels rather than WARP speed.
fn plain_variants() -> bool {
    #[cfg(test)]
    let reuse_rich = omsi_cfg::flags::OMSI_TEST_REUSE_RICH_SCENE_VARIANTS.is_set();
    #[cfg(not(test))]
    let reuse_rich = false;
    !gl_backend() && !reuse_rich
}

/// The rain films' set (`film`) takes the shader with only the film's code
/// (`FILM`); a film is never plain (`MaterialUniform::is_rich`), so it has no plain slots.
fn take_scene(made: &mut impl Iterator<Item = Made>, film: bool) -> Vec<wgpu::RenderPipeline> {
    let plain = plain_variants() && !film;
    let own: Vec<Made> = (0..SceneBase::PIPELINES)
        .map(|i| SceneBase::compiled_at(i, plain).then(|| one(made)))
        .collect();
    (0..SceneBase::PIPELINES)
        .map(|i| {
            own[i]
                .clone()
                .unwrap_or_else(|| own[SceneBase::twin_of(i)].clone().expect("a twin"))
        })
        .collect()
}

fn take(made: &mut impl Iterator<Item = Made>) -> PassPipelines {
    PassPipelines {
        pipelines: take_scene(made, false),
        rain_pipelines: take_scene(made, true),
        corona_pipeline: one(made),
        smoke_pipeline: one(made),
        snow_pipeline: made.next().flatten(),
        rain_fall_pipeline: made.next().flatten(),
        sky_pipeline: one(made),
    }
}

impl PassKit<'_> {
    fn pass<'s>(&'s self, f: PictureTarget, fs: PassShaders<'s>, jobs: &mut Vec<Job<'s, Made>>) {
        let device = self.device;
        // (the second set draws the rain films, `encode_rain_film`)
        for (film, samples) in [(false, self.msaa), (true, 1)] {
            let plain = plain_variants() && !film;
            // (GL keeps one shader for every slot, see `plain_variants`)
            let film = film && plain_variants();
            for i in (0..SceneBase::PIPELINES).filter(|&i| SceneBase::compiled_at(i, plain)) {
                jobs.push(Box::new(move || {
                    Some(
                        self.scene
                            .pipeline_at_for(device, f, fs.scene, samples, i, film),
                    )
                }));
            }
        }
        jobs.push(Box::new(move || {
            Some(
                self.coronas
                    .pipeline_for(device, f, fs.corona, fs.corona_blend, self.msaa),
            )
        }));
        jobs.push(Box::new(move || {
            Some(
                self.coronas
                    .pipeline_for(device, f, fs.smoke, ALPHA_BLEND, self.msaa),
            )
        }));
        jobs.push(Box::new(move || {
            snowfall_pipeline()
                .then(|| {
                    optional_pipeline(device, "the snowfall", || {
                        self.snow.pipeline_for(device, f, fs.snow, self.msaa)
                    })
                })
                .flatten()
        }));
        jobs.push(Box::new(move || {
            rainfall_pipeline()
                .then(|| {
                    optional_pipeline(device, "the rainfall", || {
                        self.rain.pipeline_for(device, f, fs.rain, self.msaa)
                    })
                })
                .flatten()
        }));
        jobs.push(Box::new(move || {
            Some(self.sky.pipeline_for(device, f, fs.sky, self.msaa))
        }));
    }

    pub(crate) fn build(&self, format: wgpu::TextureFormat, options: &RenderOptions) -> Passes {
        let format = picture_format(format);
        let reflections = reflections_wanted(options);
        let mut jobs: Vec<Job<Made>> = Vec::new();
        self.pass(
            PictureTarget {
                format,
                masked: false,
            },
            PassShaders {
                scene: "fs_main",
                corona: "fs_main",
                corona_blend: SCREEN,
                smoke: "fs_smoke",
                snow: "fs_snow",
                rain: "fs_rain",
                sky: "fs_main",
            },
            &mut jobs,
        );

        if reflections {
            self.pass(
                PictureTarget {
                    format,
                    masked: true,
                },
                PassShaders {
                    scene: "fs_vanilla_reflections",
                    corona: "fs_main",
                    corona_blend: SCREEN,
                    smoke: "fs_smoke",
                    snow: "fs_snow",
                    rain: "fs_rain",
                    sky: "fs_main",
                },
                &mut jobs,
            );
        }
        let mut made = compile_all(self.device, jobs).into_iter();
        let pass = take(&mut made);
        let reflection_pass = reflections.then(|| take(&mut made));
        Passes {
            pass,

            reflection_pass,
        }
    }
}
