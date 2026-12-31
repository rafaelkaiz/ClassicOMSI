//! The timetable vehicles of the traffic that follows Omsi.exe (docs/OMSI_TRAFFIC.md part
//! 5): the map's timetable, depots and stops given to `omsi_traffic::Schedule`, and what
//! the game needs to make each vehicle's car.

use super::*;
use crate::omsi_traffic::{
    ActorId, AiGroup, AiType, Fleet, RvFile, Schedule, Station, Today, VehicleParams,
    build_timetable,
};
use crate::timetable_run::{DepotVehicle, PlayerCall};

/// Seconds after the timetable was given in which every missing vehicle is made at once
/// (§5.2, a situation loading), not one a pass.
const FILL_SECONDS: f64 = 10.0;

/// One of the people of Omsi.exe's traffic as the game draws them: the place and the heading
/// (degrees) in the world, or aboard a bus (its id, the place and heading in its frame, the
/// seat when seated), and the stop and waiting place of somebody waiting.
#[derive(Debug, Clone, PartialEq)]
pub struct OmsiFigure {
    pub id: u32,
    pub pos: glam::DVec3,
    pub heading: f64,
    /// m/s.
    pub speed: f32,
    pub sitting: bool,
    /// Walking a footpath of the network, at the height of the path's own spline or object.
    pub on_path: bool,
    /// That path is a spline's, or an object's that has `[surface]`.
    pub on_surface: bool,
    /// The height of the seat they sit on in a bus (0: none, or a seat at a stop).
    pub seat_h: f32,
    pub aboard: Option<(u64, glam::Vec3, f64, Option<usize>)>,
    pub waiting: Option<(i64, usize)>,
}

/// What the map gives the timetable vehicles when a session starts.
pub struct SchedStart<'a> {
    pub data: &'a omsi_timetable::TimetableData,
    /// The tiles of `global.cfg` in the order the timetable counts them.
    pub tiles: Vec<(i32, i32)>,
    /// The depot groups of the AI lists, by name.
    pub depots: Vec<(String, Vec<DepotVehicle>)>,
    pub car_use: &'a [omsi_timetable::CarUse],
    /// One per `data.bus_stops`, in its order.
    pub stations: Vec<Station>,
    /// `[AIPriorityScheduled]`.
    pub priority: i32,
    /// The map's date, yyyymmdd.
    pub date: i32,
    /// The cars coupled behind a depot's vehicle file, front to rear, each with whether it
    /// is turned round; by that file.
    pub chains: HashMap<std::path::PathBuf, Vec<(Arc<VehicleType>, bool)>>,
    /// The groups of `.zug` trains by name: each train's cars front to rear (0x70a60f: every
    /// entry of the file made with its own coupled cars), each with whether it is turned.
    pub trains: Vec<(String, Vec<Train>)>,
}

/// A `.zug` train: its cars front to rear, each with whether it is turned round, and the
/// depot file it shows its destinations with.
pub type Train = (
    Vec<(Arc<VehicleType>, bool)>,
    Option<Arc<omsi_vehicle::Hof>>,
);

/// A vehicle file of a depot group.
pub struct SchedType {
    pub ty: Arc<VehicleType>,
    pub entries: Vec<omsi_map::DepotEntry>,
    pub hof: Option<Arc<omsi_vehicle::Hof>>,
}

/// The models of the cars behind a train's leading car count from here into `car_types`.
pub const CAR_BASE: usize = 1 << 24;

/// The settings' "All" (kept as 0) for the timetable vehicles at once.
const NO_LIMIT: usize = 1000;

impl super::omsi_run::OmsiRun {
    /// The vehicle file of model `model` of a timetable vehicle and the model of the depot's
    /// file it came with.
    pub fn car_type(&self, model: usize) -> Option<(Arc<VehicleType>, usize)> {
        match model.checked_sub(CAR_BASE) {
            Some(i) => self.car_types.get(i).cloned(),
            None => {
                let t = self.sched_types.get(model.checked_sub(self.sched_base)?)?;
                Some((t.ty.clone(), model))
            }
        }
    }
}

/// §8.5: a car of a train as its file gives it.
fn train_car(ty: &VehicleType, reversed: bool, model: usize) -> crate::omsi_traffic::TrainCar {
    let def = &ty.def;
    crate::omsi_traffic::TrainCar {
        params: VehicleParams::from_file(def, extents(ty, 12.0)),
        spec: crate::omsi_traffic::CarSpec {
            coupling_front: def.coupling_front.as_ref().map_or(0.0, |c| c.pos[1]),
            coupling_back: def.coupling_back.as_ref().map_or(0.0, |c| c.pos[1]),
            bogies: def.boogies.map(|k| {
                crate::omsi_traffic::BogieSpec::from_file(k, def.sinus, def.rail_body_osc)
            }),
        },
        reversed,
        model,
    }
}

/// What makes the car of a timetable vehicle.
pub struct BusWanted {
    pub ty: Arc<VehicleType>,
    /// Its line of the AI lists: number, plate and paint.
    pub entry: Option<omsi_map::DepotEntry>,
    pub hof: Option<Arc<omsi_vehicle::Hof>>,
    pub line: String,
    pub terminus: String,
}

/// The days since 1 January of year 0 of a date written yyyymmdd.
pub fn day_number(yyyymmdd: i32) -> i32 {
    let (y, m, d) = (yyyymmdd / 10000, yyyymmdd / 100 % 100, yyyymmdd % 100);
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy
}

fn vehicle_file(p: &str) -> String {
    p.trim().replace('\\', "/").to_ascii_lowercase()
}

/// Where a timetable vehicle is in its tour (`AI_Scheduled_*`, §5.1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BusRun<'a> {
    pub line: &'a str,
    pub tour: &'a str,
    /// Its trip in the timetable's list, and when the tour starts it (s of its day).
    pub trip: usize,
    pub start_time: f32,
    /// The tour began the day before.
    pub yesterday: bool,
    /// The station it makes for or stands at: one beyond the last when all are done.
    pub next_stop: usize,
    pub at_stop: bool,
    /// Seconds behind the timetable.
    pub delay: i32,
}

impl TrafficSim {
    /// The map's timetable runs in Omsi.exe's traffic from now on. The depot groups join
    /// its AI list after the random traffic's.
    pub fn start_omsi_schedule(&mut self, start: SchedStart<'_>) {
        let max = match self.max_scheduled {
            0 => NO_LIMIT,
            n => n as usize,
        };
        let time = self.time;
        let Some(run) = self.omsi.as_mut() else {
            return;
        };
        if run.game.schedule.is_some() {
            return;
        }
        let ailist = &mut run.game.traffic.ailist;
        run.sched_base = ailist.all_veh.len();
        let mut fleet = Fleet {
            files: vec![String::new(); ailist.all_veh.len()],
            numbers: ailist
                .groups
                .iter()
                .map(|g| vec![Vec::new(); g.types.len()])
                .collect(),
            ..Fleet::default()
        };
        let mut consists = HashMap::new();
        let mut depot_termini = HashMap::new();
        for (name, vehicles) in start.depots {
            let (mut types, mut numbers) = (Vec::new(), Vec::new());
            for (ty, entries, hof) in vehicles {
                if let Some(h) = &hof {
                    depot_termini.insert(ailist.all_veh.len(), h.service_trip.clone());
                }
                types.push(AiType {
                    vehicle: ailist.all_veh.len(),
                    nonused_count: entries.len().max(1) as u32,
                });
                numbers.push(
                    entries
                        .iter()
                        .map(|e| e.number.trim().to_string())
                        .collect(),
                );
                ailist
                    .all_veh
                    .push(VehicleParams::from_file(&ty.def, extents(&ty, 12.0)));
                if matches!(ty.def.kind, omsi_vehicle::VehicleKind::Other(2)) {
                    let model = ailist.all_veh.len() - 1;
                    let behind = start.chains.get(&ty.def.path).cloned().unwrap_or_default();
                    let mut cars = vec![train_car(&ty, false, model)];
                    for (t, reversed) in behind {
                        cars.push(train_car(&t, reversed, CAR_BASE + run.car_types.len()));
                        run.car_types.push((t, model));
                    }
                    consists.insert(model, cars);
                }
                fleet
                    .files
                    .push(vehicle_file(&ty.def.path.to_string_lossy()));
                run.sched_types.push(SchedType { ty, entries, hof });
            }
            ailist.groups.push(AiGroup { ident: name, types });
            fleet.numbers.push(numbers);
        }
        for (name, trains) in start.trains {
            let mut types = Vec::new();
            for (cars, hof) in trains {
                let Some((first, turned)) = cars.first().cloned() else {
                    continue;
                };
                let model = ailist.all_veh.len();
                if let Some(h) = &hof {
                    depot_termini.insert(model, h.service_trip.clone());
                }
                types.push(AiType {
                    vehicle: model,
                    nonused_count: 1,
                });
                ailist
                    .all_veh
                    .push(VehicleParams::from_file(&first.def, extents(&first, 12.0)));
                let mut made = vec![train_car(&first, turned, model)];
                for (t, reversed) in cars.into_iter().skip(1) {
                    made.push(train_car(&t, reversed, CAR_BASE + run.car_types.len()));
                    run.car_types.push((t, model));
                }
                consists.insert(model, made);
                fleet
                    .files
                    .push(vehicle_file(&first.def.path.to_string_lossy()));
                run.sched_types.push(SchedType {
                    ty: first,
                    entries: Vec::new(),
                    hof,
                });
            }
            fleet.numbers.push(vec![Vec::new(); types.len()]);
            ailist.groups.push(AiGroup { ident: name, types });
        }
        let names: Vec<String> = ailist.groups.iter().map(|g| g.ident.clone()).collect();
        let tiles = start.tiles;
        let tile = |i: i64| usize::try_from(i).ok().and_then(|i| tiles.get(i).copied());
        let mut tt = build_timetable(start.data, &tile, &names);
        let files: Vec<RvFile> = start
            .car_use
            .iter()
            .map(|c| {
                let mut f = RvFile::from_car_use(c, day_number);
                for t in &mut f.types_line {
                    *t = vehicle_file(t);
                }
                f
            })
            .collect();
        let day = day_number(start.date);
        fleet.refresh_reservations(&mut tt, ailist, &files, day, &mut run.game.rng);
        let (lines, tours) = (
            tt.lines.len(),
            tt.lines.iter().map(|l| l.tours.len()).sum::<usize>(),
        );
        let with_group = tt
            .lines
            .iter()
            .flat_map(|l| &l.tours)
            .filter(|t| t.aigroup_index.is_some())
            .count();
        let mut stations = start.stations;
        let mut names: Vec<String> = start
            .data
            .bus_stops
            .iter()
            .map(|b| b.name.clone())
            .collect();
        names.resize(stations.len(), String::new());
        let mut unlisted = 0;
        for stop in tt.trips.iter_mut().flat_map(|t| t.busstops.iter_mut()) {
            if stop.station >= 0 {
                continue;
            }
            let at = stations.iter().position(|s| s.id_code == stop.id_code);
            let at = at.unwrap_or_else(|| {
                unlisted += 1;
                stations.push(Station {
                    id_code: stop.id_code,
                    pos: glam::DVec3::splat(1e9),
                    heading: 0.0,
                    anschmiegdist: None,
                    side: 0,
                });
                stations.len() - 1
            });
            if names.len() < stations.len() {
                names.resize(stations.len(), String::new());
            }
            if names[at].is_empty() {
                names[at] = stop.name.clone();
            }
            stop.station = at as i32;
        }
        if unlisted > 0 {
            log::info!(
                "omsi traffic: {unlisted} stops of the trips are not in the map's stop list"
            );
        }
        run.station_names = names;
        let mut sched = Schedule::new(tt, stations, fleet, start.priority, max);
        let trains = consists.len();
        sched.consists = consists;
        sched.depot_termini = depot_termini;
        sched.network_changed(&run.game.net);
        log::info!(
            "omsi traffic: timetable of {lines} lines and {tours} tours ({with_group} with a vehicle group), {} vehicle files in the depots ({trains} of them rail), at most {max} vehicles, priority {}",
            run.sched_types.len(),
            start.priority
        );
        run.game.schedule = Some(sched);
        run.sched_day = Some((day, self.day_time));
        run.sched_since = time;
    }

    /// The tours the players drive (line and tour by name) are theirs in Omsi.exe's
    /// timetable too: no AI vehicle is made for them and the one on the road leaves service.
    pub fn omsi_player_tours(&mut self, tours: &[(String, String)]) {
        let Some(run) = self.omsi.as_mut() else {
            return;
        };
        let now = run.game.today.map_or(0.0, |t| t.time);
        let Some(s) = run.game.schedule.as_mut() else {
            return;
        };
        if run.player_tours == tours {
            return;
        }
        run.player_tours = tours.to_vec();
        let same = |a: &str, b: &str| a.trim().eq_ignore_ascii_case(b.trim());
        let mut found = Vec::new();
        for (line, tour) in tours {
            let at = s.tt.lines.iter().enumerate().find_map(|(l, x)| {
                let t = x.tours.iter().position(|t| same(&t.name, tour))?;
                same(&x.name, line).then_some((l, t))
            });
            match at {
                Some((l, t)) => {
                    let entry = s.tt.tour_entry_at(l, t, now).unwrap_or(0);
                    found.push((l, t, entry));
                }
                None => log::warn!("omsi traffic: no line {line} tour {tour} for the player"),
            }
        }
        log::info!("omsi traffic: the players drive {tours:?}: tours {found:?}");
        s.set_player_tours(&found);
    }

    /// How far the players have got on their tours: the stops ask for people by it, as they
    /// do by the AI's buses (0x61a55c).
    pub fn omsi_player_calls(&mut self, calls: &[PlayerCall]) {
        let Some(run) = self.omsi.as_mut() else {
            return;
        };
        run.game.player_calls.clear();
        let Some(s) = run.game.schedule.as_ref() else {
            return;
        };
        const DAY: f64 = 86_400.0;
        let same = |a: &str, b: &str| a.trim().eq_ignore_ascii_case(b.trim());
        for c in calls {
            let at = s.tt.lines.iter().enumerate().find_map(|(l, x)| {
                let t = x.tours.iter().position(|t| same(&t.name, &c.tour))?;
                same(&x.name, &c.line).then_some((l, t))
            });
            let Some((line, tour)) = at else {
                continue;
            };
            let off = |start: f32| {
                let d = (start as f64 - c.departure).rem_euclid(DAY);
                d.min(DAY - d)
            };
            let entries = s.tt.lines[line].tours[tour].entries.iter().enumerate();
            let entry = entries
                .map(|(i, e)| (i, off(e.start_time)))
                .filter(|e| e.1 < 60.0)
                .min_by(|a, b| a.1.total_cmp(&b.1));
            if let Some((tour_entry, _)) = entry {
                run.game
                    .player_calls
                    .push(crate::omsi_traffic::TourVehicle {
                        line,
                        tour,
                        tour_entry,
                        next_busstop: c.next_stop,
                        aussetzen: None,
                    });
            }
        }
    }

    /// The line and the tour, by name, that timetable vehicle `id` of Omsi.exe's traffic
    /// drives.
    pub fn omsi_tour_of_car(&self, id: u64) -> Option<(String, String)> {
        let game = &self.omsi.as_ref()?.game;
        let (b, _) = game.bus_car(crate::omsi_traffic::ActorId(id as u32))?;
        let line = game.schedule.as_ref()?.tt.lines.get(b.line)?;
        Some((line.name.clone(), line.tours.get(b.tour)?.name.clone()))
    }

    /// What the timetable vehicle `id` (of a train, its leading car) runs, and how far it is.
    pub fn omsi_bus_run(&self, id: u64) -> Option<BusRun<'_>> {
        let game = &self.omsi.as_ref()?.game;
        let b = game.bus(ActorId(id as u32)).filter(|b| b.info_valid)?;
        let tt = &game.schedule.as_ref()?.tt;
        let line = tt.lines.get(b.line)?;
        let tour = line.tours.get(b.tour)?;
        Some(BusRun {
            line: &line.name,
            tour: &tour.name,
            trip: b.trip,
            start_time: tour.entries.get(b.tour_entry)?.start_time,
            yesterday: game.today.is_some_and(|t| b.start_day < t.date),
            next_stop: b.next_busstop,
            at_stop: b.at_station != 0,
            delay: b.delay,
        })
    }

    /// Omsi.exe's traffic runs and has no timetable yet.
    /// The clock was set: the timetable's vehicles are placed anew next frame.
    pub fn omsi_time_set(&mut self) {
        let Some(run) = self.omsi.as_mut() else {
            return;
        };
        if let Some(p) = run.game.people.as_mut() {
            p.reset_passengers();
        }
        if let Some(s) = run.game.schedule.as_mut() {
            s.time_was_set = true;
        }
    }

    /// The stops' people by the passengers setting (`AIPassFactor`, 1 = 100 %) and the
    /// passengers' curve of the map's `extended_trafficdens.txt`, where it has one.
    pub fn omsi_passengers(&mut self, factor: f32, extended: Option<f32>) {
        let Some(run) = self.omsi.as_mut() else {
            return;
        };
        run.game.extended_passenger = extended;
        if let Some(people) = run.game.people.as_mut() {
            people.pass_factor = factor * 100.0;
        }
    }

    pub fn omsi_wants_schedule(&self) -> bool {
        self.omsi
            .as_ref()
            .is_some_and(|run| run.game.schedule.is_none())
    }

    /// The car to make for the timetable vehicle `id`, if it is one.
    /// The stations are placed anew when the loaded tiles are another set than `generation`
    /// (a stop's object has a place only while its tile is loaded).
    pub fn omsi_place_stations(
        &mut self,
        generation: u64,
        place: impl Fn(u32) -> Option<crate::omsi_traffic::Station>,
    ) {
        let Some(run) = self.omsi.as_mut() else {
            return;
        };
        if run.sched_places == Some(generation) {
            return;
        }
        if let Some(s) = run.game.schedule.as_mut() {
            run.sched_places = Some(generation);
            for st in &mut s.stations {
                if let Some(new) = place(st.id_code) {
                    *st = new;
                }
            }
        }
    }

    /// Omsi.exe's traffic gets its people: `count` of them, made once.
    pub fn omsi_start_people(&mut self, count: usize) {
        if let Some(run) = self.omsi.as_mut() {
            run.game.start_people(count);
        }
    }

    /// The people of Omsi.exe's traffic that are to be seen. None without that traffic or
    /// before it has its people.
    pub fn omsi_figures(&self) -> Option<Vec<OmsiFigure>> {
        use crate::omsi_traffic::ModeEx;
        let run = self.omsi.as_ref()?;
        let people = run.game.people.as_ref()?;
        let mut out = Vec::new();
        for p in people.persons.iter().filter(|p| p.renderme && !p.in_pool()) {
            let heading = p.heading.to_degrees().rem_euclid(360.0);
            let stop = p.my_station.and_then(|s| people.stops.get(s));
            let aboard = match (p.in_world, p.my_bus) {
                (false, Some(bus)) => Some((
                    bus.0 as u64,
                    p.pos.as_vec3(),
                    heading,
                    p.seat_bus.filter(|_| p.state == 2),
                )),
                (false, None) => continue,
                _ => None,
            };
            let waiting = match (p.mode_ex, stop) {
                (ModeEx::WaitingForBus, Some(s)) if aboard.is_none() => Some((
                    s.id_code as i64,
                    p.seat_stn.unwrap_or(crate::people::NO_SPOT),
                )),
                _ => None,
            };
            out.push(OmsiFigure {
                id: p.id().0,
                pos: p.pos,
                heading,
                speed: if p.state == 1 {
                    p.act_speed.max(0.1)
                } else {
                    0.0
                },
                sitting: p.state == 2,
                on_surface: run
                    .game
                    .net
                    .path(p.info.path)
                    .and_then(|s| run.game.net.group(s.group))
                    .is_some_and(|g| g.surfaced),
                on_path: p.has_path
                    && matches!(
                        p.mode,
                        crate::omsi_traffic::Mode::WalkStreet | crate::omsi_traffic::Mode::Stand
                    ),
                seat_h: match (aboard, p.seat_bus) {
                    (Some((bus, ..)), Some(seat)) if p.state == 2 => run
                        .cabins
                        .get(&bus)
                        .and_then(|c| c.as_ref())
                        .and_then(|c| c.0.seats.get(seat))
                        .map_or(0.0, |s| s.height),
                    _ => 0.0,
                },
                aboard,
                waiting,
            });
        }
        Some(out)
    }

    /// §6.5: the stops of Omsi.exe's people are due their places: the people are there, the
    /// timetable too, and the loaded tiles are another set than when they were last placed.
    /// Gives the stations' id codes in the stops' order.
    pub fn omsi_stops_due(
        &mut self,
        generation: u64,
        name: impl Fn(u32) -> String,
    ) -> Option<Vec<u32>> {
        let run = self.omsi.as_mut()?;
        if run.stops_placed == Some(generation) {
            return None;
        }
        let ids: Vec<u32> = run
            .game
            .schedule
            .as_ref()?
            .stations
            .iter()
            .map(|s| s.id_code)
            .collect();
        let listed = |i: usize| run.station_names.get(i).filter(|n| !n.is_empty()).cloned();
        let names: Vec<String> = ids
            .iter()
            .enumerate()
            .map(|(i, id)| listed(i).unwrap_or_else(|| name(*id)))
            .collect();
        log::info!(
            "omsi traffic: {} stops, {} of them without a name",
            names.len(),
            names.iter().filter(|n| n.is_empty()).count()
        );
        if !run.game.start_stops(&names) {
            return None;
        }
        run.stops_placed = Some(generation);
        Some(ids)
    }

    /// Stop `i` of Omsi.exe's people stands here with these waiting places (place, heading
    /// in radians, a seat).
    pub fn omsi_place_stop(
        &mut self,
        i: usize,
        pos: glam::DVec3,
        heading: f64,
        length: f32,
        side: u8,
        presets: (f32, f32, f32),
        places: &[(glam::DVec3, f64, bool)],
    ) -> bool {
        self.omsi.as_mut().is_some_and(|run| {
            run.game
                .set_stop(i, pos, heading, length, side, presets, places)
        })
    }

    /// The people follow the stops `omsi_place_stop` moved.
    pub fn omsi_stops_set(&mut self) {
        if let Some(run) = self.omsi.as_mut() {
            run.game.stops_set();
        }
    }

    /// Where person `id` waiting at a stop wants to go; None when they do not wait.
    pub fn omsi_waits_for(&self, id: u32) -> Option<Option<&str>> {
        let people = self.omsi.as_ref()?.game.people.as_ref()?;
        let p = people.persons.iter().find(|p| p.id().0 == id)?;
        let waits = p.mode_ex == crate::omsi_traffic::ModeEx::WaitingForBus;
        waits.then_some(p.target_station.as_deref())
    }

    /// The player's bus takes a person waiting at a stop of Omsi.exe's people: they are back
    /// in its pool. False when they no longer wait there.
    pub fn omsi_hand_over(&mut self, id: u32) -> Option<Option<String>> {
        use crate::omsi_traffic::ModeEx;
        let game = &mut self.omsi.as_mut()?.game;
        let people = game.people.as_mut()?;
        let i = people.persons.iter().position(|p| p.id().0 == id)?;
        if people.persons[i].mode_ex != ModeEx::WaitingForBus {
            return None;
        }
        let target = people.persons[i].target_station.clone();
        people.hand_over(&mut game.net, i);
        Some(target)
    }

    /// The player's bus left without this person: they wait at their stop again.
    pub fn omsi_take_back(&mut self, left: crate::people::LeftBehind) -> bool {
        let Some(run) = self.omsi.as_mut() else {
            return false;
        };
        let game = &mut run.game;
        let Some(people) = game.people.as_mut() else {
            return false;
        };
        let stop = |s: &crate::omsi_traffic::Stop| s.id_code as i64 == left.stop;
        let s = people.stops.iter().position(stop);
        let i = people.persons.iter().position(|p| p.id().0 == left.id);
        let (Some(s), Some(i)) = (s, i) else {
            return false;
        };
        let at = (left.pos, left.heading.to_radians());
        people.take_back(i, s, left.spot, at, left.target, &mut game.rng)
    }

    /// `AI_Scheduled_AtStation` and the side of the stop of timetable vehicle `id` (1 open
    /// the doors, -1 shut them, 0 neither), for a network host's table.
    pub fn omsi_station(&self, id: u64) -> Option<(i8, i8)> {
        let run = self.omsi.as_ref()?;
        let (b, _) = run.game.bus_car(ActorId(id as u32))?;
        Some((b.at_station, b.station_side))
    }

    /// The player's bus ran over this person of Omsi.exe's people (§6.10): a pedestrian
    /// loses the path, a waiting person the place, and both are back in the pool.
    pub fn omsi_run_over(&mut self, id: u32) {
        let Some(run) = self.omsi.as_mut() else {
            return;
        };
        let game = &mut run.game;
        if let Some(people) = game.people.as_mut() {
            if let Some(i) = people.persons.iter().position(|p| p.id().0 == id) {
                people.run_over(&mut game.net, i);
            }
        }
    }

    /// A car of type `model` (its place in `types`) on the street lane nearest `at`, at about
    /// `speed` (m/s; None: what the lane's limit suggests). None without a lane there, or on
    /// a network client, whose traffic is the host's.
    pub fn put_car(&mut self, at: DVec3, model: usize, speed: Option<f32>) -> Option<u64> {
        let (lane, s, _) = self.net.nearest_lane(at, LaneKind::Street)?;
        let lane = &self.net.lanes[lane];
        let key = lane.key?;
        let place = lane.at(s).0;
        let speed = speed.unwrap_or(lane.speed_limit_kmh / 3.6 * 0.7);
        let reversed = lane.reversed;
        let game = &mut self.omsi.as_mut()?.game;
        let tile = game.net.tile_at(key.tile)?;
        let path = game.net.find_path(tile, key.id, key.path as u32)?;
        let reverse = match game.net.path(path)?.reverse {
            0 => false,
            1 => true,
            _ => reversed,
        };
        let id = game.put_car(path, reverse, place, model, speed)?;
        Some(id.0 as u64)
    }

    /// The vehicle file of car `id` of a train that is not its leading car, and for any car
    /// of a train whether it is one.
    pub fn omsi_car_wanted(&self, id: u64) -> Option<Arc<VehicleType>> {
        let run = self.omsi.as_ref()?;
        let car = run.game.tail_car(ActorId(id as u32))?;
        run.car_type(car.veh.model).map(|t| t.0)
    }

    pub fn omsi_in_train(&self, id: u64) -> bool {
        let run = self.omsi.as_ref();
        run.is_some_and(|r| r.game.train_car(ActorId(id as u32)).is_some())
    }

    pub fn omsi_bus_wanted(&self, id: u64) -> Option<BusWanted> {
        let run = self.omsi.as_ref()?;
        let id = ActorId(id as u32);
        let bus = run.game.bus(id);
        let tail = run.game.tail_car(id).map(|c| c.veh.model);
        let (bus, model) = match (bus, tail) {
            (Some(b), _) => (b, b.veh.model),
            (None, Some(m)) => (run.game.bus_car(id)?.0, m),
            _ => return None,
        };
        let (ty, lead) = run.car_type(model)?;
        let t = run.sched_types.get(lead.checked_sub(run.sched_base)?)?;
        let t = &SchedType {
            ty,
            entries: t.entries.clone(),
            hof: t.hof.clone(),
        };
        let entry = bus.number.as_ref().and_then(|n| {
            t.entries
                .iter()
                .find(|e| e.number.trim() == n.trim())
                .cloned()
        });
        Some(BusWanted {
            ty: t.ty.clone(),
            entry,
            hof: t.hof.clone(),
            line: bus.linie.clone(),
            terminus: bus.terminus.clone(),
        })
    }
}

impl omsi_run::OmsiRun {
    /// The day and time the timetable goes by this frame, and whether it still fills up.
    pub(super) fn timetable_clock(
        &mut self,
        sim_time: f64,
        day_time: f64,
        weekday: i32,
        holidays: (bool, bool),
    ) {
        let Some((day, since)) = self.sched_day else {
            return;
        };
        let days = (day_time / 86400.0).floor() - (since / 86400.0).floor();
        self.game.today = Some(Today {
            date: day + days as i32,
            weekday: weekday.rem_euclid(7) as u8,
            holiday: holidays.0,
            school_holidays: holidays.1,
            time: day_time.rem_euclid(86400.0),
        });
        if let Some(s) = self.game.schedule.as_mut() {
            s.initializing = sim_time < self.sched_since + FILL_SECONDS;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::day_number;

    #[test]
    fn day_numbers_count_the_days_between_dates() {
        assert_eq!(day_number(19940531) - day_number(19940530), 1);
        assert_eq!(day_number(19940301) - day_number(19940228), 1);
        assert_eq!(day_number(19960301) - day_number(19960228), 2);
        assert_eq!(day_number(19950101) - day_number(19941231), 1);
    }
}
