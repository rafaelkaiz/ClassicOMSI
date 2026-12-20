use glam::{DVec2, DVec3};

pub type PartBox = (DVec3, f64, [f32; 6]);

const MAX_REACH: f64 = 3.0;

fn to_world(b: &PartBox, x: f64, y: f64) -> DVec2 {
    let (s, c) = b.1.to_radians().sin_cos();
    b.0.truncate() + DVec2::new(x * c + y * s, -x * s + y * c)
}

fn to_model(b: &PartBox, p: DVec2) -> DVec2 {
    let (s, c) = b.1.to_radians().sin_cos();
    let d = p - b.0.truncate();
    DVec2::new(d.x * c - d.y * s, d.x * s + d.y * c)
}

fn end_towards(b: &PartBox, p: DVec2) -> DVec2 {
    let bb = b.2;
    let (cx, cy, half) = (bb[3] as f64, bb[4] as f64, bb[1] as f64 * 0.5);
    let [a, z] = [cy + half, cy - half].map(|y| to_world(b, cx, y));
    if a.distance_squared(p) <= z.distance_squared(p) {
        a
    } else {
        z
    }
}

fn reach(b: &mut PartBox, p: DVec2) {
    let y = to_model(b, p).y;
    let bb = &mut b.2;
    let (lo, hi) = (
        bb[4] as f64 - bb[1] as f64 * 0.5,
        bb[4] as f64 + bb[1] as f64 * 0.5,
    );
    let (lo, hi) = (lo.min(y).max(lo - MAX_REACH), hi.max(y).min(hi + MAX_REACH));
    bb[1] = (hi - lo) as f32;
    bb[4] = ((hi + lo) * 0.5) as f32;
}

/// Lengthens the boxes of an articulated vehicle's sections over each bellows, each to the next section.
pub fn reach_joints(front: &mut Option<PartBox>, parts: &mut [PartBox]) {
    let Some(front) = front.as_mut() else {
        return;
    };
    let mut prev = front;
    for part in parts.iter_mut() {
        let a = end_towards(prev, to_world(part, part.2[3] as f64, part.2[4] as f64));
        let b = end_towards(part, a);
        reach(prev, b);
        reach(part, a);
        prev = part;
    }
}

/// The sections of the player's vehicle, the one with the eye in it first.
pub(crate) fn sections_from(eye: DVec3, front: Option<PartBox>, parts: &[PartBox]) -> Vec<PartBox> {
    let Some(front) = front else {
        return Vec::new();
    };
    let mut all = vec![front];
    all.extend_from_slice(parts);
    if let Some(i) = all.iter().position(|b| crate::point_in_vehicle_box(eye, b)) {
        all.swap(0, i);
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_section_with_the_eye_comes_first() {
        let front = (DVec3::ZERO, 0.0, [2.5, 10.0, 3.0, 0.0, 0.0, 1.5]);
        let rear = (
            DVec3::new(0.0, -12.0, 0.0),
            0.0,
            [2.5, 8.0, 3.0, 0.0, 0.0, 1.5],
        );
        let first = |y: f64| {
            sections_from(DVec3::new(0.0, y, 1.5), Some(front), &[rear])[0]
                .0
                .y
        };
        assert_eq!(first(2.0), 0.0);
        assert_eq!(first(-12.0), -12.0);
        assert_eq!(first(30.0), 0.0);
        assert!(sections_from(DVec3::ZERO, None, &[rear]).is_empty());
    }

    fn inside(b: &PartBox, x: f64, y: f64) -> bool {
        let q = to_model(b, DVec2::new(x, y));
        let bb = b.2;
        (q.x - bb[3] as f64).abs() <= bb[0] as f64 * 0.5
            && (q.y - bb[4] as f64).abs() <= bb[1] as f64 * 0.5 + 1e-4
    }

    #[test]
    fn each_section_covers_the_bellows() {
        let mut front = Some((DVec3::ZERO, 0.0, [2.5, 10.0, 3.0, 0.0, 0.0, 1.5]));
        let mut parts = [(
            DVec3::new(0.0, -12.0, 0.0),
            0.0,
            [2.5, 8.0, 3.0, 0.0, 0.0, 1.5],
        )];
        reach_joints(&mut front, &mut parts);
        let front = front.unwrap();
        assert!(inside(&front, 0.0, -7.9) && inside(&parts[0], 0.0, -5.1));
        assert!(inside(&front, 0.0, 5.0) && inside(&parts[0], 0.0, -16.0));
        assert!(!inside(&front, 0.0, -8.5) && !inside(&parts[0], 0.0, -4.5));
    }

    #[test]
    fn a_turned_or_reversed_section_covers_it_too() {
        let mut front = Some((DVec3::ZERO, 30.0, [2.5, 10.0, 3.0, 0.0, 0.0, 1.5]));
        let end = to_world(front.as_ref().unwrap(), 0.0, -5.0);
        let back = end + DVec2::new(-0.5, -1.0).normalize() * 6.0;
        let mut parts = [(back.extend(0.0), 210.0, [2.5, 8.0, 3.0, 0.0, 0.0, 1.5])];
        let near = end_towards(&parts[0], end);
        assert!(end.distance(near) > 0.5);
        let joint = (end + near) * 0.5;
        reach_joints(&mut front, &mut parts);
        assert!(inside(front.as_ref().unwrap(), joint.x, joint.y));
        assert!(inside(&parts[0], joint.x, joint.y));
    }

    #[test]
    fn the_middle_section_of_a_bi_articulated_bus_covers_both_bellows() {
        let mut front = Some((DVec3::ZERO, 0.0, [2.5, 10.0, 3.0, 0.0, 0.0, 1.5]));
        let mut parts = [
            (
                DVec3::new(0.0, -12.0, 0.0),
                0.0,
                [2.5, 8.0, 3.0, 0.0, 0.0, 1.5],
            ),
            (
                DVec3::new(0.0, -22.0, 0.0),
                0.0,
                [2.5, 8.0, 3.0, 0.0, 0.0, 1.5],
            ),
        ];
        reach_joints(&mut front, &mut parts);
        assert!(inside(&parts[0], 0.0, -5.1) && inside(&parts[0], 0.0, -17.9));
    }

    #[test]
    fn far_parts_are_not_stretched_without_limit() {
        let mut front = Some((DVec3::ZERO, 0.0, [2.5, 10.0, 3.0, 0.0, 0.0, 1.5]));
        let mut parts = [(
            DVec3::new(0.0, -40.0, 0.0),
            0.0,
            [2.5, 8.0, 3.0, 0.0, 0.0, 1.5],
        )];
        reach_joints(&mut front, &mut parts);
        assert!(front.unwrap().2[1] <= 10.0 + MAX_REACH as f32 + 1e-3);
        assert!(parts[0].2[1] <= 8.0 + MAX_REACH as f32 + 1e-3);
        assert!(reach_joints_is_quiet_without_a_front());
    }

    fn reach_joints_is_quiet_without_a_front() -> bool {
        let mut parts = [(DVec3::ZERO, 0.0, [1.0; 6])];
        reach_joints(&mut None, &mut parts);
        parts[0].2 == [1.0; 6]
    }
}
