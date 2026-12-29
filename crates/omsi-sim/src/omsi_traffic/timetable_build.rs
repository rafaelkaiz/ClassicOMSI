//! The timetable in memory from the map's parsed `TTData` (§5.1).

use omsi_timetable::TimetableData;

use super::timetable::{
    Busstop, Line, NO_PATH, PathKey, Profile, StnLink, StopTime, Timetable, Tour, TourEntry, Track,
    TrackEntry, Trip, ValidOn,
};

/// A stop's times as the trip file gives them (minutes are already seconds here).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ManualTime {
    pub arr: Option<f32>,
    pub dep: Option<f32>,
    pub stopping: u8,
}

/// `RefreshProfile`'s anchor time (0x7342fc): of a stop with manual times, the later one
/// looking back and the earlier one looking ahead.
fn anchor(m: &ManualTime, back: bool) -> Option<f32> {
    match (m.arr, m.dep) {
        (Some(a), Some(d)) => Some(if back { a.max(d) } else { a.min(d) }),
        (None, Some(d)) => Some(d),
        (Some(a), None) => Some(a),
        (None, None) => None,
    }
}

/// 0x7f0aa0: the line through (x0, t0) and (x1, t1) at `x`; their mean when x0 = x1.
fn interpolate(x0: f32, x1: f32, t0: f32, t1: f32, x: f32) -> f32 {
    if x0 == x1 {
        (t0 + t1) / 2.0
    } else {
        t0 + (x - x0) * (t1 - t0) / (x1 - x0)
    }
}

/// §5.1 `RefreshProfile` (0x734374): the arrival and departure of every stop. A stop
/// without manual times lies on the line, by distance, between the nearest stops with
/// manual times before and after it (the trip's start at time 0 and its end, `end_dist`, at
/// `time_all` where there is none); a manual arrival alone departs no earlier than that, a
/// manual departure alone arrives no later.
pub fn profile_times(time_all: f32, end_dist: f32, dist: &[f32], manual: &[ManualTime]) -> Profile {
    let stop_times = (0..dist.len())
        .map(|i| {
            let m = manual.get(i).copied().unwrap_or_default();
            let back = (0..=i)
                .rev()
                .find_map(|k| Some((dist[k], anchor(manual.get(k)?, true)?)));
            let ahead =
                (i..dist.len()).find_map(|k| Some((dist[k], anchor(manual.get(k)?, false)?)));
            let (x0, t0) = back.unwrap_or((0.0, 0.0));
            let (x1, t1) = ahead.unwrap_or((end_dist, time_all));
            let t = interpolate(x0, x1, t0, t1, dist[i]);
            let (arr_time, dep_time) = match (m.arr, m.dep) {
                (Some(a), Some(d)) => (a, d),
                (Some(a), None) => (a, a.max(t)),
                (None, Some(d)) => (d.min(t), d),
                (None, None) => (t, t),
            };
            StopTime {
                arr_time,
                dep_time,
                stopping: m.stopping,
            }
        })
        .collect();
    Profile {
        time_all,
        stop_times,
    }
}

fn entry(
    values: &[f64],
    length: f64,
    dist: &mut f32,
    coord: &dyn Fn(i64) -> Option<(i32, i32)>,
) -> TrackEntry {
    let key = coord(values[2] as i64).map(|coord| PathKey {
        coord,
        parent_id: values[0] as i64,
        parent_path: values[1] as u32,
    });
    let e = TrackEntry {
        key,
        path: NO_PATH,
        dist: *dist,
    };
    *dist += length as f32;
    e
}

fn manual_times(p: &omsi_timetable::TripProfile, n: usize) -> Vec<ManualTime> {
    let mut m = vec![ManualTime::default(); n];
    let at = |i: i32| usize::try_from(i).ok().filter(|i| *i < n);
    for (i, v) in &p.man_arr_time {
        if let Some(i) = at(*i) {
            m[i].arr = Some(v * 60.0);
        }
    }
    for (i, v) in &p.man_dep_time {
        if let Some(i) = at(*i) {
            m[i].dep = Some(v * 60.0);
        }
    }
    for (i, v) in &p.other_stopping {
        if let Some(i) = at(*i) {
            m[i].stopping = (*v).clamp(0, 255) as u8;
        }
    }
    m
}

fn build_trip(
    data: &TimetableData,
    tracks: &[Track],
    links: &[StnLink],
    t: &omsi_timetable::Trip,
) -> Trip {
    let station_of = |id: i64| {
        data.bus_stops
            .iter()
            .position(|b| b.object_id == id)
            .map_or(-1, |i| i as i32)
    };
    let track = (!t.display_name.is_empty())
        .then(|| {
            data.tracks.iter().position(|x| {
                x.path
                    .file_stem()
                    .is_some_and(|s| s.to_string_lossy().eq_ignore_ascii_case(&t.display_name))
            })
        })
        .flatten();
    let ids = t.station_ids();
    let mut busstops = Vec::new();
    let mut stn_links: Vec<Vec<usize>> = Vec::new();
    let end_dist;
    if let Some(tr) = track {
        // (legacy `[station]`, 0x7294d4..0x729980: object, track entry, name, tile, then
        // +0x34, +0x3c, +0x38 and +0x20)
        for s in &t.stations_legacy {
            let num = |i: usize| s.get(i).map_or(0.0, |v| omsi_cfg::parse_f64(v));
            let id = num(0) as i64;
            busstops.push(Busstop {
                id_code: id as u32,
                station: station_of(id),
                path: None,
                dist: num(5) as f32,
                trackentry: num(1).max(0.0) as usize,
                x_path: num(4) as f32,
                name: s.get(2).map_or(String::new(), |n| n.trim().to_string()),
                aussteiger: s.get(7).map(|v| omsi_cfg::parse_f64(v) as f32),
            });
        }
        end_dist = tracks[tr].laenge;
    } else {
        let mut dist = 0.0;
        for (i, id) in ids.iter().enumerate() {
            let leaving: Vec<usize> = match ids.get(i + 1) {
                Some(to) => (0..data.stn_links.len())
                    .filter(|l| {
                        data.stn_links[*l].from_id == *id && data.stn_links[*l].to_id == *to
                    })
                    .collect(),
                None => Vec::new(),
            };
            let first = |l: &Vec<usize>| l.first().map(|l| (&data.stn_links[*l], &links[*l]));
            let (trackentry, x_path) = match (i, stn_links.last().and_then(first), first(&leaving))
            {
                (0, _, Some((d, _))) => (d.params[4].max(0.0) as usize, d.params[0] as f32),
                (_, Some((d, l)), _) => {
                    dist += l.laenge;
                    (d.params[5].max(0.0) as usize, d.params[1] as f32)
                }
                _ => (0, 0.0),
            };
            busstops.push(Busstop {
                id_code: *id as u32,
                station: station_of(*id),
                path: None,
                dist,
                trackentry,
                x_path,
                name: data
                    .bus_stops
                    .iter()
                    .find(|b| b.object_id == *id)
                    .map_or(String::new(), |b| b.name.clone()),
                aussteiger: None,
            });
            stn_links.push(leaving);
        }
        end_dist = dist;
    }
    let dist: Vec<f32> = busstops.iter().map(|b| b.dist).collect();
    let profiles = t
        .profiles
        .iter()
        .map(|p| {
            profile_times(
                p.factor * 60.0,
                end_dist,
                &dist,
                &manual_times(p, dist.len()),
            )
        })
        .collect();
    Trip {
        target: t.terminus.clone(),
        linie: t.line.clone(),
        trainrev: t.train_reverse,
        profiles,
        busstops,
        track,
        stn_links,
    }
}

/// The timetable of a map: `tile_coord` gives the tile a file's tile number stands for,
/// `ai_groups` the idents of the AI list's groups in their order. `Timetable::resolve` has
/// to follow once the network holds the loaded tiles.
pub fn build_timetable(
    data: &TimetableData,
    tile_coord: &dyn Fn(i64) -> Option<(i32, i32)>,
    ai_groups: &[String],
) -> Timetable {
    let tracks: Vec<Track> = data
        .tracks
        .iter()
        .map(|t| {
            let mut dist = 0.0;
            let entries = t
                .entries
                .iter()
                .filter(|e| e.values.len() >= 5)
                .map(|e| entry(&e.values, e.values[4], &mut dist, tile_coord))
                .collect();
            Track {
                entries,
                laenge: dist,
            }
        })
        .collect();
    let stn_links: Vec<StnLink> = data
        .stn_links
        .iter()
        .map(|l| {
            let mut dist = 0.0;
            let entries: Vec<TrackEntry> = l
                .entries
                .iter()
                .map(|e| entry(&e.values, e.values[3], &mut dist, tile_coord))
                .collect();
            let end = l.params[5] as i64;
            StnLink {
                busstop_end_trackentry: usize::try_from(end).ok().filter(|e| *e < entries.len()),
                entries,
                laenge: l.length as f32,
                visible: true,
            }
        })
        .collect();
    let trips: Vec<Trip> = data
        .trips
        .iter()
        .map(|t| build_trip(data, &tracks, &stn_links, t))
        .collect();
    let lines = data
        .lines
        .iter()
        .map(|l| Line {
            name: l.name.clone(),
            userallowed: l.user_allowed,
            priority: l.priority,
            tours: l
                .tours
                .iter()
                .map(|t| {
                    let mut tour = Tour::new(&t.number, &t.ai_group);
                    tour.aigroup_index = ai_groups
                        .iter()
                        .position(|g| g.eq_ignore_ascii_case(t.ai_group.trim()));
                    tour.valid_on = ValidOn::from_mask(t.extra.trim().parse().unwrap_or(1023));
                    for tt in &t.trips {
                        let trip = data.trips.iter().position(|x| x.is_named(&tt.trip));
                        match (trip, usize::try_from(tt.profile)) {
                            (Some(trip), Ok(profile)) => tour.entries.push(TourEntry {
                                trip,
                                profile,
                                start_time: tt.departure * 60.0,
                                end_time: 0.0,
                                smooth_trans: false,
                            }),
                            _ => tour.invalide = true,
                        }
                    }
                    tour
                })
                .collect(),
        })
        .collect();
    let mut tt = Timetable {
        tracks,
        trips,
        stn_links,
        lines,
    };
    tt.refresh_all_lines();
    tt
}
