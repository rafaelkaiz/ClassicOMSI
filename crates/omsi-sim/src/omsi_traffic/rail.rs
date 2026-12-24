//! Switches and signal routes (§8.2..§8.4): the state rail vehicles read and write on the
//! network.

use super::lanes::TrackList;
use super::network::Network;
use super::path::{GroupId, PathId};

/// §8.2: a switch lies at a path's `switchdir` when the two differ by less than this.
pub const SWITCH_TOLERANCE: f32 = 0.1;
/// §8.2: `blockiert` of a switch's path the switch is not set to is its `switchdir` plus this.
pub const SWITCH_BLOCK: u8 = 10;
/// §8.2: a rail vehicle sets a switch itself from this far (m, 0x7179df).
pub const SWITCH_REACH: f32 = 10.0;
/// §8.4: a rail vehicle stops this far before a route that is not open (m, 0x7179bc).
pub const SIGNAL_MARGIN: f32 = 20.0;

/// A switch object (§8.2): the group of its paths and `switchpos`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Switch {
    pub group: GroupId,
    pub pos: f32,
}

/// A route of `signalroutes.cfg` as the map gives it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RouteSpec {
    pub entries: Vec<PathId>,
    pub speedlimit: f32,
    /// The route starts against its first path; `None` when the file leaves it open (255).
    pub reverse: Option<bool>,
    /// Other routes that may not be set together with this one.
    pub excludes: Vec<usize>,
}

/// A signal route (§8.3).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Route {
    pub entries: Vec<PathId>,
    pub speedlimit: f32,
    pub auto: bool,
    pub reverse: bool,
    /// (index into `Rail::switches`, the wanted position).
    pub switches: Vec<(usize, i8)>,
    pub excludes: Vec<usize>,
    pub last_switch: usize,
    pub open: bool,
    pub set: bool,
    pub occupied_before: bool,
    pub occupied: bool,
    pub requested: bool,
    pub past_switches: bool,
}

/// The rail state of a map.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Rail {
    /// `TMap.realrail`: the move follows the switches (§8.2).
    pub realrail: bool,
    pub switches: Vec<Switch>,
    pub routes: Vec<Route>,
}

impl Rail {
    pub fn switch_of(&self, group: GroupId) -> Option<usize> {
        self.switches.iter().position(|s| s.group == group)
    }
}

impl Network {
    /// Makes the object behind `group` a switch, lying at position 0.
    pub fn add_switch(&mut self, group: GroupId) -> usize {
        if let Some(i) = self.rail.switch_of(group) {
            return i;
        }
        self.rail.switches.push(Switch { group, pos: 0.0 });
        let i = self.rail.switches.len() - 1;
        self.refresh_switch(i);
        i
    }

    /// The switch `path` belongs to.
    pub fn switch_at(&self, path: PathId) -> Option<usize> {
        self.rail.switch_of(self.path(path)?.group)
    }

    /// §8.2 (0x611cfd): `blockiert` of every switch's paths from where the switch lies; once
    /// a frame.
    pub fn refresh_switches(&mut self) {
        for i in 0..self.rail.switches.len() {
            self.refresh_switch(i);
        }
    }

    fn refresh_switch(&mut self, i: usize) {
        let Switch { group, pos } = self.rail.switches[i];
        let paths = self
            .group(group)
            .map(|g| g.paths.clone())
            .unwrap_or_default();
        for id in paths {
            let Some(seg) = self.path_mut(id) else {
                continue;
            };
            let lies = (seg.switchdir as f32 - pos).abs() < SWITCH_TOLERANCE;
            seg.blockiert = if seg.switchdir < 0 || lies {
                0
            } else {
                seg.switchdir as u8 + SWITCH_BLOCK
            };
        }
    }

    /// §8.2 `SetSwitch` (0x611d9c): with `only_if_free` not while a body is on the switch.
    pub fn set_switch(&mut self, switch: usize, pos: f32, only_if_free: bool) -> bool {
        let Some(group) = self.rail.switches.get(switch).map(|s| s.group) else {
            return false;
        };
        if only_if_free && self.group(group).is_some_and(|g| !g.occupancy.is_empty()) {
            return false;
        }
        self.rail.switches[switch].pos = pos;
        true
    }

    /// §8.3: adds a route, works out its direction and its switches and tells its paths.
    pub fn add_route(&mut self, spec: RouteSpec) -> usize {
        let index = self.rail.routes.len();
        let reverse = spec.reverse.unwrap_or_else(|| {
            let second = spec.entries.get(1);
            spec.entries
                .first()
                .and_then(|p| self.path(*p))
                .is_some_and(|s| s.previous.iter().any(|l| Some(&l.path) == second))
        });
        let mut route = Route {
            speedlimit: spec.speedlimit,
            reverse,
            excludes: spec.excludes,
            ..Route::default()
        };
        for (i, id) in spec.entries.iter().enumerate() {
            let Some(seg) = self.path(*id) else { continue };
            let dir = seg.switchdir;
            if let (true, Some(sw)) = (dir >= 0, self.rail.switch_of(seg.group)) {
                route.last_switch = i;
                route.switches.push((sw, dir));
            }
            if let Some(seg) = self.path_mut(*id) {
                seg.routes.push((index as u32, i as u32));
            }
        }
        route.entries = spec.entries;
        self.rail.routes.push(route);
        index
    }

    /// §8.4 (0x690f1c): one frame of the signal manager. `rail_paths` are the paths of every
    /// rail car on the network.
    pub fn update_routes(&mut self, rail_paths: impl IntoIterator<Item = PathId>) {
        for r in &mut self.rail.routes {
            r.occupied_before = r.occupied;
            r.occupied = false;
            r.past_switches = true;
        }
        for id in rail_paths {
            let Some(seg) = self.path(id) else { continue };
            for (route, index) in seg.routes.clone() {
                let r = &mut self.rail.routes[route as usize];
                r.occupied = true;
                if (index as usize) < r.last_switch {
                    r.past_switches = false;
                }
            }
        }
        for i in 0..self.rail.routes.len() {
            let r = &self.rail.routes[i];
            if r.occupied {
                if r.set && r.past_switches {
                    self.rail.routes[i].set = false;
                }
            } else if r.set {
                if r.occupied_before {
                    self.rail.routes[i].set = false;
                }
            } else if r.auto || r.requested {
                self.try_set_route(i);
            }
            let lies = |net: &Network, (sw, want): (usize, i8)| {
                (want as f32 - net.rail.switches[sw].pos).abs() < SWITCH_TOLERANCE
            };
            let r = &self.rail.routes[i];
            if r.set && !r.switches.iter().all(|s| lies(self, *s)) {
                self.rail.routes[i].set = false;
            }
            let r = &mut self.rail.routes[i];
            r.open = r.set && !r.occupied;
        }
        for r in &mut self.rail.routes {
            r.requested = false;
        }
        self.refresh_switches();
    }

    fn try_set_route(&mut self, i: usize) {
        let r = &self.rail.routes[i];
        let mut ok = !r
            .excludes
            .iter()
            .any(|x| self.rail.routes.get(*x).is_some_and(|o| o.set));
        if !ok {
            return;
        }
        for (sw, want) in r.switches.clone() {
            if (want as f32 - self.rail.switches[sw].pos).abs() >= SWITCH_TOLERANCE {
                ok = false;
                self.set_switch(sw, want as f32, true);
            }
        }
        if !ok {
            return;
        }
        let r = &mut self.rail.routes[i];
        r.set = true;
        let (limit, entries) = (r.speedlimit, r.entries.clone());
        for id in entries {
            if let Some(seg) = self.path_mut(id) {
                seg.v_temp_max = limit;
            }
        }
    }

    /// §8.4 (0x717750): a signal closes `path` to a rail vehicle about to drive it in that
    /// direction when routes start there and the first open one is not found.
    pub fn closed_by_signal(&self, path: PathId, reverse: bool) -> bool {
        let Some(seg) = self.path(path) else {
            return false;
        };
        let mut closed = false;
        for (route, _) in &seg.routes {
            let r = &self.rail.routes[*route as usize];
            if r.entries.first() != Some(&path) || r.reverse != reverse {
                continue;
            }
            closed = true;
            if r.open {
                return false;
            }
        }
        closed
    }

    /// §8.4 (0x7150f8): asks for the routes that start at entry `entry` of `track` (those
    /// whose first path is that entry, in the direction `reverse`, and whose further paths
    /// follow the track).
    pub fn request_routes(&mut self, track: &TrackList, entry: usize, reverse: bool) {
        let Some(path) = track.entries.get(entry).copied() else {
            return;
        };
        let Some(seg) = self.path(path) else { return };
        for (route, index) in seg.routes.clone() {
            let r = &mut self.rail.routes[route as usize];
            let follows = r
                .entries
                .iter()
                .zip(&track.entries[entry..])
                .all(|(a, b)| a == b);
            if index == 0 && r.reverse == reverse && follows {
                r.requested = true;
            }
        }
    }
}

impl Network {
    /// The routes of the map made anew from `specs` after tiles came or went: the paths of
    /// a tile that was loaded again know their routes again, a route that is set keeps its
    /// state and its speed limit. `signals` names each route's signal. A route's two lists
    /// of excluding routes (0x68e345..0x68e750): the other routes of its signal (+0x0c
    /// equal), and the routes with a switch of its own wanted in another position (the
    /// bytes +0x48 and +0x3e that switch the lists off were not traced).
    pub fn relink_routes(&mut self, specs: &[RouteSpec], signals: &[(i64, i32)]) {
        let old = std::mem::take(&mut self.rail.routes);
        let ids: Vec<PathId> = self.path_ids().collect();
        for id in ids {
            if let Some(seg) = self.path_mut(id) {
                seg.routes.clear();
            }
        }
        for spec in specs {
            self.add_route(spec.clone());
        }
        let n = self.rail.routes.len();
        for i in 0..n {
            for j in i + 1..n {
                let (a, b) = (&self.rail.routes[i], &self.rail.routes[j]);
                let path = signals.get(i).is_some_and(|s| signals.get(j) == Some(s));
                let switch = a
                    .switches
                    .iter()
                    .any(|(s, want)| b.switches.iter().any(|(t, w)| s == t && want != w));
                if path || switch {
                    self.rail.routes[i].excludes.push(j);
                    self.rail.routes[j].excludes.push(i);
                }
            }
        }
        for (i, o) in old.into_iter().enumerate().take(n) {
            let r = &mut self.rail.routes[i];
            (r.set, r.open, r.occupied, r.occupied_before, r.requested) =
                (o.set, o.open, o.occupied, o.occupied_before, o.requested);
            if o.set {
                let (limit, entries) = (r.speedlimit, r.entries.clone());
                for id in entries {
                    if let Some(seg) = self.path_mut(id) {
                        seg.v_temp_max = limit;
                    }
                }
            }
        }
    }
}
