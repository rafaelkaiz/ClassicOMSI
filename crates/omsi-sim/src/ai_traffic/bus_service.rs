//! Timetable buses as traffic. A timetable bus is one of the town's AI cars (`AiCar`,
//! created by the same `Traffic::create_car` as every other car, driven by the same
//! following, lights, junctions, lane changes and passing) that carries a `BusService`:
//! the stops of its trip, the pull into the bay, the doors at each stop, the wait for the
//! departure time, the blinker and the pull back out, the end of the trip, and the people
//! aboard. Nothing of the player's bus is involved: no driver inputs, no throttle and brake
//! for the script to turn into motion - the car moves, the script only animates it.

use std::collections::VecDeque;

/// Script callbacks describe the whole trip, including stations on unloaded tiles.
/// The service's geometric queue only describes the part the bus can drive now.
pub struct AiTimetable {
    pub line: String,
    pub terminus: String,
    pub stops: Vec<(i64, String, f32, f32)>,
}

impl AiTimetable {
    pub fn install(&self, host: &mut crate::VehicleHost, next: Option<&Stop>) {
        host.schedule_active = 1.0;
        host.tt_line = self.line.clone();
        host.tt_stops = self.stops.iter().map(|s| (s.1.clone(), s.2, s.3)).collect();
        host.tt_stop_ids = self.stops.iter().map(|s| s.0).collect();
        host.tt_terminus_index = host
            .hof
            .as_ref()
            .and_then(|hof| {
                hof.termini
                    .iter()
                    .position(|t| t.texture_id == self.terminus)
            })
            .map_or(-1, |i| i as i32);
        host.tt_busstop_index = timetable_stop_index(host, next).unwrap_or(0) as i32;
        host.tt_delay = 0.0;
    }
}

fn timetable_stop_index(host: &crate::VehicleHost, next: Option<&Stop>) -> Option<usize> {
    let stop = next?;
    // A circular trip may visit the same object twice. Its departure time identifies
    // the visit, rather than a lookup by object id alone. f32 times lose subsecond
    // precision on later days, so compare after casting to the callback's type.
    host.tt_stop_ids
        .iter()
        .zip(&host.tt_stops)
        .position(|(id, data)| *id == stop.id && data.2 == stop.depart as f32)
}

/// One stop of the trip, on the car's route.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stop {
    /// Index into the car's route of the lane the stop is on.
    pub ri: usize,
    /// Where the front of the bus comes to rest, along that lane (m).
    pub s: f32,
    /// How far right of the lane's middle the stop's bay lies (m).
    pub bay: f32,
    /// Timetable departure (seconds of the day).
    pub depart: f64,
    /// The stop's map object (its `[busstop]` strings weigh who gets off there).
    pub id: i64,
    /// The side the platform lies on (see `tiles::stop_side`): 0 = right, 1 = the other,
    /// 2 = both. A bus whose doors are on both sides opens only these (it reads the value
    /// as `AI_Scheduled_AtStation_Side`).
    pub side: f32,
}

impl Stop {
    #[allow(clippy::type_complexity)]
    pub fn from_tuple(t: (usize, f32, f32, f64, i64, f32)) -> Stop {
        Stop {
            ri: t.0,
            s: t.1,
            bay: t.2,
            depart: t.3,
            id: t.4,
            side: t.5,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// On the way to the next stop (or with none left, to the end of the route).
    Running,
    /// At the stop with the doors open: people get off and on.
    Boarding,
    /// At the stop with the doors shut, waiting for the departure time (a layover at the
    /// first stop, or a bus that is early).
    Waiting,
    /// The doors close and the stop brake comes off, the blinker goes on: about to pull out.
    Closing,
    /// At the end of the trip: it stands until the timetable hands it the tour's next trip
    /// or lets it go.
    TripDone,
}

/// Something went wrong at a stop that the bus could not mend by itself (it is kept for the
/// diagnostics; the bus goes on as best it can).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServiceFault {
    /// The doors are open and the script never says they are shut: the bus stands.
    DoorsOpenUnanswered,
    /// The script never said the doors are shut, and nobody knows whether they are: the
    /// bus left after `CLOSE_MAX`.
    DoorsUnanswered,
}

#[derive(Debug, Clone)]
pub struct BusService {
    pub stops: VecDeque<Stop>,
    pub phase: Phase,
    /// Seconds in the current phase.
    pub phase_t: f32,
    /// Seconds of boarding left (the people at the doors hold it open: `hold`).
    pub boarding: f32,
    /// Seconds the people at the doors have held it past its departure at this stop: after
    /// `HOLD_MAX` they hold it no longer (see `hold`).
    pub held_over: f32,
    /// When it may leave the stop (seconds of the day).
    pub leave_at: f64,
    /// When it came to the stop it stands at (seconds of the day).
    pub arrived_at: f64,
    /// The doors have been open at this stop already (a layover bus opens them only for
    /// the last minute before its departure).
    pub boarded: bool,
    /// Seconds behind (positive) or ahead of the timetable, as of the last stop.
    pub delay: f64,
    /// Put out before its departure: it waits for it at its first stop.
    pub layover: bool,
    /// Put on the road at its first stop for its layover (not driven there by its tour): it
    /// stands it out with its doors shut and opens them for the last minute. A tour's bus
    /// that comes to the first stop of its next trip waits there with its doors open, as
    /// Omsi.exe's buses do (#2433).
    pub put_out: bool,
    /// The timetable still carries the route on as tiles bring their lanes: at the end of
    /// what it has, it waits for more.
    pub route_open: bool,
    /// The terminus of its trip, the name the waiting people read off it (Omsi.exe's bus
    /// +0x7bc) to see whether it goes their way.
    pub terminus: String,
    /// How far the front stop was last frame (m; infinite when not measured yet).
    near_d: f32,
    /// Whether it serves the front stop, once that is settled (`SKIP_DECIDE`).
    serve: Option<bool>,
    /// The trip's last station: always served.
    pub last_stop: Option<i64>,
    /// Stops the timetable has it serve in any case, and those it serves when it would be
    /// more than `EARLY_STOP_SHORT` early (`schedule::TripTimes::kinds`).
    pub always: Vec<i64>,
    pub serve_early: Vec<i64>,
    /// It serves (or served) its front stop from behind the bus holding the berth: it holds
    /// no berth, and on a layover it moves up once the berth is free (`move_up`).
    pub behind: bool,
    /// Moving up onto the berth from behind, doors shut.
    moving_up: bool,
    /// The doors closing to pull up onto the berth from behind (`Phase::Closing`).
    pulling_up: bool,
    /// Pulled up from behind: the doors open again as soon as it stands at the berth.
    reboard: bool,
    /// Seconds it has been at rest on its way to the front stop (`DOCK_SPEED`).
    rest_t: f32,
    /// The stops it could not serve (overshot, or could not get to): their ids in order.
    pub missed: Vec<i64>,
    pub fault: Option<ServiceFault>,
}

/// `AI_Engine` at a stop (`BusService::engine_running`): off this long after arriving when
/// the departure is more than `ENGINE_OFF_WAIT` away, on again `ENGINE_ON_BEFORE` before it.
const ENGINE_OFF_AFTER: f64 = 6.0;
const ENGINE_OFF_WAIT: f64 = 60.0;
const ENGINE_ON_BEFORE: f64 = 20.0;

/// The longest the people at the doors hold a bus past its departure (s). Omsi.exe's AI
/// buses do not stand at a stop for ever either.
const HOLD_MAX: f32 = 60.0;

/// A bus whose script never says its doors are shut and whose doors stand open leaves after
/// this long all the same (s): it stood at the stop for good, the traffic of the whole street
/// behind it (a São Paulo two-sided door script, #1801, #1921).
const DOORS_GIVE_UP: f32 = 45.0;

impl BusService {
    pub fn new(stops: Vec<Stop>) -> BusService {
        BusService {
            stops: stops.into(),
            phase: Phase::Running,
            phase_t: 0.0,
            boarding: 0.0,
            held_over: 0.0,
            leave_at: 0.0,
            arrived_at: 0.0,
            boarded: false,
            delay: 0.0,
            layover: false,
            route_open: false,
            terminus: String::new(),
            near_d: f32::INFINITY,
            serve: None,
            last_stop: None,
            always: Vec::new(),
            serve_early: Vec::new(),
            behind: false,
            put_out: false,
            moving_up: false,
            pulling_up: false,
            reboard: false,
            rest_t: 0.0,
            missed: Vec::new(),
            fault: None,
        }
    }

    /// Doors open for people (`AI_Scheduled_AtStation`).
    pub fn at_station(&self) -> bool {
        self.phase == Phase::Boarding
    }

    /// The side's doors the bus opens at the stop it is at (`AI_Scheduled_AtStation_Side`):
    /// the front stop's while it boards, else 0 (nobody at a stop, nothing to open).
    pub fn at_station_side(&self) -> f32 {
        if self.phase == Phase::Boarding {
            self.stops.front().map(|s| s.side).unwrap_or(0.0)
        } else {
            0.0
        }
    }

    pub fn trip_done(&self) -> bool {
        self.phase == Phase::TripDone
    }

    /// Standing at a stop (boarding, waiting or pulling out).
    /// Whether its engine runs (`AI_Engine`): Omsi.exe (0x7d9128) switches a timetable
    /// bus's engine off six seconds after it came to a stop it is to leave more than a
    /// minute later, and on again twenty seconds before it leaves. The buses took their
    /// breaks at the termini with the engines running (#1404).
    pub fn engine_running(&self, day_time: f64) -> bool {
        let standing = matches!(self.phase, Phase::Boarding | Phase::Waiting) && !self.moving_up;
        !(standing
            && self.leave_at - self.arrived_at > ENGINE_OFF_WAIT
            && day_time - self.arrived_at > ENGINE_OFF_AFTER
            && self.leave_at - day_time > ENGINE_ON_BEFORE)
    }

    pub fn at_stop(&self) -> bool {
        matches!(
            self.phase,
            Phase::Boarding | Phase::Waiting | Phase::Closing
        )
    }

    /// Seconds it expects to stand where it is yet (for the traffic behind: worth going
    /// round, or worth waiting for).
    pub fn standing_for(&self, day_time: f64) -> f32 {
        let wait = (self.leave_at - day_time).max(0.0) as f32;
        match self.phase {
            Phase::Running => 0.0,
            Phase::Boarding => self.boarding.max(0.0) + 2.0 + wait,
            Phase::Waiting => wait + 2.0,
            // (doors open that the script never shuts: it stands until `DOORS_GIVE_UP`)
            Phase::Closing if self.fault == Some(ServiceFault::DoorsOpenUnanswered) => {
                (DOORS_GIVE_UP - self.phase_t).max(0.0)
            }
            Phase::Closing => 1.0,
            Phase::TripDone => 600.0,
        }
    }

    /// Somebody is still at the doors: keep them open for `secs` more - for somebody
    /// coming from stop `stop` only while the bus serves that stop (Omsi.exe 0x7d9f1d: the
    /// person's stop is the bus's), not a stop it stands next to.
    pub fn hold(&mut self, stop: Option<i64>, secs: f32) {
        let here = stop.is_none_or(|s| self.stops.front().is_some_and(|f| f.id == s));
        // (not for ever: somebody who never gets in - waiting at a door the bus does not
        // open, the other side's on a bus with doors on both, or stuck on the way - held it
        // at the stop for good, and the buses behind with it, #1801 #1697 #1544)
        if self.phase == Phase::Boarding && here && self.held_over < HOLD_MAX {
            self.boarding = self.boarding.max(secs);
        }
    }

    /// A new trip (the tour's next, or the rest of a trip).
    pub fn restart(&mut self, stops: Vec<Stop>, layover: bool) {
        self.near_d = f32::INFINITY;
        self.serve = None;
        self.stops = stops.into();
        self.phase = Phase::Running;
        self.phase_t = 0.0;
        self.boarding = 0.0;
        self.held_over = 0.0;
        self.boarded = false;
        self.layover = layover;
        self.put_out = false;
        // (the berths it held are given back by `TrafficSim::reroute`)
        self.behind = false;
        self.moving_up = false;
        self.pulling_up = false;
        self.reboard = false;
        self.rest_t = 0.0;
        self.fault = None;
    }
}

/// How far before a station's point a vehicle stops with its origin, as Omsi.exe measures
/// the way to the station (0x7da4e3): from the origin of the vehicle that leads, less half
/// its length for a train (its front comes to rest at the station, not its middle - the
/// S-Bahn stopped with half a car past the end of the platform), plus the holding point
/// offset of its `[ai_brakeperformance]` ("to correct unprecise braking").
pub fn stop_shift(ty: &crate::VehicleType, rail: bool) -> f32 {
    let hold = ty.def.ai_brake_performance.map(|b| b[4]).unwrap_or(0.0);
    let half = if rail {
        ty.half_length().unwrap_or(0.0)
    } else {
        0.0
    };
    half - hold
}
