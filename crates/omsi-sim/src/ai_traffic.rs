//! AI road traffic, the simulation: vehicles from `ailists.cfg` moving on the map's path
//! network (`crate::traffic`), the traffic light programs of the junctions, the cars out of
//! range, and who may appear where the player looks.
//!
//! Nothing here knows of the GPU, the window or the loaded world: what the cars look like
//! and sound like, and taking the lanes and the vehicle types from the world, is omsi-app's
//! `traffic` (its `Traffic` is a `TrafficSim` with its pictures and sounds).

pub mod accident;
#[cfg(test)]
mod accident_tests;
pub mod admission;
pub mod blind_spot;
pub mod blocks;
pub mod body_link;
#[cfg(test)]
mod body_tests;
pub mod bus_service;
pub mod control;
pub mod deadlock;
pub mod density;
pub mod dormant;
pub mod emergency;
pub mod fixed_step;
pub mod foot_grid;
pub mod horn;
pub mod junctions;
pub mod lateral;
pub mod light_paths;
pub mod lights;
#[cfg(test)]
mod livery_tests;
pub mod mirror;
pub mod model;
pub mod obstacles;
pub mod omsi_run;
pub mod omsi_sched;
pub mod parked;
pub mod planning;
pub mod random;
#[cfg(test)]
mod request_tests;
#[cfg(test)]
mod scenario_tests;
pub mod scenery;
#[cfg(test)]
pub(crate) mod service_tests;
pub mod setup;
#[cfg(test)]
mod signal_tests;
pub mod stats;
#[cfg(test)]
mod tests;
pub mod tick;
pub mod trolley_route;
pub mod viewer;

use crate::ai_motion::{AiBody, MotionKind};
use crate::collision::Obb;
use crate::traffic::{AiState, LaneKind, Network, TrafficLightController};
use crate::vehicle::AiFrame;
use crate::{VehicleInstance, VehicleType};
use bus_service::{BusService, Phase};
use glam::{DVec2, DVec3};
use hashbrown::HashMap;
use std::path::Path;
use std::sync::Arc;

use control::Removal;
use dormant::*;
use lights::*;
use model::*;
use viewer::*;

/// How many of a type's paint schemes the AI uses: every scheme is a full upload of the
/// bus's textures the first time it appears, which used to cost a frame of 100-200 ms
/// each and a minute of stutter after loading Spandau.
pub const AI_SCHEMES: usize = 4;

fn spread_schemes(n: usize, h: u64) -> Vec<usize> {
    let gcd = |mut a: usize, mut b: usize| {
        while b != 0 {
            (a, b) = (b, a % b);
        }
        a
    };
    let mut stride = 1 + ((h >> 16) % n.max(1) as u64) as usize;
    while gcd(stride, n) != 1 {
        stride += 1;
    }
    let start = (h % n.max(1) as u64) as usize;
    (0..n.min(AI_SCHEMES))
        .map(|i| (start + i * stride) % n)
        .collect()
}

pub struct TrafficSim {
    pub net: Network,
    /// Sum of the spawn weights of every street lane, updated only as tiles add lanes.
    pub street_weight: f64,
    /// Parked cars standing in or beside a lane: per lane, (distance along it, signed
    /// lateral offset of the car's centre, + = right). A car in the lane's middle is an
    /// obstacle to stop behind; one over the kerb side is passed with a swerve to the left.
    pub parked: HashMap<usize, Vec<(f32, f32)>>,
    /// Parked cars no lane has been found beside yet: the lane may come with a tile that is
    /// not loaded yet (a road spline often starts in the next tile). Most stand in car parks
    /// and stay here.
    pub parked_waiting: Vec<DVec3>,
    /// A car drives on through a parked car standing in the middle of its lane, as Omsi.exe's
    /// traffic does - only when asked (`--ai-drive-through-parked`, `server.cfg`'s
    /// `ai_drive_through_parked = 1`). By default it stops behind it and goes round it when it
    /// can; on some maps a parked car stands in the lane with no way round, and the traffic
    /// behind it waits for good.
    pub drive_through_parked: bool,
    /// Tiles whose lanes the network has (lanes stay once they are in).
    pub lane_tiles: hashbrown::HashSet<(i32, i32)>,
    /// Counts the times tiles brought their lanes: whoever resolved something against the
    /// network and missed a part of it looks again when this changes.
    pub lanes_generation: u64,
    /// AI vehicle types with weight, the lane kind they run on (`[type]` 2 rail, 3 air)
    /// and their group in `groups`.
    pub types: Vec<(Arc<VehicleType>, f32, LaneKind, usize)>,
    /// The random traffic groups: name, `unsched_trafficdens.txt` factor and day curves.
    pub groups: Vec<omsi_map::ailists::UnschedGroup>,
    /// The map has an `unsched_trafficdens.txt` (else the global.cfg curve applies).
    pub group_curves: bool,
    /// Each group's curves by day of the week and holidays (`extended_trafficdens.txt`,
    /// #2206), by its place in `groups`; empty without the file.
    pub extended: Vec<Option<omsi_map::extended_dens::DensityGroup>>,
    /// Each group's place in `unsched_vehgroups.txt`, the number a path's `[rule]
    /// trafficdensity` names it by (None: the map has no such file, and every group drives
    /// wherever the lane's density lets traffic).
    pub group_uvg: Vec<Option<usize>>,
    /// The default density of every `unsched_vehgroups.txt` entry, in file order: 0 none, 1
    /// for the first entry its medium density, for any other that of the first entry, 2 of
    /// the second, and so on. It applies on the paths without a rule for the group.
    pub uvg_defaults: Arc<Vec<i32>>,
    pub cars: Vec<AiCar>,
    /// The random cars out of range (see `DormantCar`).
    pub dormant: Vec<DormantCar>,
    pub rng: u64,
    pub scheme_salt: u64,
    /// The livery of the bus the player drives: the random traffic of the same vehicle file
    /// draws another paint, number and plate (see `omsi_sim::livery`, #3477).
    pub player_livery: Option<crate::livery::PlayerLivery>,
    scheme_sets: std::sync::Mutex<HashMap<std::path::PathBuf, Vec<usize>>>,
    /// Target number of cars around the camera.
    pub target: usize,
    /// Made only so that the light programs run (no traffic, no timetable): nobody is put
    /// on the roads - no aircraft, no parked car pulling out - while `target` is 0.
    pub lights_only: bool,
    pub time: f32,
    /// Where the camera is (the window sets it before `sync`): far cars show their script
    /// textures as stand-ins.
    pub camera: Option<DVec3>,
    pub lights: Vec<TrafficLightController>,
    pub controller_of_object: HashMap<i64, usize>,
    /// Coupled vehicle types by file.
    pub trailer_types: HashMap<std::path::PathBuf, Option<Arc<VehicleType>>>,
    pub coupled_chains: HashMap<(std::path::PathBuf, bool, bool), Vec<(Arc<VehicleType>, bool)>>,
    pub root: std::path::PathBuf,
    /// Car-frames spent waiting for a red light (statistics).
    pub held_at_red: usize,
    /// The weather on the ground, for the grip of the traffic that follows Omsi.exe.
    pub ground_weather: Option<crate::vehicle::GroundWeather>,
    /// Who wants a timetable bus to stop (`Humans::stop_wishes`): the buses somebody
    /// aboard wants to get off, the stops where somebody waits. None without passengers:
    /// every bus then serves every stop.
    pub stop_wishes: Option<(hashbrown::HashSet<u64>, hashbrown::HashSet<i64>)>,
    /// How full each timetable bus is (`PeopleSim::bus_loads`), for the departure displays.
    pub bus_loads: hashbrown::HashMap<u64, f32>,
    /// Time of day (seconds since midnight); light cycles and timetables run on it.
    pub day_time: f64,
    /// How fast the clock runs (the time speed): the timetable keeps to it.
    pub time_scale: f64,
    /// Day of the week (0 Monday … 6 Sunday) for the traffic density curves.
    pub weekday: i32,
    /// Today is a public holiday, and in the school holidays (the map's `Holidays.txt`), for
    /// the curves of `extended`.
    pub holidays: (bool, bool),
    /// Street lights on → AI vehicles switch their lights on.
    pub night: bool,
    /// The light of the day, for the cars' `Envir_Brightness` (see `sync`).
    pub daylight: Option<crate::Daylight>,
    pub next_id: u64,
    /// The last car that started an overtake and when (for chase-camera debugging).
    pub last_overtaker: Option<(u64, f32)>,
    /// The first car that entered a turning lane and when (`--follow turn`).
    pub first_turner: Option<(u64, f32)>,
    /// The first car that stopped at a red light (`--follow red`), the first that gave way
    /// at a junction (`--follow yield`), the first that pulled out onto the other side of
    /// the road round an obstacle or squeezed past a bus at its stop (`--follow pass`).
    pub first_red: Option<(u64, f32)>,
    pub first_yield: Option<(u64, f32)>,
    pub first_passer: Option<(u64, f32)>,
    /// `[trafficdensity_road]` curve of the map: (hour, factor).
    pub density_curve: Vec<(f32, f32)>,
    /// The options' `[AIUnschedFactor]`: the share of the random traffic.
    pub unsched_factor: f32,
    /// The options' `[AIMaxCountRandom]`, its first line (None: no limit).
    pub max_random: Option<u32>,
    /// The options' `[AIMaxCountScheduled]` (0 = no limit).
    pub max_scheduled: u32,
    /// The `ai_reaction` setting: a factor on every AI driver's reaction time (1.0: as
    /// `model::personality` draws it, about 0.8 s). Below 1.0 a queue pulls away closer
    /// together; `model::scale_reaction` keeps it from going under `PULL_OUT_WAIT`.
    pub reaction_factor: f32,
    /// The `ai_honk_factor` setting: a factor on the time a driver waits before he honks at
    /// somebody who just stands in front of him, and between his later honks. 1.0 keeps the
    /// drawn 20-45 s (15-30 s between repeats), a factor below 1.0 makes traffic honk sooner.
    pub honk_factor: f32,
    /// `--no-timetable-buses`: the timetable runs for the player's duty, but puts no AI
    /// bus on the road (#1762).
    pub no_timetable_buses: bool,
    /// Where the player looks from (set every frame).
    pub viewer: Option<Viewer>,
    /// Buildings that hide what is behind them (the player's collision world).
    pub occluders: Option<Arc<crate::collision::CollisionWorld>>,
    /// Pedestrians on the footpaths: (lane, distance along it, still waiting to cross), for giving way at crossings
    /// and for the pedestrian lights' request buttons.
    pub walkers: Vec<(usize, f32, bool)>,
    /// Everybody on foot on the ground: position, velocity and whether they are waiting
    /// at a stop (set every frame) - the cars stop for anybody in their way, not only on
    /// a crossing.
    pub people: Vec<(DVec3, DVec2, bool)>,
    /// No car has been placed yet: the first population may fill the view.
    pub initial: bool,
    /// Seconds of the last tick (the lamp scripts run in `sync`).
    pub last_dt: f32,
    /// Game time since the lamps' scripts last ran (see `sync`).
    pub lamp_dt: f32,
    /// `OMSI_TRACE_AI=<file.csv>`: every car's pose, steering and speed, every frame.
    pub trace: Option<std::io::BufWriter<std::fs::File>>,
    /// `OMSI_DEBUG_LIGHTS=all|near|<controller>,…`: which programs log their changes, and
    /// the states they showed last.
    pub light_log: Option<String>,
    pub light_prev: Vec<Vec<i32>>,
    /// `OMSI_DEBUG_POPULATION`: log where cars appear and vanish relative to the view.
    pub debug_population: bool,
    /// Cars placed since the last look inside the view frustum (hidden behind something):
    /// (id, position). `OMSI_POPULATION_SHOTS` photographs them to check.
    pub framed_spawns: Vec<(u64, DVec3)>,
    /// The player's vehicle as of the last tick (nothing is put on the road on top of it).
    pub player: Option<PlayerBox>,
    /// The player's bus has right of way over the traffic (its script's `TrafficPriority`,
    /// OMSI: priority 1000 over the types' own): cars keep out of the way it is about
    /// to take for longer.
    pub player_priority: bool,
    /// The LAN players whose vehicles' scripts claim priority (`TrafficPriority`, as their
    /// variables come over the network): emergency vehicles like the player's (by session id,
    /// set before each `tick`).
    pub other_priority: hashbrown::HashSet<u32>,
    /// The player's indicators (0 off, 1 left, 2 right, 3 hazard; `lan::indicator`), set
    /// before each `tick`.
    pub player_blinker: u8,
    /// The player's tram or train on the rails, set before each `tick`: it asks the lights on
    /// the track ahead as an AI one does (they stayed red for the player).
    pub player_rail: Option<PlayerRail>,
    /// The player's vehicle's sections (`lights::tail_parts`), set before each `tick`: the
    /// lights of the lanes they stand on stay asked until the last has left (#3248).
    pub player_tail: Vec<lights::TailPart>,
    /// The map's signalling blocks (`signals.cfg`) and its configured points.
    pub blocks: blocks::BlockSys,
    pub switch_board: blocks::SwitchBoard,
    pub player_beam_on: f32,
    /// The LAN players' vehicles (their session ids and boxes as for the player), set
    /// before each `tick`: the cars stop behind them and go round them as round the
    /// player's bus.
    pub others: Vec<(u32, PlayerBox)>,
    /// The indicators of `others` by id (0 off, 1 left, 2 right, 3 hazard; a rear section
    /// shows its towing vehicle's), set with them: a light path marked as a turn asks its
    /// light for whoever stands on it indicating that way (`light_paths`).
    pub other_blinkers: HashMap<u32, u8>,
    /// Where the last `tick` spent its time (s, OMSI_PROFILE): who is on which lane and the
    /// light programs, every car's plan, the bodies and scripts on the workers.
    pub tick_split: [f64; 3],
    /// `tick_split` summed over the steps of the last frame (`advance`).
    pub frame_split: [f64; 3],
    /// Car index by id (as of the start of the tick).
    pub index_of: HashMap<u64, usize>,
    /// `pull_out_room` by vehicle file.
    pub pull_out_rooms: HashMap<std::path::PathBuf, f32>,
    /// Timetable buses taken off the road because the tile under them was unloaded (their
    /// ids), for the timetable to put them back when the tiles come again.
    pub removed_scheduled: Vec<u64>,
    /// One-way lanes that have had their reverse twin added (`add_reverse_twins`).
    pub twinned: hashbrown::HashSet<usize>,
    /// Bodies besides the AI vehicles' that no timetable vehicle may be put into: the
    /// player's vehicle and the LAN players' (set before each `Schedule::tick`).
    pub keep_clear: Vec<crate::collision::Obb>,
    /// LAN play: this game draws the host's traffic instead of its own (`lan_world`).
    pub mirror: bool,
    /// LAN play: where the other players are (host): the traffic is kept around them too.
    pub lan_centers: Vec<DVec3>,
    /// LAN play: where the other players look from (host): what they could see, the
    /// population may not be seen doing either (see `TrafficSim::unseen`).
    pub lan_eyes: Vec<Viewer>,
    /// Cars the last `tick` took off the road (their ids): their sounds and pictures are
    /// for the game to let go (see omsi-app's `Traffic::tick`).
    pub retired: Vec<u64>,
    pub accident: accident::Accidents,
    /// The cars that honked since the game last asked (`horn`): id and whether it is a heavy
    /// vehicle. The stock cars' sounds have nothing on `ev_AI_Horn`, so the game plays
    /// OMSI's own AI horn for them.
    pub honked: Vec<(u64, bool)>,
    /// The LAN players' vehicles as of this tick (`others` is taken for the tick's scene):
    /// the lane changes look at them (`players_on`).
    pub others_now: Vec<PlayerBox>,
    /// `OMSI_TRAFFIC_STATS`: the flow statistics of the run (see `stats`).
    pub stats: Option<Box<stats::TrafficStats>>,
    /// Whether the scripts and animations of the cars run in this call's last step (the
    /// game sets it for the frame's last tick of the fixed simulation step; true by
    /// default). The bodies move in every step; the scripts, the animations and the sounds
    /// they trigger once a frame, as Omsi.exe runs them - run in every 20 ms step they cost
    /// up to four times as much as a frame had time for at low frame rates, and the frame
    /// rate fell the further the slower it already was (big maps, heavy AI lists).
    pub scripts_due: bool,
    /// The step running now runs the scripts (see `scripts_due`).
    pub step_scripts: bool,
    /// How far this frame's picture is from the step before the last to the last (0..1).
    pub frame_alpha: f32,
    /// Every car's parts as they stood before the last step, by id (see `fixed_step`).
    pub poses: fixed_step::StepPoses,
    /// Cars taken off the road, by `Removal` (diagnostics).
    pub removals: [u64; Removal::COUNT],
    /// The traffic that follows Omsi.exe runs in place of this one's own
    /// step (`omsi_run`).
    pub omsi: Option<Box<omsi_run::OmsiRun>>,
}
