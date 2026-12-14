//! The window, the on-screen controls and the system's file browser, in one place.

use winit::event_loop::ActiveEventLoop;

/// End the session, and with it the program.
pub(crate) fn exit(event_loop: &ActiveEventLoop) {
    event_loop.exit();
}

/// The on-screen controls: `OMSI_TOUCH=1` shows them
/// (driven by `touch` commands of `OMSI_INPUT`, or the mouse as a finger).
pub(crate) fn touch_controls() -> bool {
    omsi_cfg::flags::OMSI_TOUCH.is_set()
}

pub(crate) fn text_input(window: Option<&winit::window::Window>, on: bool) {
    if let Some(w) = window {
        w.set_ime_allowed(on);
    }
    #[cfg(test)]
    TEXT_INPUT_ON.with(|t| t.set(on));
}

#[cfg(test)]
thread_local! {
    pub(crate) static TEXT_INPUT_ON: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Show a saved file in the system's file browser, selected (Finder, Explorer; the folder
/// on Linux).
pub(crate) fn reveal(path: &std::path::Path) {
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open")
        .arg("-R")
        .arg(path)
        .spawn();
    #[cfg(target_os = "windows")]
    let _ = std::process::Command::new("explorer")
        .arg(format!("/select,{}", path.display()))
        .spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let _ = std::process::Command::new("xdg-open")
        .arg(path.parent().unwrap_or(path))
        .spawn();
}
