use super::*;
#[test]
fn optional_passenger_preference_survives_launcher_saves() {
    let key = "passenger_connections";
    assert_eq!(settings_from_text(None)[key], false);
    assert_eq!(settings_from_text(Some("version=1\n"))[key], false);
    for on in [false, true, false] {
        let old = format!("{key}=0\n{key}=1\n");
        let mut settings = settings_from_text(Some(&old));
        settings[key] = json!(on);
        let text = settings_to_text(&settings, Some(&old));
        assert_eq!(
            text.lines()
                .filter(|line| line.starts_with(&format!("{key}=")))
                .count(),
            1
        );
        assert_eq!(settings_from_text(Some(&text))[key], on);
    }
}

#[test]
fn connection_chance_round_trips_without_enabling_connections() {
    for input in ["-10", "0", "35", "100", "150", "NaN", "inf"] {
        let settings = settings_from_text(Some(&format!("passenger_transfer_percent={input}\n")));
        let chance = settings["passenger_transfer_percent"].as_f64().unwrap();
        assert!(chance.is_finite() && (0.0..=100.0).contains(&chance));
        let text = settings_to_text(&settings, None);
        let read = settings_from_text(Some(&text));
        assert_eq!(
            read["passenger_transfer_percent"],
            settings["passenger_transfer_percent"]
        );
        assert_eq!(read["passenger_connections"], false);
    }
}
