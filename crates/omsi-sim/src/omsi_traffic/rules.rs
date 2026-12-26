//! `TPathRule_Road`: the `[rule]` lines of one path (§1.1, §1.6, §3.2).

use omsi_map::MapRule;

/// §1.6: `TPathRule.priority` of a path nobody set a priority on (0x5a5e0e).
pub const DEFAULT_PRIORITY: u8 = 128;

#[derive(Debug, Clone, PartialEq)]
pub struct PathRule {
    /// §1.6: compared between a path and the one crossing it.
    pub priority: u8,
    /// `trafficdensity` per vehicle group; a group without one has 1 (0x5a5deb).
    pub density: Vec<(u16, f32)>,
    /// §3.2: km/h.
    pub speedlimit: Option<f32>,
    pub overtaking_prohib: bool,
    pub cars_prohibited: bool,
    pub trucks_allowed: bool,
    pub buses_allowed: bool,
}

impl Default for PathRule {
    fn default() -> Self {
        PathRule {
            priority: DEFAULT_PRIORITY,
            density: Vec::new(),
            speedlimit: None,
            overtaking_prohib: false,
            cars_prohibited: false,
            trucks_allowed: false,
            buses_allowed: false,
        }
    }
}

impl PathRule {
    /// The rule of path `path` after the map's `[rule]` and `[kill_rule]` lines, applied in
    /// file order as `SetRule` does (0x5a5fc4): a kill puts the default back.
    pub fn from_map(rules: &[MapRule], path: usize) -> PathRule {
        let mut out = PathRule::default();
        for r in rules.iter().filter(|r| r.path_index == path as i32) {
            let set = !r.kill;
            match r.kind.to_ascii_lowercase().as_str() {
                "priority" => {
                    out.priority = if set {
                        r.value.round().clamp(0.0, 255.0) as u8
                    } else {
                        DEFAULT_PRIORITY
                    }
                }
                "trafficdensity" => {
                    let group = r.extra.max(0.0) as u16;
                    out.density.retain(|(g, _)| *g != group);
                    if set {
                        out.density.push((group, r.value as f32));
                    }
                }
                "speedlimit" => out.speedlimit = set.then_some(r.value as f32),
                "overtaking_prohib" => out.overtaking_prohib = set,
                "no_cars" => out.cars_prohibited = set,
                "trucks" => out.trucks_allowed = set,
                "bus" => out.buses_allowed = set,
                _ => {}
            }
        }
        out
    }

    /// The density the rule itself sets for a group; 1 without one.
    pub fn density_of(&self, group: u16) -> f32 {
        self.own_density(group).unwrap_or(1.0)
    }

    fn own_density(&self, group: u16) -> Option<f32> {
        self.density.iter().find(|(g, _)| *g == group).map(|e| e.1)
    }

    /// `TPathRule.GetDensity(uvg)` (0x5a5c1c). `defaults` is `defaultdensity` of every
    /// vehicle group: a group the rule sets no density for has none where its default is 0,
    /// 1 where the default names itself or a later group, and else the density of the
    /// group (1-based) the default names.
    pub fn density(&self, group: u16, defaults: &[u32]) -> f32 {
        let mut g = group as usize;
        loop {
            let Some(default) = defaults.get(g) else {
                return 1.0;
            };
            if let Some(own) = self.own_density(g as u16) {
                return own;
            }
            if *default == 0 {
                return 0.0;
            }
            if g < *default as usize {
                return 1.0;
            }
            g = *default as usize - 1;
        }
    }
}
