//! The vehicles of the timetable on the GPU: the vehicle sets of the next departures (which
//! bus runs one is omsi-sim's `ScheduleSim::choose`) read and uploaded ahead.

use super::*;
use omsi_render::{Renderer, Scene};

/// How far ahead (s) the timetable reads and uploads the vehicles of its next departures: a
/// tour's bus missing on its layover stands at its first stop up to half an hour early.
pub(super) const FLEET_AHEAD: f64 = 35.0 * 60.0;

/// [`FLEET_AHEAD`], or `OMSI_FLEET_AHEAD` minutes (for tests).
pub(super) fn fleet_ahead() -> f64 {
    omsi_cfg::flags::OMSI_FLEET_AHEAD
        .parse::<f64>()
        .map(|m| m * 60.0)
        .unwrap_or(FLEET_AHEAD)
}

/// How near the player a trip's way must come for its vehicles to be read ahead: the tiles
/// are loaded to about 1.2 km round the player (a bus is only put on loaded tiles), and the
/// rest gives the reading and uploading time while the player drives towards the trip.
/// Every trip of the map was read ahead before: 131 vehicle sets, 108 s of the loading and
/// more graphics memory than an 8 GB card has, on a map of 1971 tiles.
pub(super) const FLEET_NEAR: f64 = 3000.0;

impl Schedule {
    /// Upload the vehicles of the buses on the road at `day_time` and of the departures of the
    /// next minutes before the first frame, so that they spawn without a hitch; the rest of
    /// the fleet follows as its departures come near (see [`Schedule::tick`]). Uploading the
    /// whole fleet in every paint scheme up front took 109 sets and 640 MB on Ahlheim.
    ///
    /// Every type of the fleet is started once, which reads the files its scripts and
    /// displays need: done on the first bus of a type that comes along, those were frames of
    /// 60 to 170 ms in the middle of a drive.
    ///
    /// The texture budget is kept between the sets (`centers`: where the player starts): the
    /// whole fleet went up in one stage of the loading with no look at it, and 131 sets took
    /// an 8 GB card past its memory before the first frame, every texture after that one
    /// refused (1451 of them). The card running out of memory on the way is answered between
    /// the sets too, not at the first frame (`cut_at`: when the budget was cut last; see
    /// [`crate::memory::keep_texture_budget_while_loading`]).
    #[allow(clippy::too_many_arguments)]
    pub fn precache(
        &mut self,
        world: &World,
        renderer: &Renderer,
        scene: &mut Scene,
        traffic: Option<&mut crate::traffic::Traffic>,
        day_time: f64,
        centers: &[glam::DVec3],
        cut_at: &mut Option<std::time::Instant>,
    ) {
        let t0 = std::time::Instant::now();
        let Some(t) = traffic else { return };
        self.fleet_near = centers.to_vec();
        let sets = self.upcoming_sets(world, t, day_time, None);
        // a few sets at a time: read on the workers, uploaded, and the copies let go
        let mut most_held = 0usize;
        let mut shrunk = 0usize;
        for chunk in sets.chunks(3) {
            most_held = most_held.max(world.prefetch_vehicle_sets(renderer, chunk));
            for (ty, scheme) in chunk {
                world.precache_vehicle(renderer, scene, ty, *scheme);
            }
            shrunk += crate::memory::keep_texture_budget_while_loading(
                world, renderer, scene, centers, cut_at,
            );
            renderer.flush_uploads();
        }
        if shrunk > 0 {
            log::info!(
                "timetable fleet: {shrunk} textures made smaller or sent to be read again on the way to keep the texture budget"
            );
        }
        let t1 = std::time::Instant::now();
        let mut seen = std::collections::HashSet::new();
        for (ty, _, hof) in self.sim.depot_vehicles() {
            if !seen.insert(ty.def.path.clone()) {
                continue;
            }
            crate::traffic::warm_up(world, ty, hof.clone());
            t.prime_pull_out_room(ty, true);
            for (tr, _) in t.trailer_chain(ty) {
                if seen.insert(tr.def.path.clone()) {
                    crate::traffic::warm_up(world, &tr, None);
                }
            }
        }
        let pooled: Vec<Arc<VehicleType>> = self.sim.pooled_types();
        for ty in &pooled {
            if seen.insert(ty.def.path.clone()) {
                let hof = self.sim.pool_hof(ty.def.dir(), &*world.data());
                crate::traffic::warm_up(world, ty, hof);
            }
        }
        // what was read ahead and not used (textures of variants the AI never shows)
        world.forget_prefetched();
        crate::release_free_memory();
        self.fleet_check = day_time;
        log::info!(
            "timetable fleet: {} vehicle/paint sets of the first {:.0} minutes read and uploaded in {:.1} s (at most {:.0} MB read ahead at once), a first start of every type in {:.1} s",
            sets.len(),
            fleet_ahead() / 60.0,
            (t1 - t0).as_secs_f32(),
            most_held as f64 / 1e6,
            t1.elapsed().as_secs_f32()
        );
    }

    /// The vehicle sets a choice is drawn with: the vehicle, its rear sections, a train's
    /// further cars.
    pub(super) fn choice_sets(
        c: &Choice,
        traffic: &mut Traffic,
    ) -> Vec<(Arc<VehicleType>, Option<usize>)> {
        let mut out = vec![(c.ty.clone(), c.scheme)];
        for (t, _) in traffic.trailer_chain(&c.ty) {
            let s = c.scheme.filter(|i| *i < t.paint_schemes.len());
            out.push((t, s));
        }
        if let Some(cars) = &c.train {
            // Every vehicle of the train as `spawn_new_bus` and `turn_train` draw it: the
            // further cars with the vehicles of their units (bogies, the second half of a
            // twin car) unpainted, and - for a trip that runs the train turned round, or
            // when it is turned for its next trip - its last vehicle leading in the train's
            // paint. Only the lead and its own chain were read ahead, so an S-Bahn's other
            // halves were built on the frame it appeared, and again after every quiet
            // spell had let them go (#2365, #2464).
            let mut all: Vec<Arc<VehicleType>> = vec![c.ty.clone()];
            all.extend(traffic.trailer_chain(&c.ty).into_iter().map(|(t, _)| t));
            for (t, rev) in cars.iter().skip(1) {
                all.extend(
                    traffic
                        .coupled_chain(t, *rev, false)
                        .into_iter()
                        .map(|(t, _)| t),
                );
                all.push(t.clone());
                all.extend(
                    traffic
                        .coupled_chain(t, *rev, true)
                        .into_iter()
                        .map(|(t, _)| t),
                );
            }
            for t in all {
                out.push((t.clone(), None));
                if c.scheme.is_some() {
                    out.push((t, c.scheme));
                }
            }
        }
        out
    }

    /// The vehicle sets of the trips on the road at `day_time` and of the departures of the
    /// next [`FLEET_AHEAD`] seconds that come near the player. The ways of trips not seen yet
    /// are worked out until `until`; a trip left for later counts as coming near.
    pub(super) fn upcoming_sets(
        &mut self,
        world: &World,
        traffic: &mut Traffic,
        day_time: f64,
        until: Option<std::time::Instant>,
    ) -> Vec<(Arc<VehicleType>, Option<usize>)> {
        let mut out = Vec::new();
        let mut seen: HashSet<crate::scene::VehicleKey> = HashSet::new();
        for i in self.sim.upcoming(day_time, fleet_ahead()) {
            if !self.comes_near(i, until) {
                continue;
            }
            let Some(c) = self.sim.choose(i, &*world.data()) else {
                continue;
            };
            for (ty, scheme) in Self::choice_sets(&c, traffic) {
                if seen.insert((ty.def.path.clone(), scheme)) {
                    out.push((ty, scheme));
                }
            }
        }
        out
    }

    /// Whether the trip of departure `i` comes within [`FLEET_NEAR`] of the player (see
    /// `fleet_near`); a trip whose way the timetable does not give, or whose way is not
    /// worked out yet and `until` has passed, is taken as coming near.
    fn comes_near(&mut self, i: usize, until: Option<std::time::Instant>) -> bool {
        if self.fleet_near.is_empty() {
            return true;
        }
        let trip = self.sim.trip_index(i);
        if !self.trip_tiles.contains_key(&trip) {
            if until.is_some_and(|t| std::time::Instant::now() >= t) {
                return true;
            }
            let t0 = std::time::Instant::now();
            let tiles = self.sim.trip_tiles(i);
            if omsi_cfg::flags::OMSI_PROFILE.is_set() && t0.elapsed().as_secs_f64() > 0.005 {
                log::info!(
                    "timetable fleet: the way of trip {} worked out in {:.1} ms",
                    self.sim.trip_of(i).name,
                    t0.elapsed().as_secs_f64() * 1000.0
                );
            }
            self.trip_tiles.insert(trip, tiles);
        }
        let tiles = &self.trip_tiles[&trip];
        if tiles.is_empty() {
            return true;
        }
        let ts = omsi_map::tile_size();
        tiles.iter().any(|&(x, y)| {
            let (x0, y0) = (x as f64 * ts, y as f64 * ts);
            self.fleet_near.iter().any(|c| {
                let dx = (x0 - c.x).max(c.x - (x0 + ts)).max(0.0);
                let dy = (y0 - c.y).max(c.y - (y0 + ts)).max(0.0);
                dx * dx + dy * dy <= FLEET_NEAR * FLEET_NEAR
            })
        })
    }
}
