//! What the game logs about the network and the running traffic.

use super::*;

impl Game {
    /// The road paths that end without a following path although another path's end lies
    /// within 3 m: how many, how many of them only differ in height, and the first few
    /// (tile, path, parent, distance on the ground, difference in height).
    pub fn loose_ends(&self) -> String {
        let mut ends: Vec<(PathId, DVec3)> = Vec::new();
        for id in self.net.path_ids() {
            let s = self.net.path(id).unwrap();
            if s.typ == TYP_ROAD {
                ends.push((id, s.point_at(0.0, s.offset_x)));
                ends.push((id, s.point_at(s.length, s.offset_x)));
            }
        }
        let (mut loose, mut by_height) = (0, 0);
        let mut first = Vec::new();
        for id in self.net.path_ids() {
            let s = self.net.path(id).unwrap();
            if s.typ != TYP_ROAD {
                continue;
            }
            for (links, z) in [(&s.next, s.length), (&s.previous, 0.0)] {
                if !links.is_empty() {
                    continue;
                }
                let at = s.point_at(z, s.offset_x);
                let near = ends
                    .iter()
                    .filter(|e| e.0 != id)
                    .map(|e| ((e.1 - at).truncate().length(), e.1.z - at.z, e.0, e.1 - at))
                    .filter(|e| e.0 < 3.0)
                    .min_by(|a, b| a.0.total_cmp(&b.0));
                if let Some((d, dz, other, off)) = near {
                    loose += 1;
                    by_height += (d <= 0.2) as usize;
                    if first.len() < 12 {
                        first.push(format!(
                            "tile {} path {} of {} ({}) at {:.0}: {:.2} m (east {:.2} north {:.2}), {:+.2} m up to path {} of {} [start {:.2} grads {:.2} {:.2} rise {:?} cant {:.2} {:.2}]",
                            id.tile,
                            id.path,
                            s.parent_id,
                            if s.crossings.is_empty() { "plain" } else { "crossing" },
                            z,
                            d,
                            off.x,
                            off.y,
                            dz,
                            other.path,
                            self.net.path(other).map_or(0, |o| o.parent_id),
                            s.curve.start.z,
                            s.curve.grad_start,
                            s.curve.grad_end,
                            s.curve.delta_h,
                            s.curve.cant_start,
                            s.curve.cant_end
                        ));
                    }
                }
            }
        }
        format!(
            "{loose} loose ends near another path, {by_height} within 0.2 m on the ground: {}",
            first.join("; ")
        )
    }

    /// Figures of the random vehicles for the log: how many there are against what the
    /// near paths ask for, how far they are from the middle of their paths, their speed
    /// against what their path lets them plan, those standing over a minute with what
    /// holds them, the lit paths that changed since the last call, and why vehicles went
    /// (in the order of `Lost`).
    pub fn measure(&mut self, mue: f32, now: f64) -> String {
        let t = &self.traffic;
        let mut wanted = 0.0;
        for id in self.net.path_ids() {
            if t.near.is_near(id.tile) {
                for g in 0..t.dens.groups.len() {
                    wanted += t.dens.dens_now(id, g);
                }
            }
        }
        let a_max = kurven_a_max_driving(mue);
        let (mut n, mut in03, mut in1, mut fast, mut junction) = (0, 0, 0, 0, 0);
        let (mut worst_x, mut worst_v) = (0.0f32, 0.0f32);
        let mut held = Vec::new();
        let mut held_n = 0;
        let mut astray = Vec::new();
        let mut no_pull = 0;
        let (mut edge, mut changing, mut lost_way) = (0, 0, 0);
        for v in t.vehicles.iter().filter(|v| v.lost.is_none()) {
            let Some(seg) = self.net.path(v.info.path) else {
                continue;
            };
            n += 1;
            let off = (v.info.path_pos.x - seg.offset_x).abs();
            in03 += (off <= 0.3) as usize;
            in1 += (off <= 1.0) as usize;
            worst_x = worst_x.max(off);
            if off > 1.0 {
                let since = now - v.info.spurwechsel_time;
                if (v.info.path_pos.x - v.soll.x).abs() <= 1.0 {
                    edge += 1;
                } else if since < 20.0 {
                    changing += 1;
                } else {
                    lost_way += 1;
                }
                astray.push(format!(
                    "id {} {:.1} m aim {:.1} curve {:.1} lane change {} sorting {} tile {} path {} z {:.0}/{:.0} wide {:.1} crossing {} {:.0} km/h rev {} dir {} offset {:.1} prev {:?} waited {:.0} changed lane {:.0} s ago",
                    v.info.id.0,
                    v.info.path_pos.x - seg.offset_x,
                    v.soll.x - seg.offset_x,
                    v.soll.curve_x_offset,
                    v.info.spurwechsel,
                    v.info.einordnen,
                    v.info.path.tile,
                    v.info.path.path,
                    v.info.path_pos.z,
                    seg.length,
                    seg.width,
                    !seg.crossings.is_empty(),
                    v.tacho,
                    v.info.reverse,
                    seg.reverse,
                    seg.offset_x,
                    seg.previous.iter().map(|l| (l.path.tile, l.path.path, l.rev)).collect::<Vec<_>>(),
                    v.waittime,
                    since
                ));
            }
            no_pull += (v.pedals.throttle > 0.5
                && v.info.veloc == 0.0
                && v.forces.is_some_and(|f| !(f.net(0.0) > 0.0))) as usize;
            junction += (!seg.crossings.is_empty()) as usize;
            let may = planned(max_speed(seg, self.net.maxspeed, a_max, false), 1.0);
            let ratio = v.tacho / may.max(1.0);
            fast += (ratio > 1.0) as usize;
            worst_v = worst_v.max(ratio);
            held_n += (v.waittime > 60.0) as usize;
            if v.waittime > 15.0 {
                held.push(format!(
                    "{}s id {} {:?} rev {} box {:.1}..{:.1} x {:.1} tile {} path {} z {:.0}/{:.0} free {:.1} koll {} by {} {} closed {} look {:.0} dir {} wide {:.1} prio {} next {:?} prev {:?} blink {}",
                    v.waittime as u32,
                    v.info.id.0,
                    v.mode,
                    v.info.reverse,
                    v.params.z_b,
                    v.params.z_f,
                    v.info.path_pos.x - seg.offset_x,
                    v.info.path.tile,
                    v.info.path.path,
                    v.info.path_pos.z,
                    seg.length,
                    v.freedist,
                    v.kolltype,
                    v.held_by.0,
                    v.held_by.1,
                    seg.blockiert,
                    v.look_v,
                    seg.reverse,
                    seg.width,
                    seg.rule.priority,
                    seg.next.iter().map(|l| (l.path.tile, l.path.path, l.rev)).collect::<Vec<_>>(),
                    seg.previous.iter().map(|l| (l.path.tile, l.path.path, l.rev)).collect::<Vec<_>>(),
                    seg.blinker
                ));
            }
        }
        let (mut lit, mut changed) = (0, 0);
        let mut now = HashMap::new();
        for id in self.net.path_ids() {
            let s = self.net.path(id).unwrap();
            if s.light.is_some() {
                lit += 1;
                changed += (self.closed_before.get(&id) != Some(&s.blockiert)) as usize;
                now.insert(id, s.blockiert);
            }
        }
        self.closed_before = now;
        held.truncate(40);
        astray.truncate(12);
        format!(
            "{n} vehicles of {} at most, the near paths ask for {wanted:.1}; {in03} within 0.3 m and {in1} within 1 m of their path, worst {worst_x:.2} m (of those beyond 1 m: {edge} at the lane edge they aim for, {changing} within 20 s of a lane change, {lost_way} neither); {junction} on crossings; {fast} above what their path allows, worst {:.0} %; {held_n} standing over 60 s [{}]; {changed} of {lit} lit paths changed; gone {:?} placed again {:?}; fastest off the end of the network {:.0} km/h; {no_pull} press the throttle and get no pull; astray [{}]",
            t.settings.max_random,
            worst_v * 100.0,
            held.join("; "),
            t.losses,
            t.replaced,
            t.end_speed,
            astray.join("; "),
        )
    }
}
