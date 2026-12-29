//! A bus stop as the people see it (§6.5, §6.6): its waiting places and footpath, the calls
//! of the timetable at it, how many people it wants and where they go, and the buses in
//! its range.

use glam::{DVec2, DVec3};

use super::bus::{DEFAULT_ANSCHMIEGDIST, Station};
use super::network::Network;
use super::path::{PathId, TYP_FOOT, wrap_pi};
use super::place::{ActorId, Pose};
use super::timetable::{DAY, Timetable, Today};
use super::vehicle::DelphiRandom;

/// §6.6: a stop is in range of a vehicle within this distance (m), `pathfixed` or not.
pub const RANGE: f32 = 60.0;
pub const RANGE_FIXED: f32 = 30.0;
/// §6.6: `near`: within this across the stop (m) and `Anschmiegdist` less 5 m along it.
pub const NEAR_ACROSS: f64 = 2.0;
pub const NEAR_SHORT: f32 = 5.0;
/// §6.5: one more person once the timer passes 10 s + 5 s × Random (ms).
pub const REFILL_MS: f32 = 10_000.0;
pub const REFILL_SPREAD_MS: f32 = 5_000.0;
/// §6.5: a tour counts for the stops from this long before it begins (s).
pub const TOUR_LEAD: f32 = 900.0;
/// §6.5: a call without weight is listed when due within this (s).
pub const LISTED_AHEAD: f32 = 3600.0;
/// §6.5 `FindPassengerPositions`: the reach ahead of the stop and to its side (m).
pub const PLACES_REACH: f64 = 10.0;

/// The straight line through (`x0`, `y0`) and (`x1`, `y1`) at `x` (0x7f0aa0).
pub fn line_at(x0: f32, y0: f32, x1: f32, y1: f32, x: f32) -> f32 {
    if x0 == x1 {
        (y0 + y1) / 2.0
    } else {
        y0 + (y1 - y0) * (x - x0) / (x1 - x0)
    }
}

/// §6.5 `shorttimefactor` (0x61a914..0x61aa01) of a call due in `timediff` seconds.
pub fn short_time_factor(timediff: f32) -> f32 {
    line_at(900.0, 0.0, 240.0, 1.0, timediff)
        .min(line_at(-2400.0, 0.0, -1200.0, 1.0, timediff))
        .clamp(0.0, 1.0)
}

/// A waiting place: a seat of the cabin file of an object round the stop, in the world.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WaitPlace {
    pub pos: DVec3,
    pub heading: f64,
    /// Seat flag bit 0.
    pub sitting: bool,
    /// The tile of its object.
    pub tile: u32,
}

/// `TTourEntry`: a call of a tour at the stop.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StopCall {
    pub line: usize,
    pub tour: usize,
    pub entry: usize,
    pub busstop: usize,
    /// The departure, seconds of the start day.
    pub time: f32,
}

/// `TStationTermini`: a destination reachable from the stop.
#[derive(Debug, Clone, PartialEq)]
pub struct Terminus {
    pub target: String,
    pub pretarget: String,
    pub pretargetdist: f32,
    /// What a bus may show to take somebody there.
    pub termini: Vec<String>,
}

/// `TStationAussteiger`.
#[derive(Debug, Clone, PartialEq)]
pub struct Alighting {
    pub target: String,
    pub probability: f32,
    pub departure: f32,
}

/// `TStationArrList`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Arrival {
    pub call: usize,
    pub factor: f32,
    pub timediff: f32,
}

/// `TNextBuses`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NextBus {
    pub bus: ActorId,
    pub near: bool,
}

/// A vehicle of the main list on a tour (`vehicle_indizes`), as the arrivals ask after it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TourVehicle {
    pub line: usize,
    pub tour: usize,
    pub tour_entry: usize,
    pub next_busstop: usize,
    pub aussetzen: Option<usize>,
}

/// `TStationInst`.
#[derive(Debug, Clone, PartialEq)]
pub struct Stop {
    pub id_code: u32,
    pub name: String,
    pub tile: u32,
    pub pos: DVec3,
    /// Radians clockwise from north.
    pub heading: f64,
    pub preset_max: f32,
    pub preset_min: f32,
    pub preset_aussteiger: f32,
    pub anschmiegdist: f32,
    pub side: u8,
    pub places: Vec<WaitPlace>,
    /// `mypaxpath`.
    pub pax_path: Option<PathId>,
    pub active: bool,
    pub first_run: bool,
    /// ms.
    pub refresh_timer: f32,
    pub random_factor: f32,
    /// `passcount_soll`.
    pub wanted: usize,
    pub taken: Vec<bool>,
    pub next_buses: Vec<NextBus>,
    pub calls: Vec<StopCall>,
    pub termini: Vec<Terminus>,
    pub alighting: Vec<Alighting>,
    pub arrivals: Vec<Arrival>,
}

impl Stop {
    /// §6.5 `InitStation` (0x620108) with the defaults of the object's text fields.
    pub fn new(id_code: u32, name: &str, tile: u32, pos: DVec3, heading: f64) -> Stop {
        Stop {
            id_code,
            name: name.to_string(),
            tile,
            pos,
            heading,
            preset_max: 1.0,
            preset_min: 0.0,
            preset_aussteiger: 0.0,
            anschmiegdist: DEFAULT_ANSCHMIEGDIST,
            side: 0,
            places: Vec::new(),
            pax_path: None,
            active: false,
            first_run: true,
            refresh_timer: 0.0,
            random_factor: 1.0,
            wanted: 0,
            taken: Vec::new(),
            next_buses: Vec::new(),
            calls: Vec::new(),
            termini: Vec::new(),
            alighting: Vec::new(),
            arrivals: Vec::new(),
        }
    }

    /// The stop as the buses of part 5 read it.
    pub fn station(&self) -> Station {
        Station {
            id_code: self.id_code,
            pos: self.pos,
            heading: self.heading,
            anschmiegdist: Some(self.anschmiegdist),
            side: self.side as i8,
        }
    }

    fn pose(&self) -> Pose {
        Pose {
            pos: self.pos,
            heading: self.heading,
        }
    }

    /// +1 when the pavement lies to the stop's right, −1 to its left: by `side` and `LHT`.
    pub fn kerb_sign(&self, lht: bool) -> f64 {
        if (self.side == 0) != lht { 1.0 } else { -1.0 }
    }

    /// §6.5 `gotopoint` (0x62098f..0x620a27): a metre to the pavement's side and a metre on.
    pub fn gotopoint(&self, lht: bool) -> DVec3 {
        let (s, c) = self.heading.sin_cos();
        let x = self.kerb_sign(lht);
        self.pos + DVec3::new(c * x + s, -s * x + c, 0.0)
    }

    /// §6.5 `FindPassengerPositions` (0x620cbc): whether an object at `pos` is one of the
    /// stop's waiting objects: within 10 m ahead, max(`Anschmiegdist`, 10) m behind, and
    /// within 10 m to the stop's side only.
    pub fn in_reach(&self, lht: bool, pos: DVec3) -> bool {
        let (x, z) = self.pose().local(pos);
        let behind = (self.anschmiegdist as f64).max(PLACES_REACH);
        let across = if self.side == 2 {
            x.abs()
        } else {
            x * self.kerb_sign(lht)
        };
        (-behind..=PLACES_REACH).contains(&z) && (0.0..=PLACES_REACH).contains(&across)
    }

    /// The waiting places are these (`RefreshMyPassengerCabin` 0x61c6b4).
    pub fn set_places(&mut self, places: Vec<WaitPlace>) {
        self.taken = vec![false; places.len()];
        self.places = places;
    }

    /// §6.5 `GetRandomFreeSeat` (0x61c988): a free waiting place, taken.
    pub fn random_free_place(&mut self, rng: &mut DelphiRandom) -> Option<usize> {
        let free: Vec<usize> = (0..self.places.len()).filter(|i| !self.taken[*i]).collect();
        if free.is_empty() {
            return None;
        }
        let i = free[rng.below(free.len() as i32) as usize];
        self.taken[i] = true;
        Some(i)
    }

    /// §6.5 `FindPaxPath` (0x621174): the footpath of the stop's tile or its neighbours
    /// that lies on the pavement's side of the stop and nearest to it. The distance is the
    /// stop's offset across the path, and beyond the path's ends no less than the overshoot.
    pub fn find_pax_path(&self, net: &Network, lht: bool) -> Option<PathId> {
        let coord = net.tiles.get(self.tile as usize)?.coord;
        let mut best: Option<(PathId, f32)> = None;
        let here = DVec2::new(self.pos.x, self.pos.y);
        for id in net.path_ids() {
            let Some(seg) = net.path(id).filter(|s| s.typ == TYP_FOOT) else {
                continue;
            };
            let c = net.tiles[id.tile as usize].coord;
            if (c.0 - coord.0).abs() > 1 || (c.1 - coord.1).abs() > 1 {
                continue;
            }
            let z = seg.project(here);
            let on = z.clamp(0.0, seg.length);
            let heading = seg.heading(on);
            let axis = Pose {
                pos: seg.point_at(on, 0.0),
                heading,
            };
            let (x, _) = axis.local(self.pos);
            let x = x as f32 - seg.offset_x;
            let mut dist = x.abs();
            if z < 0.0 {
                dist = dist.max(-z);
            }
            if z > seg.length {
                dist = dist.max(z - seg.length);
            }
            let along = wrap_pi(self.heading - heading).cos();
            let half = seg.width / 2.0 - 0.5;
            let right_of_stop = (along > 0.0 && x < half) || (along < 0.0 && x > -half);
            let left_of_stop = (along < 0.0 && x < half) || (along > 0.0 && x > -half);
            let side_ok = match self.side {
                2 => x < half || x > -half,
                _ if self.kerb_sign(lht) > 0.0 => right_of_stop,
                _ => left_of_stop,
            };
            if side_ok && best.is_none_or(|(_, d)| dist < d) {
                best = Some((id, dist));
            }
        }
        best.map(|b| b.0)
    }

    /// §6.5 the arrivals list (0x61a118) and the destinations (0x61ac15..0x61b426). A call
    /// counts while its tour runs today (from 15 min before it begins), by its time; it is
    /// dropped once the tour's vehicle has done it, or, with no vehicle on the tour, once
    /// its time has gone. `names` and `aussteiger` are every stop's name and
    /// `Preset_Aussteiger`, by station index.
    pub fn refresh_arrivals(
        &mut self,
        tt: &Timetable,
        today: &Today,
        vehicles: &[TourVehicle],
        names: &[String],
        aussteiger: &[f32],
    ) {
        self.arrivals.clear();
        self.alighting.clear();
        for (ci, c) in self.calls.iter().enumerate() {
            let mut timediff = (c.time as f64 - today.time) as f32;
            match tt.check_tour_time_from(c.line, c.tour, today, TOUR_LEAD).0 {
                0 => {}
                1 => timediff -= DAY as f32,
                _ => continue,
            }
            let mut on_tour = vehicles
                .iter()
                .filter(|v| v.line == c.line && v.tour == c.tour)
                .peekable();
            let mut passed = on_tour.peek().is_none() && timediff < 0.0;
            for v in on_tour {
                if v.aussetzen == Some(v.tour_entry) {
                    continue;
                }
                passed |= c.entry < v.tour_entry
                    || (c.entry == v.tour_entry && c.busstop < v.next_busstop);
            }
            let factor = short_time_factor(timediff);
            if factor <= 0.0 && !(0.0..=LISTED_AHEAD).contains(&timediff) {
                continue;
            }
            if passed {
                continue;
            }
            let at = self
                .arrivals
                .iter()
                .position(|a| a.timediff > timediff)
                .unwrap_or(self.arrivals.len());
            self.arrivals.insert(
                at,
                Arrival {
                    call: ci,
                    factor,
                    timediff,
                },
            );
        }
        for a in &self.arrivals {
            let c = &self.calls[a.call];
            let Some(e) = tt.entry(c.line, c.tour, c.entry) else {
                continue;
            };
            let Some(trip) = tt.trips.get(e.trip) else {
                continue;
            };
            let Some(times) = trip.profiles.get(e.profile).map(|p| &p.stop_times) else {
                continue;
            };
            let Some(from) = times.get(c.busstop) else {
                continue;
            };
            for k in c.busstop + 1..trip.busstops.len() {
                let station = trip.busstops[k].station;
                let (Some(name), Some(t)) = (station_of(names, station), times.get(k)) else {
                    continue;
                };
                let preset = trip.busstops[k]
                    .aussteiger
                    .or_else(|| station_of(aussteiger, station).copied())
                    .unwrap_or(0.0);
                let ride = line_at(100.0, 0.0, 1000.0, 1.0, t.arr_time - from.dep_time);
                self.alighting.push(Alighting {
                    target: name.clone(),
                    probability: preset * a.factor * ride.clamp(0.0, 1.0),
                    departure: c.time,
                });
            }
        }
        let sum: f32 = self.alighting.iter().map(|a| a.probability).sum();
        if sum > 0.0 {
            for a in &mut self.alighting {
                a.probability /= sum;
            }
        }
    }

    /// §6.5 `F`: min(1, the sum of the listed calls' factors).
    pub fn time_factor(&self) -> f32 {
        self.arrivals.iter().map(|a| a.factor).sum::<f32>().min(1.0)
    }

    /// §6.5 step 3 (0x61c213..0x61c2de): `passcount_soll`.
    pub fn refresh_wanted(&mut self, f: f32, pass_factor: f32, density: f32) {
        let mean = (self.preset_max + self.preset_min) / 2.0;
        let n = f * mean * self.random_factor * pass_factor / 100.0 * density;
        self.wanted = (n.max(0.0) as usize).min(self.places.len());
    }

    /// §6.5 step 2 (0x61c11e..0x61c19b): the spread drawn when the stop becomes active.
    pub fn draw_random_factor(&mut self, rng: &mut DelphiRandom) {
        self.random_factor = if self.preset_max == 0.0 {
            1.0
        } else {
            let spread = (self.preset_max - self.preset_min) / (self.preset_max + self.preset_min);
            1.0 + (2.0 * rng.unit() - 1.0) * spread
        };
    }

    /// §6.5 (0x61bb85..0x61bc62): a destination drawn from `Aussteiger` and its departure;
    /// none when the draw runs past the list.
    pub fn draw_destination(&self, rng: &mut DelphiRandom) -> Option<(String, f32)> {
        let r = rng.unit();
        let mut sum = 0.0;
        for a in &self.alighting {
            sum += a.probability;
            if r < sum {
                return Some((a.target.clone(), a.departure));
            }
        }
        None
    }

    /// §6.6 `GetnextBus` (0x61c3ec): for a person without a destination the first bus
    /// offered; else the last one offered that people can board and that shows one of the
    /// destination's `termini`. `shows(bus)`: its `target_int_string` if it can be boarded.
    pub fn next_bus<'a>(
        &self,
        termini: Option<usize>,
        shows: &dyn Fn(ActorId) -> Option<&'a str>,
    ) -> Option<NextBus> {
        let Some(t) = termini.and_then(|i| self.termini.get(i)) else {
            return self.next_buses.first().copied();
        };
        self.next_buses
            .iter()
            .rev()
            .find(|b| shows(b.bus).is_some_and(|s| t.termini.iter().any(|x| x == s)))
            .copied()
    }

    /// §6.6 step 4 (0x61f578..0x61f62e): the vehicle stands at the stop.
    pub fn is_near(&self, vehicle: DVec3) -> bool {
        let (x, z) = self.pose().local(vehicle);
        x.abs() < NEAR_ACROSS && z.abs() < (self.anschmiegdist - NEAR_SHORT).max(0.0) as f64
    }
}

fn station_of<T>(list: &[T], station: i32) -> Option<&T> {
    usize::try_from(station).ok().and_then(|i| list.get(i))
}

/// §6.5 `RefreshSchedule` (0x61fb34 → 0x61cbc8) for every stop: the calls of the tours at
/// it, and from them its `Termini`. A destination is every later stop of a calling trip
/// (of the next trip when the call is the last stop before a smooth transition); a bus
/// goes there when it shows the trip's terminus or the name of the destination or of any
/// stop after it. `stops[i]` is station `i` of the timetable.
pub fn refresh_schedule(stops: &mut [Stop], tt: &Timetable) {
    let names: Vec<String> = stops.iter().map(|s| s.name.clone()).collect();
    for stop in stops.iter_mut() {
        stop.calls.clear();
        stop.termini.clear();
        for (l, line) in tt.lines.iter().enumerate() {
            for (t, tour) in line.tours.iter().enumerate().filter(|(_, t)| !t.invalide) {
                for (e, entry) in tour.entries.iter().enumerate() {
                    let Some(trip) = tt.trips.get(entry.trip) else {
                        continue;
                    };
                    let times = trip.profiles.get(entry.profile).map(|p| &p.stop_times);
                    for (k, b) in trip.busstops.iter().enumerate() {
                        let Some(time) = times.and_then(|s| s.get(k)) else {
                            continue;
                        };
                        if b.id_code == stop.id_code && time.stopping != 2 {
                            stop.calls.push(StopCall {
                                line: l,
                                tour: t,
                                entry: e,
                                busstop: k,
                                time: entry.start_time + time.dep_time,
                            });
                        }
                    }
                }
            }
        }
        for ci in 0..stop.calls.len() {
            let c = stop.calls[ci];
            let Some(tour) = tt.tour(c.line, c.tour) else {
                continue;
            };
            let Some(mut trip) = tt.trips.get(tour.entries[c.entry].trip) else {
                continue;
            };
            let mut first = c.busstop + 1;
            if first == trip.busstops.len() && tour.entries[c.entry].smooth_trans {
                let Some(next) = tour.entries.get(c.entry + 1) else {
                    continue;
                };
                let Some(t) = tt.trips.get(next.trip) else {
                    continue;
                };
                trip = t;
                first = 0;
                stop.calls[ci].time = next.start_time;
            }
            let name_of = |k: usize| {
                let b = &trip.busstops[k];
                if b.name.is_empty() {
                    station_of(&names, b.station).cloned().unwrap_or_default()
                } else {
                    b.name.clone()
                }
            };
            for k in first..trip.busstops.len() {
                let target = name_of(k);
                let i = match stop.termini.iter().position(|t| t.target == target) {
                    Some(i) => i,
                    None => {
                        let (pretarget, pretargetdist) = if k == 0 {
                            (stop.name.clone(), trip.busstops[0].dist)
                        } else {
                            (
                                name_of(k - 1),
                                trip.busstops[k].dist - trip.busstops[k - 1].dist,
                            )
                        };
                        stop.termini.push(Terminus {
                            target,
                            pretarget,
                            pretargetdist,
                            termini: Vec::new(),
                        });
                        stop.termini.len() - 1
                    }
                };
                let list = &mut stop.termini[i].termini;
                for text in std::iter::once(trip.target.clone())
                    .chain((k..trip.busstops.len()).map(name_of))
                {
                    if !list.contains(&text) {
                        list.push(text);
                    }
                }
            }
        }
    }
}
