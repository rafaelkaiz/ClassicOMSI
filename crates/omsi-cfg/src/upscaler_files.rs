//! The vendors' DLLs temporal upscaling needs beside the game (`omsi_render::temporal`), and
//! whether this machine can use them. They are not part of the game's source: without them the
//! choice is not offered, as a setting that can only ever say "unavailable" helps nobody. On a
//! Mac the upscaler is Apple's MetalFX, which is part of the system and needs no file here. In
//! this crate because the game and the launcher, which know nothing of each other, both ask.

use std::path::{Path, PathBuf};

const DLSS: [&str; 4] = [
    "sl.interposer.dll",
    "sl.common.dll",
    "sl.dlss.dll",
    "nvngx_dlss.dll",
];
const FSR3_DX12: [&str; 2] = [
    "amd_fidelityfx_loader_dx12.dll",
    "amd_fidelityfx_upscaler_dx12.dll",
];
const FSR3_VULKAN: [&str; 2] = [
    "amd_fidelityfx_loader_vk.dll",
    "amd_fidelityfx_upscaler_vk.dll",
];
/// Our wgpu game's: AMD's loader and FSR 3 frame generation (DirectX 12).
const FRAME_GENERATION: [&str; 2] = [
    "amd_fidelityfx_loader_dx12.dll",
    "amd_fidelityfx_framegeneration_dx12.dll",
];
/// What NVIDIA DLSS frame generation needs beside DLSS's own (from the same Streamline SDK).
pub const DLSS_FRAME_GENERATION: [&str; 4] = [
    "sl.dlss_g.dll",
    "nvngx_dlssg.dll",
    "sl.reflex.dll",
    "sl.pcl.dll",
];
/// Where macOS 13 and newer have MetalFX (the folder is there, its code is in the system's cache).
const METALFX: &str = "/System/Library/Frameworks/MetalFX.framework";
/// Where macOS tells its version.
const SYSTEM_VERSION: &str = "/System/Library/CoreServices/SystemVersion.plist";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Api {
    Dx12,
    Vulkan,
}

pub fn program_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| ".".into())
}

pub fn files(upscaler: &str, api: Api) -> &'static [&'static str] {
    match (upscaler, api) {
        ("dlss", _) => &DLSS,
        ("fsr", Api::Dx12) => &FSR3_DX12,
        ("fsr", Api::Vulkan) => &FSR3_VULKAN,
        _ => &[],
    }
}

pub fn missing(dir: &Path, upscaler: &str, api: Api) -> Vec<&'static str> {
    files(upscaler, api)
        .iter()
        .copied()
        .filter(|f| !dir.join(f).is_file())
        .collect()
}

fn present(dir: &Path, upscaler: &str) -> bool {
    [Api::Dx12, Api::Vulkan]
        .into_iter()
        .any(|api| !files(upscaler, api).is_empty() && missing(dir, upscaler, api).is_empty())
}

/// The preliminary check for DLSS and its frame generation. The runtime checks
/// the selected adapter and driver when the game starts.
pub fn rtx_candidate(vendor: u32, name: &str) -> bool {
    vendor == 0x10de && name.to_ascii_uppercase().contains("RTX")
}

pub fn rtx_present() -> bool {
    static RTX: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *RTX.get_or_init(|| {
        adapters()
            .iter()
            .any(|(vendor, name)| rtx_candidate(*vendor, name))
    })
}

#[cfg(windows)]
fn adapters() -> Vec<(u32, String)> {
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1};
    let Ok(factory) = (unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for index in 0..64 {
        let Ok(adapter) = (unsafe { factory.EnumAdapters1(index) }) else {
            break;
        };
        let Ok(info) = (unsafe { adapter.GetDesc1() }) else {
            continue;
        };
        let end = info
            .Description
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(info.Description.len());
        out.push((
            info.VendorId,
            String::from_utf16_lossy(&info.Description[..end]),
        ));
    }
    out
}

#[cfg(not(windows))]
fn adapters() -> Vec<(u32, String)> {
    Vec::new()
}

/// Apple's MetalFX temporal scaler: a Mac with Apple silicon on macOS 13 or newer. A candidate,
/// until the game tries to start the scaler.
pub fn metalfx_present() -> bool {
    cfg!(all(target_os = "macos", target_arch = "aarch64")) && Path::new(METALFX).is_dir()
}

pub fn available(dir: &Path) -> Vec<&'static str> {
    offered(dir, cfg!(windows), rtx_present(), metalfx_present())
}

fn offered(dir: &Path, windows: bool, rtx: bool, metalfx: bool) -> Vec<&'static str> {
    let files = ["dlss", "fsr"]
        .into_iter()
        .filter(|u| windows && (*u != "dlss" || rtx) && present(dir, u));
    files.chain(metalfx.then_some("metalfx")).collect()
}

/// The upscalers that need no file beside the game: what a launcher that has not found the
/// game yet can still offer.
pub fn of_the_system() -> Vec<&'static str> {
    metalfx_present().then_some("metalfx").into_iter().collect()
}

const FSR_VERSIONS: &str = "fsr-versions.cfg";

fn version_in(text: &str, part: &str) -> Option<String> {
    text.lines()
        .filter_map(|l| l.split_once('='))
        .find(|(k, _)| k.trim() == part)
        .map(|(_, v)| v.trim().to_string())
        .filter(|v| {
            (1..=16).contains(&v.len())
                && v.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
        })
}

fn version_noted(text: &str, part: &str, version: &str) -> String {
    ["upscaling", "frames"]
        .into_iter()
        .filter_map(|p| {
            let v = if p == part {
                Some(version.trim().to_string())
            } else {
                version_in(text, p)
            };
            v.map(|v| format!("{p}={v}\n"))
        })
        .collect()
}

/// The version of AMD's FSR that ran last for `part` (`upscaling` or `frames`): its library
/// holds several and takes one by the graphics card, so only a run tells which.
pub fn fsr_version(part: &str) -> Option<String> {
    let path = crate::folders::user_dir()?.join(FSR_VERSIONS);
    version_in(&std::fs::read_to_string(path).ok()?, part)
}

pub const FSR_UNAVAILABLE: &str = "unavailable";

pub fn note_fsr_version(part: &str, version: &str) {
    if part == "upscaling" && version != FSR_UNAVAILABLE {
        let _ = RUNNING.set(fsr_name(Some(version.trim().to_string())));
    }
    let Some(path) = crate::folders::user_dir().map(|d| d.join(FSR_VERSIONS)) else {
        return;
    };
    let old = std::fs::read_to_string(&path).unwrap_or_default();
    let new = version_noted(&old, part, version);
    if new != old
        && let Err(e) = std::fs::write(&path, new)
    {
        log::warn!("{}: {e}", path.display());
    }
}

fn fsr_name(version: Option<String>) -> &'static str {
    use std::collections::HashMap;
    use std::sync::Mutex;
    static NAMES: Mutex<Option<HashMap<String, &'static str>>> = Mutex::new(None);
    let Some(version) = version.filter(|v| v != FSR_UNAVAILABLE) else {
        return "AMD FSR";
    };
    let mut names = NAMES.lock().unwrap_or_else(|e| e.into_inner());
    let names = names.get_or_insert_with(HashMap::new);
    if let Some(name) = names.get(&version) {
        return name;
    }
    let name: &'static str = Box::leak(format!("AMD FSR {version}").into_boxed_str());
    names.insert(version, name);
    name
}

fn fsr_label(part: &str) -> &'static str {
    match fsr_version(part).filter(|v| v != FSR_UNAVAILABLE) {
        Some(v) => fsr_name(Some(v)),
        None if part == "upscaling" => "AMD FSR 3.1 / 4.1",
        None => "AMD FSR 3.1 / 4.0",
    }
}

static RUNNING: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();

/// FSR's name with the version this game's upscaling runs, for what is drawn every frame.
pub fn fsr_running() -> &'static str {
    RUNNING.get().copied().unwrap_or("AMD FSR")
}

/// An upscaler's name as a menu shows it.
pub fn label(upscaler: &str) -> &'static str {
    match upscaler {
        "dlss" => "NVIDIA DLSS",
        "metalfx" => "Apple MetalFX (experimental)",
        _ => fsr_label("upscaling"),
    }
}

/// Whether AMD FSR 3 frame generation can run from `dir` (Windows, DirectX 12).
pub fn frame_generation_available(dir: &Path) -> bool {
    cfg!(windows) && FRAME_GENERATION.iter().all(|f| dir.join(f).is_file())
}

/// Whether NVIDIA DLSS frame generation can run from `dir`: DLSS's DLLs, frame generation's,
/// and an RTX card (Windows, DirectX 12; NVIDIA's runtime still checks for an RTX 40 or 50).
pub fn dlss_frame_generation_available(dir: &Path) -> bool {
    dlss_frame_generation_files(dir) && rtx_present()
}

fn dlss_frame_generation_files(dir: &Path) -> bool {
    cfg!(windows)
        && DLSS
            .iter()
            .chain(&DLSS_FRAME_GENERATION)
            .all(|f| dir.join(f).is_file())
}

pub fn quality_word(s: &str) -> &'static str {
    match s.trim().to_ascii_lowercase().as_str() {
        "native" => "native",
        "balanced" => "balanced",
        "performance" => "performance",
        "ultra_performance" => "ultra_performance",
        _ => "quality",
    }
}

/// The graphics interface to ask for first with DLSS or FSR 3: Vulkan where that is the choice
/// and the upscaler's DLLs for it are in `dir`, OpenGL and DirectX 11 where they are the choice
/// (neither runs there), else DirectX 12.
pub fn first_api(chosen: &str, upscaler: &str, dir: &Path) -> &'static str {
    match chosen.trim().to_ascii_lowercase().as_str() {
        "gl" | "opengl" | "gles" => return "gl",
        "angle" | "dx11" | "d3d11" => return "angle",
        _ => {}
    }
    let vulkan = missing(dir, upscaler, Api::Vulkan).is_empty();
    if vulkan
        && (chosen.trim().eq_ignore_ascii_case("vulkan")
            || !missing(dir, upscaler, Api::Dx12).is_empty())
    {
        "vulkan"
    } else {
        "dx12"
    }
}

/// The Upscaling row's help text, as the in-game menu shows it: what the temporal upscalers this
/// machine has do. A Mac's only one is Apple's own, and Metal its only graphics interface.
pub fn menu_help(offered: bool) -> &'static str {
    if !offered {
        "Off: the picture is only enlarged when Render scale is below 100%. Off and AMD FSR 1 change at once."
    } else if cfg!(target_os = "macos") {
        "Off: the picture is only enlarged when Render scale is below 100%. Off and AMD FSR 1 change at once; Apple MetalFX takes the place of the anti-aliasing and the render scale, from the next start"
    } else {
        "Off: the picture is only enlarged when Render scale is below 100%. Off and AMD FSR 1 change at once; NVIDIA DLSS or AMD FSR take the place of the anti-aliasing and the render scale, on DirectX 12 or Vulkan, from the next start"
    }
}

/// The `frame_generation` setting's word: `metalfx` (Apple MetalFX); `fsr` and `dlss2x` to
/// `dlss4x` too, the Windows words of #3763, so that a Mac build saving the settings file does
/// not turn a Windows choice into `off` (where the game cannot run one, it simply does not);
/// anything else `off`.
pub fn frame_generation_word(s: &str) -> &'static str {
    match s.trim().to_ascii_lowercase().as_str() {
        "metalfx" => "metalfx",
        "fsr" => "fsr",
        "dlss" | "dlss2x" => "dlss2x",
        "dlss3x" => "dlss3x",
        "dlss4x" => "dlss4x",
        _ => "off",
    }
}

/// macOS's major version, out of its `SystemVersion.plist`.
fn macos_major(plist: &str) -> Option<u32> {
    let version = plist
        .split("<key>ProductVersion</key>")
        .nth(1)?
        .split("<string>")
        .nth(1)?
        .split("</string>")
        .next()?;
    version.trim().split('.').next()?.parse().ok()
}

/// Apple's MetalFX frame interpolator: MetalFX on macOS 26 or newer. A candidate, as
/// `metalfx_present` is: the interpolator itself is asked when the game starts it.
pub fn metalfx_frames_present() -> bool {
    static PRESENT: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *PRESENT.get_or_init(|| {
        metalfx_present()
            && std::fs::read_to_string(SYSTEM_VERSION)
                .ok()
                .and_then(|p| macos_major(&p))
                .is_some_and(|v| v >= 26)
    })
}

/// The frame generation the wgpu game can run, as its menus offer it: `fsr` and `dlss2x`..`dlss4x`
/// from the vendors' DLLs in `dir` on Windows, `metalfx` on a Mac (part of macOS, no file).
pub fn wgpu_frame_generation_choices(dir: &Path) -> Vec<&'static str> {
    choices(
        frame_generation_available(dir),
        dlss_frame_generation_available(dir),
        metalfx_frames_present(),
    )
}

/// The frame generation this machine can run through the integrated renderer.
pub fn frame_generation_choices() -> Vec<&'static str> {
    wgpu_frame_generation_choices(&program_dir())
}

fn choices(amd: bool, nvidia: bool, metalfx: bool) -> Vec<&'static str> {
    let mut out = Vec::new();
    if amd {
        out.push("fsr");
    }
    if nvidia {
        out.extend(["dlss2x", "dlss3x", "dlss4x"]);
    }
    if metalfx {
        out.push("metalfx");
    }
    out
}

/// The frame generation choices of a menu, from `frame_generation_choices`.
pub fn frame_generation_menu(choices: &[&str]) -> Vec<(&'static str, &'static str)> {
    let mut menu = vec![("off", "Off")];
    if choices.contains(&"metalfx") {
        menu.push(("metalfx", label("metalfx")));
    }
    for (word, name) in [
        ("dlss2x", "NVIDIA DLSS 2x"),
        ("dlss3x", "NVIDIA DLSS 3x"),
        ("dlss4x", "NVIDIA DLSS 4x"),
        ("fsr", fsr_label("frames")),
    ] {
        if choices.contains(&word) {
            menu.push((word, name));
        }
    }
    menu
}

/// The Frame generation row's help text, as the in-game menu shows it.
pub fn frame_generation_help() -> &'static str {
    if cfg!(windows) {
        "AMD FSR requires DLSS or FSR upscaling; NVIDIA DLSS frame generation requires DLSS upscaling. Both require DirectX 12 and the vendor runtime; supported cards and multipliers are checked by that runtime"
    } else {
        "Shows a generated frame between every two drawn ones: smoother motion for a little more input lag. Needs Apple MetalFX upscaling and works best from 30 drawn frames a second; with V-sync the game draws half the display's rate"
    }
}

/// The upscalers that can run from the game's folder, as a menu lists them.
pub fn menu_choices() -> impl Iterator<Item = (&'static str, &'static str)> {
    available(&program_dir()).into_iter().map(|u| (u, label(u)))
}

#[cfg(test)]
mod tests {
    #[test]
    fn an_upscaler_keeps_vulkan_with_its_dlls() {
        let dir = std::env::temp_dir().join(format!("omsi-upscaling-api-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(first_api("vulkan", "fsr", &dir), "dx12");
        for f in files("fsr", Api::Vulkan) {
            std::fs::write(dir.join(f), b"").unwrap();
        }
        assert_eq!(first_api("Vulkan", "fsr", &dir), "vulkan");
        // (only the Vulkan DLLs here: DirectX 12 could not run it)
        assert_eq!(first_api("auto", "fsr", &dir), "vulkan");
        for f in files("fsr", Api::Dx12) {
            std::fs::write(dir.join(f), b"").unwrap();
        }
        assert_eq!(first_api("auto", "fsr", &dir), "dx12");
        assert_eq!(first_api("vulkan", "dlss", &dir), "dx12");
        assert_eq!(first_api("gl", "fsr", &dir), "gl");
        assert_eq!(first_api("dx11", "dlss", &dir), "angle");
        let _ = std::fs::remove_dir_all(&dir);
    }

    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("omsi-upscaler-files-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn an_upscaler_needs_all_of_its_files() {
        let dir = scratch("all");
        assert_eq!(missing(&dir, "fsr", Api::Dx12), FSR3_DX12);
        assert!(offered(&dir, true, true, false).is_empty());
        std::fs::write(dir.join(FSR3_DX12[0]), b"").unwrap();
        assert_eq!(missing(&dir, "fsr", Api::Dx12), [FSR3_DX12[1]]);
        assert!(offered(&dir, true, true, false).is_empty());
        std::fs::write(dir.join(FSR3_DX12[1]), b"").unwrap();
        assert!(missing(&dir, "fsr", Api::Dx12).is_empty());
        assert_eq!(missing(&dir, "fsr", Api::Vulkan), FSR3_VULKAN);
        assert_eq!(offered(&dir, true, true, false), ["fsr"]);
        assert!(offered(&dir, false, true, false).is_empty(), "Windows only");
        assert_eq!(missing(&dir, "dlss", Api::Vulkan), DLSS);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn fsr3_on_vulkan_alone() {
        let dir = scratch("vk");
        for f in FSR3_VULKAN {
            std::fs::write(dir.join(f), b"").unwrap();
        }
        assert_eq!(offered(&dir, true, true, false), ["fsr"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn fsr_is_named_by_the_version_that_ran() {
        let one = version_noted("", "upscaling", "4.1.2");
        let both = version_noted(&one, "frames", "4.0.2");
        assert_eq!(both, "upscaling=4.1.2\nframes=4.0.2\n");
        assert_eq!(
            version_noted(&both, "upscaling", "3.1.5"),
            "upscaling=3.1.5\nframes=4.0.2\n"
        );
        assert_eq!(version_in(&both, "frames").as_deref(), Some("4.0.2"));
        assert_eq!(version_in("upscaling=<b>", "upscaling"), None);
        assert_eq!(version_in("", "upscaling"), None);
        assert_eq!(fsr_name(version_in(&both, "upscaling")), "AMD FSR 4.1.2");
        let off = version_noted(&both, "frames", FSR_UNAVAILABLE);
        assert_eq!(fsr_name(version_in(&off, "frames")), "AMD FSR");
        assert_eq!(version_in(&off, "upscaling").as_deref(), Some("4.1.2"));
    }

    #[test]
    fn retired_upscaler_dlls_do_not_expose_unsupported_choices() {
        let dir = scratch("retired");
        for file in ["libxess.dll", "libxess_fg.dll", "libxell.dll"] {
            std::fs::write(dir.join(file), b"").unwrap();
        }
        assert!(offered(&dir, true, true, false).is_empty());
        assert_eq!(frame_generation_word("xess"), "off");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn dlss_is_offered_with_its_runtime_on_windows() {
        let dir = scratch("rtx");
        for f in DLSS.iter().chain(&FSR3_DX12) {
            std::fs::write(dir.join(f), b"").unwrap();
        }
        assert_eq!(offered(&dir, true, true, false), ["dlss", "fsr"]);
        assert_eq!(
            offered(&dir, true, false, false),
            ["fsr"],
            "no RTX card, no DLSS"
        );
        assert!(offered(&dir, false, true, false).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// MetalFX is part of macOS: it is offered without a file beside the game, and never on
    /// another system, whatever lies in the folder.
    #[test]
    fn metalfx_needs_no_files_and_only_a_mac_has_it() {
        let dir = scratch("metalfx");
        assert_eq!(offered(&dir, false, true, true), ["metalfx"]);
        assert!(offered(&dir, false, true, false).is_empty());
        for f in DLSS.iter().chain(&FSR3_DX12) {
            std::fs::write(dir.join(f), b"").unwrap();
        }
        assert_eq!(offered(&dir, true, true, false), ["dlss", "fsr"]);
        assert_eq!(
            offered(&dir, false, true, true),
            ["metalfx"],
            "the DLLs are of no use on a Mac"
        );
        assert!(files("metalfx", Api::Dx12).is_empty() && files("metalfx", Api::Vulkan).is_empty());
        assert_eq!(
            metalfx_present(),
            cfg!(all(target_os = "macos", target_arch = "aarch64")) && Path::new(METALFX).is_dir()
        );
        assert_eq!(
            (label("dlss"), fsr_name(None), label("metalfx")),
            ("NVIDIA DLSS", "AMD FSR", "Apple MetalFX (experimental)")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn dlss_frame_generation_needs_its_files() {
        let dir = scratch("dlssg");
        for f in DLSS {
            std::fs::write(dir.join(f), b"").unwrap();
        }
        assert!(!dlss_frame_generation_files(&dir), "DLSS alone");
        for f in DLSS_FRAME_GENERATION {
            std::fs::write(dir.join(f), b"").unwrap();
        }
        assert_eq!(dlss_frame_generation_files(&dir), cfg!(windows));
        assert!(!frame_generation_available(&dir), "no AMD DLL");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rtx_name_is_not_enough_without_nvidias_vendor() {
        assert!(rtx_candidate(0x10de, "NVIDIA GeForce RTX 4060"));
        assert!(rtx_candidate(0x10de, "NVIDIA GeForce RTX 2080 Ti"));
        assert!(rtx_candidate(0x10de, "NVIDIA RTX A4000"));
        assert!(!rtx_candidate(0x10de, "NVIDIA GeForce GTX 1080"));
        assert!(!rtx_candidate(0x10de, "NVIDIA"));
        assert!(!rtx_candidate(0x1002, "NVIDIA GeForce RTX 4060"));
        assert!(!rtx_candidate(0x8086, "Intel Arc A770"));
        assert!(!rtx_candidate(0, "Microsoft Basic Render Driver"));
    }

    #[test]
    fn frame_generation_words_and_choices() {
        assert_eq!(frame_generation_word(" MetalFX "), "metalfx");
        for word in ["off", "", "on", "dlss8x", "fsr3"] {
            assert_eq!(frame_generation_word(word), "off");
        }
        // (the Windows words of #3763 are kept, not turned into `off` by a Mac build)
        assert_eq!(
            [
                frame_generation_word("FSR"),
                frame_generation_word("dlss"),
                frame_generation_word("dlss4x")
            ],
            ["fsr", "dlss2x", "dlss4x"]
        );
        assert_eq!(
            choices(true, true, false),
            ["fsr", "dlss2x", "dlss3x", "dlss4x"]
        );
        assert_eq!(choices(false, false, true), ["metalfx"]);
        assert!(choices(false, false, false).is_empty());
        assert_eq!(frame_generation_menu(&[]), [("off", "Off")]);
        assert_eq!(frame_generation_menu(&["fsr"]).len(), 2);
        assert_eq!(
            frame_generation_menu(&["metalfx"]),
            [("off", "Off"), ("metalfx", "Apple MetalFX (experimental)")]
        );
        // (never where MetalFX itself is not: Windows, Linux, a Mac with an Intel chip)
        assert!(!metalfx_frames_present() || metalfx_present());
        let none = std::path::Path::new("");
        assert_eq!(
            wgpu_frame_generation_choices(none).contains(&"metalfx"),
            metalfx_frames_present()
        );
        assert_eq!(frame_generation_word("xess"), "off");
        assert!(
            !frame_generation_menu(&["xess"])
                .iter()
                .any(|(word, _)| *word == "xess")
        );
    }

    #[test]
    fn frame_generation_needs_macos_26() {
        let plist = |v: &str| {
            format!(
                "<dict>\n\t<key>ProductName</key>\n\t<string>macOS</string>\n\t<key>ProductVersion</key>\n\t<string>{v}</string>\n</dict>"
            )
        };
        assert_eq!(macos_major(&plist("15.6.1")), Some(15));
        assert_eq!(macos_major(&plist("26.0")), Some(26));
        assert_eq!(macos_major(&plist("27.2.1")), Some(27));
        assert_eq!(macos_major("<dict/>"), None);
        assert_eq!(macos_major(&plist("")), None);
    }
}
