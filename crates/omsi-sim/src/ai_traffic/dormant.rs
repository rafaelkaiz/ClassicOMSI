//! The random cars out of the player's range (see `DormantCar`).

use super::*;

pub fn street_lane_weight(l: &crate::traffic::Lane) -> Option<f64> {
    (l.kind == LaneKind::Street && !l.no_cars && l.density > 0.0 && l.length() >= 8.0)
        .then(|| l.length() as f64 * l.density.clamp(0.05, 4.0) as f64)
}

impl TrafficSim {
    /// Put dormant car `d` back on the road as itself (`vehicle` made of its type): its id,
    /// seed and paint, where it has got to, at about its speed. Its id.
    pub fn wake(&mut self, d: DormantCar, vehicle: VehicleInstance) -> u64 {
        self.place_car(
            vehicle,
            d.kind,
            d.lane,
            d.s,
            d.ty,
            d.seed,
            d.scheme,
            Some(d.id),
            Some(d.speed),
            None,
        )
    }
}
