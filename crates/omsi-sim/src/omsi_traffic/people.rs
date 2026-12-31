//! `THumanBeingInst`: the pool of people (§6.2), getting a footpath and losing it (§6.3),
//! walking it (§6.4), walking to a target and `Kollisionstest` (§6.9), and what takes them
//! back to the pool (§6.10). What they do at stops and in buses is in `passengers`.

use std::collections::HashMap;

use glam::{DVec2, DVec3};

use super::bodies::{BodiesState, bodies_on_path};
use super::density::TrafficDensities;
use super::lanes::switch_path;
use super::look::{LookAhead, LookHooks, LookRequest, PathStep, due_this_frame, street_conditions};
use super::near::NearTiles;
use super::network::Network;
use super::passengers::{BusState, PeopleFrame, Tickets};
use super::path::{PathId, PathLink, TYP_FOOT, wrap_pi};
use super::place::{ActorId, Actors, Driver, PathInfo, Pose};
use super::spawn::{MainBody, draw_place, too_near};
use super::stops::Stop;
use super::vehicle::DelphiRandom;

/// §6.2: `mymaxspeed` = 1.1 ± 0.2 m/s.
pub const WALK_SPEED: f32 = 1.1;
pub const WALK_SPREAD: f32 = 0.2;
/// §6.4: the speed follows its target at this (m/s²).
pub const WALK_ACCEL: f32 = 5.0;
/// §6.4: the heading follows its target at dt / 150 ms (rad/s).
pub const TURN_RATE: f32 = 1.0 / 0.15;
/// §6.4: the look ahead's reach (m).
pub const LOOK_DIST: f32 = 10.0;
/// §6.4: stands still with less than this free (m).
pub const STOP_GAP: f32 = 0.15;
/// §6.8: the stopping rule is off for this far after getting off (m).
pub const ALIGHT_FREE: f32 = 10.0;
/// §6.9: arrival at a target, and with `WaitBeforeEnd` (m).
pub const ARRIVE: f64 = 0.1;
pub const WAIT_SHORT: f64 = 0.7;
/// §6.9: stands to turn while the heading is further off (rad).
pub const STAND_TURN: f64 = 1.0;
/// §6.9 `Kollisionstest`: somebody within this (m), and the turn aside (rad).
pub const TOO_CLOSE: f64 = 0.6;
pub const TURN_ASIDE: f64 = -1.745;
/// §6.9: somebody this much higher (m) is not in the way.
pub const TOO_HIGH: f64 = 2.0;
/// §6.9: `THK_TooCloseFront` for somebody walking the same way: the headings' dot product.
pub const SAME_WAY: f64 = 0.2;

/// `THumanAIModeEx`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModeEx {
    DoNothing,
    WaitingForBus,
    WalkingToBusPre,
    WalkingToBus,
    WalkingInBusToPlace,
    WalkingInBusToExit,
    WalkingToBusstop,
    SittingInBus,
    WalkStreet,
    DrivingBus,
}

/// `THumanAIMode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Stop,
    WalkToTarget,
    WaitBeforeTarget,
    AtTarget,
    TooFar,
    WalkToPathTarget,
    WaitOnPath,
    AtPathTarget,
    WalkStreet,
    Stand,
}

/// `THumanAISubMode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubMode {
    None,
    WaitForStamper,
    Stamp,
    WaitForTicketBuy,
    WaitForGeldabwurf,
    WaitForTicketAndChange,
    WaitForTakingTicket,
    WaitForChange,
    FinishedBuyingTicket,
}

/// `THumanKollision`.
pub const THK_FREE: u8 = 0;
pub const THK_TOO_CLOSE: u8 = 1;
pub const THK_FRONT_FRONT: u8 = 2;
pub const THK_FRONT: u8 = 3;

#[derive(Debug, Clone, PartialEq)]
pub struct Person {
    /// The body on the path network; its path counts only while `has_path`.
    pub info: PathInfo,
    /// `path.kachel` ≥ 0.
    pub has_path: bool,
    pub mode_ex: ModeEx,
    pub mode: Mode,
    pub sub: SubMode,
    pub max_speed: f32,
    pub act_speed: f32,
    pub soll_speed: f32,
    /// Relative to the path (rad).
    pub act_hdg: f32,
    pub soll_hdg: f32,
    /// `PathSollwerte.x`: the place across the path, kept for the walk.
    pub soll_x: f32,
    pub freedist: f32,
    pub kolltype: i32,
    /// m.
    pub dist_timer: f32,
    /// s.
    pub timer: f32,
    /// `State`: 0 standing, 1 walking, 2 sitting.
    pub state: u8,
    /// False aboard: `pos` and `heading` are in the bus's frame (x right, y ahead).
    pub in_world: bool,
    pub pos: DVec3,
    pub heading: f64,
    pub target: DVec3,
    pub wait_before_end: bool,
    pub held_reported: bool,
    pub got_up: String,
    pub my_bus: Option<ActorId>,
    /// Index of the stop they count for.
    pub my_station: Option<usize>,
    pub seat_bus: Option<usize>,
    pub seat_stn: Option<usize>,
    pub target_station: Option<String>,
    pub termini_index: Option<usize>,
    pub pre_target: String,
    pub pre_reached: bool,
    /// m.
    pub pre_dist: f32,
    /// km.
    pub way_to_go: f32,
    pub enter_bus_at: f64,
    pub entry_exit: usize,
    /// `ActPathPoint` and `PathPointTarget`: the path point of the bus they walk to and
    /// the one they are bound for.
    pub pt: Option<usize>,
    /// The path point they left for `pt` last: the link they took (+0x698), kept after it.
    pub pt_from: Option<usize>,
    pub pt_prev: Option<usize>,
    pub pt_target: Option<usize>,
    /// `Tickettype`: 0 none, 2 stamps, 3 buys.
    pub ticket: u8,
    pub collision: u8,
    pub renderme: bool,
}

impl Person {
    /// §6.2 `THumanBeingInst.Create` (0x625808) and `SetWalkOnStreet`.
    pub fn new(id: ActorId, rng: &mut DelphiRandom) -> Person {
        let mut info = PathInfo::new(id, Driver::Random, PathId { tile: 0, path: 0 }, 0.0);
        info.vehtype = TYP_FOOT;
        info.x_l = -0.35;
        info.x_r = 0.35;
        info.z_b = -0.25;
        info.z_f = 0.25;
        info.radius = 0.43;
        Person {
            info,
            has_path: false,
            mode_ex: ModeEx::WalkStreet,
            mode: Mode::WalkStreet,
            sub: SubMode::None,
            max_speed: WALK_SPEED + (2.0 * rng.unit() - 1.0) * WALK_SPREAD,
            act_speed: 0.0,
            soll_speed: 0.0,
            act_hdg: 0.0,
            soll_hdg: 0.0,
            soll_x: 0.0,
            freedist: LOOK_DIST,
            kolltype: -1,
            dist_timer: 0.0,
            timer: 0.0,
            state: 1,
            in_world: true,
            pos: DVec3::ZERO,
            heading: 0.0,
            target: DVec3::ZERO,
            wait_before_end: false,
            held_reported: false,
            got_up: String::new(),
            my_bus: None,
            my_station: None,
            seat_bus: None,
            seat_stn: None,
            target_station: None,
            termini_index: None,
            pre_target: String::new(),
            pre_reached: false,
            pre_dist: 0.0,
            way_to_go: 0.0,
            enter_bus_at: 0.0,
            entry_exit: 0,
            pt: None,
            pt_from: None,
            pt_prev: None,
            pt_target: None,
            ticket: 0,
            collision: THK_FREE,
            renderme: false,
        }
    }

    pub fn id(&self) -> ActorId {
        self.info.id
    }

    /// A pedestrian on a footpath.
    pub fn walks(&self) -> bool {
        self.mode_ex == ModeEx::WalkStreet && self.has_path
    }

    /// In the pool: a pedestrian without a path, not drawn and nowhere (§6.3).
    pub fn in_pool(&self) -> bool {
        self.mode_ex == ModeEx::WalkStreet && !self.has_path
    }

    /// `SetWalkOnStreet` (0x6268c8) and `SetAIModeEx(8)` (0x62f0bc): back to the pool.
    pub(super) fn walk_on_street(&mut self) {
        self.my_station = None;
        self.my_bus = None;
        self.seat_bus = None;
        self.seat_stn = None;
        self.has_path = false;
        self.in_world = true;
        self.mode_ex = ModeEx::WalkStreet;
        self.mode = Mode::WalkStreet;
        self.sub = SubMode::None;
        self.state = 1;
        self.act_speed = 0.0;
        self.collision = THK_FREE;
    }

    /// The body's place from its path (§6.4 step 6: at the height of the path's own parent).
    pub(super) fn place(&mut self, net: &Network) {
        self.info.hdg = self.act_hdg;
        self.info.veloc = self.act_speed;
        self.info.place(net);
        self.pos = self.info.pose.pos;
        self.heading = self.info.pose.heading;
    }

    /// §6.9 (0x62adbb..0x62ba16): a frame of walking straight at `target`, in the frame
    /// `pos` is in. Sets `mode` to walking, waiting before the target or arrived.
    pub(super) fn walk_to_target(&mut self, dt: f32) {
        let inside = !self.in_world;
        let to = DVec2::new(self.target.x - self.pos.x, self.target.y - self.pos.y);
        let dist = to.length();
        let reach = if self.wait_before_end {
            WAIT_SHORT
        } else {
            ARRIVE
        };
        if dist <= reach {
            self.mode = match (self.wait_before_end, inside) {
                (true, false) => Mode::WaitBeforeTarget,
                (true, true) => Mode::WaitOnPath,
                (false, false) => Mode::AtTarget,
                (false, true) => Mode::AtPathTarget,
            };
            self.act_speed = 0.0;
            self.state = 0;
            if !self.wait_before_end {
                self.pos = self.target;
            }
            return;
        }
        self.mode = if inside {
            Mode::WalkToPathTarget
        } else {
            Mode::WalkToTarget
        };
        let mut want = to.x.atan2(to.y);
        let blocked = self.collision >= THK_FRONT_FRONT;
        if self.collision == THK_FRONT_FRONT && !inside {
            want += TURN_ASIDE;
        }
        let off = wrap_pi(want - self.heading);
        let turn = (dt * TURN_RATE) as f64;
        self.heading += off.clamp(-turn, turn);
        self.soll_speed = if blocked || off.abs() > STAND_TURN {
            0.0
        } else {
            self.max_speed
        };
        let dv = WALK_ACCEL * dt;
        self.act_speed += (self.soll_speed - self.act_speed).clamp(-dv, dv);
        let step = ((self.act_speed * dt) as f64).min(dist);
        let (s, c) = self.heading.sin_cos();
        self.pos += DVec3::new(s * step, c * step, 0.0);
        let rest = DVec2::new(self.target.x - self.pos.x, self.target.y - self.pos.y).length();
        if dist > 0.0 {
            self.pos.z += (self.target.z - self.pos.z) * (1.0 - rest / dist).clamp(0.0, 1.0);
        }
        self.state = 1;
    }
}

/// `TProgMan`'s human list with the stops and what the people keep on the buses.
#[derive(Debug, Clone)]
pub struct People {
    pub persons: Vec<Person>,
    pub stops: Vec<Stop>,
    pub buses: HashMap<ActorId, BusState>,
    /// `AIPassFactor`, per cent.
    pub pass_factor: f32,
    /// The stops of the people the player's bus took: they count there until it has left.
    pub(super) handed: Vec<usize>,
    /// `TMap.version`.
    pub map_version: u32,
    first_id: u32,
}

/// The vehicles and the people as one look ahead reads them.
struct Crowd<'a> {
    bodies: &'a [MainBody],
    first: u32,
    infos: &'a [PathInfo],
}

impl Actors for Crowd<'_> {
    fn info(&self, id: ActorId) -> Option<&PathInfo> {
        match id.0.checked_sub(self.first) {
            Some(i) if (i as usize) < self.infos.len() => self.infos.get(i as usize),
            _ => self.bodies.info(id),
        }
    }
}

/// §6.4 step 1: the look ahead of a pedestrian: the fork rule of random traffic and the
/// bodies ahead going its way.
struct PedLook<'a> {
    actors: &'a Crowd<'a>,
    dens: &'a TrafficDensities,
    rng: &'a mut DelphiRandom,
    forks: [Option<(PathId, i32)>; 5],
    counter: u8,
    bodies: BodiesState,
}

impl LookHooks for PedLook<'_> {
    fn choose_link(
        &mut self,
        net: &Network,
        me: &PathInfo,
        from: &PathStep,
        links: &[PathLink],
    ) -> Option<usize> {
        switch_path(
            net,
            self.dens,
            self.rng,
            me,
            from.id,
            links,
            &mut self.forks,
            &mut self.counter,
            None,
        )
    }

    fn on_path(&mut self, net: &Network, me: &PathInfo, step: &PathStep, out: &mut LookAhead) {
        bodies_on_path(net, self.actors, me, step, &mut self.bodies, out);
    }
}

impl Actors for People {
    fn info(&self, id: ActorId) -> Option<&PathInfo> {
        let p = self
            .persons
            .get(id.0.checked_sub(self.first_id)? as usize)?;
        p.walks().then_some(&p.info)
    }
}

impl People {
    /// The seats of the people sitting in each bus, for its scripts' `GetHumanCountOnSeat`.
    pub fn sitting(&self) -> HashMap<ActorId, Vec<usize>> {
        let mut out: HashMap<ActorId, Vec<usize>> = HashMap::new();
        for p in &self.persons {
            if p.mode_ex != ModeEx::SittingInBus {
                continue;
            }
            if let (Some(bus), Some(seat)) = (p.my_bus, p.seat_bus) {
                out.entry(bus).or_default().push(seat);
            }
        }
        out
    }

    /// The link of everybody walking in each bus, as the two path points it joins, for its
    /// scripts' `GetHumanCountOnPathLink` (0x7d3aff): the people aboard whose `AIMode` is 5,
    /// by the link they took last (+0x698, written on leaving a path point, 0x62b0f1) -
    /// also on the way from the last point to the door, and not while they stand.
    pub fn walking(&self) -> HashMap<ActorId, Vec<(Option<usize>, usize, usize)>> {
        let mut out: HashMap<ActorId, Vec<(Option<usize>, usize, usize)>> = HashMap::new();
        for p in &self.persons {
            if p.in_world || p.mode != Mode::WalkToPathTarget {
                continue;
            }
            if let (Some(bus), Some(a), Some(b)) = (p.my_bus, p.pt_from, p.pt) {
                out.entry(bus).or_default().push((p.pt_prev, a, b));
            }
        }
        out
    }

    /// §6.2 `SetAIVehicles` (0x709350): `count` = `AIMaxCountRandom[1]` people, all there
    /// will ever be, pedestrians without a path. Their ids run from `first_id`.
    pub fn new(count: usize, first_id: u32, map_version: u32, rng: &mut DelphiRandom) -> People {
        People {
            persons: (0..count)
                .map(|i| Person::new(ActorId(first_id + i as u32), rng))
                .collect(),
            stops: Vec::new(),
            buses: HashMap::new(),
            pass_factor: 100.0,
            handed: Vec::new(),
            map_version,
            first_id,
        }
    }

    /// §6.2 (0x6fed40): the people on a footpath.
    pub fn walkers(&self) -> usize {
        self.persons.iter().filter(|p| p.walks()).count()
    }

    /// The pedestrians as bodies of the path network, not `visible_logical`: for the
    /// counts, the occupancy and the look ahead of the vehicles.
    pub fn bodies(&self) -> Vec<MainBody> {
        let walking = self.persons.iter().filter(|p| p.walks());
        walking
            .map(|p| MainBody {
                info: p.info.clone(),
                visible: false,
            })
            .collect()
    }

    /// §1.5 `AddBelegung` for every pedestrian; after `Network::clear_occupancy`.
    pub fn occupy(&mut self, net: &mut Network) {
        for p in self.persons.iter_mut().filter(|p| p.walks()) {
            net.add_occupancy(&mut p.info);
        }
    }

    /// §2.1: every pedestrian counted on its path and lines.
    pub fn count(&self, net: &Network, dens: &mut TrafficDensities) {
        for p in self.persons.iter().filter(|p| p.walks()) {
            dens.count(net, &p.info);
        }
    }

    /// One frame of the people, in Omsi.exe's order: the stops and the buses in their
    /// range, how many each stop wants, then every person. `bodies` are the vehicles of
    /// the main and the random list.
    #[allow(clippy::too_many_arguments)]
    pub fn frame(
        &mut self,
        net: &mut Network,
        dens: &mut TrafficDensities,
        near: &NearTiles,
        rng: &mut DelphiRandom,
        bodies: &[MainBody],
        f: &PeopleFrame<'_>,
        tickets: &mut dyn Tickets,
        drawn: &dyn Fn(u32) -> bool,
    ) {
        self.search_buses(net, f);
        self.update_stops(net, dens, near, rng, f);
        let may_walk = self.walkers() < self.persons.len() / 2;
        let mut infos: Vec<PathInfo> = self.persons.iter().map(|p| p.info.clone()).collect();
        for i in 0..self.persons.len() {
            match self.persons[i].mode_ex {
                ModeEx::WalkStreet => {
                    self.walk_street(i, net, dens, near, rng, bodies, f, &infos, may_walk)
                }
                ModeEx::DoNothing | ModeEx::DrivingBus => {}
                _ => self.passenger(i, net, rng, f, tickets),
            }
            infos[i] = self.persons[i].info.clone();
            self.set_renderme(i, f, drawn);
        }
    }

    /// §6.10 (0x62de89..0x62df6f).
    fn set_renderme(&mut self, i: usize, f: &PeopleFrame<'_>, drawn: &dyn Fn(u32) -> bool) {
        let p = &self.persons[i];
        let seen = if !p.in_world {
            p.my_bus
                .and_then(|b| f.buses.iter().find(|v| v.id == b))
                .is_some_and(|v| v.drawn)
        } else if p.mode_ex == ModeEx::WalkStreet {
            p.has_path && drawn(p.info.path.tile)
        } else {
            p.my_station
                .and_then(|s| self.stops.get(s))
                .is_some_and(|s| drawn(s.tile))
        };
        self.persons[i].renderme = seen;
    }

    /// §6.3, §6.4: a frame of a pedestrian (`AIMode` 8, 0x62a7d2..0x62adb6).
    #[allow(clippy::too_many_arguments)]
    fn walk_street(
        &mut self,
        i: usize,
        net: &mut Network,
        dens: &mut TrafficDensities,
        near: &NearTiles,
        rng: &mut DelphiRandom,
        bodies: &[MainBody],
        f: &PeopleFrame<'_>,
        infos: &[PathInfo],
        may_walk: bool,
    ) {
        let first = self.first_id;
        let map_version = self.map_version;
        let p = &mut self.persons[i];
        if !p.has_path {
            if !may_walk || !set_new_path(net, dens, near, rng, p, bodies, f, map_version) {
                return;
            }
            p.dist_timer = 0.0;
        }
        if due_this_frame(&p.info, f.frame) {
            let crowd = Crowd {
                bodies,
                first,
                infos,
            };
            let req = LookRequest {
                max_dist: LOOK_DIST,
                reserve_paths: true,
                ped: true,
            };
            let mut hooks = PedLook {
                actors: &crowd,
                dens,
                rng,
                forks: p.info.forks,
                counter: 0,
                bodies: BodiesState {
                    seen_group: None,
                    nothing_beside: true,
                    v: 0.0,
                    pushes: Vec::new(),
                    siren: false,
                    ai_stdbrems: 1.0,
                    dt: f.dt,
                    ped: true,
                },
            };
            let out = street_conditions(net, &crowd, &p.info, &req, &mut hooks);
            p.info.forks = hooks.forks;
            p.freedist = out.freedist;
            p.kolltype = out.kolltype;
        }
        if p.freedist < STOP_GAP && p.kolltype > 0 && p.dist_timer <= 0.0 {
            p.soll_speed = 0.0;
            if p.kolltype == 2 {
                p.act_speed = 0.0;
                p.state = 0;
            }
        } else {
            p.soll_speed = p.max_speed;
            p.state = 1;
        }
        let dv = WALK_ACCEL * f.dt;
        p.act_speed += (p.soll_speed - p.act_speed).clamp(-dv, dv);
        let moved = p.act_speed * f.dt;
        let lean = (p.soll_x - p.info.path_pos.x).clamp(-1.0, 1.0) * std::f32::consts::FRAC_PI_4;
        p.soll_hdg = if p.info.reverse { -lean } else { lean };
        let turn = f.dt * TURN_RATE;
        p.act_hdg += (p.soll_hdg - p.act_hdg).clamp(-turn, turn);
        let Some(seg) = net.path(p.info.path) else {
            lose_path(net, p);
            return;
        };
        if (seg.reverse == 0 && p.info.reverse) || (seg.reverse == 1 && !p.info.reverse) {
            lose_path(net, p);
            return;
        }
        let r = seg.curve.radius as f32;
        let c = if r == 0.0 { 0.0 } else { 1.0 / r };
        let h = p.act_hdg
            + if p.info.reverse {
                std::f32::consts::PI
            } else {
                0.0
            };
        p.info.path_pos.z += h.cos() * moved / (1.0 - p.info.path_pos.x * c);
        p.info.path_pos.x += h.sin() * moved;
        if p.dist_timer > 0.0 {
            p.dist_timer -= moved;
        }
        check_path(net, dens, near, rng, p);
        if p.has_path {
            p.place(net);
        }
    }

    /// §6.9 `Kollisionstest` (0x626910) for person `i`, walking to a target: against
    /// everybody with the same bus (none counts as one) or the same stop who is not
    /// standing or arrived.
    pub(super) fn collision_of(&self, i: usize) -> u8 {
        let me = &self.persons[i];
        let (s, c) = me.heading.sin_cos();
        let mut result = THK_FREE;
        for (j, o) in self.persons.iter().enumerate() {
            if j == i || o.in_world != me.in_world || o.in_pool() {
                continue;
            }
            let same_bus = o.my_bus == me.my_bus;
            if !(same_bus || o.my_station == me.my_station) || (!me.in_world && !same_bus) {
                continue;
            }
            if matches!(o.mode, Mode::Stop | Mode::AtTarget) {
                continue;
            }
            if me.mode_ex == ModeEx::WalkingToBus && o.mode_ex == ModeEx::WalkingToBusPre {
                continue;
            }
            let d = o.pos - me.pos;
            if d.z >= TOO_HIGH || d.truncate().length() >= TOO_CLOSE {
                continue;
            }
            let (os, oc) = o.heading.sin_cos();
            let facing_away = d.x * os + d.y * oc > 0.0;
            let same_way = (o.heading - me.heading).cos() >= SAME_WAY && facing_away;
            let found = if d.x * s + d.y * c < 0.0 {
                THK_TOO_CLOSE
            } else if same_way || o.sub != SubMode::None {
                THK_FRONT
            } else if o.collision == THK_FREE {
                THK_FRONT_FRONT
            } else {
                THK_FREE
            };
            result = result.max(found);
        }
        result
    }

    /// §6.10 (0x74a8d5..0x74ab0b): the vehicle is off the map; its people are back in the
    /// pool, and whoever was walking to it waits again or goes too.
    pub fn bus_removed(&mut self, bus: ActorId) {
        self.buses.remove(&bus);
        for p in self.persons.iter_mut().filter(|p| p.my_bus == Some(bus)) {
            if p.in_world && (p.seat_stn.is_some() || p.mode_ex == ModeEx::WaitingForBus) {
                p.my_bus = None;
                continue;
            }
            p.walk_on_street();
        }
    }

    /// §6.3, §6.10 (`TMapKachel.Unload` 0x791bfa, 0x791e40): before the tile is unloaded,
    /// its pedestrians lose their path and its stops their people.
    pub fn tile_unloading(&mut self, net: &mut Network, tile: u32) {
        for p in &mut self.persons {
            if p.walks() && p.info.path.tile == tile {
                lose_path(net, p);
            }
        }
        for s in 0..self.stops.len() {
            if self.stops[s].tile == tile {
                self.remove_passengers(s);
            }
        }
    }

    /// The player's bus takes person `i`, waiting at a stop: back in the pool, but counted
    /// at the stop while the bus is in its range (0x62d802..0x62d888).
    pub fn hand_over(&mut self, net: &mut Network, i: usize) {
        self.handed.extend(self.persons[i].my_station);
        self.run_over(net, i);
    }

    /// §6.10 (0x62dd40..0x62de11): run over: a pedestrian loses the path, a waiting person
    /// the place, and both are back in the pool.
    pub fn run_over(&mut self, net: &mut Network, i: usize) {
        let Some(p) = self.persons.get_mut(i) else {
            return;
        };
        if !p.in_world || p.in_pool() {
            return;
        }
        if let (Some(s), Some(seat)) = (p.my_station, p.seat_stn) {
            if let Some(t) = self.stops.get_mut(s).and_then(|s| s.taken.get_mut(seat)) {
                *t = false;
            }
        }
        if let (Some(b), Some(seat)) = (p.my_bus, p.seat_bus) {
            if let Some(t) = self
                .buses
                .get_mut(&b)
                .and_then(|b| b.seat_taken.get_mut(seat))
            {
                *t = false;
            }
        }
        lose_path(net, p);
    }
}

/// §6.3: the path is lost (`path.kachel` = −1): its reservations go and the person is in
/// the pool.
pub(super) fn lose_path(net: &mut Network, p: &mut Person) {
    net.release(p.id());
    p.walk_on_street();
}

/// §6.3 `SetNewPath` for a person (0x62a7d2..0x62a81a): `draw_place` with `typ` 1, taken
/// back when a visible vehicle is too near.
#[allow(clippy::too_many_arguments)]
fn set_new_path(
    net: &Network,
    dens: &mut TrafficDensities,
    near: &NearTiles,
    rng: &mut DelphiRandom,
    p: &mut Person,
    bodies: &[MainBody],
    f: &PeopleFrame<'_>,
    map_version: u32,
) -> bool {
    let t = (f.now * 1000.0) as u32;
    let Some(at) = draw_place(net, dens, near, rng, &p.info, TYP_FOOT, t, map_version) else {
        return false;
    };
    let old = p.info.clone();
    p.info.path = at.path;
    p.info.path_pos.x = at.x;
    p.info.path_pos.z = at.z;
    p.info.reverse = at.reverse;
    p.info.forks = [None; 5];
    p.act_speed = 0.0;
    p.act_hdg = 0.0;
    p.place(net);
    if too_near(bodies, p.id(), p.pos, p.info.radius) {
        p.info = old;
        return false;
    }
    p.soll_x = at.x;
    p.has_path = true;
    p.in_world = true;
    true
}

/// §2.5 `CheckPath` (0x7207c8) and `SwitchPath` for a pedestrian: onto the next path past
/// the end of this one by the rule of random traffic (§3.7); a two-way footpath that ends
/// turns the person round (0x72035c); the path is lost at the end of a one-way one and on
/// a tile that is no longer near.
fn check_path(
    net: &mut Network,
    dens: &TrafficDensities,
    near: &NearTiles,
    rng: &mut DelphiRandom,
    p: &mut Person,
) {
    for _ in 0..16 {
        let Some(seg) = net.path(p.info.path) else {
            break;
        };
        let z = p.info.path_pos.z;
        let forward = if z > seg.length && !p.info.reverse {
            true
        } else if z < 0.0 && p.info.reverse {
            false
        } else {
            break;
        };
        let links = seg.links_ahead(!forward);
        let (mut counter, mut forks) = (0, p.info.forks);
        let choice = switch_path(
            net,
            dens,
            rng,
            &p.info,
            p.info.path,
            links,
            &mut forks,
            &mut counter,
            None,
        );
        p.info.forks = forks;
        let next = choice
            .and_then(|i| links.get(i).copied())
            .and_then(|link| Some((link, net.path(link.path)?)));
        let Some((link, next)) = next else {
            if seg.typ == TYP_FOOT && seg.reverse == 2 {
                p.info.path_pos.z = if forward { 2.0 * seg.length - z } else { -z };
                p.info.reverse = forward;
                p.act_hdg = -p.act_hdg;
                break;
            }
            lose_path(net, p);
            return;
        };
        let over = if forward { z - seg.length } else { -z };
        let reverse = p.info.reverse != link.rev;
        p.info.path_pos.z = if reverse { next.length - over } else { over };
        p.info.reverse = reverse;
        let across = p.info.path_pos.x - seg.offset_x;
        p.info.path_pos.x = next.offset_x + if link.rev { -across } else { across };
        p.soll_x += next.offset_x - seg.offset_x;
        p.info.path = link.path;
    }
    if !near.is_near(p.info.path.tile) {
        lose_path(net, p);
    }
}

/// `pos` of a vehicle's frame in the world.
pub(super) fn to_world(pose: &Pose, local: DVec3) -> DVec3 {
    let (s, c) = pose.heading.sin_cos();
    pose.pos
        + DVec3::new(
            local.x * c + local.y * s,
            -local.x * s + local.y * c,
            local.z,
        )
}

/// A world point in a vehicle's frame (x right, y ahead, z up).
pub(super) fn to_local(pose: &Pose, world: DVec3) -> DVec3 {
    let (x, y) = pose.local(world);
    DVec3::new(x, y, world.z - pose.pos.z)
}
