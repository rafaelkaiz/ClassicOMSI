//! The route helpers: bays, and where a bus is on a partly loaded route.

use super::*;

#[test]
fn off_centre_bounding_boxes_align_the_physical_flank_on_either_side() {
    let mut bus = script_test_vehicle("{frame}\n{end}\n", "", "");
    let ty = std::sync::Arc::get_mut(&mut bus.ty).unwrap();
    ty.def.bounding_box = Some([2.5, 12.0, 3.0, 0.6, 0.0, 1.5]);
    let right = bay_for(4.0, ty, false, false, 0.0);
    assert!((right + 0.6 + 1.25 - 4.3).abs() < 1e-5);
    let left = bay_for(-4.0, ty, false, false, 1.0);
    assert!((left + 0.6 - 1.25 + 4.3).abs() < 1e-5);
    assert_eq!(bay_for(4.0, ty, true, false, 0.0), 0.0);
}

#[test]
fn bay_alignment_follows_the_platform_side_without_moving_rail_vehicles() {
    let bus = script_test_vehicle("{frame}\n{end}\n", "", "");
    let ty = &bus.ty;
    assert!((bay_for(4.0, ty, false, false, 0.0) - 3.05).abs() < 1e-5);
    assert!((bay_for(-4.0, ty, false, false, 1.0) + 3.05).abs() < 1e-5);
    assert!((bay_for(-4.0, ty, false, true, 0.0) + 3.05).abs() < 1e-5);
    assert!((bay_for(4.0, ty, false, true, 1.0) - 3.05).abs() < 1e-5);
    for hand in [false, true] {
        assert!((bay_for(-4.0, ty, false, hand, 2.0) + 3.05).abs() < 1e-5);
        assert!((bay_for(4.0, ty, false, hand, 2.0) - 3.05).abs() < 1e-5);
        for side in [0.0, 1.0, 2.0] {
            assert_eq!(bay_for(-4.0, ty, true, hand, side), 0.0);
            assert_eq!(bay_for(f32::NAN, ty, false, hand, side), 0.0);
        }
    }
}

#[test]
fn distant_or_opposite_side_stop_does_not_pull_bus_across_platform() {
    let bus = script_test_vehicle("{frame}\n{end}\n", "", "");
    let ty = &bus.ty;
    assert_eq!(bay_for(-14.7, ty, false, false, 0.0), 0.0);
    assert_eq!(bay_for(14.7, ty, false, false, 0.0), 0.0);
    assert_eq!(bay_for(-4.0, ty, false, false, 0.0), 0.0);
    assert_eq!(bay_for(4.0, ty, false, false, 1.0), 0.0);
    assert_eq!(bay_for(-4.0, ty, false, false, 2.0), -3.05);
}

#[test]
fn bays() {
    // the stop's box offset is kept as it is until the vehicle is known
    for lat in [0.0, 2.0, -4.0] {
        assert_eq!(bay_offset(lat), lat);
    }
}

#[test]
fn a_bus_docks_at_the_kerb_of_a_bay_beside_its_lane() {
    use crate::traffic::{LaneBuilder, LaneKind, Network};
    use glam::DVec3;

    let bus = script_test_vehicle("{frame}\n{end}\n", "", "");
    let net = Network {
        lanes: vec![LaneBuilder::polyline(
            vec![DVec3::ZERO, DVec3::new(100.0, 0.0, 0.0)],
            LaneKind::Street,
            3.0,
        )],
        ..Default::default()
    };
    let mut stops = [(0, 50.0, 4.0, 0.0, 42, 0.0)];
    place_stops(&net, &[0], 0, &mut stops, &bus.ty, false);
    assert!((stops[0].2 + 1.25 - 4.3).abs() < 1e-5, "{:.2}", stops[0].2);
}

#[test]
fn brt_authored_track_projection_keeps_bays_and_platform_guards() {
    use crate::traffic::{LaneBuilder, LaneKind, Network};
    use glam::DVec3;
    let bus = script_test_vehicle("{frame}\n{end}\n", "", "");
    for radius in [-40.0, 40.0] {
        for left_hand in [false, true] {
            let net = Network {
                lanes: vec![LaneBuilder::arc(
                    DVec3::ZERO,
                    0.0,
                    60.0,
                    radius,
                    0.0,
                    LaneKind::Street,
                    3.0,
                )],
                left_hand,
                ..Default::default()
            };
            let (point, heading) = net.lanes[0].at(30.0);
            let h = (heading as f64).to_radians();
            let right = DVec3::new(h.cos(), -h.sin(), 0.0);
            for offset in [-14.0, -4.0, 4.0, 14.0] {
                for side in [0.0, 1.0, 2.0] {
                    let (ri, s, lat) = project_stop(
                        &net,
                        &[0, 0],
                        point + right * offset,
                        Some(25.0),
                        0,
                        side,
                        StopRoute::Track(1),
                    )
                    .unwrap();
                    assert_eq!(ri, 1, "do not replace the authored repeated track visit");
                    assert!((s - 30.0).abs() < 0.5);
                    let mut stops = [(ri, s, bay_offset(lat), 0.0, 42, side)];
                    place_stops(&net, &[0, 0], 0, &mut stops, &bus.ty, false);
                    let left = if side == 2.0 {
                        lat < 0.0
                    } else {
                        left_hand != (side == 1.0)
                    };
                    if lat.abs() > 8.0 || (left && lat > 0.3) || (!left && lat < -0.3) {
                        assert_eq!(
                            stops[0].2, 0.0,
                            "never follow a distant/opposite platform box"
                        );
                    } else {
                        let bay = if lat < 0.0 { lat + 0.95 } else { lat - 0.95 };
                        assert!(
                            (stops[0].2 - bay).abs() < 1e-5,
                            "authored bay {:.2}, expected {:.2}",
                            stops[0].2,
                            bay
                        );
                    }
                }
            }
        }
    }
}
