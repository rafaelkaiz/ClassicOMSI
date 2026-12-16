use super::*;

#[test]
fn standard_bone_names_have_engine_ids() {
    assert_eq!(bone_id_by_name("OS_L"), Some(BONE_OS_L));
    assert_eq!(bone_id_by_name("hand_r"), Some(BONE_HAND_R));
    assert_eq!(bone_id_by_name("unknown"), None);
}

/// A rig like the stock adults', without a mesh.
fn rig() -> Rig {
    let def = Human {
        height: 1.77,
        seat_height: 0.82,
        links: vec![
            0.09, 0.0, 0.92, 0.09, -0.03, 0.53, 0.02, 1.17, 0.18, -0.05, 1.43, 0.44, -0.04, 1.41,
            -0.02, 1.55, 0.69, -0.03, 1.43, 0.9, -0.03, 1.43,
        ],
        walk_param: [1.4, 80.0, 1.0, 1.0, 0.0],
        ..Default::default()
    };
    let j = Joints::from_links(&def.links);
    Rig::measure(&def, &j, &[])
}

#[test]
fn rig_is_sane() {
    let r = rig();
    assert!((r.thigh - 0.39).abs() < 0.01, "{}", r.thigh);
    assert!(r.shin > 0.35 && r.shin < 0.5, "{}", r.shin);
    assert!(r.heel < 0.0 && r.ball > 0.0 && r.toe > r.ball);
    assert!(r.seat_lift > 0.05 && r.seat_lift < 0.15);
    let c = r.cadence(1.35);
    assert!(c > 1.7 && c < 2.1, "cadence {c} steps/s at 1.35 m/s");
    // `[walk_param]` 1.4 (the stride) / 80 (an arm angle): 0.7 m steps
    assert!((r.walk_step - 0.7).abs() < 1e-6, "{}", r.walk_step);
    // slower than 1.2 m/s the stride shortens and the pace stays: 2.4 / 1.4 steps a second
    assert!(
        (r.cadence(0.6) - 2.4 / 1.4).abs() < 1e-4,
        "{}",
        r.cadence(0.6)
    );
}
