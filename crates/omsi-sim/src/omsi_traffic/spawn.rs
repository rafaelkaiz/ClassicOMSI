//! Random traffic coming and going (§2.3, §2.5, §2.6, §2.7): `AddMissingUnscheduledAIVehicles`,
//! `SetNewPath` for `veh_type` 2 and `KillNotNeededCars`.

use super::ailist::AiList;
use super::bodies::UserVehicle;
use super::density::{EMIT_SPEED, Settings, TrafficDensities, VehGroup};
use super::drive::{Env, Lost, Vehicle};
use super::near::NearTiles;
use super::network::Network;
use super::path::{PathId, TYP_ROAD};
use super::place::{ActorId, Actors, Driver, PathInfo};
use super::quota;
use super::vehicle::{DelphiRandom, type_fits};

/// §2.3: maps from this version on spawn and remove random traffic as the player moves.
pub const SPAWN_MAP_VERSION: u32 = 11;
/// §2.3: a path start emits nothing this near (plus its radius) to a vehicle of the main list.
pub const GAP_MAIN: f32 = 10.0;
/// §2.3: nor this near along the path (plus its radius) to a random vehicle on it.
pub const GAP_SAME_PATH: f32 = 8.0;
/// §2.6: `SetNewPath` puts a vehicle this far into a path start (half the path if shorter).
pub const START_INSET: f32 = 1.0;

/// A vehicle of the main list as the random traffic sees it: the player's vehicle or a
/// timetable vehicle.
#[derive(Debug, Clone, PartialEq)]
pub struct MainBody {
    pub info: PathInfo,
    /// `visible_logical`.
    pub visible: bool,
}

impl Actors for [MainBody] {
    fn info(&self, id: ActorId) -> Option<&PathInfo> {
        self.iter().map(|b| &b.info).find(|i| i.id == id)
    }
}

/// The bodies of a frame with where each id stands in the list.
pub struct Indexed<'a> {
    pub list: &'a [MainBody],
    pub at: &'a hashbrown::HashMap<u32, usize>,
}

impl Actors for Indexed<'_> {
    fn info(&self, id: ActorId) -> Option<&PathInfo> {
        let i = *self.at.get(&id.0)?;
        self.list.get(i).map(|b| &b.info)
    }
}

/// Where each id stands first in `list`.
pub fn index_of(list: &[MainBody]) -> hashbrown::HashMap<u32, usize> {
    let mut at = hashbrown::HashMap::with_capacity(list.len());
    for (i, b) in list.iter().enumerate() {
        at.entry(b.info.id.0).or_insert(i);
    }
    at
}

/// What a frame brings from outside the traffic.
pub struct Frame<'a> {
    /// The tile the player is on.
    pub centre: (i32, i32),
    /// The simulation clock (s) and the frame's time (s).
    pub now: f64,
    pub dt: f32,
    pub frame: u32,
    /// `PAI_MaxMue`.
    pub mue: f32,
    pub users: &'a [UserVehicle],
}

/// The random traffic of a map: `TProgMan`'s random-vehicle list and what feeds it.
#[derive(Debug, Clone)]
pub struct Traffic {
    pub settings: Settings,
    /// `TMap.version`.
    pub map_version: u32,
    pub ailist: AiList,
    pub dens: TrafficDensities,
    pub near: NearTiles,
    /// The random-vehicle list, in the order they were made.
    pub vehicles: Vec<Vehicle>,
    /// The `IDCode` of the next vehicle made.
    pub next_id: u32,
    /// §2.3: the timetable thread is busy; path starts emit nothing meanwhile.
    pub scheduled_busy: bool,
    /// How many vehicles went for each reason of `Lost`, and how many `SetNewPath` placed
    /// again instead.
    pub losses: [u32; 6],
    pub replaced: [u32; 6],
    /// The highest speed a vehicle left the end of the network with (km/h).
    pub end_speed: f32,
}

fn clock_ms(now: f64) -> u32 {
    (now * 1000.0) as u32
}

/// §3.10 (0x612f30..0x612f78): on a one-way path against its direction.
fn wrong_way(net: &Network, info: &PathInfo) -> bool {
    net.path(info.path)
        .is_some_and(|s| (s.reverse == 0 && info.reverse) || (s.reverse == 1 && !info.reverse))
}

impl Traffic {
    pub fn new(
        settings: Settings,
        map_version: u32,
        groups: Vec<VehGroup>,
        ailist: AiList,
    ) -> Traffic {
        Traffic {
            settings,
            map_version,
            ailist,
            dens: TrafficDensities::new(groups),
            near: NearTiles::default(),
            vehicles: Vec::new(),
            next_id: 1,
            scheduled_busy: false,
            losses: [0; 6],
            replaced: [0; 6],
            end_speed: 0.0,
        }
    }

    /// The network was built or changed (after `Network::post_calc`).
    pub fn network_changed(&mut self, net: &Network) {
        self.dens.rebuild(net);
        self.near.network_changed(net, self.map_version);
    }

    /// §2.5 (0x791ae0): the vehicles on a tile about to be unloaded lose their path. Call
    /// before `Network::unload_tile`.
    pub fn tile_unloading(&mut self, net: &mut Network, tile: u32) {
        for v in &mut self.vehicles {
            if v.lost.is_none() && v.info.path.tile == tile {
                v.lose(net, Lost::TileUnloaded);
            }
        }
    }

    /// §2.3 (0x6fd2c4): the cap `AIMaxCountRandom[0]` is reached.
    pub fn capped(&self) -> bool {
        self.vehicles.len() as u32 >= self.settings.max_random
    }

    /// In a network session: the players round `tile` have not got their part of the cap yet.
    fn room_at(&self, net: &Network, tile: u32) -> bool {
        let players = self.near.players();
        if players.len() < 2 {
            return true;
        }
        let groups = quota::groups(&players);
        let group = |t: u32| {
            let coord = net.tiles.get(t as usize)?.coord;
            quota::group_of(&groups, coord)
        };
        let Some(g) = group(tile) else {
            return true;
        };
        let have = self
            .vehicles
            .iter()
            .filter(|v| v.lost.is_none() && group(v.info.path.tile) == Some(g))
            .count() as u32;
        have < quota::part(self.settings.max_random, groups[g].len(), players.len())
    }

    /// One frame of the random traffic, in Omsi.exe's order: near tiles, the counts,
    /// spawning, every vehicle's tick, removal. Returns the vehicles taken off.
    pub fn frame(
        &mut self,
        net: &mut Network,
        rng: &mut DelphiRandom,
        main: &mut [MainBody],
        f: &Frame<'_>,
        drawn: &dyn Fn(u32) -> bool,
    ) -> Vec<ActorId> {
        self.near
            .update(net, &self.dens, f.centre, self.map_version);
        self.count(net, main);
        let spawns = self.map_version >= SPAWN_MAP_VERSION;
        if spawns {
            self.add_missing(net, rng, main, f.now);
        }
        self.step(net, rng, main, f, drawn);
        if spawns { self.kill(net) } else { Vec::new() }
    }

    /// §1.5, §2.1: every body counted on its path and lines, then the relative densities.
    pub fn count(&mut self, net: &Network, main: &[MainBody]) {
        self.dens.clear_counts();
        for m in main {
            self.dens.count(net, &m.info);
        }
        for v in self.vehicles.iter().filter(|v| v.lost.is_none()) {
            self.dens.count(net, &v.info);
        }
        self.dens.calculate_all(net);
    }

    /// §2.3 `AddMissingUnscheduledAIVehicles` (0x6fd2dc).
    pub fn add_missing(
        &mut self,
        net: &Network,
        rng: &mut DelphiRandom,
        main: &[MainBody],
        now: f64,
    ) {
        if self.capped() {
            return;
        }
        let t = clock_ms(now);
        let groups = self.dens.groups.len();
        let new: Vec<u32> = (0..net.tiles.len() as u32)
            .filter(|t| self.near.is_new(*t))
            .collect();
        for tile in new {
            for path in 0..net.tiles[tile as usize].paths.len() as u32 {
                let id = PathId { tile, path };
                let seg = net.path(id).unwrap();
                if seg.typ != TYP_ROAD {
                    continue;
                }
                for g in 0..groups {
                    let dens = self.dens.dens_now(id, g);
                    self.dens.set_emit_time(id, g, seg.length, t, rng);
                    if seg.crossings.is_empty() {
                        let (r1, r2) = (rng.unit(), rng.unit());
                        for _ in 0..(r2 + (r1 + 0.5) * dens) as i32 {
                            self.place(net, rng, main, id, g, true);
                            if self.capped() {
                                return;
                            }
                        }
                    }
                }
            }
        }
        if self.scheduled_busy {
            return;
        }
        for id in self.near.starts[TYP_ROAD as usize].clone() {
            let Some(seg) = net.path(id) else {
                continue;
            };
            for g in 0..groups {
                let due = self.dens.paths.get(&id).map_or(0, |p| p.next_emit[g]);
                if due == 0 || due >= t {
                    continue;
                }
                self.place(net, rng, main, id, g, false);
                if self.capped() {
                    return;
                }
                self.dens.set_emit_time(id, g, seg.length, t, rng);
            }
        }
    }

    /// §2.3 (0x6fc96c): a vehicle of group `g` on `path`, at a random point of it or at
    /// its start; a start is left alone while another vehicle is too near. The vehicle's
    /// own direction is not set: on a path driven against its direction it loses the path
    /// at its first move and `SetNewPath` places it (§2.6).
    pub(super) fn place(
        &mut self,
        net: &Network,
        rng: &mut DelphiRandom,
        main: &[MainBody],
        path: PathId,
        g: usize,
        random: bool,
    ) -> bool {
        if !self.room_at(net, path.tile) {
            return false;
        }
        let seg = net.path(path).unwrap();
        let z = match (random, seg.reverse == 1) {
            (true, _) => rng.unit() * seg.length,
            (false, true) => seg.length,
            (false, false) => 0.0,
        };
        if !random {
            let at = seg.point_at(z, seg.offset_x);
            let main_near = main.iter().any(|m| {
                m.visible && (m.info.pose.pos.distance(at) as f32) < GAP_MAIN + m.info.radius
            });
            let random_near = self.vehicles.iter().any(|v| {
                v.lost.is_none()
                    && v.visible
                    && v.info.path == path
                    && (v.info.path_pos.z - z).abs() < GAP_SAME_PATH + v.info.radius
            });
            if main_near || random_near {
                return false;
            }
        }
        let group = self.dens.groups[g].ailist_index;
        let Some(model) = self.ailist.draw(group, rng) else {
            return false;
        };
        let mut info = PathInfo::new(ActorId(self.next_id), Driver::Random, path, z);
        self.next_id += 1;
        info.path_pos.x = seg.offset_x;
        info.uvg = g as u16;
        info.spurwechsel_auto = true;
        let mut v = Vehicle::new(info, self.ailist.all_veh[model].clone(), net);
        v.model = model;
        v.visible = false;
        v.draw_rowdy(rng);
        self.vehicles.push(v);
        true
    }

    /// §2.6 `SetAIVehicles` (0x709350): on a map before version 11 every random vehicle is
    /// made when the map loads, without a path; `SetNewPath` places them as they tick.
    pub fn fill_old_map(&mut self, net: &Network, rng: &mut DelphiRandom) {
        let nowhere = PathId {
            tile: u32::MAX,
            path: u32::MAX,
        };
        while !self.capped() {
            let Some(model) = self.ailist.draw(self.ailist.random_group, rng) else {
                return;
            };
            let mut info = PathInfo::new(ActorId(self.next_id), Driver::Random, nowhere, 0.0);
            self.next_id += 1;
            info.spurwechsel_auto = true;
            let mut v = Vehicle::new(info, self.ailist.all_veh[model].clone(), net);
            v.model = model;
            v.visible = false;
            v.lost = Some(Lost::Unplaced);
            v.draw_rowdy(rng);
            self.vehicles.push(v);
        }
    }

    /// Every random vehicle's tick, in list order (§3.6, §3.10), with what the base
    /// `CalculatePath` (0x612ec0) does round the move: a vehicle without a path, or on a
    /// one-way path against it, is offered a new one first (`SetNewPath`), and one whose
    /// path lies off the near tiles loses it (`CheckPath`, §2.5).
    pub fn step(
        &mut self,
        net: &mut Network,
        rng: &mut DelphiRandom,
        main: &mut [MainBody],
        f: &Frame<'_>,
        drawn: &dyn Fn(u32) -> bool,
    ) {
        net.clear_occupancy();
        for m in main.iter_mut() {
            net.add_occupancy(&mut m.info);
        }
        let mut bodies: Vec<MainBody> = main.to_vec();
        for v in self
            .vehicles
            .iter_mut()
            .filter(|v| v.lost.is_none() && !v.crashed)
        {
            net.add_occupancy(&mut v.info);
            bodies.push(MainBody {
                info: v.info.clone(),
                visible: v.visible,
            });
        }
        let t = clock_ms(f.now);
        let mut at = index_of(&bodies);
        for i in 0..self.vehicles.len() {
            self.tick(net, rng, f, &mut bodies, &at, i, t);
            let v = &mut self.vehicles[i];
            v.visible = v.lost.is_none() && drawn(v.info.path.tile);
            let (id, info, visible) = (v.info.id, v.info.clone(), v.visible);
            for (pushed, gap) in std::mem::take(&mut v.pushes) {
                if let Some(b) = self.vehicles.iter_mut().find(|b| b.info.id == pushed) {
                    b.info.pushed = gap;
                    b.info.pushed_time = f.now;
                }
                for b in bodies.iter_mut().filter(|b| b.info.id == pushed) {
                    b.info.pushed = gap;
                    b.info.pushed_time = f.now;
                }
            }
            match at.get(&id.0).copied() {
                Some(slot) => bodies[slot] = MainBody { info, visible },
                None if self.vehicles[i].lost.is_none() => {
                    at.insert(id.0, bodies.len());
                    bodies.push(MainBody { info, visible });
                }
                None => {}
            }
        }
        for (m, b) in main.iter_mut().zip(&bodies) {
            m.info.pushed = b.info.pushed;
            m.info.pushed_time = b.info.pushed_time;
        }
    }

    fn tick(
        &mut self,
        net: &mut Network,
        rng: &mut DelphiRandom,
        f: &Frame<'_>,
        bodies: &mut [MainBody],
        at: &hashbrown::HashMap<u32, usize>,
        i: usize,
        t: u32,
    ) {
        let v = &mut self.vehicles[i];
        macro_rules! env {
            () => {
                Env {
                    net: &mut *net,
                    dens: &mut self.dens,
                    rng: &mut *rng,
                    users: f.users,
                    now: f.now,
                    dt: f.dt,
                    frame: f.frame,
                    mue: f.mue,
                }
            };
        }
        if v.lost.is_none() {
            let actors = Indexed { list: &*bodies, at };
            v.calculate_pai(&mut env!(), &actors);
            if v.lost.is_none() && wrong_way(net, &v.info) {
                v.lose(net, Lost::WrongWay);
            }
        }
        if let Some(why) = v.lost {
            set_new_path(
                net,
                &mut self.dens,
                &self.near,
                rng,
                v,
                bodies,
                t,
                self.map_version,
            );
            if v.lost.is_none() {
                self.replaced[why as usize] += 1;
            }
        }
        let before = v.info.path;
        v.calculate_path(&mut env!());
        if v.lost.is_none()
            && v.info.path == before
            && !v.info.railroad
            && !self.near.is_near(before.tile)
        {
            v.lose(net, Lost::OffNearTiles);
        }
    }

    /// §2.5 `KillNotNeededCars` (0x6fe85c): every vehicle whose path is −1 goes, in view or
    /// not.
    pub fn kill(&mut self, net: &mut Network) -> Vec<ActorId> {
        let mut gone = Vec::new();
        self.vehicles.retain(|v| {
            if let Some(why) = v.lost {
                self.losses[why as usize] += 1;
                log::debug!(
                    "omsi lost: {why:?} {:?} id {:?} at ({:.0}, {:.0}) on {:?} at {:?} reverse {}",
                    v.info.veh_type,
                    v.info.id,
                    v.pose.pos.x,
                    v.pose.pos.y,
                    v.info.path,
                    v.info.path_pos,
                    v.info.reverse
                );
                if why == Lost::EndOfNetwork {
                    self.end_speed = self.end_speed.max(v.tacho);
                }
                gone.push(v.info.id);
            }
            v.lost.is_none()
        });
        for id in &gone {
            net.release(*id);
        }
        gone
    }
}

/// Where `SetNewPath` puts a body (§2.6, §6.3).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    pub path: PathId,
    pub x: f32,
    pub z: f32,
    pub reverse: bool,
}

/// §2.6, §6.3 `SetNewPath` for `veh_type` 2 up to the position (0x71de59..0x71e1d7,
/// 0x71e58f..0x71e6dd, 0x71ec69..0x71ed3c): a path start, or in the frame tiles became near
/// a path of those tiles drawn by density; refused while the path's line carries its share
/// and, for a start, while the line emitted too recently. A person (`typ` 1) gets a random
/// place across the path.
pub fn draw_place(
    net: &Network,
    dens: &mut TrafficDensities,
    near: &NearTiles,
    rng: &mut DelphiRandom,
    info: &PathInfo,
    typ: u8,
    t: u32,
    map_version: u32,
) -> Option<Placement> {
    let g = info.uvg as usize;
    let sum = near.ai_sum.get(g).copied().unwrap_or(0.0);
    let only_starts = sum == 0.0;
    let starts = near
        .starts
        .get(typ as usize)
        .map_or(&[][..], |s| s.as_slice());
    let path = if only_starts {
        if starts.is_empty() {
            return None;
        }
        Some(starts[rng.below(starts.len() as i32) as usize])
    } else {
        near.draw(net, dens, typ, g, rng.unit() * sum, map_version)
    };
    let (path, seg) = path.and_then(|p| Some((p, net.path(p)?)))?;
    let (line, path_dens) = dens
        .paths
        .get(&path)
        .map(|p| (p.line, p.ai_dens.get(g).copied()))?;
    let factor = if typ == TYP_ROAD {
        dens.act_road
    } else {
        dens.act_passenger
    };
    let l = dens.lines.get_mut(line as usize)?;
    let (line_dens, path_dens) = (l.ai_dens.get(g).copied()?, path_dens?);
    let share = factor * line_dens.min(path_dens);
    if typ == TYP_ROAD && !type_fits(net, seg, info) {
        log::debug!("omsi new path: refused, the type does not fit {path:?}");
        return None;
    }
    if l.act[g] as f32 >= share {
        log::debug!(
            "omsi new path: refused, line {line} of {path:?} rev {} carries {} of share {share:.2} (line dens {line_dens:.2}, path dens {path_dens:.2}, factor {factor:.2}, length {:.0})",
            seg.reverse,
            l.act[g],
            l.length
        );
        return None;
    }
    let gap = (1000.0 * l.length / (EMIT_SPEED * share)).round() as u64;
    if only_starts && (t as u64) < l.last_emit as u64 + gap {
        log::debug!(
            "omsi new path: refused, line {line} of {path:?} rev {} emitted {} ms ago, gap {gap} ms (share {share:.2}, length {:.0})",
            seg.reverse,
            t as u64 - l.last_emit as u64,
            l.length
        );
        return None;
    }
    log::debug!(
        "omsi new path: given {path:?} rev {} on line {line}",
        seg.reverse
    );
    l.last_emit = t;
    l.act[g] += 1;
    let x = if typ == TYP_ROAD {
        seg.offset_x
    } else {
        seg.offset_x + (2.0 * rng.unit() - 1.0) * (seg.width - 0.35) / 2.0
    };
    if !only_starts {
        rng.below((seg.length * 10.0).round() as i32);
    }
    let mut against = seg.reverse != 0;
    if seg.reverse == 2 {
        if seg.previous.is_empty() {
            against = false;
        } else if seg.next.is_empty() {
            against = true;
        }
        if seg.previous.is_empty() == seg.next.is_empty() {
            against = rng.below(2) == 1;
        }
    }
    let inset = if only_starts {
        START_INSET.min(seg.length / 2.0)
    } else {
        0.0
    };
    Some(Placement {
        path,
        x,
        z: if against { seg.length - inset } else { inset },
        reverse: against,
    })
}

/// §2.6 step 6, §5.4 step 5 (callback 0x71dc9c): a visible vehicle nearer to `at` than its
/// radius and twice the new body's.
pub fn too_near(bodies: &[MainBody], id: ActorId, at: glam::DVec3, radius: f32) -> bool {
    bodies.iter().any(|b| {
        b.info.id != id
            && b.visible
            && (b.info.pose.pos.distance(at) as f32) < b.info.radius + 2.0 * radius
    })
}

/// §2.6 `SetNewPath` for a random vehicle (0x71dd78): `draw_place`, taken back when a
/// visible vehicle is too near. True when the vehicle has a path again.
#[allow(clippy::too_many_arguments)]
pub fn set_new_path(
    net: &Network,
    dens: &mut TrafficDensities,
    near: &NearTiles,
    rng: &mut DelphiRandom,
    v: &mut Vehicle,
    bodies: &[MainBody],
    t: u32,
    map_version: u32,
) -> bool {
    v.info.spurwechsel = 0;
    let typ = v.params.vehtype;
    let Some(place) = draw_place(net, dens, near, rng, &v.info, typ, t, map_version) else {
        return false;
    };
    let old = v.info.clone();
    v.info.path = place.path;
    v.info.path_pos.x = place.x;
    v.info.path_pos.z = place.z;
    v.info.reverse = place.reverse;
    v.info.veloc = 0.0;
    let why = v.lost.take();
    v.place(net);
    let blocked = too_near(bodies, v.info.id, v.info.pose.pos, v.info.radius);
    if blocked {
        v.info = old;
        v.lost = why;
    }
    !blocked
}

/// §2.7 (0x79ca0a..0x79ca29): which of a loading tile's parking spots get a car, each
/// with a chance of `AIMaxCountParked` per cent.
pub fn parked_spots(rng: &mut DelphiRandom, spots: usize, settings: &Settings) -> Vec<bool> {
    (0..spots)
        .map(|_| rng.below(100) < settings.max_parked)
        .collect()
}
