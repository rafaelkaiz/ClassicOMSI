//! The traffic that follows Omsi.exe (`crate::omsi_traffic`, docs/OMSI_TRAFFIC.md) run in
//! place of this one's own step (`--omsi-traffic`): its vehicles are given to the game as
//! cars of `TrafficSim::cars`, placed from outside as a LAN client's copies are, so their
//! pictures, sounds and scripts are the ones every AI car has.

use super::*;
use crate::handover::Inbox;
use crate::omsi_traffic::{
    ActorId, DayKind, Forces, FrameChanges, Game, ListedGroup, ListedVehicle, PaiMode, PlayerBody,
    Settings, Setup, Tick, TileChange, Vehicle as OmsiVehicle, VehicleParams, lists,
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

/// What the map and the options give the traffic of Omsi.exe when a session starts.
pub struct OmsiStart {
    pub lht: bool,
    pub map_version: u32,
    pub road_curve: Vec<(f32, f32)>,
    pub passenger_curve: Vec<(f32, f32)>,
    /// `[AIMaxCountParked]`, per cent.
    pub max_parked: i32,
    pub seed: u32,
    /// Where the world hands over the tiles that come and go.
    pub inbox: Arc<Inbox<TileChange>>,
}

pub struct OmsiRun {
    pub game: Game,
    inbox: Arc<Inbox<TileChange>>,
    /// The vehicles made that have no car yet: id and model (its place in
    /// `TrafficSim::types`), oldest first.
    pub wanted: Vec<(u64, usize)>,
    odometer: HashMap<u64, f32>,
    /// The crossing object of each light program of `TrafficSim::lights`, by its number.
    objects: Vec<i64>,
    report_in: f32,
    made: u64,
    gone: u64,
    /// Vehicles that left a crossing's paths, and the seconds all vehicles lived.
    crossed: u64,
    on_crossing: HashMap<u64, bool>,
    lived: f64,
}

impl OmsiRun {
    pub fn new(game: Game, inbox: Arc<Inbox<TileChange>>) -> OmsiRun {
        OmsiRun {
            game,
            inbox,
            wanted: Vec::new(),
            odometer: HashMap::new(),
            objects: Vec::new(),
            report_in: 0.0,
            made: 0,
            gone: 0,
            crossed: 0,
            on_crossing: HashMap::new(),
            lived: 0.0,
        }
    }

    /// §4.3: `TrafficLightPhase` and `TrafficLightApproach` for the lamps of light `li` of
    /// the crossing with program number `c`.
    pub fn light_vars(&self, c: usize, li: usize) -> (f32, f32) {
        let vars = self.objects.get(c).map(|o| self.game.lamp(*o, li));
        vars.map_or((0.0, 0.0), |v| (v.phase, v.approach))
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
        }
        gone
    }
}

/// §2.1: the day the group curves go by.
pub fn day_kind(weekday: i32, holiday: bool) -> DayKind {
    match weekday {
        _ if holiday => DayKind::Sunday,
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
        blinker: script_blinker(v.info.blinker),
        brake: v.brake_light,
        lights,
        at_station: 0,
        at_station_side: 0.0,
        priority_warning: false,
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
        log::info!(
            "omsi traffic: {} vehicle files in {} groups, at most {} vehicles, factor {:.0} %",
            vehicles.len(),
            veh_groups.len(),
            self.target,
            self.unsched_factor * 100.0
        );
        let game = Game::new(Setup {
            lht: start.lht,
            map_version: start.map_version,
            settings: Settings {
                max_random: self.target as u32,
                unsched_factor: self.unsched_factor * 100.0,
                max_parked: start.max_parked,
            },
            road_curve: start.road_curve,
            passenger_curve: start.passenger_curve,
            ailist,
            groups: veh_groups,
            seed: start.seed,
        });
        self.omsi = Some(Box::new(OmsiRun::new(game, start.inbox)));
    }

    /// The step of a frame with Omsi.exe's traffic: the frame's own time, not fixed steps.
    pub(super) fn omsi_tick(&mut self, dt: f32, player: Option<PlayerBox>) {
        self.time += dt;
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
            run.game.centre = eye.or(run.game.centre);
        }
        let tick = Tick {
            now: self.time as f64,
            dt: dt.min(0.2),
            hour: (self.day_time / 3600.0).rem_euclid(24.0) as f32,
            day: day_kind(self.weekday, self.holidays.0),
            mue: path_grip(self.ground_weather),
        };
        let changes = run.game.step(&tick, body.as_ref());
        for id in run.take(changes) {
            if self.take_off_id(id, Removal::Finished).is_some() {
                self.retired.push(id);
            }
        }
        self.omsi_cars(&mut run, dt);
        run.report_in -= dt;
        if run.report_in <= 0.0 {
            run.report_in = REPORT_EVERY;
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
            log::info!(
                "omsi traffic t={:.0}: {}; {} made, {} gone, {} cars drawn",
                self.time,
                run.game.report(),
                run.made,
                run.gone,
                self.cars.len()
            );
            if log::log_enabled!(log::Level::Debug) && (self.time as u32) % 300 < 10 {
                log::debug!("omsi traffic: {}", run.game.loose_ends());
            }
            log::info!(
                "omsi measure t={:.0}: {}; {} left a crossing; mean life {:.0} s",
                self.time,
                run.game
                    .measure(path_grip(self.ground_weather), self.time as f64),
                run.crossed,
                run.lived / run.gone.max(1) as f64
            );
        }
        self.omsi = Some(run);
    }

    /// Every car takes its vehicle's place on the path, its scripts run on the pedals of
    /// the AI (§3.5).
    fn omsi_cars(&mut self, run: &mut OmsiRun, dt: f32) {
        let lights = self.night;
        let scripts = self.step_scripts;
        for c in &mut self.cars {
            let on = run
                .game
                .vehicle(ActorId(c.id as u32))
                .and_then(|v| run.game.net.path(v.info.path))
                .is_some_and(|s| !s.crossings.is_empty());
            if run.on_crossing.insert(c.id, on) == Some(true) && !on {
                run.crossed += 1;
            }
            run.lived += dt as f64;
            let Some(v) = run.game.vehicle_mut(ActorId(c.id as u32)) else {
                continue;
            };
            let odometer = run.odometer.entry(c.id).or_insert(0.0);
            *odometer += v.moving.abs();
            let car = &mut c.vehicle;
            let (lift, delta) = car.ai_rest_offset();
            let up = (lift - v.params.ai_deltaheight) as f64;
            car.position = v.pose.pos + DVec3::new(0.0, 0.0, up);
            for axle in &mut car.physics.wheels {
                axle[0].suspension = delta;
                axle[1].suspension = delta;
            }
            car.heading = v.pose.heading.to_degrees().rem_euclid(360.0);
            car.pitch = v.pose.pitch.to_degrees() as f32;
            car.bank = v.pose.roll.to_degrees() as f32;
            car.physics.controls.throttle = v.pedals.throttle;
            car.physics.controls.brake = v.pedals.brake;
            let frame = ai_frame(v, *odometer, lights);
            c.state.speed = v.info.veloc;
            c.state.blinker = frame.blinker;
            c.state.braking = frame.brake;
            c.body.steer = frame.steer_deg;
            c.stopped = v.waittime;
            c.script_owed += dt;
            if !scripts || c.script_owed < car.ai_script_period {
                continue;
            }
            car.update_ai(std::mem::take(&mut c.script_owed), &frame);
            let (drive, brake) = car.ai_path_forces();
            let mass =
                car.ty.def.mass_kg() + car.trailers.iter().map(|t| t.ty.def.mass_kg()).sum::<f32>();
            v.forces = Some(Forces { drive, brake, mass });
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
        let body = AiBody::new(&ty.def, MotionKind::Road);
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
            sideways: Default::default(),
            yield_pass: f32::MIN,
            tail_claims: Vec::new(),
            tail: 0.0,
            exit_claim: None,
            holds: Vec::new(),
            courtesy: false,
            horn: Default::default(),
            make_way: None,
            park: None,
            guard: Default::default(),
        });
        self.cars.len() - 1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_holiday_counts_as_a_sunday() {
        assert_eq!(day_kind(0, false), DayKind::Weekday);
        assert_eq!(day_kind(4, false), DayKind::Weekday);
        assert_eq!(day_kind(5, false), DayKind::Saturday);
        assert_eq!(day_kind(6, false), DayKind::Sunday);
        assert_eq!(day_kind(2, true), DayKind::Sunday);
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
