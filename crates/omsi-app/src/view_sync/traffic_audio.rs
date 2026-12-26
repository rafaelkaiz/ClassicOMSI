//! The AI vehicles' sounds: the view sync's side of the traffic that is heard.

use crate::traffic::Traffic;
use glam::DVec3;
use hashbrown::HashMap;
use std::sync::Arc;

/// A vehicle definition's `[sound_ai]` (else `[sound]`) configuration, the folder its clips
/// are named from, and those clips' files.
pub(crate) struct SoundPlan {
    cfg: Arc<omsi_vehicle::SoundCfg>,
    dir: std::path::PathBuf,
    clips: Vec<std::path::PathBuf>,
}

/// The `SoundPlan` of `def`, made the first time it is asked for (None, remembered too: the
/// definition names no sound, or its configuration does not load).
fn sound_plan(
    plans: &mut HashMap<std::path::PathBuf, Option<Arc<SoundPlan>>>,
    cfgs: &mut HashMap<std::path::PathBuf, Option<Arc<omsi_vehicle::SoundCfg>>>,
    def: &omsi_vehicle::Vehicle,
) -> Option<Arc<SoundPlan>> {
    if let Some(plan) = plans.get(def.path.as_path()) {
        return plan.clone();
    }
    let plan = def
        .sound_ai
        .as_ref()
        .or(def.sound.as_ref())
        .and_then(|rel| {
            let path = omsi_cfg::resolve_path(def.dir(), rel);
            let cfg = cfgs
                .entry(path.clone())
                .or_insert_with(|| {
                    omsi_vehicle::SoundCfg::load(&path)
                        .map_err(|e| log::warn!("{e}"))
                        .ok()
                        .map(Arc::new)
                })
                .clone()?;
            let dir = path.parent().map(|p| p.to_path_buf()).unwrap_or_default();
            let clips = omsi_audio::SoundSet::clip_paths(&cfg, &dir);
            Some(Arc::new(SoundPlan { cfg, dir, clips }))
        });
    plans.insert(def.path.clone(), plan.clone());
    plan
}

impl Traffic {
    pub(crate) fn has_sound_set(&self, id: u64) -> bool {
        self.sounds.contains_key(&id) || self.riding_sounds.as_ref().is_some_and(|r| r.0 == id)
    }

    /// Play the `[sound_ai]` sets of the cars near `listener` (others are silenced).
    /// `street_cond` is the state of the road (see `VehicleHost::street_cond`): the stock
    /// AI sound configuration fades `WetLane_1`/`WetLane_2` in with it, which is what a car
    /// driving past through the wet sounds like. `muffled`: the listener (the player) sits in
    /// a cabin right now, so every AI car's sound is heard through that bodywork and glass -
    /// a passing car's horn does not simply sound like the street outside once the windows
    /// are shut. `riding`: the AI bus the player rides in on foot - heard from inside it.
    /// `volume`: the traffic's volume (OMSI's `sound_ai`).
    pub fn update_audio(
        &mut self,
        audio: &omsi_audio::AudioEngine,
        listener: DVec3,
        street_cond: f32,
        muffled: bool,
        riding: Option<u64>,
        volume: f32,
    ) {
        self.update_riding_audio(audio, riding, volume);
        let freed = audio.trim_clips(std::time::Duration::from_secs(60));
        if freed > 0 && omsi_cfg::flags::OMSI_PROFILE.is_set() {
            log::info!(
                "sound clips: {:.1} MB nobody used for a minute let go",
                freed as f64 / 1e6
            );
        }
        for mut s in self.orphan_sounds.drain(..) {
            s.stop_all(audio);
        }
        let near = 250.0;
        // what the sounds read of the cars, taken from the traffic (`SoundFrame`)
        let mut frame = std::mem::take(&mut self.sound_frame);
        self.sim
            .snapshot_sounds(&mut frame, listener, near * 1.2, street_cond, riding);
        let mut triggers = Vec::new();
        for c in frame.cars() {
            // (the bus ridden in is heard from inside, by `update_riding_audio`)
            if !c.heard {
                if let Some(mut s) = self.sounds.remove(&c.id) {
                    s.stop_all(audio);
                }
                continue;
            }
            let d = (c.position - listener).length();
            if !self.sounds.contains_key(&c.id) && d < near {
                let plan = sound_plan(&mut self.sound_plans, &mut self.sound_cfgs, &c.ty.def);
                if let Some(plan) = plan {
                    // an articulated bus's rear section sounds too (its engine, on a pusher)
                    let mut parts = Vec::new();
                    for (i, t) in c.part_types.iter().enumerate() {
                        if let Some(part) =
                            sound_plan(&mut self.sound_plans, &mut self.sound_cfgs, &t.def)
                        {
                            parts.push((i, part));
                        }
                    }
                    // the clips are read in the background the first time; silent till then
                    let ready = audio.clips_ready(&plan.clips)
                        && parts.iter().all(|(_, part)| audio.clips_ready(&part.clips));
                    if ready {
                        let number = &c.number;
                        let mut ss = omsi_audio::SoundSet::new_exterior(
                            audio,
                            &plan.cfg.chosen_for(number),
                            &plan.dir,
                        );
                        ss.master = volume;
                        for (i, part) in &parts {
                            ss.add_part(
                                *i,
                                omsi_audio::SoundSet::new_exterior(
                                    audio,
                                    &part.cfg.chosen_for(number),
                                    &part.dir,
                                ),
                            );
                        }
                        triggers.push((c.id, ss.curve_triggers().into_iter().collect()));
                        self.sounds.insert(c.id, ss);
                    }
                }
            }
            if let Some(ss) = self.sounds.get_mut(&c.id) {
                ss.set_muffled(muffled);
                let xf = c.world;
                let vars = frame.vars(c);
                let var = |n: &str| c.var_slot(n).and_then(|i| vars.get(i).copied());
                let at_fire = |t: &str, n: &str| -> Option<f32> {
                    let vals = &c
                        .fired_vars
                        .iter()
                        .rev()
                        .find(|(k, _)| k.eq_ignore_ascii_case(t))?
                        .1;
                    c.var_slot(n).and_then(|i| vals.get(i).copied())
                };
                ss.update_fired(audio, &var, &xf, &c.fired, &at_fire);
                let parts = frame.parts(c);
                ss.update_parts(audio, &var, &|i| parts.get(i).copied(), &c.fired, &at_fire);
                for (t, f) in &c.fired_files {
                    ss.play_file_trigger(audio, t, f, &var, &xf);
                }
            }
        }
        {
            static CALLS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            if CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed) % 600 == 0
                && log::log_enabled!(log::Level::Debug)
            {
                let heard = frame.cars().iter().filter(|c| c.heard).count();
                let near_cars = frame
                    .cars()
                    .iter()
                    .filter(|c| c.heard && (c.position - listener).length() < near);
                let (mut sets, mut no_plan) = (0, 0);
                let mut best: Option<(f64, String)> = None;
                for c in near_cars {
                    let has = self.sounds.contains_key(&c.id);
                    sets += has as u32;
                    no_plan += self
                        .sound_plans
                        .get(c.ty.def.path.as_path())
                        .is_some_and(|p| p.is_none()) as u32;
                    let d = (c.position - listener).length();
                    if best.as_ref().is_none_or(|b| d < b.0) {
                        let vars = frame.vars(c);
                        let var = |n: &str| c.var_slot(n).and_then(|i| vars.get(i).copied());
                        let playing = self
                            .sounds
                            .get(&c.id)
                            .map(|s| (s.master, s.playing(audio), s.report(audio, &var)));
                        best = Some((
                            d,
                            format!(
                                "car {} {} at {d:.0} m: Velocity {:?} Throttle {:?} AI_Motor {:?} AI_Engine {:?}, set (master, voices) {playing:?}",
                                c.id,
                                c.ty.def.type_name,
                                var("Velocity"),
                                var("Throttle"),
                                var("AI_Motor"),
                                var("AI_Engine")
                            ),
                        ));
                    }
                }
                log::debug!(
                    "traffic sound: {} cars, {heard} in earshot, {sets} with a sound set of {} kept, {no_plan} of a file without sound, volume {volume}, muffled {muffled}; nearest {}",
                    frame.cars().len(),
                    self.sounds.len(),
                    best.map_or(String::new(), |b| b.1)
                );
            }
        }
        // (a new sound set tells its car which triggers to keep the variables of)
        for (id, t) in triggers {
            self.sim.set_sound_triggers(id, t);
        }
        self.sound_frame = frame;
    }

    /// The AI bus ridden in on foot: its full `[sound]` set from inside ([viewpoint] 2, the
    /// outside sounds through what it has open - its own `Snd_OutsideVol`), instead of its
    /// `[sound_ai]` heard as from the street (#1286: a passenger heard next to nothing).
    fn update_riding_audio(
        &mut self,
        audio: &omsi_audio::AudioEngine,
        riding: Option<u64>,
        volume: f32,
    ) {
        if self.riding_sounds.as_ref().map(|r| r.0) != riding {
            if let Some((_, mut s)) = self.riding_sounds.take() {
                s.stop_all(audio);
            }
        }
        let Some(id) = riding else { return };
        let Some(c) = self.sim.cars.iter_mut().find(|c| c.id == id) else {
            if let Some((_, mut s)) = self.riding_sounds.take() {
                s.stop_all(audio);
            }
            return;
        };
        if let Some(mut s) = self.sounds.remove(&id) {
            s.stop_all(audio);
        }
        if self.riding_sounds.is_none() {
            let cfgs = &mut self.sound_cfgs;
            let mut load = |def: &omsi_vehicle::Vehicle| {
                let rel = def.sound.clone().or_else(|| def.sound_ai.clone())?;
                let path = omsi_cfg::resolve_path(def.dir(), &rel);
                let cfg = cfgs
                    .entry(path.clone())
                    .or_insert_with(|| {
                        omsi_vehicle::SoundCfg::load(&path)
                            .map_err(|e| log::warn!("{e}"))
                            .ok()
                            .map(Arc::new)
                    })
                    .clone()?;
                Some((
                    cfg,
                    path.parent().map(|p| p.to_path_buf()).unwrap_or_default(),
                ))
            };
            let Some((cfg, dir)) = load(&c.vehicle.ty.def) else {
                return;
            };
            let parts: Vec<_> = c
                .vehicle
                .trailers
                .iter()
                .enumerate()
                .filter_map(|(i, t)| load(&t.ty.def).map(|p| (i, p)))
                .collect();
            if !audio.clips_ready(&omsi_audio::SoundSet::clip_paths(&cfg, &dir))
                || !parts
                    .iter()
                    .all(|(_, (c, d))| audio.clips_ready(&omsi_audio::SoundSet::clip_paths(c, d)))
            {
                return;
            }
            let number = c.vehicle.number();
            let mut ss = omsi_audio::SoundSet::new(audio, &cfg.chosen_for(&number), &dir);
            ss.master = volume;
            for (i, (pc, pd)) in &parts {
                ss.add_part(
                    *i,
                    omsi_audio::SoundSet::new(audio, &pc.chosen_for(&number), pd),
                );
            }
            self.riding_sounds = Some((id, ss));
        }
        if let Some((_, ss)) = self.riding_sounds.as_mut() {
            let fired = std::mem::take(&mut c.vehicle.host.fired_triggers);
            let fired_vars = std::mem::take(&mut c.vehicle.host.fired_trigger_vars);
            let fired_files = std::mem::take(&mut c.vehicle.host.fired_file_triggers);
            let v = &c.vehicle;
            ss.set_inside(true);
            ss.set_muffled(true);
            ss.set_listener_vehicle(true);
            // (how open this bus is to the street, for its own outside sounds and the traffic's)
            omsi_audio::soundset::set_outside_open(Some(v.var("Snd_OutsideVol").unwrap_or(0.0)));
            let xf = v.world_transform();
            let at_fire = |t: &str, n: &str| -> Option<f32> {
                let vals = &fired_vars
                    .iter()
                    .rev()
                    .find(|(k, _)| k.eq_ignore_ascii_case(t))?
                    .1;
                v.var_slot(n).and_then(|i| vals.get(i).copied())
            };
            ss.update_fired(audio, &|n| v.var(n), &xf, &fired, &at_fire);
            ss.update_parts(
                audio,
                &|n| v.var(n),
                &|i| v.trailers.get(i).map(|t| t.world_transform()),
                &fired,
                &at_fire,
            );
            for (t, f) in &fired_files {
                ss.play_file_trigger(audio, t, f, &|n| v.var(n), &xf);
            }
        }
    }
}
