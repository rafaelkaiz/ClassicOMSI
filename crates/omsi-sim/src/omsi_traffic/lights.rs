//! Traffic lights as Omsi.exe runs them (docs/OMSI_TRAFFIC.md part 4): the program of a
//! junction object, its own clock, the state of its paths and the requests of the look ahead.

use std::collections::HashMap;

use omsi_scenery::SceneryObject;

use super::network::Network;

/// §4.2: a light's `[approachdist]` when the file gives none (m).
pub const DEFAULT_APPROACH_DIST: f32 = 10.0;
/// §4.4: a request is dropped this many frames after it was last carried to the light.
pub const REQUEST_FRAMES: u32 = 8;
/// §4.3: `actphase` of a light whose junction has not run yet.
pub const PHASE_OFF: f32 = 12.0;
/// §4.4: `blockingphase` of green and of a dark light.
pub const BLOCKING_OPEN: u8 = 3;

/// `TAmpelPhase`: a phase number and how long it lasts (s).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LightPhase {
    pub phase: u8,
    pub time: f32,
}

/// `TAmpel` (§4.1).
#[derive(Debug, Clone, PartialEq)]
pub struct Light {
    pub name: String,
    pub phases: Vec<LightPhase>,
    /// What the lamps read as `TrafficLightPhase`.
    pub actphase: f32,
    /// 0 red, 1 red and yellow, 2 yellow, 3 green or off.
    pub blockingphase: u8,
    /// What the lamps read as `TrafficLightApproach`: 1.0 while requested.
    pub anforderung: f32,
    pub anforderung_frame: u32,
    pub approach_dist: f32,
}

/// `TAmpelStop`: a `[traffic_light_stop]`, or a `[traffic_light_jump]` when `jumptime` ≥ 0.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LightStop {
    pub light: usize,
    pub time: f32,
    pub jumptime: f32,
    pub if_anf: bool,
}

/// §4.2: the program of an object type, `TComplMapObj.Ampelgroup`.
#[derive(Debug, Clone, PartialEq)]
pub struct LightProgram {
    pub lights: Vec<Light>,
    pub stops: Vec<LightStop>,
    pub cycle: f32,
}

impl LightProgram {
    /// §4.2, §4.3: the program a `.sco` gives; none without a light or with a cycle of 0,
    /// as such an object gets no copy (0x6880a8). Stops and jumps keep their file order.
    pub fn from_sco(sco: &SceneryObject) -> Option<LightProgram> {
        let cycle = sco.traffic_lights_group.unwrap_or(0.0);
        if sco.traffic_lights.is_empty() || !(cycle > 0.0) {
            return None;
        }
        let lights = sco
            .traffic_lights
            .iter()
            .map(|l| Light {
                name: l.name.clone(),
                phases: l
                    .phases
                    .iter()
                    .map(|p| LightPhase {
                        phase: p.state.clamp(0, 255) as u8,
                        time: p.duration,
                    })
                    .collect(),
                actphase: PHASE_OFF,
                blockingphase: BLOCKING_OPEN,
                anforderung: 0.0,
                anforderung_frame: 0,
                approach_dist: l.approach_dist.unwrap_or(DEFAULT_APPROACH_DIST),
            })
            .collect();
        let point = |head: [f32; 3], jumptime: f32| LightStop {
            light: head[0] as usize,
            time: head[1],
            jumptime,
            if_anf: head[2] != 0.0,
        };
        let (mut stop, mut jump) = (sco.traffic_light_stop.iter(), sco.traffic_light_jump.iter());
        let mut stops = Vec::new();
        for is_jump in &sco.traffic_light_order {
            let next = if *is_jump {
                jump.next().map(|j| point([j[0], j[1], j[2]], j[3]))
            } else {
                stop.next().map(|s| point(*s, -1.0))
            };
            stops.extend(next);
        }
        stops.extend(stop.map(|s| point(*s, -1.0)));
        stops.extend(jump.map(|j| point([j[0], j[1], j[2]], j[3])));
        Some(LightProgram {
            lights,
            stops,
            cycle,
        })
    }
}

/// `TAmpelGroup`: the copy of a program a placed object runs (§4.3).
#[derive(Debug, Clone, PartialEq)]
pub struct LightGroup {
    pub tile: u32,
    pub object: i64,
    pub lights: Vec<Light>,
    pub stops: Vec<LightStop>,
    pub zyklus: f32,
    /// Set when a lamp object is tied to one of the lights; the clock stands without it.
    pub running: bool,
    /// The clock (s), from 0 when the tile was built.
    pub ampeltime: f32,
    /// The clock stood at a stop point in the last step.
    pub stood: bool,
}

impl LightGroup {
    /// §4.4 `CalculateAmpeln` for one group (0x688c64..0x6899c3).
    pub fn calculate(&mut self, dt: f32, frame: u32) {
        let old = self.ampeltime;
        let mut t = old + dt;
        if t > self.zyklus {
            t = 0.0;
        }
        let mut passed = true;
        for s in &self.stops {
            let reached = if t >= old {
                t >= s.time && old < s.time
            } else {
                t >= s.time || old < s.time
            };
            if reached && (self.lights[s.light].anforderung > 0.5) != s.if_anf {
                passed = false;
            }
            if !passed {
                if s.jumptime >= 0.0 {
                    passed = true;
                    t = s.jumptime;
                }
                break;
            }
        }
        if passed {
            self.ampeltime = t;
        }
        self.stood = !passed;
        for l in self.lights.iter_mut().filter(|l| !l.phases.is_empty()) {
            l.actphase = phase_at(&l.phases, self.ampeltime) as f32;
            l.blockingphase = blocking_phase(l.actphase);
            if l.anforderung_frame + REQUEST_FRAMES < frame {
                l.anforderung = 0.0;
            }
        }
    }
}

/// §4.4: the phase whose span holds `t`, the durations summed from 0; the last one when
/// none does, whatever its duration (0x689344..0x6895e2).
pub fn phase_at(phases: &[LightPhase], t: f32) -> u8 {
    let Some((last, before)) = phases.split_last() else {
        return PHASE_OFF as u8;
    };
    let mut end = 0.0f32;
    for p in before {
        end += p.time;
        if t < end {
            return p.phase;
        }
    }
    last.phase
}

/// §4.4: the band of a phase number (0x689635..0x689907).
pub fn blocking_phase(actphase: f32) -> u8 {
    if actphase < 3.0 {
        0
    } else if actphase < 6.0 {
        1
    } else if actphase < 9.0 {
        BLOCKING_OPEN
    } else if actphase < 12.0 {
        2
    } else {
        BLOCKING_OPEN
    }
}

/// §4.5: `blockiert` of a path from its light's `blockingphase` (0x711022..0x711047).
pub fn blockiert_of(blockingphase: u8) -> u8 {
    match blockingphase {
        0 => 1,
        1 => 3,
        2 => 4,
        _ => 0,
    }
}

/// §4.3: the light a lamp object reads, found through its `[varparent]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LampLink {
    pub tile: u32,
    pub object: i64,
    pub light: usize,
}

/// §4.3: what a lamp's script reads.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct LampVars {
    /// `TrafficLightPhase`.
    pub phase: f32,
    /// `TrafficLightApproach`.
    pub approach: f32,
}

/// Every tile's `Ampelgroups`.
#[derive(Debug, Clone, Default)]
pub struct Lights {
    pub groups: Vec<LightGroup>,
    by_object: HashMap<(u32, i64), usize>,
}

impl Lights {
    pub fn new() -> Lights {
        Lights::default()
    }

    /// §4.3 (0x6880a8): the copy of `program` for the object `object` of `tile`: clock at
    /// 0, not running, every light open and dark, no request. A stop naming a light the
    /// program does not have gets light 0.
    pub fn add_object(&mut self, tile: u32, object: i64, program: &LightProgram) -> usize {
        let mut stops = program.stops.clone();
        for s in &mut stops {
            if s.light >= program.lights.len() {
                s.light = 0;
            }
        }
        let mut lights = program.lights.clone();
        for l in &mut lights {
            l.actphase = PHASE_OFF;
            l.blockingphase = BLOCKING_OPEN;
            l.anforderung = 0.0;
            l.anforderung_frame = 0;
        }
        let index = self.groups.len();
        self.groups.push(LightGroup {
            tile,
            object,
            lights,
            stops,
            zyklus: program.cycle,
            running: false,
            ampeltime: 0.0,
            stood: false,
        });
        self.by_object.insert((tile, object), index);
        index
    }

    /// §4.3: a tile's groups go when its objects are built again or freed; the lamps tied
    /// to them have to be tied anew.
    pub fn clear_tile(&mut self, tile: u32) {
        self.groups.retain(|g| g.tile != tile);
        self.by_object = self
            .groups
            .iter()
            .enumerate()
            .map(|(i, g)| ((g.tile, g.object), i))
            .collect();
    }

    pub fn group(&self, tile: u32, object: i64) -> Option<&LightGroup> {
        self.by_object
            .get(&(tile, object))
            .map(|i| &self.groups[*i])
    }

    pub fn group_mut(&mut self, tile: u32, object: i64) -> Option<&mut LightGroup> {
        self.by_object
            .get(&(tile, object))
            .map(|i| &mut self.groups[*i])
    }

    /// §4.3 `RefreshAmpelParenting` (0x77d578) for one lamp object: `parent` is the object
    /// its `[varparent]` names, `first_string` its first string variable, read as the index
    /// of the light. Tying a lamp starts the junction's clock.
    pub fn tie_lamp(
        &mut self,
        parent_tile: u32,
        parent: i64,
        first_string: Option<&str>,
    ) -> Option<LampLink> {
        let g = self.group_mut(parent_tile, parent)?;
        let light = usize::try_from(str_to_int(first_string?)?).ok()?;
        if light >= g.lights.len() {
            return None;
        }
        g.running = true;
        Some(LampLink {
            tile: parent_tile,
            object: parent,
            light,
        })
    }

    /// §4.3: `TrafficLightPhase` and `TrafficLightApproach` of a lamp; both 0 for one that
    /// is not tied to a light.
    pub fn lamp(&self, link: Option<LampLink>) -> LampVars {
        link.and_then(|k| self.group(k.tile, k.object)?.lights.get(k.light))
            .map_or(LampVars::default(), |l| LampVars {
                phase: l.actphase,
                approach: l.anforderung,
            })
    }

    /// §4.4 `CalculateAmpeln` (0x688b04): the clock of every running junction on a loaded
    /// tile, at the start of a frame. Not called while the game is paused (0x700ba7).
    pub fn calculate(&mut self, net: &Network, dt: f32, frame: u32) {
        for g in self.groups.iter_mut().filter(|g| g.running) {
            if net.tiles.get(g.tile as usize).is_some_and(|t| t.loaded) {
                g.calculate(dt, frame);
            }
        }
    }

    /// §1.5, §4.5, §4.6 `RefreshBlockings` (0x710fbc), after the frame's look aheads: every
    /// lit path takes its light's state, and a path that was asked for hands the request to
    /// its light.
    pub fn refresh_blockings(&mut self, net: &mut Network, frame: u32) {
        for (t, tile) in net.tiles.iter_mut().enumerate() {
            for seg in tile.paths.iter_mut() {
                let Some(link) = seg.light else { continue };
                let Some(&g) = self.by_object.get(&(t as u32, seg.parent_id)) else {
                    continue;
                };
                let Some(light) = self.groups[g].lights.get_mut(link.index as usize) else {
                    continue;
                };
                seg.blockiert = blockiert_of(light.blockingphase);
                if seg.request {
                    light.anforderung = 1.0;
                    light.anforderung_frame = frame;
                    seg.request = false;
                }
            }
        }
    }
}

/// `StrToInt` (0x42237c) for a lamp's light number: blanks before the number are passed
/// over, anything else that is not a whole number gives none.
fn str_to_int(s: &str) -> Option<i32> {
    s.trim_start_matches(' ').parse().ok()
}
