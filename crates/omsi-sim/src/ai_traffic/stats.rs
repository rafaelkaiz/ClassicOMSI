//! `OMSI_TRAFFIC_STATS=<file.csv>`: how well the traffic flows, measured as it runs - for a
//! long offscreen run (`--drive 1800`) to compare one build's traffic with another's.
//!
//! Every second of game time it looks at all cars: how many stand and for how long, the
//! waits-for graph (who stands for whom: the car ahead, the car it gives way to at a
//! junction) with its cycles - a ring of cars each waiting for the next never clears by
//! itself - and, for every car that has stood for over a minute, the head of the chain it
//! stands in and why that one stands (a light, a junction, nothing visible ...). Every tick
//! it counts what happens: entries into junctions, the road driven, lights run on red,
//! emergency braking, cars that gave up after standing for long, bodies inside each other.
//! A line of the CSV sums up each minute, and `summary` the whole run.

use super::*;
use std::io::Write;

/// Seconds between two looks at the whole traffic.
const SAMPLE: f32 = 1.0;
/// Seconds summed up in one line of the CSV.
const WINDOW: f32 = 60.0;

/// What one window (or the whole run) counted.
#[derive(Debug, Clone, Default)]
pub struct Counts {
    pub samples: u32,
    /// Sums over the samples: cars on the road, their speeds (m/s), cars that stood more
    /// than 30, 60 and 120 s, cars in waits-for cycles, the cycles.
    pub cars: u64,
    /// ... of them given up (`AiCar::gone`) and still on the road.
    pub gone: u64,
    pub speed_sum: f64,
    pub moving_speed_sum: f64,
    pub moving: u64,
    pub stood30: u64,
    pub stood60: u64,
    pub stood120: u64,
    pub in_cycles: u64,
    pub cycles: u64,
    /// The most at any sample.
    pub max_stood60: u64,
    pub max_in_cycles: u64,
    /// Events: cars into a junction, metres driven, lights run on red, emergency braking,
    /// cars that gave up after standing long, new pairs of bodies inside each other, new
    /// pairs within half a metre of each other closing fast.
    pub junction_entries: u64,
    pub metres: f64,
    pub red_runs: u64,
    pub hard_brakes: u64,
    pub gave_up: u64,
    pub overlaps: u64,
    pub close_calls: u64,
    /// Cars creeping at walking pace that stopped short again (an emergency braking below
    /// `BRAKE_FROM`): hesitation at a line.
    pub stop_jerks: u64,
    /// Emergencies of the collision-prevention channel (`AiState::command`: braking harder
    /// than the driver's ordinary maximum was needed), steps of a body that would have
    /// driven into the scenery and were taken back, and stops for the scenery ahead
    /// (`ai_traffic::scenery`).
    pub emergency_commands: u64,
    pub rejected_steps: u64,
    pub scenery_stops: u64,
    /// Ticks, and the seconds their planning took (who is where, the lights, every car's
    /// plan: `TrafficSim::tick_split` without the bodies and scripts).
    pub ticks: u64,
    pub plan_secs: f64,
    /// Why the heads of the chains stand that cars stood more than a minute in (summed over
    /// the samples).
    pub heads: HashMap<&'static str, u64>,
}

impl Counts {
    fn add(&mut self, o: &Counts) {
        self.samples += o.samples;
        self.cars += o.cars;
        self.gone += o.gone;
        self.speed_sum += o.speed_sum;
        self.moving_speed_sum += o.moving_speed_sum;
        self.moving += o.moving;
        self.stood30 += o.stood30;
        self.stood60 += o.stood60;
        self.stood120 += o.stood120;
        self.in_cycles += o.in_cycles;
        self.cycles += o.cycles;
        self.max_stood60 = self.max_stood60.max(o.max_stood60);
        self.max_in_cycles = self.max_in_cycles.max(o.max_in_cycles);
        self.junction_entries += o.junction_entries;
        self.metres += o.metres;
        self.red_runs += o.red_runs;
        self.hard_brakes += o.hard_brakes;
        self.gave_up += o.gave_up;
        self.overlaps += o.overlaps;
        self.close_calls += o.close_calls;
        self.stop_jerks += o.stop_jerks;
        self.emergency_commands += o.emergency_commands;
        self.rejected_steps += o.rejected_steps;
        self.scenery_stops += o.scenery_stops;
        self.ticks += o.ticks;
        self.plan_secs += o.plan_secs;
        for (k, v) in &o.heads {
            *self.heads.entry(k).or_default() += v;
        }
    }

    /// Mean over the samples.
    fn mean(&self, sum: u64) -> f64 {
        sum as f64 / self.samples.max(1) as f64
    }

    pub fn mean_cars(&self) -> f64 {
        self.mean(self.cars)
    }

    pub fn mean_kmh(&self) -> f64 {
        self.speed_sum / self.cars.max(1) as f64 * 3.6
    }

    /// The heads of the long waits, most frequent first.
    pub fn head_list(&self) -> String {
        let mut v: Vec<(&&str, &u64)> = self.heads.iter().collect();
        v.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
        v.iter()
            .map(|(k, n)| format!("{k}:{n}"))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// The traffic's flow statistics (see the module).
pub struct TrafficStats {
    out: Option<std::io::BufWriter<std::fs::File>>,
    /// Game seconds since the start, and when the next sample and line are due.
    t: f32,
    next_sample: f32,
    next_line: f32,
    pub window: Counts,
    pub total: Counts,
    /// Per car (id): its lane, odometer and acceleration as of the tick before.
    before: HashMap<u64, (usize, f32, f32)>,
    /// Pairs of cars (ids) inside each other / close at the last sample.
    touching: hashbrown::HashSet<(u64, u64)>,
    close: hashbrown::HashSet<(u64, u64)>,
}

impl TrafficStats {
    /// The statistics into the file `OMSI_TRAFFIC_STATS` names (None without it).
    pub fn from_env() -> Option<Box<TrafficStats>> {
        let path = omsi_cfg::flags::OMSI_TRAFFIC_STATS.os()?;
        let mut f = std::io::BufWriter::new(
            std::fs::File::create(&path)
                .map_err(|e| log::warn!("OMSI_TRAFFIC_STATS: {e}"))
                .ok()?,
        );
        writeln!(f, "t,cars,gone,dormant,mean_kmh,moving_kmh,stood30,stood60,stood120,max_stood60,in_cycles,max_in_cycles,cycles,junction_entries,km,red_runs,hard_brakes,gave_up,overlaps,close_calls,heads").ok()?;
        Some(Box::new(TrafficStats::new(Some(f))))
    }

    pub fn new(out: Option<std::io::BufWriter<std::fs::File>>) -> TrafficStats {
        TrafficStats {
            out,
            t: 0.0,
            next_sample: SAMPLE,
            next_line: WINDOW,
            window: Counts::default(),
            total: Counts::default(),
            before: HashMap::new(),
            touching: Default::default(),
            close: Default::default(),
        }
    }

    /// The whole run so far, in one line.
    pub fn summary(&self) -> String {
        let mut all = self.total.clone();
        all.add(&self.window);
        let mins = (self.t / 60.0).max(1e-3) as f64;
        format!(
            "traffic stats over {:.1} min: {:.1} cars ({:.1} given up), mean {:.1} km/h ({:.1} km/h moving), stood >30 s {:.2} >60 s {:.2} >120 s {:.2} (most {}), in waits-for cycles {:.2} (most {}), {:.1} junction entries/min, {:.1} km/min, red runs {}, emergency brakes {}, stop jerks {}, gave up {}, overlaps {}, close calls {}, emergency commands {}, rejected body steps {}, scenery stops {}, planning {:.3} ms/tick; long waits headed by {}",
            self.t / 60.0,
            all.mean_cars(),
            all.mean(all.gone),
            all.mean_kmh(),
            all.moving_speed_sum / all.moving.max(1) as f64 * 3.6,
            all.mean(all.stood30),
            all.mean(all.stood60),
            all.mean(all.stood120),
            all.max_stood60,
            all.mean(all.in_cycles),
            all.max_in_cycles,
            all.junction_entries as f64 / mins,
            all.metres / 1000.0 / mins,
            all.red_runs,
            all.hard_brakes,
            all.stop_jerks,
            all.gave_up,
            all.overlaps,
            all.close_calls,
            all.emergency_commands,
            all.rejected_steps,
            all.scenery_stops,
            all.plan_secs * 1000.0 / all.ticks.max(1) as f64,
            all.head_list(),
        )
    }
}

/// The cycles of a waits-for graph in which every car waits for at most one other
/// (`waits[k]` the index it waits for): the members of each cycle.
pub fn waits_for_cycles(waits: &[Option<usize>]) -> Vec<Vec<usize>> {
    // 0 not seen, 1 on the path being followed, 2 done
    let mut mark = vec![0u8; waits.len()];
    let mut cycles = Vec::new();
    for start in 0..waits.len() {
        if mark[start] != 0 {
            continue;
        }
        let mut path = Vec::new();
        let mut k = start;
        loop {
            if mark[k] == 1 {
                // back on the path: from where it was first met on, a cycle
                let from = path.iter().position(|&p| p == k).unwrap_or(0);
                cycles.push(path[from..].to_vec());
                break;
            }
            if mark[k] == 2 {
                break;
            }
            mark[k] = 1;
            path.push(k);
            match waits[k] {
                Some(n) if n < waits.len() => k = n,
                _ => break,
            }
        }
        for p in path {
            mark[p] = 2;
        }
    }
    cycles
}

/// The head of the chain car `k` waits in (the first that waits for nobody waiting, or a
/// member of the cycle the chain runs into: then None).
pub fn chain_head(waits: &[Option<usize>], k: usize) -> Option<usize> {
    let mut seen = hashbrown::HashSet::new();
    let mut at = k;
    loop {
        if !seen.insert(at) {
            return None;
        }
        match waits[at] {
            Some(n) if n < waits.len() => at = n,
            _ => return Some(at),
        }
    }
}

impl TrafficSim {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ring_of_waiting_cars_is_one_cycle() {
        // 0 -> 1 -> 2 -> 0, 3 -> 1 (queued into the ring), 4 alone, 5 -> 4
        let waits = vec![Some(1), Some(2), Some(0), Some(1), None, Some(4)];
        let cycles = waits_for_cycles(&waits);
        assert_eq!(cycles.len(), 1);
        let mut c = cycles[0].clone();
        c.sort();
        assert_eq!(c, vec![0, 1, 2]);
        assert_eq!(chain_head(&waits, 3), None, "queued into a cycle");
        assert_eq!(chain_head(&waits, 5), Some(4));
        assert_eq!(chain_head(&waits, 4), Some(4));
    }

    #[test]
    fn two_cars_waiting_on_each_other_are_a_cycle() {
        let cycles = waits_for_cycles(&[Some(1), Some(0)]);
        assert_eq!(cycles.len(), 1);
        assert_eq!(cycles[0].len(), 2);
        assert!(waits_for_cycles(&[None, Some(0), Some(1)]).is_empty());
    }
}
