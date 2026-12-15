use super::{distance_driven, odometer_value, passenger_count};

#[test]
fn the_distance_driven_is_written_in_kilometres() {
    // the unit is translated: in English under the lock of the tests that switch language
    crate::with_test_language("ENG", || {
        assert_eq!(distance_driven(0.0), "0.0 km");
        assert_eq!(distance_driven(12_345.0), "12.3 km");
    });
}

#[test]
fn the_odometer_reads_kilometres_and_tenths() {
    crate::with_test_language("ENG", || {
        assert_eq!(odometer_value(75_556.639), "75556.6 km")
    });
}

#[test]
fn passenger_count_stays_separate_from_its_localized_label() {
    assert_eq!(passenger_count(0, None), "0");
    assert_eq!(passenger_count(1, None), "1");
    assert_eq!(passenger_count(23, None), "23");
}

#[test]
fn passenger_count_includes_the_bus_capacity() {
    assert_eq!(passenger_count(4, Some(65)), "4/65");
}

#[test]
fn the_information_bar_separates_driving_details_from_vehicle_data() {
    let info = super::info_bar(super::InfoLineData {
        time: "09:00:00".into(),
        speed: Some("48 km/h".into()),
        speed_limit: Some("50".into()),
        stop_requested: true,
        route: Some(("76".into(), "Central".into())),
        next_stop: Some("Market".into()),
        delay: Some("+2:14".into()),
        distance: Some("12.3 km".into()),
        odometer: Some("75556.6 km".into()),
        temperatures: Some(("15 °C".into(), "20 °C".into())),
        passengers: Some(("Passengers", "4/65".into())),
        fuel: Some(0.8),
        ..Default::default()
    });
    assert_eq!(
        info.primary
            .iter()
            .map(|item| (item.label, item.value.as_str()))
            .collect::<Vec<_>>(),
        [
            ("Line", "Central"),
            ("Time", "09:00:00"),
            ("Speed", "48 km/h"),
            ("Speed limit", "50"),
            ("Stop requested", ""),
            ("Next stop", "Market"),
            ("Delay", "+2:14"),
        ]
    );
    assert_eq!(
        info.secondary
            .iter()
            .map(|item| (item.label, item.value.as_str()))
            .collect::<Vec<_>>(),
        [
            ("Distance", "12.3 km"),
            ("Odometer", "75556.6 km"),
            ("Outside / cabin", "15 °C / 20 °C"),
            ("Passengers", "4/65"),
            ("Fuel", "80%"),
        ]
    );
    assert_eq!(
        info.primary
            .iter()
            .map(|item| item.style)
            .collect::<Vec<_>>(),
        [
            crate::ui::InfoItemStyle::Route,
            crate::ui::InfoItemStyle::Clock,
            crate::ui::InfoItemStyle::Speed,
            crate::ui::InfoItemStyle::SpeedLimit,
            crate::ui::InfoItemStyle::Status,
            crate::ui::InfoItemStyle::NextStop,
            crate::ui::InfoItemStyle::Delay,
        ]
    );
    assert!(
        info.secondary
            .iter()
            .take(4)
            .all(|item| item.style == crate::ui::InfoItemStyle::Detail)
    );
    assert_eq!(info.secondary[4].style, crate::ui::InfoItemStyle::Fuel);
    assert_eq!(info.primary[0].badge.as_deref(), Some("76"));
    assert_eq!(info.secondary[4].progress, Some(0.8));

    let bare = super::info_bar(super::InfoLineData {
        time: "09:00:00".into(),
        ..Default::default()
    });
    assert_eq!(
        bare.primary
            .iter()
            .map(|item| item.label)
            .collect::<Vec<_>>(),
        ["Time"]
    );
    assert!(bare.secondary.is_empty());
}

#[test]
fn each_press_of_shift_y_shows_one_more_part_of_the_bar() {
    let info = super::info_bar(super::InfoLineData {
        time: "05:04:23".into(),
        date: Some("Thu 13.6.1996".into()),
        next_stop: Some("Bauernhof".into()),
        next_stop_time: Some("05:07".into()),
        humidity: Some(("51 %".into(), Some("48 %".into()))),
        wind: Some("0° · 0 km/h".into()),
        heading: Some("180°".into()),
        altitude: Some("-0.1 m".into()),
        destination: Some("Grundorf".into()),
        fps: Some("180 / 158".into()),
        pedals: Some("0 % / 0 % / 0 %".into()),
        tiles: Some("13".into()),
        textures: Some("992 MB".into()),
        ..Default::default()
    });
    let labels = |items: &[crate::ui::InfoItem]| {
        items
            .iter()
            .map(|item| (item.label, item.value.clone()))
            .collect::<Vec<_>>()
    };
    let first = info.clone().up_to(1);
    assert_eq!(
        labels(&first.primary),
        [
            ("Time", "05:04:23".to_string()),
            ("Date", "Thu 13.6.1996".to_string()),
            ("Next stop", "Bauernhof · 05:07".to_string()),
        ]
    );
    assert!(first.secondary.is_empty() && first.technical.is_empty());
    let second = info.clone().up_to(2);
    assert_eq!(
        labels(&second.secondary),
        [
            ("Humidity", "51 % / 48 %".to_string()),
            ("Wind", "0° · 0 km/h".to_string()),
            ("Heading", "180°".to_string()),
            ("Altitude", "-0.1 m".to_string()),
            ("Destination", "Grundorf".to_string()),
        ]
    );
    assert!(second.technical.is_empty());
    assert_eq!(
        labels(&info.up_to(3).technical),
        [
            ("FPS / average", "180 / 158".to_string()),
            ("Throttle / brake / clutch", "0 % / 0 % / 0 %".to_string()),
            ("Tiles loaded", "13".to_string()),
            ("Texture memory", "992 MB".to_string()),
        ]
    );
}

#[test]
fn an_altitude_follows_the_units() {
    assert_eq!(
        super::altitude_text(crate::units::Units::Metric, -0.12),
        "-0.1 m"
    );
    assert_eq!(
        super::altitude_text(crate::units::Units::American, 30.48),
        "100 ft"
    );
}
