//! The timetable's trip times and the stations a trip calls at.

use super::*;

impl TripTimes {
    pub fn new(
        stations: &[i64],
        profile: Option<&omsi_timetable::TripProfile>,
        link_length: &dyn Fn(i64, i64) -> Option<f64>,
    ) -> TripTimes {
        let n = stations.len();
        let duration = profile
            .map(|p| p.factor as f64 * 60.0)
            .filter(|d| *d > 0.0)
            .unwrap_or(600.0);
        let mut arr: Vec<Option<f64>> = vec![None; n];
        let mut dep: Vec<Option<f64>> = vec![None; n];
        let mut stops = vec![true; n];
        let mut kinds = vec![0u8; n];
        if let Some(p) = profile {
            let at = |i: i32| usize::try_from(i).ok().filter(|i| *i < n);
            for (i, m) in &p.man_arr_time {
                if let Some(i) = at(*i) {
                    arr[i] = Some(*m as f64 * 60.0);
                }
            }
            for (i, m) in &p.man_dep_time {
                if let Some(i) = at(*i) {
                    dep[i] = Some(*m as f64 * 60.0);
                }
            }
            for (i, v) in &p.other_stopping {
                if let Some(i) = at(*i) {
                    kinds[i] = (*v).clamp(0, 255) as u8;
                    if *v == 2 {
                        stops[i] = false;
                    }
                }
            }
        }
        // the trip leaves its first station at its departure and reaches the last one after
        // the profile's duration, unless the profile times them itself
        if n > 0 && arr[0].is_none() && dep[0].is_none() {
            dep[0] = Some(0.0);
        }
        if n > 1 && arr[n - 1].is_none() && dep[n - 1].is_none() {
            arr[n - 1] = Some(duration);
        }
        // the distance to every station along the links (a missing link counts 500 m)
        let mut along = vec![0.0f64; n];
        for i in 1..n {
            along[i] = along[i - 1]
                + link_length(stations[i - 1], stations[i])
                    .unwrap_or(500.0)
                    .max(1.0);
        }
        let timed: Vec<usize> = (0..n)
            .filter(|&i| arr[i].is_some() || dep[i].is_some())
            .collect();
        let mut out = Vec::with_capacity(n);
        let mut last = 0.0f64;
        for i in 0..n {
            let (a, d) = match (arr[i], dep[i]) {
                (Some(a), Some(d)) => (a, d.max(a)),
                (Some(a), None) => (a, a),
                (None, Some(d)) => (d, d),
                (None, None) => {
                    let p = timed.iter().rev().find(|&&k| k < i).copied();
                    let q = timed.iter().find(|&&k| k > i).copied();
                    let t = match (p, q) {
                        (Some(p), Some(q)) => {
                            let t0 = dep[p].or(arr[p]).unwrap_or(0.0);
                            let t1 = arr[q].or(dep[q]).unwrap_or(t0);
                            let span = along[q] - along[p];
                            if span > 0.0 {
                                t0 + (t1 - t0) * (along[i] - along[p]) / span
                            } else {
                                t0
                            }
                        }
                        (Some(p), None) => dep[p].or(arr[p]).unwrap_or(0.0),
                        (None, Some(q)) => arr[q].or(dep[q]).unwrap_or(0.0),
                        (None, None) => 0.0,
                    };
                    (t, t)
                }
            };
            // never back in time
            let a = a.max(last);
            let d = d.max(a);
            last = d;
            out.push((a, d));
        }
        // a trip with a route of stations lasts until it reaches the last one
        let duration = if n > 1 { out[n - 1].0 } else { duration };
        TripTimes {
            stations: out,
            stops,
            kinds,
            duration: duration.max(1.0),
        }
    }
}

/// The stations a trip calls at: its `[station_typ2]` objects, or the objects of the older
/// `[station]` records the trains, the ferry and the U-Bahn of Spandau still use (their first
/// line is the object id).
/// The station targets of [`Schedule::stop_targets`] from the trips' stops and termini: a bus
/// goes to a stop when it shows the trip's terminus, that stop or one after it (0x61cbc8).
/// A stop is never a target of itself or of another stop of the same name (the platforms
/// of one station, the first and last stop of a circular line): somebody waiting there who
/// drew it got in, found the bus at their stop and got straight off again, over and over,
/// every one of them adding another pedestrian (#795).
pub fn station_targets(
    trips: impl Iterator<Item = (Vec<i64>, String)>,
    name_of: impl Fn(i64) -> String,
) -> HashMap<i64, Vec<(String, HashSet<String>)>> {
    let mut named: HashMap<i64, Vec<(String, HashSet<String>)>> = HashMap::new();
    for (stations, terminus) in trips {
        for (k, from) in stations.iter().enumerate() {
            let here = name_of(*from);
            let targets = named.entry(*from).or_default();
            let later: Vec<String> = stations[k + 1..].iter().map(|id| name_of(*id)).collect();
            for (i, to) in later.iter().enumerate() {
                if *to == here {
                    continue;
                }
                let termini = std::iter::once(&terminus).chain(&later[i..]).cloned();
                match targets.iter_mut().find(|t| t.0 == *to) {
                    Some(t) => t.1.extend(termini),
                    None => targets.push((to.clone(), termini.collect())),
                }
            }
        }
    }
    named
}

/// The names of [`Schedule::stop_names`]: those of `Busstops.cfg`, then those the trips give
/// their own stations.
pub fn stop_names(
    bus_stops: &[omsi_timetable::BusStopEntry],
    trips: &[omsi_timetable::Trip],
) -> HashMap<i64, String> {
    let listed = bus_stops.iter().map(|b| (b.object_id, b.name.as_str()));
    let of_trips = trips
        .iter()
        .filter(|t| t.stations.is_empty())
        .flat_map(|t| &t.stations_legacy)
        .filter_map(|r| Some((r.first()?.trim().parse().ok()?, r.get(2)?.as_str())));
    let mut names = HashMap::new();
    for (id, name) in listed.chain(of_trips) {
        let name = name.trim();
        if !name.is_empty() {
            names.entry(id).or_insert_with(|| name.to_string());
        }
    }
    names
}

pub fn trip_stations(trip: &omsi_timetable::Trip) -> Vec<i64> {
    trip.station_ids()
}
