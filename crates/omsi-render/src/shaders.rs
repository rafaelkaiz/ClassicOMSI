//! The WGSL sources that are too long for one file, kept as parts in `shaders/<module>/` and
//! put back together at compile time, byte for byte: `SCENE` is what was `shader.wgsl`
//! (comments elsewhere still call it so).
//!
//! The parts are plain cuts between top-level items, joined with nothing in between, so the
//! GPU receives exactly the text it would from a single file. That matters: Apple's Metal
//! compiler (M4) is at its limit with the scene module, and any change to the text it gets,
//! however harmless it looks, has to be tried there. The tests below hold the assembled text
//! to a recorded size and hash; a deliberate edit of a part updates them.

mod sources;

pub(crate) use sources::*;

/// The scene module's own part: the shading, the shadow passes, the rain on the glass
/// (`shader.wgsl`). Joined with the shared parts in `scene_shader_text`.
pub(crate) const SCENE: &str = concat!(
    include_str!("shaders/scene/01_camera.wgsl"),
    include_str!("shaders/scene/02_bindings.wgsl"),
    include_str!("shaders/scene/03_vertex.wgsl"),
    include_str!("shaders/scene/04_shadow_passes.wgsl"),
    include_str!("shaders/scene/05_sun_shadow.wgsl"),
    include_str!("shaders/scene/06_lights.wgsl"),
    include_str!("shaders/scene/07_patterns_weather.wgsl"),
    include_str!("shaders/scene/08_rain_glass.wgsl"),
    include_str!("shaders/scene/09_vanilla.wgsl"),
    include_str!("shaders/scene/10_pbr.wgsl"),
    include_str!("shaders/scene/12_puddle_vehicle.wgsl"),
    include_str!("shaders/scene/13_window_reflections.wgsl"),
);

const SCENE_PARTS: [&str; 12] = [
    "shaders/scene/01_camera.wgsl",
    "shaders/scene/02_bindings.wgsl",
    "shaders/scene/03_vertex.wgsl",
    "shaders/scene/04_shadow_passes.wgsl",
    "shaders/scene/05_sun_shadow.wgsl",
    "shaders/scene/06_lights.wgsl",
    "shaders/scene/07_patterns_weather.wgsl",
    "shaders/scene/08_rain_glass.wgsl",
    "shaders/scene/09_vanilla.wgsl",
    "shaders/scene/10_pbr.wgsl",
    "shaders/scene/12_puddle_vehicle.wgsl",
    "shaders/scene/13_window_reflections.wgsl",
];

/// A WGSL file as the renderer takes it: the copy compiled in, or with `OMSI_SHADER_HOT`
/// the file as it is now in that folder (`1`: the `src` the game was built from; `path`
/// from there),
/// read once a process, so that a shader can be tried without a rebuild.
pub(crate) fn hot_wgsl(compiled: &'static str, path: &str) -> &'static str {
    hot_concat(compiled, &[path])
}

/// [`hot_wgsl`] of a module joined from parts (`SCENE`).
pub(crate) fn hot_concat(compiled: &'static str, parts: &[&str]) -> &'static str {
    use std::collections::HashMap;
    use std::sync::Mutex;
    static READ: Mutex<Option<HashMap<String, &'static str>>> = Mutex::new(None);
    let Some(dir) = omsi_cfg::flags::OMSI_SHADER_HOT.var() else {
        return compiled;
    };
    let key = parts.join("|");
    let mut read = READ.lock().unwrap_or_else(|e| e.into_inner());
    let read = read.get_or_insert_with(HashMap::new);
    if let Some(text) = read.get(&key) {
        return text;
    }
    let root = match dir {
        "1" => std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        _ => std::path::PathBuf::from(dir),
    };
    let mut text = String::new();
    for part in parts {
        match std::fs::read_to_string(root.join(part)) {
            Ok(t) => text.push_str(&t),
            Err(e) => {
                log::warn!("OMSI_SHADER_HOT: {part}: {e}; the compiled copy is used");
                return compiled;
            }
        }
    }
    let text: &'static str = Box::leak(text.into_boxed_str());
    read.insert(key, text);
    text
}

/// The scene module's part as the renderer takes it (see [`hot_concat`]).
/// `colour.wgsl`; on OpenGL the picture's target encodes and blends by itself.
pub(crate) fn colour_part(gl: bool) -> String {
    let source = hot_wgsl(include_str!("colour.wgsl"), "colour.wgsl");
    if gl {
        source.replace(
            "const ENCODED_PICTURE: bool = true;",
            "const ENCODED_PICTURE: bool = false;",
        )
    } else {
        source.to_string()
    }
}

pub(crate) fn scene_part() -> &'static str {
    hot_concat(SCENE, &SCENE_PARTS)
}

/// FSR 1's passes for a picture of `format`: on an sRGB one they take its texels to gamma
/// and back (`SRGB_TARGET` in `fsr1.wgsl`), on another they read its values as they are.
/// With `raw_input` (`fsr1_raw_input`) they read an sRGB scene's stored values as they are.
pub(crate) fn fsr1_source_for(format: wgpu::TextureFormat, raw_input: bool) -> String {
    let source = hot_wgsl(include_str!("fsr1.wgsl"), "fsr1.wgsl");
    let source = if format.is_srgb() {
        source.to_string()
    } else {
        source.replace(
            "const SRGB_TARGET: bool = true;",
            "const SRGB_TARGET: bool = false;",
        )
    };
    if raw_input && format.is_srgb() {
        source.replace(
            "const RAW_INPUT: bool = false;",
            "const RAW_INPUT: bool = true;",
        )
    } else {
        source
    }
}

/// OMSI_FSR_RAW_INPUT on a device that can read a texture through a view of another format
/// (not OpenGL): FSR 1 reads the scene's sRGB values without decoding them.
pub(crate) fn fsr1_raw_input(format: wgpu::TextureFormat) -> bool {
    format.is_srgb() && !crate::gl_backend() && omsi_cfg::flags::OMSI_FSR_RAW_INPUT.is_set()
}

#[cfg(test)]
mod tests {
    #[test]
    fn classic_encoded_diffuse_elides_roundtrip_within_subpixel_precision() {
        fn encode(c: f32) -> f32 {
            let c = c.max(0.0);
            if c <= 0.0031308 {
                c * 12.92
            } else {
                1.055 * c.powf(1.0 / 2.4) - 0.055
            }
        }
        fn decode(c: f32) -> f32 {
            let c = c.max(0.0);
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        }
        for i in 0..=16384 {
            let diffuse = i as f32 / 4096.0 - 0.5;
            for specular in [0.0, 0.001, 0.02, 0.1, 0.5, 1.0] {
                let previous = decode((encode(decode(diffuse)) + specular).min(1.0));
                let current = decode((diffuse.max(0.0) + specular).min(1.0));
                assert!((previous - current).abs() < 0.000002);
            }
        }
    }

    #[test]
    fn fsr1_shader_parses_and_validates() {
        // No GPU or OMSI installation required. Run even though FSR is off by default.
        // Both variants: an sRGB window (gamma 2.0 in and out) and one that is not.
        for format in [
            wgpu::TextureFormat::Bgra8UnormSrgb,
            wgpu::TextureFormat::Rgba8Unorm,
        ] {
            let source = super::fsr1_source_for(format, false);
            assert_eq!(
                source.contains("const SRGB_TARGET: bool = true;"),
                format.is_srgb(),
                "{format:?}"
            );
            let module = naga::front::wgsl::parse_str(&source).expect("FSR1 WGSL must parse");
            naga::valid::Validator::new(
                naga::valid::ValidationFlags::all(),
                naga::valid::Capabilities::all(),
            )
            .validate(&module)
            .expect("FSR1 WGSL must validate");
        }
    }

    /// FNV-1a, 64 bits: enough to tell one text from another, and no dependency for it.
    fn fnv1a(text: &str) -> u64 {
        text.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
            (h ^ b as u64).wrapping_mul(0x0100_0000_01b3)
        })
    }

    /// The hot-reload part list and the compiled constant must assemble to the very same
    /// text: a part left out of either list would compile one shader and hot-load another.
    #[test]
    fn scene_parts_rebuild_the_checksummed_module() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let from_parts: String = super::SCENE_PARTS
            .iter()
            .map(|part| {
                std::fs::read_to_string(root.join(part))
                    .unwrap_or_else(|e| panic!("read {part}: {e}"))
            })
            .collect();
        assert_eq!(
            from_parts.replace("\r\n", "\n"),
            super::SCENE.replace("\r\n", "\n"),
            "the part list must assemble SCENE"
        );
    }

    #[test]
    fn no_scene_struct_holds_a_two_row_matrix_hlsl_would_lose() {
        let source = super::scene_shader_dx12(crate::ArrayPath::Storage);
        let module = naga::front::wgsl::parse_str(&source).expect("scene WGSL must parse");
        for (_, ty) in module.types.iter() {
            let naga::TypeInner::Struct { members, .. } = &ty.inner else {
                continue;
            };
            for member in members {
                assert!(
                    !matches!(
                        module.types[member.ty].inner,
                        naga::TypeInner::Matrix {
                            rows: naga::VectorSize::Bi,
                            ..
                        }
                    ),
                    "{:?}.{:?}",
                    ty.name,
                    member.name
                );
            }
        }
    }

    /// The assembled module is the text it was when this hash was taken: an edit nobody meant
    /// shows here, a deliberate one updates it. (With Unix line ends: a Windows checkout may
    /// turn the parts' into CRLF.)
    #[test]
    fn the_assembled_scene_shader_is_the_recorded_one() {
        let scene = super::SCENE.replace("\r\n", "\n");
        assert_eq!((scene.len(), fnv1a(&scene)), (193718, 10545811808501055732));
    }
}
