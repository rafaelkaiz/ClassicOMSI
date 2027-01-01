//! Where the game's memory goes, once a minute in game.log, and what is let go when it grows.

use crate::app::App;

/// Growth worth a warning: the places of a map differ by less.
const STEP: u64 = 400_000_000;
/// The first minutes fill the memory for good reasons.
const SETTLED_MINUTES: u32 = 5;
/// The card's memory overfull this long is no passing peak.
const OVERFULL_MINUTES: u32 = 2;
/// How long (seconds) the advice stays on screen.
const ADVICE_SECS: f32 = 20.0;

#[derive(Default)]
pub(crate) struct MemoryWatch {
    minutes: u32,
    told: Option<(u32, Counts)>,
    overfull: u32,
}

/// What makes room on an overfull graphics card, the setting that costs the picture least first.
fn advice(s: &crate::settings::Settings) -> String {
    let (verb, what) = if !s.gpu_texture_compression {
        ("turn on", "Keep already compressed textures compressed")
    } else if !s.texture_compression {
        ("turn on", "Compress textures on loading")
    } else if !s.texture_vram_saver {
        ("turn on", "Lower texture quality to save video memory")
    } else if s.neighbour_tiles > 1 {
        ("lower", "Neighbour tiles")
    } else {
        ("lower", "Anti-aliasing")
    };
    format!(
        "The graphics card is out of memory and the game may stutter. In the launcher's graphics settings, {verb}: {what}."
    )
}

#[derive(Clone, Default)]
struct Counts {
    game: u64,
    card: u64,
    parts: Vec<(&'static str, u64)>,
}

impl MemoryWatch {
    /// Once a game: the card has held more than the driver lets it for long enough to say so.
    fn overfull(&mut self, card: &omsi_render::GpuMemory) -> bool {
        let over = card.measured && card.budget.is_some_and(|b| b > 0 && card.total() > b);
        if self.overfull < OVERFULL_MINUTES {
            self.overfull = if over { self.overfull + 1 } else { 0 };
            return self.overfull == OVERFULL_MINUTES;
        }
        false
    }

    /// The warning when `now` is a step above what was last told.
    fn grown(&mut self, now: Counts) -> Option<String> {
        self.minutes += 1;
        if self.minutes < SETTLED_MINUTES {
            return None;
        }
        let Some((since, before)) = &self.told else {
            self.told = Some((self.minutes, now));
            return None;
        };
        let more = |a: u64, b: u64| a as i64 - b as i64;
        let (game, card) = (more(now.game, before.game), more(now.card, before.card));
        if game.max(card) < STEP as i64 {
            return None;
        }
        let mut parts: Vec<(&str, i64)> = now
            .parts
            .iter()
            .zip(&before.parts)
            .map(|((name, a), (_, b))| (*name, more(*a, *b)))
            .collect();
        parts.sort_by_key(|(_, d)| -d);
        let parts: Vec<String> = parts
            .iter()
            .map(|(name, d)| format!("{name} {:+}", d / 1_000_000))
            .collect();
        let text = format!(
            "memory: in {} minutes RAM {:+} MB, graphics card {:+} MB; by part in MB: {}",
            self.minutes - since,
            game / 1_000_000,
            card / 1_000_000,
            parts.join(", ")
        );
        self.told = Some((self.minutes, now));
        Some(text)
    }
}

impl App {
    /// Once a minute: the parts for the status line, and what can go when memory grows or runs short.
    pub(crate) fn watch_memory(&mut self) -> String {
        let (pages, held) = omsi_sim::htmltex::pages_memory();
        let (sounds, sound_bytes) = self.sound.audio.as_ref().map_or((0, 0), |a| a.clips_held());
        let ahead = self.world.as_ref().map_or(0, |w| w.prefetched_bytes());
        let game = crate::memory::process_memory().unwrap_or(0);
        let card = match (&self.renderer, &self.scene) {
            (Some(r), Some(s)) => Some(r.gpu_memory(s)),
            _ => None,
        };
        let mut parts = vec![
            ("display pages", held.page as u64),
            ("their pictures", held.pictures as u64),
            ("sounds", sound_bytes as u64),
            ("read ahead", ahead as u64),
        ];
        let counted: u64 = parts.iter().map(|p| p.1).sum();
        parts.push(("rest of RAM", game.saturating_sub(counted)));
        if let Some(c) = &card {
            parts.push(("textures", c.textures));
            parts.push(("meshes", c.meshes));
            parts.push(("rest of the card", c.other));
        }
        if let Some(c) = &card
            && self.perf.log_state.memory.overfull(c)
        {
            let text = advice(&self.settings);
            log::warn!(
                "graphics memory: {} MB held, {} MB allowed: {text}",
                c.total() / 1_000_000,
                c.budget.unwrap_or(0) / 1_000_000
            );
            self.service_msg = Some((text, ADVICE_SECS));
        }
        let now = Counts {
            game,
            card: card.map_or(0, |c| c.total()),
            parts,
        };
        let grown = self.perf.log_state.memory.grown(now);
        if let Some(text) = &grown {
            log::warn!("{text}");
        }
        let short = crate::memory::nearly_full().is_some();
        if short
            && ahead > 0
            && let Some(w) = self.world.as_ref()
        {
            w.forget_prefetched();
            log::warn!("memory: {} MB read ahead let go", ahead / 1_000_000);
        }
        if short || grown.is_some() {
            crate::memory::give_back_all_freed_memory();
        }
        let mb = |b: usize| b / 1_000_000;
        format!(
            ", {pages} display pages {} MB and pictures {} MB, {sounds} sounds {} MB, read ahead {} MB",
            mb(held.page),
            mb(held.pictures),
            mb(sound_bytes),
            mb(ahead)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_overfull_card_is_told_once_when_it_lasts() {
        let card = |held: u64, measured: bool| omsi_render::GpuMemory {
            textures: held * 1_000_000,
            budget: Some(11_600_000_000),
            measured,
            ..Default::default()
        };
        let mut w = MemoryWatch::default();
        assert!(!w.overfull(&card(12_277, true)));
        assert!(!w.overfull(&card(11_000, true)), "a passing peak");
        assert!(!w.overfull(&card(12_277, true)));
        assert!(w.overfull(&card(12_277, true)));
        assert!(!w.overfull(&card(12_277, true)), "told already");
        let mut guessed = MemoryWatch::default();
        assert!((0..5).all(|_| !guessed.overfull(&card(12_277, false))));
    }

    #[test]
    fn the_advice_names_what_is_still_to_change() {
        let mut s = crate::settings::Settings {
            gpu_texture_compression: false,
            texture_compression: false,
            texture_vram_saver: false,
            neighbour_tiles: 2,
            ..Default::default()
        };
        let ends = |s: &crate::settings::Settings, what: &str| {
            let text = advice(s);
            assert!(text.ends_with(what), "{text}");
        };
        ends(&s, "turn on: Keep already compressed textures compressed.");
        s.gpu_texture_compression = true;
        ends(&s, "turn on: Compress textures on loading.");
        s.texture_compression = true;
        ends(&s, "turn on: Lower texture quality to save video memory.");
        s.texture_vram_saver = true;
        ends(&s, "lower: Neighbour tiles.");
        s.neighbour_tiles = 1;
        ends(&s, "lower: Anti-aliasing.");
    }

    #[test]
    fn the_advice_is_whole_in_every_language() {
        let t = omsi_ui::i18n::templates(crate::locale_keys(crate::_LOCALES));
        let text = advice(&crate::settings::Settings {
            gpu_texture_compression: false,
            ..Default::default()
        });
        for lang in crate::_rust_i18n_available_locales() {
            let tr = |k: &str| crate::_rust_i18n_try_translate(&lang, k).map(|t| t.into_owned());
            let shown = omsi_ui::i18n::templated(&t, &text, tr).expect(&lang);
            let setting = tr("Keep already compressed textures compressed").expect(&lang);
            assert!(shown.contains(&setting), "{lang}: {shown}");
            assert_eq!(shown == text, lang == "en", "{lang}: {shown}");
        }
    }

    #[test]
    fn growth_is_told_once_a_step_with_the_part_that_grew_first() {
        let at = |mb: u64, sounds: u64| Counts {
            game: mb * 1_000_000,
            card: 0,
            parts: vec![
                ("sounds", sounds * 1_000_000),
                ("rest of RAM", (mb - sounds) * 1_000_000),
            ],
        };
        let mut w = MemoryWatch::default();
        for _ in 1..SETTLED_MINUTES {
            assert_eq!(w.grown(at(2000, 10)), None, "still loading");
        }
        assert_eq!(w.grown(at(800, 10)), None, "the start");
        assert_eq!(w.grown(at(1100, 300)), None, "not a step yet");
        assert_eq!(
            w.grown(at(1300, 460)).as_deref(),
            Some(
                "memory: in 2 minutes RAM +500 MB, graphics card +0 MB; by part in MB: sounds +450, rest of RAM +50"
            )
        );
        assert_eq!(w.grown(at(1310, 460)), None, "told already");
    }
}
