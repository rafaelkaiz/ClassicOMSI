//! The timetable in memory as the traffic reads it (§5.1): `TTimeTableMan` and its time
//! lookups.

use super::network::Network;
use super::path::PathId;

/// One day in seconds.
pub const DAY: f64 = 86400.0;

/// A path that is not in the network (its tile is not loaded).
pub const NO_PATH: PathId = PathId {
    tile: u32::MAX,
    path: 0,
};

/// `IDCode` and `PathIndexOnObject` of a `TTTTrackEntry`: the path as the files name it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PathKey {
    pub coord: (i32, i32),
    pub parent_id: i64,
    pub parent_path: u32,
}

/// `TTTTrackEntry`: a path of a track or station link and where it begins (m from the start).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrackEntry {
    /// As saved; `None` for an entry made by hand.
    pub key: Option<PathKey>,
    /// `PathIndex`: resolved, `NO_PATH` while its tile is not loaded.
    pub path: PathId,
    pub dist: f32,
}

impl TrackEntry {
    pub fn at(path: PathId, dist: f32) -> TrackEntry {
        TrackEntry {
            key: None,
            path,
            dist,
        }
    }
}

/// `TTTTrack`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Track {
    pub entries: Vec<TrackEntry>,
    pub laenge: f32,
}

/// `TTTStnLink`: the paths from one stop to the next.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct StnLink {
    pub entries: Vec<TrackEntry>,
    pub laenge: f32,
    pub busstop_end_trackentry: Option<usize>,
    pub visible: bool,
}

/// `TTTStopTime`: seconds from the trip's start; `stopping` is §5.6's mode.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct StopTime {
    pub arr_time: f32,
    pub dep_time: f32,
    pub stopping: u8,
}

/// `TTTProfile`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Profile {
    pub time_all: f32,
    pub stop_times: Vec<StopTime>,
}

/// `TTTBusstop`: a stop of a trip.
#[derive(Debug, Clone, PartialEq)]
pub struct Busstop {
    /// `IDCode_real`: the station object.
    pub id_code: u32,
    /// `index`: the station in the station list, −1 when unknown.
    pub station: i32,
    pub path: Option<PathId>,
    /// `dist`: metres from the trip's start (the profile's times go by it).
    pub dist: f32,
    /// The entry of the track (or of the station link that ends here) the stop lies on.
    pub trackentry: usize,
    /// The stop's lateral place on its path.
    pub x_path: f32,
    /// The stop's name as the trip has it (the name of a destination, 0x61d2bd).
    pub name: String,
    /// `Preset_Aussteiger` (+0x20) as the trip's file gives it; None: the station's.
    pub aussteiger: Option<f32>,
}

/// `TTTTrip`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Trip {
    pub target: String,
    pub linie: String,
    pub trainrev: bool,
    pub profiles: Vec<Profile>,
    pub busstops: Vec<Busstop>,
    /// `Trackindex`; `None` when the trip runs on station links.
    pub track: Option<usize>,
    /// `StnLinkList`: per stop, the station links leaving it.
    pub stn_links: Vec<Vec<usize>>,
}

/// `TTTTourEntry`: times in seconds of the start day.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct TourEntry {
    pub trip: usize,
    pub profile: usize,
    pub start_time: f32,
    pub end_time: f32,
    pub smooth_trans: bool,
}

/// `TTTTourValid`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ValidOn {
    /// Monday to Sunday.
    pub days: [bool; 7],
    pub hol: bool,
    pub hols: bool,
    pub no_hols: bool,
}

impl ValidOn {
    pub fn always() -> ValidOn {
        ValidOn {
            days: [true; 7],
            hol: true,
            hols: true,
            no_hols: true,
        }
    }

    /// From the number of `[newtour]`: bits 0..6 Monday to Sunday, 7 holidays, 8 school
    /// days, 9 school holidays.
    pub fn from_mask(m: i32) -> ValidOn {
        ValidOn {
            days: std::array::from_fn(|d| m & (1 << d) != 0),
            hol: m & (1 << 7) != 0,
            no_hols: m & (1 << 8) != 0,
            hols: m & (1 << 9) != 0,
        }
    }
}

/// `TTTTour`.
#[derive(Debug, Clone, PartialEq)]
pub struct Tour {
    pub name: String,
    pub aigroup: String,
    /// `aigroupindex`: the group of the AI list, `None` when it has none.
    pub aigroup_index: Option<usize>,
    pub vehicle_nr_reservation: Option<String>,
    pub has_normal_veh: bool,
    /// `TagErledigt`: the latest start day a vehicle was on the tour (§5.2).
    pub tag_erledigt: i32,
    pub valid_on: ValidOn,
    pub invalide: bool,
    pub entries: Vec<TourEntry>,
}

impl Tour {
    pub fn new(name: &str, aigroup: &str) -> Tour {
        Tour {
            name: name.to_string(),
            aigroup: aigroup.to_string(),
            aigroup_index: None,
            vehicle_nr_reservation: None,
            has_normal_veh: false,
            tag_erledigt: i32::MIN,
            valid_on: ValidOn::always(),
            invalide: false,
            entries: Vec::new(),
        }
    }
}

/// `TTTLine`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Line {
    pub name: String,
    pub userallowed: bool,
    pub priority: i32,
    pub tours: Vec<Tour>,
}

/// The day the clock is on (§5.2): the date as a day number, its weekday (0 Monday), and the
/// calendar's flags for it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Today {
    pub date: i32,
    pub weekday: u8,
    pub holiday: bool,
    pub school_holidays: bool,
    /// Seconds since midnight.
    pub time: f64,
}

/// Where a station link trip is at some time (`GetStnLinkEntryAtTime`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LinkPlace {
    pub next_busstop: usize,
    pub stnlink: Option<usize>,
    pub entry: usize,
}

/// `TTimeTableMan`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Timetable {
    pub tracks: Vec<Track>,
    pub trips: Vec<Trip>,
    pub stn_links: Vec<StnLink>,
    pub lines: Vec<Line>,
}

/// The entry before the first whose `dist` exceeds `d`.
fn entry_at_dist(entries: &[TrackEntry], d: f32) -> Option<usize> {
    entries
        .iter()
        .position(|e| e.dist > d)
        .map(|i| i.saturating_sub(1))
}

impl Timetable {
    /// `RefreshAllTracks` (0x735278) and `RefreshAllStnLinks` (0x73d99c): the saved paths
    /// looked up in the network again, after tiles were loaded or unloaded.
    pub fn resolve(&mut self, net: &Network) {
        let find = |e: &mut TrackEntry| {
            if let Some(k) = e.key {
                e.path = net
                    .tile_at(k.coord)
                    .and_then(|t| net.find_path(t, k.parent_id, k.parent_path))
                    .unwrap_or(NO_PATH);
            }
        };
        self.tracks
            .iter_mut()
            .flat_map(|t| &mut t.entries)
            .for_each(find);
        self.stn_links
            .iter_mut()
            .flat_map(|t| &mut t.entries)
            .for_each(find);
        for trip in &mut self.trips {
            for (i, stop) in trip.busstops.iter_mut().enumerate() {
                let entries = match trip.track {
                    Some(t) => self.tracks.get(t).map(|t| &t.entries),
                    None => trip
                        .stn_links
                        .get(i.saturating_sub(1))
                        .and_then(|l| l.first())
                        .and_then(|l| self.stn_links.get(*l))
                        .map(|l| &l.entries),
                };
                if let Some(e) = entries.and_then(|e| e.get(stop.trackentry)) {
                    stop.path = (e.path != NO_PATH).then_some(e.path);
                }
            }
        }
    }

    pub fn tour(&self, line: usize, tour: usize) -> Option<&Tour> {
        self.lines.get(line)?.tours.get(tour)
    }

    pub fn tour_mut(&mut self, line: usize, tour: usize) -> Option<&mut Tour> {
        self.lines.get_mut(line)?.tours.get_mut(tour)
    }

    pub fn entry(&self, line: usize, tour: usize, entry: usize) -> Option<&TourEntry> {
        self.tour(line, tour)?.entries.get(entry)
    }

    fn trip_of(&self, line: usize, tour: usize, entry: usize) -> Option<(&TourEntry, &Trip)> {
        let e = self.entry(line, tour, entry)?;
        Some((e, self.trips.get(e.trip)?))
    }

    /// The paths of a track or station link as the driving code follows them.
    pub fn paths(&self, track: Option<usize>, stnlink: Option<usize>) -> Vec<PathId> {
        let entries = match (track, stnlink) {
            (Some(t), _) => self.tracks.get(t).map(|t| &t.entries),
            (None, Some(l)) => self.stn_links.get(l).map(|l| &l.entries),
            (None, None) => None,
        };
        entries.map_or(Vec::new(), |e| e.iter().map(|e| e.path).collect())
    }

    /// §5.1 `HaveSmoothTrans` (0x73686c): the next trip starts where this one ends. Two
    /// tracks are compared by the `IDCode` and `PathIndexOnObject` their files name
    /// (0x7369ba..0x736aa4), whether their tiles are loaded or not.
    pub fn have_smooth_trans(&self, prev: usize, next: usize) -> bool {
        let (Some(a), Some(b)) = (self.trips.get(prev), self.trips.get(next)) else {
            return false;
        };
        match (a.track, b.track) {
            (Some(ta), Some(tb)) => {
                let last = self.tracks.get(ta).and_then(|t| t.entries.last());
                let first = self.tracks.get(tb).and_then(|t| t.entries.first());
                match (last, first) {
                    (Some(l), Some(f)) => match (l.key, f.key) {
                        (Some(k), Some(j)) => {
                            k.parent_id == j.parent_id && k.parent_path == j.parent_path
                        }
                        (None, None) => l.path == f.path,
                        _ => false,
                    },
                    _ => false,
                }
            }
            (None, None) => {
                matches!((a.busstops.last(), b.busstops.first()), (Some(l), Some(f)) if l.id_code == f.id_code)
            }
            _ => false,
        }
    }

    /// §5.1 `RefreshAllLines` (0x736d8c): `EndTime` and `SmoothTrans` of every tour entry.
    /// The last entry of a tour never has a smooth transition (0x73799b).
    pub fn refresh_all_lines(&mut self) {
        for l in 0..self.lines.len() {
            for t in 0..self.lines[l].tours.len() {
                let n = self.lines[l].tours[t].entries.len();
                for e in 0..n {
                    let entry = self.lines[l].tours[t].entries[e];
                    let next = self.lines[l].tours[t].entries[(e + 1) % n];
                    let last = e + 1 == n;
                    let time_all = self
                        .trips
                        .get(entry.trip)
                        .and_then(|t| t.profiles.get(entry.profile))
                        .map_or(0.0, |p| p.time_all);
                    let smooth = !last && self.have_smooth_trans(entry.trip, next.trip);
                    let entry = &mut self.lines[l].tours[t].entries[e];
                    entry.end_time = entry.start_time + time_all;
                    entry.smooth_trans = smooth;
                }
            }
        }
    }

    /// §5.1 `GetTourEntryAtTime` (0x73a804): the last entry whose `StartTime` ≤ `now`.
    pub fn tour_entry_at(&self, line: usize, tour: usize, now: f64) -> Option<usize> {
        self.tour(line, tour)?
            .entries
            .iter()
            .rposition(|e| e.start_time as f64 <= now)
    }

    /// §5.1 `GetTrackEntryAtTime` (0x73b038): the whole track at one even speed. Past the
    /// end: the last entry with a smooth transition, one beyond the last without.
    pub fn track_entry_at(
        &self,
        line: usize,
        tour: usize,
        entry: usize,
        now: f64,
    ) -> Option<usize> {
        let (e, trip) = self.trip_of(line, tour, entry)?;
        let track = self.tracks.get(trip.track?)?;
        let time_all = trip.profiles.get(e.profile)?.time_all;
        let d = track.laenge / time_all * (now - e.start_time as f64) as f32;
        Some(
            entry_at_dist(&track.entries, d).unwrap_or(if e.smooth_trans {
                track.entries.len().saturating_sub(1)
            } else {
                track.entries.len()
            }),
        )
    }

    /// §5.1 `GetNextBusstopFromTime` (0x73a8d8): the first stop whose `dep_time` + 1 s is
    /// later than the time into the trip.
    pub fn next_busstop_from_time(
        &self,
        line: usize,
        tour: usize,
        entry: usize,
        now: f64,
    ) -> Option<usize> {
        let (e, trip) = self.trip_of(line, tour, entry)?;
        let times = &trip.profiles.get(e.profile)?.stop_times;
        let t = now - e.start_time as f64;
        Some(
            times
                .iter()
                .position(|s| s.dep_time as f64 + 1.0 > t)
                .unwrap_or(if e.smooth_trans {
                    times.len().saturating_sub(1)
                } else {
                    times.len()
                }),
        )
    }

    /// §5.1 `GetStnLinkEntryAtTime` (0x73ab6c): the next stop, the link leaving the stop
    /// before it and the entry on it, the link run at one even speed.
    pub fn stn_link_entry_at(
        &self,
        line: usize,
        tour: usize,
        entry: usize,
        now: f64,
    ) -> Option<LinkPlace> {
        let (e, trip) = self.trip_of(line, tour, entry)?;
        let times = &trip.profiles.get(e.profile)?.stop_times;
        let next = self.next_busstop_from_time(line, tour, entry, now)?;
        let none = LinkPlace {
            next_busstop: next,
            stnlink: None,
            entry: 0,
        };
        if next >= trip.busstops.len() {
            return Some(none);
        }
        let prev = next.saturating_sub(1);
        let Some(&li) = trip.stn_links.get(prev).and_then(|l| l.first()) else {
            return Some(none);
        };
        let Some(link) = self.stn_links.get(li) else {
            return Some(none);
        };
        let place = |entry| LinkPlace {
            next_busstop: next,
            stnlink: Some(li),
            entry,
        };
        if next == 0 {
            return Some(place(0));
        }
        let (dep, arr) = (times.get(prev)?.dep_time, times.get(next)?.arr_time);
        let t = (now - e.start_time as f64) as f32;
        let end = link
            .busstop_end_trackentry
            .unwrap_or(link.entries.len().saturating_sub(1));
        if arr <= dep || t >= arr {
            return Some(place(end));
        }
        let d = link.laenge / (arr - dep) * (t - dep);
        Some(place(entry_at_dist(&link.entries, d).unwrap_or(end)))
    }

    /// §5.1 `GetBusstopTime` (0x73b578): seconds of the start day. The departure of the last
    /// stop of an entry with a smooth transition is the next entry's `StartTime`.
    pub fn busstop_time(
        &self,
        line: usize,
        tour: usize,
        entry: usize,
        busstop: usize,
        departure: bool,
    ) -> Option<f32> {
        let (e, trip) = self.trip_of(line, tour, entry)?;
        let s = trip.profiles.get(e.profile)?.stop_times.get(busstop)?;
        if departure && e.smooth_trans && busstop + 1 == trip.busstops.len() {
            if let Some(next) = self.entry(line, tour, entry + 1) {
                return Some(next.start_time);
            }
        }
        Some(e.start_time + if departure { s.dep_time } else { s.arr_time })
    }

    /// §5.2 `CheckTourActualValid` (0x73bd04) without `raum`: the answer (0 runs today, 1
    /// began yesterday, 4 not running; +2 when the start day is not one of its days) and the
    /// start day.
    pub fn check_tour_time(&self, line: usize, tour: usize, today: &Today) -> (u8, i32) {
        self.check_tour_time_from(line, tour, today, 0.0)
    }

    /// The same with the function's third argument (0x73bde5): the tour counts from `lead`
    /// seconds before the `StartTime` of its first entry. The stops pass 900 s (§6.5).
    pub fn check_tour_time_from(
        &self,
        line: usize,
        tour: usize,
        today: &Today,
        lead: f32,
    ) -> (u8, i32) {
        let Some(t) = self.tour(line, tour) else {
            return (4, today.date);
        };
        let (Some(first), Some(last)) = (t.entries.first(), t.entries.last()) else {
            return (4, today.date);
        };
        let within =
            |time: f64| time >= (first.start_time - lead) as f64 && time <= last.end_time as f64;
        let mut answer: u8 = if within(today.time) {
            0
        } else if within(today.time + DAY) {
            1
        } else {
            4
        };
        let start_day = today.date - answer as i32;
        let weekday = (today.weekday as i32 - answer as i32).rem_euclid(7) as usize;
        let v = &t.valid_on;
        let day_ok = if today.holiday {
            v.hol
        } else {
            v.days[weekday]
        };
        let school_ok = if today.school_holidays {
            v.hols
        } else {
            v.no_hols
        };
        if !day_ok || !school_ok {
            answer += 2;
        }
        (answer, start_day)
    }

    /// §5.2 `CheckTourActualValid` with `raum`: 5 unless the path where the vehicle would be
    /// now is on a tile that is loaded (and not being loaded).
    pub fn check_tour_actual_valid(
        &self,
        line: usize,
        tour: usize,
        today: &Today,
        net: &Network,
    ) -> (u8, i32) {
        let (answer, start_day) = self.check_tour_time(line, tour, today);
        if answer >= 2 {
            return (answer, start_day);
        }
        let now = today.time + answer as f64 * DAY;
        match self.place_at(line, tour, now) {
            Some(path) if net.tile_loaded(path.tile) => (answer, start_day),
            _ => (5, start_day),
        }
    }

    /// The path of the track entry (or of the entry of a visible station link) the tour's
    /// vehicle is on at `now` by the timetable.
    pub fn place_at(&self, line: usize, tour: usize, now: f64) -> Option<PathId> {
        let entry = self.tour_entry_at(line, tour, now)?;
        let (_, trip) = self.trip_of(line, tour, entry)?;
        match trip.track {
            Some(t) => {
                let i = self.track_entry_at(line, tour, entry, now)?;
                Some(self.tracks.get(t)?.entries.get(i)?.path)
            }
            None => {
                let p = self.stn_link_entry_at(line, tour, entry, now)?;
                let link = self.stn_links.get(p.stnlink?)?;
                link.visible.then_some(())?;
                Some(link.entries.get(p.entry)?.path)
            }
        }
    }
}

/// §5.4: the tiles are loaded on a square of `R` tiles round the centre tile, `R` =
/// max(2, the current number of neighbour tiles) (0x77bb38), and unloaded beyond `R + 1`.
pub fn loaded_radius(neighbour_tiles: i32) -> i32 {
    neighbour_tiles.max(2)
}

/// §5.4: whether a tile at this offset from the centre tile is to be loaded.
pub fn tile_wanted(offset: (i32, i32), neighbour_tiles: i32) -> bool {
    let r = loaded_radius(neighbour_tiles);
    offset.0.abs() <= r && offset.1.abs() <= r
}

/// §5.4 `CheckKachelUnloading` (0x77d1d4): whether a loaded tile at this offset is unloaded.
pub fn tile_unwanted(offset: (i32, i32), neighbour_tiles: i32) -> bool {
    let r = loaded_radius(neighbour_tiles) + 1;
    offset.0.abs() > r || offset.1.abs() > r
}
