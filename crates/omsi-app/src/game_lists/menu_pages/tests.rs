//! The tests of `menu_pages.rs`, in a file of their own as that file is at its size cap.

use super::shown_in_mode;
use crate::game_lists::{mode_of_session, text_in_mode};
use crate::startup::SessionSettings;

#[test]
fn graphics_rows_follow_the_sessions_mode() {
    let keys = [
        "shadows",
        "shadow_size",
        "ssao",
        "shadow_casters",
        "detail_textures",
        "reflections",
        "traffic_headlights",
        "msaa",
        "road_snow",
    ];
    let shown = |mode: &str| {
        keys.iter()
            .filter(|k| shown_in_mode(mode, k))
            .copied()
            .collect::<Vec<_>>()
    };
    assert_eq!(
        shown("classic"),
        [
            "shadows",
            "shadow_size",
            "shadow_casters",
            "reflections",
            "traffic_headlights",
            "msaa"
        ]
    );
    assert_eq!(shown("classic_plus"), keys);
}

#[test]
fn the_running_sessions_mode_decides_what_else_it_forces() {
    // (a version 5 file: sun shadows in Classic are the player's own choice, #2743; an
    // older file's shadows=1 was only the launcher's default and is migrated to off)
    let file = "version=5\ngraphics=classic\nshadows=1\nssao=1\ndetail_textures=1\n";
    let s = crate::settings::Settings::from_text(file);
    assert!(s.classic() && s.shadows && !s.ssao && !s.detail_textures);
    let old = "graphics=vanilla\nshadows=1\nssao=1\ndetail_textures=1\n";
    assert!(!crate::settings::Settings::from_text(old).shadows);
    let s = text_in_mode(file, "classic_plus");
    assert_eq!(s.graphics, "classic_plus");
    assert!(s.shadows && s.ssao && s.detail_textures && !s.classic());
}

#[test]
fn the_sessions_mode_comes_from_how_the_game_was_started() {
    let session = |classic| SessionSettings {
        classic,
        ..Default::default()
    };
    assert_eq!(mode_of_session(&session(true)), "classic");
    assert_eq!(mode_of_session(&session(false)), "classic_plus");
}
