/// Refuelling away from a station is off until the player turns it on, and the launcher's
/// save keeps the choice.
#[test]
fn refuelling_anywhere_is_off_until_turned_on() {
    assert!(!super::Settings::default().refuel_anywhere);
    assert!(!super::Settings::from_text("version=4\n").refuel_anywhere);
    assert!(super::Settings::from_text("refuel_anywhere=1\n").refuel_anywhere);
    for old in ["", "refuel_anywhere=0\n", "refuel_anywhere=1\n"] {
        for on in [false, true] {
            let mut v = omsi_launcher_lib::settings_from_text(Some(old));
            let change = [("refuel_anywhere".to_string(), (on as u8).to_string())];
            crate::game_lists::apply_pending(&mut v, &change);
            let saved = omsi_launcher_lib::settings_to_text(&v, Some(old));
            let read = super::Settings::from_text(&saved);
            assert_eq!(read.refuel_anywhere, on, "{old:?}:\n{saved}");
            assert_eq!(saved.matches("refuel_anywhere=").count(), 1, "{saved}");
        }
    }
}
