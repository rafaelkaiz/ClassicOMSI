//! Right of way by reservations, as Omsi.exe decides it (docs/OMSI_TRAFFIC.md §1.6): a
//! vehicle reserves the junction paths of its way as far as it reaches, gives way to a
//! reservation on a path that crosses one of them unless the table of `right_of_way` lets
//! it go, and stops 2 m before the stretch where the paths cross. No arrival times, no
//! ring rule, nobody is let go out of a circle of waiting vehicles.

use glam::DVec2;

use super::deadlock::Hold;
use super::emergency::Rank;
use super::junctions::{ClaimBook, Junction, claim_reach};
use super::*;
use crate::traffic::{Crossing, Lane};

/// A vehicle that may not go stops this far before the stretch where the paths cross (m).
pub const STOP_BEFORE_CROSSING: f32 = 2.0;
/// A vehicle that has stood this long reserves nothing any more (s).
pub const NO_RESERVATION_AFTER: f32 = 100.0;

/// The junctions decide by reservations (`OMSI_TRAFFIC_RESERVATIONS`).
pub fn asked() -> bool {
    omsi_cfg::flags::OMSI_TRAFFIC_RESERVATIONS.is_set()
}

/// `crossing_min..crossing_max` of a path: from where the first path crossing it comes
/// near to where the last one leaves. None for a path nothing crosses.
pub fn crossing_stretch(crossings: &[Crossing]) -> Option<(f32, f32)> {
    crossings.iter().fold(None, |acc: Option<(f32, f32)>, c| {
        let (lo, hi) = (c.at - c.before, c.at + c.after);
        Some(acc.map_or((lo, hi), |a| (a.0.min(lo), a.1.max(hi))))
    })
}

/// Does another's reservation count for this vehicle? Only if the other is ahead of it and
/// it is not behind the other - or always where a path has `[crossingproblem]`. A place is
/// (position, heading in degrees clockwise from north).
pub fn reservation_counts(me: (DVec2, f32), other: (DVec2, f32), problem: bool) -> bool {
    if problem {
        return true;
    }
    let seen_from = |from: (DVec2, f32), p: DVec2| {
        let h = (from.1 as f64).to_radians();
        let d = p - from.0;
        (
            d.dot(DVec2::new(h.cos(), -h.sin())),
            d.dot(DVec2::new(h.sin(), h.cos())),
        )
    };
    let (_, other_z) = seen_from(me, other.0);
    let (my_x, my_z) = seen_from(other, me.0);
    other_z > 0.0 && my_z >= -my_x.abs()
}

/// Has a vehicle of rank `mine` on path `s` the right of way over path `p`, on which the
/// highest rank that reserved is `theirs`?
pub fn right_of_way(mine: Rank, theirs: Rank, s: &Lane, p: &Lane, left_hand: bool) -> bool {
    if mine == Rank::Siren || (mine == Rank::Urged && theirs != Rank::Siren) {
        return true;
    }
    if theirs == Rank::Normal && s.priority > p.priority {
        return true;
    }
    let across = if left_hand { 2 } else { 1 };
    let rail_before_road = p.kind == LaneKind::Rail && s.kind != LaneKind::Rail;
    s.turn == 0 && p.turn == across && !rail_before_road
}

impl TrafficSim {
    fn place_on(&self, lane: usize, s: f32) -> (DVec2, f32) {
        let (p, h) = self.net.lanes[lane].at(s);
        (p.truncate(), h)
    }

    /// `junction_stop` by Omsi.exe's rule: where car `i` has to stop (from its origin), or
    /// None when it may go; either way its reservations are made anew.
    pub fn reserve_way(
        &mut self,
        i: usize,
        jn: &Junction,
        way: &[(usize, f32)],
        book: &mut ClaimBook,
        walkers: &HashMap<usize, Vec<f32>>,
    ) -> Option<f32> {
        let old = std::mem::take(&mut self.cars[i].reserved);
        book.release(i, &old);
        self.cars[i].holds.clear();
        let car = &self.cars[i];
        let st = &car.state;
        let reach = claim_reach(st.speed);
        let my_rank = self.emergency.rank(car.id);
        let me = way
            .first()
            .map_or((DVec2::ZERO, 0.0), |w| self.place_on(w.0, -w.1));
        let mut stop: Option<f32> = None;
        let mut people: Option<f32> = None;
        let mut by: Option<u64> = None;
        let mut mine: Vec<usize> = Vec::new();
        for (k, &(l, dl)) in jn.lanes.iter().enumerate() {
            let current = jn.inside && k == 0;
            let (lo, hi) = crossing_stretch(&self.net.crossings[l]).unwrap_or((0.0, 0.0));
            let entry = (lo - STOP_BEFORE_CROSSING).max(0.0);
            let (front, rear) = (-dl + st.front, -dl - car.tail);
            let on_crossing = current && front > lo && rear < hi;
            let near = dl - st.front + entry < reach && (!current || rear <= hi);
            let mut pass = true;
            let mut taken = false;
            for c in self.net.crossings[l].iter().filter(|_| near) {
                let p = c.other;
                let problem =
                    self.net.lanes[l].crossing_problem || self.net.lanes[p].crossing_problem;
                let stretch = crossing_stretch(&self.net.crossings[p]).unwrap_or((0.0, 0.0));
                let mut counted: Option<u64> = None;
                let mut rank = Rank::Normal;
                for &j in book.lanes.get(&p).map(|r| r.as_slice()).unwrap_or(&[]) {
                    let o = &self.cars[j];
                    if j == i || o.gone {
                        continue;
                    }
                    let other = self.place_on(o.state.lane, o.state.s);
                    if !reservation_counts(me, other, problem) {
                        continue;
                    }
                    counted = counted.or(Some(o.id));
                    rank = rank.max(self.emergency.rank(o.id));
                    let (o_front, o_rear) = (o.state.s + o.state.front, o.state.s - o.tail);
                    if o.state.lane == p && o_front > stretch.0 && o_rear < stretch.1 {
                        taken = true;
                        by = by.or(Some(o.id));
                        break;
                    }
                }
                let lanes = &self.net.lanes;
                if counted.is_some()
                    && !right_of_way(my_rank, rank, &lanes[l], &lanes[p], self.net.left_hand)
                {
                    pass = false;
                    by = by.or(counted);
                }
            }
            self.people_crossing(l, dl, st, walkers, None, &mut people);
            if (!pass || taken) && !on_crossing {
                stop = Some(dl + entry);
                break;
            }
            if near {
                mine.push(l);
            }
        }
        let stop = match (stop, people) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        let car = &mut self.cars[i];
        car.yield_to = stop.and(by);
        if let Some(id) = car.yield_to {
            car.holds.push((id, Hold::Rule));
        }
        if car.stopped <= NO_RESERVATION_AFTER {
            book.claim(i, &mine);
            car.reserved = mine;
        }
        stop
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai_traffic::fixed_step::SIM_DT;
    use crate::ai_traffic::scenario_tests::{Fixture, add_car, side_road, street};
    use crate::ai_traffic::setup::RandomTypes;
    use glam::DVec3;

    fn crossing(at: f32, before: f32, after: f32) -> Crossing {
        Crossing {
            other: 1,
            at,
            other_at: 0.0,
            merge: false,
            before,
            after,
            other_before: 0.0,
            other_after: 0.0,
        }
    }

    #[test]
    fn the_stretch_spans_every_path_that_crosses() {
        assert_eq!(crossing_stretch(&[]), None);
        let c = [crossing(8.0, 2.0, 3.0), crossing(14.0, 1.0, 4.0)];
        assert_eq!(crossing_stretch(&c), Some((6.0, 18.0)));
    }

    #[test]
    fn only_a_reservation_of_someone_ahead_counts() {
        let me = (DVec2::new(0.0, 0.0), 0.0);
        let ahead_crossing = (DVec2::new(-6.0, 10.0), 90.0);
        assert!(reservation_counts(me, ahead_crossing, false));
        let behind_me = (DVec2::new(0.0, -10.0), 90.0);
        assert!(!reservation_counts(me, behind_me, false));
        assert!(reservation_counts(me, behind_me, true));
        let i_follow_it = (DVec2::new(0.0, 12.0), 0.0);
        assert!(!reservation_counts(me, i_follow_it, false));
    }

    fn lane(priority: f32, turn: i32, kind: LaneKind) -> Lane {
        let mut l = street(DVec3::ZERO, 0.0, 10.0);
        l.priority = priority;
        l.turn = turn;
        l.kind = kind;
        l
    }

    #[test]
    fn a_rule_or_going_straight_gives_the_right_of_way() {
        let road = |priority: f32, turn: i32| lane(priority, turn, LaneKind::Street);
        let (n, s, u) = (Rank::Normal, Rank::Siren, Rank::Urged);
        assert!(!right_of_way(n, n, &road(128.0, 0), &road(128.0, 0), false));
        assert!(right_of_way(n, n, &road(192.0, 0), &road(64.0, 0), false));
        assert!(!right_of_way(n, n, &road(64.0, 0), &road(192.0, 0), false));
        assert!(right_of_way(n, n, &road(128.0, 0), &road(128.0, 1), false));
        assert!(!right_of_way(n, n, &road(128.0, 1), &road(128.0, 0), false));
        assert!(!right_of_way(n, n, &road(128.0, 0), &road(128.0, 1), true));
        assert!(right_of_way(n, n, &road(128.0, 0), &road(128.0, 2), true));
        assert!(right_of_way(s, s, &road(64.0, 1), &road(192.0, 0), false));
        assert!(right_of_way(u, n, &road(64.0, 1), &road(192.0, 0), false));
        assert!(!right_of_way(u, s, &road(64.0, 1), &road(192.0, 0), false));
        assert!(!right_of_way(n, u, &road(192.0, 0), &road(64.0, 0), false));
        let rail = lane(128.0, 1, LaneKind::Rail);
        assert!(!right_of_way(n, n, &road(128.0, 0), &rail, false));
    }

    fn sim(f: &Fixture, mut net: Network) -> TrafficSim {
        net.build_grid();
        net.compute_reach();
        let random = RandomTypes {
            types: Vec::new(),
            groups: Vec::new(),
            group_curves: false,
            group_uvg: Vec::new(),
            uvg_defaults: Vec::new(),
        };
        let mut t = TrafficSim::assemble(
            &f.dir,
            net,
            random,
            Vec::new(),
            HashMap::new(),
            (Vec::new(), Vec::new()),
            Vec::new(),
            (1.0, 0),
            0,
        );
        t.reservations = true;
        t
    }

    fn car(t: &mut TrafficSim, f: &Fixture, lane: usize, s: f32, seed: u64, v: f32) -> u64 {
        let id = add_car(t, f, lane, s, seed, Some(v));
        let c = t.cars.iter_mut().find(|c| c.id == id).unwrap();
        c.fresh = 0.0;
        c.state.speed = v;
        id
    }

    /// When the main road's car (lanes 0, 1, 2) and the side road's (3, 4, 5) are in the
    /// junction and past it, and how near their middles came to each other.
    fn cross(net: Network, side_s: f32, main_s: f32) -> ([Option<f32>; 4], f64) {
        let f = Fixture::new();
        let mut t = sim(&f, net);
        let side = car(&mut t, &f, 3, side_s, 0x61, 0.0);
        let main = car(&mut t, &f, 0, main_s, 0x62, 12.0);
        let mut at = [None; 4];
        let mut nearest = f64::MAX;
        for k in 0..(40.0 / SIM_DT) as usize {
            t.tick(SIM_DT, None);
            let time = k as f32 * SIM_DT;
            let lane_of = |id: u64| t.cars.iter().find(|c| c.id == id).map(|c| c.state.lane);
            let marks = [(main, 1, 0usize), (main, 2, 1), (side, 4, 2), (side, 5, 3)];
            for (id, lane, slot) in marks {
                if at[slot].is_none() && lane_of(id).is_none_or(|l| l == lane) {
                    at[slot] = Some(time);
                }
            }
            let place = |id: u64| {
                t.cars
                    .iter()
                    .find(|c| c.id == id)
                    .map(|c| c.vehicle.position)
            };
            if let (Some(a), Some(b)) = (place(main), place(side)) {
                nearest = nearest.min((a - b).length());
            }
        }
        (at, nearest)
    }

    #[test]
    fn the_priority_road_goes_before_a_car_waiting_at_the_side_road() {
        let ([_, main_out, side_in, side_out], nearest) = cross(side_road(), 85.0, 120.0);
        let (main_out, side_in) = (main_out.unwrap(), side_in.unwrap());
        assert!(
            side_in >= main_out - 1.0,
            "side in at {side_in}, main out at {main_out}"
        );
        assert!(side_out.is_some());
        assert!(nearest > 3.0, "they came within {nearest:.1} m");
    }

    #[test]
    fn between_equals_the_one_that_reserved_first_goes_first() {
        let mut net = side_road();
        net.lanes[1].priority = 128.0;
        net.lanes[4].priority = 128.0;
        let ([main_in, main_out, side_in, side_out], nearest) = cross(net, 95.0, 100.0);
        let (main_in, side_out) = (main_in.unwrap(), side_out.unwrap());
        assert!(
            side_in.unwrap() < main_in,
            "the side road's car stood at its line first"
        );
        assert!(main_out.is_some(), "the main road's car went on after it");
        assert!(side_out < 40.0);
        assert!(nearest > 3.0, "they came within {nearest:.1} m");
    }
}
