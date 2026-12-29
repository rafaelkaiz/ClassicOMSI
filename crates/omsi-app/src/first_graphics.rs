pub(crate) fn choose(app: &mut crate::App) -> Option<&'static str> {
    let path = crate::settings::Settings::path()?;
    if !omsi_launcher_lib::first_start(path.parent()?) || omsi_cfg::flags::OMSI_GRAPHICS.is_set() {
        return None;
    }
    let (preset, info) = recommended(app.gfx.instance.as_ref()?)?;
    let (_, values) = omsi_launcher_lib::graphics_presets()
        .into_iter()
        .find(|(n, _)| *n == preset)?;
    let mut v = omsi_launcher_lib::get_settings().ok()?;
    merge(&mut v, &values);
    omsi_launcher_lib::save_settings(&v).ok()?;
    take(app, crate::settings::Settings::load());
    log::info!(
        "first start: graphics preset {preset} for {} ({:?})",
        info.name,
        info.device_type
    );
    Some(preset)
}

pub(crate) fn print_recommended() {
    let found = recommended(&crate::startup::graphics_instance());
    let (preset, adapter) = found.map_or(("Medium", String::new()), |(p, i)| (p, i.name));
    println!(
        "{}",
        serde_json::json!({ "preset": preset, "adapter": adapter })
    );
}

fn recommended(instance: &wgpu::Instance) -> Option<(&'static str, wgpu::AdapterInfo)> {
    let adapters = pollster::block_on(instance.enumerate_adapters(wgpu::Backends::all()));
    let best = adapters
        .iter()
        .min_by_key(|a| rank(a.get_info().device_type))?;
    let info = best.get_info();
    let preset = pick(
        info.device_type,
        omsi_render::card_vram_mb(best),
        &info.name,
    );
    Some((preset, info))
}

fn merge(v: &mut serde_json::Value, preset: &serde_json::Value) {
    if let (Some(dst), Some(src)) = (v.as_object_mut(), preset.as_object()) {
        for (k, x) in src {
            dst.insert(k.clone(), x.clone());
        }
    }
}

fn take(app: &mut crate::App, settings: crate::settings::Settings) {
    app.settings = settings;
    app.args.session_settings = crate::startup::SessionSettings::for_session(&app.settings);
    app.session.sky.look = app.args.session_settings;
    app.session.spray.graphics = app.args.session_settings.graphics();
}

fn rank(t: wgpu::DeviceType) -> u8 {
    match t {
        wgpu::DeviceType::DiscreteGpu => 0,
        wgpu::DeviceType::IntegratedGpu => 1,
        wgpu::DeviceType::VirtualGpu | wgpu::DeviceType::Other => 2,
        wgpu::DeviceType::Cpu => 3,
    }
}

fn pick(kind: wgpu::DeviceType, vram_mb: Option<u64>, name: &str) -> &'static str {
    let name = name.to_ascii_lowercase();
    match kind {
        wgpu::DeviceType::Cpu | wgpu::DeviceType::VirtualGpu => "Low",
        _ if name.contains("apple") => "High",
        _ if name.contains("intel") && (name.contains("hd graphics") || name.contains("uhd")) => {
            "Low"
        }
        wgpu::DeviceType::IntegratedGpu => "Medium",
        _ => match vram_mb {
            Some(m) if m >= 10_000 => "Extra",
            Some(m) if m >= 6_000 => "High",
            Some(m) if m < 3_000 => "Low",
            _ => "Medium",
        },
    }
}

#[cfg(test)]
#[path = "first_graphics_tests.rs"]
mod tests;
