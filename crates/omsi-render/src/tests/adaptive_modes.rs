use super::*;

#[test]
fn adaptive_modes_make_only_what_the_options_ask_for() {
    for (ssao, reflections) in [(false, false), (true, false), (false, true), (true, true)] {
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

                ssao,
                reflections,
                ..Default::default()
            },
        ))
        .unwrap();
        assert_eq!(renderer.reflection_pass.is_some(), reflections);
        assert_eq!(renderer.puddles.is_some(), reflections);
        assert_eq!(renderer.plain_ssao_pipeline.is_some(), ssao);
    }
}
