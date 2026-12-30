//! A vehicle's wiper blades (ClassicOMSI): the player's glass clears its rain where they pass
//! (`omsi_scene::window_wipers`).

use super::VehicleType;
use glam::Vec3;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

/// A wiper blade: its mesh and the two ends of its rubber, in the mesh's own frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Blade {
    pub mesh: usize,
    pub ends: [Vec3; 2],
}

/// The wiper blades of `ty`: the meshes a wiper variable turns, named as a wiper (not its
/// switch, its motor or the washer), a separate blade before an arm the blade is not part
/// of. Found once per type.
pub fn blades(ty: &VehicleType) -> Arc<Vec<Blade>> {
    static CACHE: std::sync::OnceLock<parking_lot::Mutex<HashMap<PathBuf, Arc<Vec<Blade>>>>> =
        std::sync::OnceLock::new();
    let cache = CACHE.get_or_init(|| parking_lot::Mutex::new(HashMap::new()));
    if let Some(b) = cache.lock().get(&ty.def.path) {
        return b.clone();
    }
    let found = Arc::new(find_blades(ty));
    cache.lock().insert(ty.def.path.clone(), found.clone());
    found
}

fn find_blades(ty: &VehicleType) -> Vec<Blade> {
    let named = named_blades(ty);
    if named.is_empty() {
        turned_blades(ty)
    } else {
        named
    }
}

/// The blades of a bus whose files name no wiper in English or German (the Ikarus 260 and 280
/// of Bustrainz call them `Dvorn_schet_L`): the long, narrow meshes a wiper variable turns.
fn turned_blades(ty: &VehicleType) -> Vec<Blade> {
    let mut found = Vec::new();
    for (mesh, vm) in ty.meshes.iter().enumerate() {
        let Some(def) = ty.model.meshes.get(vm.def_index) else {
            continue;
        };
        if !def.animations.iter().any(|a| moves_blade(&a.variable)) {
            continue;
        }
        let Some(ends) = ty.mesh_data(mesh).and_then(|data| {
            combined_blade_ends(&data.positions).or_else(|| blade_ends(&data.positions))
        }) else {
            continue;
        };
        let pivots = def
            .animations
            .iter()
            .filter(|a| moves_blade(&a.variable))
            .flat_map(|a| &a.origins)
            .filter_map(|o| match o {
                omsi_model::AnimOrigin::Trans(p) => Some(Vec3::from(*p)),
                _ => None,
            });
        let arm = turns_on_its_end(ends, pivots);
        found.push((arm, Blade { mesh, ends }));
    }
    // (a blade and its arm in one mesh turns on its end too: then there is no other)
    let all_arms = found.iter().all(|(arm, _)| *arm);
    found.retain(|(arm, b)| (all_arms || !arm) && b.ends[0].distance(b.ends[1]) > 0.4);
    found.into_iter().map(|(_, b)| b).collect()
}

/// Whether an animation's variable is a wiper's place, not its switch's.
fn moves_blade(variable: &str) -> bool {
    let v = variable.to_ascii_lowercase();
    (v.contains("wiper") || v.contains("wisch"))
        && !["_sw", "schalter", "hebel", "knob", "cp_"]
            .iter()
            .any(|s| v.contains(s))
}

/// An arm turns on one of its ends; the blade it carries turns further away, or on its middle.
fn turns_on_its_end(ends: [Vec3; 2], pivots: impl Iterator<Item = Vec3>) -> bool {
    pivots
        .into_iter()
        .any(|p| ends.iter().any(|e| e.distance(p) < 0.1))
}

fn named_blades(ty: &VehicleType) -> Vec<Blade> {
    let mut blades = Vec::new();
    for (mesh, vm) in ty.meshes.iter().enumerate() {
        let Some(def) = ty.model.meshes.get(vm.def_index) else {
            continue;
        };
        let name = def.file.to_ascii_lowercase();
        let animated = def.animations.iter().any(|a| {
            let v = a.variable.to_ascii_lowercase();
            v.contains("wiper") || v.contains("wisch")
        });
        // Prefer a separate blade; some buses (C2) export blade and arm together.
        if !animated
            || !["wiper", "wisch"].iter().any(|s| name.contains(s))
            || ["wash", "wasser", "schalter", "switch", "hebel", "motor"]
                .iter()
                .any(|s| name.contains(s))
        {
            continue;
        }
        // A separate blade takes precedence over an arm mesh.
        if name.contains("arm")
            && ty.model.meshes.iter().any(|d| {
                let n = d.file.to_ascii_lowercase();
                n.contains("wischerblatt") || n.contains("wiperblade") || n.contains("wiper_blade")
            })
        {
            continue;
        }
        let Some(data) = ty.mesh_data(mesh) else {
            continue;
        };
        // Otherwise find the narrow rubber strip, whatever the mesh is named: a plain
        // principal axis tilts towards the arm of a combined mesh and clears the glass at
        // that wrong angle. Keep the axis as a fallback for a mesh made only of rubber.
        let Some(ends) =
            combined_blade_ends(&data.positions).or_else(|| blade_ends(&data.positions))
        else {
            continue;
        };
        blades.push(Blade { mesh, ends });
    }
    blades
}

/// An arm biases the principal axis of a combined mesh away from the rubber. Find
/// its dominant long, narrow strip first, using a bounded set of candidate lines.
/// This runs once on loading; both density and length favour the blade over its joints.
pub fn combined_blade_ends(points: &[Vec3]) -> Option<[Vec3; 2]> {
    if points.len() < 2 {
        return None;
    }
    let mut best = None;
    let mut score = 0.0;
    for i in 0..64 {
        let a = points[i * points.len() / 64];
        // A fixed stride samples across exporter vertex groups without a runtime RNG.
        let b = points[(i * 811 + points.len() / 2) % points.len()];
        if a.distance_squared(b) < 0.09 {
            continue;
        }
        let axis = (b - a).normalize();
        let mut count = 0;
        let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
        for &p in points {
            let d = p - a;
            if d.cross(axis).length_squared() < 0.015 * 0.015 {
                count += 1;
                let t = d.dot(axis);
                lo = lo.min(t);
                hi = hi.max(t);
            }
        }
        let candidate = count as f32 * (hi - lo).powi(2);
        if candidate > score {
            score = candidate;
            best = Some((a, axis));
        }
    }
    let (a, axis) = best?;
    let contact: Vec<_> = points
        .iter()
        .copied()
        .filter(|p| (*p - a).cross(axis).length_squared() < 0.015 * 0.015)
        .collect();
    blade_ends(&contact)
}

/// Principal axis of the narrow blade mesh; box diagonals include its thickness and
/// give the wrong contact line on a blade exported at an angle.
pub fn blade_ends(points: &[Vec3]) -> Option<[Vec3; 2]> {
    if points.len() < 2 {
        return None;
    }
    let centre = points.iter().copied().sum::<Vec3>() / points.len() as f32;
    let mut axis = points
        .iter()
        .map(|p| *p - centre)
        .max_by(|a, b| a.length_squared().total_cmp(&b.length_squared()))?
        .normalize_or_zero();
    for _ in 0..8 {
        axis = points
            .iter()
            .map(|p| {
                let d = *p - centre;
                d * d.dot(axis)
            })
            .sum::<Vec3>()
            .normalize_or_zero();
    }
    let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
    for p in points {
        let t = (*p - centre).dot(axis);
        lo = lo.min(t);
        hi = hi.max(t);
    }
    (hi - lo > 0.15 && hi - lo < 2.0).then_some([centre + axis * lo, centre + axis * hi])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wiper_is_known_by_what_turns_it_and_its_arm_by_its_pivot() {
        assert!(moves_blade("wiperpos_R"));
        assert!(!moves_blade("cp_wischer_einaus_sw"));
        assert!(!moves_blade("Velocity"));
        // (the left wiper of an Ikarus 260)
        let pivots = [
            Vec3::new(-0.637, 5.479, 1.759),
            Vec3::new(-0.667, 5.479, 1.729),
            Vec3::new(-0.187, 5.373, 2.227),
        ];
        let blade = [
            Vec3::new(-0.187, 5.318, 2.475),
            Vec3::new(-0.187, 5.403, 1.951),
        ];
        let arm = [
            Vec3::new(-0.181, 5.384, 2.235),
            Vec3::new(-0.642, 5.478, 1.752),
        ];
        assert!(!turns_on_its_end(blade, pivots.into_iter()));
        assert!(turns_on_its_end(arm, pivots[..2].iter().copied()));
    }
}
