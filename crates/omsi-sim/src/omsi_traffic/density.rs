//! The traffic densities (§2.1): the settings, the vehicle groups and their factor of the
//! time of day, `AIDens` per path, the vehicles counted on paths and path lines.

use hashbrown::HashMap;
use omsi_map::global::curve_at;

use super::network::Network;
use super::path::{PathId, PathLink, TYP_FOOT, TYP_ROAD};
use super::place::PathInfo;
use super::vehicle::{DelphiRandom, Densities};

/// §2.1: vehicles a road path should carry per metre at density 1 (one per 50 m).
pub const ROAD_DENS_PER_M: f32 = 0.02;
/// §2.1: the same for a footpath.
pub const FOOT_DENS_PER_M: f32 = 0.01;
/// §2.1: `AIDensRel` where `AIDens` is 0.
pub const REL_WITHOUT_DENS: f32 = 10_000.0;
/// §2.3: `NextEmitTime` of a path that never emits.
pub const EMIT_NEVER: u32 = 4_000_000_000;
/// §2.3: the speed (m/s) that turns vehicles per metre into vehicles per second.
pub const EMIT_SPEED: f32 = 14.0;

/// §2.1: the options the traffic reads from `options.cfg`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    /// `[AIMaxCountRandom]`, first value: the most random vehicles at once.
    pub max_random: u32,
    /// `[AIUnschedFactor]`, per cent.
    pub unsched_factor: f32,
    /// `[AIMaxCountParked]`, per cent.
    pub max_parked: i32,
}

/// The day the group curves go by (§2.1 `SetTime`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DayKind {
    Weekday,
    Saturday,
    Sunday,
}

/// `TUnschedVehGroup` (§2.1); its index is the `uvg` of a vehicle. A curve is a list of
/// (hour, factor) points, empty when the group has none.
#[derive(Debug, Clone, PartialEq)]
pub struct VehGroup {
    /// The group of the AI list its vehicles are drawn from.
    pub ailist_index: usize,
    /// The group (1-based) whose density this one copies without a curve of its own; 0 none.
    pub default_density: u32,
    /// The second value of the group's `[group]` entry (0x7869e2); 1 without one.
    pub density_factor: f32,
    pub act_trafficdensity: f32,
    /// The density `extended_trafficdens.txt` gives the group now, its scale in it: it goes
    /// before the curves and the factor.
    pub extended: Option<f32>,
    pub weekday: Vec<(f32, f32)>,
    pub saturday: Vec<(f32, f32)>,
    pub sunday: Vec<(f32, f32)>,
}

impl VehGroup {
    /// A group with density 1 on every path whose rule sets none for it.
    pub fn new(ailist_index: usize) -> VehGroup {
        VehGroup {
            ailist_index,
            default_density: u32::MAX,
            density_factor: 1.0,
            act_trafficdensity: 1.0,
            extended: None,
            weekday: Vec::new(),
            saturday: Vec::new(),
            sunday: Vec::new(),
        }
    }
}

/// The density values of one path (`TPathSegment` +0x194, +0x1b8..+0x1c0, +0x1ec).
#[derive(Debug, Clone, PartialEq)]
pub struct PathDens {
    pub line: u32,
    pub ai_dens: Vec<f32>,
    pub act: Vec<i32>,
    pub rel: Vec<f32>,
    /// `NextEmitTime` (ms); 0 until the path's tile was first filled.
    pub next_emit: Vec<u32>,
}

/// `TPathLine` (§2.1).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PathLine {
    pub paths: Vec<PathId>,
    pub length: f32,
    pub ai_dens: Vec<f32>,
    pub act: Vec<i32>,
    pub rel: Vec<f32>,
    pub rel_max: Vec<f32>,
    /// `LastEmitTime` (ms).
    pub last_emit: u32,
}

/// `AIDens`, `AIDensAct`, `AIDensRel` of the paths and the path lines, with the groups.
#[derive(Debug, Clone, Default)]
pub struct TrafficDensities {
    pub groups: Vec<VehGroup>,
    /// `TMap.act_trafficdensity_road` and `_passenger`.
    pub act_road: f32,
    pub act_passenger: f32,
    pub paths: HashMap<PathId, PathDens>,
    pub lines: Vec<PathLine>,
}

impl TrafficDensities {
    pub fn new(groups: Vec<VehGroup>) -> TrafficDensities {
        TrafficDensities {
            groups,
            act_road: 1.0,
            act_passenger: 1.0,
            paths: HashMap::new(),
            lines: Vec::new(),
        }
    }

    /// §2.1 `SetTime` (0x707b94): the factors of the time of day. `road` and `passenger`
    /// are the map's `[trafficdensity_road]` and `[trafficdensity_passenger]` curves.
    pub fn set_time(
        &mut self,
        settings: &Settings,
        road: &[(f32, f32)],
        passenger: &[(f32, f32)],
        (day, holiday): (DayKind, bool),
        hour: f32,
    ) {
        let factor = settings.unsched_factor / 100.0;
        self.act_road = curve_at(road, hour) * factor;
        self.act_passenger = curve_at(passenger, hour);
        for i in 0..self.groups.len() {
            let g = &self.groups[i];
            let of_the_day = match day {
                DayKind::Sunday => &g.sunday,
                DayKind::Saturday => &g.saturday,
                DayKind::Weekday => &g.weekday,
            };
            let own = if holiday && !g.sunday.is_empty() {
                Some(&g.sunday)
            } else {
                Some(of_the_day).filter(|c| !c.is_empty())
            };
            let act = match own {
                _ if g.extended.is_some() => g.extended.unwrap_or(0.0) * factor,
                Some(curve) => curve_at(curve, hour) * factor,
                None if g.default_density >= 1 && g.default_density as usize <= i => {
                    self.groups[g.default_density as usize - 1].act_trafficdensity
                }
                None => self.act_road,
            };
            self.groups[i].act_trafficdensity = act;
        }
    }

    /// §2.1: the values of every path and the path lines (`PathSegmentPostCalc`
    /// 0x721e86..0x7223ac); call after `Network::post_calc`. A path that is still there
    /// keeps its `AIDens` and emission times.
    pub fn rebuild(&mut self, net: &Network) {
        let n = self.groups.len();
        let defaults: Vec<u32> = self.groups.iter().map(|g| g.default_density).collect();
        let mut old = std::mem::take(&mut self.paths);
        for id in net.path_ids() {
            let seg = net.path(id).unwrap();
            let kept = old.remove(&id).filter(|p| p.ai_dens.len() == n);
            let mut p = kept.unwrap_or_else(|| {
                let per_m = if seg.typ == TYP_FOOT {
                    FOOT_DENS_PER_M
                } else {
                    ROAD_DENS_PER_M
                };
                PathDens {
                    line: u32::MAX,
                    ai_dens: (0..n)
                        .map(|g| per_m * seg.length * seg.rule.density(g as u16, &defaults))
                        .collect(),
                    act: vec![0; n],
                    rel: vec![0.0; n],
                    next_emit: vec![0; n],
                }
            });
            p.line = u32::MAX;
            self.paths.insert(id, p);
        }
        self.lines.clear();
        for id in net.path_ids() {
            if self.paths[&id].line != u32::MAX {
                continue;
            }
            let line = self.lines.len() as u32;
            self.lines.push(PathLine {
                ai_dens: vec![0.0; n],
                act: vec![0; n],
                rel: vec![0.0; n],
                rel_max: vec![0.0; n],
                ..PathLine::default()
            });
            self.extend_line(net, id, line);
            let l = &mut self.lines[line as usize];
            for p in &l.paths {
                for g in 0..n {
                    l.ai_dens[g] += self.paths[p].ai_dens[g];
                }
            }
            if log::log_enabled!(log::Level::Debug) && n > 0 && l.length > 300.0 {
                let road = l
                    .paths
                    .first()
                    .and_then(|p| net.path(*p))
                    .is_some_and(|s| s.typ != TYP_FOOT);
                if road && l.ai_dens[0] < 0.01 * l.length {
                    let parts: Vec<String> = l
                        .paths
                        .iter()
                        .filter_map(|p| Some((net.path(*p)?, self.paths.get(p)?)))
                        .map(|(s, d)| {
                            format!(
                                "{}:{} len {:.0} dens {:.2} rule {:?}",
                                s.parent_id, s.parent_path, s.length, d.ai_dens[0], s.rule.density
                            )
                        })
                        .collect();
                    log::debug!(
                        "omsi thin line {line}: length {:.0} dens {:.2}: {}",
                        l.length,
                        l.ai_dens[0],
                        parts.join("; ")
                    );
                }
            }
        }
    }

    /// §2.1 (0x720b50): the line takes the path and goes on through its ends; where the
    /// path may be left that way only through a single link, and against the traffic only
    /// into a path that joins nothing else there.
    fn extend_line(&mut self, net: &Network, first: PathId, line: u32) {
        let mut todo: Vec<(PathId, Option<PathId>)> = vec![(first, None)];
        while let Some((id, from)) = todo.pop() {
            let (Some(seg), Some(p)) = (net.path(id), self.paths.get_mut(&id)) else {
                continue;
            };
            if p.line != u32::MAX {
                continue;
            }
            p.line = line;
            let l = &mut self.lines[line as usize];
            l.paths.push(id);
            l.length += seg.length;
            let mut found = Vec::new();
            let mut side = |links: &[PathLink], with_traffic: bool, two_way: bool, next: bool| {
                if links.is_empty() || ((with_traffic || two_way) && links.len() != 1) {
                    return;
                }
                for link in links {
                    let Some(other) = net.path(link.path) else {
                        continue;
                    };
                    if Some(link.path) == from {
                        continue;
                    }
                    let joint = if link.rev == next {
                        &other.next
                    } else {
                        &other.previous
                    };
                    if (with_traffic && !two_way) || joint.len() == 1 {
                        found.push((link.path, Some(id)));
                    }
                }
            };
            side(&seg.next, seg.reverse == 0, seg.reverse == 2, true);
            side(&seg.previous, seg.reverse == 1, seg.reverse == 2, false);
            todo.extend(found.into_iter().rev());
        }
    }

    /// §1.5 `ClearAllBelegungenAndDens` (0x71d114): nothing counted yet this frame.
    pub fn clear_counts(&mut self) {
        for p in self.paths.values_mut() {
            p.act.fill(0);
        }
        for l in &mut self.lines {
            l.act.fill(0);
        }
    }

    /// §2.1 `AddBelegung` (0x713f09..0x714010): the body counts on its path, on its path's
    /// line and on the line of the path it chose at the first fork ahead.
    pub fn count(&mut self, net: &Network, info: &PathInfo) {
        let g = info.uvg as usize;
        let Some(line) = self.paths.get(&info.path).map(|p| p.line) else {
            return;
        };
        self.bump_line(line, g, 1);
        if let Some(chosen) = fork_choice(net, info) {
            if let Some(other) = self.paths.get(&chosen).map(|p| p.line) {
                if other != line {
                    self.bump_line(other, g, 1);
                }
            }
        }
        if let Some(a) = self
            .paths
            .get_mut(&info.path)
            .and_then(|p| p.act.get_mut(g))
        {
            *a += 1;
        }
    }

    fn bump_line(&mut self, line: u32, g: usize, by: i32) {
        if let Some(a) = self
            .lines
            .get_mut(line as usize)
            .and_then(|l| l.act.get_mut(g))
        {
            *a += by;
        }
    }

    /// §2.1 `CalculateAllDensities` (0x723d10): `AIDensRel` of every path and line.
    pub fn calculate_all(&mut self, net: &Network) {
        let (road, passenger) = (self.act_road, self.act_passenger);
        for (id, p) in self.paths.iter_mut() {
            let factor = match net.path(*id).map(|s| s.typ) {
                Some(TYP_ROAD) => road,
                _ => passenger,
            };
            for g in 0..p.ai_dens.len() {
                p.rel[g] = if p.ai_dens[g] > 0.0 {
                    p.act[g] as f32 / (p.ai_dens[g] * factor)
                } else {
                    REL_WITHOUT_DENS
                };
            }
        }
        for line in 0..self.lines.len() as u32 {
            for g in 0..self.groups.len() {
                self.calculate_line(net, line, g);
            }
        }
    }

    /// §2.1 `CalculatePathLineDensity` (0x7239cc).
    pub fn calculate_line(&mut self, net: &Network, line: u32, g: usize) {
        let Some(l) = self.lines.get_mut(line as usize) else {
            return;
        };
        if g >= l.ai_dens.len() {
            return;
        }
        l.rel[g] = if l.ai_dens[g] > 0.0 {
            let typ = l.paths.first().and_then(|p| net.path(*p)).map(|s| s.typ);
            let factor = match typ {
                Some(TYP_ROAD) => self.act_road,
                Some(TYP_FOOT) => self.act_passenger,
                _ => 1.0,
            };
            l.act[g] as f32 / (l.ai_dens[g] * factor)
        } else {
            REL_WITHOUT_DENS
        };
        l.rel_max[g] = 0.0;
        for p in &l.paths {
            if let Some(p) = self.paths.get(p) {
                if p.act[g] > 1 && p.rel[g] > l.rel_max[g] {
                    l.rel_max[g] = p.rel[g];
                }
            }
        }
    }

    pub fn line_of(&self, path: PathId) -> Option<&PathLine> {
        self.lines.get(self.paths.get(&path)?.line as usize)
    }

    /// §2.1 (0x6fd240): the vehicles of group `g` the path should carry right now.
    pub fn dens_now(&self, path: PathId, g: usize) -> f32 {
        let (Some(p), Some(group)) = (self.paths.get(&path), self.groups.get(g)) else {
            return 0.0;
        };
        let scale = group.extended.map_or(group.density_factor, |_| 1.0);
        p.ai_dens[g] * group.act_trafficdensity * scale
    }

    /// §2.3 (0x6fd120): when the path next emits a vehicle of group `g`, at a mean gap of
    /// 1 / (14 m/s × vehicles per metre). `now` is the simulation clock in ms.
    pub fn set_emit_time(
        &mut self,
        path: PathId,
        g: usize,
        length: f32,
        now: u32,
        rng: &mut DelphiRandom,
    ) {
        let dens = self.dens_now(path, g);
        let Some(slot) = self
            .paths
            .get_mut(&path)
            .and_then(|p| p.next_emit.get_mut(g))
        else {
            return;
        };
        *slot = if dens == 0.0 {
            EMIT_NEVER
        } else {
            let per_m = (dens / length).max(1e-7);
            let gap = (rng.unit() * 2.0 * 1000.0 / (EMIT_SPEED * per_m)).round();
            now.saturating_add(gap.min(EMIT_NEVER as f32) as u32)
        };
    }
}

/// `nextpathSeg[0]`: the path the body chose at the first fork ahead of it.
fn fork_choice(net: &Network, info: &PathInfo) -> Option<PathId> {
    let (fork, idx) = info.forks[0]?;
    let seg = net.path(fork)?;
    let against = match seg.reverse {
        0 => false,
        1 => true,
        _ => fork == info.path && info.reverse,
    };
    seg.links_ahead(against)
        .get(usize::try_from(idx).ok()?)
        .map(|l| l.path)
}

impl Densities for TrafficDensities {
    fn ai_dens(&self, _net: &Network, path: PathId, uvg: u16) -> f32 {
        self.paths
            .get(&path)
            .and_then(|p| p.ai_dens.get(uvg as usize))
            .copied()
            .unwrap_or(0.0)
    }

    fn path_rel(&self, path: PathId, uvg: u16) -> f32 {
        self.paths
            .get(&path)
            .and_then(|p| p.rel.get(uvg as usize))
            .copied()
            .unwrap_or(REL_WITHOUT_DENS)
    }

    fn line_rel(&self, path: PathId, uvg: u16) -> f32 {
        self.line_of(path)
            .and_then(|l| l.rel.get(uvg as usize))
            .copied()
            .unwrap_or(REL_WITHOUT_DENS)
    }

    /// §3.8 (0x71b9f8..0x71bb04): one vehicle less on the old line, one more on the new.
    fn lane_changed(&mut self, from: PathId, to: PathId, uvg: u16) {
        let g = uvg as usize;
        for (path, by) in [(from, -1), (to, 1)] {
            if let Some(line) = self.paths.get(&path).map(|p| p.line) {
                self.bump_line(line, g, by);
                self.relate_line(line, g);
            }
        }
    }
}

impl TrafficDensities {
    /// `AIDensRel` of a line from its count, by the road factor (lane changes are a road
    /// matter).
    fn relate_line(&mut self, line: u32, g: usize) {
        let road = self.act_road;
        if let Some(l) = self.lines.get_mut(line as usize) {
            if g < l.ai_dens.len() {
                l.rel[g] = if l.ai_dens[g] > 0.0 {
                    l.act[g] as f32 / (l.ai_dens[g] * road)
                } else {
                    REL_WITHOUT_DENS
                };
            }
        }
    }
}
