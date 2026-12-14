use ab_glyph::{Font, FontRef, FontVec, GlyphId, PxScaleFont, ScaleFont, point};
use image::{Rgba, RgbaImage};
use std::time::Duration;

use super::{GraphicsBackend, LoadingVisualState};

const INTER: &[u8] = include_bytes!("../../../assets/fonts/InterVariable.ttf");
const WORDMARK: &[u8] = include_bytes!("../../../assets/loading/wordmark.png");
const INK: [u8; 3] = [245, 245, 245];
const MUTED: [u8; 3] = [167, 169, 174];
const ACCENT: [u8; 3] = [61, 187, 99];
const FOOT: [u8; 3] = [132, 139, 149];
const TRACK: [u8; 3] = [62, 64, 68];
const CENTRE: [f32; 3] = [44.0, 46.0, 49.0];
const EDGE: [f32; 3] = [22.0, 23.0, 25.0];
/// One turn of the loading ring.
const TURN: Duration = Duration::from_millis(1100);

pub struct Canvas {
    image: RgbaImage,
    backdrop: RgbaImage,
    backdrop_fullscreen: Option<bool>,
    font: FontRef<'static>,
    wordmark: RgbaImage,
    tips: crate::tips::Tips,
    phase_labels: std::collections::HashMap<&'static str, String>,
    backend_labels: [String; 6],
}

impl Canvas {
    pub fn new() -> Self {
        Self::with_tip_translator(str::to_owned)
    }

    pub fn with_tip_translator(translate: fn(&str) -> String) -> Self {
        Self {
            image: RgbaImage::new(1, 1),
            backdrop: RgbaImage::new(1, 1),
            backdrop_fullscreen: None,
            font: FontRef::try_from_slice(INTER).expect("embedded ClassicOMSI font"),
            wordmark: image::load_from_memory(WORDMARK)
                .expect("embedded ClassicOMSI wordmark")
                .into_rgba8(),
            tips: crate::tips::Tips::new(translate),
            phase_labels: [
                "Initializing engine",
                "Compiling shaders",
                "Map loading",
                "Preparing the session",
                "Graphics",
                "Multiplayer",
            ]
            .into_iter()
            .map(|key| (key, translate(key).to_uppercase()))
            .collect(),
            backend_labels: [
                "Vulkan",
                "DirectX 12",
                "Metal",
                "OpenGL",
                "",
                "Detecting graphics adapters",
            ]
            .map(|api| {
                if api.is_empty() {
                    return translate("Graphics").to_uppercase();
                }
                let api = if api == "Detecting graphics adapters" {
                    translate(api)
                } else {
                    api.into()
                };
                format!("{} · {api}", translate("Graphics")).to_uppercase()
            }),
        }
    }

    pub fn save(&self, path: &std::path::Path) -> image::ImageResult<()> {
        self.image.save(path)
    }

    pub fn draw(
        &mut self,
        width: u32,
        height: u32,
        fullscreen: bool,
        visual: &LoadingVisualState,
        elapsed: Duration,
    ) -> &RgbaImage {
        // Keep a native-resolution UI up to 4K independently of the game's render scale.
        let scale = (3840.0 / width as f32).min(2160.0 / height as f32).min(1.0);
        let width = ((width as f32 * scale).round() as u32).max(1);
        let height = ((height as f32 * scale).round() as u32).max(1);
        if self.image.dimensions() != (width, height) {
            self.image = RgbaImage::new(width, height);
            self.backdrop = RgbaImage::new(width, height);
            self.backdrop_fullscreen = None;
        }

        let (w, h) = (width as f32, height as f32);
        // Full-screen coordinates from V3. Limit the unit on ultrawide displays
        // so the wordmark and footer still have vertical room.
        let unit = (w / 100.0).min(h / 55.0);
        if self.backdrop_fullscreen != Some(fullscreen) {
            for (x, y, pixel) in self.backdrop.enumerate_pixels_mut() {
                *pixel = Rgba(backdrop(x, y, w, h));
            }
            let hero_width = if fullscreen {
                (w * 0.47).min(h * 0.55)
            } else {
                (w * 0.47).min(h * 0.93)
            };
            let tagline = "O P E N - S O U R C E   B U S   S I M U L A T O R";
            let hero_height =
                hero_width * self.wordmark.height() as f32 / self.wordmark.width().max(1) as f32;
            let tagline_size = 1.08 * unit;
            let hero_top = h * 0.44 - (hero_height + 2.1 * unit + tagline_size) * 0.5;
            image_at(
                &mut self.backdrop,
                &self.wordmark,
                (w - hero_width) * 0.5,
                hero_top,
                hero_width,
                hero_height,
            );
            let tagline_width = text_width(&self.font, tagline, tagline_size);
            draw_text(
                &mut self.backdrop,
                &self.font,
                tagline,
                (w - tagline_width) * 0.5,
                hero_top + hero_height + 2.1 * unit + tagline_size,
                tagline_width + 1.0,
                tagline_size,
                MUTED,
            );
            self.backdrop_fullscreen = Some(fullscreen);
        }
        self.image.as_mut().copy_from_slice(self.backdrop.as_raw());

        let left = w * 0.05;
        let row_width = w * 0.90;
        let right = left + row_width;
        let footer_y = h * if fullscreen { 0.93 } else { 0.94 };
        let footer_size = 0.91 * unit;
        let track_height = (0.45 * unit).max(2.0);
        let bar_y = footer_y - footer_size - 1.2 * unit - track_height;
        let row_height = 5.8 * unit;
        let row_y = bar_y - 1.6 * unit - row_height;
        let spinner_size = 4.4 * unit;
        loading_ring(
            &mut self.image,
            left,
            row_y + (row_height - spinner_size) * 0.5,
            spinner_size,
            elapsed,
        );
        let tip_size = (1.08 * unit).max(11.0);
        let (tips, opacity) = self
            .tips
            .layout(elapsed, (width, height), row_width, |text| {
                text_width(&self.font, text, tip_size)
            });
        let line_height = tip_size * 1.4;
        let top = row_y - 2.3 * unit - (tips.len().saturating_sub(1) as f32 * line_height);
        for (line, text) in tips.iter().enumerate() {
            draw_text_faded(
                &mut self.image,
                &self.font,
                text,
                left,
                top + line as f32 * line_height,
                row_width,
                tip_size,
                MUTED,
                opacity,
            );
        }
        let text_x = left + spinner_size + 1.35 * unit;
        let label = visual.progress.label();
        let label_size = 2.15 * unit;
        let label_width = text_width(&self.font, &label, label_size);
        let text_area = (right - text_x - label_width - 1.35 * unit).max(0.0);
        draw_text(
            &mut self.image,
            &self.font,
            &visual.status,
            text_x,
            row_y + 2.50 * unit,
            text_area,
            1.55 * unit,
            INK,
        );
        draw_text(
            &mut self.image,
            &self.font,
            &visual.detail,
            text_x,
            row_y + 4.40 * unit,
            text_area,
            1.02 * unit,
            MUTED,
        );
        draw_text(
            &mut self.image,
            &self.font,
            &label,
            right - label_width,
            row_y + 3.68 * unit,
            label_width + 1.0,
            label_size,
            INK,
        );
        capsule(&mut self.image, left, bar_y, row_width, track_height, TRACK);
        let (offset, extent) = visual.progress.bar(elapsed);
        if extent > 0.0 {
            capsule(
                &mut self.image,
                left + row_width * offset,
                bar_y,
                row_width * extent,
                track_height,
                ACCENT,
            );
        }
        let backend = &self.backend_labels[match visual.backend {
            Some(GraphicsBackend::Vulkan) => 0,
            Some(GraphicsBackend::Dx12) => 1,
            Some(GraphicsBackend::Metal) => 2,
            Some(GraphicsBackend::Gl) => 3,
            Some(_) => 4,
            None => 5,
        }];
        draw_text(
            &mut self.image,
            &self.font,
            backend,
            left,
            footer_y,
            row_width * 0.5,
            footer_size,
            FOOT,
        );
        let phase = &self.phase_labels[visual.phase.caption()];
        let phase_width = text_width(&self.font, phase, footer_size);
        draw_text(
            &mut self.image,
            &self.font,
            phase,
            right - phase_width,
            footer_y,
            phase_width + 1.0,
            footer_size,
            FOOT,
        );
        &self.image
    }
}

fn image_at(
    output: &mut RgbaImage,
    source: &RgbaImage,
    left: f32,
    top: f32,
    width: f32,
    height: f32,
) {
    let (left, top) = (left.max(0.0).round() as u32, top.max(0.0).round() as u32);
    let width = width.round().max(1.0) as u32;
    let height = height.round().max(1.0) as u32;
    let sample_axis = |pixel: u32, out: u32, span: u32| {
        let at =
            ((pixel as f32 + 0.5) * span as f32 / out as f32 - 0.5).clamp(0.0, (span - 1) as f32);
        let first = at as u32;
        (first, (first + 1).min(span - 1), at - first as f32)
    };
    let columns: Vec<_> = (0..width.min(output.width().saturating_sub(left)))
        .map(|x| sample_axis(x, width, source.width()))
        .collect();
    for y in 0..height.min(output.height().saturating_sub(top)) {
        let (y0, y1, fy) = sample_axis(y, height, source.height());
        for (x, &(x0, x1, fx)) in columns.iter().enumerate() {
            let mut alpha = 0.0;
            let mut color = [0.0; 3];
            // Interpolate premultiplied colors. Transparent pixels
            // must not darken the edge.
            for (sx, sy, weight) in [
                (x0, y0, (1.0 - fx) * (1.0 - fy)),
                (x1, y0, fx * (1.0 - fy)),
                (x0, y1, (1.0 - fx) * fy),
                (x1, y1, fx * fy),
            ] {
                let [r, g, b, a] = source.get_pixel(sx, sy).0;
                let coverage = weight * f32::from(a) / 255.0;
                alpha += coverage;
                for (sum, channel) in color.iter_mut().zip([r, g, b]) {
                    *sum += f32::from(channel) * coverage;
                }
            }
            if alpha > 0.0 {
                let pixel = output.get_pixel_mut(left + x as u32, top + y);
                for (dst, ink) in pixel.0.iter_mut().zip(color) {
                    *dst = (f32::from(*dst) * (1.0 - alpha) + ink).round() as u8;
                }
            }
        }
    }
}

/// A dark grey, a little lighter behind the wordmark.
fn backdrop(x: u32, y: u32, w: f32, h: f32) -> [u8; 4] {
    const BAYER: [[f32; 4]; 4] = [
        [0.0, 8.0, 2.0, 10.0],
        [12.0, 4.0, 14.0, 6.0],
        [3.0, 11.0, 1.0, 9.0],
        [15.0, 7.0, 13.0, 5.0],
    ];
    let (dx, dy) = ((x as f32 / w - 0.5) / 0.75, (y as f32 / h - 0.44) / 0.75);
    let at = (dx * dx + dy * dy).min(1.0);
    let at = at * at * (3.0 - 2.0 * at);
    // (dithered: so few greys over a whole screen would show as bands)
    let dither = (BAYER[(y % 4) as usize][(x % 4) as usize] + 0.5) / 16.0;
    let [r, g, b] =
        std::array::from_fn(|i| (CENTRE[i] + (EDGE[i] - CENTRE[i]) * at + dither) as u8);
    [r, g, b, 255]
}

/// A grey ring with a green arc of it going round.
fn loading_ring(image: &mut RgbaImage, left: f32, top: f32, size: f32, elapsed: Duration) {
    use std::f32::consts::TAU;
    let half_width = size * 0.05;
    let radius = size * 0.5 - half_width;
    let (cx, cy) = (left + size * 0.5, top + size * 0.5);
    let head = TAU * (elapsed.as_millis() % TURN.as_millis()) as f32 / TURN.as_millis() as f32;
    let arc = TAU * 0.3;
    let ends = [head, head - arc].map(|a| (cx + radius * a.sin(), cy - radius * a.cos()));
    let last = |at: f32, limit: u32| (at.ceil().max(0.0) as u32).min(limit);
    for y in top.max(0.0) as u32..last(top + size, image.height()) {
        for x in left.max(0.0) as u32..last(left + size, image.width()) {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let from_ring = ((px - cx).hypot(py - cy) - radius).abs();
            let coverage = |distance: f32| (half_width + 0.5 - distance).clamp(0.0, 1.0);
            let pixel = image.get_pixel_mut(x, y);
            blend(pixel, TRACK, coverage(from_ring));
            let behind = (head - (px - cx).atan2(cy - py)).rem_euclid(TAU);
            let from_arc = if behind <= arc {
                from_ring
            } else {
                ends.iter()
                    .map(|&(ex, ey)| (px - ex).hypot(py - ey))
                    .fold(f32::INFINITY, f32::min)
            };
            blend(pixel, ACCENT, coverage(from_arc));
        }
    }
}

fn capsule(image: &mut RgbaImage, x: f32, y: f32, w: f32, h: f32, rgb: [u8; 3]) {
    let radius = (h * 0.5).min(w * 0.5);
    let (left_center, right_center) = (x + radius, x + w - radius);
    let center_y = y + h * 0.5;
    for py in y.floor() as u32..((y + h).ceil() as u32).min(image.height()) {
        for px in x.floor() as u32..((x + w).ceil() as u32).min(image.width()) {
            let (fx, fy) = (px as f32 + 0.5, py as f32 + 0.5);
            let dx = fx - fx.clamp(left_center, right_center.max(left_center));
            let distance = dx.hypot(fy - center_y);
            let coverage = (radius + 0.5 - distance).clamp(0.0, 1.0);
            blend(image.get_pixel_mut(px, py), rgb, coverage);
        }
    }
}

fn lerp(from: u8, to: u8, at: f32) -> u8 {
    (from as f32 + (to as f32 - from as f32) * at).round() as u8
}

fn blend(pixel: &mut Rgba<u8>, rgb: [u8; 3], coverage: f32) {
    for (component, ink) in pixel.0.iter_mut().zip(rgb) {
        *component = lerp(*component, ink, coverage);
    }
}

// Chinese, Japanese, Hindi... come from a system font, read only once such a text is drawn.
fn fallback_face(inter: &FontRef<'_>, lang: &str, c: char) -> Option<&'static FontVec> {
    omsi_ui::text::needs_fallback(inter, c)
        .then(|| omsi_ui::text::fallback_font_in(lang, c))
        .flatten()
}

fn text_width(font: &FontRef<'_>, text: &str, size: f32) -> f32 {
    let scaled = font.as_scaled(size);
    omsi_ui::i18n::with_language(|lang| {
        text.chars()
            .map(|c| match fallback_face(font, lang, c) {
                Some(face) => face.as_scaled(size).h_advance(face.glyph_id(c)),
                None => scaled.h_advance(scaled.glyph_id(c)),
            })
            .sum()
    })
}

fn draw_text(
    image: &mut RgbaImage,
    font: &FontRef<'_>,
    text: &str,
    left: f32,
    baseline: f32,
    max_width: f32,
    size: f32,
    ink: [u8; 3],
) {
    draw_text_faded(image, font, text, left, baseline, max_width, size, ink, 1.0);
}

fn draw_text_faded(
    image: &mut RgbaImage,
    font: &FontRef<'_>,
    text: &str,
    left: f32,
    baseline: f32,
    max_width: f32,
    size: f32,
    ink: [u8; 3],
    opacity: f32,
) {
    let size = size.max(1.0);
    let inter = font.as_scaled(size);
    let right = left + max_width;
    omsi_ui::i18n::with_language(|lang| {
        let mut x = left;
        let mut previous = None;
        for ch in text.chars() {
            let advance = match fallback_face(font, lang, ch) {
                Some(face) => {
                    previous = None;
                    let id = face.glyph_id(ch);
                    draw_glyph(
                        image,
                        face.as_scaled(size),
                        id,
                        x,
                        right,
                        baseline,
                        ink,
                        opacity,
                    )
                }
                None => {
                    let id = inter.glyph_id(ch);
                    x += previous.map(|p| inter.kern(p, id)).unwrap_or(0.0);
                    previous = Some(id);
                    draw_glyph(image, inter, id, x, right, baseline, ink, opacity)
                }
            };
            let Some(advance) = advance else { break };
            x += advance;
        }
    });
}

fn draw_glyph<F: Font>(
    image: &mut RgbaImage,
    font: PxScaleFont<&F>,
    id: GlyphId,
    x: f32,
    right: f32,
    baseline: f32,
    ink: [u8; 3],
    opacity: f32,
) -> Option<f32> {
    let advance = font.h_advance(id);
    if x + advance > right {
        return None;
    }
    if let Some(glyph) =
        font.outline_glyph(id.with_scale_and_position(font.scale(), point(x, baseline)))
    {
        let bounds = glyph.px_bounds();
        glyph.draw(|gx, gy, coverage| {
            let px = bounds.min.x as i32 + gx as i32;
            let py = bounds.min.y as i32 + gy as i32;
            if px >= 0 && py >= 0 && (px as u32) < image.width() && (py as u32) < image.height() {
                blend(
                    image.get_pixel_mut(px as u32, py as u32),
                    ink,
                    coverage * opacity,
                );
            }
        });
    }
    Some(advance)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chinese_comes_from_a_system_font_not_inter_missing_glyph_box() {
        if omsi_ui::text::fallback_font('中').is_none() {
            return;
        }
        let inter = FontRef::try_from_slice(INTER).unwrap();
        let draw = |text| {
            let mut image = RgbaImage::new(64, 64);
            draw_text(&mut image, &inter, text, 4.0, 48.0, 60.0, 40.0, INK);
            image
        };
        assert_ne!(draw("中"), draw("\u{10FFFF}"));
    }

    #[test]
    fn phase_and_backend_labels_use_the_interface_translator() {
        let canvas = Canvas::with_tip_translator(|text| format!("localized {text}"));
        assert!(
            canvas
                .phase_labels
                .values()
                .all(|label| label.starts_with("LOCALIZED "))
        );
        assert!(
            canvas
                .backend_labels
                .iter()
                .all(|label| label.starts_with("LOCALIZED "))
        );
    }

    #[test]
    fn the_ring_turns_and_is_back_after_one_turn() {
        let ring = |elapsed| {
            let mut image = RgbaImage::new(40, 40);
            loading_ring(&mut image, 0.0, 0.0, 40.0, elapsed);
            image
        };
        let start = ring(Duration::ZERO);
        assert_ne!(start, ring(TURN / 2));
        assert_eq!(start, ring(TURN));
        // (the arc is left of the top, the rest of the ring grey, its middle empty)
        assert_eq!(start.get_pixel(6, 8).0[..3], ACCENT);
        assert_eq!(start.get_pixel(37, 20).0[..3], TRACK);
        assert_eq!(start.get_pixel(20, 20).0, [0; 4]);
    }
}

#[cfg(test)]
mod resolution_tests {
    use super::*;
    use crate::{Phase, Progress};

    #[test]
    fn canvas_keeps_the_window_pixel_size_at_720p() {
        let visual = LoadingVisualState {
            phase: Phase::Session,
            status: "Preparing the session".into(),
            detail: "Loading traffic".into(),
            progress: Progress::count(3, 6),
            backend: Some(GraphicsBackend::Vulkan),
        };
        let mut canvas = Canvas::new();
        assert_eq!(
            canvas
                .draw(1280, 720, false, &visual, Duration::ZERO)
                .dimensions(),
            (1280, 720)
        );
    }

    #[test]
    fn image_edges_mix_alpha_without_darkening() {
        let source = RgbaImage::from_raw(2, 1, vec![61, 187, 99, 255, 0, 0, 0, 0]).unwrap();
        let mut output = RgbaImage::from_pixel(3, 1, Rgba([0, 0, 0, 255]));
        image_at(&mut output, &source, 0.0, 0.0, 3.0, 1.0);
        assert_eq!(output.get_pixel(1, 0).0, [31, 94, 50, 255]);
        assert_eq!(output.get_pixel(2, 0).0, [0, 0, 0, 255]);
    }
}
