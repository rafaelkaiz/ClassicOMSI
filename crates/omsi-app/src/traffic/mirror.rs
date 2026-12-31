//! LAN play (see `lan_world`): a host keeps traffic around every player and tells the
//! clients its light programs; a client draws the host's cars instead of its own.

use super::*;
use crate::scene::World;

impl Traffic {
    /// Draw the host's traffic from now on (`on`), or simulate our own again: either way
    /// every car there is now goes (ours make room for the host's, the host's copies
    /// cannot drive on by themselves).
    pub fn set_mirror(&mut self, on: bool) {
        if self.sim.mirror == on {
            if !on {
                self.sim.wake_omsi();
            }
            return;
        }
        self.sim.mirror = on;
        self.sim.accident_session_changed();
        if !on {
            let day_time = self.sim.day_time;
            for ctl in &mut self.sim.lights {
                reset_light_runtime(ctl, day_time);
            }
        }
        let ids: Vec<u64> = self.sim.cars.iter().map(|c| c.id).collect();
        for id in ids {
            self.remove_car(id);
        }
        if on {
            self.sim.rest_omsi();
        } else {
            self.sim.wake_omsi();
        }
        self.sim.initial = !on;
        log::info!(
            "traffic: {}",
            if on {
                "the LAN host's traffic is drawn instead of our own"
            } else {
                "simulating our own traffic again"
            }
        );
    }

    /// A car of the host's traffic, standing at `pos` (client). Its id is the host's.
    #[allow(clippy::too_many_arguments)]
    pub fn add_mirror_car(
        &mut self,
        world: &World,
        id: u64,
        ty: Arc<VehicleType>,
        scheme: Option<usize>,
        context: &omsi_net::ai_context::Context,
        hof: Option<Arc<omsi_vehicle::Hof>>,
        pos: DVec3,
        heading: f64,
    ) -> usize {
        let mut host = omsi_sim::VehicleHost::new(omsi_sim::SimClock::default());
        host.remote_sound_triggers = true;
        host.font_lib = Some(world.fonts.clone());
        host.hof = hof;
        if let Some(environment) = &self.script_environment {
            environment.apply_road(&mut host);
        }
        crate::lan_world::apply_ai_context(&mut host, context);
        let scheme = scheme.filter(|i| *i < ty.paint_schemes.len());
        host.paint_scheme = Some(scheme);
        let mut vehicle = VehicleInstance::new(ty.clone(), host);
        // (the host's poses say where it stands; nothing here pulls it onto the ground)
        vehicle.ground = None;
        vehicle.apply_paint_vars(scheme);
        let trailers = self.attach_trailers(&mut vehicle, scheme);
        if !ty.model.text_textures.is_empty() {
            vehicle.init_text_textures(&mut world.fonts.lock(), &|p| {
                omsi_texture::decode_file(p)
                    .ok()
                    .map(|i| (i.width, i.height, i.rgba))
            });
        }
        vehicle.position = pos;
        vehicle.heading = heading;
        let bus = (context.active > 0.5).then(|| Box::new(BusService::new(Vec::new())));
        self.sim.push_outside_car(id, vehicle, bus);
        self.looks.forget(id);
        self.events.push(TrafficEvent::Spawned {
            id,
            ty: ty.clone(),
            scheme,
            trailers,
        });
        self.sim.cars.len() - 1
    }

    /// A vehicle type the traffic has loaded already (the random traffic's types and the
    /// coupled parts), by file.
    pub fn loaded_type(&self, path: &Path) -> Option<Arc<VehicleType>> {
        self.sim
            .types
            .iter()
            .map(|t| &t.0)
            .chain(self.sim.trailer_types.values().flatten())
            .find(|t| t.def.path == path)
            .cloned()
    }
}
