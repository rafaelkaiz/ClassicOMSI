/// The simulation goes beside the picture only when the player turns it on (opt-in); the launcher's save keeps the choice, and the game's own text writes it.
#[test]
fn the_sim_thread_is_off_until_turned_on() {
    assert!(!super::Settings::default().sim_thread);
    assert!(!super::Settings::from_text("version=4\n").sim_thread);
    assert!(super::Settings::from_text("sim_thread=1\n").sim_thread);
    let launcher = omsi_launcher_lib::settings_from_text(Some("sim_thread=1\n"));
    let saved = omsi_launcher_lib::settings_to_text(&launcher, Some("sim_thread=1\n"));
    assert!(super::Settings::from_text(&saved).sim_thread, "{saved}");
    let on = super::Settings {
        sim_thread: true,
        ..super::Settings::default()
    };
    assert!(super::Settings::from_text(&on.to_text()).sim_thread);
}

/// Switched in the game's menu, the value saved (through the launcher's writer, as the game
/// saves) is the one read back at the next start - with or without the key in the file.
#[test]
fn switched_in_the_game_it_stays_switched() {
    for old in ["", "sim_thread=1\n", "sim_thread=0\n"] {
        for on in [false, true] {
            let mut v = omsi_launcher_lib::settings_from_text(Some(old));
            crate::game_lists::apply_pending(
                &mut v,
                &[("sim_thread".to_string(), (on as u8).to_string())],
            );
            let saved = omsi_launcher_lib::settings_to_text(&v, Some(old));
            assert_eq!(
                super::Settings::from_text(&saved).sim_thread,
                on,
                "switched to {on} over {old:?}:\n{saved}"
            );
            assert_eq!(saved.matches("sim_thread=").count(), 1, "{saved}");
        }
    }
}

#[test]
fn neighbour_tiles_picked_in_the_game_are_saved() {
    let mut v = omsi_launcher_lib::settings_from_text(Some(""));
    crate::game_lists::apply_pending(&mut v, &[("neighbour_tiles".to_string(), "2".to_string())]);
    let saved = omsi_launcher_lib::settings_to_text(&v, Some(""));
    assert_eq!(
        super::Settings::from_text(&saved).neighbour_tiles,
        2,
        "{saved}"
    );
    assert_eq!(
        omsi_launcher_lib::settings_from_text(Some(&saved))["neighbour_tiles"],
        "2"
    );
    assert_eq!(
        super::Settings::from_text(&super::Settings::from_text(&saved).to_text()).neighbour_tiles,
        2
    );
}

#[test]
fn a_saved_automatic_object_distance_is_the_900_m_of_the_original() {
    let old = "max_obj_dist=auto\n";
    assert_eq!(super::Settings::from_text(old).max_obj_dist, 900.0);
    assert_eq!(
        omsi_launcher_lib::settings_from_text(Some(old))["max_obj_dist"],
        "900"
    );
}
