use super::*;

const SIZE: u32 = 64;

fn red_behind_the_front_pane(rear_box: bool) -> u8 {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let mut r = pollster::block_on(Renderer::new_with(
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
    let mut scene = r.new_scene();
    let mut quad = |half: f32, colour: [f32; 4], origin: DVec3, y: f32| {
        let material = r.add_material_extra(
            &mut scene,
            None,
            AlphaMode::Blend,
            colour,
            false,
            None,
            None,
            None,
            None,
            [0.0; 3],
            MaterialExtra::default(),
        );
        let mesh = r.add_mesh(
            &mut scene,
            &MeshData {
                positions: vec![
                    Vec3::new(-half, y, -half),
                    Vec3::new(half, y, -half),
                    Vec3::new(half, y, half),
                    Vec3::new(-half, y, half),
                ],
                normals: vec![-Vec3::Y; 4],
                uvs: vec![glam::Vec2::ZERO; 4],
                ranges: vec![(0, 6, 0)],
                indices: vec![0, 1, 2, 0, 2, 3],
                one_sided: false,
            },
        );
        r.add_instance(&mut scene, mesh, origin, Mat4::IDENTITY, vec![material]);
    };
    let front = DVec3::new(0.0, 20.0, 0.0);
    quad(1.0, [0.05, 0.05, 0.05, 0.1], front, -5.0);
    quad(8.0, [1.0, 0.0, 0.0, 1.0], DVec3::new(3.0, 17.0, 0.0), 0.0);
    let camera = Camera {
        position: DVec3::new(0.0, -2.0, 0.0),
        yaw: 0.0,
        pitch: 0.0,
        roll: 0.0,
        fov_deg: 5.0,
        near: 0.1,
        far: 100.0,
    };
    let section = [2.5, 12.0, 3.0, 0.0, 0.0, 0.0];
    let lighting = Lighting {
        shadows: false,
        fog_density: 0.0,
        ambient: Vec3::ONE,
        inside: Some((front, 0.0, section)),
        puddle_parts: rear_box
            .then_some((DVec3::ZERO, 0.0, section))
            .into_iter()
            .collect(),
        ..Default::default()
    };
    let picture = r
        .render_to_image(&mut scene, SIZE, SIZE, &camera, &lighting)
        .unwrap();
    let at = ((SIZE / 2 * SIZE + SIZE / 2) * 4) as usize;
    picture[at].saturating_sub(picture[at + 1])
}

#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn a_vehicle_shows_through_the_front_sections_window_from_the_rear_section() {
    assert!(
        red_behind_the_front_pane(true) > 60,
        "the eye in the rear section"
    );
    assert!(
        red_behind_the_front_pane(false) < 60,
        "no section holds the eye"
    );
}

fn fogged(eye_y: f64, rear_box: bool) -> u8 {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let mut r = pollster::block_on(Renderer::new_with(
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
    let mut scene = r.new_scene();
    let black = r.add_material(
        &mut scene,
        None,
        AlphaMode::Opaque,
        [0.0, 0.0, 0.0, 1.0],
        true,
    );
    let mesh = r.add_mesh(
        &mut scene,
        &MeshData {
            positions: vec![
                Vec3::new(-1.0, 4.0, -1.0),
                Vec3::new(1.0, 4.0, -1.0),
                Vec3::new(1.0, 4.0, 1.0),
                Vec3::new(-1.0, 4.0, 1.0),
            ],
            normals: vec![-Vec3::Y; 4],
            uvs: vec![glam::Vec2::ZERO; 4],
            ranges: vec![(0, 6, 0)],
            indices: vec![0, 1, 2, 0, 2, 3],
            one_sided: false,
        },
    );
    r.add_instance(&mut scene, mesh, DVec3::ZERO, Mat4::IDENTITY, vec![black]);
    let camera = Camera {
        position: DVec3::new(0.0, eye_y, 0.0),
        yaw: 0.0,
        pitch: 0.0,
        roll: 0.0,
        fov_deg: 3.0,
        near: 0.1,
        far: 100.0,
    };
    let section = [2.5, 12.0, 3.0, 0.0, 0.0, 0.0];
    let lighting = Lighting {
        shadows: false,
        fog_density: 0.2,
        fog_color: Vec3::ONE,
        inside: Some((DVec3::ZERO, 0.0, section)),
        puddle_parts: rear_box
            .then_some((DVec3::new(0.0, -12.0, 0.0), 0.0, section))
            .into_iter()
            .collect(),
        ..Default::default()
    };
    let picture = r
        .render_to_image(&mut scene, SIZE, SIZE, &camera, &lighting)
        .unwrap();
    picture[((SIZE / 2 * SIZE + SIZE / 2) * 4) as usize]
}

#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn no_fog_lies_in_any_section() {
    let clear = fogged(0.0, true);
    assert!(
        fogged(-12.0, true) <= clear + 2,
        "seen from the rear section"
    );
    assert!(fogged(-12.0, false) > clear + 40, "fog outside the bus");
}
