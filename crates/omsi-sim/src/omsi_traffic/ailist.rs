//! Which vehicle a spawn makes (§2.4): the AI lists of `ailists.cfg`.

use super::vehicle::{DelphiRandom, VehicleParams};

/// `TAIGroupTyp`: a vehicle of a group and how many of it are free to use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AiType {
    /// Index into `AiList::all_veh`.
    pub vehicle: usize,
    /// `nonused_count`: the count written in the list (1 without one).
    pub nonused_count: u32,
}

/// `TAIGroup`: one `[aigroup]` / `[aigroup_2]`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AiGroup {
    pub ident: String,
    pub types: Vec<AiType>,
}

impl AiGroup {
    /// The group's `nonused_count`: the sum of its types'.
    pub fn nonused_count(&self) -> u32 {
        self.types.iter().map(|t| t.nonused_count).sum()
    }

    /// §2.4 `AILists_RandomVeh` (0x782ba4): a type drawn with a probability proportional
    /// to its count; the index into `all_veh`.
    pub fn random_veh(&self, rng: &mut DelphiRandom) -> Option<usize> {
        let mut r = rng.below(self.nonused_count() as i32) as u32;
        for t in &self.types {
            if r < t.nonused_count {
                return Some(t.vehicle);
            }
            r -= t.nonused_count;
        }
        None
    }
}

/// `TAIList`: the vehicles the map's traffic is made of.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AiList {
    /// `allVeh`: what the AI needs from each vehicle file.
    pub all_veh: Vec<VehicleParams>,
    pub groups: Vec<AiGroup>,
    /// `randomgroup`: the group maps before version 11 fill the road from (§2.6).
    pub random_group: usize,
}

impl AiList {
    /// A vehicle of group `group`: its index in `all_veh`.
    pub fn draw(&self, group: usize, rng: &mut DelphiRandom) -> Option<usize> {
        let v = self.groups.get(group)?.random_veh(rng)?;
        (v < self.all_veh.len()).then_some(v)
    }
}
