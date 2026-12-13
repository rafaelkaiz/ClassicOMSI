//! The pictures of the map's own figures, decoded on a thread before anybody is drawn with
//! them.

use omsi_sim::human::HumanType;
use parking_lot::Mutex;
use std::sync::Arc;

/// The file a body material's texture is read from: the clothing variant's own folder
/// first, else the type's folders (as `PeopleView::make_meshes` looks it up).
pub(super) fn material_texture(
    ty: &HumanType,
    dirs: &[std::path::PathBuf],
    texture: &str,
    variant: usize,
) -> Option<std::path::PathBuf> {
    let (name, first) = ty.variant_texture(texture, variant);
    let mut look: Vec<&std::path::Path> = first.into_iter().collect();
    look.extend(dirs.iter().map(|p| p.as_path()));
    omsi_texture::find_texture(name, &look).or_else(|| omsi_texture::find_texture(texture, &look))
}

/// The map's figures' pictures read ahead.
#[derive(Default)]
pub(crate) struct Warm {
    /// Pictures read and not uploaded yet, by file.
    pub(super) prepared: hashbrown::HashMap<std::path::PathBuf, Arc<omsi_texture::TextureData>>,
    /// The map's own figures being read ahead (see `Warm::map_figures`).
    figures: Option<FigureRead>,
}

/// How much the read-ahead of a map's figures decodes in all (bytes): it stops there, and
/// the figures left are decoded on the frame of their first person, as before.
const FIGURES_AHEAD_BYTES: usize = 160 << 20;

/// The read-ahead of one map's figures: on a thread of its own, after nothing else (the
/// timetable fleet's read-ahead keeps the shared workers), one figure file
/// at a time.
struct FigureRead {
    /// The figures' files, the list it was started for.
    figures: Vec<std::path::PathBuf>,
    /// Set when the map changes: the thread stops before its next picture.
    stop: Arc<std::sync::atomic::AtomicBool>,
    /// The pictures it finished, not yet taken in.
    out: Arc<Mutex<Vec<(std::path::PathBuf, Arc<omsi_texture::TextureData>)>>>,
    /// The bytes decoded so far by its threads together (see `FIGURES_AHEAD_BYTES`).
    decoded: Arc<std::sync::atomic::AtomicUsize>,
    /// The pictures it put into `Warm::prepared` (taken out again if the map changes before
    /// anybody is drawn with them).
    given: Vec<std::path::PathBuf>,
}

impl Drop for FigureRead {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

impl Warm {
    /// Have the pictures of the map's own figures (in their default clothes) decoded ahead,
    /// up to `FIGURES_AHEAD_BYTES`: the first person of a figure otherwise read and decoded
    /// them on the frame - a busy stop with a big pack of figures stalled for up to half a
    /// second at a time. The person is drawn at once all the same; whatever is not there yet
    /// is read on the frame as before. A new list of figures (another map) stops the read of
    /// the old one and drops what it read that nobody used.
    pub(super) fn map_figures(&mut self, types: &[Arc<HumanType>], root: &std::path::Path) {
        // (the same figures, or the same with more at the end - the player's own figure joins
        // the list later: the read goes on, and the new ones get a thread of their own)
        let grown = |f: &FigureRead| {
            f.figures.len() <= types.len()
                && f.figures.iter().zip(types).all(|(p, t)| *p == t.def.path)
        };
        if self.figures.as_ref().is_some_and(|f| !grown(f)) {
            if let Some(old) = self.figures.take() {
                for p in &old.given {
                    self.prepared.remove(p);
                }
            }
        }
        let f = match self.figures.as_mut() {
            Some(f) => f,
            None if types.is_empty() => return,
            None => self.figures.insert(FigureRead {
                figures: Vec::new(),
                stop: Arc::default(),
                out: Arc::default(),
                decoded: Arc::default(),
                given: Vec::new(),
            }),
        };
        if f.figures.len() < types.len() {
            let fresh = &types[f.figures.len()..];
            f.figures.extend(fresh.iter().map(|t| t.def.path.clone()));
            read_figures_ahead(fresh, root, f);
        }
        let Some(f) = self.figures.as_mut() else {
            return;
        };
        for (path, pictures) in f.out.lock().drain(..) {
            if let hashbrown::hash_map::Entry::Vacant(entry) = self.prepared.entry(path.clone()) {
                f.given.push(path);
                entry.insert(pictures);
            }
        }
    }
}

/// Multiple read-ahead workers may be active while the figures list is growing.
/// Reserve atomically, without exceeding the configured decoded-image budget.
fn reserve_figure_bytes(decoded: &std::sync::atomic::AtomicUsize, bytes: usize) -> bool {
    use std::sync::atomic::Ordering;
    decoded
        .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |used| {
            used.checked_add(bytes)
                .filter(|&next| next <= FIGURES_AHEAD_BYTES)
        })
        .is_ok()
}

/// Read `types`' default pictures on a thread of their own, into `read`'s output and budget
/// (see `FigureRead`).
fn read_figures_ahead(types: &[Arc<HumanType>], root: &std::path::Path, read: &FigureRead) {
    use std::sync::atomic::Ordering;
    let (list, root) = (types.to_vec(), root.to_path_buf());
    let (halt, sink, decoded) = (read.stop.clone(), read.out.clone(), read.decoded.clone());
    let spawned = std::thread::Builder::new()
        .name("figure pictures".into())
        .spawn(move || {
            let mut seen = hashbrown::HashSet::new();
            for t in &list {
                let dirs = t.texture_dirs(&root);
                for m in t.meshes.iter().flat_map(|hm| hm.materials.iter()) {
                    if halt.load(Ordering::Relaxed)
                        || decoded.load(Ordering::Relaxed) >= FIGURES_AHEAD_BYTES
                    {
                        return;
                    }
                    let Some(path) = material_texture(t, &dirs, &m.texture, 0) else {
                        continue;
                    };
                    if !seen.insert(path.clone()) {
                        continue;
                    }
                    let Ok((data, _)) = omsi_texture::gpu::load_gpu(&path) else {
                        continue;
                    };
                    let bytes = data.levels.iter().map(Vec::len).sum::<usize>();
                    if !reserve_figure_bytes(&decoded, bytes) {
                        return;
                    }
                    sink.lock().push((path, Arc::new(data)));
                }
            }
        });
    if let Err(e) = spawned {
        log::warn!("people: no thread to read the figures' pictures ahead: {e}");
    }
}

#[cfg(test)]
mod figure_budget_tests {
    use super::{FIGURES_AHEAD_BYTES, reserve_figure_bytes};
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn figure_read_ahead_never_exceeds_its_budget() {
        let used = AtomicUsize::new(FIGURES_AHEAD_BYTES - 32);
        assert!(!reserve_figure_bytes(&used, 33));
        assert!(reserve_figure_bytes(&used, 32));
        assert_eq!(used.load(Ordering::Relaxed), FIGURES_AHEAD_BYTES);
        assert!(!reserve_figure_bytes(&used, 1));
    }
}
