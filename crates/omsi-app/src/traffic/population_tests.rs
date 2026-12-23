mod population_radius_tests {
    use super::super::*;

    #[test]
    fn higher_targets_cover_more_roads_without_a_radius_jump() {
        let standard = population_radius(30, BASE_SPAWN_RADIUS, false);
        let raised = population_radius(60, standard, false);
        assert_eq!(standard, BASE_SPAWN_RADIUS);
        assert_eq!(raised, standard + SPAWN_RADIUS_STEP);
        assert_eq!(
            population_radius(60, BASE_SPAWN_RADIUS, true),
            BASE_SPAWN_RADIUS * 2.0_f64.sqrt()
        );
        assert_eq!(
            population_radius(usize::MAX, BASE_SPAWN_RADIUS, true),
            MAX_SPAWN_RADIUS
        );
    }

    #[test]
    fn lowering_the_target_contracts_the_radius_gradually() {
        let radius = population_radius(30, MAX_SPAWN_RADIUS, false);
        assert_eq!(radius, MAX_SPAWN_RADIUS - SPAWN_RADIUS_STEP);
    }

    /// Each centre's wake budget is its own: the cars about another player must
    /// not eat into it (counted over the whole map, two centres at their target
    /// left no budget at all and the second went without wakes).
    #[test]
    fn every_centre_wakes_against_its_own_count() {
        assert_eq!(wake_budget(20, 20, true), 5);
        assert_eq!(wake_budget(20, 0, true), 25);
        assert_eq!(wake_budget(20, 25, true), 0);
        assert_eq!(wake_budget(20, 0, false), STREET_SPAWNS_PER_PASS);
        assert_eq!(wake_budget(0, 0, true), 0);
    }

    #[test]
    fn wake_centres_skip_a_radius_already_covered() {
        let primary = DVec3::ZERO;
        let lan = [
            DVec3::new(100.0, 0.0, 0.0),
            DVec3::new(1000.0, 0.0, 0.0),
            DVec3::new(1900.0, 0.0, 0.0),
        ];
        assert_eq!(
            wake_centers(primary, &lan, 500.0),
            [primary, lan[1], lan[2]]
        );
        assert_eq!(wake_centers(primary, &[], 500.0), [primary]);
    }
}

mod stuck_bus_tests {
    use super::super::stuck_in_jam;

    /// A bus held in `TripDone` for its next trip past 240 s, with the camera far off, stays.
    #[test]
    fn a_bus_on_layover_is_not_taken_as_stuck() {
        assert!(!stuck_in_jam(300.0, false, false, true, || true));
        // the same bus mid-trip in a jam goes
        assert!(stuck_in_jam(300.0, false, false, false, || true));
        // not yet four minutes, boarding, at a light, or still seen: stays
        assert!(!stuck_in_jam(200.0, false, false, false, || true));
        assert!(!stuck_in_jam(300.0, true, false, false, || true));
        assert!(!stuck_in_jam(300.0, false, true, false, || true));
        assert!(!stuck_in_jam(300.0, false, false, false, || false));
    }
}

mod missing_tile_tests {
    use super::super::ground_missing_for_good;

    /// A railway of tile (4, 7) reaching north over (4, 8), (4, 9) and (4, 10), which the
    /// map does not have: the train there is not on unloaded ground while (4, 7) is loaded.
    #[test]
    fn a_lane_over_tiles_the_map_lacks_keeps_its_vehicles() {
        let map_has = |t: (i32, i32)| !(t.0 == 4 && (8..=10).contains(&t.1));
        assert!(ground_missing_for_good(
            Some((4, 7)),
            (4, 9),
            map_has,
            |_| true
        ));
        // its own tile unloaded: it goes with it
        assert!(!ground_missing_for_good(
            Some((4, 7)),
            (4, 9),
            map_has,
            |_| false
        ));
        // over a tile the map has, which is unloaded: it goes
        assert!(!ground_missing_for_good(
            Some((4, 7)),
            (5, 7),
            map_has,
            |_| true
        ));
        // no tile of its own known
        assert!(!ground_missing_for_good(None, (4, 9), map_has, |_| true));
    }
}

mod ai_plate_tests {
    use super::super::ai_identity;
    use std::sync::Arc;

    /// A car whose `[registration_free]` plate is copied to its plate texture in `{init}`
    /// shows it: the plate has to reach the host before the instance is made (#3607).
    #[test]
    fn a_free_plate_is_there_for_the_init_script() {
        let dir = std::env::temp_dir().join(format!("omsi_ai_plate_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("plate.osc");
        std::fs::write(&script, "{init}\n(L.$.ident) (S.$.plate_shown)\n{end}\n").unwrap();
        let strings = dir.join("strings.txt");
        std::fs::write(&strings, "plate_shown\n").unwrap();
        let program = omsi_script::compile(&omsi_script::CompileInput {
            scripts: vec![script],
            builtin_str_vars: vec!["ident".into()],
            stringvarlists: vec![strings],
            ..Default::default()
        });
        std::fs::remove_dir_all(&dir).ok();
        assert!(program.errors.is_empty(), "{:?}", program.errors);
        let mut def = omsi_vehicle::Vehicle::default();
        def.registration_mode = 1;
        def.registration_free = true;
        let ty = Arc::new(omsi_sim::VehicleType {
            def,
            model: Default::default(),
            model_dir: Default::default(),
            program: Arc::new(program),
            meshes: Vec::new(),
            lod_meshes: Vec::new(),
            paint_schemes: Vec::new(),
            texchanges: Vec::new(),
            wheel_meshes: Vec::new(),
            suspension_axles: Vec::new(),
            missing_packs: Vec::new(),
            mesh_bounds: Vec::new(),
            mesh_boxes: Vec::new(),
        });
        let (number, ident) = ai_identity(&ty, 7, |_| Some("GRZ LI 14".into()), None);
        assert_eq!(number, None);
        assert_eq!(ident.as_deref(), Some("GRZ LI 14"));
        let mut host = omsi_sim::VehicleHost::new(Default::default());
        host.initial_number = number;
        host.initial_ident = ident;
        let v = omsi_sim::VehicleInstance::new(ty.clone(), host);
        assert_eq!(v.str_var("plate_shown"), "GRZ LI 14");
        // A blank line of registrations.txt is an empty plate, not the player's one (#1751).
        let (number, ident) = ai_identity(&ty, 7, |_| Some(String::new()), None);
        assert_eq!(number, None);
        assert_eq!(ident.as_deref(), Some(""));
        let mut host = omsi_sim::VehicleHost::new(Default::default());
        host.initial_number = number;
        host.initial_ident = ident;
        let v = omsi_sim::VehicleInstance::new(ty, host);
        assert_eq!(v.str_var("plate_shown"), "");
    }
}
