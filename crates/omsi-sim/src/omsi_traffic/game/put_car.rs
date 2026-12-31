//! Vehicles put on the road from outside.

use glam::DVec3;

use super::super::ailist::AiGroup;
use super::*;

impl Game {
    /// A vehicle asked for from outside (a plugin) on `path`, at the point of it nearest `at`
    /// and at `speed` (m/s), whatever the density and the cap say: the next frame reports it
    /// as made, and it drives, leaves and goes as every random vehicle does.
    pub fn put_car(
        &mut self,
        path: PathId,
        reverse: bool,
        at: DVec3,
        model: usize,
        speed: f32,
    ) -> Option<ActorId> {
        let seg = self.net.path(path)?;
        let steps = (seg.length / 0.5).ceil().max(1.0) as usize;
        let z = (0..=steps)
            .map(|k| seg.length * k as f32 / steps as f32)
            .min_by(|a, b| {
                let away = |z: f32| seg.point_at(z, seg.offset_x).distance_squared(at);
                away(*a).total_cmp(&away(*b))
            })?;
        let params = self.traffic.ailist.all_veh.get(model)?.clone();
        let group = |g: &AiGroup| g.types.iter().any(|t| t.vehicle == model);
        let index = self.traffic.ailist.groups.iter().position(group)?;
        let groups = &self.traffic.dens.groups;
        let uvg = groups.iter().position(|g| g.ailist_index == index)?;
        let id = ActorId(self.traffic.next_id);
        let mut info = PathInfo::new(id, Driver::Random, path, z);
        info.path_pos.x = seg.offset_x;
        info.uvg = uvg as u16;
        info.spurwechsel_auto = true;
        info.reverse = reverse;
        info.veloc = speed;
        self.traffic.next_id += 1;
        let mut v = Vehicle::new(info, params, &self.net);
        v.model = model;
        v.draw_rowdy(&mut self.rng);
        v.place(&self.net);
        self.traffic.vehicles.push(v);
        Some(id)
    }
}
