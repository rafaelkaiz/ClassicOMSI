use super::*;

/// Rails laid a millimetre over a road as a spline of their own, seen from the cab: the
/// road's 10 m stretch between two cross-sections and the rails' metre-long ones are
/// pulled towards the eye alike, so the rails lie on the road right up to the bus. With a
/// fixed 2 cm pull per vertex the road's long triangles bowed over them near the eye and
/// the rails went under the road there (#1196).
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn a_spline_a_millimetre_over_a_road_stays_over_it_near_the_eye() {
    let camera = Camera {
        position: DVec3::new(0.0, 0.0, 2.5),
        yaw: 0.0,
        pitch: -25.0,
        roll: 0.0,
        fov_deg: 60.0,
        near: 0.1,
        far: 200.0,
    };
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
    let strip = |half: f32, z: f32, stations: usize| {
        let mut m = MeshData {
            ranges: vec![(0, 6 * stations as u32, 0)],
            ..Default::default()
        };
        for i in 0..=stations {
            let y = 2.0 + 10.0 * i as f32 / stations as f32;
            m.positions
                .extend([Vec3::new(-half, y, z), Vec3::new(half, y, z)]);
            m.normals.extend([Vec3::Z; 2]);
            m.uvs.extend([glam::Vec2::ZERO; 2]);
        }
        for i in 0..stations as u32 {
            let a = 2 * i;
            m.indices.extend([a, a + 1, a + 2, a + 1, a + 3, a + 2]);
        }
        m
    };
    let road = renderer.add_mesh(&mut scene, &strip(3.0, 0.0, 1));
    let rails = renderer.add_mesh(&mut scene, &strip(0.2, 0.001, 10));
    let grey = renderer.add_material(
        &mut scene,
        None,
        AlphaMode::Opaque,
        [0.3, 0.3, 0.3, 1.0],
        true,
    );
    let red = renderer.add_material(
        &mut scene,
        None,
        AlphaMode::Opaque,
        [1.0, 0.0, 0.0, 1.0],
        true,
    );
    for (mesh, mat) in [(road, grey), (rails, red)] {
        let i =
            renderer.add_surface_instance(&mut scene, mesh, DVec3::ZERO, Mat4::IDENTITY, vec![mat]);
        scene.instances[i].render_phase = RenderPhase::Spline;
    }
    let lighting = Lighting {
        shadows: false,
        fog_density: 0.0,
        ..Default::default()
    };
    let rgba = renderer
        .render_to_image(&mut scene, 128, 128, &camera, &lighting)
        .unwrap();
    // the middle column from 3 m (row 93) to 11 m (row 40) in front of the camera
    for row in 42..92 {
        let c = &rgba[(row * 128 + 64) * 4..(row * 128 + 64) * 4 + 3];
        assert!(
            c[0] > c[1] + 60,
            "row {row}: the road over the rails: {c:?}"
        );
    }
}

/// A `[smoke]` puff (an exhaust's, a wheel's spray) is drawn where it is, in its colour,
/// in every graphics mode (#949, #948).
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn smoke_puffs_are_drawn() {
    let camera = Camera {
        position: DVec3::ZERO,
        yaw: 0.0,
        pitch: 0.0,
        roll: 0.0,
        fov_deg: 60.0,
        near: 0.1,
        far: 100.0,
    };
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
    renderer.set_smoke_texture(&omsi_texture::Image {
        width: 4,
        height: 4,
        rgba: vec![255; 64],
        has_alpha: true,
    });
    let mut scene = renderer.new_scene();
    for classic in [true, false] {
        scene.smoke = vec![SmokeParticle {
            position: DVec3::new(0.0, 5.0, 0.0),
            size: 1.0,
            color: [1.0, 0.0, 0.0],
            alpha: 1.0,
            ..Default::default()
        }];
        let lighting = Lighting {
            shadows: false,
            fog_density: 0.0,
            classic,

            ..Default::default()
        };
        let rgba = renderer
            .render_to_image(&mut scene, 64, 64, &camera, &lighting)
            .unwrap();
        let c = &rgba[(32 * 64 + 32) * 4..(32 * 64 + 32) * 4 + 3];
        assert!(
            c[0] > 120 && c[1] < 60 && c[2] < 60,
            "a red puff 5 m ahead (classic {classic}): {c:?}"
        );
    }
}

fn smoke_test_renderer() -> Renderer {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    pollster::block_on(Renderer::new_with(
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
    .expect("test renderer")
}

/// A puff that knows the ground under it fades out into it over its lowest part - no
/// line where the road would cut it off - and keeps its colour higher up, in every
/// graphics mode; one wholly under its ground is not drawn.
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn a_smoke_puff_fades_into_its_ground() {
    let camera = Camera {
        position: DVec3::ZERO,
        yaw: 0.0,
        pitch: 0.0,
        roll: 0.0,
        fov_deg: 60.0,
        near: 0.1,
        far: 100.0,
    };
    let mut renderer = smoke_test_renderer();
    renderer.set_smoke_texture(&omsi_texture::Image {
        width: 4,
        height: 4,
        rgba: vec![255; 64],
        has_alpha: true,
    });
    let mut scene = renderer.new_scene();
    let red = |row: usize, rgba: &[u8]| rgba[(row * 64 + 32) * 4] as i32;
    for classic in [true, false] {
        let lighting = Lighting {
            shadows: false,
            fog_density: 0.0,
            classic,

            ..Default::default()
        };
        // 5 m ahead with the ground at its middle: drawn 0.9 m round, a pixel row 9 cm
        // there (60 degrees over 64 rows); the fade reaches 0.18 m up
        let profile = |scene: &mut Scene, renderer: &mut Renderer| -> Vec<i32> {
            let rgba = renderer
                .render_to_image(scene, 64, 64, &camera, &lighting)
                .unwrap();
            let bg = red(56, &rgba);
            (24..=40).map(|row| red(row, &rgba) - bg).collect()
        };
        scene.smoke = vec![SmokeParticle {
            position: DVec3::new(0.0, 5.0, 0.0),
            size: 1.0,
            color: [1.0, 0.0, 0.0],
            alpha: 1.0,
            ..Default::default()
        }];
        let plain = profile(&mut scene, &mut renderer);
        scene.smoke[0].ground = Some(0.0);
        let faded = profile(&mut scene, &mut renderer);
        let (at, full) = (|row: usize| faded[row - 24], |row: usize| plain[row - 24]);
        let mode = format!("classic {classic}: {faded:?} against {plain:?}");
        assert!(
            full(25) > 30 && full(33) > 30,
            "the plain puff is drawn ({mode})"
        );
        assert!(
            at(34).abs() < 4 && at(38).abs() < 4,
            "under its ground ({mode})"
        );
        assert!(
            at(31) * 2 < full(31),
            "a few centimetres over the ground it is all but gone ({mode})"
        );
        assert!(
            (at(28) - full(28)).abs() <= 3 && (at(25) - full(25)).abs() <= 3,
            "30 cm up it is as it was ({mode})"
        );
        for row in 28..31 {
            assert!(
                at(row) >= at(row + 1) - 2,
                "fading down into the ground, no step ({mode})"
            );
        }
        // and one sunk wholly into its ground is left out
        scene.smoke[0].ground = Some(0.95);
        let rgba = renderer
            .render_to_image(&mut scene, 64, 64, &camera, &lighting)
            .unwrap();
        assert!(
            (red(30, &rgba) - red(56, &rgba)).abs() < 6,
            "a puff under its ground drawn (classic {classic})"
        );
    }
}

/// A puff's picture is turned by its spin about the line of sight (Omsi.exe turns every
/// one its own way): the top half of rauch.tga comes to the bottom at half a turn.
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn a_smoke_puffs_picture_turns_with_its_spin() {
    let camera = Camera {
        position: DVec3::ZERO,
        yaw: 0.0,
        pitch: 0.0,
        roll: 0.0,
        fov_deg: 60.0,
        near: 0.1,
        far: 100.0,
    };
    let mut renderer = smoke_test_renderer();
    let mut rgba = vec![255u8; 64];
    for px in 8..16 {
        rgba[px * 4 + 3] = 0;
    }
    renderer.set_smoke_texture(&omsi_texture::Image {
        width: 4,
        height: 4,
        rgba,
        has_alpha: true,
    });
    let mut scene = renderer.new_scene();
    let red = |row: usize, rgba: &[u8]| rgba[(row * 64 + 32) * 4] as i32;
    let lighting = Lighting {
        shadows: false,
        fog_density: 0.0,
        classic: true,
        ..Default::default()
    };
    for (spin, top) in [(0.0, true), (std::f32::consts::PI, false)] {
        scene.smoke = vec![SmokeParticle {
            position: DVec3::new(0.0, 5.0, 0.0),
            size: 1.0,
            color: [1.0, 0.0, 0.0],
            alpha: 1.0,
            spin,
            ..Default::default()
        }];
        let rgba = renderer
            .render_to_image(&mut scene, 64, 64, &camera, &lighting)
            .unwrap();
        let bg = red(56, &rgba);
        let (up, down) = (red(25, &rgba) - bg, red(39, &rgba) - bg);
        assert_eq!(
            (up > 60, down > 60),
            (top, !top),
            "spin {spin}: above {up}, below {down}"
        );
    }
}

/// A smoke particle's sprite: its spin, its ground relative to the render origin and its
/// z offset where the smoke branch of the shader reads them; none when it is too faint or
/// wholly under its ground.
#[test]
fn a_smoke_sprite_carries_its_spin_ground_and_z_offset() {
    let ro = DVec3::new(1000.0, 2000.0, 30.0);
    let p = SmokeParticle {
        position: ro + DVec3::new(1.0, 2.0, 3.5),
        size: 1.0,
        color: [0.5; 3],
        alpha: 0.8,
        spin: std::f32::consts::FRAC_PI_2,
        z_offset: 0.1,
        ground: Some(33.0),
        ..Default::default()
    };
    let g = smoke_sprite(&p, ro).unwrap();
    assert_eq!(g.pos, [1.0, 2.0, 3.5]);
    assert_eq!(g.extra[3], 3.0);
    assert!(
        g.dir[0].abs() < 1e-6 && (g.dir[1] - 1.0).abs() < 1e-6,
        "{:?}",
        g.dir
    );
    assert_eq!(g.up[..3], [3.0, 1.0, 0.1]);
    assert!((g.up[3] - 0.18).abs() < 1e-6, "fade {}", g.up[3]);
    // the fade into the ground: a fifth of the drawn radius, 6 to 25 cm
    assert_eq!(
        (smoke_ground_fade(0.1), smoke_ground_fade(5.0)),
        (0.06, 0.25)
    );
    // no ground: not faded
    let free = smoke_sprite(&SmokeParticle { ground: None, ..p }, ro).unwrap();
    assert_eq!(free.up[1], 0.0);
    // its top (drawn at 0.9 of its half width) under the ground: left out
    assert!(
        smoke_sprite(
            &SmokeParticle {
                ground: Some(30.0 + 3.5 + 0.91),
                ..p
            },
            ro
        )
        .is_none()
    );
    assert!(
        smoke_sprite(
            &SmokeParticle {
                ground: Some(30.0 + 3.5 + 0.89),
                ..p
            },
            ro
        )
        .is_some()
    );
    assert!(smoke_sprite(&SmokeParticle { alpha: 0.0, ..p }, ro).is_none());
}

#[test]
fn noop_backend_initializes_renderer() {
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
    descriptor.backends = wgpu::Backends::NOOP;
    descriptor.backend_options.noop = wgpu::NoopBackendOptions { enable: true };
    let instance = wgpu::Instance::new(descriptor);
    let res = pollster::block_on(Renderer::new_with(
        &instance,
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        RenderOptions {
            msaa: 2,
            shadow_size: 1024,
            ..Default::default()
        },
    ));
    assert!(
        res.is_ok(),
        "renderer should initialize on noop backend: {:?}",
        res.err()
    );
}

#[test]
fn declared_transmap_ignores_slot_alpha() {
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
    descriptor.backends = wgpu::Backends::NOOP;
    descriptor.backend_options.noop = wgpu::NoopBackendOptions { enable: true };
    let instance = wgpu::Instance::new(descriptor);
    let renderer = pollster::block_on(Renderer::new_with(
        &instance,
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        RenderOptions {
            msaa: 1,
            shadow_size: 1024,
            ..Default::default()
        },
    ))
    .expect("noop renderer");
    let mut scene = renderer.new_scene();
    let blended = |scene: &mut Scene, transmap: Option<(TextureId, bool)>, extra: MaterialExtra| {
        renderer.add_material_extra(
            scene,
            None,
            AlphaMode::Blend,
            [1.0; 4],
            true,
            transmap,
            None,
            None,
            None,
            [0.0; 3],
            extra,
        )
    };
    // declared, its file missing: no transmap texture bound
    let declared = blended(
        &mut scene,
        None,
        MaterialExtra {
            transmap_declared: true,
            ..Default::default()
        },
    );
    let map = renderer.add_blank_texture(&mut scene, 1, 1, false);
    let bound = blended(&mut scene, Some((map, true)), MaterialExtra::default());
    // another bit of the same flags, no transmap
    let metal = blended(
        &mut scene,
        None,
        MaterialExtra {
            metal_ok: true,
            ..Default::default()
        },
    );
    let plain = blended(&mut scene, None, MaterialExtra::default());
    assert_eq!(scene.materials[metal].uniform.params2[3], 4.0);
    let flags: Vec<bool> = [declared, bound, metal, plain]
        .iter()
        .map(|&m| scene.materials[m].transmap_declared())
        .collect();
    assert_eq!(flags, [true, true, false, false]);
    let corner = [Vec3::ZERO, Vec3::X, Vec3::Y];
    let data = MeshData {
        positions: corner.repeat(4),
        normals: vec![Vec3::Z; 12],
        uvs: vec![glam::Vec2::ZERO; 12],
        indices: (0..12).collect(),
        ranges: (0..4).map(|s| (s * 3, 3, s)).collect(),
        ..Default::default()
    };
    let mesh = renderer.add_mesh(&mut scene, &data);
    let i = renderer.add_instance(
        &mut scene,
        mesh,
        DVec3::ZERO,
        Mat4::IDENTITY,
        vec![declared, bound, metal, plain],
    );
    renderer.set_params(&mut scene, i, &[0.0, 0.0, 0.35, 0.35], true, &[]);
    assert_eq!(scene.instances[i].slot_alpha, vec![1.0, 1.0, 0.35, 0.35]);
}

#[test]
fn omsi_render_phases_are_monotonic_and_complete() {
    assert_eq!(
        RenderPhase::DRAW_ORDER.map(|phase| phase as usize),
        [0, 1, 2, 3, 4, 5, 6, 7, 8, 9]
    );
    assert_eq!(RenderPhase::default(), RenderPhase::Normal);
}

#[test]
fn metric_lifted_surfaces_keep_shading_class_without_view_space_pull() {
    assert_eq!(
        surface_instance_code(false, false, false, true, true, false, RenderPhase::Terrain),
        0.85
    );
    assert_eq!(
        surface_instance_code(
            false,
            false,
            false,
            false,
            false,
            false,
            RenderPhase::Terrain
        ),
        0.85
    );
    assert_eq!(
        surface_instance_code(false, false, false, true, false, false, RenderPhase::Spline),
        0.9
    );
    assert_eq!(
        surface_instance_code(false, false, false, true, true, false, RenderPhase::Spline),
        0.9
    );
    assert_eq!(
        surface_instance_code(false, false, true, false, false, false, RenderPhase::Spline),
        0.9
    );
    assert_eq!(
        surface_instance_code(false, true, false, true, false, false, RenderPhase::Terrain),
        0.75
    );
    assert_eq!(
        surface_instance_code(false, false, false, true, true, true, RenderPhase::Spline),
        0.9
    );
    assert_eq!(
        surface_instance_code(false, false, true, true, true, true, RenderPhase::Spline),
        0.95
    );
}

#[test]
fn spline_blend_sort_ignores_height_and_camera_pitch() {
    let origin = DVec3::new(120.0, 45.0, 0.0);
    let render_origin = DVec3::new(100.0, 40.0, 0.0);
    let level_camera = Vec3::new(3.0, 1.0, 4.0);
    let high_camera = Vec3::new(3.0, 1.0, 80.0);
    assert_eq!(
        horizontal_sort_distance(origin, render_origin, level_camera),
        horizontal_sort_distance(origin + DVec3::Z * 60.0, render_origin, high_camera)
    );
}

#[test]
fn render_scale_auto_keeps_ordinary_windows_sharp() {
    // the default window and a 2560x1080 screen are drawn at full size
    assert_eq!(scene_scale_for(0.0, 1600, 900), 1.0);
    assert_eq!(scene_scale_for(0.0, 2560, 1080), 1.0);
    // Macs cap this at 2.8 million pixels; desktops keep it at full size.
    let s = scene_scale_for(0.0, 3200, 1800);
    if cfg!(target_os = "macos") {
        assert!((s - 0.697).abs() < 0.01, "{s}");
        assert!((3200.0 * s * 1800.0 * s - AUTO_SCALE_PIXELS).abs() < 1.0);
    } else {
        assert_eq!(s, 1.0);
    }
    // never below half size
    assert_eq!(scene_scale_for(0.0, 16384, 16384), 0.5);
    // what is asked for, within 0.5..1 - on a Mac a scale over the pixel
    // budget is capped like the automatic one
    let s = scene_scale_for(0.75, 3200, 1800);
    if cfg!(target_os = "macos") {
        assert!((s - 0.697).abs() < 0.01, "{s}");
        assert!((3200.0 * s * 1800.0 * s - AUTO_SCALE_PIXELS).abs() < 1.0);
    } else {
        assert_eq!(s, 0.75);
    }
    // a small window under the budget keeps what it asked for
    assert_eq!(scene_scale_for(0.3, 1600, 900), 0.5);
    assert_eq!(scene_scale_for(1.4, 1600, 900), 1.0);
}

#[test]
fn a_set_resolution_caps_the_scene_of_a_larger_window() {
    assert_eq!(
        scene_scale_within(1.0, Some((1920, 1080)), 2560, 1440),
        0.75
    );
    assert_eq!(scene_scale_within(0.6, Some((1920, 1080)), 2560, 1440), 0.6);
    assert_eq!(scene_scale_within(1.0, Some((1280, 720)), 1280, 720), 1.0);
    assert_eq!(scene_scale_within(1.0, Some((1280, 720)), 3840, 2160), 0.5);
    assert_eq!(scene_scale_within(0.8, None, 2560, 1440), 0.8);
}

#[test]
fn surface_depth_coverage_excludes_glass_and_terrain_masks() {
    assert!(surface_depth_coverage(
        RenderPhase::Spline,
        AlphaMode::Blend,
        false,
        false
    ));
    for phase in RenderPhase::DRAW_ORDER {
        if !world_surface_phase(phase) {
            assert!(!surface_depth_coverage(
                phase,
                AlphaMode::Blend,
                false,
                false
            ));
        } else {
            assert!(surface_depth_coverage(
                phase,
                AlphaMode::Blend,
                false,
                false
            ));
        }
    }
    assert!(!surface_depth_coverage(
        RenderPhase::Spline,
        AlphaMode::Blend,
        true,
        false
    ));
    assert!(!surface_depth_coverage(
        RenderPhase::Spline,
        AlphaMode::Blend,
        false,
        true
    ));
    assert!(!surface_depth_coverage(
        RenderPhase::Spline,
        AlphaMode::Opaque,
        false,
        false
    ));
    assert!(!surface_depth_coverage(
        RenderPhase::Spline,
        AlphaMode::Test,
        false,
        false
    ));
    let order = RenderPhase::DRAW_ORDER;
    let painted = order.iter().position(|p| *p == RenderPhase::SplinePaint);
    assert!(painted > order.iter().position(|p| *p == RenderPhase::Surface));
    assert!(painted < order.iter().position(|p| *p == RenderPhase::OnSurface));
    assert!(
        order
            .iter()
            .position(|p| *p == RenderPhase::OnSurface)
            .unwrap()
            < order
                .iter()
                .position(|p| *p == RenderPhase::BeforeNormal)
                .unwrap()
    );
}

#[test]
fn nearest_by_origin_picks_the_closest_mesh_of_each_object() {
    // A long bus (one origin) has a window 3 m from the camera and another 14 m away;
    // ranking the whole object by its shared origin (here 8 m) instead of its nearest
    // blended mesh is exactly what let a car beside the near window sort as farther
    // away than the bus and disappear behind it.
    let bus = DVec3::new(0.0, 0.0, 0.0);
    let car = DVec3::new(1.0, 0.0, 0.0);
    let by_origin = nearest_by_origin([(bus, 14.0), (bus, 3.0), (car, 8.0)]);
    let bus_dist = by_origin[&origin_key(bus)];
    let car_dist = by_origin[&origin_key(car)];
    assert_eq!(
        bus_dist, 3.0,
        "the object's distance is its nearest mesh, not the first or an average"
    );
    assert_eq!(car_dist, 8.0);
    // the car (8 m) is nearer than the bus's near window (3 m) is far: with the old
    // origin-only distance (bus origin 8.5 m, say) the two could tie or invert
    assert!(car_dist > bus_dist);
    assert_eq!(
        by_origin.len(),
        2,
        "one entry per distinct origin, not per mesh"
    );
}

#[test]
fn origin_lookup_keeps_float_equality_and_large_coordinates() {
    let a = DVec3::new(-0.0, 1_000_000.000_001, 2.0);
    let b = DVec3::new(0.0, a.y, 2.0);
    let c = DVec3::new(0.0, a.y + 0.000_001, 2.0);
    let distances = nearest_by_origin([(a, 8.0), (b, 3.0), (c, 5.0), (DVec3::NAN, 1.0)]);
    assert_eq!(distances.len(), 2);
    assert_eq!(distances[&origin_key(a)], 3.0);
    assert_eq!(distances[&origin_key(c)], 5.0);
}

#[test]
fn every_backend_form_of_the_scene_shader_validates() {
    use wgpu::naga;
    for (amd_vulkan, multisampled_shading) in
        [(false, false), (true, false), (false, true), (true, true)]
    {
        let src = arrays_as_textures(
            &crate::shaders::scene_shader_forms(false, amd_vulkan, multisampled_shading),
            array_path(),
        );
        let module = naga::front::wgsl::parse_str(&src).unwrap_or_else(|e| {
            panic!(
                "AMD Vulkan {amd_vulkan}, multisampled shading {multisampled_shading}: {}",
                e.emit_to_string(&src)
            )
        });
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .unwrap_or_else(|e| {
            panic!("AMD Vulkan {amd_vulkan}, multisampled shading {multisampled_shading}: {e:?}")
        });
    }
}

/// Every shader module parses and validates as the device will see it, translates to
/// Metal and Vulkan SPIR-V, and its uniform structs are laid out as the Rust side writes them.
#[test]
fn shaders_validate_and_match_the_uniforms() {
    use wgpu::naga;
    let modules = [
        ("scene", scene_shader_source(false)),
        ("scene DX12", scene_shader_dx12(ArrayPath::Storage)),
        ("scene opaque", scene_shader_source(false)),
        ("scene film", scene_shader_source(false)),
        ("sky", crate::pipelines::sky::shader_source()),
        ("corona", corona_shader_source()),
        ("snow", snow_shader_source()),
        ("rain", rain_shader_source()),
        (
            "rain basic",
            precip_shader_source(include_str!("../rain.wgsl")),
        ),
        (
            "snow basic",
            precip_shader_source(include_str!("../snow.wgsl")),
        ),
        ("ssao", include_str!("../ssao.wgsl").to_string()),
        ("puddles", puddles::shader_source()),
        ("upscale", include_str!("../upscale.wgsl").to_string()),
        ("mip", include_str!("../mip.wgsl").to_string()),
        ("xr_ui", include_str!("../xr_ui.wgsl").to_string()),
        (
            "temporal motion",
            format!(
                "{}\n{}",
                scene_shader_source(false),
                include_str!("../temporal/motion.wgsl")
            ),
        ),
    ];
    let sizes: &[(&str, usize)] = &[
        ("SnowParams", std::mem::size_of::<SnowUniform>()),
        ("RainParams", std::mem::size_of::<RainUniform>()),
        ("PuddleParams", std::mem::size_of::<puddles::Uniform>()),
        (
            "VehicleReflection",
            std::mem::size_of::<puddles::VehicleUniform>(),
        ),
        ("PointLight", std::mem::size_of::<GpuPointLight>()),
        ("Camera", std::mem::size_of::<CameraUniform>()),
        ("MaterialParams", std::mem::size_of::<MaterialUniform>()),
        ("Motion", std::mem::size_of::<MotionUniform>()),
    ];
    let mut checked = std::collections::HashSet::new();
    for (name, src) in &modules {
        let module = naga::front::wgsl::parse_str(src)
            .unwrap_or_else(|e| panic!("{name}: {}", e.emit_to_string(src)));
        let info = naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .unwrap_or_else(|e| panic!("{name}: {e:?}"));
        // Exercise the specializations as well as the default shader.
        let mut constants = naga::back::PipelineConstants::default();
        if name.starts_with("scene ") {
            constants.insert("ALPHA_TEST".into(), 0.0);
        }
        if *name == "scene film" {
            constants.insert("FILM".into(), 1.0);
        }
        let (module, info) =
            naga::back::pipeline_constants::process_overrides(&module, &info, None, &constants)
                .unwrap_or_else(|e| panic!("{name}: overrides: {e:?}"));
        let (module, info) = (module.into_owned(), info.into_owned());
        #[cfg(target_os = "macos")]
        let options = naga::back::msl::Options {
            lang_version: (2, 4),
            ..Default::default()
        };
        #[cfg(target_os = "macos")]
        naga::back::msl::write_string(
            &module,
            &info,
            &options,
            &naga::back::msl::PipelineOptions::default(),
        )
        .unwrap_or_else(|e| panic!("{name}: Metal: {e:?}"));
        for entry in &module.entry_points {
            let pipeline = naga::back::spv::PipelineOptions {
                shader_stage: entry.stage,
                entry_point: entry.name.clone(),
            };
            naga::back::spv::write_vec(&module, &info, &Default::default(), Some(&pipeline))
                .unwrap_or_else(|e| panic!("{name}/{}: Vulkan: {e:?}", entry.name));
        }
        // DX12's actual source also needs HLSL coverage: WGSL/SPIR-V success alone
        // does not exercise semantic allocation, flat interpolation or precise position.
        if matches!(*name, "scene" | "scene DX12") {
            for model in [
                naga::back::hlsl::ShaderModel::V5_1,
                naga::back::hlsl::ShaderModel::V6_0,
                naga::back::hlsl::ShaderModel::V6_8,
            ] {
                for entry in &module.entry_points {
                    let options = naga::back::hlsl::Options {
                        shader_model: model,
                        ..Default::default()
                    };
                    let pipeline = naga::back::hlsl::PipelineOptions {
                        entry_point: Some((entry.stage, entry.name.clone())),
                    };
                    let mut output = String::new();
                    naga::back::hlsl::Writer::new(&mut output, &options, &pipeline)
                        .write(&module, &info, None)
                        .unwrap_or_else(|e| panic!("{name}/{} {model:?}: HLSL: {e:?}", entry.name));
                }
            }
        }
        let mut layouter = naga::proc::Layouter::default();
        layouter.update(module.to_ctx()).expect("layout");
        for (ty_name, rust) in sizes {
            if *ty_name == "Camera" && *name == "corona" {
                // Corona owns just the prefix through `cam_up`.  It must still include
                // every member in that prefix: a missing `world_origin`, for example,
                // makes a subsequently-added lighting use read the wrong vec4.
                if let Some((h, _)) = module
                    .types
                    .iter()
                    .find(|(_, t)| t.name.as_deref() == Some(*ty_name))
                {
                    assert_eq!(
                        layouter[h].size as usize,
                        std::mem::offset_of!(CameraUniform, clouds),
                        "corona: Camera prefix"
                    );
                }
                continue;
            }
            if let Some((h, _)) = module
                .types
                .iter()
                .find(|(_, t)| t.name.as_deref() == Some(*ty_name))
            {
                assert_eq!(layouter[h].size as usize, *rust, "{name}: {ty_name}");
                checked.insert(*ty_name);
            }
        }
    }
    assert_eq!(checked.len(), sizes.len(), "structs checked: {checked:?}");
}

/// The scene module as the OpenGL backend gets it translates to GLSL ES 3.10 and 3.20 and
/// desktop GLSL 4.30 for every entry point, the reduced module of the basic pipelines too,
/// with no `invariant gl_FragCoord` (rejected by AMD's desktop GL and by GLES), no texture
/// read through two samplers and no constant array indexed by an element of another
/// (#617, #610, #2009).
#[test]
fn the_scene_shader_translates_to_glsl() {
    use wgpu::naga;
    use wgpu::naga::back::glsl;
    for (basic, src) in [
        (false, scene_shader_source(true)),
        (true, lean_scene(scene_shader_source(true))),
    ] {
        let module = naga::front::wgsl::parse_str(&src)
            .unwrap_or_else(|e| panic!("{}", e.emit_to_string(&src)));
        let info = naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .expect("validate");
        let constants = [("ALPHA_TEST".into(), 0.0)].into_iter().collect();
        let versions = [
            glsl::Version::Embedded {
                version: 310,
                is_webgl: false,
            },
            glsl::Version::Embedded {
                version: 320,
                is_webgl: false,
            },
            glsl::Version::Desktop(430),
        ];
        for version in versions {
            let options = glsl::Options {
                version,
                ..Default::default()
            };
            for entry in &module.entry_points {
                // (as wgpu's OpenGL backend does it: the module cut down to the one entry point)
                let (module, info) = naga::back::pipeline_constants::process_overrides(
                    &module,
                    &info,
                    Some((entry.stage, &entry.name)),
                    &constants,
                )
                .expect("overrides");
                let pipeline = glsl::PipelineOptions {
                    shader_stage: entry.stage,
                    entry_point: entry.name.clone(),
                    multiview: None,
                };
                let mut out = String::new();
                glsl::Writer::new(
                    &mut out,
                    &module,
                    &info,
                    &options,
                    &pipeline,
                    Default::default(),
                )
                .and_then(|mut w| w.write())
                .unwrap_or_else(|e| panic!("basic {basic} {version:?} {}: {e:?}", entry.name));
                assert!(
                    !out.contains("invariant gl_FragCoord"),
                    "basic {basic} {version:?} {}",
                    entry.name
                );
                assert_eq!(
                    const_array_in_const_array(&out),
                    None,
                    "basic {basic} {version:?} {}",
                    entry.name
                );
            }
        }
    }
    // the check finds the lookup Adreno rejected (0.2.20's sun shadow kernel)
    let old = "const int SHADOW_CORNERS[5] = int[5](5, 1, 7, 12, 15);\n\
        const vec2 SHADOW_OFFSETS[16] = vec2[16](vec2(0.0));\n\
        vec2 o_2 = ((SHADOW_OFFSETS[SHADOW_CORNERS[_e17]] * texel) * spread);";
    assert_eq!(
        const_array_in_const_array(old).as_deref(),
        Some("SHADOW_OFFSETS[SHADOW_CORNERS[")
    );
    assert_eq!(
        const_array_in_const_array("const int A[2] = int[2](0, 1);\nfloat x = b[A[i]];"),
        None
    );
}

/// A GLSL constant array indexed by an element of another (`A[B[i]]`, both declared
/// `const`), if any. Adreno's GLES compiler (Adreno 710 among them) takes the inner lookup
/// for a constant it cannot fold and rejects the shader ("array field selection out of
/// range '-1'"): 0.2.20's sun shadow kernel did this and the scene pipelines failed on
/// OpenGL there (#2009).
fn const_array_in_const_array(glsl: &str) -> Option<String> {
    let names: Vec<&str> = glsl
        .lines()
        .filter_map(|l| {
            let rest = l.trim_start().strip_prefix("const ")?;
            let decl = rest.split('=').next()?;
            let name = decl.split_whitespace().nth(1)?;
            name.split_once('[').map(|(n, _)| n)
        })
        .collect();
    names
        .iter()
        .flat_map(|a| names.iter().map(move |b| format!("{a}[{b}[")))
        .find(|p| {
            // (the whole word: not `MY_A[` for `A[`)
            glsl.match_indices(p.as_str()).any(|(at, _)| {
                !glsl[..at]
                    .chars()
                    .next_back()
                    .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
            })
        })
}

/// The corona and smoke module (its smoke branch with the fade into the ground among
/// them) translates to the GLSL of the oldest OpenGL chips the renderer runs on, GLES 3.0
/// and GL 3.3, as to GLES 3.1 and GL 4.3.
#[test]
fn the_corona_shader_translates_to_glsl() {
    use wgpu::naga;
    use wgpu::naga::back::glsl;
    let src = corona_shader_source();
    let module =
        naga::front::wgsl::parse_str(&src).unwrap_or_else(|e| panic!("{}", e.emit_to_string(&src)));
    let info = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::all(),
    )
    .validate(&module)
    .expect("validate");
    let (module, info) = naga::back::pipeline_constants::process_overrides(
        &module,
        &info,
        None,
        &Default::default(),
    )
    .expect("overrides");
    let versions = [
        glsl::Version::Embedded {
            version: 300,
            is_webgl: false,
        },
        glsl::Version::Desktop(330),
        glsl::Version::Embedded {
            version: 310,
            is_webgl: false,
        },
        glsl::Version::Desktop(430),
    ];
    for version in versions {
        let options = glsl::Options {
            version,
            ..Default::default()
        };
        let mut done = 0;
        for entry in module
            .entry_points
            .iter()
            .filter(|e| ["vs_main", "fs_main", "fs_smoke"].contains(&e.name.as_str()))
        {
            let pipeline = glsl::PipelineOptions {
                shader_stage: entry.stage,
                entry_point: entry.name.clone(),
                multiview: None,
            };
            let mut out = String::new();
            glsl::Writer::new(
                &mut out,
                &module,
                &info,
                &options,
                &pipeline,
                Default::default(),
            )
            .and_then(|mut w| w.write())
            .unwrap_or_else(|e| panic!("{version:?} {}: {e:?}", entry.name));
            done += 1;
        }
        assert_eq!(done, 3, "{version:?}");
    }
}

/// Where the device cannot read storage buffers in a vertex shader, or none at all, the
/// scene module reads its arrays from textures: it validates and translates to the GLSL
/// of such chips (GLES 3.1 / GL 4.3 with storage for the lights, GLES 3.0 / GL 3.3
/// without), and nothing of it is a storage buffer where it must not be (#770, #316).
#[test]
fn the_scene_shader_reads_its_arrays_from_textures_without_vertex_storage() {
    use wgpu::naga;
    use wgpu::naga::back::glsl;
    for (path, versions) in [
        (
            ArrayPath::VertexTextures,
            [
                glsl::Version::Embedded {
                    version: 310,
                    is_webgl: false,
                },
                glsl::Version::Desktop(430),
            ],
        ),
        (
            ArrayPath::NoStorage,
            [
                glsl::Version::Embedded {
                    version: 300,
                    is_webgl: false,
                },
                glsl::Version::Desktop(330),
            ],
        ),
        (
            ArrayPath::LightTextures,
            [
                glsl::Version::Embedded {
                    version: 300,
                    is_webgl: false,
                },
                glsl::Version::Desktop(330),
            ],
        ),
    ] {
        let src = scene_shader_for(true, path);
        assert!(
            !src.contains("models[")
                && !src.contains("inst_params[")
                && !src.contains("draw_list[")
        );
        assert_eq!(
            src.contains("var<storage"),
            path == ArrayPath::VertexTextures,
            "{path:?}"
        );
        let module = naga::front::wgsl::parse_str(&src)
            .unwrap_or_else(|e| panic!("{path:?}: {}", e.emit_to_string(&src)));
        let info = naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .unwrap_or_else(|e| panic!("{path:?}: {e:?}"));
        let (module, info) = naga::back::pipeline_constants::process_overrides(
            &module,
            &info,
            None,
            &Default::default(),
        )
        .expect("overrides");
        for version in versions {
            let options = glsl::Options {
                version,
                ..Default::default()
            };
            for entry in &module.entry_points {
                let pipeline = glsl::PipelineOptions {
                    shader_stage: entry.stage,
                    entry_point: entry.name.clone(),
                    multiview: None,
                };
                let mut out = String::new();
                glsl::Writer::new(
                    &mut out,
                    &module,
                    &info,
                    &options,
                    &pipeline,
                    Default::default(),
                )
                .and_then(|mut w| w.write())
                .unwrap_or_else(|e| panic!("{path:?} {version:?} {}: {e:?}", entry.name));
                let vertex = entry.stage == naga::ShaderStage::Vertex;
                if vertex || path.no_storage() {
                    assert!(
                        !out.contains(" buffer "),
                        "{path:?} {version:?} {}: a storage block",
                        entry.name
                    );
                }
                if path.no_storage() {
                    assert!(
                        !out.contains("textureGather"),
                        "{path:?} {version:?} {}: textureGather",
                        entry.name
                    );
                }
                assert_eq!(
                    const_array_in_const_array(&out),
                    None,
                    "{path:?} {version:?} {}",
                    entry.name
                );
            }
        }
    }
    // the rewrite leaves names that only end alike alone, and nests
    assert_eq!(
        indexing_as_calls(
            "a = my_models[1]; b = models[models[i + 1u] .x];",
            "models",
            "f"
        ),
        "a = my_models[1]; b = f(f(i + 1u) .x);"
    );
}

/// wgpu's OpenGL backend numbers the textures of all a pipeline's groups into sixteen
/// units: the scene's camera and material groups stay within them on every array path
/// there, and what is left out of the camera group for it no pipeline made there reads
/// (#1133, #1154, #1162, #1176).
#[test]
fn the_scene_groups_fit_the_sixteen_texture_units_of_opengl() {
    let textures = |e: &[wgpu::BindGroupLayoutEntry]| {
        e.iter()
            .filter(|e| matches!(e.ty, wgpu::BindingType::Texture { .. }))
            .count()
    };
    let material = textures(&material_layout_entries());
    for path in [
        ArrayPath::Storage,
        ArrayPath::VertexTextures,
        ArrayPath::NoStorage,
    ] {
        let n = textures(&camera_layout_entries(path)) + material;
        assert!(n <= 16, "{path:?}: {n} textures");
    }
    let lamps = textures(&camera_layout_entries(ArrayPath::LightTextures)) + material;
    assert!(lamps > 16, "{lamps} textures");
    let sixteen = wgpu::DownlevelLimits {
        max_sampled_textures_per_pipeline_layout: 16,
        ..Default::default()
    };
    let angle = wgpu::DownlevelLimits {
        max_sampled_textures_per_pipeline_layout: 32,
        ..Default::default()
    };
    let gles = wgpu::Limits::downlevel_webgl2_defaults();
    assert!(!crate::device_selection::lamps_fit(&sixteen, &gles));
    assert!(crate::device_selection::lamps_fit(&angle, &gles));
}

/// An array texture is written in the rest of a row, whole rows and the start of the
/// last row, and never past its end.
#[test]
fn array_texture_writes_cover_the_range_once() {
    let w = ARRAY_TEX_WIDTH;
    assert_eq!(array_tex_spans(0, 10, 4 * w as u64), vec![(0, 0, 10, 1)]);
    assert_eq!(
        array_tex_spans(w as u64 - 2, 5, 4 * w as u64),
        vec![(w - 2, 0, 2, 1), (0, 1, 3, 1)]
    );
    assert_eq!(
        array_tex_spans(5, 3 * w as u64, 4 * w as u64),
        vec![(5, 0, w - 5, 1), (0, 1, w, 2), (0, 3, 5, 1)]
    );
    assert_eq!(
        array_tex_spans(0, 2 * w as u64, 4 * w as u64),
        vec![(0, 0, w, 2)]
    );
    // past the end: cut
    assert_eq!(
        array_tex_spans(2 * w as u64 - 1, 10, 2 * w as u64),
        vec![(w - 1, 1, 1, 1)]
    );
    assert!(array_tex_spans(3 * w as u64, 10, 2 * w as u64).is_empty());
    for (at, n) in [(0u64, 1u64), (7, 9000), (2047, 2049), (4096, 4096)] {
        let covered: u64 = array_tex_spans(at, n, 64 * w as u64)
            .iter()
            .map(|s| s.2 as u64 * s.3 as u64)
            .sum();
        assert_eq!(covered, n);
    }
}

#[test]
fn vehicle_box_contains_the_driver() {
    // an NL202: 2.5 x 12 x 3 m, the box centre 0.4 m ahead of the origin and 1.5 m up,
    // heading east; the driver sits 4.6 m ahead of the origin, 1.8 m up
    let bus = (
        DVec3::new(100.0, 200.0, 30.0),
        90.0,
        [2.5, 12.0, 3.0, 0.0, 0.4, 1.5],
    );
    assert!(point_in_vehicle_box(DVec3::new(104.6, 200.7, 31.8), &bus));
    // beside the bus, above it, behind it
    assert!(!point_in_vehicle_box(DVec3::new(104.6, 197.0, 31.8), &bus));
    assert!(!point_in_vehicle_box(DVec3::new(104.6, 200.0, 34.0), &bus));
    assert!(!point_in_vehicle_box(DVec3::new(93.0, 200.0, 31.0), &bus));
}

#[test]
fn opaque_and_transmapped_materials_ignore_dynamic_alpha() {
    assert_eq!(
        Renderer::clamp_slot_alpha(0.0, AlphaMode::Opaque, false),
        1.0
    );
    assert_eq!(
        Renderer::clamp_slot_alpha(0.35, AlphaMode::Opaque, false),
        1.0
    );
    assert_eq!(Renderer::clamp_slot_alpha(0.0, AlphaMode::Test, false), 1.0);
    assert_eq!(
        Renderer::clamp_slot_alpha(0.35, AlphaMode::Test, false),
        1.0
    );
    assert_eq!(
        Renderer::clamp_slot_alpha(0.85, AlphaMode::Blend, false),
        0.85
    );
    assert_eq!(Renderer::clamp_slot_alpha(0.0, AlphaMode::Blend, true), 1.0);
    assert_eq!(
        Renderer::clamp_slot_alpha(0.0, AlphaMode::Opaque, true),
        1.0
    );
    assert_eq!(Renderer::clamp_slot_alpha(0.0, AlphaMode::Test, true), 1.0);
}

#[test]
fn a_texture_the_card_refuses_is_drawn_plain_without_cutting_the_texture_budget() {
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
    descriptor.backends = wgpu::Backends::NOOP;
    descriptor.backend_options.noop = wgpu::NoopBackendOptions { enable: true };
    let instance = wgpu::Instance::new(descriptor);
    let renderer = pollster::block_on(Renderer::new_with(
        &instance,
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        RenderOptions {
            msaa: 1,
            ssao: false,
            render_scale: 1.0,
            ..Default::default()
        },
    ))
    .expect("noop renderer");
    let _ = renderer.take_out_of_memory();
    let too_big = renderer.device.limits().max_texture_dimension_2d + 1;
    let desc = wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d {
            width: too_big,
            height: 4,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    };
    let scope = renderer
        .device
        .push_error_scope(wgpu::ErrorFilter::Validation);
    assert!(crate::resources::try_create_texture(&renderer.device, &desc).is_none());
    let empty = wgpu::TextureDescriptor {
        size: wgpu::Extent3d {
            width: 1,
            height: 0,
            depth_or_array_layers: 1,
        },
        ..desc.clone()
    };
    assert!(crate::resources::try_create_texture(&renderer.device, &empty).is_none());
    // the stand-in is a valid texture: a material made with it is no device error
    let mut scene = renderer.new_scene();
    let t = crate::resources::stand_in_texture(&renderer.device, &renderer.queue);
    assert_eq!((t.size, t.bytes), ((1, 1), 0));
    scene.textures.push(t);
    let id = scene.textures.len() - 1;
    let _ = renderer.add_material(&mut scene, Some(id), AlphaMode::Opaque, [1.0; 4], true);
    assert!(
        pollster::block_on(scope.pop()).is_none(),
        "nothing invalid reached the device"
    );
    assert!(
        !renderer.take_out_of_memory(),
        "a refused texture is no shortage of graphics memory"
    );
}

#[test]
fn the_lamps_light_the_scene_from_textures_where_storage_buffers_carry_nothing() {
    let storage = scene_shader_for(false, ArrayPath::Storage);
    assert_eq!(storage, scene_shader_text(false));
    assert_eq!(
        scene_shader_for(true, ArrayPath::Storage),
        scene_shader_text(true)
    );
    let lamps = scene_shader_for(true, ArrayPath::LightTextures);
    let none = scene_shader_for(true, ArrayPath::NoStorage);
    assert!(lamps.contains("@group(0) @binding(3) var lights_tex: texture_2d<f32>;"));
    assert!(lamps.contains("@group(0) @binding(4) var grid_tex: texture_2d<u32>;"));
    assert!(
        !lamps.contains("lights[") && !lamps.contains("grid[") && !lamps.contains("var<storage")
    );
    assert!(none.contains("return 0xffffffffu;") && !none.contains("lights_tex"));
    assert_eq!(
        lamps.matches("lights_at(").count(),
        none.matches("lights_at(").count()
    );
    assert_eq!(
        lamps.matches("grid_at(").count(),
        none.matches("grid_at(").count()
    );
    let entries = camera_layout_entries(ArrayPath::LightTextures);
    for (binding, sample_type) in [
        (3, wgpu::TextureSampleType::Float { filterable: false }),
        (4, wgpu::TextureSampleType::Uint),
    ] {
        let e = entries
            .iter()
            .find(|e| e.binding == binding)
            .expect("lights binding");
        assert_eq!(e.visibility, wgpu::ShaderStages::FRAGMENT);
        assert!(
            matches!(e.ty, wgpu::BindingType::Texture { sample_type: t, .. } if t == sample_type)
        );
    }
}

#[test]
fn a_mesh_page_the_card_refuses_is_made_mesh_by_mesh_or_left_out() {
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
    descriptor.backends = wgpu::Backends::NOOP;
    descriptor.backend_options.noop = wgpu::NoopBackendOptions { enable: true };
    let instance = wgpu::Instance::new(descriptor);
    let renderer = pollster::block_on(Renderer::new_with(
        &instance,
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        RenderOptions {
            msaa: 1,
            ssao: false,
            render_scale: 1.0,
            ..Default::default()
        },
    ))
    .expect("noop renderer");
    let mesh = |n: usize| {
        let positions: Vec<Vec3> = (0..n).map(|i| Vec3::new(i as f32, 0.0, 0.0)).collect();
        let indices: Vec<u32> = (0..n as u32 / 3 * 3).collect();
        MeshData {
            normals: vec![Vec3::Z; n],
            uvs: vec![glam::Vec2::ZERO; n],
            ranges: vec![(0, indices.len() as u32, 0)],
            positions,
            indices,
            ..Default::default()
        }
    };
    let _ = renderer.take_out_of_memory();
    let mut scene = renderer.new_scene();
    let scope = renderer
        .device
        .push_error_scope(wgpu::ErrorFilter::Validation);
    let one = mesh_page_bytes(&mesh(300)).0;
    crate::resources::REFUSE_MESH_PAGES_OVER.with(|r| r.set(one));
    let alone = renderer.add_mesh(&mut scene, &mesh(300));
    let pair = prepare_meshes(
        &renderer.device,
        &renderer.queue,
        &[&mesh(300), &mesh(300)],
        renderer.mesh_pages(),
    );
    crate::resources::REFUSE_MESH_PAGES_OVER.with(|r| r.set(0));
    let refused = renderer.add_mesh(&mut scene, &mesh(300));
    let refused_pair = prepare_meshes(
        &renderer.device,
        &renderer.queue,
        &[&mesh(300), &mesh(300)],
        renderer.mesh_pages(),
    );
    crate::resources::REFUSE_MESH_PAGES_OVER.with(|r| r.set(u64::MAX));
    let pair: Vec<MeshId> = pair
        .into_iter()
        .map(|m| renderer.add_prepared_mesh(&mut scene, m))
        .collect();
    let refused_pair: Vec<MeshId> = refused_pair
        .into_iter()
        .map(|m| renderer.add_prepared_mesh(&mut scene, m))
        .collect();
    assert!(scene.mesh_pages.is_empty());
    assert!(
        scene.meshes[pair[0]].vertex_buf != scene.meshes[pair[1]].vertex_buf,
        "the refused pair split into pages of their own"
    );
    for id in [alone, pair[0], pair[1]] {
        let m = &scene.meshes[id];
        assert_eq!(
            (m.page, m.vertex_bytes, m.ranges.len()),
            (u32::MAX, one, 1),
            "made in a page of its own"
        );
    }
    for id in [refused, refused_pair[0], refused_pair[1]] {
        let m = &scene.meshes[id];
        assert!(
            m.ranges.is_empty() && m.vertex_bytes == 0 && m.bounds_radius == 0.0,
            "left out"
        );
        let mat = renderer.add_material(&mut scene, None, AlphaMode::Opaque, [1.0; 4], true);
        renderer.add_instance(&mut scene, id, DVec3::ZERO, Mat4::IDENTITY, vec![mat]);
        renderer.free_mesh(&mut scene, id);
    }
    assert!(
        pollster::block_on(scope.pop()).is_none(),
        "nothing invalid reached the device"
    );
    assert!(
        !renderer.take_out_of_memory(),
        "a refused buffer is no shortage of graphics memory"
    );
}

#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn a_mesh_left_out_for_want_of_a_page_draws_nothing_and_the_rest_of_the_picture_is_drawn() {
    let camera = Camera {
        position: DVec3::new(0.0, 0.0, 5.0),
        yaw: 0.0,
        pitch: -90.0,
        roll: 0.0,
        fov_deg: 60.0,
        near: 0.1,
        far: 100.0,
    };
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let mut renderer = pollster::block_on(Renderer::new_with(
        &instance,
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        RenderOptions {
            msaa: 1,
            ssao: false,
            fxaa: false,
            shadow_size: 1024,
            render_scale: 1.0,
            ..Default::default()
        },
    ))
    .expect("test renderer");
    let mut scene = renderer.new_scene();
    let quad = |z: f32| MeshData {
        positions: vec![
            Vec3::new(-4.0, -4.0, z),
            Vec3::new(4.0, -4.0, z),
            Vec3::new(4.0, 4.0, z),
            Vec3::new(-4.0, 4.0, z),
        ],
        normals: vec![Vec3::Z; 4],
        uvs: vec![glam::Vec2::ZERO; 4],
        indices: vec![0, 1, 2, 0, 2, 3],
        ranges: vec![(0, 6, 0)],
        one_sided: false,
    };
    let red = renderer.add_material(
        &mut scene,
        None,
        AlphaMode::Opaque,
        [1.0, 0.0, 0.0, 1.0],
        true,
    );
    let blue = renderer.add_material(
        &mut scene,
        None,
        AlphaMode::Opaque,
        [0.0, 0.0, 1.0, 1.0],
        true,
    );
    crate::resources::REFUSE_MESH_PAGES_OVER.with(|r| r.set(0));
    let left_out = renderer.add_mesh(&mut scene, &quad(1.0));
    crate::resources::REFUSE_MESH_PAGES_OVER.with(|r| r.set(u64::MAX));
    renderer.add_instance(
        &mut scene,
        left_out,
        DVec3::ZERO,
        Mat4::IDENTITY,
        vec![blue],
    );
    let drawn = renderer.add_mesh(&mut scene, &quad(0.0));
    renderer.add_instance(&mut scene, drawn, DVec3::ZERO, Mat4::IDENTITY, vec![red]);
    let lighting = Lighting {
        fog_density: 0.0,
        ..Default::default()
    };
    let scope = renderer
        .device
        .push_error_scope(wgpu::ErrorFilter::Validation);
    let image = renderer
        .render_to_image(&mut scene, 64, 64, &camera, &lighting)
        .unwrap();
    assert!(
        pollster::block_on(scope.pop()).is_none(),
        "the frame reached the device whole"
    );
    let centre = (32 * 64 + 32) * 4;
    assert!(
        image[centre] > 2 * image[centre + 1].max(image[centre + 2]).max(8),
        "the red quad is drawn, the left out one is not: {:?}",
        &image[centre..centre + 4]
    );
}

#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn the_reflection_strength_scales_what_an_envmapped_surface_mirrors() {
    let camera = Camera {
        position: DVec3::ZERO,
        yaw: 0.0,
        pitch: 0.0,
        roll: 0.0,
        fov_deg: 60.0,
        near: 0.1,
        far: 100.0,
    };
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
    let red = renderer.add_texture(
        &mut scene,
        &omsi_texture::Image {
            width: 4,
            height: 4,
            rgba: [255, 0, 0, 255].repeat(16),
            has_alpha: false,
        },
        false,
    );
    let grey = renderer.add_texture(
        &mut scene,
        &omsi_texture::Image {
            width: 1,
            height: 1,
            rgba: vec![60, 60, 60, 255],
            has_alpha: false,
        },
        false,
    );
    let paint = renderer.add_material_env(
        &mut scene,
        Some(grey),
        AlphaMode::Opaque,
        [1.0; 4],
        false,
        None,
        None,
        None,
        Some((red, 1.0)),
    );
    let mesh = renderer.add_mesh(
        &mut scene,
        &MeshData {
            positions: vec![
                Vec3::new(-3.0, 5.0, -3.0),
                Vec3::new(3.0, 5.0, -3.0),
                Vec3::new(3.0, 5.0, 3.0),
                Vec3::new(-3.0, 5.0, 3.0),
            ],
            normals: vec![-Vec3::Y; 4],
            uvs: vec![glam::Vec2::splat(0.5); 4],
            ranges: vec![(0, 6, 0)],
            indices: vec![0, 1, 2, 0, 2, 3],
            one_sided: false,
        },
    );
    renderer.add_instance(&mut scene, mesh, DVec3::ZERO, Mat4::IDENTITY, vec![paint]);
    for (mode, classic) in [("Classic", true), ("Classic Plus", false)] {
        let mut centre = |strength: f32| {
            let lighting = Lighting {
                shadows: false,
                fog_density: 0.0,
                classic,

                reflection_strength: strength,
                ..Default::default()
            };
            let rgba = renderer
                .render_to_image(&mut scene, 64, 64, &camera, &lighting)
                .unwrap();
            [0, 1, 2].map(|c| rgba[(32 * 64 + 32) * 4 + c] as i32)
        };
        let off = centre(0.0);
        let away = |p: [i32; 3]| (0..3).map(|c| (p[c] - off[c]).abs()).sum::<i32>();
        let (full, half) = (away(centre(1.0)), away(centre(0.5)));
        assert!(
            full > half + 4 && half > 2,
            "{mode}: change from 0 % at 100 / 50 %: {full} {half} (0 %: {off:?})"
        );
        assert!(
            (off[0] - off[1]).abs() <= 2,
            "{mode}: nothing mirrored at 0 %: {off:?}"
        );
    }
}

#[test]
fn the_rain_and_snow_shaders_translate_to_glsl_with_a_float_roof_map() {
    use wgpu::naga;
    use wgpu::naga::back::glsl;
    let glsl_of = |src: &str| -> Result<(), String> {
        let module = naga::front::wgsl::parse_str(src).map_err(|e| e.emit_to_string(src))?;
        let info = naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .map_err(|e| format!("{e:?}"))?;
        let (module, info) = naga::back::pipeline_constants::process_overrides(
            &module,
            &info,
            None,
            &Default::default(),
        )
        .map_err(|e| format!("{e:?}"))?;
        for version in [
            glsl::Version::Embedded {
                version: 310,
                is_webgl: false,
            },
            glsl::Version::Desktop(430),
        ] {
            let options = glsl::Options {
                version,
                ..Default::default()
            };
            for entry in &module.entry_points {
                let pipeline = glsl::PipelineOptions {
                    shader_stage: entry.stage,
                    entry_point: entry.name.clone(),
                    multiview: None,
                };
                let mut out = String::new();
                glsl::Writer::new(
                    &mut out,
                    &module,
                    &info,
                    &options,
                    &pipeline,
                    Default::default(),
                )
                .and_then(|mut w| w.write())
                .map_err(|e| format!("{version:?} {}: {e:?}", entry.name))?;
            }
        }
        Ok(())
    };
    let depth = |src: String| {
        src.replace(
            "var roof_map: texture_2d<f32>;",
            "var roof_map: texture_depth_2d;",
        )
        .replace(
            "return textureLoad(roof_map, t, 0).x; }",
            "return textureLoad(roof_map, t, 0); }",
        )
    };
    for src in [rain_shader_source(), snow_shader_source()].map(depth) {
        assert!(
            glsl_of(&src).is_err_and(|e| e.contains("epth")),
            "{:?}",
            glsl_of(&src)
        );
        glsl_of(&roof_as_float(src)).unwrap();
    }
}
