//! Planning of the depth prepass, including authored pane coverage.

use super::*;

/// The draw list, every part's batches, the batches without the parts a depth-writing pane
/// before them hides (`None`: there are none), and those parts.
pub(super) type PrepassPlan = (Vec<u32>, Vec<Batch>, Option<Vec<Batch>>, Option<Vec<Batch>>);

pub(super) fn prepass_items(
    pool: Option<&rayon::ThreadPool>,
    scene: &Scene,
    visible: &[(usize, f32, bool)],
    reach: f32,
    bands: &order::DepthBands,
) -> PrepassPlan {
    let mut items: Vec<DrawItem> = Vec::new();
    let mut kept: Vec<DrawItem> = Vec::new();
    let mut cut_items: Vec<DrawItem> = Vec::new();
    let mut any_cut = false;
    let first_panes = first_depth_panes(scene, visible);
    for &(i, z, _) in visible {
        let inst = &scene.instances[i];
        let far = z > reach
            && !inst.surface
            && !inst.presurface
            && z - Renderer::bounding_sphere(scene, inst).1 > reach;
        let phase = effective_render_phase(inst);
        let surface_phase = world_surface_phase(phase);
        let mut cut = inst.ordered
            && first_panes
                .get(&origin_key(inst.origin))
                .is_some_and(|&o| inst.draw_order > o);
        let cull = culls_back_faces(scene, inst);
        for (ri, (_, _, slot)) in scene.meshes[inst.mesh].ranges.iter().enumerate() {
            let mat_id = inst.materials.get(*slot as usize).copied().unwrap_or(0);
            let Some(mat) = scene.materials.get(mat_id) else {
                warn_invalid_material(inst.mesh, *slot, mat_id);
                continue;
            };
            let kind = kind_of(mat.alpha);
            // A model drawn in its own order: an opaque part that a depth-writing pane
            // before it hides (a scroll box's line under its invisible cover) put its depth
            // here, kept the wall behind it from being drawn, and then failed against the
            // pane itself - a hole of the clear colour (#2059). So its parts after the first
            // such pane stay out of the prepass; the ones before it go in as any model's.
            // (0.2.46 left the whole model out: a bus with its glass listed early lost its
            // body from the depth that the ambient occlusion and the sun's glare read - no
            // contact shadow under it, the glare and the passengers through its roof.)
            let writes_depth = blend_writes_depth(mat);
            if inst.ordered && writes_depth {
                cut = true;
            }
            // Ground blends compose before they may occlude later scenery.
            // The transmap body prepass is for ordinary meshes, not these
            // authored surface layers (including their terrain brush masks).
            if kind == PIPE_BLEND && surface_phase {
                continue;
            }
            if far && kind < PIPE_BLEND {
                continue;
            }
            if let Some(pre_kind) = depth_prepass_kind(kind, mat, inst.presurface) {
                // plain/alpha-tested materials use their ordinary depth pass;
                // blended transmaps use the opaque-pixels-only pass.
                let (material, look) = depth_only_material(pre_kind, mat_id, mat.look);
                let item = DrawItem {
                    pipe: pre_kind * 2 + cull as u8,
                    mesh: inst.mesh as u32,
                    range: ri as u32,
                    material,
                    look,
                    entry: inst.base + *slot,
                };
                if cut {
                    if !any_cut {
                        kept.extend_from_slice(&items);
                        any_cut = true;
                    }
                    if pre_kind == 0 {
                        cut_items.push(item);
                    }
                } else if any_cut {
                    kept.push(item);
                }
                items.push(item);
            }
        }
    }
    // Sort independent depth lists in parallel, then join in order.
    let sort = |items: &mut Vec<DrawItem>| {
        let (mut list, mut batches) = (Vec::new(), Vec::new());
        batch_items(scene, items, true, &mut list, &mut batches);
        bands.reorder(&list, &mut batches, true);
        (list, batches)
    };
    let sort = &sort;
    let (mut all, mut kept_sorted, mut cut_sorted) = ((Vec::new(), Vec::new()), None, None);
    if !any_cut {
        let (list, batches) = sort(&mut items);
        return (list, batches, None, None);
    }
    in_scope(pool, |s| {
        let (k, out) = (&mut kept, &mut kept_sorted);
        s.spawn(move |_| *out = Some(sort(k)));
        if !cut_items.is_empty() {
            let (k, out) = (&mut cut_items, &mut cut_sorted);
            s.spawn(move |_| *out = Some(sort(k)));
        }
        all = sort(&mut items);
    });
    let (mut list, batches) = all;
    let mut append = |(l, mut b): (Vec<u32>, Vec<Batch>)| {
        let at = list.len() as u32;
        for x in &mut b {
            x.instances = x.instances.start + at..x.instances.end + at;
        }
        list.extend(l);
        b
    };
    let prefill = kept_sorted.map(&mut append);
    let cut = cut_sorted.map(&mut append);
    (list, batches, prefill, cut)
}

fn blend_writes_depth(mat: &Material) -> bool {
    mat.alpha == AlphaMode::Blend && (!mat.no_z_write || mat.writes_depth) && !mat.no_z_check
}

fn first_depth_panes(scene: &Scene, visible: &[(usize, f32, bool)]) -> HashMap<[u64; 3], u64> {
    let mut first: HashMap<[u64; 3], u64> = HashMap::new();
    for &(i, _, _) in visible {
        let inst = &scene.instances[i];
        if !inst.ordered {
            continue;
        }
        let pane = scene.meshes[inst.mesh].ranges.iter().any(|(_, _, slot)| {
            inst.materials
                .get(*slot as usize)
                .copied()
                .and_then(|id| scene.materials.get(id))
                .is_some_and(blend_writes_depth)
        });
        if pane {
            first
                .entry(origin_key(inst.origin))
                .and_modify(|o| *o = (*o).min(inst.draw_order))
                .or_insert(inst.draw_order);
        }
    }
    first
}
