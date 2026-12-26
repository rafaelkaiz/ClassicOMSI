//! The population around the player: where cars may appear and vanish unseen, putting
//! new ones on the road and taking far ones off.

use super::*;
use crate::scene::World;

/// Ground height for an AI vehicle's wheels: the road surface (blended between raster
/// texels), else any surface, else the terrain.
pub(super) fn ai_ground(world: &World) -> Arc<dyn Fn(f64, f64) -> Option<f64> + Send + Sync> {
    let data = world.data.clone();
    Arc::new(move |x, y| {
        let tx = (x / omsi_map::tile_size()).floor() as i32;
        let ty = (y / omsi_map::tile_size()).floor() as i32;
        let lx = (x - tx as f64 * omsi_map::tile_size()) as f32;
        let ly = (y - ty as f64 * omsi_map::tile_size()) as f32;
        let d = data.peek();
        if let Some(h) = d
            .ground
            .surfaces
            .get(&(tx, ty))
            .and_then(|s| s.sample_road_smooth(lx, ly))
        {
            return Some(h as f64);
        }
        Some(d.ground.terrains.get(&(tx, ty))?.sample(lx, ly) as f64)
    })
}

/// The bare ground at a point (no roads, decks or platforms on it).
pub(super) fn terrain_height(world: &World, x: f64, y: f64) -> Option<f64> {
    let tx = (x / omsi_map::tile_size()).floor() as i32;
    let ty = (y / omsi_map::tile_size()).floor() as i32;
    let d = world.data.peek();
    let terrain = d.ground.terrains.get(&(tx, ty))?;
    Some(terrain.sample(
        (x - tx as f64 * omsi_map::tile_size()) as f32,
        (y - ty as f64 * omsi_map::tile_size()) as f32,
    ) as f64)
}

/// How many lines of the map's `registrations.txt` a random vehicle tries for its free plate
/// before it takes the player's own plate after all (#3477).
const FREE_PLATE_TRIES: usize = 7;

/// Fleet number and plate of a random-traffic vehicle. The caller must put these into
/// `VehicleHost::initial_number` and `initial_ident` before making the instance: vehicle
/// scripts may copy `ident` into the string variable their plate texture reads in `{init}`,
/// and writing the strings after the instance was made left that texture blank (#3607).
fn ai_identity(
    ty: &omsi_sim::VehicleType,
    seed: u64,
    mut free_registration: impl FnMut(u64) -> Option<String>,
    mine: Option<&omsi_sim::livery::PlayerLivery>,
) -> (Option<String>, Option<String>) {
    let (mut number, mut ident) = (None, None);
    // A vehicle with a `[number]` list takes a number of it at random and the plate beside it,
    // else the plate its mode makes of the number (TRoadVehicleInst.virtual_11 at 0x7e7b51).
    // Step past the player's own number and plate (#3477), as the old draw after `{init}` did.
    let numbers = ty.def.numbers_with_plates();
    if !numbers.is_empty() {
        let at = (seed.rotate_left(29) % numbers.len() as u64) as usize;
        let (n, plate) = (0..numbers.len())
            .map(|k| &numbers[(at + k) % numbers.len()])
            .find(|(n, plate)| !mine.is_some_and(|p| p.is_number_or_plate(n, plate)))
            .unwrap_or(&numbers[at]);
        number = Some(n.clone());
        if ty.def.registration_mode != 1 {
            ident = Some(if plate.is_empty() {
                ty.def.plate_of_number(n)
            } else {
                plate.clone()
            });
        }
    }
    // A free plate is one of the map's registrations.txt, whether or not there is a number;
    // try further lines while the free one is the player's own (#3477).
    if ty.def.registration_mode == 1 {
        let mut seed = seed.rotate_left(17);
        let mut plate = free_registration(seed);
        for _ in 0..FREE_PLATE_TRIES {
            if !plate
                .as_deref()
                .is_some_and(|r| mine.is_some_and(|p| p.is_number_or_plate("", r)))
            {
                break;
            }
            seed = seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
            plate = free_registration(seed);
        }
        ident = plate;
    }
    (number, ident)
}

impl Traffic {
    /// Is a vehicle of radius `r` at `p` hidden from the viewer by buildings (or a hill)?
    /// Every line of sight to it must be: to its middle, to both ends whichever way it
    /// points and over its roof. A single line to the middle let a car come and go half
    /// out from behind a corner, in plain view.
    pub(super) fn occluded(&self, world: &World, v: &Viewer, p: DVec3, r: f64) -> bool {
        let rel = (p - v.pos).truncate();
        let across = if rel.length() > 1e-3 {
            DVec3::new(-rel.y, rel.x, 0.0).normalize()
        } else {
            DVec3::X
        };
        let along = DVec3::new(rel.x, rel.y, 0.0).normalize_or_zero();
        let reach = (r * 0.8).max(1.5);
        let mut targets = vec![
            p + DVec3::new(0.0, 0.0, 1.2),
            p + across * reach + DVec3::new(0.0, 0.0, 1.0),
            p - across * reach + DVec3::new(0.0, 0.0, 1.0),
            p - along * reach + DVec3::new(0.0, 0.0, 1.0),
        ];
        // the roof of a bus or a lorry shows over a wall a car hides behind
        if r > 4.0 {
            targets.push(p + DVec3::new(0.0, 0.0, 3.2));
        }
        targets.into_iter().all(|t| self.sight_blocked(world, v, t))
    }

    /// Is the line of sight from the viewer to the point `target` blocked by a building
    /// (or a hill)?
    pub(super) fn sight_blocked(&self, world: &World, v: &Viewer, target: DVec3) -> bool {
        let p = target;
        let blocker = match &self.sim.occluders {
            Some(c) => c.ray_blocker(v.pos, target, 2.5, 3.0),
            None => world
                .data
                .peek()
                .lists
                .collision
                .ray_blocker(v.pos, target, 2.5, 3.0),
        };
        if let Some(b) = blocker {
            if self.sim.debug_population {
                log::info!(
                    "  line of sight to ({:.0}, {:.0}) blocked by a box at ({:.1}, {:.1}) {:.1} x {:.1} m, z {:.1}..{:.1}",
                    p.x,
                    p.y,
                    b.center.x,
                    b.center.y,
                    b.half.x * 2.0,
                    b.half.y * 2.0,
                    b.z0,
                    b.z1
                );
            }
            return true;
        }
        // the ground between: a crest or an embankment
        for k in 1..8 {
            let t = k as f64 / 8.0;
            let q = v.pos.lerp(target, t);
            if let Some(g) = terrain_height(world, q.x, q.y) {
                if g > q.z + 0.5 {
                    if self.sim.debug_population {
                        log::info!(
                            "  line of sight to ({:.0}, {:.0}) blocked by the ground at ({:.0}, {:.0}): {:.1} over {:.1}",
                            p.x,
                            p.y,
                            q.x,
                            q.y,
                            g,
                            q.z
                        );
                    }
                    return true;
                }
            }
        }
        false
    }

    /// A vehicle of type `ty` for the traffic, its scripts started and its paint, number and
    /// plate drawn by `seed`, not yet on the road: `scheme` Some = that paint scheme. With it
    /// its paint and the parts coupled to it, for its renders.
    pub(super) fn fresh_vehicle(
        &mut self,
        world: &World,
        kind: LaneKind,
        ty: &Arc<VehicleType>,
        seed: u64,
        scheme: Option<Option<usize>>,
        bus: Option<&BusSetup>,
    ) -> (
        VehicleInstance,
        Option<usize>,
        Vec<(Arc<VehicleType>, Option<usize>)>,
    ) {
        let mut host = omsi_sim::VehicleHost::new(omsi_sim::SimClock::default());
        host.font_lib = Some(world.fonts.clone());
        if let Some(environment) = &self.script_environment {
            host.apply_ai_globals(&environment.values);
            environment.apply_road(&mut host);
        }
        if let Some(b) = &bus {
            host.hof = b.hof.clone();
            b.timetable.install(&mut host, b.stops.first());
        }
        // random paint scheme / advert (its number there for the scripts' {init})
        let scheme = match scheme {
            Some(s) => s,
            None if ty.paint_schemes.is_empty() => None,
            None => self.sim.ai_scheme(&ty, seed >> 8),
        };
        host.paint_scheme = Some(scheme);
        // The number and plate must be there before the script VM runs `{init}` (#3607): many
        // packs copy `ident` into the string variable their number-plate texture reads there.
        // (not the number and plate the player's own bus of this file shows, #3477)
        let mine = self.sim.player_livery.as_ref().filter(|p| p.is_bus_of(&ty));
        let (number, ident) = match bus.as_ref().and_then(|b| b.number.clone()) {
            Some((num, reg)) => (Some(num), Some(reg)),
            None => ai_identity(&ty, seed, |s| world.free_registration(s), mine),
        };
        host.initial_number = number;
        host.initial_ident = ident;
        let mut vehicle = VehicleInstance::new(ty.clone(), host);
        // aircraft keep the height of their flight path: a ground sampler would pull
        // them down onto the streets
        vehicle.ground = if kind == LaneKind::Air {
            None
        } else {
            Some(ai_ground(world))
        };
        // and what its wheels stand on, asked as the player's are (see `AiBody::settle`); a
        // coupled part (an articulated bus's rear, a lorry's trailer) asks it too, with the
        // height it is at - the plain sampler gave it the deck of a bridge over its road
        // (`OMSI_AI_WAY_ONLY=1`: on the way and the plain sampler, as before - A/B runs)
        vehicle.contact = (kind == LaneKind::Street && !omsi_cfg::flags::OMSI_AI_WAY_ONLY.is_set())
            .then(|| {
                std::sync::Arc::new(crate::scene::LiveGround(world.data.clone()))
                    as std::sync::Arc<dyn omsi_sim::rigid::Ground>
            });
        vehicle.apply_paint_vars(scheme);
        // (its renders, and those of the parts its `[couple_back]` chain couples to it, are
        // made by the view: `TrafficEvent::Spawned`)
        let trailers = self.attach_trailers(&mut vehicle, scheme);
        if !ty.model.text_textures.is_empty() || bus.is_some() {
            vehicle.init_text_textures(&mut world.fonts.lock(), &|p| {
                omsi_texture::decode_file(p)
                    .ok()
                    .map(|i| (i.width, i.height, i.rgba))
            });
        }
        // a rear section's plates and numbers are `[texttexture]`s of its own reading the
        // leading vehicle's strings (`TrailerPart::update_text_textures`), so they need the
        // same fonts the front's do
        for t in vehicle.trailers.iter_mut() {
            t.init_text_textures(&mut world.fonts.lock(), &|p| {
                omsi_texture::decode_file(p)
                    .ok()
                    .map(|i| (i.width, i.height, i.rgba))
            });
        }
        (vehicle, scheme, trailers)
    }

    /// Put a random car of type `ty` on `lane` at `s` metres into it and return its id:
    /// `scheme` Some = that paint scheme (a car coming back from out of range keeps its
    /// looks), `id` Some = that id, `speed` Some = at about that speed.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn create_car(
        &mut self,
        world: &World,
        center: DVec3,
        kind: LaneKind,
        lane: usize,
        s: f32,
        ty: Arc<VehicleType>,
        seed: u64,
        scheme: Option<Option<usize>>,
        id: Option<u64>,
        speed: Option<f32>,
        bus: Option<BusSetup>,
    ) -> u64 {
        let (vehicle, scheme, trailers) =
            self.fresh_vehicle(world, kind, &ty, seed, scheme, bus.as_ref());
        let body_ty = ty.clone();
        let id = self.place_car(vehicle, kind, lane, s, ty, seed, scheme, id, speed, bus);
        if self.sim.debug_population && kind == LaneKind::Street {
            let v = self.sim.viewer;
            let pos = self.sim.cars[self.sim.cars.len() - 1].vehicle.position;
            if !self.sim.initial && v.map(|v| v.frames(pos, 2.5)).unwrap_or(false) {
                self.sim.framed_spawns.push((id, pos));
            }
            log::info!(
                "population t={:.1}: car {id} appears at ({:.0}, {:.0}), {:.0} m from the centre, {:.0} m from the camera, in frame {}, behind a building {}{}",
                self.sim.time,
                pos.x,
                pos.y,
                (pos - center).length(),
                v.map(|v| (pos - v.pos).length()).unwrap_or(0.0),
                v.map(|v| v.frames(pos, 2.5)).unwrap_or(false),
                v.map(|v| self.occluded(world, &v, pos, 2.5))
                    .unwrap_or(false),
                if self.sim.initial { " (initial)" } else { "" }
            );
        }
        // (new renders: what the view was sent of an earlier car of this id is gone with its old ones)
        self.looks.forget(id);
        self.events.push(TrafficEvent::Spawned {
            id,
            ty: body_ty,
            scheme,
            trailers,
        });
        id
    }

    /// The vehicle/paint sets the random traffic draws from.
    pub fn random_sets(&self) -> Vec<(Arc<VehicleType>, Option<usize>)> {
        let mut sets: Vec<(Arc<VehicleType>, Option<usize>)> = Vec::new();
        for (ty, ..) in &self.sim.types {
            let set = self.sim.ai_schemes(ty);
            let schemes: Vec<Option<usize>> = if set.is_empty() {
                vec![None]
            } else {
                set.into_iter().map(Some).collect()
            };
            for scheme in schemes {
                if !sets
                    .iter()
                    .any(|(t, s)| t.def.path == ty.def.path && *s == scheme)
                {
                    sets.push((ty.clone(), scheme));
                }
            }
        }
        sets
    }
}

#[cfg(test)]
mod stuck_bus_tests {}

#[cfg(test)]
mod missing_tile_tests {}

#[cfg(test)]
mod ai_plate_tests {
    use super::ai_identity;
    use std::sync::Arc;

    /// A car whose `[registration_free]` plate is copied to its plate texture in `{init}`
    /// shows it: the plate has to reach the host before the instance is made (#3607).
    #[test]
    fn a_free_plate_is_there_for_the_init_script() {
        let dir = std::env::temp_dir().join(format!("omsi_ai_plate_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("plate.osc");
        std::fs::write(&script, "{init}\n(L.$.ident) (S.$.plate_shown)\n{end}\n").unwrap();
        let strings = dir.join("strings.txt");
        std::fs::write(&strings, "plate_shown\n").unwrap();
        let program = omsi_script::compile(&omsi_script::CompileInput {
            scripts: vec![script],
            builtin_str_vars: vec!["ident".into()],
            stringvarlists: vec![strings],
            ..Default::default()
        });
        std::fs::remove_dir_all(&dir).ok();
        assert!(program.errors.is_empty(), "{:?}", program.errors);
        let mut def = omsi_vehicle::Vehicle::default();
        def.registration_mode = 1;
        def.registration_free = true;
        let ty = Arc::new(omsi_sim::VehicleType {
            def,
            model: Default::default(),
            model_dir: Default::default(),
            program: Arc::new(program),
            meshes: Vec::new(),
            lod_meshes: Vec::new(),
            paint_schemes: Vec::new(),
            texchanges: Vec::new(),
            wheel_meshes: Vec::new(),
            suspension_axles: Vec::new(),
            missing_packs: Vec::new(),
            mesh_bounds: Vec::new(),
            mesh_boxes: Vec::new(),
        });
        let (number, ident) = ai_identity(&ty, 7, |_| Some("GRZ LI 14".into()), None);
        assert_eq!(number, None);
        assert_eq!(ident.as_deref(), Some("GRZ LI 14"));
        let mut host = omsi_sim::VehicleHost::new(Default::default());
        host.initial_number = number;
        host.initial_ident = ident;
        let v = omsi_sim::VehicleInstance::new(ty.clone(), host);
        assert_eq!(v.str_var("plate_shown"), "GRZ LI 14");
        // A blank line of registrations.txt is an empty plate, not the player's one (#1751).
        let (number, ident) = ai_identity(&ty, 7, |_| Some(String::new()), None);
        assert_eq!(number, None);
        assert_eq!(ident.as_deref(), Some(""));
        let mut host = omsi_sim::VehicleHost::new(Default::default());
        host.initial_number = number;
        host.initial_ident = ident;
        let v = omsi_sim::VehicleInstance::new(ty, host);
        assert_eq!(v.str_var("plate_shown"), "");
    }
}

impl Traffic {
    /// A car a plugin asks for (`traffic.spawn`): on the street lane nearest `at`, of a type
    /// the random traffic draws from whose file names `model` (any of them without), at
    /// about `speed` km/h. Its id, or None without a lane or a type.
    pub(crate) fn plugin_spawn(
        &mut self,
        world: &World,
        at: glam::DVec3,
        model: Option<&str>,
        speed: Option<f32>,
    ) -> Option<u64> {
        let (lane, s, _) = self
            .net
            .nearest_lane(at, omsi_sim::traffic::LaneKind::Street)?;
        let sets = self.random_sets();
        let pick = match model {
            Some(m) => {
                let m = m.to_ascii_lowercase().replace('\\', "/");
                sets.into_iter().find(|(t, _)| {
                    t.def
                        .path
                        .to_string_lossy()
                        .to_ascii_lowercase()
                        .replace('\\', "/")
                        .contains(&m)
                })?
            }
            None => {
                let i = (self.rand() as usize) % sets.len().max(1);
                sets.into_iter().nth(i)?
            }
        };
        let seed = self.rand();
        Some(self.create_car(
            world,
            at,
            omsi_sim::traffic::LaneKind::Street,
            lane,
            s,
            pick.0,
            seed,
            Some(pick.1),
            None,
            speed.map(|k| k / 3.6),
            None,
        ))
    }
}
