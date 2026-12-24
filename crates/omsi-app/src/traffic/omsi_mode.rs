//! The traffic that follows Omsi.exe (`omsi_sim::omsi_traffic`, `--omsi-traffic`) in the
//! game: started in place of the random traffic of a session, its vehicles made into the
//! cars the game draws.

use super::*;
use crate::scene::World;
use omsi_sim::ai_traffic::omsi_run::OmsiStart;
use omsi_sim::ai_traffic::omsi_sched::{BusWanted, SchedStart};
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
        let data = world.data();
        let tiles = omsi_sim::timetable_run::TimetableWorld::raw_tiles(&*data);
        let tile = |i: i64| usize::try_from(i).ok().and_then(|i| tiles.get(i).copied());
        let routes = world.signal_routes.iter().filter(|r| !r.entries.is_empty());
        let routes: Vec<_> = routes
            .map(|r| omsi_sim::omsi_traffic::RouteInput {
                signal: r.signal,
                entries: r
                    .entries
                    .iter()
                    .map(|e| {
                        (
                            tile(e[2]).unwrap_or((i32::MAX, i32::MAX)),
                            e[0],
                            e[1].max(0) as u32,
                        )
                    })
                    .collect(),
                speedlimit: r.speed_limit.unwrap_or(0.0),
                reverse: None,
            })
            .collect();
        drop(data);
        self.sim.start_omsi(OmsiStart {
            realrail: world.global.real_rail,
            routes,
            lht: world.global.left_hand_traffic,
            map_version: world.global.version.max(0) as u32,
            road_curve: world.global.traffic_density_road.clone(),
            passenger_curve: world.global.traffic_density_passenger.clone(),
            max_parked: crate::settings::Settings::load().ai_parked_percent.round() as i32,
            seed,
            inbox: world.omsi_traffic_inbox.clone(),
        });
    }

    /// The map's timetable is driven by Omsi.exe's traffic: given to it once, with the
    /// depots of the AI lists and the stops as the map places them.
    pub fn start_omsi_schedule(
        &mut self,
        world: &World,
        sched: &omsi_sim::timetable_run::ScheduleSim,
    ) {
        if !self.sim.omsi_wants_schedule() || self.no_timetable_buses {
            return;
        }
        let data = world.data();
        let stations = sched
            .data
            .bus_stops
            .iter()
            .map(|b| {
                station_at(&data, b.object_id as u32).unwrap_or(omsi_traffic::Station {
                    id_code: b.object_id as u32,
                    pos: glam::DVec3::splat(1e9),
                    heading: 0.0,
                    anschmiegdist: None,
                    side: 0,
                })
            })
            .collect();
        let mut depots: Vec<_> = sched
            .depot_groups()
            .map(|(name, vehicles)| (name.clone(), vehicles.clone()))
            .collect();
        depots.sort_by(|a, b| a.0.cmp(&b.0));
        let mut chains = hashbrown::HashMap::new();
        for (ty, ..) in depots.iter().flat_map(|d| &d.1) {
            if matches!(ty.def.kind, omsi_vehicle::VehicleKind::Other(2)) {
                let chain = self.trailer_chain(ty);
                chains.insert(ty.def.path.clone(), chain);
            }
        }
        let mut trains = Vec::new();
        for (name, zugs) in sched.train_groups() {
            let mut group = Vec::new();
            for zug in zugs {
                let mut cars = Vec::new();
                for (ty, turned) in zug {
                    let mut front = self.coupled_chain(ty, *turned, false);
                    front.reverse();
                    cars.extend(front);
                    cars.push((ty.clone(), *turned));
                    cars.extend(self.coupled_chain(ty, *turned, true));
                }
                let depots = omsi_sim::timetable_run::TimetableWorld::ailists(&*data);
                let depots: Vec<&str> = depots
                    .groups
                    .iter()
                    .filter_map(|g| g.hof.as_deref())
                    .collect();
                let hof = cars.first().and_then(|c| {
                    omsi_sim::timetable_run::pool_depot(c.0.def.dir(), &depots).map(Arc::new)
                });
                group.push((cars, hof));
            }
            trains.push((name.clone(), group));
        }
        trains.sort_by(|a, b| a.0.cmp(&b.0));
        self.sim.start_omsi_schedule(SchedStart {
            chains,
            trains,
            data: &sched.data,
            tiles: omsi_sim::timetable_run::TimetableWorld::raw_tiles(&*data),
            depots,
            car_use: sched.car_use(),
            stations,
            priority: crate::settings::Settings::load().ai_priority_scheduled,
            date: omsi_sim::timetable_run::TimetableWorld::date(&*data),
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
        let data = world.data();
        let generation = omsi_sim::people::World::tiles_generation(&*data);
        self.sim
            .omsi_place_stations(generation, |id| station_at(&data, id));
        let wanted = match self.sim.omsi.as_mut() {
            Some(run) => std::mem::take(&mut run.wanted),
            None => return,
        };
        for (id, model) in wanted {
            let seed = id.wrapping_mul(0x9e37_79b9_7f4a_7c15);
            let (mut vehicle, scheme, trailers, ty) = match self.sim.omsi_bus_wanted(id) {
                Some(bus) => {
                    let (setup, scheme) = depot_bus(&bus, seed);
                    let (v, s, t) = self.fresh_vehicle(
                        world,
                        LaneKind::Street,
                        &bus.ty,
                        seed,
                        Some(scheme),
                        Some(&setup),
                    );
                    log::debug!(
                        "omsi bus {id}: line {:?} terminus {:?} hof {} of {} termini, index {}",
                        setup.timetable.line,
                        setup.timetable.terminus,
                        setup.hof.is_some(),
                        setup.hof.as_ref().map_or(0, |h| h.termini.len()),
                        v.host.tt_terminus_index
                    );
                    (v, s, t, bus.ty)
                }
                None => {
                    let car = self
                        .sim
                        .omsi_car_wanted(id)
                        .map(|ty| (ty, LaneKind::Street));
                    let listed = self.sim.types.get(model).cloned();
                    let Some((ty, kind)) = car.or(listed.map(|(ty, _, kind, _)| (ty, kind))) else {
                        continue;
                    };
                    let (v, s, t) = self.fresh_vehicle(world, kind, &ty, seed, None, None);
                    (v, s, t, ty)
                }
            };
            vehicle.ground = None;
            vehicle.contact = None;
            let mut trailers = trailers;
            if self.sim.omsi_in_train(id) {
                vehicle.trailers.clear();
                trailers.clear();
            }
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

/// The station of stop object `id`, while its tile is loaded.
fn station_at(data: &omsi_sim::world_data::WorldData, id: u32) -> Option<omsi_traffic::Station> {
    let place = data.objects.get(&(id as i64))?;
    Some(omsi_traffic::Station {
        id_code: id,
        pos: place.0,
        heading: place.1[0].to_radians(),
        anschmiegdist: Some(data.stop_length(id as i64)),
        side: data.stop_side(id as i64) as i8,
    })
}

/// A depot bus as Omsi.exe makes it (0x70a174): the fleet number of its line of the AI
/// lists, that line's plate or the one the bus gives the number, and the repaint the line
/// names; a bus without a number draws a repaint.
fn depot_bus(bus: &BusWanted, seed: u64) -> (BusSetup, Option<usize>) {
    let ty = &bus.ty;
    let number = bus.entry.as_ref().map(|e| {
        let plate = if !e.registration.trim().is_empty() {
            e.registration.clone()
        } else if ty.def.registration_mode != 1 {
            ty.def.plate_of_number(&e.number)
        } else {
            String::new()
        };
        (e.number.clone(), plate)
    });
    let scheme = if ty.paint_schemes.is_empty() {
        None
    } else if let Some(e) = &bus.entry {
        ty.paint_schemes
            .iter()
            .position(|s| s.name.trim_end() == e.paint.trim_end())
            .or_else(|| (ty.def.default_paint.trim() == "<nouse>").then_some(0))
    } else {
        Some(((seed >> 42) % ty.paint_schemes.len() as u64) as usize)
    };
    let setup = BusSetup {
        route: Vec::new(),
        stops: Vec::new(),
        number,
        hof: bus.hof.clone(),
        timetable: crate::bus_service::AiTimetable {
            line: bus.line.clone(),
            terminus: bus.terminus.clone(),
            stops: Vec::new(),
        },
    };
    (setup, scheme)
}
