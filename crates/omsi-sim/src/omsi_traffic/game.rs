//! The traffic as the game runs it: the network built from the tiles the world loads, the
//! lights, the random road traffic and the player's vehicle, stepped once a frame in
//! Omsi.exe's order (docs/OMSI_TRAFFIC.md §4.4, §2.3, §3.6, §4.5).

use glam::{DVec2, DVec3};
use hashbrown::HashMap;
use omsi_geometry::SplineCurve;
use omsi_map::MapRule;
use omsi_scenery::{SceneryObject, Spline};

use super::ailist::{AiGroup, AiList};
use super::bodies::UserVehicle;
use super::bus::{Bus, Passengers, ScriptVars, VehicleScript};
use super::density::{DayKind, Settings, VehGroup};
use super::drive::{Env, Vehicle, player_look};
use super::lights::{LampLink, LampVars, LightProgram, Lights};
use super::network::{
    Network, ObjectGround, ObjectPathSpec, SplinePathSpec, deform_specs, object_specs, spline_specs,
};
use super::passengers::{BusView, NoTickets, PeopleFrame};
use super::path::{PathId, TYP_ROAD};
use super::people::People;
use super::place::{ActorId, Driver, PathInfo, Pose};
use super::rail::RouteSpec;
use super::schedule::{SchedFrame, Schedule};
use super::spawn::{Frame, MainBody, Traffic};
use super::speed::{kurven_a_max_driving, max_speed, planned};
use super::stops::{Stop, TourVehicle, WaitPlace};
use super::timetable::Today;
use super::vehicle::{DelphiRandom, VehicleParams};

mod lists;
mod measure;

pub use lists::{ListedGroup, ListedVehicle, lists};

/// The edge of a map tile (m).
pub const TILE: f64 = 300.0;
/// The `IDCode` the player's vehicle has on the network; random traffic counts from 1.
pub const PLAYER_ID: ActorId = ActorId(0);
/// The people's `IDCode`s start here: above the random vehicles, below the timetable's.
pub const PEOPLE_FIRST_ID: u32 = 0x2000_0000;
/// The other players of a network session are bodies with ids from here, by their number.
pub const GUEST_FIRST_ID: u32 = 0x1E00_0000;
/// Among the guests' numbers: the parts coupled behind the vehicles of the AI (the rear of
/// an articulated bus). They stand on the paths for the others and look at nothing.
pub const TRAILING_PARTS: std::ops::Range<u32> = 0x00C0_0000..0x00E0_0000;
/// How far beside a path's edge, and above or below it, a body still counts as on it (m).
const ON_PATH_SIDE: f32 = 0.5;
const ON_PATH_HEIGHT: f64 = 4.0;

/// One spline segment of a tile, as the network takes it (§1.3).
#[derive(Debug, Clone)]
pub struct SplineInput {
    pub id: i64,
    pub curve: SplineCurve,
    pub mirror: bool,
    pub paths: Vec<SplinePathSpec>,
    pub rail_enh: Vec<(usize, super::bogie::RailEnh)>,
    pub rules: Vec<MapRule>,
}

impl SplineInput {
    /// The segment `s` of spline type `def` on a tile whose corner is `origin`.
    pub fn new(s: &omsi_map::MapSpline, def: &Spline, origin: DVec2) -> SplineInput {
        SplineInput {
            id: s.id as i64,
            curve: SplineCurve::from_map(s, origin).with_sli(def),
            mirror: s.mirror,
            paths: spline_specs(def),
            rail_enh: def
                .rail_enh
                .iter()
                .map(|e| (e.path, super::bogie::RailEnh::from_values(&e.values)))
                .collect(),
            rules: s.rules.clone(),
        }
    }
}

/// One placed object of a tile: its paths, its light program (§4.3) and, for a lamp, the
/// object its `[varparent]` names with its first string variable.
#[derive(Debug, Clone)]
pub struct ObjectInput {
    pub id: i64,
    pub pos: DVec3,
    pub heading_deg: f64,
    pub paths: Vec<ObjectPathSpec>,
    pub rules: Vec<MapRule>,
    pub program: Option<LightProgram>,
    pub lamp: Option<(i64, String)>,
    /// §8.2: a switch.
    pub switch: bool,
    /// `[surface]`: people on its paths stand on its faces (§6.4).
    pub surface: bool,
}

impl ObjectInput {
    /// None for an object the traffic has no use for. `ground` is what the object's paths
    /// are laid on (§1.3): its height deformation mesh and the tilt the map places it with.
    pub fn new(
        id: i64,
        sco: &SceneryObject,
        pos: DVec3,
        heading_deg: f64,
        rules: &[MapRule],
        var_parent: Option<i64>,
        strings: &[String],
        ground: Option<ObjectGround<'_>>,
    ) -> Option<ObjectInput> {
        let lamp = var_parent.zip(strings.first().cloned());
        let program = LightProgram::from_sco(sco);
        if sco.paths.is_empty() && lamp.is_none() && program.is_none() {
            return None;
        }
        let mut paths = object_specs(sco);
        if let Some(ground) = ground {
            deform_specs(&mut paths, ground);
        }
        Some(ObjectInput {
            id,
            pos,
            heading_deg,
            paths,
            rules: rules.to_vec(),
            program,
            lamp,
            switch: sco.switch.is_some() || sco.path_switch_dir.iter().any(|d| d.is_some()),
            surface: sco.surface,
        })
    }
}

/// A route of `signalroutes.cfg` (§8.3): its paths, each the path `2` of the spline or
/// object `1` on the tile at `0`; the speed limit and the direction, open when the file has 255.
#[derive(Debug, Clone, Default)]
pub struct RouteInput {
    /// `[signal]`: the object and the number of its signal.
    pub signal: (i64, i32),
    /// `[distsignal]` and `[nextsignal]`: the objects.
    pub dist_signal: Option<i64>,
    pub next_signal: Option<i64>,
    pub entries: Vec<((i32, i32), i64, u32)>,
    pub speedlimit: f32,
    pub reverse: Option<bool>,
}

/// What a tile brings the traffic each time the world places it.
#[derive(Debug, Clone, Default)]
pub struct TileInput {
    pub coord: (i32, i32),
    /// The tile's south-west corner in the world.
    pub origin: DVec2,
    pub splines: Vec<SplineInput>,
    pub objects: Vec<ObjectInput>,
    /// `renderMe` (§3.10): the tile is one of those being drawn. OMSI loads the tiles up to
    /// max(2, neighbour tiles) from the player's and draws those up to the neighbour tiles.
    pub drawn: bool,
}

/// A tile came or went.
#[derive(Debug, Clone)]
pub enum TileChange {
    Loaded(TileInput),
    Unloaded((i32, i32)),
    /// A loaded tile is no longer drawn; its paths and vehicles stay.
    Undrawn((i32, i32)),
}

impl VehicleParams {
    /// §3.1: the values of a vehicle file as `TRoadVehicleInst` sets them up
    /// (0x7cf2f4..0x7cf642). `front`, `rear` and `half_width` are the body's box from its
    /// origin. The point that follows the path is the file's first axle (the origin for a
    /// vehicle on bogies or without axles), the box is measured from it and is 0.1 m wider
    /// on either side, and the radius is taken about `[rot_pnt_long]` with its sign as read.
    pub fn from_file(
        def: &omsi_vehicle::Vehicle,
        (front, rear, half_width): (f32, f32, f32),
    ) -> VehicleParams {
        let pivot = match def.axles.first() {
            Some(axle) if def.boogies.is_none() => axle.long,
            _ => 0.0,
        };
        let rot = def.rot_pnt_long;
        let side = half_width + 0.1;
        let (z_b, z_f) = (-rear - pivot, front - pivot);
        let radius = side.hypot(z_b + rot).max(side.hypot(z_f + rot));
        let car = VehicleParams::car();
        let brake = def.ai_brake_performance;
        let (rowdy_min, rowdy_max) = def.rowdy_factor.unwrap_or((0.0, 0.0));
        VehicleParams {
            vehtype: match def.kind {
                omsi_vehicle::VehicleKind::Bus => 0,
                omsi_vehicle::VehicleKind::Other(t) => t.clamp(0, 255) as u8,
            },
            ai_veh_type: def.ai_veh_type.clamp(0, 255) as u8,
            x_l: -side,
            x_r: side,
            z_b,
            z_f,
            drehpunkt: pivot,
            lenkhebel: pivot - rot,
            front,
            rot_pnt_long: rot,
            radius,
            ai_deltaheight: def.ai_delta_height,
            inv_min_radius: if def.inv_min_turn_radius > 0.0 {
                def.inv_min_turn_radius
            } else {
                car.inv_min_radius
            },
            rowdy_factor_min: rowdy_min,
            rowdy_factor_max: rowdy_max,
            ai_brake_a_std: brake.map_or(car.ai_brake_a_std, |b| b[0]),
            ai_brake_a_rowvar: brake.map_or(car.ai_brake_a_rowvar, |b| b[1]),
            ai_brake_mue_exploit: brake.map_or(car.ai_brake_mue_exploit, |b| b[2]),
            ai_brake_final: brake.map_or(car.ai_brake_final, |b| b[3]),
            ai_brake_stoppointoffset: brake.map_or(0.0, |b| b[4]),
            stop_inset: half_width,
            ..car
        }
    }
}

/// What the map and the options give the traffic when it is made.
#[derive(Debug, Clone)]
pub struct Setup {
    pub lht: bool,
    pub map_version: u32,
    pub settings: Settings,
    /// `[trafficdensity_road]` and `[trafficdensity_passenger]` of the map: (hour, factor).
    pub road_curve: Vec<(f32, f32)>,
    pub passenger_curve: Vec<(f32, f32)>,
    pub ailist: AiList,
    pub groups: Vec<VehGroup>,
    pub seed: u32,
    /// `[realrail]` of `global.cfg` and the map's signal routes (§8.2, §8.3).
    pub realrail: bool,
    pub routes: Vec<RouteInput>,
}

/// The vehicle the player drives, as the traffic takes it each frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayerBody {
    /// The middle of its box.
    pub centre: DVec3,
    pub heading_deg: f64,
    pub half_length: f32,
    pub half_width: f32,
    /// Forward speed (m/s).
    pub speed: f32,
    /// 0 none, 1 left, 2 right, 3 both.
    pub blinker: u8,
    /// The headlights are flashed (§3.6).
    pub light_horn: bool,
    /// Its script's `TrafficPriority`: an emergency vehicle.
    pub emergency: bool,
}

/// The clock of one frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tick {
    /// The simulation clock (s) and the frame's time (s).
    pub now: f64,
    pub dt: f32,
    /// The time of day (hours) and the kind of day (§2.1).
    pub hour: f32,
    pub day: DayKind,
    pub holiday: bool,
    /// `PAI_MaxMue`.
    pub mue: f32,
}

/// What a frame changed in the list of random vehicles.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FrameChanges {
    pub made: Vec<ActorId>,
    pub gone: Vec<ActorId>,
}

#[derive(Debug, Clone)]
pub struct Game {
    pub net: Network,
    pub lights: Lights,
    pub traffic: Traffic,
    pub rng: DelphiRandom,
    pub frame: u32,
    road_curve: Vec<(f32, f32)>,
    passenger_curve: Vec<(f32, f32)>,
    origins: HashMap<(i32, i32), DVec2>,
    object_tile: HashMap<i64, u32>,
    lamps: HashMap<u32, Vec<(i64, String)>>,
    tied: usize,
    changed: bool,
    /// Tiles placed again while loaded.
    pub repeats: u32,
    routes: Vec<RouteInput>,
    /// Where the traffic lives round: the player's vehicle, or the camera without one.
    pub centre: Option<DVec3>,
    /// `TProgMan.mapcamTargetPos` while the map camera is the view: it is the centre then.
    pub map_camera: Option<DVec3>,
    pub player: Option<PathInfo>,
    /// The vehicles of the other players of a network session, by player.
    pub guests: Vec<(u32, PlayerBody)>,
    guests_on: Vec<ActorId>,
    known: hashbrown::HashSet<ActorId>,
    /// The timetable vehicles (part 5), once the map's timetable was given.
    pub schedule: Option<Schedule>,
    /// The day the clock is on, for the timetable.
    pub today: Option<Today>,
    pub pax: StopWishes,
    /// The people (part 6), once the game said how many there are.
    pub people: Option<People>,
    people_fill: bool,
    /// The trains as the people read them this frame, given before the step.
    pub bus_views: Vec<BusView>,
    /// The vehicles the players drive on tours of the timetable.
    pub player_calls: Vec<TourVehicle>,
    buses_known: hashbrown::HashSet<ActorId>,
    trains_turned: HashMap<ActorId, bool>,
    /// The passengers' curve of `extended_trafficdens.txt` now, in place of the map's.
    pub extended_passenger: Option<f32>,
    /// The loaded tiles that are not drawn (§3.10): a vehicle on one is not `visible_logical`.
    undrawn: hashbrown::HashSet<u32>,
    closed_before: HashMap<PathId, u8>,
}

impl Game {
    pub fn new(setup: Setup) -> Game {
        let mut net = Network::new();
        net.lht = setup.lht;
        net.rail.realrail = setup.realrail;
        Game {
            net,
            routes: setup.routes,
            lights: Lights::new(),
            traffic: Traffic::new(
                setup.settings,
                setup.map_version,
                setup.groups,
                setup.ailist,
            ),
            rng: DelphiRandom::new(setup.seed),
            frame: 0,
            road_curve: setup.road_curve,
            passenger_curve: setup.passenger_curve,
            origins: HashMap::new(),
            object_tile: HashMap::new(),
            lamps: HashMap::new(),
            closed_before: HashMap::new(),
            tied: 0,
            changed: false,
            repeats: 0,
            centre: None,
            map_camera: None,
            player: None,
            guests: Vec::new(),
            guests_on: Vec::new(),
            known: Default::default(),
            schedule: None,
            today: None,
            pax: StopWishes::default(),
            people: None,
            people_fill: false,
            bus_views: Vec::new(),
            player_calls: Vec::new(),
            buses_known: Default::default(),
            trains_turned: HashMap::new(),
            extended_passenger: None,
            undrawn: Default::default(),
        }
    }

    /// §1.3, §4.3: a tile's paths and light programs come, or go with it (§2.5). A tile the
    /// world places again while it is loaded brings nothing new: its vehicles and the
    /// clocks of its lights stay.
    pub fn apply(&mut self, change: TileChange) {
        match change {
            TileChange::Loaded(input) => {
                let loaded = self.net.tile_at(input.coord);
                if let Some(t) = loaded.filter(|t| self.net.tile_loaded(*t)) {
                    self.repeats += 1;
                    if input.drawn {
                        self.undrawn.remove(&t);
                    }
                    return;
                }
                let drawn = input.drawn;
                let tile = self.net.tile(input.coord);
                self.load(input);
                if drawn {
                    self.undrawn.remove(&tile);
                } else {
                    self.undrawn.insert(tile);
                }
            }
            TileChange::Unloaded(coord) => self.unload(coord),
            TileChange::Undrawn(coord) => {
                if let Some(t) = self.net.tile_at(coord).filter(|t| self.net.tile_loaded(*t)) {
                    self.undrawn.insert(t);
                }
                return;
            }
        }
        self.changed = true;
    }

    /// Whether the tile at `coord` is loaded and one of those being drawn (§3.10).
    pub fn tile_drawn(&self, coord: (i32, i32)) -> bool {
        self.net
            .tile_at(coord)
            .is_some_and(|t| self.net.tile_loaded(t) && !self.undrawn.contains(&t))
    }

    fn load(&mut self, input: TileInput) {
        let tile = self.net.tile(input.coord);
        self.origins.insert(input.coord, input.origin);
        self.lights.clear_tile(tile);
        for s in input.splines {
            let ids = self
                .net
                .add_spline(tile, s.id, s.curve, s.mirror, &s.paths, &s.rules);
            for (path, enh) in s.rail_enh {
                if let Some(p) = ids.get(path).and_then(|id| self.net.path_mut(*id)) {
                    p.rail_enh = Some(enh);
                }
            }
        }
        let mut lamps = Vec::new();
        for o in input.objects {
            if let Some(p) = &o.program {
                self.lights.add_object(tile, o.id, p);
                self.object_tile.insert(o.id, tile);
            }
            let ids = self.net.add_object_scaled(
                tile,
                o.id,
                (
                    o.pos,
                    o.heading_deg,
                    omsi_map::world_tile_scale(input.coord.1),
                ),
                &o.paths,
                &o.rules,
                o.program.as_ref(),
            );
            let group = ids.first().and_then(|p| self.net.path(*p)).map(|s| s.group);
            if let (true, Some(g)) = (o.surface, group) {
                self.net.set_surfaced(g);
            }
            if let Some(group) = group.filter(|_| o.switch) {
                self.net.add_switch(group);
            }
            lamps.extend(o.lamp);
        }
        self.lamps.insert(tile, lamps);
    }

    fn unload(&mut self, coord: (i32, i32)) {
        let Some(tile) = self.net.tile_at(coord) else {
            return;
        };
        if !self.net.tile_loaded(tile) {
            return;
        }
        self.traffic.tile_unloading(&mut self.net, tile);
        if let Some(p) = self.people.as_mut() {
            p.tile_unloading(&mut self.net, tile);
        }
        if let Some(s) = self.schedule.as_mut() {
            s.tile_unloading(&mut self.net, tile);
        }
        self.undrawn.remove(&tile);
        self.net.unload_tile(tile);
        self.lights.clear_tile(tile);
        self.lamps.remove(&tile);
        self.object_tile.retain(|_, t| *t != tile);
    }

    /// §1.4, §4.3 after tiles came or went: the paths are joined again, the densities and
    /// path starts follow, and every lamp is tied to its light. Returns whether it ran.
    pub fn settle(&mut self) -> bool {
        if !std::mem::take(&mut self.changed) {
            return false;
        }
        self.net.post_calc();
        self.relink_routes();
        self.traffic.network_changed(&self.net);
        if let Some(p) = self.people.as_mut() {
            p.network_changed(&self.net);
        }
        if let Some(s) = self.schedule.as_mut() {
            s.network_changed(&self.net);
        }
        self.tied = 0;
        for (parent, first) in self.lamps.values().flatten() {
            let Some(&tile) = self.object_tile.get(parent) else {
                continue;
            };
            let link: Option<LampLink> = self.lights.tie_lamp(tile, *parent, Some(first));
            self.tied += link.is_some() as usize;
        }
        true
    }

    /// §8.3: the map's routes on the paths that are loaded now.
    fn relink_routes(&mut self) {
        if self.routes.is_empty() {
            return;
        }
        let nowhere = super::timetable::NO_PATH;
        let mut specs = Vec::with_capacity(self.routes.len());
        for r in &self.routes {
            let find = |(coord, parent, path): &((i32, i32), i64, u32)| {
                let tile = self.net.tile_at(*coord)?;
                self.net.find_path(tile, *parent, *path)
            };
            specs.push(RouteSpec {
                entries: r
                    .entries
                    .iter()
                    .map(|e| find(e).unwrap_or(nowhere))
                    .collect(),
                speedlimit: r.speedlimit,
                reverse: r.reverse,
                excludes: Vec::new(),
            });
        }
        let signals: Vec<_> = self.routes.iter().map(|r| r.signal).collect();
        self.net.relink_routes(&specs, &signals);
    }

    /// What the signals of the routes show (§8.4): the number of the route's `[signal]`
    /// while the route is open, stop (0) otherwise (0x6918a9..0x6919ea).
    pub fn signal_aspects(&self) -> Vec<(i64, f32)> {
        self.routes
            .iter()
            .zip(&self.net.rail.routes)
            .map(|(input, route)| {
                let go = input.signal.1 as f32;
                (input.signal.0, if route.open { go } else { 0.0 })
            })
            .collect()
    }

    /// `NextSignal` of the distant signals (§8.4): what the next signal of each set route
    /// shows (0x691a74..0x691c85).
    pub fn signal_nexts(&self) -> Vec<(i64, f32)> {
        let shown = self.signal_aspects();
        let aspect = |id: i64| {
            let own = shown.iter().filter(|(s, _)| *s == id).map(|(_, a)| *a);
            own.fold(0.0, f32::max)
        };
        self.routes
            .iter()
            .zip(&self.net.rail.routes)
            .filter(|(_, route)| route.set)
            .filter_map(|(input, _)| Some((input.dist_signal?, aspect(input.next_signal?))))
            .collect()
    }

    /// The tile `pos` is on, counted from the nearest loaded tile by the spacing of its
    /// neighbours: the tiles of a `[worldcoordinates]` map are not 300 m apart.
    pub fn tile_of(&self, pos: DVec3) -> Option<(i32, i32)> {
        let at = pos.truncate();
        let (coord, origin) = self.origins.iter().min_by(|a, b| {
            let (da, db) = ((*a.1 - at).length(), (*b.1 - at).length());
            da.total_cmp(&db).then(a.0.cmp(b.0))
        })?;
        let step = |dx: i32, dy: i32| {
            [1, -1].into_iter().find_map(|s| {
                let other = self.origins.get(&(coord.0 + s * dx, coord.1 + s * dy))?;
                Some((*other - *origin) * s as f64)
            })
        };
        let width = step(1, 0).map_or(TILE, |d| d.x);
        let height = step(0, 1).map_or(TILE, |d| d.y);
        Some((
            coord.0 + ((pos.x - origin.x) / width).floor() as i32,
            coord.1 + ((pos.y - origin.y) / height).floor() as i32,
        ))
    }

    /// Where the running light program of `object` stands: its clock and whether it stood
    /// at a stop point in the last step.
    pub fn light_clock(&self, object: i64) -> Option<(f32, bool)> {
        let tile = *self.object_tile.get(&object)?;
        let g = self.lights.group(tile, object).filter(|g| g.running)?;
        Some((g.ampeltime, g.stood))
    }

    /// §4.3: what the lamps of light `light` of the object `object` read.
    pub fn lamp(&self, object: i64, light: usize) -> LampVars {
        let link = self.object_tile.get(&object).map(|&tile| LampLink {
            tile,
            object,
            light,
        });
        self.lights.lamp(link)
    }

    pub fn vehicle(&self, id: ActorId) -> Option<&Vehicle> {
        let random = self.traffic.vehicles.iter().find(|v| v.info.id == id);
        random
            .or_else(|| self.bus(id).map(|b| &b.veh))
            .or_else(|| self.tail_car(id).map(|c| &c.veh))
    }

    /// The timetable vehicle car `id` belongs to and the car itself: a bus, or a car of a
    /// train.
    pub fn bus_car(&self, id: ActorId) -> Option<(&Bus, &Vehicle)> {
        let buses = self.schedule.as_ref()?.buses.iter();
        buses.filter(|b| b.has_path()).find_map(|b| {
            if b.id() == id {
                return Some((b, &b.veh));
            }
            let mut tail = b.train.iter().flat_map(|t| &t.tail);
            let car = tail.find(|c| c.veh.info.id == id && c.veh.lost.is_none())?;
            Some((b, &car.veh))
        })
    }

    /// The car `id` behind the leading car of a train.
    pub fn tail_car(&self, id: ActorId) -> Option<&super::train::TrailingCar> {
        let buses = self.schedule.iter().flat_map(|s| &s.buses);
        let mut cars = buses.flat_map(|b| b.train.iter().flat_map(|t| &t.tail));
        cars.find(|c| c.veh.info.id == id)
    }

    /// Whether car `id` is of a train, and whether it is drawn turned round against the way
    /// it moves (a turned car without bogies; with bogies its pose is the body's).
    pub fn train_car(&self, id: ActorId) -> Option<bool> {
        if let Some(c) = self.tail_car(id) {
            return Some(c.state.reversed && c.state.bogies.is_none());
        }
        let t = self.bus(id)?.train.as_ref()?;
        Some(t.lead.reversed && t.lead.bogies.is_none())
    }

    /// A crash takes the vehicle `id` off its path (0x7ae334), or the settled accident puts
    /// it back with path −1 (`ResetCrash`, 0x7eaa98).
    pub fn set_crashed(&mut self, id: ActorId, crashed: bool) {
        let random = self.traffic.vehicles.iter_mut().find(|v| v.info.id == id);
        let buses = self.schedule.as_mut().map(|s| &mut s.buses);
        let v = random.or_else(|| {
            let b = buses?.iter_mut().find(|b| b.id() == id)?;
            Some(&mut b.veh)
        });
        match v {
            Some(v) if crashed => {
                v.crashed = true;
            }
            Some(v) => v.reset_crash(&mut self.net),
            None => {}
        }
    }

    pub fn vehicle_mut(&mut self, id: ActorId) -> Option<&mut Vehicle> {
        let random = self.traffic.vehicles.iter_mut().find(|v| v.info.id == id);
        let buses = self.schedule.as_mut().map(|s| &mut s.buses);
        random.or_else(|| {
            for b in buses?.iter_mut() {
                if b.id() == id {
                    return Some(&mut b.veh);
                }
                let tail = b.train.iter_mut().flat_map(|t| &mut t.tail);
                if let Some(c) = tail.into_iter().find(|c| c.veh.info.id == id) {
                    return Some(&mut c.veh);
                }
            }
            None
        })
    }

    /// A vehicle asked for from outside (a plugin) on `path`, at the point of it nearest `at`
    /// and at `speed` (m/s), whatever the density and the cap say: the next frame reports it
    /// as made, and it drives, leaves and goes as every random vehicle does.
    pub fn put_car(
        &mut self,
        path: PathId,
        reverse: bool,
        at: DVec3,
        model: usize,
        speed: f32,
    ) -> Option<ActorId> {
        let seg = self.net.path(path)?;
        let steps = (seg.length / 0.5).ceil().max(1.0) as usize;
        let z = (0..=steps)
            .map(|k| seg.length * k as f32 / steps as f32)
            .min_by(|a, b| {
                let away = |z: f32| seg.point_at(z, seg.offset_x).distance_squared(at);
                away(*a).total_cmp(&away(*b))
            })?;
        let params = self.traffic.ailist.all_veh.get(model)?.clone();
        let group = |g: &AiGroup| g.types.iter().any(|t| t.vehicle == model);
        let index = self.traffic.ailist.groups.iter().position(group)?;
        let groups = &self.traffic.dens.groups;
        let uvg = groups.iter().position(|g| g.ailist_index == index)?;
        let id = ActorId(self.traffic.next_id);
        let mut info = PathInfo::new(id, Driver::Random, path, z);
        info.path_pos.x = seg.offset_x;
        info.uvg = uvg as u16;
        info.spurwechsel_auto = true;
        info.reverse = reverse;
        info.veloc = speed;
        self.traffic.next_id += 1;
        let mut v = Vehicle::new(info, params, &self.net);
        v.model = model;
        v.draw_rowdy(&mut self.rng);
        v.place(&self.net);
        self.traffic.vehicles.push(v);
        Some(id)
    }

    /// Vehicle `id` is taken off the road from outside (the player took it over): it gives
    /// up its path and its place in the lists at once.
    pub fn take_out(&mut self, id: ActorId) -> bool {
        let before = self.traffic.vehicles.len();
        self.traffic.vehicles.retain(|v| v.info.id != id);
        if self.traffic.vehicles.len() != before {
            self.net.release(id);
            self.known.remove(&id);
            return true;
        }
        let Some(s) = self.schedule.as_mut() else {
            return false;
        };
        let Some(i) = s.buses.iter().position(|b| b.id() == id) else {
            return false;
        };
        let b = s.buses.remove(i);
        self.net.release(id);
        for car in b.train.iter().flat_map(|t| t.ids()) {
            self.net.release(car);
        }
        s.refresh_tours();
        true
    }

    /// The timetable vehicle `id`.
    pub fn bus(&self, id: ActorId) -> Option<&Bus> {
        self.schedule.as_ref()?.buses.iter().find(|b| b.id() == id)
    }

    pub fn bus_mut(&mut self, id: ActorId) -> Option<&mut Bus> {
        let buses = &mut self.schedule.as_mut()?.buses;
        buses.iter_mut().find(|b| b.id() == id)
    }

    /// Where the other players of a network session are: traffic is kept round them too.
    pub fn set_other_centres(&mut self, places: &[DVec3]) {
        let tiles = places.iter().filter_map(|p| self.tile_of(*p)).collect();
        self.traffic.near.set_others(tiles);
    }

    /// One frame, not in pause: the lights' clocks, the player's place and look ahead, the
    /// random traffic, then the lights' states onto the paths.
    pub fn step(&mut self, tick: &Tick, player: Option<&PlayerBody>) -> FrameChanges {
        self.settle();
        let centre = self.map_camera.or(player.map(|p| p.centre)).or(self.centre);
        let Some(centre_tile) = centre.and_then(|c| self.tile_of(c)) else {
            return FrameChanges::default();
        };
        self.frame = self.frame.wrapping_add(1);
        self.lights.calculate(&self.net, tick.dt, self.frame);
        self.traffic.dens.set_time(
            &self.traffic.settings,
            &self.road_curve,
            &self.passenger_curve,
            (tick.day, tick.holiday),
            tick.hour,
        );
        if let Some(p) = self.extended_passenger {
            self.traffic.dens.act_passenger = p;
        }
        let users: Vec<UserVehicle> = player.map(user_vehicle).into_iter().collect();
        let mut main: Vec<MainBody> = Vec::new();
        if let Some(p) = player {
            self.net.release(PLAYER_ID);
            let on = self
                .tile_of(p.centre)
                .and_then(|t| locate(&self.net, t, p.centre, p.heading_deg));
            self.player = on.map(|at| player_info(p, at));
            if let Some(info) = self.player.clone() {
                main.push(MainBody {
                    info,
                    visible: true,
                });
                let mut env = Env {
                    net: &mut self.net,
                    dens: &mut self.traffic.dens,
                    rng: &mut self.rng,
                    users: &[],
                    now: tick.now,
                    dt: tick.dt,
                    frame: self.frame,
                    mue: tick.mue,
                };
                let others: &[MainBody] = &[];
                player_look(&mut env, others, &mut main[0].info, p.light_horn);
            }
        } else if self.player.take().is_some() {
            self.net.release(PLAYER_ID);
        }
        let users = users
            .into_iter()
            .map(|mut u| {
                u.on_spline_path = main.first().is_some_and(|m| {
                    self.net
                        .path(m.info.path)
                        .and_then(|s| self.net.group(s.group))
                        .is_some_and(|g| g.kind == super::path::GroupKind::Spline)
                });
                u
            })
            .collect::<Vec<_>>();
        let mut users = users;
        for id in std::mem::take(&mut self.guests_on) {
            self.net.release(id);
        }
        for (n, p) in self.guests.clone() {
            let trailing = TRAILING_PARTS.contains(&n);
            let Some(at) = self
                .tile_of(p.centre)
                .and_then(|t| locate(&self.net, t, p.centre, p.heading_deg))
            else {
                if !trailing {
                    users.push(user_vehicle(&p));
                }
                continue;
            };
            let mut info = player_info(&p, at);
            info.id = ActorId(GUEST_FIRST_ID + n);
            self.guests_on.push(info.id);
            if trailing {
                main.push(MainBody {
                    info,
                    visible: true,
                });
                continue;
            }
            let mut env = Env {
                net: &mut self.net,
                dens: &mut self.traffic.dens,
                rng: &mut self.rng,
                users: &[],
                now: tick.now,
                dt: tick.dt,
                frame: self.frame,
                mue: tick.mue,
            };
            let none: &[MainBody] = &[];
            player_look(&mut env, none, &mut info, p.light_horn);
            let mut user = user_vehicle(&p);
            let group = self
                .net
                .path(info.path)
                .and_then(|s| self.net.group(s.group));
            user.on_spline_path = group.is_some_and(|g| g.kind == super::path::GroupKind::Spline);
            users.push(user);
            main.push(MainBody {
                info,
                visible: true,
            });
        }
        let f = Frame {
            centre: centre_tile,
            now: tick.now,
            dt: tick.dt,
            frame: self.frame,
            mue: tick.mue,
            users: &users,
        };
        let net = &mut self.net;
        let undrawn = &self.undrawn;
        let loaded: Vec<bool> = net
            .tiles
            .iter()
            .enumerate()
            .map(|(i, t)| t.loaded && !undrawn.contains(&(i as u32)))
            .collect();
        let drawn = |tile: u32| loaded.get(tile as usize).copied().unwrap_or(false);
        let own = main.len();
        if let (Some(s), Some(today)) = (self.schedule.as_mut(), self.today) {
            net.clear_occupancy();
            let mut others = main.clone();
            for m in others.iter_mut() {
                net.add_occupancy(&mut m.info);
            }
            for v in self.traffic.vehicles.iter_mut() {
                if v.lost.is_none() && !v.crashed {
                    net.add_occupancy(&mut v.info);
                    others.push(MainBody {
                        info: v.info.clone(),
                        visible: v.visible,
                    });
                }
            }
            s.occupy(net);
            let mut rail: Vec<PathId> = Vec::new();
            for b in s
                .buses
                .iter()
                .filter(|b| b.has_path() && b.veh.info.railroad)
            {
                match &b.train {
                    Some(t) => rail.extend(t.paths(&b.veh)),
                    None => rail.push(b.veh.info.path),
                }
            }
            let random = self.traffic.vehicles.iter();
            rail.extend(
                random
                    .filter(|v| v.lost.is_none() && v.info.railroad)
                    .map(|v| v.info.path),
            );
            rail.extend(main.iter().filter(|m| m.info.railroad).map(|m| m.info.path));
            net.update_routes(rail);
            let sf = SchedFrame {
                today,
                now: tick.now,
                dt: tick.dt,
                frame: self.frame,
                mue: tick.mue,
                users: &users,
            };
            s.frame(
                net,
                &mut self.traffic.dens,
                &mut self.rng,
                &self.traffic.ailist,
                &self.traffic.near,
                &others,
                &sf,
                &Riders {
                    people: self.people.as_ref().filter(|p| !p.stops.is_empty()),
                    wishes: &self.pax,
                },
                &mut GameDoors,
                &drawn,
            );
            main.extend(s.main_bodies());
        } else {
            net.refresh_switches();
        }
        let vehicles = main.len();
        if let Some(p) = self.people.as_ref() {
            main.extend(p.bodies());
        }
        let gone = self
            .traffic
            .frame(net, &mut self.rng, &mut main, &f, &drawn);
        main.truncate(vehicles);
        if let Some(s) = self.schedule.as_mut() {
            s.take_back(&main[own..]);
        }
        if let Some(p) = self.people.as_mut() {
            let random = self.traffic.vehicles.iter();
            let random = random.filter(|v| v.lost.is_none() && !v.crashed);
            main.extend(random.map(|v| MainBody {
                info: v.info.clone(),
                visible: v.visible,
            }));
            let mut tour_vehicles: Vec<TourVehicle> = self
                .schedule
                .iter()
                .flat_map(|s| &s.buses)
                .map(|b| TourVehicle {
                    line: b.line,
                    tour: b.tour,
                    tour_entry: b.tour_entry,
                    next_busstop: b.next_busstop,
                    aussetzen: b.aussetzen_before_tourentry,
                })
                .collect();
            tour_vehicles.extend(&self.player_calls);
            let with_stops = !p.stops.is_empty();
            let pf = PeopleFrame {
                now: tick.now,
                dt: tick.dt,
                frame: self.frame,
                buses: if with_stops { &self.bus_views } else { &[] },
                tt: self.schedule.as_ref().filter(|_| with_stops).map(|s| &s.tt),
                today: self.today.unwrap_or(Today {
                    date: 0,
                    weekday: 0,
                    holiday: false,
                    school_holidays: false,
                    time: tick.hour as f64 * 3600.0,
                }),
                tour_vehicles: &tour_vehicles,
                player: player.map(|p| p.centre),
            };
            if self.people_fill && self.traffic.near.renew(net, &self.traffic.dens) {
                self.people_fill = false;
            }
            p.frame(
                net,
                &mut self.traffic.dens,
                &self.traffic.near,
                &mut self.rng,
                &main,
                &pf,
                &mut NoTickets,
                &drawn,
            );
        }
        self.lights.refresh_blockings(&mut self.net, self.frame);
        let gone: Vec<ActorId> = gone
            .into_iter()
            .filter(|id| self.known.remove(id))
            .collect();
        let mut made = Vec::new();
        for v in &self.traffic.vehicles {
            if self.known.insert(v.info.id) {
                made.push(v.info.id);
            }
        }
        let mut gone = gone;
        let mut on_road: hashbrown::HashSet<ActorId> = hashbrown::HashSet::new();
        let mut turned = HashMap::new();
        for b in self
            .schedule
            .iter()
            .flat_map(|s| &s.buses)
            .filter(|b| b.has_path())
        {
            let Some(t) = &b.train else {
                on_road.insert(b.id());
                continue;
            };
            turned.insert(b.id(), t.reversed);
            if self
                .trains_turned
                .get(&b.id())
                .is_some_and(|r| *r != t.reversed)
            {
                continue;
            }
            on_road.insert(b.id());
            let tail = t.tail.iter().filter(|c| c.veh.lost.is_none());
            on_road.extend(tail.map(|c| c.veh.info.id));
        }
        self.trains_turned = turned;
        gone.extend(self.buses_known.difference(&on_road).copied());
        made.extend(on_road.difference(&self.buses_known).copied());
        self.buses_known = on_road;
        FrameChanges { made, gone }
    }

    /// §6.2 `SetAIVehicles`: the pool of `count` people, made once.
    pub fn start_people(&mut self, count: usize) {
        if self.people.is_none() {
            let version = self.traffic.map_version;
            let mut p = People::new(count, PEOPLE_FIRST_ID, version, &mut self.rng);
            p.network_changed(&self.net);
            self.people = Some(p);
            self.people_fill = true;
        }
    }

    /// §6.5: the people get the stops, one for each station of the timetable and in that
    /// order, not yet placed. False while there are no people or no timetable.
    pub fn start_stops(&mut self, names: &[String]) -> bool {
        let (Some(p), Some(s)) = (self.people.as_mut(), self.schedule.as_ref()) else {
            return false;
        };
        if !p.stops.is_empty() {
            return true;
        }
        let nowhere = DVec3::splat(1e9);
        let stops = s.stations.iter().zip(names);
        let stops = stops.map(|(st, name)| Stop::new(st.id_code, name, u32::MAX, nowhere, 0.0));
        p.set_stops(stops.collect(), &self.net, Some(&s.tt));
        true
    }

    /// §6.5 `InitStation`, `FindPassengerPositions`: stop `i` stands at `pos` with these
    /// waiting places (place, heading, a seat) and the object's `pass_enter_max`,
    /// `pass_enter_min` and its weight as a destination. A stop that stands as before is left alone.
    pub fn place_stop(
        &mut self,
        i: usize,
        pos: DVec3,
        heading: f64,
        length: f32,
        side: u8,
        presets: (f32, f32, f32),
        places: &[(DVec3, f64, bool)],
    ) {
        if self.set_stop(i, pos, heading, length, side, presets, places) {
            self.stops_set();
        }
    }

    /// The people follow the stops [`Game::set_stop`] placed.
    pub fn stops_set(&mut self) {
        if let Some(p) = self.people.as_mut() {
            p.network_changed(&self.net);
        }
    }

    /// `place_stop` for one stop of many: whether it moved (the caller ends with
    /// [`Game::stops_set`]).
    pub fn set_stop(
        &mut self,
        i: usize,
        pos: DVec3,
        heading: f64,
        length: f32,
        side: u8,
        presets: (f32, f32, f32),
        places: &[(DVec3, f64, bool)],
    ) -> bool {
        let tile = self.tile_of(pos).and_then(|c| self.net.tile_at(c));
        let (Some(p), Some(tile)) = (self.people.as_mut(), tile) else {
            return false;
        };
        let Some(s) = p.stops.get_mut(i) else {
            return false;
        };
        (s.preset_max, s.preset_min, s.preset_aussteiger) = presets;
        if s.tile == tile && s.pos == pos && s.places.len() == places.len() {
            return false;
        }
        s.tile = tile;
        s.pos = pos;
        s.heading = heading;
        s.anschmiegdist = length;
        s.side = side;
        let place = |(pos, heading, sitting): &(DVec3, f64, bool)| WaitPlace {
            pos: *pos,
            heading: *heading,
            sitting: *sitting,
            tile,
        };
        s.set_places(places.iter().map(place).collect());
        p.remove_passengers(i);
        true
    }

    /// Figures for the log: tiles, paths, joined ends, crossings, lit paths, programs
    /// running, lamps tied, vehicles (standing), path starts.
    pub fn report(&self) -> String {
        let loaded = self.net.tiles.iter().filter(|t| t.loaded).count();
        let (mut paths, mut road, mut joined, mut crossing, mut lit, mut closed) =
            (0, 0, 0, 0, 0, 0);
        for id in self.net.path_ids() {
            let s = self.net.path(id).unwrap();
            paths += 1;
            road += (s.typ == TYP_ROAD) as usize;
            joined += (!s.next.is_empty() || !s.previous.is_empty()) as usize;
            crossing += (!s.crossings.is_empty()) as usize;
            lit += s.light.is_some() as usize;
            closed += (s.blockiert != 0) as usize;
        }
        let v = &self.traffic.vehicles;
        let standing = v.iter().filter(|v| v.info.veloc.abs() < 0.1).count();
        let waiting = v.iter().filter(|v| v.waittime > 30.0).count();
        let mean = v.iter().map(|v| v.info.veloc.abs()).sum::<f32>() / v.len().max(1) as f32;
        let starts = &self.traffic.near.starts[TYP_ROAD as usize];
        let emitting = starts
            .iter()
            .filter(|id| {
                self.traffic
                    .dens
                    .paths
                    .get(*id)
                    .is_some_and(|p| p.next_emit.iter().any(|t| *t != 0 && *t < 4_000_000_000))
            })
            .count();
        let known = starts
            .iter()
            .filter(|id| self.net.path(**id).is_some())
            .count();
        let asked: f32 = starts
            .iter()
            .filter_map(|id| self.traffic.dens.paths.get(id))
            .map(|p| p.ai_dens.iter().sum::<f32>())
            .sum();
        let near = (0..self.net.tiles.len() as u32)
            .filter(|t| self.traffic.near.is_near(*t))
            .count();
        let starts_note = format!(
            "; starts: {emitting} emitting, {known} on the net, density {asked:.1}, {near} near tiles"
        );
        format!(
            "{loaded} tiles ({} placed again), {paths} paths ({road} road, {joined} joined, {crossing} crossing, {lit} lit of which {closed} closed), {} light programs ({} running, {} lamps tied), {} vehicles ({standing} standing, {waiting} over 30 s, mean {:.1} km/h), {} road starts, densities road {:.2} groups {:?}",
            self.repeats,
            self.lights.groups.len(),
            self.lights.groups.iter().filter(|g| g.running).count(),
            self.tied,
            v.len(),
            mean * 3.6,
            self.traffic.near.starts[TYP_ROAD as usize].len(),
            self.traffic.dens.act_road,
            self.traffic
                .dens
                .groups
                .iter()
                .map(|g| (g.act_trafficdensity * 100.0).round() / 100.0)
                .collect::<Vec<_>>(),
        ) + &starts_note
    }

    /// Figures of the rail for the log: rail paths, switches, routes (those with every path
    /// loaded, those set, those open).
    /// The other players' vehicles for the log: how many are on a path, and the gap from
    /// each one's middle to the nearest vehicle of the traffic.
    pub fn guests_report(&self) -> String {
        let random = self.traffic.vehicles.iter().filter(|v| v.lost.is_none());
        let buses = self.schedule.iter().flat_map(|s| &s.buses);
        let places: Vec<DVec3> = random
            .map(|v| v.info.pose.pos)
            .chain(buses.filter(|b| b.has_path()).map(|b| b.veh.info.pose.pos))
            .collect();
        let gaps: Vec<String> = self
            .guests
            .iter()
            .map(|(n, p)| {
                let gap = places.iter().map(|q| (*q - p.centre).length());
                let gap = gap.fold(f64::MAX, f64::min);
                format!(
                    "player {n} at {:.0} km/h, nearest {gap:.1} m",
                    p.speed * 3.6
                )
            })
            .collect();
        format!(
            "{} of {} on a path; {}",
            self.guests_on.len(),
            self.guests.len(),
            gaps.join(", ")
        )
    }

    pub fn rail_report(&self) -> String {
        let rail = self
            .net
            .path_ids()
            .filter(|p| {
                self.net
                    .path(*p)
                    .is_some_and(|s| s.typ == super::path::TYP_RAIL)
            })
            .count();
        let r = &self.net.rail;
        let whole = r
            .routes
            .iter()
            .filter(|r| r.entries.iter().all(|p| self.net.path(*p).is_some()));
        format!(
            "{rail} rail paths, real rail {}, {} switches, {} routes ({} whole, {} set, {} open)",
            r.realrail,
            r.switches.len(),
            r.routes.len(),
            whole.count(),
            r.routes.iter().filter(|r| r.set).count(),
            r.routes.iter().filter(|r| r.open).count(),
        ) + &self.routes_report()
    }

    /// Each route for the log: its signal, the entries found of all, whether the tile of
    /// its first entry is loaded, and its state.
    fn routes_report(&self) -> String {
        let mut out = String::new();
        for (input, route) in self.routes.iter().zip(&self.net.rail.routes) {
            let found = route
                .entries
                .iter()
                .filter(|p| self.net.path(**p).is_some());
            let first = input
                .entries
                .first()
                .map(|e| self.net.tile_at(e.0).is_some());
            out += &format!(
                "; signal {} {}/{} first tile {:?} auto {} set {} open {} occupied {}",
                input.signal.0,
                found.count(),
                route.entries.len(),
                first,
                route.auto,
                route.set,
                route.open,
                route.occupied
            );
        }
        out
    }

    /// The trains for the log: line, cars with a path of all, speed, mode, what holds it,
    /// place and the gaps between its cars' places.
    pub fn trains_report(&self) -> String {
        let buses = self.schedule.iter().flat_map(|s| &s.buses);
        let trains = buses.filter_map(|b| b.train.as_ref().map(|t| (b, t)));
        let lines = trains.map(|(b, t)| {
            let on = t.tail.iter().filter(|c| c.veh.lost.is_none()).count();
            let mut last = b.veh.pose.pos;
            let mut gaps = Vec::new();
            for c in t.tail.iter().filter(|c| c.veh.lost.is_none()) {
                gaps.push(((c.veh.pose.pos - last).length() * 10.0).round() / 10.0);
                last = c.veh.pose.pos;
            }
            let mut routes = String::new();
            if let Some(t) = b.veh.track.as_ref().filter(|_| b.veh.kolltype == 2) {
                for e in t.entry..(t.entry + 4).min(t.entries.len()) {
                    let Some(seg) = self.net.path(t.entries[e]) else {
                        routes += &format!(" e{e} unloaded");
                        continue;
                    };
                    for (r, i) in seg.routes.iter().filter(|r| r.1 == 0) {
                        let x = &self.net.rail.routes[*r as usize];
                        let follows = x.entries.iter().zip(&t.entries[e..]).take_while(|(a, b)| a == b);
                        let by = x.excludes.iter().filter(|o| self.net.rail.routes[**o].set);
                        routes += &format!(
                            " e{e} route {r}#{i} rev {} set {} open {} occ {} follows {}/{} of track {} shut by {:?}",
                            x.reverse,
                            x.set,
                            x.open,
                            x.occupied,
                            follows.count(),
                            x.entries.len(),
                            t.entries.len() - e,
                            by.collect::<Vec<_>>(),
                        );
                    }
                }
                if let Some(seg) = self.net.path(b.veh.info.path) {
                    for l in seg.next.iter().chain(&seg.previous) {
                        let Some(n) = self.net.path(l.path) else { continue };
                        for (r, i) in &n.routes {
                            let x = &self.net.rail.routes[*r as usize];
                            let loaded = x.entries.iter().filter(|p| self.net.path(**p).is_some()).count();
                            routes += &format!(" near {}/{} route {r}#{i} rev {} set {} open {} loaded {loaded}/{}", l.path.tile, l.path.path, x.reverse, x.set, x.open, x.entries.len());
                        }
                    }
                }
                routes += &format!(" track {} entries, next {:?}", t.entries.len(), t.entries.get(t.entry + 1));
                let len = self.net.path(b.veh.info.path).map_or(0.0, |s| s.length);
                routes += &format!(" stop {} in {:.1} m at station {} z {:.1} of {:.1}", b.next_busstop, b.next_busstop_dist, b.at_station, b.veh.info.path_pos.z, len);
                routes += &format!(" hold after {:?} entry {} rev {}", b.veh.hold_routes_after, t.entry, b.veh.info.reverse);
            }
            format!(
                "{:?} to {:?} id {} cars {}+{}/{} {:.0} km/h {:?} lost {:?} koll {} free {:.0} wants {:.0} km/h leaves in {:.0} s on {}/{} at ({:.0}, {:.0}, {:.0}) hdg {:.0} rev {} gaps {:?}{routes}",
                b.linie,
                b.terminus,
                b.id().0 & 0xffff,
                u8::from(b.has_path()),
                on,
                t.tail.len(),
                b.veh.info.veloc * 3.6,
                b.veh.mode,
                b.veh.lost,
                b.veh.kolltype,
                b.veh.freedist,
                b.veh.soll.v,
                b.time_to_depart,
                b.veh.info.path.tile,
                b.veh.info.path.path,
                b.veh.pose.pos.x,
                b.veh.pose.pos.y,
                b.veh.pose.pos.z,
                b.veh.pose.heading.to_degrees(),
                t.reversed,
                gaps,
            )
        });
        lines.collect::<Vec<_>>().join(" | ")
    }
}

fn blinker_of(player: u8) -> u8 {
    match player {
        1 => 2,
        2 => 3,
        3 => 4,
        _ => 1,
    }
}

fn pose_of(p: &PlayerBody) -> Pose {
    Pose {
        pos: p.centre,
        heading: p.heading_deg.to_radians(),
    }
}

fn user_vehicle(p: &PlayerBody) -> UserVehicle {
    UserVehicle {
        pose: pose_of(p),
        x_l: -p.half_width,
        x_r: p.half_width,
        z_b: -p.half_length,
        z_f: p.half_length,
        veloc: p.speed,
        blinker: blinker_of(p.blinker),
        on_spline_path: false,
    }
}

/// Where a body is on the network: path, `pathPos.x`, `pathPos.z`, against the path.
pub type OnPath = (PathId, f32, f32, bool);

fn player_info(p: &PlayerBody, (path, x, z, reverse): OnPath) -> PathInfo {
    let mut info = PathInfo::new(PLAYER_ID, Driver::Player, path, z);
    info.path_pos.x = x;
    info.reverse = reverse;
    info.veloc = p.speed;
    info.x_l = -p.half_width;
    info.x_r = p.half_width;
    info.z_b = -p.half_length;
    info.z_f = p.half_length;
    info.radius = p.half_length.hypot(p.half_width);
    info.pose = pose_of(p);
    info.blinker = blinker_of(p.blinker);
    info.emergency = p.emergency;
    info
}

/// The road path under a body at `pos` heading `heading_deg`, among the paths of the tile
/// `centre` and its neighbours: the one whose lane middle is nearest, within its width.
/// (Omsi.exe's `GetPathInfo`, 0x714cec, was not read: this is the same question answered
/// from the paths' geometry.)
pub fn locate(net: &Network, centre: (i32, i32), pos: DVec3, heading_deg: f64) -> Option<OnPath> {
    let mut best: Option<(f32, OnPath)> = None;
    for (ti, tile) in net.tiles.iter().enumerate() {
        let near = (tile.coord.0 - centre.0).abs() <= 1 && (tile.coord.1 - centre.1).abs() <= 1;
        if !tile.loaded || !near {
            continue;
        }
        for (pi, seg) in tile.paths.iter().enumerate() {
            if seg.typ != TYP_ROAD {
                continue;
            }
            let z = seg.project(pos.truncate());
            let axis = seg.point_at(z, 0.0);
            let h = seg.heading(z);
            let right = DVec2::new(h.cos(), -h.sin());
            let along = DVec2::new(h.sin(), h.cos());
            let d = pos.truncate() - axis.truncate();
            let x = d.dot(right) as f32;
            let off = (x - seg.offset_x).abs();
            if off > seg.width / 2.0 + ON_PATH_SIDE
                || d.dot(along).abs() > ON_PATH_SIDE as f64
                || (pos.z - axis.z).abs() > ON_PATH_HEIGHT
            {
                continue;
            }
            if best.as_ref().is_none_or(|b| off < b.0) {
                let against = super::path::wrap_pi(heading_deg.to_radians() - h).abs()
                    > std::f64::consts::FRAC_PI_2;
                let id = PathId {
                    tile: ti as u32,
                    path: pi as u32,
                };
                best = Some((off, (id, x, z, against)));
            }
        }
    }
    best.map(|b| b.1)
}

/// The doors of a timetable vehicle are the game's script's: it answers the request to
/// close them by storing 0 (§5.7), which the game carries back with `Game::bus_mut`.
/// The people as the buses ask after them (§5.6, §5.7), told from outside each frame: the
/// buses somebody aboard wants out of, the stations somebody waits at or walks to, and the
/// buses somebody is still getting on or off.
#[derive(Debug, Clone, Default)]
pub struct StopWishes {
    pub aboard: hashbrown::HashSet<u32>,
    pub waiting: hashbrown::HashSet<u32>,
    pub using: hashbrown::HashSet<u32>,
}

impl Passengers for StopWishes {
    fn wants_stop(&self, bus: ActorId, station: u32) -> bool {
        self.aboard.contains(&bus.0) || self.waiting.contains(&station)
    }
    fn still_using(&self, bus: ActorId, _station: u32) -> bool {
        self.using.contains(&bus.0)
    }
}

/// Who answers the buses: the people of part 6 once they have their stops, else the
/// wishes the game's own people gave.
struct Riders<'a> {
    people: Option<&'a People>,
    wishes: &'a StopWishes,
}

impl Passengers for Riders<'_> {
    fn wants_stop(&self, bus: ActorId, station: u32) -> bool {
        match self.people {
            Some(p) => p.wants_stop(bus, station),
            None => self.wishes.wants_stop(bus, station),
        }
    }

    fn still_using(&self, bus: ActorId, station: u32) -> bool {
        match self.people {
            Some(p) => p.still_using(bus, station),
            None => self.wishes.still_using(bus, station),
        }
    }
}

struct GameDoors;

impl VehicleScript for GameDoors {
    fn run(&mut self, _vars: ScriptVars<'_>, _dt: f32) {}
}
