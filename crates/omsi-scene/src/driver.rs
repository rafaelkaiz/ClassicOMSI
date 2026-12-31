//! The driver of a bus: a person on the bus's `[drivpos]`, sitting as Omsi.exe seats its people
//! ([`OmsiAnim`]) - seen from outside, from the passengers' places and in the mirrors, left out of
//! the driver's own view (the cab view shows him only in the mirrors, as OMSI does).
//!
//! OMSI keeps driver figures of its own among the people (`Humans/*/..._driver.hum`, which
//! the passenger crowd leaves out).

use glam::{DVec3, Mat4, Vec3};
use omsi_render::{AlphaMode, MeshId, Renderer, Scene};
use omsi_sim::human::{HumanType, skin, slots_from_omsi};
use omsi_sim::human_omsi::{AnimInput, OmsiAnim};
use std::sync::Arc;

mod car;
pub use car::{DriverCar, PartCar, SnapshotBus};

/// The driver's figure, placed in the vehicle.
pub struct DriverFigure {
    ty: Arc<HumanType>,
    meshes: Vec<(MeshId, usize)>,
    /// The seat (`[drivpos]`) in the vehicle's frame, its height over the floor and the way it
    /// faces (degrees, clockwise).
    hip: Vec3,
    seat_height: f32,
    heading: f32,
    /// The interior lamps of the seat (`PassPos::illumination`).
    lamps: [i32; 4],
    /// The coupled part whose cab the figure sits in (the NF6D's rear cab, see
    /// `VehicleInstance::active_cab`); None at the leading vehicle's wheel.
    pub cab: Option<usize>,
    shown: bool,
    posed: bool,
}

impl DriverFigure {
    /// The driver for the player's bus, when it has a `[drivpos]` and a driver figure is
    /// installed.
    /// `pick` chooses among the map's drivers (`drivers.txt`): 0 for the player, a vehicle's
    /// own number for the traffic.
    pub fn new(
        world: &crate::World,
        renderer: &Renderer,
        scene: &mut Scene,
        v: &impl DriverCar,
        pick: u64,
    ) -> Option<DriverFigure> {
        let ty = driver_type(world, pick)?;
        Self::new_with(world, renderer, scene, v, ty)
    }

    /// The driver as another game has them (LAN): the figure it names by its `.hum` file
    /// (`hum`: relative to the installation, as `omsi_net::human_path` checked the name that
    /// came over the network), else one of the map's as `new` picks.
    pub fn new_named(
        world: &crate::World,
        renderer: &Renderer,
        scene: &mut Scene,
        v: &impl DriverCar,
        hum: Option<&str>,
        pick: u64,
    ) -> Option<DriverFigure> {
        let named = hum
            .map(|rel| omsi_cfg::resolve_path(&world.root, rel))
            .filter(|p| omsi_cfg::vfs::exists(p))
            .and_then(|p| cached_type(&p));
        let ty = named.or_else(|| driver_type(world, pick))?;
        Self::new_with(world, renderer, scene, v, ty)
    }

    fn new_with(
        world: &crate::World,
        renderer: &Renderer,
        scene: &mut Scene,
        v: &impl DriverCar,
        ty: Arc<HumanType>,
    ) -> Option<DriverFigure> {
        let seat = seat_of(v)?;
        let mut meshes = Vec::new();
        let dirs = ty.texture_dirs(&world.root);
        for hm in &ty.meshes {
            let mut mats = Vec::new();
            for (k, m) in hm.materials.iter().enumerate() {
                let look: Vec<&std::path::Path> = dirs.iter().map(|p| p.as_path()).collect();
                let tex = omsi_texture::find_texture(&m.texture, &look).and_then(|path| {
                    let t = world
                        .textures
                        .get_gpu_fast(&path)
                        .map(|(img, _)| renderer.add_texture_data(scene, &img));
                    world.textures.release(&path);
                    t
                });
                let alpha = match hm.alpha.get(k).copied().unwrap_or(0) {
                    1 => AlphaMode::Test,
                    2 => AlphaMode::Blend,
                    _ => AlphaMode::Opaque,
                };
                mats.push(renderer.add_material(scene, tex, alpha, [1.0; 4], false));
            }
            let id = renderer.add_mesh(scene, &hm.data);
            let inst = renderer.add_instance(scene, id, v.position(), Mat4::IDENTITY, mats);
            renderer.set_map_lit(scene, inst);
            // (hidden until `update` has posed and placed it: drawn as loaded, the figure
            // stood in the file's T-pose at the bus's origin, in the middle of the aisle)
            renderer.set_params(scene, inst, &[], false, &[]);
            meshes.push((id, inst));
        }
        let mut f = DriverFigure {
            ty,
            meshes,
            hip: Vec3::ZERO,
            seat_height: 0.0,
            heading: 0.0,
            lamps: [-1; 4],
            cab: None,
            shown: false,
            posed: false,
        };
        f.seat_in(seat);
        Some(f)
    }

    /// Put the figure into (another) vehicle's driver's seat: `false` when it has none.
    /// The traffic keeps a few figures and moves them from bus to bus.
    pub fn attach(&mut self, v: &impl DriverCar) -> bool {
        match seat_of(v) {
            Some(seat) => {
                self.seat_in(seat);
                true
            }
            None => false,
        }
    }

    fn seat_in(&mut self, seat: omsi_vehicle::cabin::PassPos) {
        self.hip = Vec3::from(seat.pos);
        self.seat_height = seat.height;
        self.heading = seat.rot;
        self.lamps = seat.illumination;
        self.posed = false;
        log::debug!(
            "driver: {} on [drivpos] ({:.2}, {:.2}, {:.2})",
            self.ty
                .def
                .path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy(),
            self.hip.x,
            self.hip.y,
            self.hip.z
        );
    }

    /// Hide the figure (kept for another bus).
    pub fn hide(&mut self, renderer: &Renderer, scene: &mut Scene) {
        for (_, inst) in &self.meshes {
            renderer.set_params(scene, *inst, &[], false, &[]);
        }
        self.shown = false;
    }

    /// Move the figure with the vehicle's body (`position`, `body`).
    pub fn follow(&self, renderer: &Renderer, scene: &mut Scene, position: DVec3, body: Mat4) {
        if !self.shown || !self.posed {
            return;
        }
        // (a seated person's origin is `[seatheight]` under the seat)
        let anchor = self.hip - Vec3::Z * self.ty.def.seat_height;
        let at = position + body.transform_point3(anchor).as_dvec3();
        let xf = body * Mat4::from_rotation_z(-self.heading.to_radians());
        for (_, inst) in &self.meshes {
            renderer.set_transform(scene, *inst, at, xf);
        }
    }

    /// Pose and place the figure; `show` false hides it, `mirror_only` keeps it out of the
    /// window's picture but in the mirrors (the driver's own view: OMSI shows the driver in the
    /// mirrors while one looks from his seat).
    pub fn update(
        &mut self,
        renderer: &Renderer,
        scene: &mut Scene,
        v: &impl DriverCar,
        render: &crate::VehicleRender,
        show: bool,
        mirror_only: bool,
    ) {
        if show != self.shown {
            for (_, inst) in &self.meshes {
                renderer.set_params(scene, *inst, &[], show, &[]);
            }
            self.shown = show;
        }
        for (_, inst) in &self.meshes {
            renderer.set_mirror_only(scene, *inst, mirror_only);
        }
        if !show {
            return;
        }
        if !self.posed {
            self.sit(renderer, scene);
        }
        self.follow(renderer, scene, v.position(), v.body_rotation());
        // lit by the seat's four lamps as Omsi.exe lights a seated person (0x62f7b8 enables
        // them as Direct3D lights for the figure): the bus meshes' point lights, coloured,
        // falling off with distance and only on the side facing them. (A flat warm term of
        // the lamps' sum lit the figure evenly on every side, glowing in the dark cab.)
        let (first, count) = render
            .seat_lamps(v.ty().model.interior_lights.len(), &self.lamps)
            .unwrap_or((0, 0));
        for (_, inst) in &self.meshes {
            renderer.set_interior(scene, *inst, 0.0);
            renderer.set_interior_lamps(scene, *inst, first, count);
        }
    }

    fn sit(&mut self, renderer: &Renderer, scene: &mut Scene) {
        let mut anim = OmsiAnim::default();
        anim.advance(
            &self.ty.omsi,
            &AnimInput {
                kind: 2,
                room_height: 50.0,
                seat_height: self.seat_height,
                ..Default::default()
            },
        );
        let bones = slots_from_omsi(&anim.bones(&self.ty.omsi));
        let (mut pos, mut nrm) = (Vec::new(), Vec::new());
        for (m, (id, _)) in self.ty.meshes.iter().zip(&self.meshes) {
            skin(m, &bones, &mut pos, &mut nrm);
            renderer.update_mesh(scene, *id, &pos, &nrm, &m.data.uvs);
        }
        self.posed = true;
    }

    /// Allow photo shutter samples to move the driver with the bus.
    pub fn instances(&self) -> impl Iterator<Item = usize> + '_ {
        self.meshes.iter().map(|m| m.1)
    }

    /// The figure at the wheel (the player's own when getting up).
    pub fn human_type(&self) -> Arc<HumanType> {
        self.ty.clone()
    }
}

/// The vehicle's first `[drivpos]` (as the vehicle gives it, see `DriverCar::driver_seat`).
fn seat_of(v: &impl DriverCar) -> Option<omsi_vehicle::cabin::PassPos> {
    v.driver_seat()
}

pub use omsi_sim::vehicle::{cabin_of, part_cab_seat};

/// The driver figure: one of the map's `drivers.txt` (the human files OMSI draws at the
/// wheel of its buses - Spandau and Grundorf name `humans\\axyz\\man01.hum`; OMSI
/// reads the list with the map, the original), chosen by `pick`; without the list OMSI's own
/// driver figure `Humans/*/DBC_man04_driver.hum`. Each file is read once.
/// The figure `DriverFigure::new` gives a driver with this `pick` (0: the player): also the
/// player's figure on foot, so that getting out of the bus or having none changes no clothes.
pub fn driver_type(world: &crate::World, pick: u64) -> Option<Arc<HumanType>> {
    let listed: Vec<std::path::PathBuf> =
        omsi_map::ailists::load_list(&world.map_dir.join("drivers.txt"))
            .iter()
            .map(|l| omsi_cfg::resolve_path(&world.root, l))
            .collect();
    let path = if listed.is_empty() {
        let mut found: Vec<std::path::PathBuf> = Vec::new();
        for r in omsi_cfg::content_dirs("Humans") {
            for (group, is_dir) in omsi_cfg::vfs::list_dir(&r).unwrap_or_default() {
                if !is_dir {
                    continue;
                }
                let d = r.join(&group);
                for (n, _) in omsi_cfg::vfs::list_dir(&d).unwrap_or_default() {
                    let lower = n.to_string_lossy().to_ascii_lowercase();
                    if lower.ends_with(".hum") && lower.contains("driver") {
                        found.push(d.join(&n));
                    }
                }
            }
        }
        found.sort_by_key(|p| {
            let n = p
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_ascii_lowercase();
            (!n.starts_with("dbc_man04"), n)
        });
        found.into_iter().next()?
    } else {
        listed[(pick % listed.len() as u64) as usize].clone()
    };
    cached_type(&path)
}

/// A driver figure's type, read once per file.
pub fn cached_type(path: &std::path::Path) -> Option<Arc<HumanType>> {
    static TYPES: std::sync::Mutex<
        Option<std::collections::HashMap<std::path::PathBuf, Option<Arc<HumanType>>>>,
    > = std::sync::Mutex::new(None);
    let path = path.to_path_buf();
    let mut types = TYPES.lock().unwrap_or_else(|e| e.into_inner());
    types
        .get_or_insert_with(Default::default)
        .entry(path.clone())
        .or_insert_with(|| {
            HumanType::load(&path)
                .map_err(|e| log::warn!("driver {}: {e:#}", path.display()))
                .ok()
                .map(Arc::new)
        })
        .clone()
}
