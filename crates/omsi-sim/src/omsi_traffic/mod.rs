//! AI traffic as Omsi.exe runs it (docs/OMSI_TRAFFIC.md): the path network, its crossings,
//! the reservations of the look ahead, driving, random traffic coming and going, the traffic lights and the timetable vehicles. Independent of `ai_traffic` and `traffic`.

mod ailist;
mod bodies;
mod bogie;
mod bus;
mod crossing;
mod density;
mod drive;
mod fleet;
mod game;
mod lanes;
mod lateral;
mod lights;
mod look;
mod near;
mod network;
mod passengers;
mod path;
mod people;
mod place;
mod quota;
mod rail;
mod rules;
mod schedule;
mod spawn;
mod speed;
mod stops;
mod timetable;
mod timetable_build;
mod train;
mod vehicle;

#[cfg(test)]
mod bus_arrival_tests;
#[cfg(test)]
mod bus_tests;
#[cfg(test)]
mod drive_tests;
#[cfg(test)]
pub(crate) mod game_tests;
#[cfg(test)]
mod lights_tests;
#[cfg(test)]
mod look_tests;
#[cfg(test)]
mod network_tests;
#[cfg(test)]
mod passengers_tests;
#[cfg(test)]
mod people_tests;
#[cfg(test)]
mod rail_tests;
#[cfg(test)]
mod scenario_tests;
#[cfg(test)]
mod spawn_tests;
#[cfg(test)]
mod timetable_tests;
#[cfg(test)]
mod train_tests;

pub use ailist::{AiGroup, AiList, AiType};
pub use bodies::{BodiesState, FlatBox, UserVehicle, bodies_on_path, check_boxes, user_vehicle};
pub use bogie::{
    BodyMotion, Bogie, BogieSpec, Bogies, FLANGE_PLAY, Limits, Osc, RailEnh, TileState, noise,
};
pub use bus::{
    Bus, Ctx, InstantDoors, NoPassengers, Passengers, STOP_ORDER_GAP, STOP_ORDER_NEAR, ScriptVars,
    Station, VehicleScript, driven_against,
};
pub use crossing::{CrossingSpan, calc_crossing};
pub use density::{DayKind, PathDens, PathLine, Settings, TrafficDensities, VehGroup};
pub use drive::{BodyPose, Env, Lost, PaiMode, Sollwerte, Vehicle, player_look, step_all};
pub use fleet::{Fleet, RvFile};
pub use game::{
    FrameChanges, Game, ListedGroup, ListedVehicle, ObjectInput, OnPath, PEOPLE_FIRST_ID,
    PLAYER_ID, PlayerBody, RouteInput, Setup, SplineInput, TILE, Tick, TileChange, TileInput,
    lists, locate,
};
pub use lanes::{
    LaneRoom, TrackList, check_path, decide_change, execute_change, must_leave, neighbour,
    scheduled_change, switch_path,
};
pub use lateral::{
    Steering, curve_offset, curve_weight, einordnen, held_back, rel_pos_error, steer, target_x,
    x_left_max, x_right_max,
};
pub use lights::{
    BLOCKING_OPEN, DEFAULT_APPROACH_DIST, LampLink, LampVars, Light, LightGroup, LightPhase,
    LightProgram, LightStop, Lights, PHASE_OFF, REQUEST_FRAMES, blockiert_of, blocking_phase,
    phase_at,
};
pub use look::{
    Koll, LookAhead, LookHooks, LookRequest, NoHooks, PathStep, due_this_frame, street_conditions,
};
pub use near::NearTiles;
pub use network::{
    Network, ObjectGround, ObjectPathSpec, SplinePathSpec, Tile, deform_specs, object_specs,
    spline_specs,
};
pub use passengers::{
    BusState, BusView, Cabin, EntryProp, NoTickets, PeopleFrame, Seat, Tickets, nearest_entry,
    random_free_seat,
};
pub use path::{
    GroupId, GroupKind, LightLink, Occupancy, PathCrossing, PathGroup, PathId, PathLink,
    PathSegment, Reservation, TYP_FOOT, TYP_RAIL, TYP_ROAD, wrap_pi,
};
pub use people::{Mode, ModeEx, People, Person, SubMode};
pub use place::{ActorId, Actors, Driver, PathInfo, PathPos, Pose};
pub use rail::{
    Rail, Route, RouteSpec, SIGNAL_MARGIN, SWITCH_BLOCK, SWITCH_REACH, SWITCH_TOLERANCE, Switch,
};
pub use rules::PathRule;
pub use schedule::{SchedFrame, Schedule};
pub use spawn::{
    Frame, MainBody, Placement, Traffic, draw_place, parked_spots, set_new_path, too_near,
};
pub use speed::{
    Forces, Pedals, ai_stdbrems, askew_limit, braking_curve, closing_factor, integrate,
    kurven_a_max_driving, max_speed, normbrakedist, pedals, planned, speed_for_freedist,
    speed_ratio, stop_rule,
};
pub use stops::{
    Alighting, Arrival, NextBus, Stop, StopCall, Terminus, TourVehicle, WaitPlace,
    refresh_schedule, short_time_factor,
};
pub use timetable::{
    Busstop, Line, LinkPlace, NO_PATH, PathKey, Profile, StnLink, StopTime, Timetable, Today, Tour,
    TourEntry, Track, TrackEntry, Trip, ValidOn, loaded_radius, tile_unwanted, tile_wanted,
};
pub use timetable_build::{ManualTime, build_timetable, profile_times};
pub use train::{CarSpec, CarState, ConsistCar, Couples, TrailingCar, Train, TrainCar, consist};
pub use vehicle::{DelphiRandom, Densities, RuleDensities, VehicleParams, type_fits};
