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
