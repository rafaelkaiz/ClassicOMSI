//! Emergency vehicles on an active drive, as in Omsi.exe.
//!
//! A vehicle is on an active drive while its script sets `TrafficPriority` above a half
//! (0x7d5591) and it is no timetable vehicle. Nobody pulls over for it and no junction is
//! kept for it. The vehicle ahead of it within `URGE_REACH` drives on as if it had priority
//! itself, and so does the one ahead of that within `URGE_ON`, and so on along the queue,
//! until `URGE_HOLD` after the last look (0x719b84, 0x71a291, 0x7d55c2). Both kinds cross
//! red lights (0x717a85) and have no speed limit but the bends' (0x712010); at a junction
//! those without priority wait for them, and they wait only for who is in their way there
//! (0x718182..0x718260).

use super::*;

/// An emergency vehicle urges on the vehicle ahead of it within this gap (m).
pub const URGE_REACH: f32 = 50.0;
/// A vehicle urged on urges on the one ahead of it within this gap (m).
pub const URGE_ON: f32 = 30.0;
/// A vehicle stays urged on for this long (s).
pub const URGE_HOLD: f32 = 2.0;
/// `TrafficPriorityWarningNeeded` is set for a vehicle this close ahead (m).
pub const WARN_GAP: f32 = 50.0;

/// Is car `c` an emergency vehicle on an active drive (see the module)?
pub fn active(c: &AiCar) -> bool {
    !c.is_bus() && c.vehicle.var("TrafficPriority").is_some_and(|v| v > 0.5)
}

/// Who goes first at a junction whatever the paths say.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Rank {
    Normal,
    Urged,
    Siren,
}

#[derive(Debug, Default)]
pub struct Emergency {
    /// This step's AI emergency vehicles (ids, sorted).
    sirens: Vec<u64>,
    /// The vehicles urged on, and until when.
    urged: HashMap<u64, f32>,
    /// The emergency vehicles that cross against a stop aspect this step (ids).
    ran_red: Vec<u64>,
}

impl Emergency {
    pub fn rank(&self, id: u64) -> Rank {
        if self.sirens.binary_search(&id).is_ok() {
            Rank::Siren
        } else if self.urged.contains_key(&id) {
            Rank::Urged
        } else {
            Rank::Normal
        }
    }
}

impl TrafficSim {
    /// This step's emergency vehicles and the vehicles they urge on, from where everybody
    /// stands as the step begins.
    pub fn emergency_begin_step(&mut self, ts: &TickScene) {
        let mut em = std::mem::take(&mut self.emergency);
        em.ran_red.clear();
        em.sirens.clear();
        em.sirens
            .extend(self.cars.iter().filter(|c| active(c)).map(|c| c.id));
        em.sirens.sort_unstable();
        let now = self.time;
        em.urged.retain(|_, until| *until > now);
        let mut next: Vec<u64> = em
            .sirens
            .iter()
            .filter_map(|id| self.vehicle_ahead(*id, URGE_REACH))
            .chain(self.ahead_of_players(ts))
            .collect();
        let mut seen: Vec<u64> = Vec::new();
        while let Some(id) = next.pop() {
            if seen.contains(&id) || em.rank(id) == Rank::Siren {
                continue;
            }
            seen.push(id);
            em.urged.insert(id, now + URGE_HOLD);
            next.extend(self.vehicle_ahead(id, URGE_ON));
        }
        self.emergency = em;
    }

    fn vehicle_ahead(&self, id: u64, reach: f32) -> Option<u64> {
        let car = &self.cars[*self.index_of.get(&id)?];
        car.lead_info.filter(|l| l.1 < reach).map(|l| l.0)
    }

    /// The cars right ahead of the player's and the LAN players' emergency vehicles.
    fn ahead_of_players(&self, ts: &TickScene) -> Vec<u64> {
        let own = ts
            .player
            .as_ref()
            .filter(|_| self.player_priority)
            .map(|p| (p, self.player_blinker, ts.player_standing));
        let others = ts
            .others
            .iter()
            .filter(|(id, _)| *id < 0xFFF0_0000 && self.other_priority.contains(id))
            .map(|(id, b)| {
                let blinker = self.other_blinkers.get(id).copied().unwrap_or(0);
                (
                    b,
                    blinker,
                    self.others_still.get(id).copied().unwrap_or(0.0),
                )
            });
        own.into_iter()
            .chain(others)
            .filter_map(|(b, blinker, still)| way_user_on(&self.net, b, blinker, still, true))
            .filter_map(|u| self.car_ahead_of(&u, &ts.by_lane))
            .collect()
    }

    fn car_ahead_of(&self, u: &WayUser, by_lane: &ByLane) -> Option<u64> {
        let mut best: Option<(f32, u64)> = None;
        for &(l, d) in &u.lanes {
            for &(j, s, _, out) in by_lane.get(&l).map(|v| v.as_slice()).unwrap_or(&[]) {
                let c = &self.cars[j];
                let gap = d + s - c.state.rear - u.half_len;
                if out || d + s <= 0.0 || gap >= URGE_REACH {
                    continue;
                }
                if best.is_none_or(|b| (gap, c.id) < b) {
                    best = Some((gap, c.id));
                }
            }
        }
        best.map(|b| b.1)
    }

    /// The light ahead of car `i` (`light`, where it would stop for it): None for an
    /// emergency vehicle and for one urged on, which cross against it.
    pub fn emergency_light(&mut self, i: usize, light: Option<f32>) -> Option<f32> {
        light?;
        let id = self.cars[i].id;
        match self.emergency.rank(id) {
            Rank::Normal => return light,
            Rank::Urged => {}
            Rank::Siren => self.emergency.ran_red.push(id),
        }
        None
    }

    pub fn emergency_speed(&mut self, i: usize) {
        let rank = self.emergency.rank(self.cars[i].id);
        let st = &mut self.cars[i].state;
        st.priority_drive = rank == Rank::Siren;
        st.over_limit = rank != Rank::Normal;
    }

    /// `TrafficPriorityWarningNeeded` for car `i`: an emergency vehicle that crosses against
    /// a red light now, or has a vehicle in its way within `WARN_GAP`.
    pub fn priority_warning(&self, i: usize, lead: Option<Lead>) -> bool {
        let id = self.cars[i].id;
        self.emergency.rank(id) == Rank::Siren
            && (self.emergency.ran_red.contains(&id) || lead.is_some_and(|l| l.gap < WARN_GAP))
    }
}
