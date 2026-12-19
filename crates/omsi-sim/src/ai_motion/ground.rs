//! The ground an AI vehicle's wheels stand on, as one plane.

/// The least-squares plane through wheel contacts (lat, long, height): its height at the
/// origin, its pitch (nose up) and its bank (right side down, rad). The wheels sit
/// symmetrically, so the two slopes separate.
pub(super) fn ground_plane(contacts: &[(f32, f32, f64)]) -> (f64, f32, f32) {
    let n = contacts.len().max(1) as f64;
    let (ml, mt, mh) = contacts.iter().fold((0.0, 0.0, 0.0), |acc, c| {
        (
            acc.0 + c.1 as f64 / n,
            acc.1 + c.0 as f64 / n,
            acc.2 + c.2 / n,
        )
    });
    let (mut sll, mut slh, mut stt, mut sth) = (0.0, 0.0, 0.0, 0.0);
    for c in contacts {
        let (dl, dt, dh) = (c.1 as f64 - ml, c.0 as f64 - mt, c.2 - mh);
        sll += dl * dl;
        slh += dl * dh;
        stt += dt * dt;
        sth += dt * dh;
    }
    let b = if sll > 1e-6 { slh / sll } else { 0.0 };
    let c = if stt > 1e-6 { sth / stt } else { 0.0 };
    (mh - b * ml - c * mt, b.atan() as f32, (-c).atan() as f32)
}

#[cfg(test)]
mod tests {
    use super::super::tests::lorry;
    use super::super::{AiBody, MotionKind};
    use crate::rigid::GroundProbe;
    use glam::DVec3;

    /// A fence top counted as ground under one wheel for a step or two (BeijingCity) nudges
    /// the body, as `achse_maxforce` lets it in OMSI 2; a kerb the car stays on lifts it.
    #[test]
    fn a_fence_under_one_wheel_does_not_throw_the_body() {
        let def = lorry();
        for (from, to, height, least, most) in [
            (20.0f64, 20.25f64, 0.8f64, 0.0f32, 2.0f32),
            (20.0, 60.0, 0.15, 3.0, 8.0),
        ] {
            let ground = move |x: f64, y: f64, top: f64| {
                let z = if x > 0.5 && y > from && y < to {
                    10.0 + height
                } else {
                    10.0
                };
                GroundProbe {
                    below: Some(if z <= top { z } else { 10.0 }),
                    above: None,
                }
            };
            let way = |d: f32| DVec3::new(0.0, d as f64, 10.0);
            let mut body = AiBody::new(&def, MotionKind::Road);
            body.place(&way, None, Some(&ground), 0.0);
            let (mut x, mut lean, mut step) = (0.0f32, 0.0f32, 0.0f32);
            for _ in 0..250 {
                x += 0.15;
                let (at, was) = (x, body.bank_deg);
                body.step(0.02, 7.5, &|d| way(at + d), None, Some(&ground));
                lean = lean.max(body.bank_deg.abs());
                step = step.max((body.bank_deg - was).abs());
            }
            assert!(
                lean >= least && lean <= most,
                "{height} m from {from} to {to}: leans {lean:.2} deg"
            );
            assert!(step < 1.6, "{height} m: {step:.2} deg in a step");
        }
    }
}
