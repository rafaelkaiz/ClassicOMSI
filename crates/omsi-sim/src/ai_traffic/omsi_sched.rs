//! The timetable vehicles of the traffic that follows Omsi.exe (docs/OMSI_TRAFFIC.md part
//! 5): the map's timetable, depots and stops given to `omsi_traffic::Schedule`, and what
//! the game needs to make each vehicle's car.

use super::*;
use crate::omsi_traffic::{
    ActorId, AiGroup, AiType, Fleet, RvFile, Schedule, Station, Today, VehicleParams,
    build_timetable,
};
use crate::timetable_run::DepotVehicle;

/// Seconds after the timetable was given in which every missing vehicle is made at once
/// (§5.2, a situation loading), not one a pass.
const FILL_SECONDS: f32 = 10.0;

/// What the map gives the timetable vehicles when a session starts.
pub struct SchedStart<'a> {
    pub data: &'a omsi_timetable::TimetableData,
    /// The tiles of `global.cfg` in the order the timetable counts them.
    pub tiles: Vec<(i32, i32)>,
    /// The depot groups of the AI lists, by name.
    pub depots: Vec<(String, Vec<DepotVehicle>)>,
    pub car_use: &'a [omsi_timetable::CarUse],
    /// One per `data.bus_stops`, in its order.
    pub stations: Vec<Station>,
    /// `[AIPriorityScheduled]`.
    pub priority: i32,
    /// The map's date, yyyymmdd.
    pub date: i32,
}

/// A vehicle file of a depot group.
pub struct SchedType {
    pub ty: Arc<VehicleType>,
    pub entries: Vec<omsi_map::DepotEntry>,
    pub hof: Option<Arc<omsi_vehicle::Hof>>,
}

/// What makes the car of a timetable vehicle.
pub struct BusWanted {
    pub ty: Arc<VehicleType>,
    /// Its line of the AI lists: number, plate and paint.
    pub entry: Option<omsi_map::DepotEntry>,
    pub hof: Option<Arc<omsi_vehicle::Hof>>,
    pub line: String,
    pub terminus: String,
}

/// The days since 1 January of year 0 of a date written yyyymmdd.
pub fn day_number(yyyymmdd: i32) -> i32 {
    let (y, m, d) = (yyyymmdd / 10000, yyyymmdd / 100 % 100, yyyymmdd % 100);
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy
}

fn vehicle_file(p: &str) -> String {
    p.trim().replace('\\', "/").to_ascii_lowercase()
}

impl TrafficSim {
    /// The map's timetable runs in Omsi.exe's traffic from now on. The depot groups join
    /// its AI list after the random traffic's.
    pub fn start_omsi_schedule(&mut self, start: SchedStart<'_>) {
        let (time, max) = (self.time, self.max_scheduled as usize);
        let Some(run) = self.omsi.as_mut() else {
            return;
        };
        if run.game.schedule.is_some() {
            return;
        }
        let ailist = &mut run.game.traffic.ailist;
        run.sched_base = ailist.all_veh.len();
        let mut fleet = Fleet {
            files: vec![String::new(); ailist.all_veh.len()],
            numbers: ailist
                .groups
                .iter()
                .map(|g| vec![Vec::new(); g.types.len()])
                .collect(),
            ..Fleet::default()
        };
        for (name, vehicles) in start.depots {
            let (mut types, mut numbers) = (Vec::new(), Vec::new());
            for (ty, entries, hof) in vehicles {
                types.push(AiType {
                    vehicle: ailist.all_veh.len(),
                    nonused_count: entries.len().max(1) as u32,
                });
                numbers.push(
                    entries
                        .iter()
                        .map(|e| e.number.trim().to_string())
                        .collect(),
                );
                ailist
                    .all_veh
                    .push(VehicleParams::from_file(&ty.def, extents(&ty, 12.0)));
                fleet
                    .files
                    .push(vehicle_file(&ty.def.path.to_string_lossy()));
                run.sched_types.push(SchedType { ty, entries, hof });
            }
            ailist.groups.push(AiGroup { ident: name, types });
            fleet.numbers.push(numbers);
        }
        let names: Vec<String> = ailist.groups.iter().map(|g| g.ident.clone()).collect();
        let tiles = start.tiles;
        let tile = |i: i64| usize::try_from(i).ok().and_then(|i| tiles.get(i).copied());
        let mut tt = build_timetable(start.data, &tile, &names);
        let files: Vec<RvFile> = start
            .car_use
            .iter()
            .map(|c| {
                let mut f = RvFile::from_car_use(c, day_number);
                for t in &mut f.types_line {
                    *t = vehicle_file(t);
                }
                f
            })
            .collect();
        let day = day_number(start.date);
        fleet.refresh_reservations(&mut tt, ailist, &files, day, &mut run.game.rng);
        let (lines, tours) = (
            tt.lines.len(),
            tt.lines.iter().map(|l| l.tours.len()).sum::<usize>(),
        );
        let with_group = tt
            .lines
            .iter()
            .flat_map(|l| &l.tours)
            .filter(|t| t.aigroup_index.is_some())
            .count();
        let mut stations = start.stations;
        let mut unlisted = 0;
        for stop in tt.trips.iter_mut().flat_map(|t| t.busstops.iter_mut()) {
            if stop.station >= 0 {
                continue;
            }
            let at = stations.iter().position(|s| s.id_code == stop.id_code);
            let at = at.unwrap_or_else(|| {
                unlisted += 1;
                stations.push(Station {
                    id_code: stop.id_code,
                    pos: glam::DVec3::splat(1e9),
                    heading: 0.0,
                    anschmiegdist: None,
                    side: 0,
                });
                stations.len() - 1
            });
            stop.station = at as i32;
        }
        if unlisted > 0 {
            log::info!(
                "omsi traffic: {unlisted} stops of the trips are not in the map's stop list"
            );
        }
        let mut sched = Schedule::new(tt, stations, fleet, start.priority, max);
        sched.network_changed(&run.game.net);
        log::info!(
            "omsi traffic: timetable of {lines} lines and {tours} tours ({with_group} with a vehicle group), {} vehicle files in the depots, at most {max} vehicles, priority {}",
            run.sched_types.len(),
            start.priority
        );
        run.game.schedule = Some(sched);
        run.sched_day = Some((day, self.day_time));
        run.sched_since = time;
    }

    /// Omsi.exe's traffic runs and has no timetable yet.
    pub fn omsi_wants_schedule(&self) -> bool {
        self.omsi
            .as_ref()
            .is_some_and(|run| run.game.schedule.is_none())
    }

    /// The car to make for the timetable vehicle `id`, if it is one.
    /// The stations are placed anew when the loaded tiles are another set than `generation`
    /// (a stop's object has a place only while its tile is loaded).
    pub fn omsi_place_stations(
        &mut self,
        generation: u64,
        place: impl Fn(u32) -> Option<crate::omsi_traffic::Station>,
    ) {
        let Some(run) = self.omsi.as_mut() else {
            return;
        };
        if run.sched_places == Some(generation) {
            return;
        }
        if let Some(s) = run.game.schedule.as_mut() {
            run.sched_places = Some(generation);
            for st in &mut s.stations {
                if let Some(new) = place(st.id_code) {
                    *st = new;
                }
            }
        }
    }

    /// Omsi.exe's traffic gets its people: `count` of them, made once.
    pub fn omsi_start_people(&mut self, count: usize) {
        if let Some(run) = self.omsi.as_mut() {
            run.game.start_people(count);
        }
    }

    /// The pedestrians of Omsi.exe's traffic that are to be seen: id, place, heading
    /// (degrees) and speed (m/s). None without that traffic or before it has its people.
    pub fn omsi_walkers(&self) -> Option<Vec<(u32, glam::DVec3, f64, f32)>> {
        let people = self.omsi.as_ref()?.game.people.as_ref()?;
        let seen = people.persons.iter().filter(|p| p.walks() && p.renderme);
        Some(
            seen.map(|p| {
                let heading = p.heading.to_degrees().rem_euclid(360.0);
                (p.id().0, p.pos, heading, p.act_speed)
            })
            .collect(),
        )
    }

    pub fn omsi_bus_wanted(&self, id: u64) -> Option<BusWanted> {
        let run = self.omsi.as_ref()?;
        let bus = run.game.bus(ActorId(id as u32))?;
        let t = run
            .sched_types
            .get(bus.veh.model.checked_sub(run.sched_base)?)?;
        let entry = bus.number.as_ref().and_then(|n| {
            t.entries
                .iter()
                .find(|e| e.number.trim() == n.trim())
                .cloned()
        });
        Some(BusWanted {
            ty: t.ty.clone(),
            entry,
            hof: t.hof.clone(),
            line: bus.linie.clone(),
            terminus: bus.terminus.clone(),
        })
    }
}

impl omsi_run::OmsiRun {
    /// The day and time the timetable goes by this frame, and whether it still fills up.
    pub(super) fn timetable_clock(
        &mut self,
        sim_time: f32,
        day_time: f64,
        weekday: i32,
        holidays: (bool, bool),
    ) {
        let Some((day, since)) = self.sched_day else {
            return;
        };
        let days = (day_time / 86400.0).floor() - (since / 86400.0).floor();
        self.game.today = Some(Today {
            date: day + days as i32,
            weekday: weekday.rem_euclid(7) as u8,
            holiday: holidays.0,
            school_holidays: holidays.1,
            time: day_time.rem_euclid(86400.0),
        });
        if let Some(s) = self.game.schedule.as_mut() {
            s.initializing = sim_time < self.sched_since + FILL_SECONDS;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::day_number;

    #[test]
    fn day_numbers_count_the_days_between_dates() {
        assert_eq!(day_number(19940531) - day_number(19940530), 1);
        assert_eq!(day_number(19940301) - day_number(19940228), 1);
        assert_eq!(day_number(19960301) - day_number(19960228), 2);
        assert_eq!(day_number(19950101) - day_number(19941231), 1);
    }
}
