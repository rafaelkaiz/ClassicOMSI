//! A timetable vehicle (§5.3 to §5.9): its place in the timetable, `SetNewPath` for
//! `veh_type` 1, the stop logic of `CalculatePAI` and `TVehicleInst.CalculatePath`.

use glam::DVec3;

use super::bogie::TileState;
use super::drive::{Env, Lost, PaiMode, Vehicle};
use super::lanes::TrackList;
use super::near::NearTiles;
use super::network::Network;
use super::path::{PathId, TYP_RAIL};
use super::place::{ActorId, Actors, Driver, PathInfo, Pose};
use super::spawn::MainBody;
use super::timetable::{DAY, Timetable, Today};
use super::train::Train;
use super::vehicle::{Densities, VehicleParams};

/// §5.6: `Anschmiegdist` of a station that gives none (m).
pub const DEFAULT_ANSCHMIEGDIST: f32 = 30.0;
/// §5.6: the stop distances of a vehicle that has not seen its stop yet.
pub const FAR: f32 = 1_000_000.0;
/// §5.6: the decision to stop falls at max(this, `Anschmiegdist`) from the stop (m).
pub const DECIDE_DIST: f32 = 50.0;
/// §5.6: a held stop is served when the vehicle is more than this early (s).
pub const EARLY_HELD: f32 = 120.0;
/// §5.6: a timed stop (`stopping` ≥ 3) is served when more than this early (s).
pub const EARLY_TIMED: f32 = 20.0;
/// §5.6: arrived within this distance of the stop (m).
pub const ARRIVED_DIST: f32 = 5.0;
/// §5.6: or blocked within this share of `Anschmiegdist`, this near the lateral target (m).
pub const ARRIVED_BEHIND: f32 = 0.9;
pub const ARRIVED_LATERAL: f32 = 2.0;
/// §5.7: the least wait at a stop (s).
pub const MIN_WAIT: f64 = 10.0;
/// §5.7: the engine goes off after this long (s) when more than `ENGINE_OFF_AHEAD` remain.
pub const ENGINE_OFF_AFTER: f64 = 6.0;
pub const ENGINE_OFF_AHEAD: f32 = 60.0;
/// §5.7: the engine comes on, and the next destination is shown, this long before (s).
pub const ENGINE_ON_BEFORE: f32 = 20.0;
pub const ENGINE_ON_BEFORE_RAIL: f32 = 120.0;
/// §8.6: two vehicles for the same stop nearer than this on one path are put apart by the
/// second value (m, 0x71dc94, 0x71dc98).
pub const STOP_ORDER_NEAR: f32 = 9.0;
pub const STOP_ORDER_GAP: f32 = 18.0;
/// §5.4: `SetSoll` after `SetNewPath`.
pub const SET_SOLL: u8 = 5;

/// `TStationInst` as the buses read it (§5.6).
#[derive(Debug, Clone, PartialEq)]
pub struct Station {
    pub id_code: u32,
    pub pos: DVec3,
    /// Radians clockwise from north.
    pub heading: f64,
    /// `Anschmiegdist`; 30 m when the station gives none.
    pub anschmiegdist: Option<f32>,
    /// `side`, given to the vehicle's script when it arrives.
    pub side: i8,
}

/// The people at the stops and aboard, as the buses ask after them (§5.6, §5.7); part 6
/// answers.
pub trait Passengers {
    /// §5.6: somebody aboard `bus` (state 5), or somebody waiting for or walking to the
    /// station (states 1 to 3).
    fn wants_stop(&self, bus: ActorId, station: u32) -> bool;
    /// §5.7: somebody still getting off `bus` (state 5) or on it at the station (state 3).
    fn still_using(&self, bus: ActorId, station: u32) -> bool;
}

/// Nobody anywhere.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoPassengers;

impl Passengers for NoPassengers {
    fn wants_stop(&self, _bus: ActorId, _station: u32) -> bool {
        false
    }
    fn still_using(&self, _bus: ActorId, _station: u32) -> bool {
        false
    }
}

/// The `AI_*` variables a vehicle's script shares with the program (§5.7).
#[derive(Debug)]
pub struct ScriptVars<'a> {
    pub id: ActorId,
    /// `AI_Scheduled_AtStation`: 1 open the doors, −1 close them; the script stores 0 once
    /// they are shut.
    pub at_station: &'a mut i8,
    /// `AI_Engine`: −1 switch off, 1 switch on, 0 nothing asked.
    pub engine: i8,
    /// The variable `var_AI_station_side` names.
    pub station_side: i8,
    /// m/s.
    pub veloc: f32,
}

/// The vehicle's script (part 7 runs the real one).
pub trait VehicleScript {
    fn run(&mut self, vars: ScriptVars<'_>, dt: f32);
}

/// A script with no doors: it stores 0 as soon as it is asked to close them.
#[derive(Debug, Clone, Copy, Default)]
pub struct InstantDoors;

impl VehicleScript for InstantDoors {
    fn run(&mut self, vars: ScriptVars<'_>, _dt: f32) {
        if *vars.at_station < 0 {
            *vars.at_station = 0;
        }
    }
}

/// What a bus's tick reads besides the driving environment.
pub struct Ctx<'a, P: Passengers> {
    pub tt: &'a Timetable,
    pub stations: &'a [Station],
    pub pax: &'a P,
    pub today: Today,
    pub near: &'a NearTiles,
    /// The visible vehicles of the main and random lists (§5.4 step 5).
    pub bodies: &'a [MainBody],
}

/// A timetable vehicle: the road vehicle and its `AI_Scheduled_*` fields (§5.1).
#[derive(Debug, Clone, PartialEq)]
pub struct Bus {
    pub veh: Vehicle,
    pub info_valid: bool,
    pub line: usize,
    pub tour: usize,
    pub tour_entry: usize,
    pub trip: usize,
    pub profile: usize,
    pub amplifyer: bool,
    pub start_day: i32,
    /// `_NextBusstop`: one beyond the last when all are done.
    pub next_busstop: usize,
    pub prev_busstop: Option<usize>,
    pub next_busstop_dist: f32,
    pub next_busstop_dist_min: f32,
    pub next_busstop_rel_hdg: f32,
    /// Departure and arrival, seconds of the start day.
    pub next_busstop_time: f32,
    pub next_busstop_arr_time: f32,
    /// s until the scripts are told the next stop (0x616c63), and its name once they are due
    /// it, for the frame to take.
    pub busstop_display_timer: f32,
    pub busstop_display: Option<String>,
    /// `_PrevBusstopDist`, `_PrevBusstopDepTime` and `_Delay` (seconds behind).
    pub prev_busstop_dist: f32,
    pub prev_busstop_dep_time: f32,
    pub delay: i32,
    pub time_to_depart: f32,
    /// `_NextBusstopIndex`: the station, −1 when unknown.
    pub next_busstop_station: i32,
    pub next_busstop_id_code: u32,
    /// `_aussetzen_before_Tourentry`: the entry the player takes the tour over at (§5.9).
    pub aussetzen_before_tourentry: Option<usize>,
    pub aussetzen_betriebsfahrt: bool,
    pub new_terminus_set: bool,
    /// `AI_Scheduled_AtStation` (§5.7).
    pub at_station: i8,
    /// `track` and `stnlink` of its `TPathInfo`; the entry is `veh.track.entry`.
    pub track: Option<usize>,
    pub stnlink: Option<usize>,
    pub set_pos_on_near_tile: bool,
    /// `PrevVisible_logical`.
    pub prev_visible: bool,
    /// `pathfixed`.
    pub path_fixed: bool,
    /// `PAI_Timer`: the clock (s) when it stopped at the stop.
    pub pai_timer: f64,
    /// `AI_Engine`.
    pub engine: i8,
    pub station_side: i8,
    /// The destination and line it shows.
    pub terminus: String,
    pub linie: String,
    /// The depot destination of its vehicle file (§5.9).
    pub depot_terminus: String,
    /// Its registration number of a depot group (§5.3).
    pub number: Option<String>,
    /// `holds` (§5.6): the next stop is held to the timetable.
    pub holds: bool,
    /// The cars coupled behind it (§8.5).
    pub train: Option<Train>,
    /// A new path was given: the train has to be laid out from it (§8.6).
    pub lay_out: bool,
}

/// §5.6 `AI_SetNextBusstop`'s second search (0x615dcd..0x61600e): the first entry of the new
/// list whose path the body stands on by position, with its x, z and direction there: the
/// point that follows the path, `drehpunkt` ahead of its origin, as in `place`. Only the
/// first entry also counts from before its start, or from beyond its end when driven against.
pub fn entry_by_position(
    net: &Network,
    entries: &[PathId],
    pose: &Pose,
    drehpunkt: f32,
) -> Option<(usize, f32, f32, bool)> {
    let ahead = glam::DVec2::new(pose.heading.sin(), pose.heading.cos()) * drehpunkt as f64;
    let p = pose.pos.truncate() + ahead;
    entries.iter().enumerate().find_map(|(i, id)| {
        let seg = net.path(*id).filter(|_| net.tile_loaded(id.tile))?;
        let z = seg.project_free(p);
        if i > 0 && !(0.0..=seg.length).contains(&z) {
            return None;
        }
        let on = z.clamp(0.0, seg.length);
        let h = seg.heading(on);
        let reverse = super::path::wrap_pi(pose.heading - h).abs() > std::f64::consts::FRAC_PI_2;
        if (z < 0.0 && reverse) || (z > seg.length && !reverse) {
            return None;
        }
        let right = glam::DVec2::new(h.cos(), -h.sin());
        let x = (p - seg.point_at(on, 0.0).truncate()).dot(right) as f32;
        Some((i, x, z, reverse))
    })
}

/// §5.6 the lateral target at a stop, from the middle of the vehicle's path: the stop's
/// `x_path` is how far the stop's line lies to the kerb side of that middle (the files give
/// it without a sign), the body's middle stands `inward` short of it; on the other side
/// for left-hand traffic and for a path driven against.
pub fn stop_target(x_path: f32, inward: f32, mirrored: bool) -> f32 {
    let x = x_path.abs() - inward;
    if mirrored { -x } else { x }
}

/// Whether a body drives `path` against its direction when `next` comes after it (§5.4
/// step 4); on the last entry of a track, when `before` came before it (0x71e867).
pub fn driven_against(
    net: &Network,
    path: PathId,
    next: Option<PathId>,
    before: Option<PathId>,
) -> bool {
    let Some(seg) = net.path(path) else {
        return false;
    };
    match seg.reverse {
        0 => false,
        1 => true,
        _ => match (next, before) {
            (Some(n), _) => {
                seg.previous.iter().any(|l| l.path == n) && !seg.next.iter().any(|l| l.path == n)
            }
            (None, Some(b)) => seg.next.iter().any(|l| l.path == b),
            (None, None) => false,
        },
    }
}

impl Bus {
    /// §5.3 `MakeVehicle` for a `Scheduled` vehicle: `veh_type` 1, driving, without a path
    /// until `initialize`.
    pub fn new(
        id: ActorId,
        params: VehicleParams,
        net: &Network,
        line: usize,
        tour: usize,
        start_day: i32,
    ) -> Bus {
        let info = PathInfo::new(id, Driver::Timetable, PathId { tile: 0, path: 0 }, 0.0);
        let mut veh = Vehicle::new(info, params, net);
        veh.lost = Some(Lost::Unplaced);
        veh.visible = false;
        veh.track = Some(TrackList::default());
        Bus {
            veh,
            info_valid: false,
            line,
            tour,
            tour_entry: 0,
            trip: 0,
            profile: 0,
            amplifyer: false,
            start_day,
            next_busstop: 0,
            prev_busstop: None,
            next_busstop_dist: FAR,
            next_busstop_dist_min: FAR,
            next_busstop_rel_hdg: 0.0,
            next_busstop_time: 0.0,
            next_busstop_arr_time: 0.0,
            busstop_display_timer: 0.0,
            busstop_display: None,
            prev_busstop_dist: FAR,
            prev_busstop_dep_time: 0.0,
            delay: 0,
            time_to_depart: 0.0,
            next_busstop_station: -1,
            next_busstop_id_code: 0,
            aussetzen_before_tourentry: None,
            aussetzen_betriebsfahrt: false,
            new_terminus_set: false,
            at_station: -1,
            track: None,
            stnlink: None,
            set_pos_on_near_tile: false,
            prev_visible: false,
            path_fixed: true,
            pai_timer: 0.0,
            engine: 0,
            station_side: 0,
            terminus: String::new(),
            linie: String::new(),
            depot_terminus: String::new(),
            number: None,
            holds: false,
            train: None,
            lay_out: false,
        }
    }

    pub fn id(&self) -> ActorId {
        self.veh.info.id
    }

    pub fn has_path(&self) -> bool {
        self.veh.lost.is_none()
    }

    /// `trackEntry`.
    pub fn track_entry(&self) -> usize {
        self.veh.track.as_ref().map_or(0, |t| t.entry)
    }

    pub fn set_track_entry(&mut self, entry: usize) {
        if let Some(t) = &mut self.veh.track {
            t.entry = entry;
        }
    }

    fn set_track(
        &mut self,
        tt: &Timetable,
        track: Option<usize>,
        stnlink: Option<usize>,
        entry: usize,
    ) {
        self.track = track;
        self.stnlink = if track.is_some() { None } else { stnlink };
        self.veh.track = Some(TrackList {
            entries: tt.paths(self.track, self.stnlink),
            entry,
        });
        if let Some(t) = &mut self.train {
            t.retrack(&self.veh);
        }
    }

    /// `(date − StartDay) × 86400 + time`.
    pub fn rel_now(&self, today: &Today) -> f64 {
        (today.date - self.start_day) as f64 * DAY + today.time
    }

    fn stops<'a>(&self, tt: &'a Timetable) -> &'a [super::timetable::Busstop] {
        tt.trips.get(self.trip).map_or(&[], |t| &t.busstops)
    }

    fn smooth(&self, tt: &Timetable) -> bool {
        tt.entry(self.line, self.tour, self.tour_entry)
            .is_some_and(|e| e.smooth_trans)
    }

    fn last_entry_of_tour(&self, tt: &Timetable) -> bool {
        tt.tour(self.line, self.tour)
            .is_some_and(|t| self.tour_entry + 1 == t.entries.len())
    }

    /// §5.1 `AI_Scheduled_Info_Valid_Act` (0x6154d4): everything inside its arrays, the
    /// next stop and the track entry up to one beyond the last.
    pub fn info_valid_act(&mut self, tt: &Timetable) {
        let entry_ok = tt.entry(self.line, self.tour, self.tour_entry).is_some();
        let stops_ok = tt
            .trips
            .get(self.trip)
            .is_some_and(|t| self.next_busstop <= t.busstops.len());
        let track_ok = match self.track {
            Some(t) => tt
                .tracks
                .get(t)
                .is_some_and(|t| self.track_entry() <= t.entries.len()),
            None => true,
        };
        self.info_valid = entry_ok && stops_ok && track_ok;
    }

    /// §5.4 `Refresh_SetPosOnNearTile` (0x616c74): at the very beginning of a trip that
    /// does not continue smoothly from the one before.
    pub fn refresh_set_pos_on_near_tile(&mut self, tt: &Timetable) {
        let fresh = self.tour_entry == 0
            || !tt
                .entry(self.line, self.tour, self.tour_entry - 1)
                .is_some_and(|e| e.smooth_trans);
        self.set_pos_on_near_tile = self.track_entry() == 0 && self.next_busstop <= 1 && fresh;
    }

    /// §5.5 `AI_Scheduled_SetDepTime` (0x616bac): the next stop's times and station.
    pub fn set_dep_time(&mut self, tt: &Timetable) {
        let (l, t, e, s) = (self.line, self.tour, self.tour_entry, self.next_busstop);
        if let Some(dep) = tt.busstop_time(l, t, e, s, true) {
            self.next_busstop_time = dep;
        }
        if let Some(arr) = tt.busstop_time(l, t, e, s, false) {
            self.next_busstop_arr_time = arr;
        }
        // (0x616c11) the stop before the next one; the next stop's arrival at the first
        self.prev_busstop_dep_time = match s.checked_sub(1) {
            Some(p) => tt
                .busstop_time(l, t, e, p, true)
                .unwrap_or(self.prev_busstop_dep_time),
            None => self.next_busstop_arr_time,
        };
        let stop = self.stops(tt).get(s);
        self.next_busstop_station = stop.map_or(-1, |s| s.station);
        self.next_busstop_id_code = stop.map_or(0, |s| s.id_code);
        self.busstop_display_timer = BUSSTOP_DISPLAY;
    }

    fn show_trip(&mut self, tt: &Timetable, trip: usize) {
        if let Some(t) = tt.trips.get(trip) {
            self.terminus = t.target.clone();
            self.linie = t.linie.clone();
        }
    }

    /// §5.3 `AI_Scheduled_Initialize` (0x7e6f88): the vehicle starts in the middle of its
    /// tour, on the path where the timetable has it now.
    pub fn initialize<P: Passengers>(&mut self, net: &Network, ctx: &Ctx<'_, P>) {
        let tt = ctx.tt;
        let now = self.rel_now(&ctx.today);
        let (l, t) = (self.line, self.tour);
        self.tour_entry = tt.tour_entry_at(l, t, now).unwrap_or(0);
        let Some(entry) = tt.entry(l, t, self.tour_entry) else {
            self.info_valid = false;
            return;
        };
        self.trip = entry.trip;
        self.profile = entry.profile;
        self.reverse_for_trip(tt);
        let track = tt.trips.get(self.trip).and_then(|t| t.track);
        match track {
            Some(_) => {
                let e = tt.track_entry_at(l, t, self.tour_entry, now).unwrap_or(0);
                self.set_track(tt, track, None, e);
                let stops = self.stops(tt);
                self.next_busstop = stops
                    .iter()
                    .position(|s| s.trackentry >= e)
                    .unwrap_or(stops.len());
            }
            None => {
                let place = tt.stn_link_entry_at(l, t, self.tour_entry, now);
                let (next, link, e) =
                    place.map_or((0, None, 0), |p| (p.next_busstop, p.stnlink, p.entry));
                self.set_track(tt, None, link, e);
                self.next_busstop = next;
            }
        }
        self.prev_busstop = None;
        self.at_station = -1;
        self.next_busstop_dist = FAR;
        self.next_busstop_dist_min = FAR;
        self.set_dep_time(tt);
        self.set_new_path(net, ctx);
        self.show_trip(tt, self.trip);
        self.info_valid_act(tt);
        self.refresh_set_pos_on_near_tile(tt);
    }

    /// The clock was set (0x7e71de..0x7e725e, 0x7e7362..0x7e73ba): a road vehicle whose place
    /// in the timetable is the same as before, or that stands at the last stop of a trip
    /// whose next one is due, stays where it is. False when it has to be placed anew.
    pub fn stays_in_place(&mut self, tt: &Timetable, today: &Today) -> bool {
        if !self.info_valid || self.veh.params.vehtype == TYP_RAIL {
            return false;
        }
        let now = self.rel_now(today);
        let (l, t) = (self.line, self.tour);
        let Some(tour_entry) = tt.tour_entry_at(l, t, now) else {
            return false;
        };
        let Some(entry) = tt.entry(l, t, tour_entry) else {
            return false;
        };
        let same_entry = tour_entry == self.tour_entry;
        if let Some(track) = tt.trips.get(entry.trip).and_then(|t| t.track) {
            let e = tt.track_entry_at(l, t, tour_entry, now).unwrap_or(0);
            return same_entry && self.track == Some(track) && e == self.track_entry();
        }
        let Some(place) = tt.stn_link_entry_at(l, t, tour_entry, now) else {
            return false;
        };
        let same = same_entry && place.stnlink == self.stnlink && place.entry == self.track_entry();
        let at_end = self.at_station == 1 && self.next_busstop + 1 == self.stops(tt).len();
        let goes_on = at_end
            && tour_entry == self.tour_entry + 1
            && place.next_busstop == 0
            && place.stnlink.is_some();
        if goes_on {
            self.tour_entry = tour_entry;
            self.trip = entry.trip;
            self.profile = entry.profile;
            self.set_track(tt, None, place.stnlink, place.entry);
            self.show_trip(tt, self.trip);
        }
        if same || goes_on {
            self.next_busstop = place.next_busstop;
        }
        same || goes_on
    }

    /// §5.4 `SetNewPath` for `veh_type` 1 (0x71e1e6..0x71e4cb, 0x71e6dd..0x71ee61): the
    /// start of the path of the present track entry; not on a near tile unless
    /// `SetPosOnNearTile` or visible the frame before; clear of the visible vehicles. True
    /// when the vehicle has a path again.
    pub fn set_new_path<P: Passengers>(&mut self, net: &Network, ctx: &Ctx<'_, P>) -> bool {
        if self
            .stnlink
            .is_some_and(|l| !ctx.tt.stn_links.get(l).is_some_and(|l| l.visible))
        {
            return false;
        }
        let Some(list) = &self.veh.track else {
            return false;
        };
        let Some(&path) = list.entries.get(list.entry) else {
            return false;
        };
        let next = list.next();
        if ctx.near.is_near(path.tile) && !self.set_pos_on_near_tile && !self.prev_visible {
            return false;
        }
        let on_near = std::mem::take(&mut self.set_pos_on_near_tile);
        let Some(seg) = net.path(path).filter(|_| net.tile_loaded(path.tile)) else {
            return false;
        };
        let before = list
            .entry
            .checked_sub(1)
            .and_then(|e| list.entries.get(e).copied());
        let against = driven_against(net, path, next, before);
        let old = (self.veh.info.clone(), self.veh.lost);
        let v = &mut self.veh;
        v.info.path = path;
        v.info.path_pos.x = seg.offset_x;
        v.info.path_pos.z = if against { seg.length } else { 0.0 };
        v.info.reverse = against;
        v.info.veloc = 0.0;
        v.info.hdg = 0.0;
        v.lost = None;
        v.place(net);
        let at = v.info.pose.pos;
        let blocked = !on_near
            && ctx.bodies.iter().any(|b| {
                b.info.id != v.info.id
                    && b.visible
                    && (b.info.pose.pos.distance(at) as f32) < b.info.radius + 2.0 * v.info.radius
            });
        if blocked {
            (v.info, v.lost) = old;
            return false;
        }
        v.tacho = 0.0;
        v.soll.v = 0.0;
        v.steering = Default::default();
        v.wagenwinkel = 0.0;
        v.set_soll = SET_SOLL;
        self.lay_out = true;
        log::debug!(
            "omsi bus {} set on {:?} entry {} of {} against {against} next {next:?} before {before:?} near {on_near}",
            self.veh.info.id.0,
            path,
            self.veh.track.as_ref().map_or(0, |t| t.entry),
            self.veh.track.as_ref().map_or(0, |t| t.entries.len()),
        );
        true
    }

    /// §8.7 (0x61673e, 0x7e716a): a trip with the other `trainrev` turns the train round.
    fn reverse_for_trip(&mut self, tt: &Timetable) {
        let rev = tt.trips.get(self.trip).is_some_and(|t| t.trainrev);
        let Some(train) = self.train.as_mut().filter(|t| t.reversed != rev) else {
            return;
        };
        train.reverse(&mut self.veh);
        self.next_busstop_dist = FAR;
        self.next_busstop_dist_min = FAR;
    }

    /// §8.6: lays the train out from a new path, moves the cars behind and places the
    /// bodies on their bogies.
    fn train_step<D: Densities, P: Passengers>(&mut self, env: &mut Env<'_, D>, ctx: &Ctx<'_, P>) {
        let Some(train) = &mut self.train else {
            self.lay_out = false;
            return;
        };
        if std::mem::take(&mut self.lay_out) && self.veh.lost.is_none() {
            train.lay_out(env.net, &*env.dens, env.rng, &mut self.veh);
        }
        let drawn = self.veh.visible;
        let tile = |p: PathId| TileState {
            near: ctx.near.is_near(p.tile),
            drawn,
        };
        train.step(env, &mut self.veh, &tile);
    }

    /// §8.4 (0x7151de..0x71528d): while the next stop is still to come and it is not about
    /// to leave it, a train asks for no signal route beyond the stop's track entry.
    fn hold_routes(&mut self, tt: &Timetable) {
        let stop = self.stops(tt).get(self.next_busstop);
        self.veh.hold_routes_after = stop
            .filter(|_| self.info_valid && self.time_to_depart >= 1.0)
            .map(|s| s.trackentry);
    }

    /// §8.6 (callback 0x71dafc): two timetable vehicles on one path heading for the same
    /// stop keep 18 m apart in the order of their departures. Called for the vehicle that
    /// was just given a path; true when `other` was moved.
    pub fn keep_stop_order(&mut self, other: &mut Bus) -> bool {
        let (me, it) = (&mut self.veh.info, &mut other.veh.info);
        if other.veh.lost.is_some()
            || !other.path_fixed
            || it.veh_type != Driver::Timetable
            || it.path != me.path
            || other.next_busstop_id_code != self.next_busstop_id_code
        {
            return false;
        }
        let ahead = other.next_busstop_time < self.next_busstop_time;
        let s = if me.reverse { -1.0 } else { 1.0 };
        let behind_by = s * (it.path_pos.z - me.path_pos.z);
        if ahead {
            if behind_by < STOP_ORDER_NEAR {
                me.path_pos.z = it.path_pos.z - s * STOP_ORDER_GAP;
            }
            return false;
        }
        if behind_by > -STOP_ORDER_NEAR {
            it.path_pos.z = me.path_pos.z - s * STOP_ORDER_GAP;
            other.lay_out = true;
            return true;
        }
        false
    }

    /// §5.5 `StationsSearchBus` (callback 0x61f64c): the straight distance to the next
    /// stop's station and the stop's heading less the vehicle's.
    pub fn search_station(&mut self, stations: &[Station]) {
        let station = usize::try_from(self.next_busstop_station)
            .ok()
            .and_then(|i| stations.get(i));
        let (Some(s), true) = (station, self.has_path()) else {
            return;
        };
        self.next_busstop_dist = s.pos.distance(self.veh.info.pose.pos) as f32;
        self.next_busstop_rel_hdg =
            super::path::wrap_pi(s.heading - self.veh.info.pose.heading) as f32;
    }

    /// `_PrevBusstopDist` (0x61f9d8) and `_Delay` (0x7d7500): for scripts and displays alone.
    fn tell_delay<P: Passengers>(&mut self, ctx: &Ctx<'_, P>) {
        self.prev_busstop_dist = FAR;
        let prev = self
            .prev_busstop
            .and_then(|i| self.stops(ctx.tt).get(i))
            .and_then(|s| usize::try_from(s.station).ok())
            .and_then(|i| ctx.stations.get(i));
        if let Some(s) = prev {
            self.prev_busstop_dist = s.pos.distance(self.veh.info.pose.pos) as f32;
        }
        if !self.info_valid {
            return;
        }
        let now = self.rel_now(&ctx.today);
        let (arr, dep) = (self.next_busstop_arr_time, self.prev_busstop_dep_time);
        if let Some(d) = delay(
            now,
            arr,
            dep,
            self.next_busstop_dist,
            self.prev_busstop_dist,
        ) {
            self.delay = d;
        }
    }

    /// §5.7 `AI_SetNextBusstop` (0x615b80): the stop is done.
    pub fn set_next_busstop(&mut self, net: &mut Network, tt: &Timetable) {
        let done = self.next_busstop;
        if self.stopping(tt) != 2 {
            self.prev_busstop = Some(done);
        }
        self.next_busstop += 1;
        self.set_dep_time(tt);
        self.next_busstop_dist = FAR;
        self.next_busstop_dist_min = FAR;
        self.veh.approach_x = None;
        if self.track.is_some() {
            return;
        }
        let link = tt
            .trips
            .get(self.trip)
            .and_then(|t| t.stn_links.get(done))
            .and_then(|l| l.first().copied());
        if link.is_none() {
            return;
        }
        let entries = tt.paths(None, link);
        let at = entries.iter().rposition(|p| *p == self.veh.info.path);
        self.set_track(tt, None, link, at.unwrap_or(0));
        if at.is_none() && self.has_path() {
            let pose = Pose {
                pos: self.veh.pose.pos,
                heading: self.veh.pose.heading,
            };
            match entry_by_position(net, &entries, &pose, self.veh.params.drehpunkt) {
                Some((entry, x, z, reverse)) => {
                    net.release(self.veh.info.id);
                    let v = &mut self.veh;
                    v.info.path = entries[entry];
                    v.info.path_pos.x = x;
                    v.info.path_pos.z = z;
                    v.info.reverse = reverse;
                    self.set_track_entry(entry);
                }
                None => self.veh.lose(net, Lost::EndOfNetwork),
            }
        }
    }

    /// `stopping` of the next stop in the profile; 2 (never) when there is none.
    pub fn stopping(&self, tt: &Timetable) -> u8 {
        tt.trips
            .get(self.trip)
            .and_then(|t| t.profiles.get(self.profile))
            .and_then(|p| p.stop_times.get(self.next_busstop))
            .map_or(2, |s| s.stopping)
    }

    fn at_last_stop(&self, tt: &Timetable) -> bool {
        self.next_busstop + 1 == self.stops(tt).len()
    }

    /// §5.6 the preamble of `CalculatePAI` (0x7d9826..0x7d9a39).
    pub(super) fn preamble<P: Passengers>(&mut self, ctx: &Ctx<'_, P>) {
        let tt = ctx.tt;
        self.time_to_depart = (self.next_busstop_time as f64 - self.rel_now(&ctx.today)) as f32;
        let stop_path = self.stops(tt).get(self.next_busstop).and_then(|s| s.path);
        self.veh.info.no_scheduled_spurwechsel = stop_path == Some(self.veh.info.path);
        if self
            .aussetzen_before_tourentry
            .is_some_and(|e| self.tour_entry >= e)
        {
            self.aussetzen_betriebsfahrt = true;
            self.terminus = self.depot_terminus.clone();
            self.linie.clear();
        }
        self.holds = self.info_valid
            && !self.aussetzen_betriebsfahrt
            && (!self.veh.visible
                || (self.at_last_stop(tt) && self.smooth(tt))
                || self.stopping(tt) >= 3);
    }

    /// §5.6 `mustStop` (0x7da7ac..0x7daca5).
    pub fn must_stop<P: Passengers>(&self, ctx: &Ctx<'_, P>, d: f32) -> bool {
        let stopping = self.stopping(ctx.tt);
        if stopping == 2 {
            return false;
        }
        let n = self.stops(ctx.tt).len();
        self.next_busstop_dist_min > DECIDE_DIST.max(d)
            || matches!(stopping, 1 | 4)
            || (self.holds && self.time_to_depart > EARLY_HELD)
            || (stopping >= 3 && self.time_to_depart > EARLY_TIMED)
            || self.next_busstop == 0
            || self.next_busstop + 1 == n
            || ctx.pax.wants_stop(self.id(), self.next_busstop_id_code)
    }

    /// §5.6 the stop block of the driving mode (0x7da64b..0x7db2c6), after the look ahead.
    fn stop_block<P: Passengers>(&mut self, net: &mut Network, now: f64, ctx: &Ctx<'_, P>) {
        let tt = ctx.tt;
        self.veh.approach_x = None;
        let Some(stop) = self.stops(tt).get(self.next_busstop).cloned() else {
            return;
        };
        let rail = self.veh.params.vehtype == TYP_RAIL;
        self.next_busstop_dist += self.veh.params.ai_brake_stoppointoffset;
        let aligned = self.next_busstop_rel_hdg.abs() < 1.57;
        if aligned {
            self.next_busstop_dist_min = self.next_busstop_dist_min.min(self.next_busstop_dist);
        }
        let station = usize::try_from(stop.station)
            .ok()
            .and_then(|i| ctx.stations.get(i));
        let d = station
            .and_then(|s| s.anschmiegdist)
            .unwrap_or(DEFAULT_ANSCHMIEGDIST);
        if !self.must_stop(ctx, d) {
            let at_end = match self.stnlink.and_then(|l| tt.stn_links.get(l)) {
                Some(l) => {
                    let end = l
                        .busstop_end_trackentry
                        .unwrap_or(l.entries.len().saturating_sub(1));
                    self.track_entry() == end || self.track_entry() + 1 == l.entries.len()
                }
                None => self.track.is_some(),
            };
            if at_end {
                self.set_next_busstop(net, tt);
                self.leave_service_at_stop();
            }
            return;
        }
        let dist = self.next_busstop_dist_min;
        let v = &mut self.veh;
        let mut cap = 3.6 * (v.soll.ai_stdbrems * dist.max(0.0)).sqrt();
        if rail {
            cap = cap.max(1.0);
        }
        v.soll.v = v.soll.v.min(cap);
        let mut lateral_ok = true;
        if dist < d && aligned {
            if !rail {
                let inward = v.params.stop_inset - 0.3;
                let mirrored = net.lht != v.info.reverse;
                let lane = net.path(v.info.path).map_or(0.0, |s| s.offset_x);
                let x = lane + stop_target(stop.x_path, inward, mirrored);
                v.approach_x = Some(x);
                v.info.blinker = 3;
                lateral_ok = (v.info.path_pos.x - x).abs() < ARRIVED_LATERAL;
            } else {
                v.approach_x = Some(v.info.path_pos.x);
            }
        }
        let arrived = dist < ARRIVED_DIST
            || (dist < ARRIVED_BEHIND * d && lateral_ok && v.freedist <= 5.0 && v.stop);
        if arrived {
            v.mode = PaiMode::Standing;
            v.soll.v = 0.0;
            self.pai_timer = now;
            self.at_station = 1;
            self.station_side = station.map_or(0, |s| s.side);
        }
    }

    /// §5.9 (0x7dacc8, 0x7da261): a vehicle marked to leave service becomes random traffic
    /// at its next stop, passed or left.
    fn leave_service_at_stop(&mut self) {
        if self.aussetzen_betriebsfahrt {
            self.veh.info.veh_type = Driver::Random;
            self.veh.info.spurwechsel_auto = true;
        }
    }

    /// §5.7 standing at a stop (0x7d9abb..0x7da268), after the look ahead.
    fn standing<P: Passengers>(&mut self, net: &mut Network, now: f64, ctx: &Ctx<'_, P>) {
        let tt = ctx.tt;
        let rail = self.veh.params.vehtype == TYP_RAIL;
        if !rail {
            self.veh.info.blinker = if net.lht { 2 } else { 3 };
        }
        // (0x7d9b10: never on station links)
        let at_last_entry = self.track.is_some()
            && self
                .veh
                .track
                .as_ref()
                .is_some_and(|t| t.entry + 1 == t.entries.len());
        let smooth_next = at_last_entry && self.smooth(tt) && !self.last_entry_of_tour(tt);
        let next_trip = tt
            .entry(self.line, self.tour, self.tour_entry + 1)
            .map(|e| e.trip);
        let this_rev = tt.trips.get(self.trip).is_some_and(|t| t.trainrev);
        let will_reverse = smooth_next
            && rail
            && next_trip
                .and_then(|t| tt.trips.get(t))
                .is_some_and(|t| t.trainrev != this_rev);
        let ttd = self.time_to_depart;
        let stood = now - self.pai_timer;
        if self.holds && stood > ENGINE_OFF_AFTER && (will_reverse || ttd > ENGINE_OFF_AHEAD) {
            self.engine = -1;
        }
        let before = if rail {
            ENGINE_ON_BEFORE_RAIL
        } else {
            ENGINE_ON_BEFORE
        };
        if ttd <= before && !will_reverse {
            self.engine = 1;
            if let (true, false, Some(t)) = (smooth_next, self.new_terminus_set, next_trip) {
                self.show_trip(tt, t);
                self.new_terminus_set = true;
            }
        }
        let closed_signal = rail && self.veh.kolltype == 2 && self.veh.freedist <= 200.0;
        let time_up = !(self.holds && ttd >= 0.0) && stood > MIN_WAIT && !closed_signal;
        let move_up =
            !rail && self.veh.freedist > 5.0 && self.next_busstop_dist_min >= ARRIVED_DIST;
        if self.at_station > 0
            && (time_up || move_up)
            && !(self.veh.visible && ctx.pax.still_using(self.id(), self.next_busstop_id_code))
        {
            self.at_station = -1;
        }
        if self.at_station == 0 {
            self.veh.mode = PaiMode::Driving;
            if time_up {
                self.set_next_busstop(net, tt);
                self.new_terminus_set = false;
            }
            self.leave_service_at_stop();
        }
    }

    /// `CalculatePAI` (0x7d9398) of a timetable vehicle: the driving tick of part 3 with
    /// the stop logic between its look ahead and its pedals.
    pub fn calculate_pai<D: Densities, P: Passengers>(
        &mut self,
        env: &mut Env<'_, D>,
        actors: &(impl Actors + ?Sized),
        ctx: &Ctx<'_, P>,
    ) {
        let scheduled = self.veh.info.veh_type == Driver::Timetable;
        if scheduled {
            self.preamble(ctx);
        }
        self.hold_routes(ctx.tt);
        let Some(last_soll_x) = self.veh.pai_look(env, actors) else {
            return;
        };
        // (0x7db53b)
        if self.veh.mode == PaiMode::Driving {
            self.engine = 1;
        }
        if scheduled && self.info_valid {
            match self.veh.mode {
                PaiMode::Standing => self.standing(env.net, env.now, ctx),
                PaiMode::Driving => self.stop_block(env.net, env.now, ctx),
                PaiMode::Off => {}
            }
        }
        if self.has_path() {
            self.veh.pai_act(env, last_soll_x);
        }
    }

    /// §5.5 step 1 (0x61608c..0x616248): off the map the vehicle advances by the clock.
    fn advance_by_clock(&mut self, tt: &Timetable, now: f64) {
        let (l, t, e) = (self.line, self.tour, self.tour_entry);
        if self.track.is_some() {
            if let Some(at) = tt.track_entry_at(l, t, e, now) {
                self.set_track_entry(self.track_entry().max(at));
            }
            let entry = self.track_entry();
            let stops = self.stops(tt);
            let next = stops
                .iter()
                .position(|s| s.trackentry >= entry)
                .unwrap_or(stops.len());
            if next > self.next_busstop {
                self.next_busstop = next;
                self.set_dep_time(tt);
            }
        } else if let Some(p) = tt.stn_link_entry_at(l, t, e, now) {
            self.set_track(tt, None, p.stnlink, p.entry);
            if p.next_busstop != self.next_busstop {
                self.next_busstop = p.next_busstop;
                self.set_dep_time(tt);
            }
        }
    }

    /// §5.5 step 3 (0x61629b..0x616604): whether the tour entry changes now, and to which.
    fn next_tour_entry(&self, tt: &Timetable, now: f64) -> Option<usize> {
        let tour = tt.tour(self.line, self.tour)?;
        let n_stops = self.stops(tt).len();
        let entry = self.track_entry();
        let next = if self.tour_entry + 1 >= tour.entries.len() {
            0
        } else {
            self.tour_entry + 1
        };
        let e = tour.entries.get(next)?;
        let began = now >= e.start_time as f64;
        match self.track {
            Some(t) => {
                let n = tt.tracks.get(t)?.entries.len();
                let at_last = entry + 1 == n;
                let done = self.next_busstop >= n_stops;
                if at_last && self.has_path() {
                    return (done && self.smooth(tt)).then_some(next);
                }
                ((at_last || entry >= n) && began && now <= e.end_time as f64).then_some(next)
            }
            None => {
                let ok = (!self.has_path() || self.smooth(tt))
                    && self.next_busstop + 1 >= n_stops
                    && began;
                ok.then_some(next)
            }
        }
    }

    /// §5.5 `TVehicleInst.CalculatePath` (0x616058), after the move.
    pub fn calculate_path_scheduled(&mut self, net: &mut Network, tt: &Timetable, today: &Today) {
        if self.veh.info.veh_type != Driver::Timetable || !self.info_valid {
            return;
        }
        let now = self.rel_now(today);
        if !self.has_path() {
            self.advance_by_clock(tt, now);
        }
        if let Some(next) = self.next_tour_entry(tt, now) {
            let entry = tt
                .entry(self.line, self.tour, next)
                .copied()
                .unwrap_or_default();
            let Some(trip) = tt.trips.get(entry.trip) else {
                return;
            };
            self.next_busstop = 0;
            self.prev_busstop = None;
            self.tour_entry = next;
            self.trip = entry.trip;
            self.profile = entry.profile;
            self.reverse_for_trip(tt);
            let link = trip.stn_links.first().and_then(|l| l.first().copied());
            self.set_track(tt, trip.track, link, 0);
            if !self.aussetzen_betriebsfahrt {
                self.show_trip(tt, self.trip);
            }
            self.new_terminus_set = false;
            self.info_valid_act(tt);
            self.set_dep_time(tt);
            self.refresh_set_pos_on_near_tile(tt);
            return;
        }
        if self.track.is_some() {
            let beyond = self
                .stops(tt)
                .get(self.next_busstop)
                .is_some_and(|s| self.track_entry() > s.trackentry);
            if beyond {
                self.set_next_busstop(net, tt);
            }
        }
    }

    /// One frame of the vehicle: `TRoadVehicleInst.CalculatePath` (0x7df1f8) with what it
    /// calls, in its order.
    pub fn tick<D: Densities, P: Passengers>(
        &mut self,
        env: &mut Env<'_, D>,
        actors: &(impl Actors + ?Sized),
        ctx: &Ctx<'_, P>,
    ) {
        self.search_station(ctx.stations);
        // (0x616256..0x616296, `AI_SetBusstopDisplay` 0x616a48)
        if display_due(&mut self.busstop_display_timer, env.dt) {
            let stop = self.stops(ctx.tt).get(self.next_busstop);
            let known = self.next_busstop_station >= 0;
            self.busstop_display = Some(
                stop.filter(|_| known)
                    .map_or(String::new(), |s| s.name.clone()),
            );
        }
        self.tell_delay(ctx);
        self.calculate_pai(env, actors, ctx);
        let scheduled = self.veh.info.veh_type == Driver::Timetable;
        if !self.has_path() && scheduled {
            self.set_new_path(env.net, ctx);
        }
        self.veh.calculate_path(env);
        self.train_step(env, ctx);
        if !scheduled && self.has_path() && !ctx.near.is_near(self.veh.info.path.tile) {
            self.veh.lose(env.net, Lost::OffNearTiles);
        }
        self.calculate_path_scheduled(env.net, ctx.tt, &ctx.today);
    }

    /// Its bodies on the network: the vehicle and the cars coupled behind it.
    pub fn bodies(&self) -> impl Iterator<Item = MainBody> + '_ {
        let visible = self.veh.visible;
        std::iter::once(&self.veh.info)
            .chain(self.train.iter().flat_map(Train::infos))
            .map(move |info| MainBody {
                info: info.clone(),
                visible,
            })
    }

    /// The variables the vehicle's script sees this frame.
    pub fn script_vars(&mut self) -> ScriptVars<'_> {
        ScriptVars {
            id: self.veh.info.id,
            engine: self.engine,
            station_side: self.station_side,
            veloc: self.veh.info.veloc,
            at_station: &mut self.at_station,
        }
    }
}

/// s from a new next stop to its name reaching the scripts (0x616c63).
const BUSSTOP_DISPLAY: f32 = 10.0;

/// The stop display's timer run by one frame (0x616256): due in the frame it runs out.
fn display_due(timer: &mut f32, dt: f32) -> bool {
    if *timer <= 0.0 {
        return false;
    }
    *timer -= dt;
    *timer <= 0.0
}

#[cfg(test)]
mod display_tests {
    use super::display_due;

    #[test]
    fn the_stop_is_shown_once_when_its_ten_seconds_are_over() {
        let mut t = 0.25;
        assert!(!display_due(&mut t, 0.1));
        assert!(!display_due(&mut t, 0.1));
        assert!(display_due(&mut t, 0.1));
        assert!(!display_due(&mut t, 0.1));
    }
}

/// The seconds a bus is behind (0x7d7500..0x7d765c): the clock less the time due where it
/// is, between the previous stop's departure and the next stop's arrival by its distances to
/// both. Nothing when the distances are not numbers or add up to nothing.
pub fn delay(now: f64, arr_next: f32, dep_prev: f32, to_next: f32, to_prev: f32) -> Option<i32> {
    let sum = to_next + to_prev;
    if sum == 0.0 || !to_next.is_finite() || !to_prev.is_finite() {
        return None;
    }
    let due = (arr_next * to_prev + dep_prev * to_next) / sum;
    Some(now.trunc() as i32 - due.trunc() as i32)
}

#[cfg(test)]
mod delay_tests {
    use super::delay;

    #[test]
    fn a_bus_half_way_is_due_half_way_between_the_two_times() {
        assert_eq!(delay(100.0, 200.0, 0.0, 50.0, 50.0), Some(0));
        assert_eq!(delay(160.9, 200.0, 0.0, 50.0, 50.0), Some(60));
        assert_eq!(delay(100.0, 200.0, 0.0, 150.0, 50.0), Some(50));
        assert_eq!(delay(10.0, 200.0, 100.0, 0.0, 0.0), None);
        assert_eq!(delay(10.0, 200.0, 100.0, f32::NAN, 5.0), None);
    }
}
