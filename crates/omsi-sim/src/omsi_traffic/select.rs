//! Which traffic the game runs: this module, or ClassicOMSI's earlier one when that was asked
//! for at start-up (`--old-traffic`, `OMSI_TRAFFIC_OLD`, `ai_old_traffic`).

use std::sync::atomic::{AtomicBool, Ordering};

static ASKED: AtomicBool = AtomicBool::new(false);

/// The game runs this traffic (it does unless the earlier one was asked for).
pub fn ask(on: bool) {
    ASKED.store(on, Ordering::Relaxed);
}

/// This traffic runs: the world then keeps what each tile brings for it.
pub fn asked() -> bool {
    ASKED.load(Ordering::Relaxed)
}

/// Whether a session runs this traffic: asked for, and not as the client of a network
/// session, which draws the host's traffic.
pub fn runs(asked: bool, client: bool) -> bool {
    asked && !client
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
    fn a_client_of_a_network_session_draws_the_host_s_traffic() {
        assert!(runs(true, false));
        assert!(!runs(true, true));
    }
}
