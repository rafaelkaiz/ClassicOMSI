use super::*;

fn renderer() -> Renderer {
    let adapter = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    pollster::block_on(Renderer::new_with(
        &adapter,
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        RenderOptions {
            msaa: 1,
            ssao: false,
            shadow_size: 1024,
            fxaa: false,
            render_scale: 1.0,
            ..Default::default()
        },
    ))
    .expect("test renderer")
}

/// The middle pixel of a display - a coloured texture with a white `[matl_lightmap]`, its
/// light on - seen face on in the shade of a day (ambient light only), and by night, in the
/// Classic and the Classic Plus picture.
fn display_pixel(night: f32, classic: bool) -> [u8; 3] {
    lit_pixel(night, classic, false, None, true)
}

fn lit_pixel(
    night: f32,
    classic: bool,
    switched_night_map: bool,
    inside: Option<(DVec3, f64, [f32; 6])>,
    display: bool,
) -> [u8; 3] {
    let mut renderer = renderer();
    let mut scene = renderer.new_scene();
    let one = |renderer: &mut Renderer, scene: &mut Scene, rgba: [u8; 4]| {
        renderer.add_texture(
            scene,
            &omsi_texture::Image {
                width: 1,
                height: 1,
                rgba: rgba.to_vec(),
                has_alpha: false,
            },
            false,
        )
    };
    let face = one(&mut renderer, &mut scene, [60, 170, 220, 255]);
    let white = one(&mut renderer, &mut scene, [255, 255, 255, 255]);
    let mat = if switched_night_map {
        let dim = one(&mut renderer, &mut scene, [40, 40, 40, 255]);
        renderer.add_material_extra(
            &mut scene,
            Some(face),
            AlphaMode::Opaque,
            [1.0; 4],
            false,
            None,
            Some(dim),
            None,
            None,
            [0.0; 3],
            MaterialExtra {
                night_switched: true,
                ..Default::default()
            },
        )
    } else {
        renderer.add_material_extra(
            &mut scene,
            Some(face),
            AlphaMode::Opaque,
            [1.0; 4],
            false,
            None,
            None,
            Some(white),
            None,
            [0.0; 3],
            MaterialExtra {
                display,
                ..Default::default()
            },
        )
    };
    let half = 2.0;
    let mesh = renderer.add_mesh(
        &mut scene,
        &MeshData {
            positions: vec![
                Vec3::new(-half, 4.0, -half),
                Vec3::new(half, 4.0, -half),
                Vec3::new(half, 4.0, half),
                Vec3::new(-half, 4.0, half),
            ],
            normals: vec![-Vec3::Y; 4],
            uvs: vec![glam::Vec2::ZERO; 4],
            ranges: vec![(0, 6, 0)],
            indices: vec![0, 1, 2, 0, 2, 3],
            one_sided: false,
        },
    );
    let i = renderer.add_instance(&mut scene, mesh, DVec3::ZERO, Mat4::IDENTITY, vec![mat]);
    renderer.set_slot_light(&mut scene, i, &[1.0]);
    let camera = Camera {
        position: DVec3::ZERO,
        yaw: 0.0,
        pitch: 0.0,
        roll: 0.0,
        fov_deg: 60.0,
        near: 0.1,
        far: 100.0,
    };
    let day = 1.0 - night;
    let lighting = Lighting {
        classic,

        shadows: false,
        fog_density: 0.0,
        night,
        // the sun behind the display: its face in the shade, lit by the sky alone
        sun_dir: Vec3::new(0.0, 1.0, if switched_night_map { -0.5 } else { 0.5 }).normalize(),
        sun_intensity: day,
        ambient: Vec3::splat(0.05 + 0.4 * day),
        inside,
        ..Default::default()
    };
    let rgba = renderer
        .render_to_image(&mut scene, 64, 64, &camera, &lighting)
        .unwrap();
    let c = &rgba[(32 * 64 + 32) * 4..][..3];
    [c[0], c[1], c[2]]
}

/// Omsi.exe lays a `[matl_lightmap]` onto the light with ADDSMOOTH (light + map x (1 -
/// light)): a white map lifts the display to its texture's own colour by day as by night. (#2051)
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn a_white_light_map_shows_the_display_by_day_as_by_night() {
    for night in [0.0, 1.0] {
        let shown = display_pixel(night, false);
        assert!(
            shown[2] > shown[0] + 40 && shown[2] > 180,
            "night {night}: {shown:?}"
        );
    }
}

#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn a_terrain_mapped_part_past_its_tile_takes_the_light_it_lies_in() {
    let mut r = renderer();
    let mut scene = r.new_scene();
    let solid = |r: &Renderer, scene: &mut Scene, v: u8| {
        r.add_texture(scene, &omsi_texture::Image::solid([v, v, v, 255]), false)
    };
    let (grass, dark) = (solid(&r, &mut scene, 200), solid(&r, &mut scene, 0));
    let m = r.add_terrain_material(&mut scene, Some(grass), None, None, 1.0, Some(dark), 0.0);
    for (x, u) in [(-1.0, 0.5), (1.0, 1.5)] {
        let mesh = r.add_mesh(
            &mut scene,
            &MeshData {
                positions: vec![
                    Vec3::new(x - 1.0, 4.0, -1.0),
                    Vec3::new(x + 1.0, 4.0, -1.0),
                    Vec3::new(x + 1.0, 4.0, 1.0),
                    Vec3::new(x - 1.0, 4.0, 1.0),
                ],
                normals: vec![-Vec3::Y; 4],
                uvs: vec![glam::Vec2::new(u, 0.5); 4],
                ranges: vec![(0, 6, 0)],
                indices: vec![0, 1, 2, 0, 2, 3],
                one_sided: false,
            },
        );
        r.add_instance(&mut scene, mesh, DVec3::ZERO, Mat4::IDENTITY, vec![m]);
    }
    r.set_light_map_tile(
        (2, 2),
        Some(&omsi_texture::Image::solid([160, 120, 60, 255])),
    );
    r.set_light_map_place(-750.0, -750.0, 1500.0);
    let camera = Camera {
        position: DVec3::ZERO,
        yaw: 0.0,
        pitch: 0.0,
        roll: 0.0,
        fov_deg: 60.0,
        near: 0.1,
        far: 100.0,
    };
    for classic in [true, false] {
        let night = Lighting {
            classic,
            shadows: false,
            fog_density: 0.0,
            night: 1.0,
            sun_intensity: 0.0,
            ambient: Vec3::splat(0.05),
            ..Default::default()
        };
        let p = r
            .render_to_image(&mut scene, 64, 64, &camera, &night)
            .unwrap();
        let [own, past] = [20usize, 44].map(|x| p[(32 * 64 + x) * 4]);
        assert!(past > 60 && own < 30, "classic {classic}: {own} {past}");
    }
}
