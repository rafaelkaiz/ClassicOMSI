//! OMSI 2's warning window (`WN_PedCrash`): a text over the paused game that stays until the
//! driver closes it.

use super::*;
use glam::Vec2;
use omsi_ui::{Color, Rect, Weight, kit::ButtonKind, paint::Align, theme::*};

pub(crate) const PEDESTRIAN_TITLE: &str = "Pedestrian knocked down!";
pub(crate) const PEDESTRIAN_TEXT: &str = "You knocked down a pedestrian at more than 5 km/h, who was seriously hurt. This goes on your personnel file.";

/// What the window shows and what the game was doing when it opened.
pub(crate) struct Warning {
    pub title: &'static str,
    pub text: &'static str,
    pub paused_before: bool,
    pub fresh: bool,
}

impl App {
    pub(crate) fn has_blocking_window(&self) -> bool {
        self.shell.warning.is_some() || self.has_process_permission_prompt()
    }

    /// Opens the window and stops the game under it (a network game runs on).
    pub(crate) fn open_warning(&mut self, title: &'static str, text: &'static str) {
        if self.shell.warning.is_some() {
            return;
        }
        self.shell.warning = Some(Warning {
            title,
            text,
            paused_before: self.paused,
            fresh: true,
        });
        if self.net.lan.is_none() {
            self.paused = true;
        }
    }

    pub(crate) fn close_warning(&mut self) {
        if let Some(w) = self.shell.warning.take() {
            self.paused = w.paused_before;
            self.shell.clear();
            self.sync_mouse_grab();
        }
    }

    /// Draws the window while it is open. True: nothing else of the shell is drawn.
    pub(crate) fn frame_warning(&mut self, dt: f32) -> bool {
        let Some(warning) = self.shell.warning.as_mut() else {
            return false;
        };
        let (title, text) = (warning.title, warning.text);
        let fresh = std::mem::take(&mut warning.fresh);
        let Some(surface) = self.gfx.surface.as_ref() else {
            return false;
        };
        let (w, h) = (surface.config.width as f32, surface.config.height as f32);
        if fresh {
            self.shell.ui.discard_input();
            self.shell.ui.dismiss_popups();
            self.shell.ui.input.down = false;
            self.shell.ui.active = None;
            self.release_vehicle_keys();
            self.input.keys.clear();
            self.input.mouse_look = false;
            self.input.mmb_held = false;
            self.sync_look_hold();
            self.sync_mouse_grab();
            if let Some(window) = &self.window {
                window.set_cursor_visible(true);
            }
        }
        let dpi = self
            .window
            .as_ref()
            .map(|w| w.scale_factor() as f32)
            .unwrap_or(1.0);
        let scale = dpi
            * crate::ui::size_factor(
                h,
                dpi,
                self.settings.ui_scale,
                self.settings.ui_scale_window,
            );
        self.shell.begin(w, h, scale, dt);
        self.shell.opaque = false;
        let closed = draw(&mut self.shell.ui, title, text);
        self.shell.finish();
        if closed {
            self.close_warning();
        }
        true
    }
}

/// True once the button was pressed.
pub(crate) fn draw(ui: &mut omsi_ui::kit::Ui, title: &str, text: &str) -> bool {
    let screen = Rect::new(0.0, 0.0, ui.size.x, ui.size.y);
    ui.solid(screen);
    ui.p().rect(screen, Color([0.0, 0.0, 0.0, 0.65]));
    let w = (ui.size.x - 24.0).clamp(240.0, 520.0);
    let body = ui.paragraph_height(&omsi_ui::tr(text), w - 40.0, 15.0, Weight::Regular);
    let h = (body + 150.0).min(ui.size.y - 24.0);
    let r = Rect::new((ui.size.x - w) * 0.5, (ui.size.y - h) * 0.5, w, h);
    ui.panel(r);
    ui.text(
        title,
        Vec2::new(r.x + 20.0, r.y + 34.0),
        20.0,
        Weight::Bold,
        th().text,
        Align::Left,
    );
    ui.paragraph(
        text,
        Vec2::new(r.x + 20.0, r.y + 58.0),
        r.w - 40.0,
        15.0,
        Weight::Regular,
        th().text,
    );
    ui.button(
        "warning-ok",
        Rect::new(r.x + r.w - 140.0, r.y + r.h - 56.0, 120.0, 36.0),
        "OK",
        None,
        ButtonKind::Primary,
    )
}
