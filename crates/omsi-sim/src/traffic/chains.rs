//! Omsi.exe joins its paths into chains: the runs of path between two forks or merges
//! (FUN_007210dc / FUN_00720a4c build them), over which the strollers are spread.

use super::*;

/// A chain is followed at most this many lanes each way (a ring road without forks would
/// otherwise be walked all round).
const CHAIN_MAX: usize = 256;

impl Network {
    /// Does lane `a` run on into `b` without a fork or a merge between (both in one chain)?
    fn joined(&self, a: usize, b: usize) -> bool {
        self.lanes[a].next.len() == 1
            && self.lanes[a].next[0] == b
            && self.prev.get(b).is_some_and(|p| p.len() == 1)
    }

    /// The lanes of `lane`'s chain, with the lanes of the same paths in the other
    /// direction.
    pub fn chain_of(&self, lane: usize) -> Vec<usize> {
        let mut run = vec![lane];
        let mut at = lane;
        while run.len() < CHAIN_MAX {
            match self.lanes[at].next.as_slice() {
                [n] if self.joined(at, *n) && !run.contains(n) => {
                    run.push(*n);
                    at = *n;
                }
                _ => break,
            }
        }
        at = lane;
        while run.len() < 2 * CHAIN_MAX {
            match self.prev.get(at).map(|p| p.as_slice()) {
                Some([p]) if self.joined(*p, at) && !run.contains(p) => {
                    run.push(*p);
                    at = *p;
                }
                _ => break,
            }
        }
        let mut all = run.clone();
        for &l in &run {
            if let Some(twins) = self.lanes[l].key.as_ref().and_then(|k| self.by_key.get(k)) {
                for &t in twins {
                    if !all.contains(&t) {
                        all.push(t);
                    }
                }
            }
        }
        all
    }
}
