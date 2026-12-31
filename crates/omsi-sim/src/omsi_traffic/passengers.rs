//! People at stops and in buses: the buses in range of the stops (§6.6), filling a stop
//! (§6.5), boarding (§6.7), riding and getting off (§6.8), and what the timetable buses
//! ask about them (§5.6, §5.7).

use glam::DVec3;

use super::bus::Passengers;
use super::density::TrafficDensities;
use super::near::NearTiles;
use super::network::Network;
use super::people::{
    ALIGHT_FREE, Mode, ModeEx, People, Person, SubMode, lose_path, to_local, to_world,
};
use super::place::{ActorId, Pose};
use super::stops::{
    NextBus, RANGE, RANGE_FIXED, REFILL_MS, REFILL_SPREAD_MS, TourVehicle, refresh_schedule,
};
use super::timetable::{Timetable, Today};
use super::vehicle::DelphiRandom;

/// §6.7: a waiting person goes to the gather point for a bus faster than this (m/s), and
/// boards one slower than `BOARD_SPEED`.
pub const APPROACH_SPEED: f32 = 2.0;
pub const BOARD_SPEED: f32 = 3.0;
/// §6.7: a door counts as open from this value of its variable.
pub const DOOR_OPEN: f32 = 0.5;
/// §6.7: kept this far outside the bus's side until this near the door along it (m).
pub const SIDE_CLEAR: f64 = 0.5;
pub const DOOR_LEVEL: f64 = 1.0;
/// §6.8: gets out of a bus slower than this (m/s), and chooses the exit again once the
/// bus has stood this long (s).
pub const ALIGHT_SPEED: f32 = 1.0;
pub const EXIT_AGAIN: f32 = 1.0;
/// §6.8: stamping takes this long (s).
pub const STAMP_TIME: f32 = 1.0;
/// §6.6 second pass: within this of its stop (m) a bus showing `passOff` empties.
pub const PASS_OFF_DIST: f64 = 30.0;

/// `TSeat`, in the vehicle's frame (x right, y ahead, z up).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Seat {
    pub pos: DVec3,
    pub heading: f64,
    /// Bit 0 a seat (else a standing place), bit 1 not for passengers.
    pub flag: u8,
}

/// `EntriesProp`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct EntryProp {
    pub noticketsale: bool,
    pub withbutton: bool,
}

/// `TPassengerCabin` of a train, every vehicle's in the leading vehicle's frame.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Cabin {
    pub seats: Vec<Seat>,
    pub entries: Vec<DVec3>,
    pub entries_prop: Vec<EntryProp>,
    pub exits: Vec<DVec3>,
    pub stamper: Option<DVec3>,
    pub ticket_sale: Option<DVec3>,
    /// The vehicle type has path points (`paths.cfg`).
    pub has_path_points: bool,
    /// `TPathManager`: the path points, and from each its links in the file's order: the
    /// point at the other end and the points reached through it (0x72410c).
    pub points: Vec<DVec3>,
    pub routes: Vec<Vec<(usize, Vec<usize>)>>,
    /// The path point of each exit.
    pub exit_points: Vec<Option<usize>>,
}

impl Cabin {
    /// 0x72506c: the path point nearest `p`, the height counting five times; with `level`
    /// only points at most 2 m below `p` and none above it.
    pub fn nearest_point(&self, p: DVec3, level: bool) -> Option<usize> {
        let d = |q: &DVec3| DVec3::new(q.x - p.x, q.y - p.y, (q.z - p.z) * 5.0).length();
        let fits = |q: &DVec3| !level || (q.z <= p.z && p.z <= q.z + 2.0);
        let near = (0..self.points.len()).filter(|i| fits(&self.points[*i]));
        near.min_by(|a, b| d(&self.points[*a]).total_cmp(&d(&self.points[*b])))
            .or(if self.points.is_empty() {
                None
            } else {
                Some(0)
            })
    }

    /// `GetNextPoint` (0x7240b0): the point after `from` on the way to `to`, by the first
    /// link that reaches it.
    pub fn route_next(&self, from: usize, to: usize) -> Option<usize> {
        let links = self.routes.get(from)?;
        links.iter().find(|l| l.1.contains(&to)).map(|l| l.0)
    }
}

/// A train of the main list as the people read it this frame.
#[derive(Debug, Clone, PartialEq)]
pub struct BusView {
    pub id: ActorId,
    pub pose: Pose,
    pub x_l: f32,
    pub x_r: f32,
    /// m/s.
    pub veloc: f32,
    pub pathfixed: bool,
    /// `usertrain`, and the AI driving it (`PAI`).
    pub player: bool,
    pub ai_drives: bool,
    /// `vehtype` 2.
    pub rail: bool,
    /// `target_int_string`; none on a service run (`betriebsfahrt`).
    pub target: Option<String>,
    /// `target_int_string_passOff`.
    pub pass_off: Option<String>,
    /// km.
    pub kmcounter: f64,
    pub cabin: Cabin,
    /// `PAX_Entry<N>_Open`, `PAX_Exit<N>_Open`.
    pub entries_open: [f32; 8],
    pub exits_open: [f32; 8],
    /// Its tile is drawn.
    pub drawn: bool,
}

/// What the people keep on a train and write to it each frame.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct BusState {
    /// `PAX_Entry<N>_Req`, `PAX_Exit<N>_Req`: 1 where somebody asked this frame.
    pub entries_req: [f32; 8],
    pub exits_req: [f32; 8],
    /// The trigger `int_haltewunsch` this frame.
    pub haltewunsch: bool,
    pub rl_exit_req: bool,
    /// Stop indices.
    pub mystation: Option<usize>,
    pub mystations: Vec<usize>,
    pub all_get_off: bool,
    /// `usertrain`.
    pub player: bool,
    /// `seatOccupancy`.
    pub seat_taken: Vec<bool>,
    pub ticket_passenger: Option<ActorId>,
    /// s the train has stood.
    pub stood: f32,
}

/// The ticket step of §6.8 in the player's bus.
pub trait Tickets {
    /// `GetNewTicketType` (0x5ce590): 0 none, 2 stamps, 3 buys.
    fn ticket_type(&mut self, bus: &BusView, rng: &mut DelphiRandom) -> u8;
    /// `GetTicketReady` (0x7d2214).
    fn ready(&self, bus: ActorId) -> bool;
    /// A frame of the sale for the buyer at the desk (sub-modes 4 to 8); returns the
    /// sub-mode after it, `FinishedBuyingTicket` when they walk on.
    fn sale(&mut self, bus: ActorId, buyer: ActorId, sub: SubMode, dt: f32) -> SubMode;
}

/// Nobody stamps or buys.
pub struct NoTickets;

impl Tickets for NoTickets {
    fn ticket_type(&mut self, _bus: &BusView, _rng: &mut DelphiRandom) -> u8 {
        0
    }

    fn ready(&self, _bus: ActorId) -> bool {
        true
    }

    fn sale(&mut self, _bus: ActorId, _buyer: ActorId, _sub: SubMode, _dt: f32) -> SubMode {
        SubMode::FinishedBuyingTicket
    }
}

/// What a frame of the people reads from outside.
#[derive(Debug, Clone)]
pub struct PeopleFrame<'a> {
    /// The simulation clock (s) and the frame's time (s).
    pub now: f64,
    pub dt: f32,
    pub frame: u32,
    pub buses: &'a [BusView],
    /// None on a map without timetable lines: the stops fill whatever the time.
    pub tt: Option<&'a Timetable>,
    pub today: Today,
    pub tour_vehicles: &'a [TourVehicle],
    /// Where the player's bus is.
    pub player: Option<DVec3>,
}

impl PeopleFrame<'_> {
    fn bus(&self, id: ActorId) -> Option<&BusView> {
        self.buses.iter().find(|b| b.id == id)
    }
}

/// §6.7 `GetRandomFreeSeat` (0x7e93f8): a free place for a passenger, taken.
pub fn random_free_seat(
    cabin: &Cabin,
    state: &mut BusState,
    rng: &mut DelphiRandom,
) -> Option<usize> {
    state.seat_taken.resize(cabin.seats.len(), false);
    let free: Vec<usize> = (0..cabin.seats.len())
        .filter(|i| !state.seat_taken[*i] && cabin.seats[*i].flag & 2 == 0)
        .collect();
    if free.is_empty() {
        return None;
    }
    let i = free[rng.below(free.len() as i32) as usize];
    state.seat_taken[i] = true;
    Some(i)
}

/// §6.7 `GetNearestPoint` (0x725170) over the entries, from `at` in the bus's frame: the
/// nearest that is open or has a button and, for a ticket buyer, sells tickets; without
/// one the ticket condition is dropped; then entry 0.
pub fn nearest_entry(bus: &BusView, at: DVec3, buys: bool) -> usize {
    let usable = |i: usize, with_ticket: bool| {
        let prop = bus.cabin.entries_prop.get(i).copied().unwrap_or_default();
        (bus.entries_open[i.min(7)] >= DOOR_OPEN || prop.withbutton)
            && !(with_ticket && prop.noticketsale)
    };
    let nearest = |with_ticket: bool| {
        (0..bus.cabin.entries.len())
            .filter(|i| usable(*i, with_ticket))
            .min_by(|a, b| {
                let (da, db) = (
                    bus.cabin.entries[*a].distance(at),
                    bus.cabin.entries[*b].distance(at),
                );
                da.total_cmp(&db)
            })
    };
    nearest(buys).or_else(|| nearest(false)).unwrap_or(0)
}

fn nearest_exit(bus: &BusView, at: DVec3, only_open: bool) -> Option<usize> {
    (0..bus.cabin.exits.len())
        .filter(|i| !only_open || bus.exits_open[(*i).min(7)] > DOOR_OPEN)
        .min_by(|a, b| {
            let (da, db) = (
                bus.cabin.exits[*a].distance(at),
                bus.cabin.exits[*b].distance(at),
            );
            da.total_cmp(&db)
        })
}

impl People {
    /// The stops of the map, station `i` of the timetable at index `i`; their footpaths
    /// (§6.5 `FindPaxPath`) and their calls and destinations (`RefreshSchedule`).
    pub fn set_stops(
        &mut self,
        stops: Vec<super::stops::Stop>,
        net: &Network,
        tt: Option<&Timetable>,
    ) {
        self.stops = stops;
        self.network_changed(net);
        if let Some(tt) = tt {
            refresh_schedule(&mut self.stops, tt);
        }
    }

    /// The network was built or changed: the stops look for their footpaths again.
    pub fn network_changed(&mut self, net: &Network) {
        for s in &mut self.stops {
            s.pax_path = s.find_pax_path(net, net.lht);
        }
    }

    /// The people counting for stop `s` (`passcount_real`).
    pub fn at_stop(&self, s: usize) -> usize {
        let of = |p: &&Person| p.my_station == Some(s);
        let handed = self.handed.iter().filter(|h| **h == s).count();
        self.persons.iter().filter(of).count() + handed
    }

    /// §6.6 `StationsSearchBus` (0x61f9ec): which stops each train is in range of, which
    /// trains each stop offers to its people, and who has to get off.
    pub(super) fn search_buses(&mut self, _net: &Network, f: &PeopleFrame<'_>) {
        let gone: Vec<ActorId> = self
            .buses
            .keys()
            .filter(|id| f.bus(**id).is_none())
            .copied()
            .collect();
        for id in gone {
            self.bus_removed(id);
        }
        for s in &mut self.stops {
            s.next_buses.clear();
        }
        for b in f.buses {
            let state = self.buses.entry(b.id).or_default();
            state.entries_req = [0.0; 8];
            state.exits_req = [0.0; 8];
            state.haltewunsch = false;
            state.rl_exit_req = false;
            state.mystation = None;
            state.mystations.clear();
            state.all_get_off = false;
            state.player = b.player;
            state.seat_taken.resize(b.cabin.seats.len(), false);
            state.stood = if b.veloc.abs() < 0.01 {
                state.stood + f.dt
            } else {
                0.0
            };
            let range = if b.pathfixed { RANGE_FIXED } else { RANGE };
            for (si, stop) in self.stops.iter_mut().enumerate() {
                let d = b.pose.pos.distance(stop.pos);
                if d >= range as f64 {
                    continue;
                }
                state.mystations.push(si);
                let same_dir = (b.pose.heading - stop.heading).cos() > 0.0;
                if same_dir {
                    state.mystation = Some(si);
                }
                if b.target.as_deref().is_none_or(|t| t == stop.name) {
                    state.all_get_off = true;
                } else if same_dir {
                    stop.next_buses.push(NextBus {
                        bus: b.id,
                        near: stop.is_near(b.pose.pos),
                    });
                }
                if same_dir && d < PASS_OFF_DIST && b.pass_off.as_deref() == Some(&stop.name) {
                    state.all_get_off = true;
                }
            }
        }
    }

    /// §6.5: the station update (0x61c044) for every stop.
    pub(super) fn update_stops(
        &mut self,
        net: &Network,
        dens: &TrafficDensities,
        near: &NearTiles,
        rng: &mut DelphiRandom,
        f: &PeopleFrame<'_>,
    ) {
        let names: Vec<String> = self.stops.iter().map(|s| s.name.clone()).collect();
        let aussteiger: Vec<f32> = self.stops.iter().map(|s| s.preset_aussteiger).collect();
        let lines = f.tt.filter(|tt| !tt.lines.is_empty());
        let stops = &self.stops;
        self.handed.retain(|s| {
            let stop = stops.get(*s).filter(|s| near.is_near(s.tile));
            stop.zip(f.player)
                .is_some_and(|(s, at)| at.distance(s.pos) < RANGE as f64)
        });
        for s in 0..self.stops.len() {
            let stop = &mut self.stops[s];
            let was = stop.active;
            stop.active = near.is_near(stop.tile);
            if !stop.active {
                if was {
                    self.remove_passengers(s);
                }
                continue;
            }
            if !was {
                stop.draw_random_factor(rng);
                stop.refresh_timer = 0.0;
            }
            let factor = match lines {
                Some(tt) => {
                    stop.refresh_arrivals(tt, &f.today, f.tour_vehicles, &names, &aussteiger);
                    stop.time_factor()
                }
                None => 1.0,
            };
            stop.refresh_wanted(factor, self.pass_factor, dens.act_passenger);
            stop.refresh_timer += f.dt * 1000.0;
            if !was {
                self.add_missing(s, false, net, rng);
            } else if self.stops[s].refresh_timer > REFILL_MS + REFILL_SPREAD_MS * rng.unit() {
                if self.at_stop(s) < self.stops[s].wanted {
                    self.add_missing(s, true, net, rng);
                } else {
                    self.stops[s].refresh_timer = 0.0;
                }
            }
        }
    }

    /// §6.5 `AddMissingPassenger` (0x61bdf4): people for stop `s` up to its wanted count:
    /// on its first run anybody walking the streets, later only people not drawn who walk
    /// the streets, have no bus or sit in a bus that is not the player's.
    pub(super) fn add_missing(
        &mut self,
        s: usize,
        only_one: bool,
        net: &Network,
        rng: &mut DelphiRandom,
    ) {
        let first_run = self.stops[s].first_run;
        let mut real = self.at_stop(s);
        for i in 0..self.persons.len() {
            if real >= self.stops[s].wanted {
                break;
            }
            let p = &self.persons[i];
            let street = p.mode_ex == ModeEx::WalkStreet;
            let player = p
                .my_bus
                .and_then(|b| self.buses.get(&b))
                .is_some_and(|b| b.player);
            let fits = if first_run {
                street
            } else {
                !p.renderme && (street || p.my_bus.is_none() || !player)
            };
            if !fits || p.my_station == Some(s) || matches!(p.mode_ex, ModeEx::DrivingBus) {
                continue;
            }
            if self.set_wait(i, s, net, rng) {
                real += 1;
                if only_one {
                    break;
                }
            }
        }
        self.stops[s].first_run = false;
    }

    /// Gives back the waiting place and the place in the bus person `i` holds.
    fn give_back(&mut self, i: usize) {
        let p = &mut self.persons[i];
        if let (Some(s), Some(seat)) = (p.my_station, p.seat_stn.take()) {
            if let Some(t) = self.stops.get_mut(s).and_then(|s| s.taken.get_mut(seat)) {
                *t = false;
            }
        }
        if let (Some(b), Some(seat)) = (p.my_bus, p.seat_bus.take()) {
            if let Some(state) = self.buses.get_mut(&b) {
                if let Some(t) = state.seat_taken.get_mut(seat) {
                    *t = false;
                }
                if state.ticket_passenger == Some(p.info.id) {
                    state.ticket_passenger = None;
                }
            }
        }
    }

    /// §6.5 `SetHumanWaitAtMe` (0x61bb58) → `SetWaitForBus` (0x6260f4): person `i` waits at
    /// stop `s`, put on a free waiting place at once, with a destination drawn from the
    /// stop's `Aussteiger`. False when the stop has no free place on a loaded tile.
    pub(super) fn set_wait(
        &mut self,
        i: usize,
        s: usize,
        net: &Network,
        rng: &mut DelphiRandom,
    ) -> bool {
        let stop = &mut self.stops[s];
        let Some(seat) = stop.random_free_place(rng) else {
            return false;
        };
        if !net.tile_loaded(stop.places[seat].tile) {
            stop.taken[seat] = false;
            return false;
        }
        self.give_back(i);
        let destination = self.stops[s].draw_destination(rng).map(|d| d.0);
        let place = self.stops[s].places[seat];
        self.wait_at(
            i,
            s,
            Some(seat),
            (place.pos, place.heading),
            destination,
            rng,
        );
        true
    }

    /// Person `i`, whom the player's bus took from stop `s` and left behind, waits there on, in
    /// place `seat` when it is still free; without any free place, where they stand (`at`:
    /// place and heading).
    pub fn take_back(
        &mut self,
        i: usize,
        s: usize,
        seat: Option<usize>,
        at: (DVec3, f64),
        target: Option<String>,
        rng: &mut DelphiRandom,
    ) -> bool {
        if let Some(k) = self.handed.iter().position(|h| *h == s) {
            self.handed.swap_remove(k);
        }
        if self.persons[i].mode_ex == ModeEx::DrivingBus {
            return false;
        }
        self.give_back(i);
        let stop = &mut self.stops[s];
        let same = seat.filter(|k| stop.taken.get(*k) == Some(&false));
        let seat = same.or_else(|| stop.random_free_place(rng));
        if let Some(k) = seat {
            stop.taken[k] = true;
        }
        let at = seat.map_or(at, |k| (stop.places[k].pos, stop.places[k].heading));
        self.wait_at(i, s, seat, at, target, rng);
        true
    }

    fn wait_at(
        &mut self,
        i: usize,
        s: usize,
        seat: Option<usize>,
        (pos, heading): (DVec3, f64),
        destination: Option<String>,
        rng: &mut DelphiRandom,
    ) {
        let stop = &self.stops[s];
        let p = &mut self.persons[i];
        p.walk_on_street();
        p.my_station = Some(s);
        p.seat_stn = seat;
        p.pos = pos;
        p.heading = heading;
        p.target = pos;
        p.wait_before_end = false;
        p.mode_ex = ModeEx::WalkingToBusstop;
        p.mode = Mode::WalkToTarget;
        p.way_to_go = 1.0 + 19.0 * rng.unit();
        p.pre_reached = false;
        p.termini_index = None;
        p.target_station = destination;
        if let Some(name) = &p.target_station {
            if let Some(k) = stop.termini.iter().position(|t| &t.target == name) {
                p.termini_index = Some(k);
                p.pre_target = stop.termini[k].pretarget.clone();
                p.pre_dist = stop.termini[k].pretargetdist;
            }
        }
    }

    /// "Reset Passengers..." after the clock is set (0x61ee44, 0x61c030): every stop gives
    /// its waiting people back and is no longer active, so that a near one starts afresh.
    pub fn reset_passengers(&mut self) {
        for s in 0..self.stops.len() {
            self.remove_passengers(s);
            self.stops[s].active = false;
        }
    }

    /// §6.5 `RemovePassenger` (0x61bf30): everybody waiting at stop `s` (modes 1 and 6)
    /// is back in the pool, and the stop's places are free.
    pub(super) fn remove_passengers(&mut self, s: usize) {
        for p in &mut self.persons {
            let waits = matches!(p.mode_ex, ModeEx::WaitingForBus | ModeEx::WalkingToBusstop);
            if p.my_station == Some(s) && waits {
                p.walk_on_street();
            }
        }
        self.stops[s].taken.fill(false);
    }

    /// `SetAIModeEx(6)` (0x62e547) from the gather point or the door: back to a free
    /// waiting place of the stop, on foot; to the stop itself when there is none (0x62ea94).
    fn back_to_place(&mut self, i: usize, rng: &mut DelphiRandom) {
        self.give_back(i);
        let p = &mut self.persons[i];
        let place = p.my_station.and_then(|s| {
            let stop = self.stops.get_mut(s)?;
            let seat = stop.random_free_place(rng);
            Some((seat, seat.map_or(stop.pos, |k| stop.places[k].pos)))
        });
        let Some((seat, pos)) = place else {
            p.walk_on_street();
            return;
        };
        p.my_bus = None;
        p.seat_stn = seat;
        p.target = pos;
        p.wait_before_end = false;
        p.way_to_go = 1.0 + 19.0 * rng.unit();
        p.mode_ex = ModeEx::WalkingToBusstop;
        p.mode = Mode::WalkToTarget;
    }

    /// `SetAIModeEx(2)` (0x62ec1e): to the stop's gather point.
    fn to_gather_point(&mut self, i: usize, lht: bool) {
        self.give_back(i);
        let p = &mut self.persons[i];
        let Some(stop) = p.my_station.and_then(|s| self.stops.get(s)) else {
            p.walk_on_street();
            return;
        };
        p.target = stop.gotopoint(lht);
        p.wait_before_end = true;
        p.mode_ex = ModeEx::WalkingToBusPre;
        p.mode = Mode::WalkToTarget;
    }

    /// A frame of a person at a stop or in a bus (§6.7, §6.8).
    pub(super) fn passenger(
        &mut self,
        i: usize,
        net: &mut Network,
        rng: &mut DelphiRandom,
        f: &PeopleFrame<'_>,
        tickets: &mut dyn Tickets,
    ) {
        match self.persons[i].mode_ex {
            ModeEx::WalkingToBusstop => {
                self.persons[i].collision = self.collision_of(i);
                let p = &mut self.persons[i];
                p.walk_to_target(f.dt);
                if p.mode == Mode::AtTarget {
                    self.wait_for_bus(i);
                }
            }
            ModeEx::WaitingForBus => self.waiting(i, net.lht, rng, f),
            ModeEx::WalkingToBusPre => self.to_gather(i, rng, f, tickets),
            ModeEx::WalkingToBus => self.to_door(i, net.lht, rng, f),
            ModeEx::WalkingInBusToPlace => self.to_place(i, f, tickets),
            ModeEx::SittingInBus => self.riding(i, rng, f),
            ModeEx::WalkingInBusToExit => self.to_exit(i, net, rng, f),
            _ => {}
        }
        self.release_stop(i);
    }

    /// `SetAIModeEx(1)` (0x62eb12): on the waiting place, sitting or standing by its flag.
    fn wait_for_bus(&mut self, i: usize) {
        let p = &mut self.persons[i];
        let Some(stop) = p.my_station.and_then(|s| self.stops.get(s)) else {
            p.walk_on_street();
            return;
        };
        p.state = 0;
        if let Some(place) = p.seat_stn.and_then(|k| stop.places.get(k)) {
            p.pos = place.pos;
            p.heading = place.heading;
            p.state = if place.sitting { 2 } else { 0 };
        }
        p.act_speed = 0.0;
        p.mode_ex = ModeEx::WaitingForBus;
        p.mode = Mode::Stop;
    }

    /// §6.7 mode 1 (0x62ba99..0x62bb8d): waiting; asks the stop for a bus each frame.
    fn waiting(&mut self, i: usize, lht: bool, rng: &mut DelphiRandom, f: &PeopleFrame<'_>) {
        let p = &self.persons[i];
        let Some(stop) = p.my_station.and_then(|s| self.stops.get(s)) else {
            return;
        };
        let shows = |id: ActorId| {
            f.bus(id)
                .filter(|b| b.cabin.has_path_points && !b.cabin.entries.is_empty())
                .and_then(|b| b.target.as_deref())
        };
        let next = stop.next_bus(p.termini_index, &shows);
        let bus = next.and_then(|n| Some((n, f.bus(n.bus)?)));
        self.persons[i].my_bus = bus.map(|b| b.1.id);
        let Some((next, bus)) = bus else {
            return;
        };
        if bus.rail {
            if bus.veloc < BOARD_SPEED {
                self.take_seat(i, bus, rng, &mut NoSale);
            }
        } else if bus.veloc > APPROACH_SPEED || next.near {
            self.to_gather_point(i, lht);
            self.persons[i].my_bus = Some(bus.id);
        }
    }

    /// §6.7: a free place is drawn and the person goes to the door; without one they stay.
    fn take_seat(
        &mut self,
        i: usize,
        bus: &BusView,
        rng: &mut DelphiRandom,
        tickets: &mut dyn Tickets,
    ) {
        let state = self.buses.entry(bus.id).or_default();
        let Some(seat) = random_free_seat(&bus.cabin, state, rng) else {
            return;
        };
        self.give_back(i);
        let p = &mut self.persons[i];
        p.my_bus = Some(bus.id);
        p.seat_bus = Some(seat);
        p.ticket = if bus.player {
            tickets.ticket_type(bus, rng)
        } else {
            0
        };
        p.sub = SubMode::None;
        p.wait_before_end = false;
        p.mode_ex = ModeEx::WalkingToBus;
        p.mode = Mode::WalkToTarget;
    }

    /// §6.7 mode 2 (0x62bb97..0x62bbff): to the gather point, 0.7 m short of it; to the
    /// door once the bus is slow and at the stop; back to a place when it is gone.
    fn to_gather(
        &mut self,
        i: usize,
        rng: &mut DelphiRandom,
        f: &PeopleFrame<'_>,
        tickets: &mut dyn Tickets,
    ) {
        self.persons[i].collision = self.collision_of(i);
        let p = &mut self.persons[i];
        p.walk_to_target(f.dt);
        let listed = p
            .my_station
            .and_then(|s| self.stops.get(s))
            .and_then(|s| s.next_buses.iter().find(|n| Some(n.bus) == p.my_bus))
            .and_then(|n| Some((*n, f.bus(n.bus)?)));
        let Some((next, bus)) = listed else {
            self.back_to_place(i, rng);
            return;
        };
        if bus.veloc < BOARD_SPEED && next.near {
            self.take_seat(i, bus, rng, tickets);
        }
    }

    /// §6.7 mode 3 (0x62bcc4..0x62c5e2): to the nearest usable entry, along the bus's side
    /// until level with it; asks for the door while waiting before it.
    fn to_door(&mut self, i: usize, lht: bool, rng: &mut DelphiRandom, f: &PeopleFrame<'_>) {
        let p = &self.persons[i];
        let next = p
            .my_station
            .and_then(|s| self.stops.get(s))
            .and_then(|s| s.next_buses.iter().find(|n| Some(n.bus) == p.my_bus))
            .and_then(|n| Some((*n, f.bus(n.bus)?)));
        let all_off = p
            .my_bus
            .and_then(|b| self.buses.get(&b))
            .is_none_or(|b| b.all_get_off);
        let Some((_, bus)) = next
            .filter(|(n, b)| n.near && b.cabin.has_path_points && !all_off && p.seat_bus.is_some())
        else {
            self.back_to_place(i, rng);
            return;
        };
        if !bus.rail && bus.veloc >= BOARD_SPEED {
            self.to_gather_point(i, lht);
            self.persons[i].my_bus = Some(bus.id);
            return;
        }
        self.persons[i].collision = self.collision_of(i);
        let p = &mut self.persons[i];
        let at = to_local(&bus.pose, p.pos);
        let e = nearest_entry(bus, at, p.ticket == 3);
        let door = bus.cabin.entries.get(e).copied().unwrap_or(DVec3::ZERO);
        p.entry_exit = e;
        p.wait_before_end = bus.entries_open[e.min(7)] <= DOOR_OPEN;
        let level = (at.y - door.y).abs() <= DOOR_LEVEL;
        let aim = if level {
            door
        } else if door.x < 0.0 {
            DVec3::new(bus.x_l as f64 - SIDE_CLEAR, door.y, door.z)
        } else {
            DVec3::new(bus.x_r as f64 + SIDE_CLEAR, door.y, door.z)
        };
        p.target = to_world(&bus.pose, aim);
        p.walk_to_target(f.dt);
        if !level {
            if p.mode != Mode::WalkToTarget {
                p.mode = Mode::WalkToTarget;
            }
            return;
        }
        if matches!(p.mode, Mode::WaitBeforeTarget | Mode::AtTarget) {
            if let Some(state) = self.buses.get_mut(&bus.id) {
                state.entries_req[e.min(7)] = 1.0;
            }
        }
        let stood = self.buses.get(&bus.id).map_or(0.0, |s| s.stood);
        let p = &mut self.persons[i];
        if stood >= 60.0 && p.mode != Mode::AtTarget && !p.held_reported {
            p.held_reported = true;
            log::warn!(
                "bus {} held at a stop by somebody who cannot get on: entry {} open {:.2}, mode {:?}, {:.1} m from the door",
                bus.id.0,
                e,
                bus.entries_open[e.min(7)],
                p.mode,
                p.pos.distance(p.target),
            );
        }
        if self.persons[i].mode == Mode::AtTarget {
            self.board(i, bus);
        }
    }

    /// `SetAIModeEx(4)` (0x62ed40): aboard, a child of the bus. In a train that is not
    /// the player's the person is on the place at once (0x62edea).
    fn board(&mut self, i: usize, bus: &BusView) {
        let p = &mut self.persons[i];
        p.pos = to_local(&bus.pose, p.pos);
        p.heading -= bus.pose.heading;
        p.in_world = false;
        p.enter_bus_at = bus.kmcounter;
        p.collision = 0;
        p.mode_ex = ModeEx::WalkingInBusToPlace;
        p.mode = Mode::WalkToPathTarget;
        p.wait_before_end = false;
        let seat = p.seat_bus.and_then(|s| bus.cabin.seats.get(s)).copied();
        if !bus.player {
            p.ticket = 0;
            sit(p, seat);
            return;
        }
        let desk = match p.ticket {
            2 => bus.cabin.stamper,
            3 => bus.cabin.ticket_sale,
            _ => None,
        };
        if desk.is_none() {
            p.ticket = 0;
        }
        p.target = desk.or(seat.map(|s| s.pos)).unwrap_or(p.pos);
    }

    /// §6.8 mode 4 (0x62c5e7..0x62d1bc) in the player's bus: to the stamper, the desk or
    /// the place; one buyer at the desk at a time.
    fn to_place(&mut self, i: usize, f: &PeopleFrame<'_>, tickets: &mut dyn Tickets) {
        let Some(bus) = self.persons[i].my_bus.and_then(|b| f.bus(b)) else {
            return;
        };
        self.persons[i].collision = self.collision_of(i);
        let p = &mut self.persons[i];
        let seat = p.seat_bus.and_then(|s| bus.cabin.seats.get(s)).copied();
        if p.sub == SubMode::None {
            p.walk_to_target(f.dt);
            if p.mode != Mode::AtPathTarget {
                return;
            }
        }
        if bus.ai_drives {
            p.ticket = 0;
        }
        let state = self.buses.entry(bus.id).or_default();
        let id = p.info.id;
        match (p.ticket, p.sub) {
            (2, SubMode::None) => {
                p.sub = SubMode::Stamp;
                p.timer = STAMP_TIME;
                return;
            }
            (2, _) => {
                p.timer -= f.dt;
                if p.timer > 0.0 {
                    return;
                }
            }
            (3, SubMode::None) => {
                p.sub = SubMode::WaitForTicketBuy;
                return;
            }
            (3, SubMode::WaitForTicketBuy) => {
                if state.ticket_passenger.is_none() && tickets.ready(bus.id) {
                    state.ticket_passenger = Some(id);
                    p.sub = SubMode::WaitForGeldabwurf;
                }
                return;
            }
            (3, sub) => {
                p.sub = tickets.sale(bus.id, id, sub, f.dt);
                if p.sub != SubMode::FinishedBuyingTicket {
                    return;
                }
                state.ticket_passenger = None;
            }
            _ => {
                sit(p, seat);
                return;
            }
        }
        p.ticket = 0;
        p.sub = SubMode::None;
        p.mode = Mode::WalkToPathTarget;
        p.target = seat.map_or(p.pos, |s| s.pos);
    }

    /// §6.8 mode 7 (0x62d1c1..0x62d2f9): riding; up for the exit when everybody has to get
    /// off, at the destination, or once the bus has driven `WayToGo`.
    fn riding(&mut self, i: usize, rng: &mut DelphiRandom, f: &PeopleFrame<'_>) {
        let p = &mut self.persons[i];
        let Some(bus) = p.my_bus.and_then(|b| f.bus(b)) else {
            return;
        };
        let state = self.buses.entry(bus.id).or_default();
        let at = state
            .mystation
            .and_then(|s| self.stops.get(s))
            .map(|s| s.name.as_str());
        if !p.pre_reached && p.target_station.is_some() && at == Some(p.pre_target.as_str()) {
            p.pre_reached = true;
            p.enter_bus_at = bus.kmcounter;
            p.way_to_go = (0.2 + 0.6 * rng.unit()) * p.pre_dist / 1000.0;
        }
        let driven = (bus.kmcounter - p.enter_bus_at) as f32;
        let up = state.all_get_off
            || (p.target_station.is_some() && at == p.target_station.as_deref())
            || ((p.target_station.is_none() || p.pre_reached) && driven >= p.way_to_go);
        if !up {
            return;
        }
        p.got_up = format!(
            "at {:.1} m/s, everybody off {}, bus at {:?}, going to {:?} after {:?} ({:.0} m), rode {:.3} of {:.3} km",
            bus.veloc,
            state.all_get_off,
            at,
            p.target_station,
            p.pre_target,
            p.pre_dist,
            driven,
            p.way_to_go
        );
        state.haltewunsch = true;
        if let Some(t) = p.seat_bus.take().and_then(|s| state.seat_taken.get_mut(s)) {
            *t = false;
        }
        let Some(exit) = nearest_exit(bus, p.pos, false) else {
            p.walk_on_street();
            return;
        };
        state.exits_req[exit.min(7)] = 1.0;
        p.entry_exit = exit;
        p.pt = bus.cabin.nearest_point(p.pos, true);
        p.pt_target = bus.cabin.exit_points.get(exit).copied().flatten();
        if let Some(at) = p.pt.and_then(|q| bus.cabin.points.get(q)) {
            p.pos = *at;
        }
        p.target = bus.cabin.exits[exit];
        p.wait_before_end = true;
        p.state = 0;
        p.mode_ex = ModeEx::WalkingInBusToExit;
        p.mode = Mode::WalkToPathTarget;
    }

    /// §6.8 mode 5 (0x62d35c..0x62d7fd): to the exit, asking for the stop and the door;
    /// out at a stop through an open door, then away along the stop's footpath.
    fn to_exit(
        &mut self,
        i: usize,
        net: &mut Network,
        rng: &mut DelphiRandom,
        f: &PeopleFrame<'_>,
    ) {
        let Some(bus) = self.persons[i].my_bus.and_then(|b| f.bus(b)) else {
            return;
        };
        self.persons[i].collision = self.collision_of(i);
        let p = &mut self.persons[i];
        let state = self.buses.entry(bus.id).or_default();
        if state.mystation.is_some() && state.stood >= EXIT_AGAIN {
            if let Some(e) = nearest_exit(bus, p.pos, true) {
                p.entry_exit = e;
            }
        }
        let e = p.entry_exit;
        state.haltewunsch = true;
        state.rl_exit_req = true;
        state.exits_req[e.min(7)] = 1.0;
        let open = bus.exits_open[e.min(7)] > DOOR_OPEN;
        let door = bus.cabin.exit_points.get(e).copied().flatten();
        let walked = p.pt.filter(|_| door.is_some());
        if walked.is_some() {
            p.pt_target = door;
        }
        let last = walked.is_none() || p.pt == p.pt_target;
        let point = walked.and_then(|q| bus.cabin.points.get(q)).copied();
        p.target = point.or(bus.cabin.exits.get(e).copied()).unwrap_or(p.pos);
        p.wait_before_end = last && !(open && state.mystation.is_some());
        p.walk_to_target(f.dt);
        if p.mode == Mode::AtPathTarget && !last {
            let next =
                p.pt.zip(p.pt_target)
                    .and_then(|(a, b)| bus.cabin.route_next(a, b));
            if let Some(n) = next {
                p.pt_prev = p.pt_from;
                p.pt_from = p.pt;
                p.pt = Some(n);
                p.mode = Mode::WalkToPathTarget;
                return;
            }
        }
        let out = p.mode == Mode::AtPathTarget && bus.veloc < ALIGHT_SPEED && open;
        if state.mystation.is_some() && state.stood >= 60.0 && !out && !p.held_reported {
            p.held_reported = true;
            log::warn!(
                "bus {} held at a stop by a rider who cannot get off: exit {} open {:.2}, station {:?}, mode {:?}, point {:?} of {:?}, last {}, route {:?}; got up {}",
                bus.id.0,
                e,
                bus.exits_open[e.min(7)],
                state.mystation,
                p.mode,
                p.pt,
                p.pt_target,
                last,
                p.pt.zip(p.pt_target)
                    .and_then(|(a, b)| bus.cabin.route_next(a, b)),
                p.got_up,
            );
        }
        let Some(stop) = state.mystation.filter(|_| out) else {
            return;
        };
        p.pos = to_world(&bus.pose, p.pos);
        p.heading += bus.pose.heading;
        let path = self.stops.get(stop).and_then(|s| s.pax_path);
        let Some((path, seg)) = path.and_then(|id| Some((id, net.path(id)?))) else {
            lose_path(net, p);
            return;
        };
        p.walk_on_street();
        let z = seg.project_free(p.pos.truncate());
        let axis = Pose {
            pos: seg.point_at(z, 0.0),
            heading: seg.heading(z),
        };
        p.info.path = path;
        p.info.path_pos.z = z;
        p.info.path_pos.x = axis.local(p.pos).0 as f32;
        p.info.reverse = match seg.reverse {
            2 => rng.below(50) > 24,
            r => r == 1,
        };
        p.info.forks = [None; 5];
        p.soll_x = seg.offset_x + (2.0 * rng.unit() - 1.0) * (seg.width - 0.35) / 2.0;
        p.dist_timer = ALIGHT_FREE;
        p.act_hdg = 0.0;
        p.has_path = true;
        p.place(net);
    }

    /// §6.8 (0x62d802..0x62d888): aboard, a person counts for the stop they boarded at
    /// until the bus is out of its range.
    fn release_stop(&mut self, i: usize) {
        let p = &mut self.persons[i];
        let aboard = matches!(
            p.mode_ex,
            ModeEx::WalkingInBusToPlace | ModeEx::WalkingInBusToExit | ModeEx::SittingInBus
        );
        let (Some(s), Some(bus), true) = (p.my_station, p.my_bus, aboard) else {
            return;
        };
        if !self
            .buses
            .get(&bus)
            .is_some_and(|b| b.mystations.contains(&s))
        {
            p.my_station = None;
        }
    }
}

/// `SetAIModeEx(7)` (0x62ee62): on the reserved place.
fn sit(p: &mut Person, seat: Option<Seat>) {
    if let Some(seat) = seat {
        p.pos = seat.pos;
        p.heading = seat.heading;
        p.state = if seat.flag & 1 != 0 { 2 } else { 0 };
    }
    p.act_speed = 0.0;
    p.sub = SubMode::None;
    p.mode_ex = ModeEx::SittingInBus;
    p.mode = Mode::Stop;
}

/// A rail vehicle sells nothing at its doors.
struct NoSale;

impl Tickets for NoSale {
    fn ticket_type(&mut self, _bus: &BusView, _rng: &mut DelphiRandom) -> u8 {
        0
    }

    fn ready(&self, _bus: ActorId) -> bool {
        true
    }

    fn sale(&mut self, _bus: ActorId, _buyer: ActorId, _sub: SubMode, _dt: f32) -> SubMode {
        SubMode::FinishedBuyingTicket
    }
}

impl Passengers for People {
    fn wants_stop(&self, bus: ActorId, station: u32) -> bool {
        self.persons.iter().any(|p| {
            let here = p
                .my_station
                .and_then(|s| self.stops.get(s))
                .map(|s| s.id_code);
            match p.mode_ex {
                ModeEx::WalkingInBusToExit => p.my_bus == Some(bus),
                ModeEx::WaitingForBus | ModeEx::WalkingToBusPre | ModeEx::WalkingToBus => {
                    here == Some(station)
                }
                _ => false,
            }
        })
    }

    fn still_using(&self, bus: ActorId, station: u32) -> bool {
        self.persons.iter().any(|p| {
            let here = p
                .my_station
                .and_then(|s| self.stops.get(s))
                .map(|s| s.id_code);
            match p.mode_ex {
                ModeEx::WalkingInBusToExit => p.my_bus == Some(bus),
                ModeEx::WalkingToBus => here == Some(station) && p.my_bus == Some(bus),
                _ => false,
            }
        })
    }
}
