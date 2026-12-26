//! Where random traffic lives (§2.2): the near tiles, the path starts and `AISum`.

use super::density::TrafficDensities;
use super::network::Network;
use super::path::{PathId, PathLink, PathSegment};

/// §2.6: maps up to this version skip paths whose rule gives group 0 no density.
pub const OLD_MAP_VERSION: u32 = 10;

/// `isnearkachel` and its companions of every tile, `PathStarts` and `AISum`.
#[derive(Debug, Clone, Default)]
pub struct NearTiles {
    /// The tile the player is on.
    pub centre: Option<(i32, i32)>,
    /// The tiles the other players of a network session are on: the tiles round each are
    /// near as well.
    others: Vec<(i32, i32)>,
    /// The same with a tile for every player on it.
    heads: Vec<(i32, i32)>,
    near: Vec<bool>,
    prev: Vec<bool>,
    new: Vec<bool>,
    /// `TMap.newNearKachelnExist`.
    pub new_exist: bool,
    /// `PathStarts[typ]`.
    pub starts: [Vec<PathId>; 3],
    /// `AISum[uvg]`: the summed `AIDens` of the road paths without crossings on the tiles
    /// that have just become near; 0 in every other frame.
    pub ai_sum: Vec<f32>,
}

impl NearTiles {
    /// `isnearkachel`: the tile is the player's or one of the eight round it.
    pub fn is_near(&self, tile: u32) -> bool {
        self.near.get(tile as usize).copied().unwrap_or(false)
    }

    /// `new_isnearkachel`: near since this frame.
    pub fn is_new(&self, tile: u32) -> bool {
        self.new.get(tile as usize).copied().unwrap_or(false)
    }

    /// §2.2 once a frame: `SetPosMat` (0x7a07f0), `MoveCenterkachel` (0x70751c) when the
    /// player's tile changed, and `CheckNewNearKacheln` (0x7a63bc).
    pub fn update(
        &mut self,
        net: &Network,
        dens: &TrafficDensities,
        centre: (i32, i32),
        map_version: u32,
    ) {
        let n = net.tiles.len();
        self.prev.resize(n, false);
        self.new.resize(n, false);
        self.mark_near(net, centre);
        if self.centre != Some(centre) {
            self.centre = Some(centre);
            self.generate_path_starts(net, map_version);
        }
        let mut any = false;
        for i in 0..n {
            any |= self.new[i];
            self.new[i] = self.near[i] && !self.prev[i];
            any |= self.new[i];
            self.prev[i] = self.near[i];
        }
        self.new_exist = any;
        if any {
            self.calc_ai_sum(net, dens);
        }
    }

    /// The near tiles count as just become near for the rest of this frame: for bodies
    /// made after their tiles came, which Omsi.exe makes before. False without a near tile.
    pub fn renew(&mut self, net: &Network, dens: &TrafficDensities) -> bool {
        if !self.near.iter().any(|n| *n) {
            return false;
        }
        self.new = self.near.clone();
        self.new_exist = true;
        self.calc_ai_sum(net, dens);
        true
    }

    /// The tiles of the other players; the path starts are listed again when they change.
    pub fn set_others(&mut self, mut others: Vec<(i32, i32)>) {
        others.sort_unstable();
        self.heads = others.clone();
        others.dedup();
        if others != self.others {
            self.others = others;
            self.centre = None;
        }
    }

    /// The tile of every player of the session, this game's first.
    pub fn players(&self) -> Vec<(i32, i32)> {
        self.centre
            .into_iter()
            .chain(self.heads.iter().copied())
            .collect()
    }

    fn mark_near(&mut self, net: &Network, centre: (i32, i32)) {
        self.near.resize(net.tiles.len(), false);
        for (i, t) in net.tiles.iter().enumerate() {
            self.near[i] = net.tile_loaded(i as u32)
                && std::iter::once(&centre)
                    .chain(&self.others)
                    .any(|c| (t.coord.0 - c.0).abs() <= 1 && (t.coord.1 - c.1).abs() <= 1);
        }
    }

    /// Tiles were loaded or unloaded while the player stood still. Omsi.exe has the near
    /// tiles in place before it lists the path starts (0x707510, then 0x70751c); here a tile
    /// may arrive later, so the starts are listed again over the tiles that are near now.
    pub fn network_changed(&mut self, net: &Network, map_version: u32) {
        if let Some(centre) = self.centre {
            self.mark_near(net, centre);
            self.generate_path_starts(net, map_version);
        }
    }

    /// §2.2 `GeneratePathStarts` (0x722d50): the paths of the near tiles where traffic
    /// comes into the near area.
    pub fn generate_path_starts(&mut self, net: &Network, map_version: u32) {
        for list in &mut self.starts {
            list.clear();
        }
        let on_near = |links: &[PathLink]| links.iter().any(|l| self.is_near(l.path.tile));
        let mut found = Vec::new();
        for id in net.path_ids().filter(|id| self.is_near(id.tile)) {
            let seg = net.path(id).unwrap();
            if seg.typ > 2 || skipped_on_old_maps(seg, map_version) {
                continue;
            }
            let (has_next, has_prev) = (on_near(&seg.next), on_near(&seg.previous));
            if has_next && has_prev {
                continue;
            }
            if seg.reverse == 2
                || (seg.reverse == 0 && !has_prev)
                || (seg.reverse == 1 && !has_next)
            {
                found.push((seg.typ, id));
            }
        }
        for (typ, id) in found {
            self.starts[typ as usize].push(id);
        }
    }

    /// §2.2 `CalcAISum` (0x720f74).
    fn calc_ai_sum(&mut self, net: &Network, dens: &TrafficDensities) {
        let mut ai_sum = vec![0.0; dens.groups.len()];
        for id in net.path_ids().filter(|id| self.is_new(id.tile)) {
            let seg = net.path(id).unwrap();
            if seg.typ != 0 || !seg.crossings.is_empty() {
                continue;
            }
            if let Some(p) = dens.paths.get(&id) {
                for (sum, d) in ai_sum.iter_mut().zip(&p.ai_dens) {
                    *sum += d;
                }
            }
        }
        self.ai_sum = ai_sum;
    }

    /// §2.6 (0x7208b0): a path of type `typ` without crossings on a tile that has just
    /// become near, drawn by its `AIDens[uvg]`; `r` runs from 0 to `AISum[uvg]`. The
    /// candidate before the one that passes `r` is taken, the last when none does.
    pub fn draw(
        &self,
        net: &Network,
        dens: &TrafficDensities,
        typ: u8,
        uvg: usize,
        r: f32,
        map_version: u32,
    ) -> Option<PathId> {
        let mut sum = 0.0;
        let mut last = None;
        for id in net.path_ids().filter(|id| self.is_new(id.tile)) {
            let seg = net.path(id).unwrap();
            if skipped_on_old_maps(seg, map_version) || seg.typ != typ || !seg.crossings.is_empty()
            {
                continue;
            }
            if r < sum {
                return last;
            }
            sum += dens
                .paths
                .get(&id)
                .and_then(|p| p.ai_dens.get(uvg))
                .copied()
                .unwrap_or(0.0);
            last = Some(id);
        }
        last
    }
}

/// §2.2 (0x720984..0x720a18): on maps of version ≤ 10 a path whose rule has density 0 for
/// the first group takes no traffic.
fn skipped_on_old_maps(seg: &PathSegment, map_version: u32) -> bool {
    map_version <= OLD_MAP_VERSION && seg.rule.density_of(0) == 0.0
}
