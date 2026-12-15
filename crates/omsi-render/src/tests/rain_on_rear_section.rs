use super::*;

const SIZE: u32 = 128;
const REAR: [f32; 6] = [2.5, 6.0, 3.0, 0.0, 3.0, 0.0];

fn changed_by_rain(inside: bool, rear: Option<[f32; 6]>) -> usize {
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
    let pane = r.add_material_extra(
        &mut scene,
        None,
        AlphaMode::Blend,
        [0.05, 0.05, 0.05, 0.4],
        false,
        None,
        None,
        None,
        None,
        [0.0; 3],
        MaterialExtra {
            glass: true,
            no_z_write: true,
            ..Default::default()
        },
    );
    let mesh = r.add_mesh(
        &mut scene,
        &MeshData {
            positions: vec![
                Vec3::new(-1.0, 0.0, -1.0),
                Vec3::new(1.0, 0.0, -1.0),
                Vec3::new(1.0, 0.0, 1.0),
                Vec3::new(-1.0, 0.0, 1.0),
            ],
            normals: vec![-Vec3::Y; 4],
            uvs: vec![glam::Vec2::ZERO; 4],
            ranges: vec![(0, 6, 0)],
            indices: vec![0, 1, 2, 0, 2, 3],
            one_sided: false,
        },
    );
    r.add_instance(&mut scene, mesh, DVec3::ZERO, Mat4::IDENTITY, vec![pane]);
    let camera = Camera {
        position: DVec3::new(0.0, -2.0, 0.0),
        yaw: 0.0,
        pitch: 0.0,
        roll: 0.0,
        fov_deg: 50.0,
        near: 0.1,
        far: 100.0,
    };
    let mut shot = |wetness: f32| {
        let lighting = Lighting {
            shadows: false,
            fog_density: 0.0,
            wetness,
            inside: inside.then_some((
                DVec3::new(0.0, 20.0, 0.0),
                0.0,
                [2.5, 12.0, 3.0, 0.0, 0.0, 0.0],
            )),
            puddle_parts: rear.map(|b| (DVec3::ZERO, 0.0, b)).into_iter().collect(),
            ..Default::default()
        };
        r.render_to_image(&mut scene, SIZE, SIZE, &camera, &lighting)
            .unwrap()
    };
    let (dry, wet) = (shot(0.0), shot(1.0));
    dry.chunks_exact(4)
        .zip(wet.chunks_exact(4))
        .filter(|(a, b)| a.iter().zip(*b).any(|(a, b)| a.abs_diff(*b) > 8))
        .count()
}

#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn the_traffics_rain_stays_off_the_players_rear_section() {
    assert!(changed_by_rain(true, None) > 1000, "a traffic bus");
    assert_eq!(changed_by_rain(true, Some(REAR)), 0, "the own rear section");
}
