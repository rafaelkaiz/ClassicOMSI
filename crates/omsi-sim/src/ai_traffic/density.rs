//! How much random traffic the map makes now, of which kinds, and the dice.

use super::*;

impl TrafficSim {
    pub fn prime_pull_out_room(&mut self, ty: &VehicleType, bus: bool) {
        let (front, rear, half_width) = extents(ty, if bus { 12.0 } else { 4.5 });
        self.pull_out_room(ty, front, rear, half_width);
    }

    /// How far behind something standing a vehicle of `ty` stops so that it can pull out
    /// round it later (`crate::ai_motion::pull_out_room` against a standing bus with the
    /// oncoming lane 3.3 m over; by vehicle file).
    pub fn pull_out_room(
        &mut self,
        ty: &VehicleType,
        front: f32,
        rear: f32,
        half_width: f32,
    ) -> f32 {
        if let Some(&r) = self.pull_out_rooms.get(&ty.def.path) {
            return r;
        }
        // (a bus 2.5 m wide that stands up to 0.35 m further over than the car: bus and car
        // are rarely both in the middle of the lane)
        let r = crate::ai_motion::pull_out_room(&ty.def, (front, rear, half_width), 1.6, 3.3);
        if omsi_cfg::flags::OMSI_DEBUG_TRAFFIC.is_set() {
            log::info!(
                "pull-out room of {}: {r:.2} m (front {front:.2}, half width {half_width:.2})",
                ty.def
                    .path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
            );
        }
        self.pull_out_rooms.insert(ty.def.path.clone(), r);
        r
    }

    pub fn rand(&mut self) -> u64 {
        let mut x = self.rng;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.rng = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    pub fn rand_f(&mut self) -> f64 {
        (self.rand() >> 11) as f64 / (1u64 << 53) as f64
    }

    /// How much traffic group `g` makes now: its curve of `extended_trafficdens.txt` for
    /// today where the file has one (#2206), else its `unsched_trafficdens.txt` factor times
    /// its curve for this day of the week (+1 Monday to Friday, +2 Saturday, +4 Sunday, 0
    /// every day).
    pub fn group_density(&self, g: usize) -> f32 {
        let Some(gr) = self.groups.get(g) else {
            return 0.0;
        };
        if let Some(d) = self.extended_density(g) {
            return d;
        }
        if !self.group_curves {
            // (beside a group the extended file gives a curve today, the others keep the
            // map's own curve)
            return if self.has_extended() {
                gr.factor * self.map_curve()
            } else {
                1.0
            };
        }
        let bit = match self.weekday {
            0..=4 => 1,
            5 => 2,
            _ => 4,
        };
        match gr
            .densities
            .iter()
            .find(|(mask, _)| *mask == 0 || mask & bit != 0)
        {
            Some((_, curve)) => gr.factor * omsi_map::global::curve_at(curve, self.hour()).max(0.0),
            None => 0.0,
        }
    }

    /// Group `g`'s density now from `extended_trafficdens.txt`: its scale times its curve for
    /// today (the day of the week, or a public holiday; in school holidays or not). None
    /// where the file gives the group no curve for today.
    pub fn extended_density(&self, g: usize) -> Option<f32> {
        let e = self.extended.get(g)?.as_ref()?;
        let day = omsi_map::extended_dens::day_number(self.weekday, self.holidays.0);
        e.density(day, self.holidays.1, self.hour())
    }

    pub(super) fn has_extended(&self) -> bool {
        self.extended.iter().any(Option::is_some)
    }

    /// The hour of the day (0 .. 24).
    fn hour(&self) -> f32 {
        (self.day_time.rem_euclid(86400.0) / 3600.0) as f32
    }

    /// The map's own street density curve (global.cfg) now.
    fn map_curve(&self) -> f32 {
        omsi_map::global::curve_at(&self.density_curve, self.hour()).clamp(0.0, 2.0)
    }

    /// How much random traffic a street lane brings (`Lane::density`) where its paths set
    /// densities per group: each group's density there (its `[rule] trafficdensity`, or what
    /// it inherits) times how much traffic the map makes of that group relative to its
    /// first group (the `unsched_trafficdens.txt` factors, never more than the lane's
    /// own), the largest over the groups. A lane open to some traffic stays a little above
    /// 0. Taking the rarest group's rule as it was, BRT Berlin's Kurfürstendamm bus lanes,
    /// open only to ambulances (3.0 at a factor of 0.0002), spawned queues of ambulances.
    /// None: the lane keeps the density its paths gave it (no rules per group, or the map
    /// has no `unsched_trafficdens.txt`).
    pub fn spawn_density(&self, lane: &crate::traffic::Lane) -> Option<f32> {
        if lane.kind != LaneKind::Street || lane.group_density.is_empty() || !self.group_curves {
            return None;
        }
        let reference = self.groups.first().map(|g| g.factor).filter(|f| *f > 0.0)?;
        let mut busiest: Option<f32> = None;
        for (g, group) in self.groups.iter().enumerate() {
            // (a group with no street vehicles brings nobody here)
            let on_streets = self
                .types
                .iter()
                .any(|t| t.3 == g && t.2 == LaneKind::Street);
            let Some(rules) = self
                .group_uvg
                .get(g)
                .copied()
                .flatten()
                .filter(|_| on_streets)
            else {
                continue;
            };
            let density_here = lane.pool_density(&self.uvg_defaults, rules);
            if density_here > 0.0 {
                let weighed = density_here * (group.factor / reference).clamp(0.0, 1.0);
                busiest = Some(busiest.map_or(weighed, |b| b.max(weighed)));
            }
        }
        Some(busiest.map_or(0.0, |d| d.max(SPAWN_DENSITY_FLOOR)))
    }

    /// `spawn_density` for the lanes `lanes` (those of a new tile, or all at the start).
    pub fn set_spawn_densities(&mut self, lanes: std::ops::Range<usize>) {
        for l in lanes {
            if let Some(d) = self
                .net
                .lanes
                .get(l)
                .and_then(|lane| self.spawn_density(lane))
            {
                self.net.lanes[l].density = d;
            }
        }
    }
}

/// The least `spawn_density` of a lane open to some random traffic.
pub const SPAWN_DENSITY_FLOOR: f32 = 0.05;
