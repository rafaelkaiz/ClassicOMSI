//! The AI list and the vehicle groups of a map, from its files.

use super::super::ailist::{AiGroup, AiList, AiType};
use super::super::density::VehGroup;
use super::super::vehicle::VehicleParams;

/// One vehicle file of the random traffic and the group of `ailists.cfg` it is listed in.
#[derive(Debug, Clone)]
pub struct ListedVehicle {
    pub params: VehicleParams,
    /// The number written behind the file in the list.
    pub count: f32,
    pub group: usize,
}

/// One group of the random traffic: its place in `unsched_vehgroups.txt` (None on a map
/// without the file), and its `unsched_trafficdens.txt` entry.
#[derive(Debug, Clone, Default)]
pub struct ListedGroup {
    pub uvg: Option<usize>,
    /// The factor of the group's density, with or without a curve for the day.
    pub factor: f32,
    /// (`[set_day_of_week]` mask: 0 every day, +1 weekdays, +2 Saturday, +4 Sunday; points).
    pub curves: Vec<(i32, Vec<(f32, f32)>)>,
}

/// §2.1, §2.4: the AI list and the vehicle groups of a map. `defaults` are the numbers of
/// `unsched_vehgroups.txt` in file order (empty without the file: the one group of the
/// list is then group 0). `AiList::all_veh` is parallel to `vehicles`.
pub fn lists(
    vehicles: &[ListedVehicle],
    groups: &[ListedGroup],
    defaults: &[i32],
) -> (AiList, Vec<VehGroup>) {
    let mut ai = AiList {
        all_veh: vehicles.iter().map(|v| v.params.clone()).collect(),
        groups: vec![AiGroup::default(); groups.len()],
        random_group: 0,
    };
    for (i, v) in vehicles.iter().enumerate() {
        if let Some(g) = ai.groups.get_mut(v.group) {
            g.types.push(AiType {
                vehicle: i,
                nonused_count: v.count.round().max(0.0) as u32,
            });
        }
    }
    let curve = |g: &ListedGroup, bit: i32| {
        g.curves
            .iter()
            .find(|(mask, points)| !points.is_empty() && (*mask == 0 || mask & bit != 0))
            .map(|(_, points)| points.clone())
            .unwrap_or_default()
    };
    let veh_group = |index: usize, g: Option<&ListedGroup>, default: i32| {
        let mut out = VehGroup::new(index);
        out.default_density = default.max(0) as u32;
        if let Some(g) = g {
            out.density_factor = g.factor;
            out.weekday = curve(g, 1);
            out.saturday = curve(g, 2);
            out.sunday = curve(g, 4);
        }
        out
    };
    if defaults.is_empty() {
        let vg = (0..groups.len().min(1))
            .map(|i| veh_group(i, groups.get(i), 1))
            .collect();
        return (ai, vg);
    }
    let mut vg = Vec::with_capacity(defaults.len());
    for (u, default) in defaults.iter().enumerate() {
        match groups.iter().position(|g| g.uvg == Some(u)) {
            Some(i) => vg.push(veh_group(i, groups.get(i), *default)),
            None => {
                ai.groups.push(AiGroup::default());
                vg.push(veh_group(ai.groups.len() - 1, None, *default));
            }
        }
    }
    (ai, vg)
}
