use super::*;
use serde_json::json;

#[test]
fn closing_settings_with_a_new_frame_limit_offers_apply_or_cancel() {
    const CHILD: &str = "CLASSICOMSI_FRAME_LIMIT_TEST_CHILD";
    const TEST: &str = "game_lists::graphics::graphics_confirm_tests::closing_settings_with_a_new_frame_limit_offers_apply_or_cancel";
    if std::env::var_os(CHILD).is_none() {
        let home =
            std::env::temp_dir().join(format!("classicomsi-frame-limit-{}", std::process::id()));
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", TEST])
            .env(CHILD, "1")
            .env_remove("HOME")
            .env_remove("OMSI_CONTENT")
            .env("USERPROFILE", &home)
            .output()
            .unwrap();
        let _ = std::fs::remove_dir_all(&home);
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success() && stdout.contains("1 passed"),
            "{stdout}{}",
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }

    use clap::Parser;
    use winit::keyboard::KeyCode;

    let routes: [(&str, fn(&mut App)); 3] = [
        ("Resume", |app| assert!(app.game_menu_action("resume"))),
        ("menu toggle", |app| assert!(app.game_action("open_menu"))),
        ("Escape from Options", |app| {
            app.chooser_key(KeyCode::Escape)
        }),
    ];
    let options = ListKind::Options(0);
    let confirm = ListKind::GraphicsConfirm(0);
    for (route, request_close) in routes {
        for (action, expected) in [("graphics_cancel", 60), ("graphics_confirm", 45)] {
            let mut saved = omsi_launcher_lib::get_settings().unwrap();
            saved["max_fps"] = json!(60);
            omsi_launcher_lib::save_settings(&saved).unwrap();
            let mut app =
                crate::assemble_app(crate::Args::parse_from(["classicomsi"]), Default::default());
            app.settings.max_fps = 60;
            app.open_game_menu();
            app.open_list(options.clone());
            dropdown_apply(&mut app, "pick max_fps 45");
            assert_eq!(app.settings.max_fps, 45, "{route}");
            assert_eq!(omsi_launcher_lib::get_settings().unwrap()["max_fps"], 60);

            request_close(&mut app);
            assert_eq!(app.menus.list_kind, Some(confirm.clone()), "{route}");
            assert!(app.menus.game_menu.is_some(), "{route}");
            assert_eq!(run(&mut app, &confirm, action), Some(options.clone()));
            app.close_game_menu();
            assert!(app.menus.game_menu.is_none(), "{route}");
            assert_eq!(app.settings.max_fps, expected, "{route}: {action}");
            if action == "graphics_confirm" {
                assert!(matches!(
                    app.menus.graphics_apply,
                    Some(GraphicsApply::Queued)
                ));
                assert!(app.menus.graphics_before.is_some());
                assert_eq!(omsi_launcher_lib::get_settings().unwrap()["max_fps"], 60);
                // Complete the asynchronous handoff without creating a GPU or event loop.
                finish_graphics_apply(&mut app);
                assert!(app.menus.graphics_apply.is_none());
                assert!(app.menus.graphics_before.is_none());
            } else {
                assert!(app.menus.graphics_apply.is_none());
            }
            assert_eq!(
                omsi_launcher_lib::get_settings().unwrap()["max_fps"],
                expected,
                "{route}: {action}"
            );
        }
    }

    let mut app = crate::assemble_app(crate::Args::parse_from(["classicomsi"]), Default::default());
    app.settings.max_fps = 45;
    app.paused = false;
    app.open_game_menu();
    app.open_list(options.clone());
    dropdown_apply(&mut app, "pick max_fps 60");
    assert_eq!(app.settings.max_fps, 60);

    app.close_game_menu();
    assert!(app.menus.game_menu.is_none());
    assert_eq!(app.menus.list_kind, Some(options));
    assert!(app.menus.graphics_before.is_none());
    assert!(!app.paused);
    assert_eq!(app.settings.max_fps, 45);
    assert_eq!(omsi_launcher_lib::get_settings().unwrap()["max_fps"], 45);

    let session = app.args.session_settings.classic;
    let (now, other) = if session {
        ("classic", "classic_plus")
    } else {
        ("classic_plus", "classic")
    };
    let saved = || omsi_launcher_lib::get_settings().unwrap()["graphics"].clone();
    let actions =
        |app: &App| -> Vec<String> { confirmation_rows(app).into_iter().map(|r| r.1).collect() };
    for (action, kept, quits) in [
        ("graphics_cancel", now, false),
        ("graphics_save", other, false),
        ("graphics_save_quit", other, true),
    ] {
        app.open_game_menu();
        app.open_list(ListKind::Options(0));
        dropdown_apply(&mut app, &format!("pick graphics {now}"));
        app.menus.graphics_before = None;
        commit_draft(&mut app);
        assert_eq!(saved(), now);
        dropdown_apply(&mut app, &format!("pick graphics {other}"));
        app.open_list(confirm.clone());
        assert_eq!(
            actions(&app),
            ["graphics_save_quit", "graphics_save", "graphics_cancel"]
        );
        run(&mut app, &confirm, action);
        assert_eq!(saved(), kept, "{action}");
        assert_eq!(app.settings.classic(), session, "{action}");
        assert!(app.menus.graphics_before.is_none(), "{action}");
        assert_eq!(
            matches!(app.menus.graphics_apply, Some(GraphicsApply::Quit)),
            quits,
            "{action}"
        );
    }
}

#[test]
fn cancellation_restores_graphics_without_undoing_gameplay_settings() {
    let old = json!({"graphics":"classic_plus", "msaa":2, "traffic_headlights":0.35, "language":"PTB", "passenger_connections":false});
    let mut edited = json!({"graphics":"classic", "msaa":8, "traffic_headlights":1.6, "language":"ENG", "passenger_connections":true});
    overlay(&mut edited, &old);
    assert_eq!(edited["graphics"], "classic_plus");
    assert_eq!(edited["msaa"], 2);
    assert_eq!(edited["traffic_headlights"], 0.35);
    assert_eq!(edited["language"], "ENG");
    assert_eq!(edited["passenger_connections"], true);
}

#[test]
fn rebuild_preserves_active_renderer_mode_and_device_formats() {
    let mut settings = crate::settings::Settings::from_text("graphics=classic\nmsaa=8\n");
    let active = omsi_render::RenderOptions {
        classic_only: false,
        gpu_texture_compression: false,
        compress_textures: false,
        max_scene: Some((1280, 720)),
        ..Default::default()
    };
    let session = crate::startup::SessionSettings::default();
    let result = session_graphics_options(&session, &settings, active);
    assert!(
        !result.classic_only,
        "the mode stays the session's while playing"
    );
    assert!(!result.gpu_texture_compression);
    assert!(!result.compress_textures);
    assert_eq!(result.max_scene, Some((1280, 720)));

    settings.msaa = 2;
    let result = session_graphics_options(&session, &settings, active);
    assert_eq!(
        result.msaa, 2,
        "MSAA is an option that can be rebuilt in-game"
    );
}
#[test]
fn classic_texture_policy_stays_fixed_until_restart() {
    let settings = crate::settings::Settings::from_text("graphics=classic\n");
    let classic = crate::startup::SessionSettings {
        classic: true,
        ..Default::default()
    };
    let active = classic.render_options(&settings);
    assert!(active.classic_only);
    let changed = crate::settings::Settings::from_text("graphics=classic_plus\n");
    assert!(session_graphics_options(&classic, &changed, active).classic_only);
    let plus = crate::startup::SessionSettings::default();
    assert!(!plus.render_options(&changed).classic_only);
}

#[test]
fn only_a_change_between_classic_and_the_other_modes_waits_for_a_restart() {
    let waits =
        |mode: &str, classic: bool| mode_waits_for_restart(&json!({"graphics": mode}), classic);
    assert!(waits("classic", false));
    assert!(waits("modern", true));
    assert!(waits("classic_plus", true));
    assert!(!waits("modern", false));
    assert!(!waits("classic_plus", false));
    assert!(!waits("classic", true));
}
