//! The window's picture, blurred, behind the cards of a glass theme.

use glam::Vec2;
use omsi_ui::gpu::Gpu;
use omsi_ui::theme::Glass;

/// The picture of the window behind the cards, blurred: the cards of a glass theme show it
/// under their fill instead of the sharp picture.
pub struct GlassBehind {
    pub view: wgpu::TextureView,
    /// The size of the picture and of the window (physical pixels).
    pub size: (u32, u32),
    pub window: (f32, f32),
    /// Counts the textures made anew, and the pictures taken.
    pub generation: u64,
    pub serial: u64,
    pub glass: Glass,
}

/// The picture among a card's textures, the part of it under the card, and the glass.
pub(crate) type Behind = (usize, [f32; 4], Glass);

#[derive(Default)]
pub(crate) struct GlassState {
    pub(crate) picture: Option<GlassBehind>,
    /// The picture among the textures of the cards: its generation and its number.
    tex: Option<(u64, usize)>,
    /// The picture the cards were last drawn over.
    drawn: Option<u64>,
}

impl GlassState {
    /// The picture's texture for this frame and the window's size, and whether the cards are
    /// to be drawn anew (another picture, or none any more).
    pub(crate) fn frame(
        &mut self,
        gpu: &mut Gpu,
        device: &wgpu::Device,
    ) -> (Option<(usize, (f32, f32), Glass)>, bool) {
        let behind = self.picture.as_ref().map(|g| {
            let id = match self.tex {
                Some((made, id)) if made == g.generation => id,
                Some((_, id)) => {
                    gpu.set_view(device, id, &g.view, g.size);
                    id
                }
                None => gpu.add_view(device, &g.view, g.size),
            };
            self.tex = Some((g.generation, id));
            (id, g.window, g.glass)
        });
        let serial = self.picture.as_ref().map(|g| g.serial);
        let anew = serial != self.drawn;
        self.drawn = serial;
        (behind, anew)
    }
}

/// The part of the picture under a card at `origin`, `w` by `h` (physical pixels).
pub(crate) fn under(
    behind: Option<(usize, (f32, f32), Glass)>,
    origin: Vec2,
    w: f32,
    h: f32,
) -> Option<Behind> {
    let (id, (ww, wh), glass) = behind?;
    let (x, y) = (origin.x / ww, origin.y / wh);
    Some((id, [x, y, x + w / ww, y + h / wh], glass))
}
