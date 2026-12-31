//! The timetable vehicles of a map (§5.2, §5.8, §5.9): the thread that makes them, their
//! frame, and `KillNotNeededBuses`.

use hashbrown::HashMap;

use super::ailist::AiList;
use super::bodies::UserVehicle;
use super::bus::{Bus, Ctx, Passengers, Station, VehicleScript};
use super::drive::{Env, Lost, PaiMode};
use super::fleet::Fleet;
use super::lanes::TrackList;
use super::near::NearTiles;
use super::network::Network;
use super::place::{ActorId, Driver};
use super::spawn::MainBody;
use super::timetable::{Timetable, Today};
use super::train::{Train, TrainCar};
use super::vehicle::{DelphiRandom, Densities};

/// §5.2: with nothing to make the thread sleeps this long (s).
pub const THREAD_SLEEP: f64 = 0.5;

/// What a frame of the timetable vehicles needs from the game.
pub struct SchedFrame<'a> {
    pub today: Today,
    /// The simulation clock (s) and the frame's time (s).
    pub now: f64,
    pub dt: f32,
    pub frame: u32,
    pub mue: f32,
    pub users: &'a [UserVehicle],
}

/// The timetable, its stations and its vehicles: the AI's part of the main vehicle list.
#[derive(Debug, Clone, Default)]
pub struct Schedule {
    pub tt: Timetable,
    pub stations: Vec<Station>,
    pub fleet: Fleet,
    pub buses: Vec<Bus>,
    /// `[AIPriorityScheduled]`: lines with a higher `priority` get no AI vehicles.
    pub priority: i32,
    /// `[AIMaxCountScheduled]`: the main list holds no more vehicles than this.
    pub max_count: usize,
    /// The tours the player's vehicles with a timetable are on (§5.9); every vehicle of the
    /// player counts in the main list.
    pub player_tours: Vec<(usize, usize)>,
    pub player_vehicles: usize,
    /// A situation is loading: a pass of the thread makes every missing vehicle.
    pub initializing: bool,
    /// The clock was set since the last frame (`time_set`).
    pub time_was_set: bool,
    /// The next `ActorId` a new vehicle gets.
    pub next_id: u32,
    /// The trains of the AI list's vehicles (§8.5), by the vehicle the fleet draws: every
    /// car front to rear. A lone rail car with bogies is a train of one.
    pub consists: HashMap<usize, Vec<TrainCar>>,
    pub depot_termini: HashMap<usize, String>,
    sleep_until: f64,
}

impl Schedule {
    pub fn new(
        tt: Timetable,
        stations: Vec<Station>,
        fleet: Fleet,
        priority: i32,
        max_count: usize,
    ) -> Schedule {
        let mut s = Schedule {
            tt,
            stations,
            fleet,
            priority,
            max_count,
            next_id: 0x4000_0000,
            ..Schedule::default()
        };
        s.reset_all_tag_erledigt();
        s
    }

    /// `ResetAllTagErledigt` (0x737dac), when the timetable is initialised.
    pub fn reset_all_tag_erledigt(&mut self) {
        for t in self.tt.lines.iter_mut().flat_map(|l| &mut l.tours) {
            t.tag_erledigt = i32::MIN;
        }
    }

    /// The tours the players drive now, each with the entry it is taken at: a tour newly
    /// taken as in `player_takes_tour`, one given back open to the AI again.
    pub fn set_player_tours(&mut self, tours: &[(usize, usize, usize)]) {
        self.player_tours
            .retain(|p| tours.iter().any(|t| (t.0, t.1) == *p));
        for (line, tour, entry) in tours {
            if !self.player_tours.contains(&(*line, *tour)) {
                self.player_takes_tour(*line, *tour, *entry);
            }
        }
        self.refresh_tours();
    }

    /// `TProgMan` 0x70d160, called after every `SetTime` that sets the clock anew (0x6449e8,
    /// 0x676ad2, 0x6e3ad5, 0x70dfdd, 0x7576af), "Initialize Scheduled AI...": every timetable
    /// vehicle is put where its tour is at the new time (`AI_Scheduled_Initialize`, callback
    /// 0x70d0f4) and deleted if its tour has nothing for it then; the tours' `TagErledigt`
    /// start again from the vehicles that are left, and the missing ones are made as ever.
    pub fn time_set<P: Passengers>(
        &mut self,
        net: &mut Network,
        near: &NearTiles,
        others: &[MainBody],
        pax: &P,
        today: Today,
    ) -> Vec<ActorId> {
        for i in 0..self.buses.len() {
            if self.buses[i].veh.info.veh_type != Driver::Timetable {
                continue;
            }
            if self.buses[i].stays_in_place(&self.tt, &today) {
                self.buses[i].info_valid_act(&self.tt);
                self.buses[i].refresh_set_pos_on_near_tile(&self.tt);
                continue;
            }
            let id = self.buses[i].id();
            net.release(id);
            for car in self.buses[i].train.iter().flat_map(Train::ids) {
                net.release(car);
            }
            let mut bodies = others.to_vec();
            bodies.extend(self.main_bodies().into_iter().filter(|b| b.info.id != id));
            let ctx = Ctx {
                tt: &self.tt,
                stations: &self.stations,
                pax,
                today,
                near,
                bodies: &bodies,
            };
            let bus = &mut self.buses[i];
            bus.prev_visible = bus.veh.visible;
            bus.veh.lost = Some(Lost::Unplaced);
            bus.initialize(net, &ctx);
            bus.veh.mode = PaiMode::Driving;
            if bus.has_path() {
                keep_stop_order(&mut self.buses, i);
            }
        }
        let stays = |b: &Bus| b.veh.info.veh_type != Driver::Timetable || b.info_valid;
        let gone: Vec<ActorId> = self
            .buses
            .iter()
            .filter(|b| !stays(b))
            .flat_map(|b| std::iter::once(b.id()).chain(b.train.iter().flat_map(Train::ids)))
            .collect();
        self.buses.retain(stays);
        log::info!(
            "omsi buses: the clock was set to {:.0} s; {} gone, {} stay, {} of them on a path",
            today.time,
            gone.len(),
            self.buses.len(),
            self.buses.iter().filter(|b| b.has_path()).count()
        );
        self.reset_all_tag_erledigt();
        self.refresh_tours();
        gone
    }

    /// §5.2 `RefreshAllVehicleIndizes` (0x738048) and `RefreshAllTagErledigt` (0x737ec4).
    pub fn refresh_tours(&mut self) {
        for (l, line) in self.tt.lines.iter_mut().enumerate() {
            for (t, tour) in line.tours.iter_mut().enumerate() {
                tour.has_normal_veh = self.player_tours.contains(&(l, t));
                for b in self.buses.iter().filter(|b| b.line == l && b.tour == t) {
                    tour.has_normal_veh |= !b.amplifyer && b.veh.info.veh_type != Driver::Random;
                    tour.tag_erledigt = tour.tag_erledigt.max(b.start_day);
                }
            }
        }
    }

    /// The main list as random traffic and the buses see it: every vehicle on a path.
    pub fn main_bodies(&self) -> Vec<MainBody> {
        self.buses
            .iter()
            .filter(|b| b.has_path())
            .flat_map(Bus::bodies)
            .collect()
    }

    /// Adds the vehicles' occupancy (§1.5); the caller clears it once a frame for everybody.
    pub fn occupy(&mut self, net: &mut Network) {
        for b in self.buses.iter_mut().filter(|b| b.has_path()) {
            net.add_occupancy(&mut b.veh.info);
            for c in b.train.iter_mut().flat_map(|t| &mut t.tail) {
                if c.veh.lost.is_none() {
                    net.add_occupancy(&mut c.veh.info);
                }
            }
        }
    }

    /// Takes over what random traffic wrote into the bodies of `main_bodies` (the pushes of
    /// emergency vehicles).
    pub fn take_back(&mut self, bodies: &[MainBody]) {
        for m in bodies {
            if let Some(b) = self.buses.iter_mut().find(|b| b.id() == m.info.id) {
                b.veh.info.pushed = m.info.pushed;
                b.veh.info.pushed_time = m.info.pushed_time;
            }
        }
    }

    /// §5.2 the tests of the thread for one tour (0x6fe0aa..0x6fe385); the start day when
    /// the tour is to get its vehicle now.
    pub fn tour_missing(
        &self,
        net: &Network,
        line: usize,
        tour: usize,
        today: &Today,
    ) -> Option<i32> {
        let l = self.tt.lines.get(line)?;
        let t = l.tours.get(tour)?;
        if l.priority > self.priority || t.invalide {
            return None;
        }
        if self.buses.len() + self.player_vehicles >= self.max_count || t.has_normal_veh {
            return None;
        }
        let (answer, start_day) = self.tt.check_tour_actual_valid(line, tour, today, net);
        if answer >= 2 || t.tag_erledigt >= start_day {
            return None;
        }
        t.aigroup_index.map(|_| start_day)
    }

    /// §5.2 one pass of `TThreadCheckMissingScheduledAIVehicles.Execute` (0x6fdfd0) with the
    /// main thread's half (0x6fdbcc): a vehicle for the first tour that lacks one, every
    /// missing one while a situation loads. How many it made.
    #[allow(clippy::too_many_arguments)]
    pub fn check_missing<P: Passengers>(
        &mut self,
        net: &Network,
        ailist: &AiList,
        near: &NearTiles,
        others: &[MainBody],
        pax: &P,
        today: Today,
        now: f64,
        rng: &mut DelphiRandom,
    ) -> usize {
        if now < self.sleep_until && !self.initializing {
            return 0;
        }
        let mut made = 0;
        'pass: for line in 0..self.tt.lines.len() {
            for tour in 0..self.tt.lines[line].tours.len() {
                let Some(start_day) = self.tour_missing(net, line, tour, &today) else {
                    continue;
                };
                let carried = |n: &str| self.buses.iter().any(|b| b.number.as_deref() == Some(n));
                let Some((model, number)) = self
                    .fleet
                    .veh_and_number(&self.tt, ailist, line, tour, &carried, rng)
                else {
                    continue;
                };
                let cars = self.consists.get(&model);
                let first = cars.and_then(|c| c.first());
                let params = first.map(|c| c.params.clone());
                let Some(params) = params.or_else(|| ailist.all_veh.get(model).cloned()) else {
                    continue;
                };
                let mut bus = Bus::new(ActorId(self.next_id), params, net, line, tour, start_day);
                self.next_id += 1;
                bus.veh.model = first.map_or(model, |c| c.model);
                if let Some(cars) = cars {
                    let next = &mut self.next_id;
                    bus.train = Some(Train::make(cars, net, || {
                        *next += 1;
                        ActorId(*next - 1)
                    }));
                }
                bus.number = number;
                bus.depot_terminus = self.depot_termini.get(&model).cloned().unwrap_or_default();
                let mut bodies = others.to_vec();
                bodies.extend(self.main_bodies());
                let ctx = Ctx {
                    tt: &self.tt,
                    stations: &self.stations,
                    pax,
                    today,
                    near,
                    bodies: &bodies,
                };
                bus.initialize(net, &ctx);
                self.buses.push(bus);
                let last = self.buses.len() - 1;
                if self.buses[last].has_path() {
                    keep_stop_order(&mut self.buses, last);
                }
                self.refresh_tours();
                made += 1;
                if !self.initializing {
                    break 'pass;
                }
            }
        }
        if made == 0 {
            self.sleep_until = now + THREAD_SLEEP;
        }
        made
    }

    /// §5.8 the callback of `KillNotNeededBuses` (0x6fe4d8): whether the vehicle goes.
    pub fn not_needed(&self, b: &Bus) -> bool {
        if b.aussetzen_before_tourentry.is_some() && !b.has_path() {
            return true;
        }
        if b.veh.info.veh_type != Driver::Timetable || !b.info_valid {
            return b.path_fixed && !b.info_valid && !b.has_path();
        }
        let Some(tour) = self.tt.tour(b.line, b.tour) else {
            return false;
        };
        if b.tour_entry + 1 != tour.entries.len() {
            return false;
        }
        let stops = self.tt.trips.get(b.trip).map_or(0, |t| t.busstops.len());
        let done = b.next_busstop >= stops;
        match b.track.and_then(|t| self.tt.tracks.get(t)) {
            Some(track) => {
                let n = track.entries.len();
                let smooth = tour.entries[b.tour_entry].smooth_trans;
                b.track_entry() >= n || (b.track_entry() + 1 == n && done && smooth)
            }
            None => done,
        }
    }

    /// §5.8 `KillNotNeededBuses` (0x6fe6f8): at once, seen or not.
    pub fn kill_not_needed(&mut self, net: &mut Network) -> Vec<ActorId> {
        let gone: Vec<ActorId> = self
            .buses
            .iter()
            .filter(|b| self.not_needed(b))
            .map(|b| b.id())
            .collect();
        if !gone.is_empty() {
            for b in self.buses.iter().filter(|b| gone.contains(&b.id())) {
                net.release(b.id());
                for id in b.train.iter().flat_map(Train::ids) {
                    net.release(id);
                }
            }
            self.buses.retain(|b| !gone.contains(&b.id()));
            self.refresh_tours();
        }
        gone
    }

    /// `RefreshAllTracks` (0x735278) and `RefreshAllStnLinks` (0x73d99c), after tiles were
    /// loaded or unloaded: the timetable's paths are looked up again and the vehicles get
    /// their lists anew.
    pub fn network_changed(&mut self, net: &Network) {
        self.tt.resolve(net);
        for b in &mut self.buses {
            let entry = b.track_entry();
            b.veh.track = Some(TrackList {
                entries: self.tt.paths(b.track, b.stnlink),
                entry,
            });
            if let Some(t) = &mut b.train {
                t.retrack(&b.veh);
            }
        }
    }

    /// §2.5: the vehicles on `tile` lose their path before it is unloaded.
    pub fn tile_unloading(&mut self, net: &mut Network, tile: u32) {
        for b in self.buses.iter_mut() {
            let on_tile = b.bodies().any(|m| m.info.path.tile == tile);
            if b.has_path() && on_tile {
                b.veh.lose(net, Lost::TileUnloaded);
                if let Some(t) = &mut b.train {
                    t.lose(net, &mut b.veh, Lost::TileUnloaded);
                }
            }
        }
    }

    /// One frame: the thread's pass, every vehicle's tick in list order and its script,
    /// then `KillNotNeededBuses`. `others` are the bodies of the other lists (random
    /// traffic, the player's vehicle); the occupancy of everybody has to be in the network.
    /// The vehicles that went.
    #[allow(clippy::too_many_arguments)]
    pub fn frame<D: Densities, P: Passengers, S: VehicleScript>(
        &mut self,
        net: &mut Network,
        dens: &mut D,
        rng: &mut DelphiRandom,
        ailist: &AiList,
        near: &NearTiles,
        others: &[MainBody],
        f: &SchedFrame<'_>,
        pax: &P,
        script: &mut S,
        drawn: &dyn Fn(u32) -> bool,
    ) -> Vec<ActorId> {
        let mut gone = if std::mem::take(&mut self.time_was_set) {
            self.time_set(net, near, others, pax, f.today)
        } else {
            Vec::new()
        };
        self.check_missing(net, ailist, near, others, pax, f.today, f.now, rng);
        let mut bodies = others.to_vec();
        bodies.extend(self.main_bodies());
        for i in 0..self.buses.len() {
            let Schedule {
                tt,
                stations,
                buses,
                ..
            } = self;
            let bus = &mut buses[i];
            bus.prev_visible = bus.veh.visible;
            bus.veh.visible = bus.has_path() && drawn(bus.veh.info.path.tile);
            let placed = bus.has_path();
            {
                let ctx = Ctx {
                    tt,
                    stations,
                    pax,
                    today: f.today,
                    near,
                    bodies: &bodies,
                };
                let mut env = Env {
                    net: &mut *net,
                    dens: &mut *dens,
                    rng: &mut *rng,
                    users: f.users,
                    now: f.now,
                    dt: f.dt,
                    frame: f.frame,
                    mue: f.mue,
                };
                bus.tick(&mut env, &bodies[..], &ctx);
            }
            script.run(bus.script_vars(), f.dt);
            if !placed && bus.has_path() {
                keep_stop_order(buses, i);
            }
            let bus = &mut buses[i];
            let id = bus.id();
            let own: Vec<ActorId> = bus.train.iter().flat_map(Train::ids).collect();
            let body: Vec<MainBody> = bus.bodies().collect();
            let on_path = bus.has_path();
            for (pushed, gap) in std::mem::take(&mut bus.veh.pushes) {
                for b in buses.iter_mut().filter(|b| b.id() == pushed) {
                    b.veh.info.pushed = gap;
                    b.veh.info.pushed_time = f.now;
                }
                for b in bodies.iter_mut().filter(|b| b.info.id == pushed) {
                    b.info.pushed = gap;
                    b.info.pushed_time = f.now;
                }
            }
            bodies.retain(|b| b.info.id != id && !own.contains(&b.info.id));
            if on_path {
                bodies.extend(body);
            }
        }
        gone.extend(self.kill_not_needed(net));
        gone
    }

    /// §5.9 (0x67fe97..0x67ff96): the player takes a tour from `entry` on; the AI vehicle
    /// driving it is told to leave service before that entry.
    pub fn player_takes_tour(&mut self, line: usize, tour: usize, entry: usize) {
        for b in self
            .buses
            .iter_mut()
            .filter(|b| b.line == line && b.tour == tour)
        {
            if b.veh.info.veh_type == Driver::Timetable {
                b.aussetzen_before_tourentry = Some(entry);
            }
        }
        if !self.player_tours.contains(&(line, tour)) {
            self.player_tours.push((line, tour));
        }
        self.refresh_tours();
    }
}

impl Bus {
    /// §5.9 `TProgMan.VehicleCPU` (0x70d910): the player hands the vehicle to the AI. On a
    /// path that is one of its track entries at or before the next stop's it carries on as
    /// a timetable vehicle (true); otherwise it shows the depot destination and drives as
    /// random traffic.
    pub fn give_to_ai(&mut self, tt: &Timetable) -> bool {
        if !self.has_path() {
            return false;
        }
        let stop_entry = tt
            .trips
            .get(self.trip)
            .and_then(|t| t.busstops.get(self.next_busstop))
            .map(|s| s.trackentry);
        let at = self.veh.track.as_ref().and_then(|t| {
            let upto = stop_entry.map_or(t.entries.len(), |e| (e + 1).min(t.entries.len()));
            t.entries[..upto]
                .iter()
                .position(|p| *p == self.veh.info.path)
        });
        match at.filter(|_| self.info_valid) {
            Some(entry) => {
                self.set_track_entry(entry);
                self.veh.info.veh_type = Driver::Timetable;
                self.veh.mode = PaiMode::Standing;
                self.at_station = -1;
                self.path_fixed = true;
                true
            }
            None => {
                self.terminus = self.depot_terminus.clone();
                self.linie.clear();
                self.veh.info.veh_type = Driver::Random;
                self.veh.mode = PaiMode::Driving;
                false
            }
        }
    }

    /// §5.9 (0x70d8c8): the player takes the vehicle back.
    pub fn take_back(&mut self) {
        self.veh.info.veh_type = Driver::Player;
        self.veh.mode = PaiMode::Off;
        self.path_fixed = self.veh.info.railroad;
        self.engine = 0;
        self.at_station = 0;
    }
}

/// §8.6 for vehicle `i`, which was just given a path, against every other.
fn keep_stop_order(buses: &mut [Bus], i: usize) {
    for j in (0..buses.len()).filter(|j| *j != i) {
        let (a, b) = buses.split_at_mut(i.max(j));
        let (me, other) = if i < j {
            (&mut a[i], &mut b[0])
        } else {
            (&mut b[0], &mut a[j])
        };
        let z = me.veh.info.path_pos.z;
        me.keep_stop_order(other);
        me.lay_out |= me.veh.info.path_pos.z != z;
    }
}
