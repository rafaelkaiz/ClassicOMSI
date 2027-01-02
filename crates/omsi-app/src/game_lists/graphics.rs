//! Unsaved graphics edits, confirmed as a batch.
use super::*;

/// Values before the first edit in a graphics batch. Cancel restores graphics only,
/// not keyboard or gameplay settings edited in the meantime.
pub(crate) struct GraphicsBefore {
    runtime: crate::settings::Settings,
    deadline: Option<std::time::Instant>,
}

pub(crate) fn begin_graphics_change(app: &mut App) {
    if app.menus.graphics_before.is_none() {
        // Finish earlier pending writes before capturing the undo snapshot.
        if let Some(saved) = saved_settings() {
            *GRAPHICS_DRAFT.lock().unwrap_or_else(|e| e.into_inner()) = Some(saved.clone());
            app.menus.graphics_before = Some(GraphicsBefore {
                runtime: app.settings.clone(),
                deadline: None,
            });
        }
    }
}

pub(crate) fn is_graphics_setting(key: &str) -> bool {
    omsi_launcher_lib::GRAPHICS_PROFILE_KEYS.contains(&key)
        || matches!(key, "mirror_shadows" | "mirror_particles")
}

pub(crate) fn frame_limit_has_changed(app: &App) -> bool {
    app.menus
        .graphics_before
        .as_ref()
        .is_some_and(|before| before.runtime.max_fps != app.settings.max_fps)
}

/// Whether the graphics mode chosen in the settings waits for a restart: Classic and the other
/// modes do not change into each other while the game runs (`session_graphics_options`).
pub(crate) fn mode_waits_for_restart(file: &serde_json::Value, classic_session: bool) -> bool {
    file["graphics"]
        .as_str()
        .is_some_and(|mode| (mode == "classic") != classic_session)
}

fn restart_awaited(app: &App) -> bool {
    mode_waits_for_restart(&settings_file(), app.args.session_settings.classic)
}

pub(super) fn confirmation_title(rows: Option<&[(String, String)]>) -> &'static str {
    if rows.is_some_and(|rows| rows.iter().any(|r| r.1 == "graphics_save")) {
        "Restart the game to change the graphics mode"
    } else {
        "Apply graphics changes?"
    }
}

pub(super) fn confirmation_rows(app: &App) -> Vec<(String, String)> {
    let info = |text: &str| (row(text, 'i', "", "", None), "noop".to_string());
    let cancel = button(
        "Cancel changes",
        "Revert",
        "Restore the graphics settings from before editing.",
        "graphics_cancel",
    );
    if restart_awaited(app) {
        return vec![
            button("Save and end the session", "Quit", "", "graphics_save_quit"),
            button("Save for the next start", "Confirm", "", "graphics_save"),
            cancel,
        ];
    }
    vec![
        info("Confirm within 20 seconds; otherwise the previous values are restored."),
        button(
            "Apply now",
            "Confirm",
            "Apply compatible graphics options in-game. Renderer mode and device formats require restart.",
            "graphics_confirm",
        ),
        cancel,
    ]
}

/// Keep the edits in the settings file and the running picture as it was: a mode that waits for
/// a restart brings the rest of its options along then.
pub(super) fn save_graphics_for_restart(app: &mut App, quit: bool) {
    let Some(before) = app.menus.graphics_before.take() else {
        return;
    };
    commit_draft(app);
    restore_runtime_graphics(&mut app.settings, &before.runtime);
    sync_live(app);
    app.menus.list_dirty = true;
    if quit {
        app.menus.graphics_apply = Some(GraphicsApply::Quit);
    } else {
        app.service_msg = Some((
            omsi_ui::tr("Takes effect when the game starts the next time").into_owned(),
            6.0,
        ));
    }
}

fn commit_draft(app: &mut App) {
    let draft = GRAPHICS_DRAFT
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take();
    if let Some(draft) = draft {
        store_with(app, |v| overlay(v, &draft));
    }
}

/// Rebuild shader pipelines/targets once after confirmation, not for every slider step.
/// Never replace the renderer mode or device-dependent texture formats during a drive.
fn session_graphics_options(
    session: &crate::startup::SessionSettings,
    settings: &crate::settings::Settings,
    active: omsi_render::RenderOptions,
) -> omsi_render::RenderOptions {
    let mut options = session.render_options(settings);
    options.classic_only = active.classic_only;
    options.gpu_texture_compression = active.gpu_texture_compression;
    options.compress_textures = active.compress_textures;
    options.xr_scale = active.xr_scale;
    options.max_scene = active.max_scene;
    options
}

type GraphicsWorker = std::thread::JoinHandle<(omsi_render::Renderer, omsi_render::Scene)>;

pub(crate) enum GraphicsApply {
    /// The player leaves the game from the window that asks for a restart.
    Quit,
    Queued,
    Shown,
    Finalizing,
    Building {
        job: GraphicsWorker,
        device: wgpu::Device,
        queue: wgpu::Queue,
        format: wgpu::TextureFormat,
        native: bool,
    },
}

pub(crate) fn apply_graphics_changes(app: &mut App) {
    let Some(before) = app.menus.graphics_before.as_mut() else {
        return;
    };
    if app.menus.graphics_apply.is_some() {
        return;
    }
    // The player has confirmed. Leave the draft unsaved until the rebuild returns.
    before.deadline = None;
    app.menus.graphics_apply = Some(GraphicsApply::Queued);
}

pub(crate) fn drive_graphics_apply(
    app: &mut App,
    event_loop: &winit::event_loop::ActiveEventLoop,
) -> bool {
    let Some(work) = app.menus.graphics_apply.take() else {
        return false;
    };
    match work {
        GraphicsApply::Quit => {
            app.menus.game_menu = None;
            app.finish_session();
            crate::platform::exit(event_loop);
        }
        GraphicsApply::Queued => {
            app.gfx.loading.update(
                omsi_loading::Phase::Graphics,
                omsi_ui::tr("Applying graphics settings"),
                omsi_ui::tr("Updating graphics pipelines"),
                omsi_loading::Progress::count(0, 2),
            );
            app.present_loading();
            app.menus.graphics_apply = Some(GraphicsApply::Shown);
        }
        GraphicsApply::Shown => {
            let options = app.renderer.as_ref().map(|r| {
                session_graphics_options(&app.args.session_settings, &app.settings, r.options)
            });
            let can_build_off_thread =
                app.renderer
                    .as_ref()
                    .zip(options)
                    .is_some_and(|(r, options)| {
                        !app.vr_active()
                            && r.options.temporal.is_none()
                            && options.temporal.is_none()
                            && app.settings.frame_generation_kind().is_none()
                            && app
                                .gfx
                                .surface
                                .as_ref()
                                .is_none_or(|surface| surface.frame_generation().is_none())
                            && r.adapter().is_some_and(|adapter| {
                                matches!(
                                    adapter.get_info().backend,
                                    wgpu::Backend::Vulkan
                                        | wgpu::Backend::Dx12
                                        | wgpu::Backend::Metal
                                )
                            })
                    });
            if can_build_off_thread
                && app.renderer.is_some()
                && app.scene.is_some()
                && let Some(options) = options
            {
                let native = app.separate_loading_drawable();
                let mut renderer = app.renderer.take().expect("renderer");
                let mut scene = app.scene.take().expect("scene");
                let device = renderer.device.clone();
                let queue = renderer.queue.clone();
                let format = renderer.format();
                match std::thread::Builder::new()
                    .name("graphics settings pipelines".into())
                    .stack_size(crate::startup::BUILD_STACK)
                    .spawn(move || {
                        renderer.rebuild_with(&mut scene, options);
                        (renderer, scene)
                    }) {
                    Ok(job) => {
                        app.menus.graphics_apply = Some(GraphicsApply::Building {
                            job,
                            device,
                            queue,
                            format,
                            native,
                        });
                    }
                    Err(error) => {
                        log::error!("could not start graphics rebuild: {error}");
                        app.gfx.loading.finish();
                        crate::platform::exit(event_loop);
                    }
                }
            } else {
                // The surface and foreign upscaler/frame-generation APIs stay on the UI thread.
                if let (Some(renderer), Some(scene), Some(options)) =
                    (app.renderer.as_mut(), app.scene.as_mut(), options)
                {
                    renderer.rebuild_with(scene, options);
                }
                app.menus.graphics_apply = Some(GraphicsApply::Finalizing);
            }
        }
        GraphicsApply::Finalizing => {
            finish_graphics_apply(app);
        }
        GraphicsApply::Building {
            job,
            device,
            queue,
            format,
            native,
        } => {
            if !job.is_finished() {
                if let Some(window) = app.window.as_ref() {
                    if native {
                        app.gfx.loading.present_native(window);
                    } else if let Some(surface) = app.gfx.surface.as_mut() {
                        app.gfx
                            .loading
                            .present(surface, &device, &queue, format, window);
                    }
                }
                app.menus.graphics_apply = Some(GraphicsApply::Building {
                    job,
                    device,
                    queue,
                    format,
                    native,
                });
            } else {
                match job.join() {
                    Ok((renderer, scene)) => {
                        app.renderer = Some(renderer);
                        app.scene = Some(scene);
                        app.gfx.loading.update(
                            omsi_loading::Phase::Graphics,
                            omsi_ui::tr("Applying graphics settings"),
                            omsi_ui::tr("Restoring the game window"),
                            omsi_loading::Progress::count(1, 2),
                        );
                        if native {
                            if let Some(window) = app.window.as_ref() {
                                app.gfx.loading.present_native(window);
                            }
                            if let Err(error) = app.restore_loading_drawable() {
                                log::error!("could not restore the game window: {error:#}");
                                app.gfx.loading.finish();
                                crate::platform::exit(event_loop);
                                return true;
                            }
                        } else {
                            app.present_loading();
                        }
                        app.menus.graphics_apply = Some(GraphicsApply::Finalizing);
                    }
                    Err(_) => {
                        log::error!("graphics rebuild worker stopped");
                        app.gfx.loading.finish();
                        crate::platform::exit(event_loop);
                    }
                }
            }
        }
    }
    true
}

fn finish_graphics_apply(app: &mut App) {
    app.menus.graphics_apply = None;
    app.gfx.loading.finish();
    app.menus.graphics_before = None;
    commit_draft(app);
    sync_live(app);
    app.menus.list_dirty = true;
    app.service_msg = Some((
        omsi_ui::tr(
            "Graphics settings applied. Restart to change renderer mode or device formats.",
        )
        .into_owned(),
        6.0,
    ));
    if !switch_frame_generation(app) {
        app.service_msg = Some((
            omsi_ui::tr("Frame generation could not start; the log says why").into_owned(),
            8.0,
        ));
    }
}

/// The window's frame generation follows the setting (`omsi_render::switch_frame_generation`).
fn switch_frame_generation(app: &mut App) -> bool {
    let (want, vsync) = (
        app.settings.frame_generation_kind(),
        app.settings.vsync && !app.vr_active(),
    );
    let capped = (1..1000).contains(&app.settings.max_fps);
    let (Some(window), Some(renderer)) = (app.window.clone(), app.renderer.as_mut()) else {
        return true;
    };
    let size = window.inner_size();
    omsi_render::switch_frame_generation(
        &mut app.gfx.surface,
        app.gfx
            .instance
            .as_ref()
            .expect("the renderer has a graphics instance"),
        window,
        (size.width, size.height),
        renderer,
        want,
        vsync,
        capped,
    )
}

/// Restore graphic keys but preserve unrelated settings saved while the preview was open.
pub(super) fn overlay(current: &mut serde_json::Value, before: &serde_json::Value) {
    for key in omsi_launcher_lib::GRAPHICS_PROFILE_KEYS {
        if let Some(value) = before.get(key) {
            current[key] = value.clone();
        }
    }
    for key in ["mirror_shadows", "mirror_particles"] {
        if let Some(value) = before.get(key) {
            current[key] = value.clone();
        }
    }
}

pub(crate) fn cancel_graphics_changes(app: &mut App) {
    // Confirmation hands the draft to the rebuild; dismissing the menu must not undo it.
    if app.menus.graphics_apply.is_some() {
        return;
    }
    let Some(before) = app.menus.graphics_before.take() else {
        return;
    };
    *GRAPHICS_DRAFT.lock().unwrap_or_else(|e| e.into_inner()) = None;
    // Nothing was rebuilt before confirmation: preserve optimiser runtime pipelines.
    reload_settings(app);
    restore_runtime_graphics(&mut app.settings, &before.runtime);
    sync_live(app);
    app.menus.list_dirty = true;
    app.service_msg = Some((omsi_ui::tr("Graphics changes cancelled.").into_owned(), 4.0));
}

// Restore only graphical runtime values; optimiser changes made before editing
// need not have been persisted, and unrelated gameplay changes must survive.
fn restore_runtime_graphics(
    target: &mut crate::settings::Settings,
    source: &crate::settings::Settings,
) {
    target.graphics = source.graphics.clone();
    target.msaa = source.msaa.clone();
    target.render_scale = source.render_scale.clone();
    target.upscaler = source.upscaler.clone();
    target.upscale_quality = source.upscale_quality.clone();
    target.frame_generation = source.frame_generation.clone();
    target.fsr_quality = source.fsr_quality.clone();
    target.fsr_sharpness = source.fsr_sharpness.clone();
    target.dlss_sharpness = source.dlss_sharpness;
    target.anisotropy = source.anisotropy.clone();
    target.shadow_size = source.shadow_size.clone();
    target.ssao = source.ssao.clone();
    target.shadows = source.shadows.clone();
    target.shadow_casters = source.shadow_casters.clone();
    target.shadow_distance = source.shadow_distance.clone();
    target.detail_textures = source.detail_textures.clone();
    target.brightness = source.brightness;
    target.driving_motion_blur = source.driving_motion_blur;
    target.driving_motion_blur_intensity = source.driving_motion_blur_intensity;
    target.shadow_blobs = source.shadow_blobs.clone();
    target.reflections = source.reflections.clone();
    target.traffic_headlights = source.traffic_headlights.clone();
    target.traffic_beams = source.traffic_beams;
    target.traffic_beams_plus = source.traffic_beams_plus;
    target.own_beams = source.own_beams;
    target.clouds = source.clouds.clone();
    target.rain_quality = source.rain_quality.clone();
    target.vehicle_smoke = source.vehicle_smoke.clone();
    target.puddles = source.puddles.clone();
    target.window_reflections = source.window_reflections.clone();
    target.interior_reflections = source.interior_reflections;
    target.hide_driver_reflection = source.hide_driver_reflection;
    target.windy_trees = source.windy_trees.clone();
    target.vsync = source.vsync.clone();
    target.max_fps = source.max_fps.clone();
    target.max_obj_dist = source.max_obj_dist.clone();
    target.neighbour_tiles = source.neighbour_tiles;
    target.min_obj_size = source.min_obj_size.clone();
    target.mirror_size = source.mirror_size.clone();
    target.mirror_refresh = source.mirror_refresh.clone();
    target.mirror_hud_every_frame = source.mirror_hud_every_frame.clone();
    target.mirror_hud_blinkers = source.mirror_hud_blinkers.clone();
    target.video_memory = source.video_memory.clone();
    target.texture_compression = source.texture_compression.clone();
    target.gpu_texture_compression = source.gpu_texture_compression.clone();
    target.mirror_shadows = source.mirror_shadows.clone();
    target.mirror_particles = source.mirror_particles.clone();
}

/// A bounded confirmation window, measured in wall time even while paused.
pub(crate) fn arm_graphics_confirmation(app: &mut App) {
    if restart_awaited(app) {
        return;
    }
    if let Some(before) = app.menus.graphics_before.as_mut() {
        before
            .deadline
            .get_or_insert_with(|| std::time::Instant::now() + std::time::Duration::from_secs(20));
    }
}

pub(crate) fn tick_graphics_confirmation(app: &mut App) {
    if app
        .menus
        .graphics_before
        .as_ref()
        .and_then(|b| b.deadline)
        .is_some_and(|t| std::time::Instant::now() >= t)
    {
        cancel_graphics_changes(app);
        if let Some(ListKind::GraphicsConfirm(tab)) = app.menus.list_kind.clone() {
            app.open_list(ListKind::Options(tab));
        }
    }
}

#[cfg(test)]
#[path = "graphics_tests.rs"]
mod graphics_confirm_tests;
