//! Coupled sets (§8.5..§8.7): which cars make a train, how it is laid out on the track,
//! how the cars follow the leading one and how the train turns round.

use super::bogie::{BogieSpec, Bogies, TileState};
use super::drive::{Env, Lost, Vehicle};
use super::lanes::{TrackList, check_path};
use super::network::Network;
use super::path::PathId;
use super::place::{ActorId, Driver, PathInfo, Pose};
use super::vehicle::{DelphiRandom, Densities, VehicleParams};

/// A chain that closes on itself is cut here (Omsi.exe has no such limit).
const MAX_CARS: usize = 32;

/// `[couple_front]` and `[couple_back]` of a vehicle file: the neighbour's file and whether
/// it stands turned round.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Couples {
    pub front: Option<(String, bool)>,
    pub back: Option<(String, bool)>,
}

/// One car of a train to be made.
#[derive(Debug, Clone, PartialEq)]
pub struct ConsistCar {
    pub file: String,
    /// It stands turned round in the train.
    pub reversed: bool,
}

/// `MakeVehicle`'s `mode` (§8.5).
#[derive(Clone, Copy, PartialEq)]
enum Mode {
    ToFront,
    ToRear,
    Both,
}

/// §8.5 (0x70b789..0x70bcdf): the cars `MakeVehicle` makes for `first`, from the front of
/// the train to its rear. `couples` reads a vehicle file's neighbours.
pub fn consist(first: &str, couples: &impl Fn(&str) -> Option<Couples>) -> Vec<ConsistCar> {
    make(first, false, Mode::Both, "", couples, &mut MAX_CARS.clone())
}

/// This car and the cars it makes, front to rear.
fn make(
    file: &str,
    reversed: bool,
    mode: Mode,
    asker: &str,
    couples: &impl Fn(&str) -> Option<Couples>,
    left: &mut usize,
) -> Vec<ConsistCar> {
    if *left == 0 {
        return Vec::new();
    }
    *left -= 1;
    let mut cars = vec![ConsistCar {
        file: file.to_string(),
        reversed,
    }];
    let Some(c) = couples(file) else { return cars };
    // (its own back points to the rear of the train unless it stands turned round)
    let (to_rear, to_front) = if reversed {
        (c.front, c.back)
    } else {
        (c.back, c.front)
    };
    for (neighbour, dir) in [(to_rear, Mode::ToRear), (to_front, Mode::ToFront)] {
        let Some((name, turned)) = neighbour else {
            continue;
        };
        if (mode != Mode::Both && mode != dir) || (!turned && name.eq_ignore_ascii_case(asker)) {
            continue;
        }
        let more = make(&name, turned != reversed, dir, file, couples, left);
        if dir == Mode::ToRear {
            cars.extend(more);
        } else {
            cars.splice(0..0, more);
        }
    }
    cars
}

/// What a car's file gives the train code.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct CarSpec {
    /// `[coupling_front]` and `[coupling_back]`: z in the car's frame.
    pub coupling_front: f32,
    pub coupling_back: f32,
    pub bogies: Option<BogieSpec>,
}

/// A car's part in its train.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CarState {
    pub spec: CarSpec,
    /// `reversed`: it stands turned round in the train.
    pub reversed: bool,
    /// `train_pos`: from the last car's reference point, along the train.
    pub train_pos: f32,
    pub bogies: Option<Bogies>,
}

impl CarState {
    pub fn new(spec: CarSpec, reversed: bool) -> CarState {
        CarState {
            spec,
            reversed,
            train_pos: 0.0,
            bogies: None,
        }
    }

    /// From this car's reference point to its coupling at the front of the train, and at
    /// the rear.
    fn to_front(&self) -> f32 {
        if self.reversed {
            -self.spec.coupling_back
        } else {
            self.spec.coupling_front
        }
    }

    fn to_rear(&self) -> f32 {
        if self.reversed {
            self.spec.coupling_front
        } else {
            -self.spec.coupling_back
        }
    }
}

/// A car behind the leading one.
#[derive(Debug, Clone, PartialEq)]
pub struct TrailingCar {
    pub veh: Vehicle,
    pub state: CarState,
}

/// One car of a train the timetable makes, as the vehicle files give it.
#[derive(Debug, Clone, PartialEq)]
pub struct TrainCar {
    pub params: VehicleParams,
    pub spec: CarSpec,
    pub reversed: bool,
    /// Its vehicle of the AI list.
    pub model: usize,
}

/// A coupled set. The leading car's `Vehicle` is kept by whoever drives the train; `tail`
/// are the cars behind it, front to rear.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Train {
    pub lead: CarState,
    pub tail: Vec<TrailingCar>,
    /// `train_reversed`.
    pub reversed: bool,
}

impl Train {
    pub fn new(lead: CarState, tail: Vec<TrailingCar>) -> Train {
        Train {
            lead,
            tail,
            reversed: false,
        }
    }

    /// The train of `cars` (front to rear) behind a leading vehicle made from `cars[0]`:
    /// its other cars as timetable vehicles without a path, with the IDs `id` gives.
    pub fn make(cars: &[TrainCar], net: &Network, mut id: impl FnMut() -> ActorId) -> Train {
        let lead = cars
            .first()
            .map_or_else(CarState::default, |c| CarState::new(c.spec, c.reversed));
        let tail = cars
            .iter()
            .skip(1)
            .map(|c| {
                let path = PathId { tile: 0, path: 0 };
                let info = PathInfo::new(id(), Driver::Timetable, path, 0.0);
                let mut veh = Vehicle::new(info, c.params.clone(), net);
                veh.lost = Some(Lost::Unplaced);
                veh.visible = false;
                veh.model = c.model;
                TrailingCar {
                    veh,
                    state: CarState::new(c.spec, c.reversed),
                }
            })
            .collect();
        Train::new(lead, tail)
    }

    /// The leading car got a new track list: the cars behind and all bogies take it, each
    /// at the last entry up to the leading car's that is its own path (inferred: in
    /// Omsi.exe every car keeps the timetable state by itself).
    pub fn retrack(&mut self, lead: &Vehicle) {
        let Some(list) = &lead.track else { return };
        let at = |path: PathId| {
            let upto = (list.entry + 1).min(list.entries.len());
            let entry = list.entries[..upto]
                .iter()
                .rposition(|p| *p == path)
                .or_else(|| list.entries.iter().position(|p| *p == path))
                .unwrap_or(list.entry);
            Some(TrackList {
                entries: list.entries.clone(),
                entry,
            })
        };
        for c in &mut self.tail {
            c.veh.track = at(c.veh.info.path);
        }
        let states =
            std::iter::once(&mut self.lead).chain(self.tail.iter_mut().map(|c| &mut c.state));
        for b in states.filter_map(|s| s.bogies.as_mut()) {
            for bogie in &mut b.pair {
                bogie.track = at(bogie.info.path);
            }
        }
    }

    /// Every car behind the leading one.
    pub fn ids(&self) -> impl Iterator<Item = ActorId> + '_ {
        self.tail.iter().map(|c| c.veh.info.id)
    }

    /// The place of every car behind the leading one.
    pub fn infos(&self) -> impl Iterator<Item = &PathInfo> {
        self.tail
            .iter()
            .filter(|c| c.veh.lost.is_none())
            .map(|c| &c.veh.info)
    }

    /// The paths of all cars (§8.4: every car occupies the signal routes of its path).
    pub fn paths(&self, lead: &Vehicle) -> Vec<PathId> {
        std::iter::once(lead)
            .chain(self.tail.iter().map(|c| &c.veh))
            .filter(|v| v.lost.is_none())
            .map(|v| v.info.path)
            .collect()
    }

    /// The train's length from the last car's reference point to the leading car's.
    pub fn length(&self) -> f32 {
        self.lead.train_pos
    }

    /// §8.6 (0x7dd14c): the place `lead` was given is where the train's last car goes; the
    /// cars ahead are unrolled from it, coupling on coupling. False when a car ran off the
    /// network: the train then has no path.
    pub fn lay_out(
        &mut self,
        net: &mut Network,
        dens: &impl Densities,
        rng: &mut DelphiRandom,
        lead: &mut Vehicle,
    ) -> bool {
        let n = self.tail.len();
        let mut place = (lead.info.clone(), lead.track.clone());
        let mut behind: Option<(f32, f32)> = None;
        for i in (0..=n).rev() {
            let (veh, state) = match i {
                0 => (&mut *lead, &mut self.lead),
                _ => {
                    let c = &mut self.tail[i - 1];
                    (&mut c.veh, &mut c.state)
                }
            };
            veh.info.path = place.0.path;
            veh.info.path_pos = place.0.path_pos;
            veh.info.reverse = place.0.reverse;
            veh.info.veloc = 0.0;
            veh.track = place.1.clone();
            veh.lost = None;
            let s = if veh.info.reverse { -1.0 } else { 1.0 };
            if let Some((to_front, train_pos)) = behind {
                let gap = to_front + state.to_rear();
                veh.info.path_pos.z += s * gap;
                state.train_pos = train_pos + gap;
                if !check_path(net, dens, rng, &mut veh.info, &mut veh.track, None) {
                    self.lose(net, lead, Lost::EndOfNetwork);
                    return false;
                }
            } else {
                state.train_pos = 0.0;
            }
            state.bogies = state.spec.bogies.map(|spec| {
                Bogies::set(
                    spec,
                    &mut veh.info,
                    &veh.track,
                    state.reversed,
                    behind.is_none(),
                    net,
                )
            });
            veh.place(net);
            behind = Some((state.to_front(), state.train_pos));
            place = (veh.info.clone(), veh.track.clone());
        }
        true
    }

    /// Takes every car off its path.
    pub fn lose(&mut self, net: &mut Network, lead: &mut Vehicle, why: Lost) {
        if lead.lost.is_none() {
            lead.lose(net, why);
        }
        for c in &mut self.tail {
            if c.veh.lost.is_none() {
                c.veh.lose(net, why);
            }
        }
    }

    /// §8.6 (0x7d60c8..0x7d623b), after the leading car's own move: every car behind takes
    /// the speed of the car ahead and moves by itself; then every car's bogies and body
    /// (§8.8). `tile` says how the tile of a path stands.
    pub fn step<D: Densities>(
        &mut self,
        env: &mut Env<'_, D>,
        lead: &mut Vehicle,
        tile: &impl Fn(PathId) -> TileState,
    ) {
        let mut ahead = (lead.lost, lead.info.veloc, lead.visible);
        for c in &mut self.tail {
            c.veh.visible = ahead.2;
            match (ahead.0, c.veh.lost) {
                (Some(why), None) => c.veh.lose(env.net, why),
                (None, None) => c.veh.follow(env, ahead.1),
                _ => {}
            }
            ahead = (c.veh.lost, c.veh.info.veloc, c.veh.visible);
        }
        let mut off = None;
        let cars = std::iter::once((&mut *lead, &mut self.lead))
            .chain(self.tail.iter_mut().map(|c| (&mut c.veh, &mut c.state)));
        for (veh, state) in cars {
            let Some(bogies) = state.bogies.as_mut().filter(|_| veh.lost.is_none()) else {
                continue;
            };
            let near = tile(veh.info.path);
            match bogies.calc(
                env.net,
                &*env.dens,
                env.rng,
                veh.moving,
                env.dt,
                near,
                state.reversed,
            ) {
                Ok(Some(pose)) => {
                    veh.pose = pose;
                    veh.info.pose = Pose {
                        pos: pose.pos,
                        heading: pose.heading,
                    };
                }
                Ok(None) => {}
                Err(()) => {
                    // (0x7de2e4: the car loses its path; a timetable car's entry moves on)
                    if let (Driver::Timetable, Some(t)) = (veh.info.veh_type, &mut veh.track) {
                        t.entry += 1;
                    }
                    off = Some(Lost::EndOfNetwork);
                    veh.lose(env.net, Lost::EndOfNetwork);
                }
            }
        }
        if let (Some(why), true) = (off, lead.lost.is_some()) {
            self.lose(env.net, lead, why);
        }
    }

    /// §8.7 `ReverseTrain` (0x613b48): every car is turned round where it stands and the
    /// last car leads. `lead` is the leading car's vehicle before and after: the cars'
    /// vehicles change places, the leading one keeping the train's ID and its AI state
    /// (in Omsi.exe every car carries its own copy of them).
    pub fn reverse(&mut self, lead: &mut Vehicle) {
        let turn = |veh: &mut Vehicle, state: &mut CarState| {
            veh.info.reverse = !veh.info.reverse;
            state.reversed = !state.reversed;
            if let Some(b) = &mut state.bogies {
                b.turn_round();
            }
        };
        turn(lead, &mut self.lead);
        for c in &mut self.tail {
            turn(&mut c.veh, &mut c.state);
        }
        self.reversed = !self.reversed;
        if self.tail.is_empty() {
            return;
        }
        self.tail.reverse();
        let first = &mut self.tail[0];
        std::mem::swap(&mut first.veh.info.id, &mut lead.info.id);
        first.veh.mode = lead.mode;
        first.veh.stop = lead.stop;
        first.veh.hold_routes_after = lead.hold_routes_after;
        std::mem::swap(&mut first.veh, lead);
        std::mem::swap(&mut first.state, &mut self.lead);
        self.tail.rotate_left(1);
    }
}
