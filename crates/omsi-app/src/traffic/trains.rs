//! Coupled vehicles: trailers, rear sections and the cars of a train.

use super::*;

impl Traffic {
    /// Attach the `[couple_back]` chain of `vehicle` to it; returns the parts' types with
    /// the paint each is drawn in (`scheme` where the part has it), for its renders.
    pub(crate) fn attach_trailers(
        &mut self,
        vehicle: &mut VehicleInstance,
        scheme: Option<usize>,
    ) -> Vec<(Arc<VehicleType>, Option<usize>)> {
        let mut parts = Vec::new();
        let ty = vehicle.ty.clone();
        for (t, rev) in self.trailer_chain(&ty) {
            parts.push((t.clone(), scheme.filter(|i| *i < t.paint_schemes.len())));
            vehicle.attach_trailer_ex(t, rev);
        }
        parts
    }

    /// The vehicles coupled behind `ty` (its rear sections, trailers, the cars of a unit),
    /// each with whether it is turned round, loaded (once per file). As Omsi.exe builds a
    /// consist (0x70a174): towards the back of the train a vehicle goes on with its
    /// `[couple_back]`, or with its `[couple_front]` when it is itself turned round; the
    /// coupled one is turned round when the coupling's flag says so, against the one it
    /// hangs on; and a coupling back to the file it came from that turns nothing round is
    /// not followed. (Following `[couple_back]` whatever the way, the Berlin A3's unit -
    /// the S car and its K car turned round behind it, whose own `[couple_back]` names the
    /// S car again - went on S, K, S, K, S, none of them turned.)
    pub(crate) fn trailer_chain(&mut self, ty: &Arc<VehicleType>) -> Vec<(Arc<VehicleType>, bool)> {
        self.coupled_chain(ty, false, true)
    }

    /// See [`Traffic::trailer_chain`]: from `ty` (turned round: `rev`) towards the back of
    /// the train, or towards its front, the nearest first.
    pub(crate) fn coupled_chain(
        &mut self,
        ty: &Arc<VehicleType>,
        rev: bool,
        toward_back: bool,
    ) -> Vec<(Arc<VehicleType>, bool)> {
        let key = (ty.def.path.clone(), rev, toward_back);
        if let Some(chain) = self.sim.coupled_chains.get(&key) {
            return chain.clone();
        }
        let mut out = Vec::new();
        let (mut lead, mut lead_rev) = (ty.clone(), rev);
        let mut seen = vec![lead.def.path.clone()];
        for _ in 0..crate::spawn::MAX_COUPLED_PARTS {
            let Some((path, r)) = crate::spawn::next_coupled(&lead.def, lead_rev, toward_back)
            else {
                break;
            };
            // a consist that comes round again ends here (see `spawn::chain_has_part`)
            if crate::spawn::chain_has_part(&seen, &path) {
                break;
            }
            let root = self.sim.root.clone();
            let t = self
                .sim
                .trailer_types
                .entry(path.clone())
                .or_insert_with(|| match VehicleType::load_ai(&root, &path) {
                    Ok(t) => Some(Arc::new(t)),
                    Err(e) => {
                        log::warn!("trailer {}: {e}", path.display());
                        None
                    }
                });
            let Some(t) = t.clone() else { break };
            out.push((t.clone(), r));
            seen.push(path);
            lead = t;
            lead_rev = r;
        }
        self.sim.coupled_chains.insert(key, out.clone());
        out
    }
}
