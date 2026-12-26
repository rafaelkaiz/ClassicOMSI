//! Whether the game that hosts a session keeps up: every player draws the world it simulates.

use std::time::{Duration, Instant};

const SLOW_FPS: f32 = 25.0;
const AFTER: Duration = Duration::from_secs(8);

/// What the Multiplayer panel shows of the hosting game.
pub(crate) static SLOW: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[derive(Default)]
pub(crate) struct HostLoad {
    slow_since: Option<Instant>,
    pub(crate) slow: bool,
}

impl HostLoad {
    /// `fps`: the frames of the last second (0: none counted yet), `peers`: the other players.
    pub(crate) fn watch(&mut self, hosting: bool, fps: f32, peers: usize, now: Instant) {
        self.judge(hosting, fps, peers, now);
        SLOW.store(self.slow, std::sync::atomic::Ordering::Relaxed);
    }

    fn judge(&mut self, hosting: bool, fps: f32, peers: usize, now: Instant) {
        if !hosting || peers == 0 || fps <= 0.0 || fps >= SLOW_FPS {
            self.slow_since = None;
            self.slow = false;
            return;
        }
        let since = *self.slow_since.get_or_insert(now);
        if !self.slow && now.duration_since(since) >= AFTER {
            self.slow = true;
            log::warn!(
                "session: this game hosts at {fps:.0} fps: its players see the traffic stutter"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_host_is_slow_only_after_a_while_below_the_mark_with_players() {
        let t = Instant::now();
        let s = Duration::from_secs;
        let mut load = HostLoad::default();
        load.watch(true, 18.0, 2, t);
        load.watch(true, 18.0, 2, t + s(5));
        assert!(!load.slow);
        load.watch(true, 19.0, 2, t + s(9));
        assert!(load.slow);
        load.watch(true, 60.0, 2, t + s(10));
        assert!(!load.slow);
        load.watch(true, 18.0, 2, t + s(11));
        load.watch(true, 18.0, 2, t + s(15));
        assert!(!load.slow);
        for (hosting, fps, peers) in [(false, 10.0, 2), (true, 10.0, 0), (true, 0.0, 2)] {
            let mut load = HostLoad::default();
            load.watch(hosting, fps, peers, t);
            load.watch(hosting, fps, peers, t + s(30));
            assert!(!load.slow);
        }
    }
}
