//! Which traffic the game runs: ClassicOMSI's own, or this module when it was asked for at
//! start-up (`--omsi-traffic`, `OMSI_TRAFFIC_OMSI`).

use std::sync::atomic::{AtomicBool, Ordering};

static ASKED: AtomicBool = AtomicBool::new(false);

/// The command line asked for this traffic.
pub fn ask(on: bool) {
    ASKED.store(on, Ordering::Relaxed);
}

/// This traffic was asked for, by the command line or the environment: the world then
/// keeps what each tile brings for it.
pub fn asked() -> bool {
    ASKED.load(Ordering::Relaxed) || omsi_cfg::flags::OMSI_TRAFFIC_OMSI.is_set()
}

/// Whether a session runs this traffic: asked for, and not played over the network (the
/// host's traffic table and the clients' copies are still the old traffic's).
pub fn runs(asked: bool, online: bool) -> bool {
    asked && !online
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_changes_unless_asked() {
        assert!(!runs(false, false));
        assert!(!runs(false, true));
    }

    #[test]
    fn a_network_session_keeps_the_old_traffic() {
        assert!(runs(true, false));
        assert!(!runs(true, true));
    }
}
