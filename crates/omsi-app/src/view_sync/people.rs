//! The people as the renderer sees them: their meshes and instances, the GPU side of the
//! human types, the posing and skinning, and the coins on the cash desk.
//!
//! The simulation does not touch the renderer. What it does that the renderer has to
//! follow - somebody appearing, somebody going, coins put on the desk - it writes down as
//! `BodyOp`s (`PeopleSim::bodies`), and the view replays them in the order they happened
//! ([`apply_people`]), right after the call that made them: the renderer sees the very
//! calls, in the very order, it saw when the simulation made them itself.
//!
//! The replay follows every `Humans` call that can make or remove people (`tick` - in
//! `steps::tick_humans` -, `populate`, `avatar`, `mirror_add`, `seed_riders`), with the
//! people's `PeopleView` (`SimView::people`, apart from the `Humans`); the coins handed out,
//! the ticket blocks and the posing are the view sync's (`view_sync::sync`).

use crate::humans::Humans;
use crate::scene::World;
use glam::{DVec3, Mat4, Vec3};
use hashbrown::HashMap;
use omsi_render::{AlphaMode, MaterialId, MeshId, Renderer, Scene};
use omsi_sim::VehicleInstance;
use omsi_sim::human::{HumanType, skin};
use omsi_sim::people::cabin::DrawnBus;
use omsi_sim::people::{BodyOp, BusId, Place};
use omsi_sim::view_events::{PeopleFrame, PersonFrame};
use std::path::PathBuf;
use std::sync::Arc;

/// The roof over a person riding in a bus, above their feet (m): the snow and the rain stay off them under it.
const RIDER_ROOF: f32 = 2.4;

mod figures;

/// About how long one person's pose and skinning takes (s), and the work worth a helper
/// of the pool (see `omsi_cfg::par`).
const POSE_SECS: f64 = 25e-6;
const POSE_PER_HELPER: f64 = 0.5e-3;

/// The renderer's side of the people, kept apart from the simulation (`view_sync::SimView`):
/// it starts afresh with every `Humans` (`PeopleView::new`, by `Humans::new`).
#[derive(Default)]
pub(crate) struct PeopleView {
    pub(crate) hidden: Vec<usize>,
    /// GPU side of the human types, shared by everyone of a type: textures by file and the
    /// materials of every (type, mesh) - each person used to upload its own copies - and
    /// the meshes and instances of the people who have gone, taken over by the next person
    /// of the same type (the skinned vertices are rewritten anyway). Without that every
    /// passenger who ever appeared kept a mesh, its textures and materials on the GPU.
    pub(crate) gpu_textures: HashMap<PathBuf, Option<omsi_render::TextureId>>,
    /// Per (type, clothing variant, mesh): its materials, and the meshes and instances of
    /// people who have gone, kept for the next person dressed alike.
    pub(crate) gpu_materials: HashMap<(usize, usize, usize), Vec<MaterialId>>,
    pub(crate) spare: HashMap<(usize, usize, usize), Vec<(MeshId, usize)>>,
    /// Everybody's meshes, instances and pose as drawn, by person id (the simulation's
    /// people hold none of it: `BodyOp::Spawn` makes the meshes here, `Retire` lets them go,
    /// `Renamed` follows a new id).
    pub(crate) people: HashMap<u32, PersonView>,
    /// What the posing reads of the simulation, taken at each sync (its buffer kept).
    pub(crate) frame: PeopleFrame,
    /// Reusable scratch for the poses of visible people. Avoid a fresh allocation every frame.
    pose_states: Vec<PersonView>,
    pub(crate) sync_frame: u32,
    pub(crate) mirror_hz: Option<f32>,
    /// Simulation time of the last `sync`.
    pub(crate) last_sync: f64,
    /// Frames synced, people posed and skinned, the time that took and the part of it spent
    /// uploading (ms), in total.
    pub(crate) pose_stats: (u32, usize, f64, f64),
    /// Who is posed this frame, per person (kept from frame to frame).
    due: Vec<bool>,
    /// The figures' pictures read ahead (see `figures::Warm`).
    warm: figures::Warm,
    /// `OMSI_TRACE_PAX=<csv>`: every person near the eye, every frame (see `sync`).
    pub(crate) trace: Option<std::io::BufWriter<std::fs::File>>,
    /// The tear-off ticket blocks of the player's bus (`money::TicketBlocks`).
    pub(crate) ticket_blocks: Option<crate::money::TicketBlocks>,
}

/// Diagnose visible T-poses only when the explicit diagnostic flag is enabled.
fn check_tpose(frame: &PeopleFrame, states: &[PersonView]) {
    // OMSI_CHECK_TPOSE=1: everybody drawn with the arms out (the file's rest pose): the
    // skinned mesh wider than 1.3 m from hand to hand
    if omsi_cfg::flags::OMSI_CHECK_TPOSE.is_set() {
        for (p, st) in frame.people.iter().zip(states) {
            let [who, pax] = p.debug.clone().unwrap_or_default();
            let Some((pos, _)) = st.skins.first() else {
                log::info!("t-pose? {who}: never skinned");
                continue;
            };
            let (lo, hi) = pos.iter().fold((f32::MAX, f32::MIN), |(lo, hi), v| {
                (lo.min(v.x), hi.max(v.x))
            });
            if hi - lo > 1.3 {
                log::info!(
                    "t-pose: {who} width {:.2} skinned {} {pax}",
                    hi - lo,
                    st.skinned
                );
            }
        }
    }
}

impl PeopleView {
    pub(crate) fn new() -> PeopleView {
        PeopleView {
            hidden: Vec::new(),
            gpu_textures: HashMap::new(),
            gpu_materials: HashMap::new(),
            spare: HashMap::new(),
            people: HashMap::new(),
            frame: PeopleFrame::default(),
            pose_states: Vec::new(),
            sync_frame: 0,
            mirror_hz: None,
            last_sync: 0.0,
            pose_stats: (0, 0, 0.0, 0.0),
            due: Vec::new(),
            warm: figures::Warm::default(),
            trace: omsi_cfg::flags::OMSI_TRACE_PAX
                .var()
                .and_then(|f| std::fs::File::create(f).ok())
                .map(|f| {
                    use std::io::Write;
                    let mut w = std::io::BufWriter::new(f);
                    let _ = writeln!(
                        w,
                        "t,id,state,ground,posed,x,y,z,heading,lx,ly,lz,rx,ry,rz,vx,vy"
                    );
                    w
                }),
            ticket_blocks: None,
        }
    }

    /// The renderer instances of the people, by person id in its order
    /// (`OMSI_SCENE_DIGEST`).
    pub(crate) fn instances(&self) -> Vec<(u64, usize)> {
        let mut ids: Vec<u32> = self.people.keys().copied().collect();
        ids.sort_unstable();
        ids.iter()
            .flat_map(|id| self.people[id].meshes.iter().map(|m| (*id as u64, m.1)))
            .collect()
    }

    /// `OMSI_TRACE_PAX` is writing a trace.
    pub(crate) fn tracing(&self) -> bool {
        self.trace.is_some()
    }
}

/// Bring the renderer up to what the people's calls did since the last time (see
/// [`BodyOp`]): called right after each call that can make or remove people, where those
/// calls used to show them themselves.
pub(crate) fn apply_people(
    h: &mut Humans,
    view: &mut PeopleView,
    world: &World,
    renderer: &Renderer,
    scene: &mut Scene,
) {
    h.show_bodies(view, world, renderer, scene);
}

/// New bodies are made for about this long a frame; the others wait for the next.
const BODIES_A_FRAME_MS: f64 = 3.0;

impl Humans {
    /// Bring the renderer up to what the simulation did (see [`BodyOp`]).
    pub(crate) fn show_bodies(
        &mut self,
        view: &mut PeopleView,
        world: &World,
        renderer: &Renderer,
        scene: &mut Scene,
    ) {
        view.warm.map_figures(&self.sim.types, &world.root);
        self.replay_bodies(view, Some(world), renderer, scene);
    }

    /// Bring the renderer up to the people who went since (the frame's `sync`; whatever
    /// made people or coins has shown them already).
    pub(super) fn catch_up_bodies(
        &mut self,
        view: &mut PeopleView,
        renderer: &Renderer,
        scene: &mut Scene,
    ) {
        self.replay_bodies(view, None, renderer, scene);
    }

    /// Replay the ops in order: up to the first that needs the world when there is none.
    fn replay_bodies(
        &mut self,
        view: &mut PeopleView,
        world: Option<&World>,
        renderer: &Renderer,
        scene: &mut Scene,
    ) {
        if self.sim.bodies.ops.is_empty() {
            return;
        }
        let ops = std::mem::take(&mut self.sim.bodies.ops);
        let mut ops = ops.into_iter();
        let mut made_ms = 0.0;
        while let Some(op) = ops.next() {
            let world = match world {
                Some(w) => w,
                None if op.needs_world() => {
                    // (cannot happen: whatever makes such ops shows them right after it)
                    log::debug!("people: {} body changes left for later", ops.len() + 1);
                    self.sim.bodies.ops = std::iter::once(op).chain(ops).collect();
                    return;
                }
                None => {
                    match op {
                        BodyOp::Retire { id, tkey, variant } => {
                            view.retire_meshes(id, tkey, variant)
                        }
                        BodyOp::Renamed { from, to } => view.rename(from, to),
                        _ => unreachable!(),
                    }
                    continue;
                }
            };
            match op {
                BodyOp::Spawn {
                    id,
                    ty,
                    variant,
                    position,
                } if made_ms >= BODIES_A_FRAME_MS || view.pictures_awaited(world, &ty, variant) => {
                    let op = BodyOp::Spawn {
                        id,
                        ty,
                        variant,
                        position,
                    };
                    self.sim.bodies.ops = std::iter::once(op).chain(ops).collect();
                    return;
                }
                BodyOp::Spawn {
                    id,
                    ty,
                    variant,
                    position,
                } => {
                    let t_make = std::time::Instant::now();
                    let level = view.level_at(&ty, position);
                    let meshes =
                        view.make_meshes(world, renderer, scene, &ty, variant, level, position);
                    if omsi_cfg::flags::OMSI_PROFILE.is_set()
                        && t_make.elapsed().as_secs_f64() > 0.005
                    {
                        log::info!(
                            "people: {} drawn in {:.1} ms",
                            ty.def
                                .path
                                .file_stem()
                                .unwrap_or_default()
                                .to_string_lossy(),
                            t_make.elapsed().as_secs_f64() * 1000.0
                        );
                    }
                    made_ms += t_make.elapsed().as_secs_f64() * 1000.0;
                    view.people
                        .entry(id)
                        .or_default()
                        .dress(meshes, level, variant);
                }
                BodyOp::Retire { id, tkey, variant } => view.retire_meshes(id, tkey, variant),
                BodyOp::Renamed { from, to } => view.rename(from, to),
                BodyOp::Coins {
                    coins,
                    point,
                    var,
                    change,
                    parent,
                } => {
                    if let Some(m) = self.sim.money.as_mut() {
                        crate::money::place(
                            m,
                            world,
                            renderer,
                            scene,
                            &coins,
                            point,
                            var,
                            change,
                            parent.as_deref(),
                        );
                    }
                }
            }
        }
    }
}

impl PeopleView {
    /// Person `id` has gone: their meshes hidden and kept for the next person of the type
    /// (`tkey`) dressed alike (`variant`).
    fn retire_meshes(&mut self, id: u32, tkey: usize, variant: usize) {
        let (level, meshes) = self
            .people
            .remove(&id)
            .map(|p| (p.level, p.meshes))
            .unwrap_or_default();
        for (mi, m) in meshes.iter().enumerate() {
            self.hidden.push(m.1);
            self.spare
                .entry((tkey, variant, level * LEVEL_KEY + mi))
                .or_default()
                .push(*m);
        }
    }

    /// The level of detail somebody of type `ty` at `position` is drawn with, as the eye of
    /// the last frame sees them.
    fn level_at(&self, ty: &HumanType, position: DVec3) -> usize {
        self.frame.eye.map_or(0, |e| {
            ty.level_for(screen_size(ty, position - e.pos, e.fov as f32))
        })
    }

    /// Somebody's meshes of a level they are no longer drawn with: hidden and kept.
    fn spare_level(
        &mut self,
        renderer: &Renderer,
        scene: &mut Scene,
        key: (usize, usize, usize),
        meshes: Vec<(MeshId, usize)>,
    ) {
        for (mi, m) in meshes.into_iter().enumerate() {
            renderer.set_params(scene, m.1, &[], false, &[]);
            self.spare
                .entry((key.0, key.1, key.2 * LEVEL_KEY + mi))
                .or_default()
                .push(m);
        }
    }

    /// Person `from` is called `to` from now on.
    fn rename(&mut self, from: u32, to: u32) {
        if let Some(m) = self.people.remove(&from) {
            self.people.insert(to, m);
        }
    }

    /// The meshes and instances of somebody new: those of somebody gone dressed alike, else
    /// made afresh (with the type's materials, made once per type and clothes).
    fn make_meshes(
        &mut self,
        world: &World,
        renderer: &Renderer,
        scene: &mut Scene,
        ty: &Arc<HumanType>,
        variant: usize,
        level: usize,
        position: DVec3,
    ) -> Vec<(MeshId, usize)> {
        self.make_materials(world, renderer, scene, ty, variant);
        self.level_meshes(renderer, scene, ty, variant, level, position)
            .unwrap_or_default()
    }

    /// Whether the pictures of `ty` in the clothes `variant` are still being read on a worker
    /// (see `figures::Warm::reading`).
    fn pictures_awaited(&mut self, world: &World, ty: &Arc<HumanType>, variant: usize) -> bool {
        if self
            .gpu_materials
            .contains_key(&(Arc::as_ptr(ty) as usize, variant, 0))
        {
            return false;
        }
        let on_gpu = &self.gpu_textures;
        self.warm
            .reading(ty, &world.root, variant, |p| on_gpu.contains_key(p))
    }

    /// The materials of every level of a type in the clothes `variant`, made once.
    fn make_materials(
        &mut self,
        world: &World,
        renderer: &Renderer,
        scene: &mut Scene,
        ty: &Arc<HumanType>,
        variant: usize,
    ) {
        let tkey = Arc::as_ptr(ty) as usize;
        for level in 0..=ty.lower.len() {
            for (mi, hm) in ty.level_meshes(level).iter().enumerate() {
                let key = (tkey, variant, level * LEVEL_KEY + mi);
                if self.gpu_materials.contains_key(&key) {
                    continue;
                }
                let dirs = ty.texture_dirs(&world.root);
                let mut mats = Vec::new();
                for (k, m) in hm.materials.iter().enumerate() {
                    // the variant's texture from its own folder first, else the default
                    let found = figures::material_texture(ty, &dirs, &m.texture, variant);
                    if found.is_none() && !m.texture.trim().is_empty() {
                        log::warn!(
                            "human {}: texture {} not found",
                            ty.def.path.display(),
                            m.texture
                        );
                    }
                    let tex = match found {
                        Some(path) => match self.gpu_textures.get(&path) {
                            Some(t) => *t,
                            None => {
                                let data = match self.warm.prepared.remove(&path) {
                                    Some(d) => Some(d),
                                    None => world.textures.get_gpu_fast(&path).map(|(img, _)| img),
                                };
                                let t = data.map(|img| renderer.add_texture_data(scene, &img));
                                world.textures.release(&path);
                                self.gpu_textures.insert(path, t);
                                t
                            }
                        },
                        None => None,
                    };
                    let alpha = match hm.alpha.get(k).copied().unwrap_or(0) {
                        1 => AlphaMode::Test,
                        2 => AlphaMode::Blend,
                        _ => AlphaMode::Opaque,
                    };
                    // (a body: its cut-out hair and clothes are not leaves, see `MaterialExtra::solid`)
                    let extra = omsi_render::MaterialExtra {
                        solid: true,
                        ..Default::default()
                    };
                    mats.push(renderer.add_material_extra(
                        scene, tex, alpha, [1.0; 4], false, None, None, None, None, [0.0; 3], extra,
                    ));
                }
                self.gpu_materials.insert(key, mats);
            }
        }
    }

    /// The meshes and instances of level `level` of a type whose materials are made: those
    /// of somebody gone or drawn with another level since, else made afresh.
    fn level_meshes(
        &mut self,
        renderer: &Renderer,
        scene: &mut Scene,
        ty: &Arc<HumanType>,
        variant: usize,
        level: usize,
        position: DVec3,
    ) -> Option<Vec<(MeshId, usize)>> {
        let tkey = Arc::as_ptr(ty) as usize;
        let key = |mi: usize| (tkey, variant, level * LEVEL_KEY + mi);
        let of = ty.level_meshes(level);
        if !(0..of.len()).all(|mi| self.gpu_materials.contains_key(&key(mi))) {
            return None;
        }
        let mut meshes = Vec::new();
        for (mi, hm) in of.iter().enumerate() {
            if let Some((id, inst)) = self.spare.get_mut(&key(mi)).and_then(|v| v.pop()) {
                self.hidden.retain(|h| *h != inst);
                renderer.set_transform(scene, inst, position, Mat4::IDENTITY);
                renderer.set_params(scene, inst, &[], false, &[]);
                meshes.push((id, inst));
                continue;
            }
            let mats = self.gpu_materials[&key(mi)].clone();
            let id = renderer.add_mesh(scene, &hm.data);
            let inst = renderer.add_instance(scene, id, position, Mat4::IDENTITY, mats);
            renderer.set_params(scene, inst, &[], false, &[]);
            renderer.set_object_culling(
                scene,
                inst,
                ty.radius,
                ty.model.detail_factor,
                ty.model.no_distance_check,
            );
            meshes.push((id, inst));
        }
        Some(meshes)
    }
}

/// Where the keys of a level's meshes start among a type's.
const LEVEL_KEY: usize = 1 << 8;

/// New levels of detail are made for about this long a frame.
const LEVELS_A_FRAME_MS: f64 = 2.0;

/// The size on the screen of somebody `to` away from the eye, as the renderer measures an
/// object's (`omsi_render`'s `object_screen_size`).
fn screen_size(ty: &HumanType, to: DVec3, fov: f32) -> f32 {
    2.0 * ty.radius / ((to.length() as f32).max(0.01) * fov.max(1e-3))
}

/// The ticket blocks taken out of the picture (the player's bus they hung in is gone or
/// another bus is driven): left in the scene they hung in the air where it last stood.
pub(crate) fn drop_ticket_blocks(view: &mut PeopleView, renderer: &Renderer, scene: &mut Scene) {
    if let Some(b) = view.ticket_blocks.take() {
        b.remove(renderer, scene);
    }
}

impl Humans {
    /// Coins the driver handed out (from the host's GiveChangeCoin list) onto the change point.
    pub fn give_change(
        &mut self,
        world: &World,
        renderer: &Renderer,
        scene: &mut Scene,
        coins: &[usize],
    ) {
        if coins.is_empty() {
            return;
        }
        let point = self.sim.player_cabin.as_ref().and_then(|c| {
            c.data
                .change_points
                .first()
                .or(c.data.money_points.first())
                .cloned()
        });
        if let (Some(m), Some(pt)) = (self.sim.money.as_mut(), point) {
            crate::money::place(
                m,
                world,
                renderer,
                scene,
                coins,
                Vec3::from(pt.pos),
                pt.var,
                true,
                pt.parent.as_deref(),
            );
        }
    }

    pub(crate) fn sync_money(
        &mut self,
        view: &mut PeopleView,
        world: &World,
        renderer: &Renderer,
        scene: &mut Scene,
        bus: &VehicleInstance,
    ) {
        if let Some(m) = self.sim.money.as_mut() {
            crate::money::sync(m, renderer, scene, bus);
        }
        if let Some(pack) = self.sim.tickets.as_ref().map(|t| &t.path) {
            // (compared in place: both paths were copied for it every frame)
            let fresh = view
                .ticket_blocks
                .as_ref()
                .is_none_or(|b| b.made_for.0 != bus.ty.def.path || b.made_for.1 != *pack);
            if fresh {
                // (the blocks of the bus driven before go: they stayed in the air where it was)
                drop_ticket_blocks(view, renderer, scene);
                if !bus.ty.def.attachments.is_empty() {
                    view.ticket_blocks = Some(crate::money::TicketBlocks::new(
                        world, renderer, scene, bus, pack,
                    ));
                }
            }
        } else {
            drop_ticket_blocks(view, renderer, scene);
        }

        // The same sale-money point used by passenger payments.
        let sale_point = self
            .sim
            .player_cabin
            .as_ref()
            .and_then(|c| c.money_var.clone());
        if let Some(b) = view.ticket_blocks.as_mut() {
            if let Some((point, var, parent)) = sale_point.as_ref() {
                while let Some(n) = b.take_ticket_request() {
                    // Use the same random placement algorithm as coins.
                    let r = self
                        .sim
                        .money
                        .as_mut()
                        .map(|m| [m.rand_f(), m.rand_f(), m.rand_f()])
                        .unwrap_or([0.5, 0.5, 0.0]);

                    b.place_ticket(n, renderer, scene, *point, *var, parent.as_deref(), r);
                }
            }
            while let Some(instance) = b.take_ticket_removal_request() {
                b.remove_ticket_instance(instance, renderer, scene);
            }
            b.sync(renderer, scene, bus);
        }
    }

    /// Skin the people due for a new pose and push transforms to the renderer: the people
    /// who went since first, then what the posing reads of them is taken into the view's
    /// `PeopleFrame` and posed from it ([`PeopleView::pose`]).
    pub(super) fn sync(
        &mut self,
        view: &mut PeopleView,
        renderer: &Renderer,
        scene: &mut Scene,
        camera: DVec3,
    ) {
        self.catch_up_bodies(view, renderer, scene);
        self.sim.snapshot_into(&mut view.frame);
        view.pose(renderer, scene, camera);
    }
}

impl PeopleView {
    pub(crate) fn follow_buses<'a>(
        &self,
        vehicle_of: impl Fn(BusId) -> Option<&'a VehicleInstance>,
        avatar: Option<u32>,
        renderer: &Renderer,
        scene: &mut Scene,
    ) -> Option<DVec3> {
        let mut drawn: HashMap<BusId, Option<(usize, DrawnBus)>> = HashMap::new();
        let mut moved = None;
        for p in &self.frame.people {
            let Place::Bus(b, l) = p.place else { continue };
            let found = drawn.entry(b).or_insert_with(|| {
                let k = self.frame.buses.iter().position(|x| x.id == b)?;
                vehicle_of(b).map(|v| (k, DrawnBus::of(v, &self.frame.buses[k].cabin)))
            });
            let Some((k, d)) = found.as_ref() else {
                continue;
            };
            let st = self.people.get(&p.id);
            let (at, heading, tilt) =
                self.frame.buses[*k].follow(d, l, p.position, p.heading, p.tilt);
            if avatar == Some(p.id) {
                moved = Some(at - p.position);
            }
            let Some(st) = st else { continue };
            let xf = tilt * Mat4::from_rotation_z((-heading).to_radians() as f32);
            for (_, inst) in &st.meshes {
                renderer.set_transform(scene, *inst, at, xf);
            }
        }
        moved
    }
}

/// One person as the renderer has them: their meshes and instances, and their pose as
/// drawn (none of it is the simulation's).
#[derive(Default)]
pub(crate) struct PersonView {
    pub(crate) meshes: Vec<(MeshId, usize)>,
    /// The level of detail the meshes are of, and the clothes.
    level: usize,
    variant: usize,
    /// Skinned positions and normals, per mesh.
    skins: Vec<(Vec<Vec3>, Vec<Vec3>)>,
    /// The bones the skins were made with, and whether this frame's pose changed them
    /// (somebody standing still keeps the mesh of the frame before: skinning and uploading
    /// thirty waiting people every frame took 2 ms of the frame at a bus station).
    skin_bones: Option<[glam::Affine3A; omsi_sim::human::SLOTS]>,
    pose_changed: bool,
    /// How far a seated person is moved forward off the seat back (m, eased).
    seat_shift: f32,
    /// How far the pose asks the person to be moved (m): worked out when the pose changes.
    seat_want: f32,
    /// Whether this person has ever been posed (an unposed model is the file's T-pose).
    skinned: bool,
    /// Frames since the last pose and where the person stood then (the
    /// feet of a mesh posed a frame ago stay on the floor when it is drawn there).
    since_posed: u32,
    posed_at: (DVec3, f64),
    /// The interior light as drawn: it follows the bus's over a moment (stepping through
    /// the door, people lit up and went dark again from one frame to the next).
    lit: f32,
    /// Ankles of the last pose (model frame), for `OMSI_TRACE_PAX`.
    pub(super) ankles: [Vec3; 2],
}

impl PersonView {
    /// New meshes for the person: they are the file's T-pose until posed, also when the
    /// person was posed before they were made and has not moved since.
    fn dress(&mut self, meshes: Vec<(MeshId, usize)>, level: usize, variant: usize) {
        self.meshes = meshes;
        self.level = level;
        self.variant = variant;
        self.skins.clear();
        self.skin_bones = None;
        self.skinned = false;
    }
}

/// How far behind a seated person's anchor (the hip) the back may reach: what the seats of
/// the stock buses leave a person of OMSI's own (the deepest of them sits 0.17 m behind
/// it).
const SEAT_DEPTH: f32 = 0.18;

/// How far a seated body must move forward (m, at most 0.12) so that nothing between the
/// hip and 0.7 m above it reaches further back than `depth`.
fn seat_back_shift(skinned: &[Vec3], hip_z: f32, depth: f32) -> f32 {
    let rear = skinned
        .iter()
        .filter(|v| v.z > hip_z - 0.05 && v.z < hip_z + 0.70)
        .map(|v| v.y)
        .fold(f32::MAX, f32::min);
    if rear == f32::MAX {
        return 0.0;
    }
    (-depth - rear).clamp(0.0, 0.12)
}

impl PeopleView {
    /// Pose and skin the people of `self.frame` that are due, and push their transforms to
    /// the renderer. Near people are posed every frame, far ones every few frames and people
    /// out of view rarely; the posing and skinning run in parallel. Reads nothing of the
    /// simulation but the frame.
    pub(crate) fn pose(&mut self, renderer: &Renderer, scene: &mut Scene, camera: DVec3) {
        for inst in self.hidden.drain(..) {
            renderer.set_params(scene, inst, &[], false, &[]);
        }
        let started = std::time::Instant::now();
        self.sync_frame = self.sync_frame.wrapping_add(1);
        let frame = std::mem::take(&mut self.frame);
        let eye = frame.eye;
        let from = eye.map(|e| e.pos).unwrap_or(camera);
        // synced only now and then (offscreen snapshots): everybody is posed afresh
        let all = frame.time - self.last_sync > 0.12;
        let sdt = (frame.time - self.last_sync).clamp(0.0, 0.5) as f32;
        self.last_sync = frame.time;
        // everybody's pose as drawn, in the frame's order (put back below)
        let mut states = std::mem::take(&mut self.pose_states);
        states.clear();
        states.extend(
            frame
                .people
                .iter()
                .map(|p| self.people.remove(&p.id).unwrap_or_default()),
        );
        let mut due = std::mem::take(&mut self.due);
        due.clear();
        let fov = eye.map_or(0.785, |e| e.fov as f32);
        let mut made_ms = 0.0;
        let mirror_every = match self.mirror_hz {
            None => 1,
            Some(hz) if hz > 0.0 => ((1.0 / hz) / sdt.max(1e-3) + 0.05).floor().max(1.0) as u32,
            Some(_) => 2,
        };
        for (k, (p, st)) in frame.people.iter().zip(states.iter_mut()).enumerate() {
            st.since_posed = st.since_posed.saturating_add(1);
            let d = p.position + DVec3::Z * 0.9 - from;
            let dist = d.length();
            let size = screen_size(&p.ty, p.position - from, fov);
            let to = p.ty.level_for(size * 0.94);
            if to != st.level
                && to == p.ty.level_for(size * 1.06)
                && !st.meshes.is_empty()
                && made_ms < LEVELS_A_FRAME_MS
            {
                let t_make = std::time::Instant::now();
                let made = self.level_meshes(renderer, scene, &p.ty, st.variant, to, p.position);
                if let Some(meshes) = made {
                    let key = (Arc::as_ptr(&p.ty) as usize, st.variant, st.level);
                    let old = std::mem::replace(&mut st.meshes, meshes);
                    self.spare_level(renderer, scene, key, old);
                    st.level = to;
                    st.skins.clear();
                    st.skin_bones = None;
                    st.skinned = false;
                }
                made_ms += t_make.elapsed().as_secs_f64() * 1000.0;
            }
            let visible = match eye {
                Some(e) => dist < 4.0 || d.dot(e.fwd) / dist.max(1e-3) > e.cos_half - 0.15,
                None => true,
            };
            // everybody the eye can make out is posed every frame: a pose every other
            // frame at 12-30 m moved walkers in steps and made planted feet shiver
            let every = if dist < 30.0 && visible {
                1
            } else if dist < 30.0 {
                mirror_every
            } else if !visible {
                12
            } else if dist < 45.0 {
                1
            } else if dist < 90.0 {
                2
            } else if dist < 160.0 {
                3
            } else {
                6
            };
            let every = if p.vel.length_squared() < 1e-4 && dist > 20.0 {
                every * 2
            } else {
                every
            };
            // spread the far ones over the frames
            let turn = (self.sync_frame + k as u32) % every == 0;
            due.push(
                !st.skinned
                    || all
                    || (st.since_posed >= every && (turn || st.since_posed >= 2 * every)),
            );
        }
        let n_due = due.iter().filter(|d| **d).count();
        let pose_one = |(p, st): &mut (&PersonFrame, &mut PersonView)| {
            let ty = &p.ty;
            let bones = omsi_sim::human::slots_from_omsi(&p.anim.bones(&ty.omsi));
            let PersonView {
                skins,
                skin_bones,
                pose_changed,
                level,
                ..
            } = &mut **st;
            *pose_changed = false;
            if bones.iter().any(|b| !b.is_finite()) && !skins.is_empty() {
                // keep the last good mesh (the rest pose would be the file's T-pose)
                return;
            }
            // (the same bones as the mesh was made with: nothing to skin or upload)
            if skins.len() == ty.level_meshes(*level).len()
                && skin_bones
                    .as_ref()
                    .is_some_and(|b| b.iter().zip(&bones).all(|(a, c)| a.abs_diff_eq(*c, 1e-6)))
            {
                return;
            }
            skins.resize_with(ty.level_meshes(*level).len(), Default::default);
            for (k, m) in ty.level_meshes(*level).iter().enumerate() {
                let (pos, nrm) = &mut skins[k];
                skin(m, &bones, pos, nrm);
            }
            *skin_bones = Some(bones);
            *pose_changed = true;
        };
        // Posed on this thread, with workers of the pool joining in only when there is work
        // for them (`frame_each`): handed to the pool whole (a par_iter from this thread) the
        // frame waited for its busy workers - Spandau, 9 people a frame: 2.4 ms against ~0.2
        // ms posed here, and up to 39 ms in the frames where the workers were busy.
        let mut due_people: Vec<(&PersonFrame, &mut PersonView)> = frame
            .people
            .iter()
            .zip(states.iter_mut())
            .zip(&due)
            .filter(|(_, go)| **go)
            .map(|(pair, _)| pair)
            .collect();
        let helpers =
            omsi_cfg::par::helpers_for(due_people.len() as f64 * POSE_SECS, POSE_PER_HELPER);
        omsi_cfg::par::frame_each(&mut due_people, helpers, |pair| pose_one(pair));
        drop(due_people);
        let upload = std::time::Instant::now();
        for ((p, st), &go) in frame.people.iter().zip(states.iter_mut()).zip(&due) {
            if go {
                if st.pose_changed || !st.skinned {
                    let ty = &p.ty;
                    // (the scan of the skin's vertices is for a new pose only)
                    st.seat_want = match (p.facts.activity, st.skins.first()) {
                        (omsi_sim::human::Activity::Sit, Some((pos, _))) => {
                            seat_back_shift(pos, ty.rig.hip[1].z, SEAT_DEPTH)
                        }
                        _ => 0.0,
                    };
                    for (k, (id, _)) in st.meshes.iter().enumerate() {
                        if let (Some((pos, nrm)), Some(m)) =
                            (st.skins.get(k), ty.level_meshes(st.level).get(k))
                        {
                            renderer.update_mesh(scene, *id, pos, nrm, &m.data.uvs);
                        }
                    }
                }
                if !st.skinned {
                    for (_, inst) in &st.meshes {
                        renderer.set_params(scene, *inst, &[], true, &[]);
                    }
                }
                st.skinned = true;
                st.since_posed = 0;
                st.posed_at = (p.position, p.heading);
            }
            // riders go with their bus; on the ground a mesh not posed this frame goes on
            // with the body too (left where it was posed, a far walker moved in jerks -
            // its feet slide a few centimetres instead, which nobody sees at that distance)
            let (mut at, heading) = match p.place {
                Place::Ground if go => st.posed_at,
                _ => (p.position, p.heading),
            };
            // a seated person's back stays clear of the seat back: whoever sits deeper
            // than the seats were made for (a long robe, hair, a leaning trunk) is
            // moved forward on the seat, eased
            let want = st.seat_want;
            st.seat_shift += (want - st.seat_shift).clamp(-0.4 * sdt, 0.4 * sdt);
            if st.seat_shift > 0.0 {
                let fwd = Mat4::from_rotation_z((-heading).to_radians() as f32)
                    .transform_vector3(Vec3::new(0.0, st.seat_shift, 0.0));
                at += (if matches!(p.place, Place::Bus(..)) {
                    p.tilt
                } else {
                    Mat4::IDENTITY
                })
                .transform_vector3(fwd)
                .as_dvec3();
            }
            // (riders with the tilt of their floor)
            let tilt = if matches!(p.place, Place::Bus(..)) {
                p.tilt
            } else {
                Mat4::IDENTITY
            };
            let xf = tilt * Mat4::from_rotation_z((-heading).to_radians() as f32);
            let lit_to = if matches!(p.place, Place::Bus(..)) {
                p.interior
            } else {
                0.0
            };
            st.lit += (lit_to - st.lit) * (sdt / 0.4).min(1.0);
            let shelter = matches!(p.place, Place::Bus(..)).then_some(RIDER_ROOF);
            for (_, inst) in &st.meshes {
                renderer.set_transform(scene, *inst, at, xf);
                renderer.set_interior(scene, *inst, st.lit * 0.5);
                renderer.set_shelter(scene, *inst, shelter);
                renderer.set_map_lit(scene, *inst);
            }
            if p.hidden.is_some()
                && omsi_cfg::flags::OMSI_DEBUG_FOOT.is_set()
                && self.sync_frame % 30 == 0
            {
                log::info!(
                    "avatar drawn at ({:.2}, {:.2}, {:.2}) heading {:.0} place {:?} go {}",
                    at.x,
                    at.y,
                    at.z,
                    heading,
                    matches!(p.place, Place::Ground),
                    go
                );
            }
            if let Some(hide) = p.hidden {
                // (the first-person view: the avatar's own body out of the picture; set
                // every frame, the posing would show it again)
                for (_, inst) in &st.meshes {
                    renderer.set_params(scene, *inst, &[], !hide, &[]);
                }
            }
            if let Some(t) = self.trace.as_mut() {
                // OMSI_TRACE_PAX: where the mesh is drawn and where its ankles are, per frame
                if (at - from).length() < 40.0 {
                    use std::io::Write;
                    let a = |k: usize| at + (xf.transform_vector3(st.ankles[k])).as_dvec3();
                    let (l, r) = (a(0), a(1));
                    let _ = writeln!(
                        t,
                        "{:.4},{},{},{},{},{:.4},{:.4},{:.4},{:.2},{:.4},{:.4},{:.4},{:.4},{:.4},{:.4},{:.3},{:.3}",
                        frame.time,
                        p.id,
                        p.state,
                        matches!(p.place, Place::Ground) as u8,
                        go as u8,
                        at.x,
                        at.y,
                        at.z,
                        heading,
                        l.x,
                        l.y,
                        l.z,
                        r.x,
                        r.y,
                        r.z,
                        p.vel.x,
                        p.vel.y
                    );
                }
            }
        }
        check_tpose(&frame, &states);
        for (p, st) in frame.people.iter().zip(states.drain(..)) {
            self.people.insert(p.id, st);
        }
        self.pose_states = states;
        self.frame = frame;
        self.due = due;
        self.pose_stats.0 += 1;
        self.pose_stats.1 += n_due;
        self.pose_stats.2 += started.elapsed().as_secs_f64() * 1000.0;
        self.pose_stats.3 += upload.elapsed().as_secs_f64() * 1000.0;
    }
}

#[cfg(test)]
mod seat_back_tests {
    use super::*;

    #[test]
    fn somebody_posed_before_their_body_was_made_is_posed_again_with_it() {
        let mut st = PersonView {
            skins: vec![Default::default()],
            skin_bones: Some([glam::Affine3A::IDENTITY; omsi_sim::human::SLOTS]),
            skinned: true,
            ..Default::default()
        };
        st.dress(vec![(MeshId::default(), 0)], 1, 2);
        assert!(!st.skinned && st.skin_bones.is_none() && st.skins.is_empty());
        assert_eq!((st.level, st.variant, st.meshes.len()), (1, 2, 1));
    }

    #[test]
    fn only_a_back_deeper_than_the_seat_allows_is_moved_forward() {
        let hip = 0.9;
        let body = |rear: f32| {
            vec![
                Vec3::new(0.0, rear, hip + 0.2),
                Vec3::new(0.0, 0.1, hip + 0.2),
                Vec3::new(0.0, -2.0, 0.1),
            ]
        };
        // (the point far behind lies below the window: a foot, not a back)
        assert_eq!(seat_back_shift(&body(-0.10), hip, 0.15), 0.0);
        assert!((seat_back_shift(&body(-0.22), hip, 0.15) - 0.07).abs() < 1e-6);
        assert_eq!(seat_back_shift(&body(-1.0), hip, 0.15), 0.12);
        assert_eq!(seat_back_shift(&[], hip, 0.15), 0.0);
    }
}
