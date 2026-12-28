use glam::DVec3;

/// Does Omsi.exe cut the ground along this outline of a spline's hole? Its test before
/// every cut (0x57496c, from GenerateTerrain at 0x7a8b72; a spline that fails it is logged
/// as having "invalid hole polygon(s)" and cuts nothing): no side shorter than a centimetre,
/// heights counted; no two sides that are not neighbours meeting, an end that lies on the
/// other side included (0x57069c); and the outline turning the way
/// [`crate::spline_hole_rims`] lays it.
pub fn spline_hole_outline_is_valid(rim: &[DVec3]) -> bool {
    const SHORT: f64 = 0.01;
    const NEAR: f64 = 1e-6;
    let n = rim.len();
    if n < 3 || rim.iter().any(|p| !p.is_finite()) {
        return false;
    }
    let flat = |k: usize| rim[k % n].truncate();
    let mut turn = 0.0;
    for i in 0..n {
        let (before, after) = (rim[i] - rim[(i + n - 1) % n], rim[(i + 1) % n] - rim[i]);
        if after.length() < SHORT {
            return false;
        }
        let (before, after) = (before.truncate(), after.truncate());
        turn += before.perp_dot(after).atan2(before.dot(after));
        for j in i + 1..n {
            if i.abs_diff(j) < 2 || ((i + 1) % n).abs_diff((j + 1) % n) < 2 {
                continue;
            }
            let (p, d) = (flat(i), flat(i + 1) - flat(i));
            let (q, e) = (flat(j), flat(j + 1) - flat(j));
            let across = d.perp_dot(e);
            if across.abs() <= 1e-12 * d.length() * e.length() {
                continue;
            }
            let t = (q - p).perp_dot(e) / across;
            let u = (q - p).perp_dot(d) / across;
            if (-NEAR..=1.0 + NEAR).contains(&t) && (-NEAR..=1.0 + NEAR).contains(&u) {
                return false;
            }
        }
    }
    turn > 0.0
}

#[cfg(test)]
mod tests {
    use super::spline_hole_outline_is_valid;
    use glam::DVec3;

    fn ring(points: &[(f64, f64)]) -> Vec<DVec3> {
        points.iter().map(|p| DVec3::new(p.0, p.1, 0.0)).collect()
    }

    #[test]
    fn a_plain_outline_is_cut_and_one_turning_the_other_way_is_not() {
        let mut r = ring(&[(4.0, 5.0), (4.0, 10.0), (0.0, 10.0), (0.0, 5.0), (0.0, 0.0)]);
        r.push(DVec3::new(4.0, 0.0, 0.0));
        assert!(spline_hole_outline_is_valid(&r));
        r.reverse();
        assert!(!spline_hole_outline_is_valid(&r));
    }

    #[test]
    fn an_end_lying_on_another_side_spoils_the_outline() {
        let r = ring(&[
            (4.5, 5.0),
            (4.5, 10.0),
            (4.0, 10.0),
            (-160.0, 10.0),
            (0.0, 10.0),
            (0.0, 5.0),
            (0.0, 0.0),
            (4.5, 0.0),
        ]);
        assert!(!spline_hole_outline_is_valid(&r));
        let out = ring(&[
            (4.5, 5.0),
            (4.5, 10.0),
            (4.0, 10.5),
            (-160.0, 10.5),
            (0.0, 10.0),
            (0.0, 5.0),
            (0.0, 0.0),
            (4.5, 0.0),
        ]);
        assert!(spline_hole_outline_is_valid(&out));
    }

    #[test]
    fn a_side_of_a_few_millimetres_spoils_the_outline() {
        let r = ring(&[
            (4.0, 0.0),
            (4.0, 10.0),
            (0.0, 10.0),
            (0.0, 0.004),
            (0.0, 0.0),
        ]);
        assert!(!spline_hole_outline_is_valid(&r));
        let mut high = r.clone();
        high[3].z = 0.5;
        assert!(spline_hole_outline_is_valid(&high));
    }
}
