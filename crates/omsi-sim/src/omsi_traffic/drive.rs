//! A road vehicle's AI tick and its move along the path (§3.5, §3.6, §3.10):
//! `TRoadVehicleInst.CalculatePAI` and `CalculatePath`.

use glam::DVec3;

use std::sync::atomic::{AtomicBool, Ordering};

use super::bodies::{BodiesState, UserVehicle, bodies_on_path, check_boxes, user_vehicle};
use super::lanes::{
    LaneRoom, TrackList, check_path, decide_change, execute_change, must_leave, scheduled_change,
    switch_path, usable_neighbour,
};
use super::lateral::{
    Steering, curve_offset, curve_weight, einordnen, held_back, rel_pos_error, steer, target_x,
    x_right_max,
};
use super::look::{LookAhead, LookHooks, LookRequest, PathStep, due_this_frame, street_conditions};
use super::network::Network;
use super::path::{PathLink, TYP_RAIL};
use super::place::{ActorId, Actors, Driver, PathInfo, Pose};
use super::speed::{
    END_OF_NETWORK_KMH, Forces, Pedals, ai_stdbrems, askew_limit, braking_curve, integrate,
    kurven_a_max_driving, max_speed, normbrakedist, pedals, planned, speed_for_freedist,
    speed_ratio, stop_rule,
};
use super::vehicle::{DelphiRandom, Densities, VehicleParams};

/// §1.6: the indicator of a path ahead is taken over within this distance (m).
pub const BLINKER_REACH: f32 = 100.0;
/// §2.5: random traffic standing this long makes no more reservations (s).
pub const WAIT_NO_RESERVE: f32 = 100.0;
/// §2.5: and standing this long it is taken off the network (s).
pub const WAIT_REMOVE: f32 = 200.0;
/// §3.4: a push by an emergency vehicle lapses after this long (s).
pub const PUSH_LAPSE: f64 = 2.0;

/// `TPathSollwerte` (§3.1).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Sollwerte {
    /// Target speed, km/h.
    pub v: f32,
    /// Target lateral position on the path.
    pub x: f32,
    pub curve_x_offset: f32,
    pub ai_stdbrems: f32,
}

/// `PAI_Mode` (§3.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaiMode {
    Off,
    Standing,
    Driving,
}

/// Why a vehicle's path became −1 (§2.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lost {
    EndOfNetwork,
    /// On a one-way path against its direction (§3.10).
    WrongWay,
    /// Random traffic that stood 200 s.
    StoodTooLong,
    /// On a path of a tile that is not near (`CheckPath`, §2.5).
    OffNearTiles,
    /// Its path's tile was unloaded (§2.5).
    TileUnloaded,
    /// It has no path yet, or `SetNewPath` found none for it (§2.6).
    Unplaced,
}

/// The body in the world (§3.10 `GetGlobalPosition`): its origin, and its angles in
/// radians as the world has them (pitch: nose up, roll: right side down).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BodyPose {
    pub pos: DVec3,
    /// Clockwise from north.
    pub heading: f64,
    pub pitch: f64,
    pub roll: f64,
}

/// ClassicOMSI's option "AI drivers honk": `allowhupen` reaches the vehicle, which in
/// Omsi.exe it never does (§3.9). Off, the AI never honks, as there.
pub static AI_HORN: AtomicBool = AtomicBool::new(false);

/// What a tick needs from the world around the vehicles.
pub struct Env<'a, D: Densities> {
    pub net: &'a mut Network,
    pub dens: &'a mut D,
    pub rng: &'a mut DelphiRandom,
    /// The vehicles the player drives (§3.4 block V).
    pub users: &'a [UserVehicle],
    /// The simulation clock (s) and the frame's time (s).
    pub now: f64,
    pub dt: f32,
    pub frame: u32,
    /// `PAI_MaxMue`: the grip of the weather (§3.10).
    pub mue: f32,
}

/// The AI's part of `TRoadVehicleInst`.
#[derive(Debug, Clone, PartialEq)]
pub struct Vehicle {
    pub info: PathInfo,
    pub params: VehicleParams,
    pub mode: PaiMode,
    pub soll: Sollwerte,
    /// km/h.
    pub tacho: f32,
    pub pedals: Pedals,
    /// What the vehicle's script made of the pedals at its last run (§3.10 step 3); None for
    /// a vehicle that runs no script, which drives on `VehicleParams::stand_in`.
    pub forces: Option<Forces>,
    pub steering: Steering,
    /// `PAI_Stop`.
    pub stop: bool,
    /// `PAI_waittime` (s).
    pub waittime: f32,
    pub freedist: f32,
    pub kolltype: i32,
    /// For the log: what set the free distance at the last look ahead, and which body.
    pub held_by: (&'static str, u32),
    /// The target speed the last look ahead gave (km/h).
    pub look_v: f32,
    /// `PAI_wagenwinkel` (rad).
    pub wagenwinkel: f32,
    /// `PAI_MovingDistance`: the last move along the path's axis (m).
    pub moving: f32,
    /// `SetSoll`: while > 0 the lateral position jumps to its target.
    pub set_soll: u8,
    /// `visible_logical`: on a tile that is being drawn (§3.10).
    pub visible: bool,
    /// A timetable vehicle's track (part 5).
    pub track: Option<TrackList>,
    /// `PAI_approaching_busstop` with its lateral target (§5.6).
    pub approach_x: Option<f32>,
    /// ClassicOMSI's own: the pass of a standing vehicle under way (`passing`).
    pub pass: Option<super::passing::Pass>,
    /// Since when it stands behind a body (`passing`).
    pub behind_since: Option<f64>,
    /// It asked for a lane change to get round a standing body (`passing`).
    pub round_change: bool,
    /// The side it last asked for in vain.
    pub round_tried: i8,
    /// The clock when that lane change was made.
    pub changed_round: f64,
    passing: bool,
    /// Which vehicle of the AI list it is (§2.4).
    pub model: usize,
    pub pose: BodyPose,
    pub brake_light: bool,
    /// `PAI_lasthorn` (s) and whether the horn went this tick (§3.9).
    pub last_horn: f64,
    pub horn: bool,
    /// `allowhupen`: never set in Omsi.exe (§3.9); set with `AI_HORN`.
    pub allow_horn: bool,
    /// Set when the vehicle's path became −1; part 2 takes the vehicle off.
    pub lost: Option<Lost>,
    /// A crash took it off its path (`pathfixed` cleared, 0x7ae334 through 0x613c4c): it
    /// stands where it is until `reset_crash`.
    pub crashed: bool,
    /// The last times it was taken off its path, for the log: why, where, how often.
    pub losses: (u32, Vec<(Lost, super::path::PathId, f32)>),
    /// Vehicles this one pushed on in its last look ahead (§3.4).
    pub pushes: Vec<(ActorId, f32)>,
    /// §8.4: the track entry of its next stop while it is not about to leave it; a rail
    /// vehicle asks for no signal route beyond that entry.
    pub hold_routes_after: Option<usize>,
}

/// The walk's part of §3: blocks E, G, H, O, P, R, T, U.
struct DriveLook<'a, A: Actors + ?Sized, D: Densities> {
    actors: &'a A,
    dens: &'a D,
    rng: &'a mut DelphiRandom,
    track: Option<&'a TrackList>,
    track_entry: usize,
    hold_routes_after: Option<usize>,
    forks: [Option<(super::path::PathId, i32)>; 5],
    counter: u8,
    kurven_a_max: f32,
    ignore_limits: bool,
    lever: f32,
    blinker: u8,
    curve_x_offset: f32,
    dist_l: Option<f32>,
    dist_r: Option<f32>,
    bodies: BodiesState,
}

impl<'a, A: Actors + ?Sized, D: Densities> DriveLook<'a, A, D> {
    /// The walk's state for the copy `me` of the vehicle's place.
    #[allow(clippy::too_many_arguments)]
    fn new(
        actors: &'a A,
        dens: &'a D,
        rng: &'a mut DelphiRandom,
        track: Option<&'a TrackList>,
        me: &PathInfo,
        kurven_a_max: f32,
        ai_stdbrems: f32,
        dt: f32,
    ) -> Self {
        DriveLook {
            actors,
            dens,
            rng,
            track,
            track_entry: track.map_or(0, |t| t.entry),
            hold_routes_after: None,
            forks: me.forks,
            counter: 0,
            kurven_a_max,
            ignore_limits: me.emergency || me.pushed >= 0.0,
            lever: 1.5 * me.z_f,
            blinker: me.blinker,
            curve_x_offset: 0.0,
            dist_l: None,
            dist_r: None,
            bodies: BodiesState {
                seen_group: None,
                nothing_beside: true,
                v: 0.0,
                pushes: Vec::new(),
                siren: false,
                ai_stdbrems,
                dt,
                ped: false,
            },
        }
    }

    fn speed_of(&self, net: &Network, me: &PathInfo, id: super::path::PathId) -> f32 {
        let seg = net.path(id).unwrap();
        planned(
            max_speed(seg, net.maxspeed, self.kurven_a_max, self.ignore_limits),
            me.rowdy_factor,
        )
    }
}

impl<A: Actors + ?Sized, D: Densities> LookHooks for DriveLook<'_, A, D> {
    fn enter_path(&mut self, net: &Network, me: &PathInfo, step: &PathStep, out: &LookAhead) {
        let seg = net.path(step.id).unwrap();
        if step.first {
            self.bodies.v = self.speed_of(net, me, step.id);
        }
        if !self.bodies.ped && self.blinker == 0 && seg.blinker > 0 && step.d < BLINKER_REACH {
            self.blinker = seg.blinker as u8;
        }
        if out.kolltype == 2 || self.bodies.ped || me.railroad {
            return;
        }
        for (left, dist) in [(true, &mut self.dist_l), (false, &mut self.dist_r)] {
            if dist.is_none() && !usable_neighbour(net, self.dens, me, seg, step.reverse, left) {
                *dist = Some(step.d);
            }
        }
    }

    fn choose_link(
        &mut self,
        net: &Network,
        me: &PathInfo,
        from: &PathStep,
        links: &[PathLink],
    ) -> Option<usize> {
        let track = self.track.map(|t| (t, &mut self.track_entry));
        switch_path(
            net,
            self.dens,
            self.rng,
            me,
            from.id,
            links,
            &mut self.forks,
            &mut self.counter,
            track,
        )
    }

    fn after_lights(&mut self, net: &mut Network, me: &PathInfo, step: &PathStep) {
        let Some(track) = self.track else { return };
        if !me.railroad
            || me.veh_type != Driver::Timetable
            || track.entries.get(self.track_entry) != Some(&step.id)
            || self
                .hold_routes_after
                .is_some_and(|stop| stop < self.track_entry)
        {
            return;
        }
        net.request_routes(track, self.track_entry, step.reverse);
    }

    fn on_path(&mut self, net: &Network, me: &PathInfo, step: &PathStep, out: &mut LookAhead) {
        let seg = net.path(step.id).unwrap();
        if !me.railroad && seg.typ != TYP_RAIL {
            let s = if step.reverse { -1.0 } else { 1.0 };
            let r = seg.curve.radius as f32 * s;
            let weight = curve_weight(step.d, step.d + step.length, self.lever);
            // (the shift is toward the inside of the curve; in the path's x that is `s` times it)
            self.curve_x_offset += weight * curve_offset(r, self.lever, net.lht) * s;
        }
        bodies_on_path(net, self.actors, me, step, &mut self.bodies, out);
    }

    fn next_path(
        &mut self,
        net: &Network,
        me: &PathInfo,
        from: &PathStep,
        next: Option<&PathStep>,
        out: &mut LookAhead,
    ) {
        let d = from.d + from.length;
        let v_next = next.map_or(END_OF_NETWORK_KMH, |n| self.speed_of(net, me, n.id));
        let cap = if d > 0.0 {
            braking_curve(v_next, self.bodies.ai_stdbrems, d)
        } else {
            v_next
        };
        self.bodies.v = self.bodies.v.min(cap);
        if next.is_none() && d >= 0.0 && d < out.freedist {
            out.kolltype = 0;
        }
    }
}

impl Vehicle {
    /// A vehicle standing on `info`'s place, driving (`PAI_Mode` 2), visible.
    pub fn new(mut info: PathInfo, params: VehicleParams, net: &Network) -> Vehicle {
        params.apply(&mut info);
        let mut v = Vehicle {
            info,
            params,
            mode: PaiMode::Driving,
            soll: Sollwerte::default(),
            tacho: 0.0,
            pedals: Pedals::default(),
            forces: None,
            steering: Steering::default(),
            stop: false,
            waittime: 0.0,
            freedist: 0.0,
            kolltype: -1,
            held_by: ("", 0),
            look_v: 0.0,
            wagenwinkel: 0.0,
            moving: 0.0,
            set_soll: 0,
            visible: true,
            track: None,
            approach_x: None,
            pass: None,
            behind_since: None,
            round_change: false,
            round_tried: 0,
            changed_round: f64::MIN,
            passing: false,
            model: 0,
            pose: BodyPose {
                pos: DVec3::ZERO,
                heading: 0.0,
                pitch: 0.0,
                roll: 0.0,
            },
            brake_light: false,
            last_horn: 0.0,
            horn: false,
            allow_horn: false,
            lost: None,
            crashed: false,
            losses: (0, Vec::new()),
            pushes: Vec::new(),
            hold_routes_after: None,
        };
        v.tacho = 3.6 * v.info.veloc;
        v.place(net);
        v
    }

    /// The driver's temper, drawn between the file's `rowdy_factor_min` and `_max`.
    pub fn draw_rowdy(&mut self, rng: &mut DelphiRandom) {
        let p = &self.params;
        self.info.rowdy_factor =
            p.rowdy_factor_min + rng.unit() * (p.rowdy_factor_max - p.rowdy_factor_min);
    }

    /// §3.6: the look ahead of modes 1 and 2 with the lane change blocks after it. False
    /// when it did not run (random traffic, seven frames of eight).
    fn look<D: Densities>(
        &mut self,
        env: &mut Env<'_, D>,
        actors: &(impl Actors + ?Sized),
        kurven_a_max: f32,
        reserve: bool,
        real_check: bool,
    ) -> bool {
        if real_check && !due_this_frame(&self.info, env.frame) {
            return false;
        }
        let Some(seg) = env.net.path(self.info.path) else {
            return false;
        };
        self.allow_horn = false;
        if !super::passing::held(self.held_by) || self.info.veloc.abs() > 0.3 {
            self.behind_since = None;
        } else if self.behind_since.is_none() {
            self.behind_since = Some(env.now);
        }
        let pass = super::passing::update(
            env.net,
            actors,
            &self.info,
            self.pass.take(),
            self.held_by,
            env.now,
            self.behind_since.map_or(0.0, |t| env.now - t),
        );
        if pass.is_some() != self.passing {
            log::debug!(
                "omsi pass: {} {} at ({:.0}, {:.0})",
                self.info.id.0,
                if pass.is_some() { "begins" } else { "ends" },
                self.info.pose.pos.x,
                self.info.pose.pos.y
            );
        }
        self.passing = pass.is_some();
        self.pass = pass;
        if self.round_change && self.info.spurwechsel == 0 {
            self.round_change = false;
            self.changed_round = env.now;
            log::debug!("omsi pass: {} changed lane", self.info.id.0);
        } else if self.round_change
            && (self.held_by.0 != "body ahead" || env.now - self.info.spurwechsel_time > 12.0)
        {
            self.round_tried = self.info.spurwechsel;
            log::debug!("omsi pass: {} gives the lane change up", self.info.id.0);
            self.info.spurwechsel = 0;
            self.round_change = false;
        }
        if self.pass.is_none() && env.now - self.changed_round > 20.0 {
            let waited = self.behind_since.map_or(0.0, |t| env.now - t);
            if let Some(side) = super::passing::change_round(
                env.net,
                actors,
                &self.info,
                self.held_by,
                waited,
                self.round_tried,
            ) {
                self.info.spurwechsel = side;
                self.info.spurwechsel_time = env.now;
                self.round_change = true;
                log::debug!(
                    "omsi pass: {} asks for the lane to the {} round {}",
                    self.info.id.0,
                    if side < 0 { "left" } else { "right" },
                    self.held_by.1
                );
            }
        }
        let info = &mut self.info;
        info.rel_pos_error = if info.railroad {
            0
        } else {
            rel_pos_error(seg, info)
        };
        let blinker = if info.veh_type == Driver::Player {
            info.blinker
        } else if info.spurwechsel < 0 || info.rel_pos_error > 0 {
            2
        } else if info.spurwechsel > 0 || info.rel_pos_error < 0 {
            3
        } else {
            0
        };
        let mut copy = info.clone();
        copy.blinker = blinker;
        if let Some(x) = self.pass.as_ref().and_then(|p| p.x(info.path)) {
            copy.path_pos.x = x;
            copy.rel_pos_error = 0;
            copy.blinker = 0;
            copy.rounding = true;
        }
        let req = LookRequest {
            max_dist: self.params.max_dist(info.emergency),
            reserve_paths: reserve,
            ped: false,
        };
        let mut hooks = DriveLook::new(
            actors,
            &*env.dens,
            &mut *env.rng,
            self.track.as_ref(),
            &copy,
            kurven_a_max,
            self.soll.ai_stdbrems,
            env.dt,
        );
        hooks.hold_routes_after = self.hold_routes_after;
        let mut out = street_conditions(env.net, actors, &copy, &req, &mut hooks);
        let room = LaneRoom {
            dist_l: hooks.dist_l.unwrap_or(req.max_dist),
            dist_r: hooks.dist_r.unwrap_or(req.max_dist),
            nothing_beside: hooks.bodies.nothing_beside,
        };
        let (forks, blinker_out, curve, state) = (
            hooks.forks,
            hooks.blinker,
            hooks.curve_x_offset,
            hooks.bodies,
        );
        info.leftfree = 100.0;
        info.rightfree = 100.0;
        if !env.users.is_empty() {
            let boxes = check_boxes(
                info,
                self.tacho,
                self.soll.ai_stdbrems,
                self.steering.inv_lenk_r_ist,
            );
            for u in env.users {
                if user_vehicle(info, u, &boxes, &mut out) && AI_HORN.load(Ordering::Relaxed) {
                    self.allow_horn = true;
                }
            }
        }
        if let Some(track) = &mut self.track {
            scheduled_change(env.net, info, track);
        }
        let leave = must_leave(env.net, &*env.dens, info);
        decide_change(env.net, &*env.dens, info, &room, leave, env.now);
        execute_change(env.net, env.dens, info, &room, env.now, &mut out);
        info.blinker = blinker_out;
        info.forks = forks;
        info.einordnen = einordnen(out.freedist, out.free_left, out.free_right, out.free_centre);
        if out.siren || state.siren {
            info.siren = 1.0;
        }
        self.freedist = out.freedist;
        self.kolltype = out.kolltype;
        self.held_by = out.held_by;
        if self.pass.is_none()
            && env.now - self.changed_round > 20.0
            && super::passing::waits_to_pass(env.net, actors, &self.info, self.held_by)
        {
            self.freedist = (self.freedist - super::passing::SWING_ROOM).max(0.0);
        }
        self.look_v = state.v;
        self.soll.curve_x_offset = curve;
        self.pushes = state.pushes;
        true
    }

    /// §3.5, §3.6 `CalculatePAI` (0x7d9398): targets, pedals and steering for this frame.
    pub fn calculate_pai<D: Densities>(
        &mut self,
        env: &mut Env<'_, D>,
        actors: &(impl Actors + ?Sized),
    ) {
        if let Some(last_soll_x) = self.pai_look(env, actors) {
            self.pai_act(env, last_soll_x);
        }
    }

    /// The first half of `CalculatePAI`: the mode's look ahead and target speed. Part 5's
    /// stop logic runs between the halves (§5.6, §5.7). `None` when there is nothing more
    /// to do this frame; else the lateral target of the last tick.
    pub fn pai_look<D: Densities>(
        &mut self,
        env: &mut Env<'_, D>,
        actors: &(impl Actors + ?Sized),
    ) -> Option<f32> {
        self.horn = false;
        self.pushes.clear();
        if self.lost.is_some() || self.crashed || env.net.path(self.info.path).is_none() {
            return None;
        }
        if self.info.pushed >= 0.0 && env.now - self.info.pushed_time > PUSH_LAPSE {
            self.info.pushed = -1.0;
        }
        let eilig = self.info.emergency;
        self.soll.ai_stdbrems = ai_stdbrems(
            &self.params,
            self.tacho,
            env.mue,
            self.info.rowdy_factor,
            eilig,
        );
        let last_soll_x = self.soll.x;
        match self.mode {
            PaiMode::Off => {
                let seg = env.net.path(self.info.path).unwrap();
                self.soll.v = 0.0;
                self.soll.x = x_right_max(seg, &self.info, self.info.reverse);
                self.pedals = Pedals::default();
                return None;
            }
            PaiMode::Standing => {
                self.look(env, actors, 1.5, true, false);
                self.soll.v = 0.0;
            }
            PaiMode::Driving => {
                self.info.normbrakedist = normbrakedist(self.tacho, self.soll.ai_stdbrems);
                let reserve = self.waittime < WAIT_NO_RESERVE;
                self.look(env, actors, kurven_a_max_driving(env.mue), reserve, true);
                let mut v = self
                    .look_v
                    .min(speed_for_freedist(self.freedist, self.soll.ai_stdbrems));
                if self.kolltype == 0 {
                    v = v.max(5.0);
                }
                self.soll.v = v;
            }
        }
        Some(last_soll_x)
    }

    /// The second half of `CalculatePAI`: the stop rule, the pedals and the steering.
    pub fn pai_act<D: Densities>(&mut self, env: &mut Env<'_, D>, last_soll_x: f32) {
        let eilig = self.info.emergency;
        let Some(seg) = env.net.path(self.info.path) else {
            return;
        };
        let round = self.pass.as_ref().and_then(|p| p.x(self.info.path));
        self.soll.x = match (self.approach_x, round) {
            (Some(x), _) => x,
            (None, Some(x)) => x,
            (None, None) => target_x(seg, &self.info) + self.soll.curve_x_offset,
        };
        self.steering.approaching_busstop =
            self.approach_x.is_some() || round.is_some() || env.now - self.changed_round < 20.0;
        let nbd = self.info.normbrakedist;
        if self.tacho > 10.0
            && nbd > 0.0
            && self.freedist / nbd < 0.3
            && env.now - self.last_horn > 1.0
            && self.allow_horn
        {
            self.horn = true;
            self.last_horn = env.now;
        }
        self.stop = stop_rule(self.stop, self.freedist, self.kolltype, self.soll.v);
        self.info.waitmode = self.stop;
        self.soll.v = askew_limit(self.soll.v, self.steering.hdg_ist, self.info.veloc);
        // (`q` is negated for `vb_me_reverse`; no AI vehicle drives backwards)
        let mut q = speed_ratio(self.tacho, self.soll.v);
        if self.stop && self.info.veh_type == Driver::Random {
            self.waittime += env.dt;
            if self.waittime > WAIT_REMOVE {
                self.lose(env.net, Lost::StoodTooLong);
                return;
            }
        } else if !self.stop {
            self.waittime = 0.0;
        }
        let lined = env
            .net
            .group(seg.group)
            .is_some_and(|g| g.kind == super::path::GroupKind::Spline);
        let (soll_x, held) = if round.is_some() && !lined {
            (self.soll.x, false)
        } else {
            held_back(&self.info, self.soll.x, last_soll_x)
        };
        self.soll.x = soll_x;
        if held {
            q = q.max(if self.info.veloc.abs() < 2.0 {
                0.9
            } else {
                1.1
            });
        }
        self.pedals = pedals(
            &self.params,
            self.pedals,
            q,
            self.stop,
            eilig,
            self.info.rowdy_factor,
            env.dt,
        );
        self.brake_light = self.pedals.brake > 0.05;
        if self.set_soll > 0 {
            self.info.path_pos.x = self.soll.x;
        }
        steer(
            &mut self.steering,
            &self.params,
            seg,
            &self.info,
            self.soll.x,
            self.soll.v,
            self.tacho,
            env.dt,
        );
    }

    /// §2.5 `ResetCrash` (0x7eaa98): path-bound again with path −1.
    pub fn reset_crash(&mut self, net: &mut Network) {
        if std::mem::take(&mut self.crashed) && self.lost.is_none() {
            self.lose(net, Lost::Unplaced);
        }
    }

    pub(super) fn lose(&mut self, net: &mut Network, why: Lost) {
        self.info.stands = true;
        net.release(self.info.id);
        self.lost = Some(why);
        self.losses.0 += 1;
        self.losses
            .1
            .push((why, self.info.path, self.info.path_pos.z));
        if self.losses.1.len() > 3 {
            self.losses.1.remove(0);
        }
    }

    /// §3.10 `CalculatePath` (0x7df1f8, 0x612ec0): the speed, the move along the path, the
    /// change of path at its end and the body's pose.
    pub fn calculate_path<D: Densities>(&mut self, env: &mut Env<'_, D>) {
        if self.crashed {
            self.info.veloc = 0.0;
            self.tacho = 0.0;
            self.moving = 0.0;
            return;
        }
        if self.lost.is_some() {
            return;
        }
        let Some(seg) = env.net.path(self.info.path) else {
            return;
        };
        if (seg.reverse == 0 && self.info.reverse) || (seg.reverse == 1 && !self.info.reverse) {
            self.lose(env.net, Lost::WrongWay);
            return;
        }
        let physical = self.mode == PaiMode::Standing || self.visible;
        let info = &mut self.info;
        if physical {
            let p = &self.params;
            let f = self.forces.unwrap_or_else(|| p.stand_in(self.pedals));
            let a = f.net(info.veloc) / f.mass;
            info.veloc = integrate(info.veloc, a, env.mue, env.dt);
        } else {
            info.veloc = self.soll.v / 3.6;
        }
        self.advance(env);
    }

    /// §8.6: a trailing car of a train: the speed of the car ahead, then the same move.
    pub fn follow<D: Densities>(&mut self, env: &mut Env<'_, D>, veloc: f32) {
        if self.lost.is_some() {
            return;
        }
        let Some(seg) = env.net.path(self.info.path) else {
            return;
        };
        if (seg.reverse == 0 && self.info.reverse) || (seg.reverse == 1 && !self.info.reverse) {
            self.lose(env.net, Lost::WrongWay);
            return;
        }
        self.info.veloc = veloc;
        self.advance(env);
    }

    /// §3.10 the move (0x612ec0): along the path, onto the next one, and the pose.
    fn advance<D: Densities>(&mut self, env: &mut Env<'_, D>) {
        let Some(seg) = env.net.path(self.info.path) else {
            return;
        };
        let info = &mut self.info;
        let r = seg.curve.radius as f32;
        let x = info.path_pos.x;
        let c = if r == 0.0 { 0.0 } else { 1.0 / r };
        let moving = info.veloc * env.dt / (1.0 - x * c);
        self.moving = moving;
        let turn = if info.reverse {
            std::f32::consts::PI
        } else {
            0.0
        };
        let h = self.steering.hdg_ist.to_radians() + turn;
        info.path_pos.z += h.cos() * moving;
        info.path_pos.x += h.sin() * info.veloc * env.dt;
        if self.params.lenkhebel != 0.0 {
            // (0x6130f5: the path turns the other way for a body driving against it)
            let c_x = match (r == 0.0, info.reverse) {
                (true, _) => 0.0,
                (false, false) => 1.0 / (r - x),
                (false, true) => -1.0 / (r - x),
            };
            let beta = moving * c_x;
            let hdg = self.steering.hdg_ist.to_radians();
            let alpha =
                (hdg + self.wagenwinkel + beta / 2.0).sin() * moving / self.params.lenkhebel;
            self.wagenwinkel += beta - alpha;
            self.steering.inv_lenk_r_ist = (hdg + self.wagenwinkel).tan() / self.params.lenkhebel;
            info.hdg = -self.wagenwinkel;
        } else {
            info.hdg = self.steering.hdg_ist.to_radians();
        }
        self.tacho = 3.6 * info.veloc;
        if self.set_soll > 0 {
            self.set_soll -= 1;
        }
        self.check_path(env);
        if self.lost.is_none() {
            self.place(env.net);
        }
    }

    /// §2.5 `CheckPath` (0x7207c8): onto the next path once the reference point is past
    /// the end of this one; off the network when there is none.
    fn check_path<D: Densities>(&mut self, env: &mut Env<'_, D>) {
        if check_path(
            env.net,
            &*env.dens,
            env.rng,
            &mut self.info,
            &mut self.track,
            Some(&mut self.soll.x),
        ) {
            return;
        }
        // (0x7203be, 0x71f4ed: a timetable vehicle's `trackEntry` moves on with it)
        if let (Driver::Timetable, Some(t)) = (self.info.veh_type, &mut self.track) {
            t.entry += 1;
        }
        self.lose(env.net, Lost::EndOfNetwork);
    }

    /// §3.10 `GetGlobalPosition` (0x714ee8): the body's pose from the path alone. The
    /// point that follows the path is `drehpunkt` ahead of the body's origin.
    pub fn place(&mut self, net: &Network) {
        let Some(seg) = net.path(self.info.path) else {
            return;
        };
        let (z, x) = (self.info.path_pos.z as f64, self.info.path_pos.x as f64);
        let c = &seg.curve;
        let lift = (seg.offset_y + self.params.ai_deltaheight) as f64;
        let (turn, side) = if self.info.reverse {
            (std::f64::consts::PI, -1.0)
        } else {
            (0.0, 1.0)
        };
        let roll = if x.abs() < c.half_cant_width {
            (c.cant_at(z) / 100.0).atan()
        } else {
            0.0
        };
        let heading = seg.heading(self.info.path_pos.z) + turn + self.info.hdg as f64;
        let slope = c.slope_at(z) * side;
        let back = self.params.drehpunkt as f64;
        let (sin, cos) = heading.sin_cos();
        self.pose = BodyPose {
            pos: c.offset_point(z, x, lift) - DVec3::new(sin, cos, slope) * back,
            heading,
            pitch: slope.atan(),
            roll: roll * side,
        };
        self.info.pose = Pose {
            pos: self.pose.pos,
            heading: self.pose.heading,
        };
    }
}

/// One frame of every vehicle, in list order (§1.5, §3.6): occupancy, then each vehicle's
/// AI tick and move, the later ones seeing the earlier ones where they now are.
pub fn step_all<D: Densities>(vehicles: &mut [Vehicle], env: &mut Env<'_, D>) {
    env.net.clear_occupancy();
    for v in vehicles.iter_mut().filter(|v| v.lost.is_none()) {
        env.net.add_occupancy(&mut v.info);
    }
    let mut infos: Vec<PathInfo> = vehicles
        .iter()
        .filter(|v| v.lost.is_none())
        .map(|v| v.info.clone())
        .collect();
    for i in 0..vehicles.len() {
        if vehicles[i].lost.is_some() {
            continue;
        }
        vehicles[i].calculate_pai(env, &infos);
        vehicles[i].calculate_path(env);
        for (id, gap) in std::mem::take(&mut vehicles[i].pushes) {
            if let Some(b) = vehicles.iter_mut().find(|v| v.info.id == id) {
                b.info.pushed = gap;
                b.info.pushed_time = env.now;
            }
            if let Some(s) = infos.iter_mut().find(|s| s.id == id) {
                s.pushed = gap;
                s.pushed_time = env.now;
            }
        }
        let id = vehicles[i].info.id;
        if let Some(slot) = infos.iter_mut().find(|s| s.id == id) {
            *slot = vehicles[i].info.clone();
        }
    }
}

/// §3.6 the player's own look ahead (0x7e5d58), after `info` was set from the vehicle's
/// place, speed and indicator lamps (1 none, 2 left, 3 right, 4 both): 500 m, no indicator
/// written, and no reservations while the headlights are flashed (`light_horn`). The
/// player's vehicle so occupies and reserves paths like an AI vehicle, and its indicator
/// chooses its way at forks.
pub fn player_look<D: Densities>(
    env: &mut Env<'_, D>,
    actors: &(impl Actors + ?Sized),
    info: &mut PathInfo,
    light_horn: bool,
) -> LookAhead {
    if let Some(seg) = env.net.path(info.path) {
        info.rel_pos_error = rel_pos_error(seg, info);
    }
    let req = LookRequest {
        max_dist: 500.0,
        reserve_paths: !light_horn,
        ped: false,
    };
    let copy = info.clone();
    let mut hooks = DriveLook::new(
        actors,
        &*env.dens,
        &mut *env.rng,
        None,
        &copy,
        1.5,
        1.0,
        env.dt,
    );
    let out = street_conditions(env.net, actors, &copy, &req, &mut hooks);
    info.forks = hooks.forks;
    info.einordnen = einordnen(out.freedist, out.free_left, out.free_right, out.free_centre);
    out
}
