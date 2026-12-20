//! How long the player's bus is, over all its sections, for the cars that pass it.

use super::*;

/// The most room between two sections of one vehicle (m): the bellows of an articulated bus
/// (1.6 m between the boxes of the HH20 e-bus).
const JOINT_GAP: f32 = 3.0;

/// The length of the vehicle of which `b` is one section, with the sections that hang on
/// to it in front and behind (`others`: the player's front section, an articulated bus's
/// rear sections, a trailer), front to last rear (m).
pub(super) fn train_length(b: &PlayerBox, others: &[PlayerBox]) -> f32 {
    let h = b.1.to_radians();
    let fwd = DVec2::new(h.sin(), h.cos());
    let right = DVec2::new(h.cos(), -h.sin());
    let (mut front, mut rear) = (b.2, -b.2);
    let mut more = true;
    while more {
        more = false;
        for o in others {
            let rel = (o.0 - b.0).truncate();
            let (at, side) = (rel.dot(fwd) as f32, rel.dot(right).abs() as f32);
            if side >= b.3 + o.3 {
                continue;
            }
            if at < rear && at + o.2 > rear - JOINT_GAP && at - o.2 < rear - 0.1 {
                rear = at - o.2;
                more = true;
            } else if at > front && at - o.2 < front + JOINT_GAP && at + o.2 > front + 0.1 {
                front = at + o.2;
                more = true;
            }
        }
    }
    front - rear
}

#[cfg(test)]
mod train_tests {
    use super::*;

    #[test]
    fn an_articulated_bus_is_as_long_as_all_its_sections() {
        let front: PlayerBox = (DVec3::new(0.0, 100.0, 0.0), 0.0, 6.0, 1.25, 0.0);
        let rear: PlayerBox = (DVec3::new(0.0, 89.0, 0.0), 0.0, 5.0, 1.25, 0.0);
        let car: PlayerBox = (DVec3::new(0.0, 70.0, 0.0), 0.0, 2.2, 0.9, 0.0);
        let beside: PlayerBox = (DVec3::new(6.0, 89.0, 0.0), 0.0, 5.0, 1.25, 0.0);
        assert_eq!(train_length(&front, &[]), 12.0);
        assert_eq!(train_length(&front, &[rear, car, beside]), 22.0);
        // seen from behind, from the rear section
        assert_eq!(train_length(&rear, &[front, car, beside]), 22.0);
        // a bi-articulated one, from any of its sections
        let last: PlayerBox = (DVec3::new(0.0, 79.0, 0.0), 0.0, 5.0, 1.25, 0.0);
        for b in [front, rear, last] {
            assert_eq!(train_length(&b, &[last, front, rear]), 32.0);
        }
        // the boxes of the HH20 e-bus, 1.6 m apart over the bellows, seen from the rear one
        let rear: PlayerBox = (DVec3::new(0.0, 100.0, 0.0), 0.0, 3.379, 1.265, 0.0);
        let front: PlayerBox = (DVec3::new(0.0, 109.75, 0.0), 0.0, 4.756, 1.265, 0.0);
        let len = train_length(&rear, &[front]);
        assert!((len - 17.885).abs() < 0.01, "{len}");
    }
}
