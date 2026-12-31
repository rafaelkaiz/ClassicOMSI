//! The light programs: requests, what a light means for a car, railway signals and
//! points, and the LAN host's light clocks on a client.

use super::*;

impl TrafficSim {
    /// The railway signals' aspects from where the trains are: a signal shows go (1, or 2
    /// with a `[speedlimit]`) while a train's route is about to enter the track its signal
    /// route covers and no other train is on it; otherwise it shows stop (and falls back to
    /// stop behind the train that passed it).
    pub fn signal_aspects(
        &mut self,
        routes: &[omsi_map::ailists::SignalRoute],
        player_rail: Option<(usize, bool)>,
    ) -> hashbrown::HashMap<i64, f32> {
        let mut out: hashbrown::HashMap<i64, f32> = hashbrown::HashMap::new();
        if routes.is_empty() {
            return out;
        }
        // (the signals of the map's blocks show whether their block is free)
        for (id, a) in self.block_aspects() {
            out.insert(id, a);
        }
        // (the traffic's own trains are in its `signal_aspects` below)
        let mut trains: Vec<(i64, Vec<i64>)> = Vec::new();
        // the player's own train (driven on the rails): the lanes ahead of it the way it goes,
        // every branch at a fork (which it takes is not known yet) - its signals stayed at
        // stop, only an AI train ever cleared them
        if let Some((lane, along)) = player_rail.filter(|(l, _)| *l < self.net.lanes.len()) {
            let here = self.net.lanes[lane].key.map(|k| k.id).unwrap_or(-1);
            let mut ahead: Vec<i64> = Vec::new();
            let mut frontier = vec![lane];
            for _ in 0..6 {
                let mut next = Vec::new();
                for l in frontier {
                    let nb: Vec<usize> = if along {
                        self.net.lanes[l].next.clone()
                    } else {
                        self.net.prev.get(l).cloned().unwrap_or_default()
                    };
                    for n in nb {
                        if let Some(k) = self.net.lanes.get(n).and_then(|x| x.key) {
                            if !ahead.contains(&k.id) {
                                ahead.push(k.id);
                            }
                        }
                        next.push(n);
                    }
                }
                frontier = next;
                if frontier.len() > 32 {
                    break;
                }
            }
            trains.push((here, ahead));
        }
        if omsi_cfg::flags::OMSI_DEBUG_SIGNALS.is_set() {
            // where the player's train stands and which routes it is on or coming to
            if let Some((here, ahead)) = trains.last() {
                let on: Vec<i64> = routes
                    .iter()
                    .filter(|r| r.entries.iter().any(|e| e[0] == *here))
                    .map(|r| r.signal.0)
                    .collect();
                let to: Vec<i64> = routes
                    .iter()
                    .filter(|r| {
                        r.entries
                            .iter()
                            .any(|e| ahead.contains(&e[0]) && e[0] != *here)
                    })
                    .map(|r| r.signal.0)
                    .collect();
                thread_local!(static LAST: std::cell::RefCell<(i64, Vec<i64>, Vec<i64>)> = const { std::cell::RefCell::new((i64::MIN, Vec::new(), Vec::new())) });
                LAST.with(|l| {
                    if *l.borrow() != (*here, on.clone(), to.clone()) {
                        log::info!("signals: the train is on piece {here}, on the routes of signals {on:?}, coming to those of {to:?} ({} pieces ahead)", ahead.len());
                        *l.borrow_mut() = (*here, on, to);
                    }
                });
            }
        }
        for r in routes {
            let pieces: hashbrown::HashSet<i64> = r.entries.iter().map(|e| e[0]).collect();
            let occupied = trains.iter().any(|(here, _)| pieces.contains(here));
            let wanted = trains.iter().any(|(here, ahead)| {
                !pieces.contains(here) && ahead.iter().any(|id| pieces.contains(id))
            });
            let aspect = if wanted && !occupied {
                if r.speed_limit.is_some() { 2.0 } else { 1.0 }
            } else {
                0.0
            };
            let e = out.entry(r.signal.0).or_insert(0.0);
            *e = e.max(aspect);
        }
        if let Some(run) = self.omsi.as_ref() {
            for (signal, aspect) in run.game.signal_aspects() {
                let e = out.entry(signal).or_insert(0.0);
                *e = e.max(aspect);
            }
        }
        out
    }

    /// The switches the trains need set: (map object, `[path]` index) of the next lanes of
    /// every train's timetable route. A train throws the points ahead of it to the
    /// `[switchdir]` of the path its route takes (see `World::set_switches`).
    /// `NextSignal` of the railway signals as the traffic that follows Omsi.exe gives it;
    /// none where that traffic does not run.
    pub fn signal_nexts(&self) -> Option<hashbrown::HashMap<i64, f32>> {
        let run = self.omsi.as_ref()?;
        Some(run.game.signal_nexts().into_iter().collect())
    }

    pub fn switch_requests(&self) -> Vec<(i64, u16)> {
        self.omsi
            .as_ref()
            .map(|run| run.thrown.clone())
            .unwrap_or_default()
    }

    /// `OMSI_DEBUG_LIGHTS`: every change of the lights of the chosen programs, with the
    /// game time and the program's cycle position.
    pub fn log_lights(&mut self) {
        let Some(sel) = self.light_log.as_deref() else {
            return;
        };
        let near = sel.eq_ignore_ascii_case("near");
        let chosen: Vec<usize> = sel
            .split(',')
            .filter_map(|v| v.trim().parse().ok())
            .collect();
        let viewer = self.camera;
        for (ci, c) in self.lights.iter().enumerate() {
            let pick = sel.eq_ignore_ascii_case("all")
                || chosen.contains(&ci)
                || (near && viewer.is_some());
            if !pick {
                continue;
            }
            if near {
                // the programs within 150 m of the camera (by the lanes they control)
                let vp = viewer.unwrap();
                let close = self.net.lanes.iter().any(|l| {
                    l.traffic_light.map(|t| t.0) == Some(ci) && (l.start() - vp).length() < 150.0
                });
                if !close {
                    continue;
                }
            }
            for li in 0..c.lights.len() {
                let s = c.state(li);
                let prev = self.light_prev[ci][li];
                if s != prev {
                    let h = self.day_time.rem_euclid(86400.0);
                    log::info!(
                        "light {ci}.{li}: {:?} ({s}) at {:02}:{:02}:{:05.2} (cycle {:.2} of {:.0} s{}{})",
                        TrafficLightController::aspect(s),
                        (h / 3600.0) as u32,
                        ((h / 60.0) % 60.0) as u32,
                        h % 60.0,
                        c.time,
                        c.cycle_len(),
                        if c.held { ", held" } else { "" },
                        if c.request.get(li).copied().unwrap_or(false) {
                            ", requested"
                        } else {
                            ""
                        }
                    );
                    self.light_prev[ci][li] = s;
                }
            }
        }
    }

    /// State of light `li` of controller `c` now and the seconds it keeps showing it (the
    /// pedestrians only start across on a green that lasts).
    pub fn light_state(&self, c: usize, li: usize) -> Option<(i32, f32)> {
        if let Some(run) = &self.omsi {
            return Some((run.light_vars(c, li).0 as i32, 0.0));
        }
        let ctl = self.lights.get(c)?;
        Some((ctl.state(li), ctl.remaining(li)))
    }

    /// Seconds until light `li` of controller `c` changes; none when it is not known.
    pub fn light_time_to_change(&self, c: usize, li: usize) -> Option<f32> {
        if self.omsi.is_some() {
            return None;
        }
        self.lights.get(c)?.time_to_change(li)
    }

    /// Seconds until light `li` of controller `c` lets traffic go (0 while it does).
    pub fn light_until_go(&self, c: usize, li: usize) -> Option<f32> {
        if self.omsi.is_some() {
            return None;
        }
        self.lights.get(c)?.time_until_go(li)
    }

    /// The street lanes a vehicle standing at `pos` facing `heading` is on and will drive
    /// onto within `reach` metres, each with the distance from the vehicle to its start
    /// (0 for the lane it is on): the way straight on and the gentle turns (within 60° of
    /// the lane before), not every branch of a junction.
    pub fn lanes_ahead_of(&self, pos: DVec3, heading: f64, reach: f32) -> Vec<(usize, f32)> {
        let Some((lane, s, _)) = self
            .net
            .lane_along(pos, heading, LaneKind::Street, 4.0, 45.0)
        else {
            return Vec::new();
        };
        let mut out = vec![(lane, 0.0f32)];
        let mut open = vec![(lane, self.net.lanes[lane].length() - s)];
        while let Some((l, to_end)) = open.pop() {
            if to_end > reach || out.len() > 256 {
                continue;
            }
            let end_heading = self.net.lanes[l].headings.last().copied().unwrap_or(0.0);
            for &n in &self.net.lanes[l].next {
                let nl = &self.net.lanes[n];
                if nl.kind != LaneKind::Street || out.iter().any(|o| o.0 == n) {
                    continue;
                }
                let start = nl.headings.first().copied().unwrap_or(end_heading);
                let turn = ((start - end_heading) as f64 + 540.0).rem_euclid(360.0) - 180.0;
                if turn.abs() > 60.0 {
                    continue;
                }
                out.push((n, to_end));
                open.push((n, to_end + nl.length()));
            }
        }
        out
    }

    /// The `TrafficLightPhase` and `TrafficLightApproach` values of light `li` of
    /// controller `c` (for scenery scripts).
    pub fn light_vars(&self, c: usize, li: usize) -> (f32, f32) {
        if let Some(run) = &self.omsi {
            return run.light_vars(c, li);
        }
        self.lights
            .get(c)
            .map(|ctl| {
                (
                    ctl.state(li) as f32,
                    ctl.request.get(li).copied().unwrap_or(false) as i32 as f32,
                )
            })
            .unwrap_or((crate::traffic::UNLINKED_PHASE as f32, 0.0))
    }

    /// The light programs of the crossings within `radius` of `near` (host): (crossing
    /// object, position in the cycle, clock held at a stop point).
    pub fn light_states(&self, near: DVec3, radius: f64) -> Vec<(i64, f64, bool)> {
        if let Some(run) = &self.omsi {
            return run.light_states();
        }
        let mut ctls: Vec<usize> = self
            .net
            .lanes
            .iter()
            .filter(|l| {
                l.traffic_light.is_some()
                    && l.points
                        .first()
                        .map(|p| (*p - near).truncate().length() < radius)
                        .unwrap_or(false)
            })
            .filter_map(|l| l.traffic_light.map(|t| t.0))
            .collect();
        ctls.sort_unstable();
        ctls.dedup();
        self.controller_of_object
            .iter()
            .filter(|(_, c)| ctls.binary_search(c).is_ok())
            .filter_map(|(obj, c)| {
                let ctl = self.lights.get(*c)?;
                Some((*obj, ctl.time, ctl.held))
            })
            .collect()
    }

    /// Where the host's light program of crossing `object` stands (client).
    pub fn set_light_state(&mut self, object: i64, time: f64, held: bool) {
        if let Some(ctl) = self
            .controller_of_object
            .get(&object)
            .and_then(|c| self.lights.get_mut(*c))
        {
            set_mirror_light_clock(ctl, time, held);
        }
    }
}

pub fn mirror_light_tick(ctl: &mut TrafficLightController, dt: f32, day_time: f64) {
    ctl.request.fill(false);
    ctl.select_time_program(day_time);
    ctl.start(day_time);
    if !ctl.held {
        ctl.time = (ctl.time + dt.max(0.0) as f64).rem_euclid(ctl.cycle_len());
    }
}

pub fn set_mirror_light_clock(ctl: &mut TrafficLightController, time: f64, held: bool) {
    // A crossing may receive its first snapshot before its first tick. Mark its clock
    // started now, so the time-of-day seed cannot replace the host's position later.
    ctl.start(time - ctl.offset as f64);
    ctl.time = time.rem_euclid(ctl.cycle_len());
    ctl.held = held;
}

pub fn reset_light_runtime(ctl: &mut TrafficLightController, day_time: f64) {
    // Stop/jump bookkeeping belongs to the clock's previous owner. Keep the program
    // and current position, but discard its old requests and visited points.
    ctl.start(day_time);
    let mut fresh = TrafficLightController::new(ctl.lights.clone(), ctl.cycle);
    fresh.offset = ctl.offset;
    fresh.approach = ctl.approach.clone();
    fresh.stops = ctl.stops.clone();
    // The other programs of the day and the one it was running stay; the clock is seeded
    // from the time of day again, as `start` does.
    fresh.base = ctl.base.clone();
    fresh.times = ctl.times.clone();
    fresh.running = ctl.running;
    fresh.start(ctl.time - ctl.offset as f64);
    *ctl = fresh;
}
