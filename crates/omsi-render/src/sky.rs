//! The sky's own resources: the classic sky's textures and weather.

use crate::*;

/// The weather of the classic sky, the values Omsi.exe draws its haze and clouds from
/// (its THimmel render 0x5d8e98 and the cloud layer 0x754e44).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct VanillaSky {
    /// The weather's `[clouds]` height H (m over the map's zero): the apex of the cloud
    /// cone, and the measure of the haze over the horizon - also with no clouds (-1).
    pub cloud_height: f32,
    /// The weather's `[fog]` range as the file gives it (m): the haze over the horizon.
    pub fog_range: f32,
    /// How far one sees (m: the fog range, shortened by rain and snow): the far clouds go
    /// over into the fog colour.
    pub visibility: f32,
    /// The cloud type's size in `Weather/clouds.cfg` (m of ground a tile of its texture
    /// covers); 0: no clouds.
    pub cloud_size: f32,
    /// The cloud type is an `ovc` one (its texture an opaque deck).
    pub overcast: bool,
    /// How far the wind has carried the clouds (m, east and north; modulo
    /// `VANILLA_CLOUD_PERIOD`).
    pub cloud_offset: [f32; 2],
}

/// The period the classic clouds' drift is kept in (m): a whole number of tiles of the stock
/// cloud types (1000 and 2000 m), so that the wrap does not move them.
pub const VANILLA_CLOUD_PERIOD: f32 = 10000.0;

/// The classic sky's uniform (sky.wgsl `VanillaSkyUniform`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct VanillaSkyUniform {
    /// cloud height, cloud size (0: none), drift east, drift north
    pub(crate) cloud: [f32; 4],
    /// fog range, visibility, 1 for an overcast type, the render origin's height
    pub(crate) haze: [f32; 4],
    /// towards the moon (world space), w its angular radius
    pub(crate) moon: [f32; 4],
    pub(crate) star_x: [f32; 4],
    pub(crate) star_y: [f32; 4],
    pub(crate) star_z: [f32; 4],
}

/// The moon's angular radius as drawn (the real one is 0.0045; a little more, as the eye
/// sees it).
pub(crate) const MOON_RADIUS: f32 = 0.0052;

/// Edge of `assets/moon.png` in texels.
const MOON_MAP_SIZE: u32 = 512;

/// The moon's face (sky.wgsl `t_moon`) and its mip levels, level 0 first.
fn moon_map() -> Vec<Vec<u8>> {
    let png = include_bytes!("../assets/moon.png");
    let face = image::load_from_memory_with_format(png, image::ImageFormat::Png)
        .expect("the moon's map")
        .into_luma8();
    assert_eq!(face.dimensions(), (MOON_MAP_SIZE, MOON_MAP_SIZE));
    let mut levels = vec![face.into_raw()];
    let mut size = MOON_MAP_SIZE as usize;
    while size > 1 {
        let above = &levels[levels.len() - 1];
        let half = size / 2;
        let level = (0..half * half)
            .map(|i| {
                let at = i / half * 2 * size + i % half * 2;
                let four = [at, at + 1, at + size, at + size + 1];
                ((four.iter().map(|&p| u32::from(above[p])).sum::<u32>() + 2) / 4) as u8
            })
            .collect();
        levels.push(level);
        size = half;
    }
    levels
}

/// The moon's face as a texture, for both skies.
pub(crate) fn moon_texture(device: &wgpu::Device, queue: &wgpu::Queue) -> wgpu::TextureView {
    let tex = device.tracked_texture(&wgpu::TextureDescriptor {
        label: Some("moon"),
        size: wgpu::Extent3d {
            width: MOON_MAP_SIZE,
            height: MOON_MAP_SIZE,
            depth_or_array_layers: 1,
        },
        mip_level_count: MOON_MAP_SIZE.ilog2() + 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::R8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    for (level, data) in moon_map().iter().enumerate() {
        let edge = MOON_MAP_SIZE >> level;
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &tex,
                mip_level: level as u32,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(edge),
                rows_per_image: Some(edge),
            },
            wgpu::Extent3d {
                width: edge,
                height: edge,
                depth_or_array_layers: 1,
            },
        );
    }
    tex.create_view(&wgpu::TextureViewDescriptor::default())
}

impl Renderer {
    /// Sky gradient textures (day, twilight, night); without them the sky is the clear colour.
    pub fn set_sky_textures(&self, scene: &mut Scene, textures: [TextureId; 3]) {
        self.set_sky_textures_clouds(scene, textures, None)
    }

    /// Sky gradients plus an optional tiling cloud texture (`Texture\clouds.tga`).
    pub fn set_sky_textures_clouds(
        &self,
        scene: &mut Scene,
        textures: [TextureId; 3],
        clouds: Option<TextureId>,
    ) {
        self.set_sky_textures_vanilla(scene, textures, clouds, None, None)
    }

    pub fn set_star_map(&self, scene: &mut Scene, stars: Option<TextureId>) {
        scene.star_map = stars;
    }

    /// Sky gradients, the cloud field (`clouds`) and the weather's cloud type texture as it is (`vanilla_clouds`: the
    /// classic sky's cloud layer, see `VanillaSky`).
    pub fn set_sky_textures_vanilla(
        &self,
        scene: &mut Scene,
        textures: [TextureId; 3],
        clouds: Option<TextureId>,
        vanilla_clouds: Option<TextureId>,
        sun: Option<TextureId>,
    ) {
        let views: Vec<&wgpu::TextureView> =
            textures.iter().map(|t| &scene.textures[*t].view).collect();
        let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sky"),
            layout: &self.sky.sky_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(views[0]),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(views[1]),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(views[2]),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(&self.sky.sky_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(match clouds {
                        Some(c) => &scene.textures[c].view,
                        None => &self.black_texture.view,
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 9,
                    resource: wgpu::BindingResource::TextureView(match vanilla_clouds {
                        Some(c) => &scene.textures[c].view,
                        None => &self.black_texture.view,
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 10,
                    resource: self.sky.vanilla_sky_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 11,
                    resource: wgpu::BindingResource::TextureView(match sun {
                        Some(s) => &scene.textures[s].view,
                        None => &self.black_texture.view,
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 13,
                    resource: wgpu::BindingResource::TextureView(&self.sky.moon_view),
                },
                wgpu::BindGroupEntry {
                    binding: 14,
                    resource: wgpu::BindingResource::TextureView(match scene.star_map {
                        Some(s) => &scene.textures[s].view,
                        None => &self.black_texture.view,
                    }),
                },
            ],
        });
        scene.sky_bind_group = Some(bg);
        scene.sky_textures = Some(crate::scene::SkyTextures {
            gradients: textures,
            clouds,
            vanilla_clouds,
            sun,
        });
    }

    /// The sky bind group made again with the textures it was last given, for a rebuilt
    /// renderer: the old group still binds the old renderer's sky buffers and cloud noise,
    /// which nothing writes any more (the clouds stood still or went wrong after a rebuild).
    pub(crate) fn remake_sky_bind_group(&self, scene: &mut Scene) {
        let Some(s) = scene.sky_textures else {
            return;
        };
        let known = |t: TextureId| t < scene.textures.len();
        if scene.star_map.is_some_and(|t| !known(t)) {
            scene.star_map = None;
        }
        if !s.gradients.iter().copied().all(known)
            || ![s.clouds, s.vanilla_clouds, s.sun]
                .into_iter()
                .flatten()
                .all(known)
        {
            scene.sky_bind_group = None;
            return;
        }
        self.set_sky_textures_vanilla(scene, s.gradients, s.clouds, s.vanilla_clouds, s.sun);
    }
}

/// The sky: its layout, sampler, dome, the classic sky's weather.
pub(crate) struct SkyRes {
    pub(crate) sky_layout: wgpu::BindGroupLayout,
    pub(crate) sky_sampler: wgpu::Sampler,
    /// The classic sky's weather (`VanillaSkyUniform`, sky bind group binding 10).
    pub(crate) vanilla_sky_buf: wgpu::Buffer,

    /// The moon's face (sky bind group binding 13).
    pub(crate) moon_view: wgpu::TextureView,

    pub(crate) sky_mesh: (wgpu::Buffer, wgpu::Buffer, u32),
}
