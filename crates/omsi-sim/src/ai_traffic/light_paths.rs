//! Light paths marked as a turn work as detectors for that indicator: a vehicle standing
//! on such a path with the matching indicator on asks its light, even where the path lies
//! over another road and is not on the vehicle's way. Platform screen doors are scenery
//! driven this way: a short path in the bus bay, marked as a right turn, linked to a light
//! whose phase the doors' script reads through `[varparent]` (a bus pulling in with its
//! right indicator opens them). The requests along the way the vehicles drive stay as they
//! are; this only adds the paths they stand on.

use super::*;

/// The box of a vehicle body (`[boundingbox]` of the part at `position`, facing `heading`)
/// as the traffic sees the player's: centre, heading, half length, half width, speed.
pub fn box_outline(position: DVec3, heading: f64, bb: [f32; 6], speed: f32) -> PlayerBox {
    let h = heading.to_radians();
    let centre = position
        + DVec3::new(
            (bb[3] as f64) * h.cos() + (bb[4] as f64) * h.sin(),
            -(bb[3] as f64) * h.sin() + (bb[4] as f64) * h.cos(),
            0.0,
        );
    (centre, heading, bb[1] * 0.5, bb[0] * 0.5, speed)
}

impl TrafficSim {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::traffic::{Lane, LaneBuilder};

    fn path(x: f64, y: f64, length: f64, width: f32, turn: i32) -> Lane {
        let mut lane = LaneBuilder::arc(
            DVec3::new(x, y, 0.0),
            0.0,
            length,
            0.0,
            0.0,
            LaneKind::Street,
            width,
        );
        lane.turn = turn;
        lane.traffic_light = Some((0, 0));
        lane
    }

    fn network(lanes: Vec<Lane>) -> Network {
        let mut net = Network {
            lanes,
            ..Default::default()
        };
        net.build_grid();
        net
    }

    /// A road and, laid over it in a bus bay, a 6 m detector marked as a right turn.
    fn overlapping(road_x: f64) -> Network {
        let mut road = path(road_x, -100.0, 300.0, 3.5, 0);
        road.traffic_light = None;
        let mut detector = path(0.15, 10.0, 6.0, 2.8, 2);
        // (it detects even where its rules keep the AI from choosing it)
        detector.density = 0.0;
        network(vec![road, detector])
    }

    fn bus(x: f64, y: f64) -> PlayerBox {
        (DVec3::new(x, y, 0.0), 0.0, 6.0, 1.25, 0.0)
    }
}
