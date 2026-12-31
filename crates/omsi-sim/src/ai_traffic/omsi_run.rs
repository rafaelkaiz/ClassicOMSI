//! The traffic that follows Omsi.exe (`crate::omsi_traffic`, docs/OMSI_TRAFFIC.md) run in
//! place of this one's own step: its vehicles are given to the game as
//! cars of `TrafficSim::cars`, placed from outside as a LAN client's copies are, so their
//! pictures, sounds and scripts are the ones every AI car has.

use super::*;
use crate::handover::Inbox;
use crate::omsi_traffic::{
    ActorId, BusView, Cabin as OmsiCabin, DayKind, EntryProp, Forces, FrameChanges, Game,
    ListedGroup, ListedVehicle, PaiMode, PlayerBody, Pose, Seat as OmsiSeat, Settings, Setup, Tick,
    TileChange, Vehicle as OmsiVehicle, VehicleParams, lists,
};

/// Seconds between two lines of figures in the log.
const REPORT_EVERY: f32 = 10.0;
/// §3.10 step 1, `PAI_MaxMue` (0x7e0810): the grip of the weather on the one surface Omsi.exe
/// takes for every AI vehicle, whatever it stands on; a mild dry day without a weather.
pub fn path_grip(weather: Option<crate::vehicle::GroundWeather>) -> f32 {
    let mild = crate::vehicle::GroundWeather {
        temperature: 15.0,
        ..Default::default()
    };
    crate::vehicle::omsi_body_mu(&weather.unwrap_or(mild))
}

/// A cabin of the game's people as Omsi.exe's people take it: the places, the doors'
/// thresholds and what the doors are for, in the front vehicle's frame.
fn omsi_cabin(c: &crate::people::cabin::Cabin) -> OmsiCabin {
    let at = |d: &crate::people::cabin::Door| d.inside.as_dvec3();
    OmsiCabin {
        seats: c
            .seats
            .iter()
            .map(|s| OmsiSeat {
                pos: s.pos.as_dvec3(),
                heading: (s.rot as f64).to_radians(),
                flag: s.seated as u8,
            })
            .collect(),
        entries: c.entries.iter().map(at).collect(),
        entries_prop: c
            .entries
            .iter()
            .map(|d| EntryProp {
                noticketsale: !d.sells,
                withbutton: d.button,
            })
            .collect(),
        exits: c.exits.iter().map(at).collect(),
        stamper: None,
        ticket_sale: None,
        has_path_points: !c.graph.points.is_empty(),
        points: c.graph.points.iter().map(|p| p.as_dvec3()).collect(),
        routes: c
            .routes
            .iter()
            .map(|links| links.iter().map(|l| (l.to, l.reach.clone())).collect())
            .collect(),
        exit_points: c.exit_points(),
    }
}

/// What the map and the options give the traffic of Omsi.exe when a session starts.
/// `AIMaxCountRandom` with the setting at its end, "all": Omsi.exe's own slider ends there.
const NO_CAP: usize = 1000;

pub struct OmsiStart {
    pub lht: bool,
    pub map_version: u32,
    pub road_curve: Vec<(f32, f32)>,
    pub passenger_curve: Vec<(f32, f32)>,
    /// `[AIMaxCountParked]`, per cent.
    pub max_parked: i32,
    pub seed: u32,
    /// `[realrail]` and the routes of `signalroutes.cfg` (docs part 8).
    pub realrail: bool,
    pub routes: Vec<crate::omsi_traffic::RouteInput>,
    /// The map's tiles in the order of its `global.cfg`.
    pub tile_order: Vec<(i32, i32)>,
    /// Where the world hands over the tiles that come and go.
    pub inbox: Arc<Inbox<TileChange>>,
}

pub struct OmsiRun {
    pub game: Game,
    inbox: Arc<Inbox<TileChange>>,
    /// The vehicles made that have no car yet: id and model (its place in
    /// `TrafficSim::types`), oldest first.
    pub wanted: Vec<(u64, usize)>,
    /// Where the depot vehicles start in the AI list, and their files in that order.
    /// The players' tours as last told to the timetable.
    pub player_tours: Vec<(String, String)>,
    pub sched_base: usize,
    pub sched_types: Vec<super::omsi_sched::SchedType>,
    /// The files of the cars behind the leading cars of the trains, each with the model of
    /// the depot's file it is coupled to.
    pub car_types: Vec<(Arc<VehicleType>, usize)>,
    /// The day number the timetable started on and the time of day then; when it was given.
    pub(super) sched_day: Option<(i32, f64)>,
    pub(super) sched_since: f64,
    pub(super) sched_places: Option<u64>,
    pub(super) stops_placed: Option<u64>,
    pub(super) station_names: Vec<String>,
    lane_changes: HashMap<u64, (bool, Option<(f32, f32, f32)>)>,
    pub(super) sched_shown: HashMap<u64, (String, String)>,
    sched_trip: HashMap<u64, (usize, usize, usize, usize)>,
    odometer: HashMap<u64, f32>,
    /// Each bus's cabin as the game's people read it, and as Omsi.exe's people do.
    pub(super) cabins: HashMap<u64, Option<(Arc<crate::people::cabin::Cabin>, OmsiCabin)>>,
    /// The crossing object of each light program of `TrafficSim::lights`, by its number.
    objects: Vec<i64>,
    report_in: f32,
    made: u64,
    gone: u64,
    /// Vehicles that left a crossing's paths, and the seconds all vehicles lived.
    crossed: u64,
    on_crossing: HashMap<u64, bool>,
    /// The cars a crash took off their path.
    crashed: hashbrown::HashSet<u64>,
    /// Each switch's position as last seen and the seconds its blades are still asked for.
    points: Vec<(f32, f32)>,
    /// The switches the traffic threw: (map object, `[path]` number) of the path each lies at.
    pub thrown: Vec<(i64, u16)>,
    lived: f64,
}

impl OmsiRun {
    /// The switches whose position changed (§8.2), asked of the drawn blades for 2 s.
    fn note_points(&mut self, dt: f32) {
        let net = &self.game.net;
        let switches = &net.rail.switches;
        if self.points.len() != switches.len() {
            self.points = switches.iter().map(|s| (s.pos, 0.0)).collect();
        }
        self.thrown.clear();
        for (seen, switch) in self.points.iter_mut().zip(switches) {
            if seen.0 != switch.pos {
                *seen = (switch.pos, 2.0);
            }
            if seen.1 <= 0.0 {
                continue;
            }
            seen.1 -= dt;
            let lies = net.group(switch.group).and_then(|g| {
                g.paths.iter().filter_map(|p| net.path(*p)).find(|s| {
                    (s.switchdir as f32 - switch.pos).abs() < crate::omsi_traffic::SWITCH_TOLERANCE
                })
            });
            if let Some(s) = lies {
                self.thrown.push((s.parent_id, s.parent_path as u16));
            }
        }
    }

    pub fn new(game: Game, inbox: Arc<Inbox<TileChange>>) -> OmsiRun {
        OmsiRun {
            game,
            inbox,
            wanted: Vec::new(),
            player_tours: Vec::new(),
            sched_base: 0,
            sched_types: Vec::new(),
            car_types: Vec::new(),
            sched_day: None,
            sched_since: 0.0,
            sched_places: None,
            stops_placed: None,
            station_names: Vec::new(),
            lane_changes: HashMap::new(),
            sched_shown: HashMap::new(),
            sched_trip: HashMap::new(),
            odometer: HashMap::new(),
            cabins: HashMap::new(),
            objects: Vec::new(),
            report_in: 0.0,
            made: 0,
            gone: 0,
            crossed: 0,
            on_crossing: HashMap::new(),
            crashed: hashbrown::HashSet::new(),
            points: Vec::new(),
            thrown: Vec::new(),
            lived: 0.0,
        }
    }

    /// §4.3: `TrafficLightPhase` and `TrafficLightApproach` for the lamps of light `li` of
    /// the crossing with program number `c`.
    pub fn light_vars(&self, c: usize, li: usize) -> (f32, f32) {
        let vars = self.objects.get(c).map(|o| self.game.lamp(*o, li));
        vars.map_or((0.0, 0.0), |v| (v.phase, v.approach))
    }

    /// The running light programs for a network host's clients: (crossing object, position
    /// in the cycle, clock standing at a stop point).
    pub fn light_states(&self) -> Vec<(i64, f64, bool)> {
        self.objects
            .iter()
            .filter_map(|o| {
                let (t, stood) = self.game.light_clock(*o)?;
                Some((*o, t as f64, stood))
            })
            .collect()
    }

    fn take(&mut self, changes: FrameChanges) -> Vec<u64> {
        for id in &changes.made {
            if let Some(v) = self.game.vehicle(*id) {
                self.wanted.push((id.0 as u64, v.model));
            }
        }
        self.made += changes.made.len() as u64;
        self.gone += changes.gone.len() as u64;
        let gone: Vec<u64> = changes.gone.iter().map(|id| id.0 as u64).collect();
        self.wanted.retain(|w| !gone.contains(&w.0));
        self.on_crossing.retain(|id, _| !gone.contains(id));
        for id in &gone {
            self.odometer.remove(id);
            self.sched_trip.remove(id);
            self.sched_shown.remove(id);
            self.lane_changes.remove(id);
            self.cabins.remove(id);
            self.crashed.remove(id);
        }
        gone
    }
}

/// §2.1: the day the group curves go by.
pub fn day_kind(weekday: i32) -> DayKind {
    match weekday {
        6 => DayKind::Sunday,
        5 => DayKind::Saturday,
        _ => DayKind::Weekday,
    }
}

/// The indicator as the cars' scripts are told it (0 none, 1 left, 2 right), from
/// `TPathInfo.blinker` (0 none, 2 left, 3 right).
pub fn script_blinker(blinker: u8) -> i32 {
    match blinker {
        2 => 1,
        3 => 2,
        4 => 3,
        _ => 0,
    }
}

/// What a car's scripts and pictures read of its vehicle on the path (§3.5, §3.10).
fn ai_frame(v: &OmsiVehicle, odometer: f32, lights: bool) -> AiFrame {
    let axle = v.params.lenkhebel.abs().max(0.5);
    AiFrame {
        speed: v.info.veloc,
        odometer,
        steer_deg: (axle * v.steering.inv_lenk_r_ist).atan().to_degrees(),
        blinker: if v.crashed {
            3
        } else {
            script_blinker(v.info.blinker)
        },
        brake: v.brake_light,
        lights,
        at_station: 0,
        at_station_side: 0.0,
        priority_warning: v.info.siren > 0.5,
        engine_off: v.mode == PaiMode::Off,
    }
}

impl TrafficSim {
    /// The random traffic is Omsi.exe's from now on: the vehicle files and groups this
    /// traffic loaded become its AI list (§2.4).
    pub fn start_omsi(&mut self, start: OmsiStart) {
        let vehicles: Vec<ListedVehicle> = self
            .types
            .iter()
            .map(|(ty, count, _, group)| ListedVehicle {
                params: VehicleParams::from_file(&ty.def, extents(ty, 4.5)),
                count: *count,
                group: *group,
            })
            .collect();
        let groups: Vec<ListedGroup> = self
            .groups
            .iter()
            .zip(&self.group_uvg)
            .map(|(g, uvg)| ListedGroup {
                uvg: *uvg,
                factor: g.factor,
                curves: g.densities.clone(),
            })
            .collect();
        let (ailist, veh_groups) = lists(&vehicles, &groups, &self.uvg_defaults);
        let most = match (self.target, self.max_random) {
            (0, _) => 0,
            (_, Some(m)) => m as usize,
            (_, None) => NO_CAP,
        };
        log::info!(
            "omsi traffic: {} vehicle files in {} groups, at most {} vehicles, factor {:.0} %",
            vehicles.len(),
            veh_groups.len(),
            most,
            self.unsched_factor * 100.0
        );
        let mut game = Game::new(Setup {
            lht: start.lht,
            map_version: start.map_version,
            settings: Settings {
                max_random: most as u32,
                unsched_factor: self.unsched_factor * 100.0,
                max_parked: start.max_parked,
            },
            road_curve: start.road_curve,
            passenger_curve: start.passenger_curve,
            ailist,
            groups: veh_groups,
            seed: start.seed,
            realrail: start.realrail,
            routes: start.routes,
        });
        game.net.ignore_truckflags = !self.uvg_defaults.is_empty();
        game.net.reserve(&start.tile_order);
        self.omsi = Some(Box::new(OmsiRun::new(game, start.inbox)));
    }

    /// A network host's traffic is drawn from now on: this game's own keeps the map, for
    /// when the session is over, and lets its vehicles go.
    pub fn rest_omsi(&mut self) {
        let Some(mut run) = self.omsi.take() else {
            return;
        };
        let game = &mut run.game;
        let mut ids: Vec<ActorId> = game.traffic.vehicles.iter().map(|v| v.info.id).collect();
        if let Some(s) = &game.schedule {
            ids.extend(s.buses.iter().map(|b| b.id()));
        }
        for id in ids {
            game.take_out(id);
        }
        run.wanted.clear();
        self.omsi_resting = Some(run);
    }

    /// The session is over: this game's own traffic runs again, its timetable's vehicles
    /// put where the clock has them.
    pub fn wake_omsi(&mut self) {
        let Some(mut run) = self.omsi_resting.take() else {
            return;
        };
        run.sched_since = self.time;
        self.omsi = Some(run);
        self.omsi_time_set();
    }

    /// The tiles that came and went while the traffic rests. False without one.
    pub fn omsi_tiles_at_rest(&mut self) -> bool {
        let Some(run) = self.omsi_resting.as_mut() else {
            return false;
        };
        for change in run.inbox.take() {
            run.game.apply(change);
        }
        true
    }

    /// The step of a frame with Omsi.exe's traffic: the frame's own time, not fixed steps.
    pub(super) fn omsi_tick(&mut self, dt: f32, player: Option<PlayerBox>) {
        self.time += dt as f64;
        self.day_time += dt as f64 * self.time_scale;
        self.last_dt = dt;
        self.player = player;
        let Some(mut run) = self.omsi.take() else {
            return;
        };
        for change in run.inbox.take() {
            run.game.apply(change);
        }
        let body = player.map(
            |(centre, heading_deg, half_length, half_width, speed)| PlayerBody {
                centre,
                heading_deg,
                half_length,
                half_width,
                speed,
                blinker: self.player_blinker,
                light_horn: self.player_beam_on > 0.0,
                emergency: self.player_priority,
            },
        );
        if run.objects.len() != self.lights.len() {
            run.objects = vec![i64::MIN; self.lights.len()];
            for (object, c) in &self.controller_of_object {
                if let Some(slot) = run.objects.get_mut(*c) {
                    *slot = *object;
                }
            }
        }
        if body.is_none() {
            let eye = self.viewer.map(|v| v.pos).or(self.camera);
            let eye = eye.or(self.lan_centers.first().copied());
            run.game.centre = eye.or(run.game.centre);
        }
        let tick = Tick {
            now: self.time,
            dt: dt.min(0.2),
            hour: (self.day_time / 3600.0).rem_euclid(24.0) as f32,
            day: day_kind(self.weekday),
            holiday: self.holidays.0,
            mue: path_grip(self.ground_weather),
        };
        self.extended_densities(&mut run.game);
        run.timetable_clock(self.time, self.day_time, self.weekday, self.holidays);
        let pax = &mut run.game.pax;
        pax.aboard.clear();
        pax.waiting.clear();
        pax.using.clear();
        if let Some((aboard, waiting)) = &self.stop_wishes {
            pax.aboard.extend(aboard.iter().map(|id| *id as u32));
            pax.waiting.extend(waiting.iter().map(|id| *id as u32));
        }
        for c in &mut self.cars {
            if let Some(b) = c.bus.as_mut() {
                if b.boarding > 0.0 {
                    pax.using.insert(c.id as u32);
                }
                b.boarding = (b.boarding - dt).max(0.0);
            }
        }
        run.game.map_camera = self.map_camera;
        run.game.bus_views = self.omsi_bus_views(&mut run);
        run.game.set_other_centres(&self.lan_centers);
        let mut others = std::mem::take(&mut self.others);
        for c in self.cars.iter().filter(|c| c.body.is_loose()) {
            let v = &c.vehicle;
            let bb =
                v.ty.def
                    .bounding_box
                    .unwrap_or([2.0, 4.5, 1.5, 0.0, 0.0, 0.75]);
            others.push((
                0xFFE0_0000 | (c.id as u32 & 0x000F_FFFF),
                light_paths::box_outline(v.position, v.heading, bb, 0.0),
            ));
        }
        for c in &self.cars {
            if c.vehicle.trailers.is_empty() || run.game.train_car(ActorId(c.id as u32)).is_some() {
                continue;
            }
            for (j, t) in c.vehicle.trailers.iter().take(2).enumerate() {
                let Some(bb) = t.ty.def.bounding_box else {
                    continue;
                };
                others.push((
                    (0xFFD0_0000 - ((j as u32) << 20)) | (c.id as u32 & 0x000F_FFFF),
                    light_paths::box_outline(t.position, t.heading, bb, c.state.speed),
                ));
            }
        }
        run.game.guests = others
            .iter()
            .map(
                |&(id, (centre, heading_deg, half_length, half_width, speed))| {
                    let body = PlayerBody {
                        centre,
                        heading_deg,
                        half_length,
                        half_width,
                        speed,
                        blinker: self.other_blinkers.get(&id).copied().unwrap_or(0),
                        light_horn: false,
                        emergency: self.other_priority.contains(&id),
                    };
                    let own = id >= 0xFFC0_0000;
                    (
                        if own {
                            ((id >> 20 & 0xF) << 20) | (id & 0x000F_FFFF)
                        } else {
                            id
                        },
                        body,
                    )
                },
            )
            .collect();
        let changes = run.game.step(&tick, body.as_ref());
        run.note_points(dt);
        for id in run.take(changes) {
            if self.take_off_id(id, Removal::Finished).is_some() {
                self.retired.push(id);
            }
        }
        self.omsi_cars(&mut run, dt);
        run.report_in -= dt;
        if run.report_in <= 0.0 {
            run.report_in = REPORT_EVERY;
            if log::log_enabled!(log::Level::Debug) {
                self.omsi_report(&mut run, player);
            }
        }
        self.omsi = Some(run);
    }

    /// What the map's `extended_trafficdens.txt` gives its groups now (#2206).
    fn extended_densities(&self, game: &mut Game) {
        if !self.has_extended() {
            return;
        }
        for (g, uvg) in self.group_uvg.iter().enumerate() {
            let uvg = if self.uvg_defaults.is_empty() {
                (g == 0).then_some(0)
            } else {
                *uvg
            };
            let group = uvg.and_then(|u| game.traffic.dens.groups.get_mut(u));
            if let Some(group) = group {
                group.extended = self.extended_density(g);
            }
        }
    }

    fn omsi_report(&self, run: &mut OmsiRun, player: Option<PlayerBox>) {
        let eye = run.game.centre.or(player.map(|p| p.0));
        if let Some(eye) = eye.filter(|_| log::log_enabled!(log::Level::Debug)) {
            let mut near: Vec<(f64, String)> = self
                .cars
                .iter()
                .map(|c| {
                    let d = c.vehicle.position - eye;
                    (
                        d.truncate().length(),
                        format!(
                            "({:.0}, {:.0}, {:.1}) {:.0} deg {:.0} km/h",
                            d.x,
                            d.y,
                            d.z,
                            c.vehicle.heading,
                            c.state.speed * 3.6
                        ),
                    )
                })
                .collect();
            near.sort_by(|a, b| a.0.total_cmp(&b.0));
            let near: Vec<String> = near.into_iter().take(4).map(|n| n.1).collect();
            let mut busy: HashMap<i64, (u32, DVec3)> = HashMap::new();
            for v in &run.game.traffic.vehicles {
                if let Some(s) = run.game.net.path(v.info.path) {
                    if !s.crossings.is_empty() {
                        let e = busy.entry(s.parent_id).or_insert((0, DVec3::ZERO));
                        e.0 += 1;
                        e.1 += v.pose.pos;
                    }
                }
            }
            let mut busy: Vec<(u32, DVec3)> = busy
                .into_values()
                .map(|(n, sum)| (n, sum / n as f64))
                .collect();
            busy.sort_by(|a, b| b.0.cmp(&a.0));
            let busy: Vec<String> = busy
                .iter()
                .take(4)
                .map(|(n, p)| format!("{n} at ({:.0}, {:.0}, {:.0})", p.x, p.y, p.z))
                .collect();
            log::debug!(
                "omsi traffic: centre ({:.1}, {:.1}, {:.1}), busiest crossings {}; nearest to the centre {}",
                eye.x,
                eye.y,
                eye.z,
                busy.join(", "),
                near.join(", ")
            );
            let mut off: Vec<(f64, String)> = Vec::new();
            let mut level = 0;
            for c in &self.cars {
                let Some(v) = run.game.vehicle(ActorId(c.id as u32)) else {
                    continue;
                };
                let p = c.vehicle.position;
                let Some((lane, s, d)) = self.net.nearest_lane(p, LaneKind::Street) else {
                    continue;
                };
                let (q, lane_heading) = self.net.lanes[lane].at(s);
                let object = run
                    .game
                    .net
                    .path(v.info.path)
                    .is_some_and(|s| !s.crossings.is_empty());
                let dz = p.z - q.z - c.vehicle.ai_rest_offset().0 as f64;
                level += (dz.abs() <= 0.15) as usize;
                off.push((
                        d,
                        format!(
                            "{:.1} m (dz {:.2}, x {:.2}, rev {}, crossing {object}, heading {:.0} lane {:.0} {})",
                            d,
                            dz,
                            v.info.path_pos.x,
                            v.info.reverse,
                            c.vehicle.heading,
                            lane_heading,
                            self.net.lanes[lane].name
                        ),
                    ));
            }
            off.sort_by(|a, b| b.0.total_cmp(&a.0));
            let within = |m: f64| off.iter().filter(|o| o.0 <= m).count();
            log::debug!(
                "omsi traffic: off the old lanes: {} within 15 cm of their height, {} within 0.3 m, {} within 1 m, {} within 2.5 m of {}; worst {}",
                level,
                within(0.3),
                within(1.0),
                within(2.5),
                off.len(),
                off.iter()
                    .take(6)
                    .map(|o| o.1.clone())
                    .collect::<Vec<_>>()
                    .join("; ")
            );
        }
        if log::log_enabled!(log::Level::Debug) {
            for l in run.game.net.loose_ends() {
                log::debug!("omsi loose end: {l}");
            }
            for l in run.game.net.open_ends(12.0) {
                log::debug!("omsi open ends: {l}");
            }
        }
        log::debug!(
            "omsi traffic t={:.0}: {}; {} made, {} gone, {} cars drawn",
            self.time,
            run.game.report(),
            run.made,
            run.gone,
            self.cars.len()
        );
        log::debug!("omsi rail t={:.0}: {}", self.time, run.game.rail_report());
        if !run.game.guests.is_empty() {
            log::debug!(
                "omsi guests t={:.0}: {}",
                self.time,
                run.game.guests_report()
            );
        }
        log::debug!(
            "omsi trains t={:.0}: {}",
            self.time,
            run.game.trains_report()
        );
        let open: Vec<i64> = run
            .game
            .signal_aspects()
            .into_iter()
            .filter(|(_, a)| *a > 0.0)
            .map(|(s, _)| s)
            .collect();
        log::debug!(
            "omsi signals t={:.0}: {} routes, open at signals {:?}",
            self.time,
            run.game.net.rail.routes.len(),
            open
        );
        if log::log_enabled!(log::Level::Debug) && (self.time as u32) % 300 < 10 {
            log::debug!("omsi traffic: {}", run.game.loose_ends());
        }
        self.omsi_report_schedule(run);
        log::debug!(
            "omsi measure t={:.0}: {}; {} left a crossing; mean life {:.0} s",
            self.time,
            run.game.measure(path_grip(self.ground_weather), self.time),
            run.crossed,
            run.lived / run.gone.max(1) as f64
        );
    }

    fn omsi_report_schedule(&self, run: &mut OmsiRun) {
        if let Some(s) = run.game.schedule.as_ref() {
            let on_road: Vec<&crate::omsi_traffic::Bus> =
                s.buses.iter().filter(|b| b.has_path()).collect();
            let list: Vec<String> = s
                    .buses
                    .iter()
                    .take(16)
                    .map(|b| {
                        format!(
                            "{} to {} stop {} in {:.0} m, {:.0} km/h, mode {:?}, at station {}, leaves in {:.0} s, lost {:?} ({} times, last {:?}), seen {} soll {:.0} pedals {:.2}/{:.2} forces {:?} engine {}, tile {} path {} z {:.0}, free {:.0} koll {} by {} {}, holds {}, entry {:?} of {:?} link {:?} valid {} x {:.1} aims {:?} rev {} wide {:.1} off {:.1} dir {} stop x {:?} id {} at ({:.0}, {:.0}, {:.0}) hdg {:.0} on {:?} list {:?}",
                            b.linie,
                            b.terminus,
                            b.next_busstop,
                            b.next_busstop_dist,
                            b.veh.info.veloc * 3.6,
                            b.veh.mode,
                            b.at_station,
                            b.time_to_depart,
                            b.veh.lost,
                            b.veh.losses.0,
                            b.veh.losses.1,
                            b.veh.visible,
                            b.veh.soll.v,
                            b.veh.pedals.throttle,
                            b.veh.pedals.brake,
                            b.veh.forces.map(|f| (f.drive.round(), f.brake.round())),
                            b.engine,
                            b.veh.info.path.tile,
                            b.veh.info.path.path,
                            b.veh.info.path_pos.z,
                            b.veh.freedist,
                            b.veh.kolltype,
                            b.veh.held_by.0,
                            b.veh.held_by.1,
                            b.holds,
                            b.veh.track.as_ref().map(|t| t.entry),
                            b.veh.track.as_ref().map(|t| t.entries.len()),
                            b.stnlink,
                            b.info_valid,
                            b.veh.info.path_pos.x,
                            b.veh.approach_x,
                            b.veh.info.reverse,
                            run.game.net.path(b.veh.info.path).map_or(0.0, |p| p.width),
                            run.game.net.path(b.veh.info.path).map_or(0.0, |p| p.offset_x),
                            run.game.net.path(b.veh.info.path).map_or(9, |p| p.reverse),
                            s.tt.trips.get(b.trip).and_then(|t| t.busstops.get(b.next_busstop)).map(|t| t.x_path),
                            b.id().0 - 0x4000_0000,
                            b.veh.pose.pos.x,
                            b.veh.pose.pos.y,
                            b.veh.pose.pos.z,
                            b.veh.pose.heading.to_degrees(),
                            b.veh.info.path,
                            (b.veh.track.as_ref().map(|t| t.entries.iter().skip(t.entry.saturating_sub(2)).take(8).map(|p| (p.tile, p.path)).collect::<Vec<_>>()), run.game.net.path(b.veh.info.path).map(|p| (p.length, p.next.iter().map(|l| (l.path.tile, l.path.path, l.rev, run.game.net.path(l.path).is_some())).collect::<Vec<_>>(), p.previous.iter().map(|l| (l.path.tile, l.path.path, l.rev)).collect::<Vec<_>>(), p.centre(0.0), p.centre(p.length), p.heading(p.length), b.veh.track.as_ref().and_then(|t| t.entries.iter().position(|e| *e == b.veh.info.path).and_then(|i| t.entries.get(i + 1))).and_then(|n| run.game.net.path(*n)).map(|n| (n.length, n.centre(0.0), n.centre(n.length), n.heading(0.0), n.typ, p.typ, n.parent_id, n.parent_path)), p.parent_id, p.parent_path)))
                        )
                    })
                    .collect();
            for b in run.game.schedule.iter().flat_map(|s| &s.buses) {
                if b.at_station != 0 {
                    use crate::omsi_traffic::ModeEx;
                    let stop = b.next_busstop_id_code;
                    let riders = match run.game.people.as_ref().filter(|p| !p.stops.is_empty()) {
                        Some(p) => {
                            let of = |q: &&crate::omsi_traffic::Person| {
                                q.my_station.and_then(|s| p.stops.get(s)).map(|s| s.id_code)
                            };
                            let here = p.persons.iter().filter(|q| of(q) == Some(stop));
                            let waits = here.filter(|q| q.mode_ex == ModeEx::WaitingForBus);
                            let mine = p.persons.iter().filter(|q| q.my_bus == Some(b.id()));
                            let (mut aboard, mut doors) = (0, 0);
                            for q in mine {
                                aboard += !q.in_world as usize;
                                doors += matches!(
                                    q.mode_ex,
                                    ModeEx::WalkingToBus | ModeEx::WalkingInBusToExit
                                ) as usize;
                            }
                            (waits.count(), aboard, doors)
                        }
                        None => (
                            run.game.pax.waiting.contains(&stop) as usize,
                            run.game.pax.aboard.contains(&b.id().0) as usize,
                            run.game.pax.using.contains(&b.id().0) as usize,
                        ),
                    };
                    log::debug!(
                        "omsi stop t={:.0}: bus {} line {} to {} at stop {} state {}, somebody waits there {}, aboard or wants out {}, at the doors {}",
                        self.time,
                        b.id().0,
                        b.linie,
                        b.terminus,
                        b.next_busstop_id_code,
                        b.at_station,
                        riders.0,
                        riders.1,
                        riders.2,
                    );
                }
            }
            if let Some(p) = run.game.people.as_ref() {
                let walk: Vec<_> = p.persons.iter().filter(|p| p.walks()).collect();
                let foot =
                    run.game.traffic.near.starts[crate::omsi_traffic::TYP_FOOT as usize].len();
                log::debug!(
                        "omsi people t={:.0}: {} of {} walk, {} seen, {} standing, {} footpath starts, passenger density {:.2}; {} stops ({} active, {} places, want {}), modes {:?}, {} buses read; {}",
                        self.time,
                        walk.len(),
                        p.persons.len(),
                        walk.iter().filter(|p| p.renderme).count(),
                        walk.iter().filter(|p| p.act_speed < 0.1).count(),
                        foot,
                        run.game.traffic.dens.act_passenger,
                        p.stops.len(),
                        p.stops.iter().filter(|s| s.active).count(),
                        p.stops
                            .iter()
                            .filter(|s| s.active)
                            .map(|s| s.places.len())
                            .sum::<usize>(),
                        p.stops
                            .iter()
                            .filter(|s| s.active)
                            .map(|s| s.wanted)
                            .sum::<usize>(),
                        {
                            let mut modes = std::collections::BTreeMap::new();
                            for q in p.persons.iter().filter(|q| !q.in_pool()) {
                                *modes.entry(format!("{:?}", q.mode_ex)).or_insert(0) += 1;
                            }
                            modes
                        },
                        run.game.bus_views.len(),
                        p.persons
                            .iter()
                            .filter(|q| q.in_world && !q.in_pool() && q.renderme)
                            .filter(|q| !matches!(q.mode_ex, crate::omsi_traffic::ModeEx::WalkStreet | crate::omsi_traffic::ModeEx::WaitingForBus | crate::omsi_traffic::ModeEx::SittingInBus))
                            .take(12)
                            .map(|p| format!(
                                "{:?} to ({:.0}, {:.0}) stop {:?} bus {:?} at ({:.0}, {:.0}, {:.1}) hdg {:.0} {:.1} m/s x {:.1}",
                                p.mode_ex,
                                p.target.x,
                                p.target.y,
                                p.my_station,
                                p.my_bus.map(|b| b.0),
                                p.pos.x,
                                p.pos.y,
                                p.pos.z,
                                p.heading.to_degrees(),
                                p.act_speed,
                                p.info.path_pos.x
                            ))
                            .collect::<Vec<_>>()
                            .join(" | "),
                    );
            }
            log::debug!(
                "omsi buses t={:.0}: {} made, {} on the road, {} standing at a stop, people wait at {} stops, want out of {} buses, use the doors of {}; {}",
                self.time,
                s.buses.len(),
                on_road.len(),
                on_road.iter().filter(|b| b.at_station != 0).count(),
                run.game.pax.waiting.len(),
                run.game.pax.aboard.len(),
                run.game.pax.using.len(),
                list.join(" | ")
            );
        }
    }

    /// §6.6: the timetable buses on the road as Omsi.exe's people read them this frame;
    /// none before the people have their stops.
    fn omsi_bus_views(&self, run: &mut OmsiRun) -> Vec<BusView> {
        let mut views = Vec::new();
        if !run
            .game
            .people
            .as_ref()
            .is_some_and(|p| !p.stops.is_empty())
        {
            return views;
        }
        for c in &self.cars {
            let id = ActorId(c.id as u32);
            let Some((b, veh)) = run.game.bus_car(id) else {
                continue;
            };
            let turned = run.game.train_car(id) == Some(true);
            let turn = if turned { std::f64::consts::PI } else { 0.0 };
            let cabin = run.cabins.entry(c.id).or_insert_with(|| {
                let parts = crate::people::cabin::train_parts(&c.vehicle);
                let cabin = crate::people::cabin::Cabin::load_train(&parts)?;
                let own = omsi_cabin(&cabin);
                Some((Arc::new(cabin), own))
            });
            let Some((cabin, own)) = cabin.as_ref() else {
                continue;
            };
            let (entry, exit) = crate::people::PeopleSim::doors_open_cabin(&c.vehicle, cabin);
            let open = |doors: &[bool]| {
                let mut out = [0.0; 8];
                for (o, d) in out.iter_mut().zip(doors) {
                    *o = *d as u8 as f32;
                }
                out
            };
            let bb = c.vehicle.ty.def.bounding_box;
            let bb = bb.unwrap_or([2.5, 11.0, 3.0, 0.0, 0.0, 1.5]);
            let terminus = b.terminus.trim();
            views.push(BusView {
                id,
                pose: Pose {
                    pos: veh.pose.pos,
                    heading: veh.pose.heading + turn,
                },
                x_l: bb[3] - bb[0] * 0.5,
                x_r: bb[3] + bb[0] * 0.5,
                veloc: veh.info.veloc,
                pathfixed: b.path_fixed && !b.veh.crashed,
                player: false,
                ai_drives: true,
                rail: veh.info.railroad,
                target: (!terminus.is_empty()).then(|| terminus.to_string()),
                pass_off: terminus
                    .split('#')
                    .next()
                    .filter(|t| !t.is_empty())
                    .map(str::to_string),
                kmcounter: run.odometer.get(&c.id).copied().unwrap_or(0.0) as f64 / 1000.0,
                cabin: own.clone(),
                entries_open: open(&entry),
                exits_open: open(&exit),
                drawn: veh.visible,
            });
        }
        views
    }

    /// Every car takes its vehicle's place on the path, its scripts run on the pedals of
    /// the AI (§3.5).
    fn omsi_cars(&mut self, run: &mut OmsiRun, dt: f32) {
        let lights = self.night;
        let scripts = self.step_scripts;
        let mut released = Vec::new();
        let wires = self.trolley_wires.clone();
        let sitting = run.game.people.as_ref().map(|p| p.sitting());
        let walking = run.game.people.as_ref().map(|p| p.walking());
        for c in &mut self.cars {
            if let (Some(w), true) = (wires.as_ref(), c.vehicle.supports_ai_trolley())
                && let Some(v) = run.game.vehicle(ActorId(c.id as u32))
            {
                c.vehicle.attach_wires(Some(w.clone()));
                super::omsi_wires::throw_switches(w, &run.game.net, v, c.vehicle.position, c.id);
            }
            let on = run
                .game
                .vehicle(ActorId(c.id as u32))
                .and_then(|v| run.game.net.path(v.info.path))
                .is_some_and(|s| !s.crossings.is_empty());
            if run.on_crossing.insert(c.id, on) == Some(true) && !on {
                run.crossed += 1;
            }
            run.lived += dt as f64;
            if let Some(v) = run.game.vehicle(ActorId(c.id as u32)) {
                let net = &run.game.net;
                let key = net.path(v.info.path).and_then(|s| {
                    let tile = net.tiles.get(v.info.path.tile as usize)?;
                    Some(crate::traffic::LaneKey {
                        tile: tile.coord,
                        id: s.parent_id,
                        path: s.parent_path as u16,
                    })
                });
                if let Some(lane) = key.and_then(|k| self.net.find(k, None)) {
                    c.state.lane = lane;
                    c.state.s = 0.0;
                }
                let off = run
                    .game
                    .net
                    .path(v.info.path)
                    .map_or(0.0, |s| (v.info.path_pos.x - s.offset_x).abs());
                let asked = v.info.spurwechsel != 0;
                let e = run.lane_changes.entry(c.id).or_insert((false, None));
                if e.0 && !asked && off > 1.0 {
                    e.1 = Some((0.0, v.info.veloc, v.info.veloc));
                }
                e.0 = asked;
                if let Some((t, v0, low)) = e.1.as_mut() {
                    *t += dt;
                    *low = low.min(v.info.veloc);
                    if off < 0.3 || *t > 60.0 {
                        log::debug!(
                            "omsi lane change of {}: {:.1} s, from {:.0} km/h, slowest {:.0}, now {:.0}, {:.1} m off",
                            c.id,
                            *t,
                            *v0 * 3.6,
                            *low * 3.6,
                            v.info.veloc * 3.6,
                            off
                        );
                        e.1 = None;
                    }
                }
            }
            let station = run.game.bus_car(ActorId(c.id as u32)).map(|(b, _)| {
                let told = if b.id().0 as u64 == c.id {
                    b.at_station
                } else {
                    0
                };
                (
                    b.at_station,
                    told,
                    b.station_side,
                    b.engine,
                    b.next_busstop_id_code,
                    b.delay,
                )
            });
            let sign = run.game.bus_car(ActorId(c.id as u32)).and_then(|(b, _)| {
                let shown = run.sched_shown.get(&c.id);
                (shown.is_none_or(|(l, t)| *l != b.linie || *t != b.terminus))
                    .then(|| (b.linie.clone(), b.terminus.clone()))
            });
            let sheet = run.game.bus_car(ActorId(c.id as u32)).and_then(|(b, _)| {
                let tt = &run.game.schedule.as_ref()?.tt;
                let trip = tt.trips.get(b.trip)?;
                let key = (b.line, b.tour, b.tour_entry, b.trip);
                let new = (run.sched_trip.get(&c.id) != Some(&key)).then(|| {
                    let at = |k, dep| {
                        tt.busstop_time(b.line, b.tour, b.tour_entry, k, dep)
                            .unwrap_or(0.0)
                    };
                    let stops = trip.busstops.iter().enumerate();
                    let stops = stops.map(|(k, s)| {
                        (s.id_code as i64, s.name.clone(), at(k, false), at(k, true))
                    });
                    bus_service::AiTimetable {
                        line: trip.linie.clone(),
                        terminus: trip.target.clone(),
                        stops: stops.collect(),
                    }
                });
                Some((key, new, b.next_busstop))
            });
            let asked = run.game.people.as_ref();
            let asked = asked.and_then(|p| p.buses.get(&ActorId(c.id as u32)));
            let wish = asked.is_some_and(|st| st.haltewunsch);
            let doors = asked.map(|st| {
                let on = |req: &[f32; 8]| req.iter().map(|r| *r > 0.5).collect::<Vec<bool>>();
                crate::people::DoorWants {
                    entry_req: on(&st.entries_req),
                    exit_req: on(&st.exits_req),
                    ..Default::default()
                }
            });
            let loose = c.body.is_loose();
            if loose != run.crashed.contains(&c.id) {
                if loose {
                    run.crashed.insert(c.id);
                } else {
                    run.crashed.remove(&c.id);
                }
                run.game.set_crashed(ActorId(c.id as u32), loose);
            }
            let (slid, spun) = c.body.slide(dt);
            let turned = run.game.train_car(ActorId(c.id as u32)) == Some(true);
            let shown = run
                .game
                .bus_mut(ActorId(c.id as u32))
                .and_then(|b| b.busstop_display.take());
            let Some(v) = run.game.vehicle_mut(ActorId(c.id as u32)) else {
                continue;
            };
            let odometer = run.odometer.entry(c.id).or_insert(0.0);
            *odometer += v.moving.abs();
            if let Some((at, _, side, _, stop, _)) = station {
                let b = c
                    .bus
                    .get_or_insert_with(|| Box::new(BusService::new(Vec::new())));
                b.phase = if at == 1 {
                    Phase::Boarding
                } else {
                    Phase::Running
                };
                if b.stops.front().map(|s| s.id) != Some(stop as i64) {
                    b.stops.clear();
                    b.stops.push_back(bus_service::Stop::from_tuple((
                        0,
                        0.0,
                        0.0,
                        0.0,
                        stop as i64,
                        side as f32,
                    )));
                }
                if let Some((_, terminus)) = &sign {
                    b.terminus = terminus.clone();
                }
            }
            let car = &mut c.vehicle;
            if let (Some(name), Some(i)) = (shown, car.ty.program.str_var("act_busstop")) {
                car.state.str_vars[i as usize] = name;
                car.trigger("ai_scheduled_setbusstop");
            }
            if let Some((key, new, next)) = sheet {
                if let Some(t) = new {
                    t.install(&mut car.host, None);
                    run.sched_trip.insert(c.id, key);
                }
                let last = car.host.tt_stops.len().saturating_sub(1);
                car.host.tt_busstop_index = next.min(last) as i32;
            }
            if let Some((line, terminus)) = sign {
                let hof = car.host.hof.clone();
                crate::timetable_run::set_ai_destination(
                    car,
                    hof.as_deref(),
                    &line,
                    &terminus,
                    &[],
                );
                run.sched_shown.insert(c.id, (line, terminus));
            }
            let (lift, delta) = car.ai_rest_offset();
            let up = (lift - v.params.ai_deltaheight) as f64;
            let (rise, pitch, roll) = crate::ai_motion::on_its_slope(
                v.pose.heading,
                v.pose.pitch,
                v.pose.roll,
                slid,
                spun,
            );
            car.position = v.pose.pos + DVec3::new(slid.x, slid.y, up + rise);
            for axle in &mut car.physics.wheels {
                axle[0].suspension = delta;
                axle[1].suspension = delta;
            }
            let (turn, way) = if turned { (180.0, -1.0) } else { (0.0, 1.0) };
            car.heading = (v.pose.heading.to_degrees() + turn + spun).rem_euclid(360.0);
            car.pitch = way * pitch.to_degrees() as f32;
            car.bank = way * roll.to_degrees() as f32;
            car.physics.controls.throttle = v.pedals.throttle;
            car.physics.controls.brake = v.pedals.brake;
            v.info.emergency = car.has_priority();
            let mut frame = ai_frame(v, *odometer, lights);
            if let Some((_, told, side, engine, _, delay)) = station {
                car.host.tt_delay = delay as f32;
                frame.at_station = told as i32;
                frame.at_station_side = side as f32;
                frame.engine_off |= engine < 0;
            }
            c.state.speed = v.info.veloc;
            c.state.blinker = frame.blinker;
            c.state.braking = frame.brake;
            c.body.steer = frame.steer_deg;
            c.stopped = v.waittime;
            c.script_owed += dt;
            if !scripts || c.script_owed < car.ai_script_period {
                continue;
            }
            if let (Some(doors), Some(Some((cabin, _)))) = (&doors, run.cabins.get(&c.id)) {
                crate::people::PeopleSim::write_door_requests_cabin(car, doors, cabin);
            }
            if let Some(Some((cabin, _))) = run.cabins.get(&c.id) {
                let seats = sitting
                    .as_ref()
                    .and_then(|s| s.get(&ActorId(c.id as u32)))
                    .map_or(&[][..], |s| s);
                car.host.humans_on_seat =
                    crate::people::cabin::seat_numbers(&cabin.seats, seats.iter().copied());
                let links = walking
                    .as_ref()
                    .and_then(|w| w.get(&ActorId(c.id as u32)))
                    .map_or(&[][..], |w| w);
                let on = |&(prev, a, b): &(Option<usize>, usize, usize)| {
                    let before = prev.and_then(|p| cabin.link_of(p, a));
                    cabin.link_of(a, b).map(|l| (l, before))
                };
                car.host.humans_on_path_link = cabin.script_counts(links.iter().filter_map(on));
            }
            if wish {
                car.trigger("int_haltewunsch");
            }
            car.update_ai(std::mem::take(&mut c.script_owed), &frame);
            let (drive, brake) = car.ai_path_forces();
            let mass =
                car.ty.def.mass_kg() + car.trailers.iter().map(|t| t.ty.def.mass_kg()).sum::<f32>();
            v.forces = Some(Forces { drive, brake, mass });
            if station.is_some_and(|s| s.1 < 0) && car.station_released() {
                released.push(ActorId(c.id as u32));
            }
        }
        self.couple_train_cables(run);
        for id in released {
            if let Some(b) = run.game.bus_mut(id) {
                b.at_station = 0;
            }
        }
        let cars: hashbrown::HashSet<u64> = self.cars.iter().map(|c| c.id).collect();
        for b in run.game.schedule.iter_mut().flat_map(|s| &mut s.buses) {
            if b.at_station < 0 && !cars.contains(&(b.id().0 as u64)) {
                b.at_station = 0;
            }
        }
    }

    /// The control cables between the cars of every AI train, as Omsi.exe runs them for all
    /// vehicles (0x7d4148, 0x7d4270): only the leading car is told that the train stands at a
    /// station and on which side, and the others open their doors by the cable.
    fn couple_train_cables(&mut self, run: &OmsiRun) {
        let buses = run.game.schedule.iter().flat_map(|s| &s.buses);
        let trains = buses.filter_map(|b| Some((b.id(), b.train.as_ref()?)));
        for (lead, train) in trains.filter(|(_, t)| !t.tail.is_empty()) {
            let tail = train.tail.iter().take_while(|c| c.veh.lost.is_none());
            let ids = std::iter::once((lead, train.lead.reversed))
                .chain(tail.map(|c| (c.veh.info.id, c.state.reversed)));
            let cars: Vec<(usize, bool)> = ids
                .map_while(|(id, turned)| {
                    let k = self.cars.iter().position(|c| c.id == id.0 as u64)?;
                    Some((k, turned))
                })
                .collect();
            let coupled: Vec<_> = cars
                .iter()
                .map(|&(k, turned)| (&self.cars[k].vehicle, turned))
                .collect();
            let wires = crate::vehicle::train_wires(&coupled);
            for (&(k, _), values) in cars.iter().zip(wires) {
                self.cars[k].vehicle.set_train_wires(values);
            }
        }
    }

    /// A car whose place comes from outside this traffic's own step (a LAN host's car on a
    /// client, a vehicle of `omsi_traffic`), standing where `vehicle` stands.
    pub fn push_outside_car(
        &mut self,
        id: u64,
        vehicle: VehicleInstance,
        bus: Option<Box<BusService>>,
    ) -> usize {
        let ty = vehicle.ty.clone();
        let (front, rear, half_width) = extents(&ty, 4.5);
        let mut state = AiState::new(0, 0.0, id);
        state.front = front;
        state.rear = rear;
        state.length = front + rear;
        state.veh_type = if bus.is_some() {
            -1
        } else {
            ty.def.ai_veh_type
        };
        let kind = if ty.def.is_rail() {
            MotionKind::Rail
        } else {
            MotionKind::Road
        };
        let body = AiBody::new(&ty.def, kind);
        self.cars.push(AiCar {
            id,
            state,
            vehicle,
            body,
            stopped: 0.0,
            lead_car: None,
            ignore_lead: None,
            crawl: 0.0,
            progress: (0.0, 0.0),
            bus,
            half_width,
            yielding: false,
            exit_wait: false,
            light_hold: false,
            since_player_at_light: f32::MAX,
            reserved: Vec::new(),
            amber: None,
            passing: None,
            gone: false,
            fresh: 0.0,
            merge_after: None,
            holding: None,
            why: ("", 0.0),
            held: false,
            geo_block: None,
            lead_info: None,
            junction_why: String::new(),
            wait_at: None,
            seed: 0,
            scheme: None,
            squeeze: None,
            pass_room: 0.0,
            pass_retry: 0.0,
            light_at: None,
            pull_out: 0.0,
            rail_trail: Default::default(),
            ai_secs: 0.0,
            script_owed: 0.0,
            consist_reversed: false,
            waits_on: None,
            yield_to: None,
            yield_pass: f32::MIN,
            tail_claims: Vec::new(),
            tail: 0.0,
            exit_claim: None,
            courtesy: false,
            park: None,
        });
        self.cars.len() - 1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_week_has_three_kinds_of_day() {
        assert_eq!(day_kind(0), DayKind::Weekday);
        assert_eq!(day_kind(4), DayKind::Weekday);
        assert_eq!(day_kind(5), DayKind::Saturday);
        assert_eq!(day_kind(6), DayKind::Sunday);
    }

    #[test]
    fn the_scripts_are_told_the_side_the_vehicle_indicates() {
        assert_eq!(script_blinker(0), 0);
        assert_eq!(script_blinker(2), 1);
        assert_eq!(script_blinker(3), 2);
    }
}

#[cfg(test)]
mod grip_tests {
    use super::path_grip;
    use crate::vehicle::GroundWeather;

    #[test]
    fn the_traffic_s_grip_is_the_weather_s_on_omsi_s_fixed_surface() {
        assert_eq!(path_grip(None), 0.85);
        let soaked = GroundWeather {
            temperature: 15.0,
            raining: true,
            ground_moisture: 255.0,
            standing_water: 255.0,
            snow_on_road: false,
        };
        assert_eq!(path_grip(Some(soaked)), 0.73);
    }
}

#[cfg(test)]
mod room_tests {
    use super::super::body_tests::{Fixture, traffic};
    use super::*;
    use crate::omsi_traffic::game_tests::tile;

    /// Joining a network room and leaving it: the traffic comes back with the tiles that
    /// came meanwhile, and without the vehicles it had.
    #[test]
    fn the_traffic_runs_again_after_a_room_is_left() {
        let f = Fixture::new();
        let mut t = traffic(&f, Default::default());
        let inbox: Arc<Inbox<TileChange>> = Default::default();
        t.start_omsi(OmsiStart {
            lht: false,
            map_version: 14,
            road_curve: Vec::new(),
            passenger_curve: Vec::new(),
            max_parked: 0,
            seed: 1,
            realrail: false,
            routes: Vec::new(),
            tile_order: (-1..2).map(|k| (0, k)).collect(),
            inbox: inbox.clone(),
        });
        let loaded = |run: &OmsiRun, k: i32| {
            run.game
                .net
                .tile_at((0, k))
                .is_some_and(|t| run.game.net.tile_loaded(t))
        };
        inbox.push(TileChange::Loaded(tile(0)));
        t.tick(0.02, None);
        assert!(loaded(t.omsi.as_ref().unwrap(), 0));

        t.mirror = true;
        t.rest_omsi();
        assert!(t.omsi.is_none());
        inbox.push(TileChange::Loaded(tile(1)));
        t.tick(0.02, None);
        assert!(t.omsi_tiles_at_rest());

        t.mirror = false;
        t.wake_omsi();
        let run = t.omsi.as_ref().expect("the traffic runs again");
        assert!(loaded(run, 0) && loaded(run, 1));
        assert!(run.game.traffic.vehicles.is_empty() && run.wanted.is_empty());
        assert!(!t.omsi_tiles_at_rest());
    }
}

#[cfg(test)]
mod kind_tests {
    use super::super::body_tests::{Fixture, traffic};
    use super::*;

    /// A train stays one when the traffic makes its car: it is drawn as one on the maps
    /// and nothing knocks it off its rails.
    #[test]
    fn a_car_made_for_the_traffic_keeps_the_kind_of_its_file() {
        for (file, rail, veh_type) in [
            ("[type]\n2\n[model]\nmodel.cfg\n", true, 0),
            ("[model]\nmodel.cfg\n[ai_veh_type]\n3\n", false, 3),
        ] {
            let mut f = Fixture::new();
            let path = f.ty.def.path.clone();
            std::fs::write(&path, file).unwrap();
            f.ty = Arc::new(VehicleType::load_ai(path.parent().unwrap(), &path).unwrap());
            let mut t = traffic(&f, Default::default());
            let made = |bus| {
                let host = crate::VehicleHost::new(crate::SimClock::default());
                (VehicleInstance::new(f.ty.clone(), host), bus)
            };
            let (vehicle, bus) = made(None);
            let i = t.push_outside_car(1, vehicle, bus);
            assert_eq!(t.cars[i].is_rail(), rail, "{file}");
            assert_eq!(t.cars[i].state.veh_type, veh_type, "{file}");
            let (vehicle, bus) = made(Some(Box::new(BusService::new(Vec::new()))));
            let i = t.push_outside_car(2, vehicle, bus);
            assert_eq!(t.cars[i].state.veh_type, -1, "{file}");
        }
    }
}
