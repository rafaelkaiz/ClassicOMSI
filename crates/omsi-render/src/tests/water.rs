use super::*;

/// What a piece of water 5 m ahead, its normal `n`, reads of a picture whose red counts u
/// and green v, with waves of the one height `grey` after `seconds`.
fn read(n: Vec3, grey: Option<u8>, seconds: f32) -> (f32, f32) {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let mut renderer = pollster::block_on(Renderer::new_with(
        &instance,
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
    .expect("test renderer");
    let mut scene = renderer.new_scene();
    let size = 64u32;
    let at = |i: u32| ((i as f32 + 0.5) / size as f32 * 255.0).round() as u8;
    let mut add = |width: u32, rgba: Vec<u8>, has_alpha: bool| {
        renderer.add_texture(
            &mut scene,
            &omsi_texture::Image {
                width,
                height: width,
                rgba,
                has_alpha,
            },
            false,
        )
    };
    let env = add(
        size,
        (0..size * size)
            .flat_map(|i| [at(i % size), at(i / size), 0, 255])
            .collect(),
        false,
    );
    let white = add(1, vec![255; 4], false);
    let waves = grey.map(|g| (add(1, vec![255, 255, 255, g], true), 0.3));
    let water = renderer.add_material_extra(
        &mut scene,
        Some(white),
        AlphaMode::Opaque,
        [1.0; 4],
        false,
        None,
        None,
        None,
        Some((env, 1.0)),
        [0.0; 3],
        MaterialExtra {
            water: true,
            bump: waves,
            ..Default::default()
        },
    );
    let c = Vec3::new(0.0, 5.0, 0.0);
    let across = n.cross(Vec3::Z).normalize() * 0.4;
    let along = across.cross(n);
    let mesh = renderer.add_mesh(
        &mut scene,
        &MeshData {
            positions: vec![
                c - along - across,
                c + along - across,
                c + along + across,
                c - along + across,
            ],
            normals: vec![n; 4],
            uvs: vec![glam::Vec2::splat(0.5); 4],
            ranges: vec![(0, 6, 0)],
            indices: vec![0, 1, 2, 0, 2, 3],
            one_sided: false,
        },
    );
    renderer.add_instance(&mut scene, mesh, DVec3::ZERO, Mat4::IDENTITY, vec![water]);
    let camera = Camera {
        position: DVec3::ZERO,
        yaw: 0.0,
        pitch: 0.0,
        roll: 0.0,
        fov_deg: 60.0,
        near: 0.1,
        far: 100.0,
    };
    let lighting = Lighting {
        shadows: false,
        fog_density: 0.0,
        classic: true,
        animation_time: Some(seconds),
        ..Default::default()
    };
    let rgba = renderer
        .render_to_image(&mut scene, 64, 64, &camera, &lighting)
        .unwrap();
    let p = &rgba[(32 * 64 + 32) * 4..];
    (p[0] as f32 / 255.0, p[1] as f32 / 255.0)
}

fn close(got: (f32, f32), want: (f32, f32)) {
    assert!(
        (got.0 - want.0).abs() < 0.04 && (got.1 - want.1).abs() < 0.04,
        "{got:?} instead of {want:?}"
    );
}

/// The water reads its reflection at twice the reflected ray in the camera's axes, the
/// picture repeated, and its waves move that by their height, swinging with the seconds
/// (Omsi.exe 0x7ffd24, 0x7ff505).
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn water_reflects_as_omsi_and_its_waves_swing() {
    let n = Vec3::new(0.35, -0.8, 0.45).normalize();
    let r = Vec3::Y - 2.0 * n.y * n;
    let still = (2.0 * r.x, 2.0 * r.z);
    let seen = |du: f32, dv: f32| {
        (
            (still.0 + du).rem_euclid(1.0),
            (still.1 + dv).rem_euclid(1.0),
        )
    };
    close(read(n, None, 0.0), seen(0.0, 0.0));
    close(read(n, Some(128), 0.0), seen(0.0, 0.0));
    let h = 0.3 * 64.0 / 127.0;
    close(read(n, Some(192), 0.0), seen(h, 1.4 * h));
    close(
        read(n, Some(192), std::f32::consts::FRAC_PI_2),
        seen(1.4 * h, h),
    );
}
