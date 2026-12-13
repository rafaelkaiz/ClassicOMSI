use super::*;
use glam::{DVec3, Vec3};

fn tram_of(
    boogies: Option<f32>,
    bounding_box: Option<[f32; 6]>,
    mesh_boxes: Vec<(Vec3, Vec3)>,
) -> omsi_sim::VehicleInstance {
    let ty = std::sync::Arc::new(omsi_sim::VehicleType {
        def: omsi_vehicle::Vehicle {
            boogies,
            bounding_box,
            ..Default::default()
        },
        model: Default::default(),
        model_dir: Default::default(),
        program: Default::default(),
        meshes: Vec::new(),
        lod_meshes: Vec::new(),
        paint_schemes: Vec::new(),
        texchanges: Vec::new(),
        wheel_meshes: Vec::new(),
        suspension_axles: Vec::new(),
        missing_packs: Vec::new(),
        mesh_bounds: Vec::new(),
        mesh_boxes,
    });
    let mut v = omsi_sim::VehicleInstance::new(ty, omsi_sim::VehicleHost::new(Default::default()));
    v.position = DVec3::new(120.0, -45.0, 12.0);
    v.heading = 35.0;
    v.pitch = 7.0;
    v.bank = -4.0;
    v
}

#[test]
fn a_vehicle_without_a_bounding_box_is_known_by_its_models_box() {
    // (the 71-623 tram declares no [boundingbox]: without a box the picture could not tell
    // its body from the street, and its classic headlight lit its own front, #4559)
    let body = (Vec3::new(-1.2, -6.5, 0.1), Vec3::new(1.2, 5.6, 3.3));
    let lamp = (Vec3::new(-0.1, 5.5, 1.0), Vec3::new(0.1, 5.7, 1.2));
    let v = tram_of(None, None, vec![body, lamp]);
    let mut l = omsi_render::Lighting::default();
    dress_lighting(
        &mut l,
        None,
        Some(&v),
        &crate::settings::Settings::default(),
    );
    let (o, h, bb) = l
        .inside
        .expect("the model's box stands in for the missing one");
    assert_eq!((o, h), (v.position, v.body_heading()));
    let want = [2.4, 12.2, 3.2, 0.0, -0.4, 1.7];
    for (got, want) in bb.iter().zip(want) {
        assert!((got - want).abs() < 1e-4, "box {bb:?}, not {want:?}");
    }
    // a declared box is still taken as it is
    let declared = [2.4, 14.0, 3.2, 0.3, 1.2, 1.5];
    let v = tram_of(None, Some(declared), vec![body]);
    dress_lighting(
        &mut l,
        None,
        Some(&v),
        &crate::settings::Settings::default(),
    );
    assert_eq!(l.inside.map(|i| i.2), Some(declared));
}

#[test]
fn ticketless_fares_do_not_count_as_tickets_sold_in_career() {
    let mut career = omsi_career::career::Career::default();
    let mut humans = crate::humans::Humans {
        sim: omsi_sim::people::PeopleSim::new(std::path::Path::new("/nonexistent"), 200),
    };
    humans.sim.ticket_cash = 3.5;
    humans.sim.fares_no_ticket = 1;
    assert_eq!(humans.tickets_sold, 0);

    career_from_humans(&mut career, &humans);
    assert_eq!(career.tickets.0, 0, "tickets sold in career remains 0");
    assert_eq!(
        career.tickets.1, 3.5,
        "cash collected from ticketless fare is recorded"
    );
    assert_eq!((humans.tickets_sold, humans.ticket_cash as f64), (0, 3.5));
    assert!(
        humans.sim.take_sales().is_empty(),
        "take_sales queue for plugins is empty on ticketless fares"
    );
}
