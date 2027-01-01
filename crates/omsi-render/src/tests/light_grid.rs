use super::*;

#[test]
fn a_light_takes_only_the_grid_cells_its_range_reaches() {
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
            render_scale: 1.0,
            ..Default::default()
        },
    ))
    .expect("noop renderer");
    let mut scene = renderer.new_scene();
    let grid = renderer.prepare_lights(&mut scene, Vec3::ZERO);
    assert_eq!(grid[2], 0.0, "empty grid must bypass shader lookups");
    let at = DVec3::new(
        grid[0] as f64 + 10.5 * 25.0,
        grid[1] as f64 + 10.5 * 25.0,
        5.0,
    );
    scene.lights = vec![PointLight {
        position: at,
        radius: 40.0,
        color: [1.0; 3],
        ..Default::default()
    }];
    let grid = renderer.prepare_lights(&mut scene, Vec3::ZERO);
    let side = grid[3] as usize;
    let lit: Vec<(usize, usize)> = (0..side * side)
        .filter(|&c| scene.grid_counts[c] > 0)
        .map(|c| (c % side, c / side))
        .collect();
    assert_eq!(grid[2], 25.0, "adding a light reactivates the grid");
    assert_eq!(lit.len(), 21);
    assert!(
        lit.contains(&(12, 10))
            && lit.contains(&(11, 12))
            && !lit.contains(&(12, 12))
            && !lit.contains(&(8, 8))
    );
    scene.lights.clear();
    let grid = renderer.prepare_lights(&mut scene, Vec3::ZERO);
    assert_eq!(grid[2], 0.0, "removing the last light disables the grid");
    assert!(scene.grid_filled.is_empty());
    assert!(scene.grid_scratch.iter().all(|&id| id == u32::MAX));
}

/// A light-mapped road takes no light from the map's lamps, so the classic shader stops at the
/// first one in a cell. Spots and headlight stand-ins must be ahead of them, even when the
/// scene lists them last (#3723).
#[test]
fn lights_that_shine_on_light_mapped_roads_are_listed_first() {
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
            render_scale: 1.0,
            ..Default::default()
        },
    ))
    .expect("noop renderer");
    let mut scene = renderer.new_scene();
    let grid = renderer.prepare_lights(&mut scene, Vec3::ZERO);
    let at = DVec3::new(
        grid[0] as f64 + 10.5 * 25.0,
        grid[1] as f64 + 10.5 * 25.0,
        5.0,
    );
    // Distinguishable colours tell which light a cell's GPU index actually names: the
    // indices are renumbered as the lights are uploaded, in the order they are walked.
    scene.lights = vec![
        PointLight {
            position: at,
            radius: 40.0,
            color: [0.1, 0.0, 0.0], // a map lamp (housed)
            housed: true,
            over_light_map: true,
            ..Default::default()
        },
        PointLight {
            position: at,
            radius: 40.0,
            color: [0.2, 0.0, 0.0], // a vehicle spot
            direction: Vec3::Y,
            d3d_spot: Some(D3dSpot {
                range: 100.0,
                source: at,
                player: false,
            }),
            ..Default::default()
        },
        PointLight {
            position: at,
            radius: 40.0,
            color: [0.3, 0.0, 0.0], // a classic headlight stand-in
            over_light_map: true,
            ..Default::default()
        },
    ];
    let grid = renderer.prepare_lights(&mut scene, Vec3::ZERO);
    let side = grid[3] as usize;
    let cell = 10 * side + 10;
    let base = cell * LIGHT_CELL_CAP;
    assert_eq!(scene.grid_counts[cell], 3);
    let stride = std::mem::size_of::<GpuPointLight>();
    let color_at = std::mem::offset_of!(GpuPointLight, color);
    let red = |idx: usize| {
        let at = idx * stride + color_at;
        f32::from_le_bytes(scene.last_lights[at..at + 4].try_into().unwrap())
    };
    // the spot and the headlight stand-in were listed after the map lamp in the scene, but
    // the cell walks them first, in their camera-distance order
    assert_eq!(red(scene.grid_scratch[base] as usize), 0.2);
    assert_eq!(red(scene.grid_scratch[base + 1] as usize), 0.3);
    assert_eq!(red(scene.grid_scratch[base + 2] as usize), 0.1);
}

#[test]
fn full_cell_eviction_keeps_classic_road_lights_ahead_of_map_lamps() {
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
            render_scale: 1.0,
            ..Default::default()
        },
    ))
    .expect("noop renderer");
    let mut scene = renderer.new_scene();
    let grid = renderer.prepare_lights(&mut scene, Vec3::ZERO);
    let at = DVec3::new(
        grid[0] as f64 + 10.5 * 25.0,
        grid[1] as f64 + 10.5 * 25.0,
        5.0,
    );
    // Fill a vanilla cell (cap 8): first 4 classic_road_lights get f32::MAX, the next 4 get
    // normal strength. Give the 5th (index 4) the lowest intensity so a bright map lamp
    // evicts index 4 in place while indices 5..8 survive.
    scene.lights = (0..VANILLA_CELL_CAP)
        .map(|i| PointLight {
            position: at,
            radius: 40.0,
            intensity: if i == VANILLA_CELL_CAP / 2 { 0.1 } else { 1.0 },
            color: [0.2, 0.0, 0.0],
            over_light_map: true,
            ..Default::default()
        })
        .collect();
    scene.lights.push(PointLight {
        position: at,
        radius: 40.0,
        intensity: 100.0,
        color: [0.9, 0.0, 0.0],
        housed: true,
        over_light_map: true,
        ..Default::default()
    });
    let grid = renderer.prepare_lights(&mut scene, Vec3::ZERO);
    let side = grid[3] as usize;
    let cell = 10 * side + 10;
    let base = cell * LIGHT_CELL_CAP;
    assert_eq!(scene.grid_counts[cell], VANILLA_CELL_CAP as u8);
    let stride = std::mem::size_of::<GpuPointLight>();
    let color_at = std::mem::offset_of!(GpuPointLight, color);
    let red = |idx: usize| {
        let at = idx * stride + color_at;
        f32::from_le_bytes(scene.last_lights[at..at + 4].try_into().unwrap())
    };
    let reds: Vec<f32> = (0..VANILLA_CELL_CAP)
        .map(|k| red(scene.grid_scratch[base + k] as usize))
        .collect();
    assert_eq!(reds[VANILLA_CELL_CAP - 1], 0.9);
    assert!(reds[..VANILLA_CELL_CAP - 1].iter().all(|&r| r == 0.2));
}

#[test]
fn rear_lamps_leave_the_road_ahead_to_the_headlights() {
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
            render_scale: 1.0,
            ..Default::default()
        },
    ))
    .expect("noop renderer");
    let mut scene = renderer.new_scene();
    let grid = renderer.prepare_lights(&mut scene, Vec3::ZERO);
    let spot = |red: f32, y: f32| PointLight {
        position: DVec3::new(
            grid[0] as f64 + 10.5 * 25.0,
            grid[1] as f64 + 10.5 * 25.0,
            1.0,
        ),
        radius: 150.0,
        color: [red, 0.0, 0.0],
        direction: Vec3::new(0.0, y, -0.3).normalize(),
        cone: [0.9, 0.77],
        ..Default::default()
    };
    scene.lights = (0..12)
        .map(|_| spot(0.2, -1.0))
        .chain((0..2).map(|_| spot(0.9, 1.0)))
        .collect();
    let grid = renderer.prepare_lights(&mut scene, Vec3::ZERO);
    let side = grid[3] as usize;
    let stride = std::mem::size_of::<GpuPointLight>();
    let color_at = std::mem::offset_of!(GpuPointLight, color);
    let reds = |cell: usize| -> Vec<f32> {
        (0..scene.grid_counts[cell] as usize)
            .map(|k| {
                let at = scene.grid_scratch[cell * LIGHT_CELL_CAP + k] as usize * stride + color_at;
                f32::from_le_bytes(scene.last_lights[at..at + 4].try_into().unwrap())
            })
            .collect()
    };
    assert_eq!(reds(12 * side + 10), [0.9, 0.9]);
    assert_eq!(reds(8 * side + 10), [0.2; VANILLA_CELL_CAP]);
    assert!(reds(10 * side + 13).is_empty());
}

#[test]
fn a_cell_takes_the_beams_of_four_queues_at_a_junction() {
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
            render_scale: 1.0,
            ..Default::default()
        },
    ))
    .expect("noop renderer");
    let mut scene = renderer.new_scene();
    scene.vehicle_beams = true;
    let grid = renderer.prepare_lights(&mut scene, Vec3::ZERO);
    let junction = [grid[0] as f64 + 10.5 * 25.0, grid[1] as f64 + 10.5 * 25.0];
    let lamp = |car: usize, lane: usize, side: f64| PointLight {
        position: DVec3::new(
            junction[0] + lane as f64 * 3.5 + side,
            junction[1] - 5.0 - car as f64 * 6.0,
            0.7,
        ),
        radius: 75.0,
        color: [1.0; 3],
        intensity: 0.15,
        direction: Vec3::new(0.0, 1.0, -0.2).normalize(),
        cone: [0.976, 0.843],
        ..Default::default()
    };
    scene.lights = (0..12)
        .flat_map(|car| (0..2).map(move |lane| (car, lane)))
        .flat_map(|(car, lane)| [lamp(car, lane, -0.6), lamp(car, lane, 0.6)])
        .collect();
    let grid = renderer.prepare_lights(&mut scene, Vec3::ZERO);
    let side = grid[3] as usize;
    assert_eq!(scene.grid_counts[10 * side + 10], 48);
}
