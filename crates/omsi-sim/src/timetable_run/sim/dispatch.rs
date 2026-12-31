//! The departures due each frame (which trip leaves when, which wait for their tiles or for
//! their tour's bus), tours handing their bus on, trips carried on as tiles load.
//! omsi-app's `schedule` puts the buses on the road and takes them off.

use super::*;
use crate::ai_traffic::omsi_sched::BusRun;

/// A tour's bus takes its next trip on only from one of the trip's first lanes (or a short
/// way onto one of them): Omsi.exe starts every trip at its beginning.
pub const TOUR_ENTRY_LANES: usize = 4;

/// Where on the next trip's route `section` the tour's bus standing on `lane` takes it on:
/// only on one of its first lanes. A tour repeating the same trip leaves its bus on the
/// route's last lane, and taken on there the trip was over at once - the bus stood at the
/// last stop for good, and every bus behind it queued (#976).
pub fn tour_entry(section: &[usize], lane: usize) -> Option<usize> {
    section
        .iter()
        .take(TOUR_ENTRY_LANES)
        .position(|&l| l == lane)
}

impl ScheduleSim {
    /// The departure a timetable bus on the road runs.
    pub(super) fn departure_of(&self, run: &BusRun) -> Option<usize> {
        let time = run.start_time as f64 - if run.yesterday { DAY } else { 0.0 };
        let from = self.departures.partition_point(|d| d.time < time - 1.0);
        (from..self.departures.len())
            .take_while(|&i| self.departures[i].time <= time + 1.0)
            .find(|&i| {
                let d = &self.departures[i];
                d.trip == run.trip
                    && d.yesterday == run.yesterday
                    && d.line == run.line
                    && d.tour == run.tour
            })
    }

    /// The departure car `id` of the traffic runs, and where it is on it.
    pub(super) fn run_of<'t>(
        &self,
        traffic: &'t TrafficSim,
        id: u64,
    ) -> Option<(usize, BusRun<'t>)> {
        let run = traffic.omsi_bus_run(id)?;
        Some((self.departure_of(&run)?, run))
    }

    /// The line and tour timetable bus `id` drives, and the trip it is on as
    /// `tour_trip_stops` numbers it (`None` when the tour's list has no trip leaving then).
    pub fn tour_of_car(
        &self,
        traffic: &TrafficSim,
        id: u64,
    ) -> Option<(String, String, Option<usize>)> {
        let d = &self.departures[self.run_of(traffic, id)?.0];
        let start = if d.yesterday { d.time + DAY } else { d.time };
        let times = &self.times[d.trip][d.profile];
        let pos = (0..self.tour_trip_count(&d.line, &d.tour)).find(|&p| {
            self.tour_trip_stops(&d.line, &d.tour, p)
                .first()
                .is_some_and(|s| {
                    times
                        .stations
                        .get(s.1)
                        .is_some_and(|x| (s.3 - start - x.1).abs() < 0.5)
                })
        });
        Some((d.line.clone(), d.tour.clone(), pos))
    }

    /// Omsi.exe's station targets (0x61cb18): per bus stop, the stops the timetable's trips
    /// go on to from there, each with the termini of the trips that do. A passenger waiting
    /// at the stop wants one of these targets and boards a bus whose terminus is among its
    /// termini (0x61c33c); the names compare exactly.
    pub fn stop_targets(&self) -> HashMap<i64, Vec<(String, HashSet<String>)>> {
        let names = self.stop_names();
        let name_of = |id: i64| names.get(&id).cloned().unwrap_or_else(|| id.to_string());
        station_targets(
            self.data
                .trips
                .iter()
                .map(|t| (trip_stations(t), t.terminus.trim().to_string())),
            name_of,
        )
    }

    /// Per bus stop object, the stop objects the trips leaving it go on to, by their
    /// timetable name: the very stations whose passengers' exit weight Omsi.exe gives a
    /// destination (0x61a068: the trip's station record), not just any object of that name.
    pub fn stop_target_objects(&self) -> HashMap<i64, HashMap<String, Vec<i64>>> {
        let names = self.stop_names();
        let name_of = |id: i64| names.get(&id).cloned().unwrap_or_else(|| id.to_string());
        let mut out: HashMap<i64, HashMap<String, Vec<i64>>> = HashMap::new();
        for t in &self.data.trips {
            let stations = trip_stations(t);
            for (k, from) in stations.iter().enumerate() {
                let targets = out.entry(*from).or_default();
                for to in &stations[k + 1..] {
                    let ids = targets.entry(name_of(*to)).or_default();
                    if !ids.contains(to) {
                        ids.push(*to);
                    }
                }
            }
        }
        out
    }

    /// The name each bus stop object has in the timetable (`Busstops.cfg`, the first entry
    /// of an object id): what [`Schedule::stop_targets`] calls it. The map object's own
    /// label can read otherwise (renamed in the editor, another code page than the tiles').
    pub fn stop_names(&self) -> HashMap<i64, String> {
        let mut names = HashMap::new();
        for b in &self.data.bus_stops {
            names
                .entry(b.object_id)
                .or_insert_with(|| b.name.trim().to_string());
        }
        names
    }

    pub fn pending(&self) -> usize {
        self.pending.len()
    }

    /// What became of due departure `i` at `day_time` (taken from `next_pending`).
    pub fn settle(&mut self, i: usize, placed: &Placed, day_time: f64) {
        match placed {
            Placed::Spawned => {}
            Placed::Wait => self.waiting.push(i),
            Placed::Busy => {
                // a vehicle stands where the bus would appear (the player's bus may stand
                // there for its whole layover): again in a few seconds, without keeping
                // the traffic on its quick spawning pace meanwhile
                self.retry_at.insert(i, day_time + 3.0);
                self.waiting.push(i);
            }
            Placed::Early | Placed::Drop => {}
        }
    }

    pub fn ai_timetable(&self, i: usize) -> crate::ai_traffic::bus_service::AiTimetable {
        let trip = &self.data.trips[self.departures[i].trip];
        let ids = trip_stations(trip);
        let names = self.trip_stop_names(self.departures[i].trip);
        let times = &self.times_of(i).stations;
        let departure = self.dep_time(i);
        crate::ai_traffic::bus_service::AiTimetable {
            line: self.display_line(i),
            terminus: trip.terminus.clone(),
            stops: ids
                .into_iter()
                .zip(names)
                .zip(times)
                .map(|((id, name), &(arr, dep))| {
                    (id, name, (departure + arr) as f32, (departure + dep) as f32)
                })
                .collect(),
        }
    }

    /// The trip departure `i` runs.
    pub fn trip_of(&self, i: usize) -> &omsi_timetable::Trip {
        &self.data.trips[self.departures[i].trip]
    }

    /// The index in `data.trips` of the trip departure `i` runs.
    pub fn trip_index(&self, i: usize) -> usize {
        self.departures[i].trip
    }

    /// Departure `i`'s bus is out.
    pub fn started(&mut self, i: usize) {
        self.startup.remove(&i);
    }
}
