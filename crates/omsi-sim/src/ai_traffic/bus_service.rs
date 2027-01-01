//! What a car that is a timetable bus carries besides: the stop it serves for the people of
//! the game, and the sheet its scripts read. How it drives and stands at its stops is
//! `omsi_traffic::bus`.

/// Script callbacks describe the whole trip, including stations on unloaded tiles.
pub struct AiTimetable {
    pub line: String,
    pub terminus: String,
    pub stops: Vec<(i64, String, f32, f32)>,
}

impl AiTimetable {
    pub fn install(&self, host: &mut crate::VehicleHost) {
        host.schedule_active = 1.0;
        host.tt_line = self.line.clone();
        host.tt_stops = self.stops.iter().map(|s| (s.1.clone(), s.2, s.3)).collect();
        host.tt_stop_ids = self.stops.iter().map(|s| s.0).collect();
        host.tt_terminus_index = host
            .hof
            .as_ref()
            .and_then(|hof| {
                hof.termini
                    .iter()
                    .position(|t| t.texture_id == self.terminus)
            })
            .map_or(-1, |i| i as i32);
        host.tt_busstop_index = 0;
        host.tt_delay = 0.0;
    }
}

#[derive(Debug, Clone, Default)]
pub struct BusService {
    /// The terminus of its trip, the name the waiting people read off it (Omsi.exe's bus
    /// +0x7bc) to see whether it goes their way.
    pub terminus: String,
    /// The stop it makes for or stands at (its map object), and the side its platform lies
    /// on: 0 = right, 1 = the other, 2 = both.
    pub stop: Option<(i64, f32)>,
    /// It stands at that stop with its doors open (`AI_Scheduled_AtStation`).
    pub at_station: bool,
    /// Seconds the people of the game at its doors still hold it there.
    pub boarding: f32,
}

impl BusService {
    /// The side's doors it opens now (`AI_Scheduled_AtStation_Side`); 0 away from a stop.
    pub fn at_station_side(&self) -> f32 {
        match self.stop {
            Some((_, side)) if self.at_station => side,
            _ => 0.0,
        }
    }

    /// Somebody is at the doors for `secs` more; somebody coming from stop `stop` counts only
    /// while the bus serves that stop (Omsi.exe 0x7d9f1d).
    pub fn hold(&mut self, stop: Option<i64>, secs: f32) {
        let here = stop.is_none_or(|s| self.stop.is_some_and(|(id, _)| id == s));
        if self.at_station && here {
            self.boarding = self.boarding.max(secs);
        }
    }
}
