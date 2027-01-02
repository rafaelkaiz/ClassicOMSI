use super::*;

/// A quality preset sets the graphics mode and the amounts of AI traffic with the rest of what it
/// holds and leaves everything else alone; Medium is Classic Plus as it starts.
#[test]
fn quality_presets_set_the_mode_and_keep_the_rest() {
    for start in ["classic", "classic_plus"] {
        for (_, preset) in graphics_presets() {
            let mut v = settings_from_text(Some(&format!(
                "graphics={start}\ngraphics_api=gl\nlanguage=PTB\nai_unsched_factor=25\n"
            )));
            apply_quality_preset(&preset, &mut v);
            let saved = settings_from_text(Some(&settings_to_text(&v, None)));
            assert_eq!(saved["graphics_api"], "gl");
            assert_eq!(saved["language"], "PTB");
            assert_eq!(saved["ai_unsched_factor"], preset["ai_unsched_factor"]);
            for (key, x) in preset.as_object().unwrap() {
                if x == "modern" {
                    assert_eq!(saved["graphics"], "classic_plus", "{start}");
                    continue;
                }
                assert_eq!(
                    saved[key.as_str()].to_string().trim_matches('"'),
                    x.to_string().trim_matches('"'),
                    "{start}: {key}"
                );
            }
        }
    }
    let modes: Vec<&str> = graphics_presets()
        .iter()
        .map(|(_, p)| effective_mode(p))
        .collect();
    assert_eq!(
        modes,
        [
            "classic",
            "classic_plus",
            "classic_plus",
            "classic_plus",
            "classic_plus",
            if modern_available("auto") {
                "modern"
            } else {
                "classic_plus"
            }
        ]
    );
    let names: Vec<&str> = graphics_presets().iter().map(|(n, _)| *n).collect();
    assert_eq!(names, ["Low", "Medium", "High", "Extra", "Max", "Ultra"]);
    // Medium is the graphics the game starts with; the traffic is OMSI 2's "PC 2006" for Low
    // and its "PC 2013" for Ultra
    let defaults = settings_from_text(None);
    let medium = &graphics_presets()[1].1;
    let (low, ultra) = (&graphics_presets()[0].1, &graphics_presets()[5].1);
    for (k, a, b) in [
        ("ai_unsched_factor", json!(100), json!(100)),
        ("ai_max_random", json!(40), json!(1000)),
        ("ai_max_scheduled", json!(30), json!(1000)),
        ("ai_priority_scheduled", json!(1), json!(4)),
        ("ai_parked_percent", json!(50), json!(50)),
        ("ai_max_humans", json!(100), json!(350)),
        ("ai_reduced_list", json!(true), json!(false)),
    ] {
        assert!(TRAFFIC_PRESET_KEYS.contains(&k));
        assert_eq!((&low[k], &ultra[k]), (&a, &b), "{k}");
    }
    assert_eq!(
        (
            &low["neighbour_tiles"],
            &medium["neighbour_tiles"],
            &ultra["neighbour_tiles"]
        ),
        (&json!("1"), &json!("2"), &json!("3"))
    );
    assert_eq!(medium["ai_max_scheduled"], json!(100));
    assert_eq!(defaults["neighbour_tiles"], "2");
    assert_eq!(
        (&medium["rain_quality"], &medium["mirror_refresh"]),
        (&json!("medium"), &json!("eco"))
    );
    for (k, x) in medium.as_object().unwrap() {
        if TRAFFIC_PRESET_KEYS.contains(&k.as_str()) || k == "neighbour_tiles" {
            continue;
        }
        assert_eq!(
            defaults[k.as_str()].to_string().trim_matches('"'),
            x.to_string().trim_matches('"'),
            "{k}"
        );
    }
}

/// Each step up is at least as much as the one below it.
#[test]
fn the_presets_rise_in_steps() {
    let p = graphics_presets();
    for w in p.windows(2) {
        let (a, b) = (&w[0].1, &w[1].1);
        assert!(b["shadow_size"].as_i64() >= a["shadow_size"].as_i64());
        assert!(b["anisotropy"].as_i64() >= a["anisotropy"].as_i64());
        for k in ["msaa", "mirror_size"] {
            assert!(b[k].as_i64() >= a[k].as_i64(), "{k}");
        }
        for k in ["ai_max_random", "ai_priority_scheduled", "ai_max_humans"] {
            assert!(b[k].as_i64() >= a[k].as_i64(), "{k}");
        }
        assert_ne!(a, b);
    }
    for (name, preset) in &p {
        assert!(preset.get("video_memory").is_none(), "{name}");
        assert_eq!(preset["clouds"], true, "{name}");
        assert_eq!(preset["reflections"], 1.0, "{name}");
    }
}

/// Low is Classic: it starts with the sun's shadows off, keeps ambient occlusion and detail grain
/// as they are, and leaves what is not graphics (the video memory) alone. The other presets start
/// the shadows on; the player can change them after any preset.
#[test]
fn low_then_back_to_classic_plus_sets_then_restores_the_shadows() {
    let low = &graphics_presets()[0].1;
    for k in ["ssao", "detail_textures"] {
        assert!(low.get(k).is_none(), "{k}");
    }
    assert_eq!(low["shadows"], json!(false));
    let mut v = settings_from_text(Some("graphics=classic_plus\nvideo_memory=3000\n"));
    apply_graphics_profile(low, &mut v);
    assert_eq!(effective_mode(&v), "classic");
    let saved = settings_from_text(Some(&settings_to_text(&v, None)));
    assert_eq!(saved["shadow_size"], 512);
    assert_eq!(saved["neighbour_tiles"], "1");
    assert_eq!(saved["max_obj_dist"], "300");
    assert_eq!(
        (
            &saved["shadows"],
            &saved["ssao"],
            &saved["detail_textures"],
            &saved["video_memory"]
        ),
        (&json!(false), &json!(true), &json!(true), &json!(3000))
    );
    let mut back = saved.clone();
    apply_graphics_profile(&graphics_presets()[1].1, &mut back);
    assert_eq!(effective_mode(&back), "classic_plus");
    assert_eq!(
        (&back["shadows"], &back["ssao"]),
        (&json!(true), &json!(true))
    );
}

#[test]
fn a_graphics_profile_holds_the_whole_graphics_tab() {
    for k in ["shadow_blobs", "brightness", "gpu_texture_compression"] {
        assert!(GRAPHICS_PROFILE_KEYS.contains(&k), "{k}");
    }
    let mut mine = settings_from_text(None);
    for (k, x) in [
        ("shadow_blobs", json!(false)),
        ("brightness", json!(0.7)),
        ("gpu_texture_compression", json!(false)),
        ("graphics", json!("classic")),
        ("language", json!("PTB")),
    ] {
        mine[k] = x;
    }
    let mut profile = serde_json::Map::new();
    for k in GRAPHICS_PROFILE_KEYS {
        profile.insert(k.to_string(), mine[k].clone());
    }
    let mut other = settings_from_text(None);
    apply_graphics_profile(&Value::Object(profile), &mut other);
    let saved = settings_from_text(Some(&settings_to_text(&other, None)));
    assert_eq!(
        (
            &saved["shadow_blobs"],
            &saved["brightness"],
            &saved["gpu_texture_compression"],
            &saved["graphics"]
        ),
        (&json!(false), &json!(0.7), &json!(false), &json!("classic"))
    );
    assert_eq!(saved["language"], "ENG");
}

/// The wet roads' reflections are saved by the launcher, kept in graphics profiles, and
/// high in a file that has none (as they were).
#[test]
fn puddles_are_saved_and_kept_in_graphics_profiles() {
    assert_eq!(settings_from_text(None)["puddles"], "high");
    for q in ["off", "low", "high"] {
        let v = settings_from_text(Some(&format!("puddles={q}\n")));
        assert_eq!(
            settings_from_text(Some(&settings_to_text(&v, None)))["puddles"],
            q
        );
    }
    assert_eq!(settings_from_text(Some("puddles=ultra"))["puddles"], "high");
    assert!(GRAPHICS_PROFILE_KEYS.contains(&"puddles"));
}

#[test]
fn the_day_before_crosses_months_and_years() {
    assert_eq!(day_before(20261007), 20261006);
    assert_eq!(day_before(20261001), 20260930);
    assert_eq!(day_before(20240301), 20240229);
    assert_eq!(day_before(20260101), 20251231);
}

#[test]
fn deleting_one_driver_keeps_other_and_unowned_runs() {
    let dir = std::env::temp_dir().join(format!("omsi_profile_cleanup_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let write = |file: &str, driver: &str| {
        let session = Session {
            driver: driver.into(),
            ..Default::default()
        };
        std::fs::write(dir.join(file), serde_json::to_vec(&session).unwrap()).unwrap();
    };
    write("mine.json", "Isaac");
    write("mine-case.json", "ISAAC");
    write("other.json", "Isaac S.");
    std::fs::write(dir.join("unknown.json"), "{broken").unwrap();
    std::fs::create_dir_all(dir.join("folder.json")).unwrap();
    delete_profile_sessions(&dir, "isaac").unwrap();
    assert!(!dir.join("mine.json").exists());
    assert!(!dir.join("mine-case.json").exists());
    assert!(dir.join("other.json").exists());
    assert!(dir.join("unknown.json").exists());
    assert!(dir.join("folder.json").is_dir());
    // Repeating deletion, and a profile with no history directory, are harmless.
    delete_profile_sessions(&dir, "Isaac").unwrap();
    delete_profile_sessions(&dir.join("absent"), "Isaac").unwrap();
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_delete_request_needs_a_plain_profile_name() {
    for name in ["", " ", "../other", "a\\b", "C:other"] {
        assert!(delete_profile(name).is_err());
    }
}

#[test]
fn the_reflections_are_a_strength_and_older_files_read_as_on_or_off() {
    for (text, x) in [
        ("reflections=1\n", 1.0),
        ("reflections=0\n", 0.0),
        ("reflections=true\n", 1.0),
        ("reflections=0.35\n", 0.35),
        ("reflections=7\n", 1.0),
    ] {
        let v = settings_from_text(Some(text));
        assert_eq!(v["reflections"], x, "{text}");
        assert_eq!(
            settings_from_text(Some(&settings_to_text(&v, None)))["reflections"],
            x,
            "{text}"
        );
    }
    let mut v = settings_from_text(None);
    assert_eq!(v["reflections"], 1.0);
    v["reflections"] = json!(false);
    assert_eq!(
        settings_from_text(Some(&settings_to_text(&v, None)))["reflections"],
        0.0
    );
}

#[test]
fn traffic_brightness_survives_launcher_roundtrip_and_profiles() {
    for key in ["traffic_beams", "traffic_beams_plus", "own_beams"] {
        assert_eq!(settings_from_text(None)[key], false, "{key}");
    }
    let mut settings = settings_from_text(Some(
        "traffic_headlights=1.6\ntraffic_beams=1\ntraffic_beams_plus=0\nown_beams=1\n",
    ));
    assert_eq!(settings["traffic_beams"], true);
    assert_eq!(settings["traffic_headlights"], 1.6);
    let saved = settings_to_text(&settings, None);
    let again = settings_from_text(Some(&saved));
    assert_eq!(again["traffic_headlights"], 1.6);
    assert_eq!(again["traffic_beams"], true);
    assert_eq!(again["traffic_beams_plus"], false);
    assert_eq!(again["own_beams"], true);
    let profile = settings.clone();
    settings["traffic_headlights"] = json!(2.0);
    apply_graphics_profile(&profile, &mut settings);
    assert_eq!(settings["traffic_headlights"], 1.6);
}

fn graphics_profile_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "classicomsi-gfx-profiles-{tag}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Each graphics profile is a file of its own: kept, listed, replaced and removed one by one,
/// and the names that look alike - another capital, a slash - stay apart.
#[test]
fn graphics_profiles_are_a_file_each() {
    let dir = graphics_profile_dir("each");
    let mine = json!({ "graphics": "classic_plus", "msaa": 4, "language": "PTB" });
    for name in ["High", "high", "a/b", "a_b"] {
        assert_eq!(save_graphics_profile_in(&dir, name, &mine).unwrap(), name);
    }
    let files = std::fs::read_dir(graphics_profiles_dir(&dir))
        .unwrap()
        .count();
    assert_eq!(files, 4);
    let all = graphics_profiles_in(&dir);
    assert_eq!(
        all.keys().map(String::as_str).collect::<Vec<_>>(),
        ["High", "a/b", "a_b", "high"]
    );
    assert_eq!(
        all["High"],
        json!({ "graphics": "classic_plus", "msaa": 4 })
    );
    save_graphics_profile_in(&dir, "High", &json!({ "msaa": 8 })).unwrap();
    assert_eq!(graphics_profiles_in(&dir)["High"], json!({ "msaa": 8 }));
    delete_graphics_profile_in(&dir, "a/b").unwrap();
    delete_graphics_profile_in(&dir, "nobody").unwrap();
    assert_eq!(graphics_profiles_in(&dir).len(), 3);
    assert!(save_graphics_profile_in(&dir, "  ", &mine).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A file that cannot be read loses only its own profile, and the next profile kept does not
/// take the others with it (the single file did: it read as none, and was written again with
/// the one new profile).
#[test]
fn a_damaged_graphics_profile_file_costs_only_that_profile() {
    let dir = graphics_profile_dir("damaged");
    save_graphics_profile_in(&dir, "Low", &json!({ "msaa": 1 })).unwrap();
    save_graphics_profile_in(&dir, "Ultra", &json!({ "msaa": 8 })).unwrap();
    std::fs::write(graphics_profile_file(&dir, "Low"), "{ not json").unwrap();
    assert_eq!(
        graphics_profiles_in(&dir).keys().collect::<Vec<_>>(),
        ["Ultra"]
    );
    save_graphics_profile_in(&dir, "Medium", &json!({ "msaa": 4 })).unwrap();
    assert_eq!(
        graphics_profiles_in(&dir).keys().collect::<Vec<_>>(),
        ["Medium", "Ultra"]
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// The one file of 0.3.44 and before is split into files the first time the profiles are
/// asked for, and put aside; a file that is not readable is left alone.
#[test]
fn the_single_graphics_profiles_file_is_split_into_files() {
    let dir = graphics_profile_dir("migrate");
    std::fs::write(
        old_graphics_profiles_path(&dir),
        serde_json::to_string(
            &json!({ "Cinema": { "msaa": 8, "shadows": true }, "Fast": { "msaa": 1 } }),
        )
        .unwrap(),
    )
    .unwrap();
    let all = graphics_profiles_in(&dir);
    assert_eq!(all["Cinema"], json!({ "msaa": 8, "shadows": true }));
    assert_eq!(all["Fast"], json!({ "msaa": 1 }));
    assert!(!old_graphics_profiles_path(&dir).exists());
    assert!(
        old_graphics_profiles_path(&dir)
            .with_extension("json.migrated")
            .exists()
    );
    save_graphics_profile_in(&dir, "Cinema", &json!({ "msaa": 2 })).unwrap();
    assert_eq!(graphics_profiles_in(&dir)["Cinema"], json!({ "msaa": 2 }));
    let bad = graphics_profile_dir("migrate-bad");
    std::fs::write(old_graphics_profiles_path(&bad), "{ broken").unwrap();
    assert!(graphics_profiles_in(&bad).is_empty());
    assert!(old_graphics_profiles_path(&bad).exists());
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&bad);
}

#[test]
fn a_graphics_profile_copied_under_another_file_name_is_one_profile() {
    let dir = graphics_profile_dir("copied");
    save_graphics_profile_in(&dir, "Shared", &json!({ "msaa": 4 })).unwrap();
    let own = graphics_profile_file(&dir, "Shared");
    let copy = graphics_profiles_dir(&dir).join("from a friend.json");
    std::fs::rename(&own, &copy).unwrap();
    assert_eq!(graphics_profiles_in(&dir)["Shared"], json!({ "msaa": 4 }));
    assert!(own.exists() && !copy.exists());
    save_graphics_profile_in(&dir, "Shared", &json!({ "msaa": 8 })).unwrap();
    assert_eq!(
        std::fs::read_dir(graphics_profiles_dir(&dir))
            .unwrap()
            .count(),
        1
    );
    std::fs::copy(&own, &copy).unwrap();
    assert_eq!(graphics_profiles_in(&dir)["Shared"], json!({ "msaa": 8 }));
    assert!(copy.exists());
    delete_graphics_profile_in(&dir, "Shared").unwrap();
    std::fs::remove_file(&copy).unwrap();
    assert!(graphics_profiles_in(&dir).is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Modern and its reflections survive a save and belong to a graphics profile.
#[test]
fn modern_graphics_are_saved_and_kept_in_graphics_profiles() {
    let v = settings_from_text(None);
    assert_eq!(v["window_reflections"], "high");
    let text = "graphics=modern\nwindow_reflections=low\ninterior_reflections=0\nhide_driver_reflection=1\n";
    let v = settings_from_text(Some(&settings_to_text(
        &settings_from_text(Some(text)),
        None,
    )));
    let mode = |available| if available { "modern" } else { "classic_plus" };
    assert_eq!(v["graphics"], mode(modern_available("auto")));
    assert_eq!(v["window_reflections"], "low");
    assert_eq!(v["interior_reflections"], false);
    assert_eq!(v["hide_driver_reflection"], true);
    assert!(GRAPHICS_PROFILE_KEYS.contains(&"window_reflections"));
    assert!(GRAPHICS_PROFILE_KEYS.contains(&"interior_reflections"));
    assert!(GRAPHICS_PROFILE_KEYS.contains(&"hide_driver_reflection"));
    for api in ["gl", "angle"] {
        let v = settings_from_text(Some(&format!("{text}graphics_api={api}\n")));
        assert_eq!(v["graphics"], "classic_plus");
    }
}

/// The modes openOMSI names in a settings file or a shared profile: its Vanilla is Classic, every
/// other one Classic Plus.
#[test]
fn the_modes_of_openomsi_are_read_as_ours() {
    for (theirs, ours) in [
        ("vanilla", "classic"),
        ("vanilla_plus", "classic_plus"),
        ("enhanced", "classic_plus"),
        ("enhanced_plus", "classic_plus"),
    ] {
        let v = settings_from_text(Some(&format!("graphics={theirs}\nray_tracing=1\n")));
        assert_eq!(v["graphics"], ours);
        let text = settings_to_text(&v, None);
        assert!(text.contains(&format!("graphics={ours}\n")) && !text.contains("ray_tracing"));
        let mut other = settings_from_text(None);
        apply_graphics_profile(&json!({ "graphics": theirs }), &mut other);
        assert_eq!(other["graphics"], ours);
    }
}

#[test]
fn an_old_count_of_parked_cars_does_not_undo_the_percentage() {
    let old = "ai_max_parked=35\n";
    let mut v = settings_from_text(Some(old));
    assert_eq!(v["ai_parked_percent"], 35);
    v["ai_parked_percent"] = json!(40);
    let text = settings_to_text(&v, Some(old));
    assert!(!text.contains("ai_max_parked"));
    assert_eq!(settings_from_text(Some(&text))["ai_parked_percent"], 40);
    let both = "ai_parked_percent=40\nai_max_parked=35\n";
    assert_eq!(settings_from_text(Some(both))["ai_parked_percent"], 40);
}

#[test]
fn neighbour_tiles_are_saved_and_read_back() {
    let text = settings_to_text(&json!({ "neighbour_tiles": "2" }), None);
    assert!(text.lines().any(|l| l == "neighbour_tiles=2"), "{text}");
    assert_eq!(settings_from_text(Some(&text))["neighbour_tiles"], "2");
    let text = settings_to_text(&json!({ "neighbour_tiles": 2.0 }), None);
    assert!(text.lines().any(|l| l == "neighbour_tiles=2"), "{text}");
    let text = settings_to_text(&json!({ "neighbour_tiles": "0" }), None);
    assert_eq!(settings_from_text(Some(&text))["neighbour_tiles"], "2");
    assert_eq!(
        settings_from_text(Some("neighbour_tiles=40\n"))["neighbour_tiles"],
        "20"
    );
}
