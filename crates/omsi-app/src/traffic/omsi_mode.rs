//! The traffic that follows Omsi.exe (`omsi_sim::omsi_traffic`, `--omsi-traffic`) in the
//! game: started in place of the random traffic of a session, its vehicles made into the
//! cars the game draws.

use super::*;
use crate::scene::World;
use omsi_sim::ai_traffic::omsi_run::OmsiStart;
use omsi_sim::omsi_traffic;

impl Traffic {
    /// Run Omsi.exe's traffic in this session if it was asked for. A session played over
    /// the network keeps the old traffic: its table and the clients' copies are that one's.
    pub fn start_omsi(&mut self, world: &World, online: bool) {
        if !omsi_traffic::asked() {
            return;
        }
        if !omsi_traffic::runs(true, online) {
            log::warn!(
                "omsi traffic: asked for, but this is a network session - the old traffic runs"
            );
            self.drop_omsi_tiles(world);
            return;
        }
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(1, |d| d.subsec_nanos());
        self.sim.start_omsi(OmsiStart {
            lht: world.global.left_hand_traffic,
            map_version: world.global.version.max(0) as u32,
            road_curve: world.global.traffic_density_road.clone(),
            passenger_curve: world.global.traffic_density_passenger.clone(),
            max_parked: 0,
            seed,
            inbox: world.omsi_traffic_inbox.clone(),
        });
    }

    /// Without Omsi.exe's traffic nobody takes what the tiles bring for it.
    pub fn drop_omsi_tiles(&self, world: &World) {
        if self.sim.omsi.is_none() {
            world.omsi_traffic_inbox.take();
        }
    }

    /// Every vehicle Omsi.exe's traffic made since the last call gets its car: the
    /// vehicle's scripts, sounds and picture, placed by the traffic each frame.
    pub(crate) fn make_omsi_cars(&mut self, world: &World) {
        let wanted = match self.sim.omsi.as_mut() {
            Some(run) => std::mem::take(&mut run.wanted),
            None => return,
        };
        for (id, model) in wanted {
            let Some((ty, _, kind, _)) = self.sim.types.get(model).cloned() else {
                continue;
            };
            let (mut vehicle, scheme, trailers) = self.fresh_vehicle(
                world,
                kind,
                &ty,
                id.wrapping_mul(0x9e37_79b9_7f4a_7c15),
                None,
                None,
            );
            vehicle.ground = None;
            vehicle.contact = None;
            self.sim.push_outside_car(id, vehicle, None);
            self.looks.forget(id);
            self.events.push(TrafficEvent::Spawned {
                id,
                ty,
                scheme,
                trailers,
            });
        }
    }
}
