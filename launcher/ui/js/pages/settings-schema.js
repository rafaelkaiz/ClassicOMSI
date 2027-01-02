// What the Settings page shows: per tab its two columns, per column its rows, in the order
// the game's own launcher window had them (it is gone). The English labels are the
// translation keys, so they stay word for word as they were.
//
// A row is one of:
//   { type: 'select', key, label, options, raw?, help?, recheckUpdates? }   options: [value, label] pairs, or (s, boot) => pairs
//   { type: 'toggle', key, label, help? }
//   { type: 'slider', key, label, min, max, step, def, format, store?, also?, show? }
//   { type: 'section', title }        { type: 'note', text }
//   { type: 'button', label, icon, kind?, patch?: (s) => patch, controls?: tab }
//   { type: 'custom', id }            drawn by the page (presets, profiles, language ...)
// and any of them may carry `when: (s, platform) => bool`.
// A slider's `key` may be a function of the settings; `store` rounds the value as the game
// expects it; `also` is saved alongside. `show` is where a kept value stands on the track.

import { t } from '../i18n.js';

// --- value formats ---------------------------------------------------------------------

const pct = (v) => `${(v * 100).toFixed(0)}%`;
const deg = (v) => `${v.toFixed(0)}°`;
const mm = (v) => `${v.toFixed(0)} mm`;
const signed = (n, unit) => {
  const r = Math.round(n);
  return `${r >= 0 ? '+' : ''}${r}${unit}`;
};
/** 100 % reads "OMSI": the game's own response. */
const omsiPct = (v) => (Math.abs(v - 1) < 0.01 ? t('OMSI') : pct(v));
const offMs = (v) => (v <= 0 ? t('Off') : `${v.toFixed(0)} ms`);
const offPct100 = (v) => (v <= 0 ? t('Off') : `${v.toFixed(0)}%`);

// --- how a value is kept ----------------------------------------------------------------

const r2 = (v) => Math.round(v * 100) / 100;
const r1 = (v) => Math.round(v * 10) / 10;
const round = (v) => Math.round(v);
/** To the nearest `step`, without the float's tail (0.30000000000000004). */
const snap = (step) => (v) => Number((Math.round(v / step) * step).toFixed(4));

// --- conditions -------------------------------------------------------------------------

const classic = (s) => s.graphics === 'classic';
const windows = (s, p) => p === 'windows';
const tripleOn = (s) => !!s.triple_screen;
const vrOn = (s, p) => windows(s, p) && !!s.vr;
// (what `Settings::temporal_upscaling` tells: DLSS, FSR 3 or MetalFX take the place of the anti-aliasing and the render scale)
// (the upscalers `temporal_upscalers` may name, as `omsi_cfg::upscaler_files::label` calls them)
const TEMPORAL_LABELS = { dlss: 'NVIDIA DLSS', fsr: 'AMD FSR', metalfx: 'Apple MetalFX (experimental)' };
const fsrName = (s, part) => { const v = s.fsr_versions?.[part]; return v && v !== 'unavailable' ? `${TEMPORAL_LABELS.fsr} ${v}` : `${TEMPORAL_LABELS.fsr} ${part === 'frames' ? '3.1 / 4.0' : '3.1 / 4.1'}`; };
const fsrOff = (s, b, part) => (s.fsr_versions?.[part] === 'unavailable' ? 'This graphics card cannot run it' : b?.platform === 'windows' && ['gl', 'angle'].includes(s.graphics_api) ? 'Works with DirectX 12 or Vulkan only' : undefined);
const temporalOn = (s, p) => (s.temporal_upscalers || []).includes(s.upscaler) && !tripleOn(s) && !vrOn(s, p);
const dlssUnavailable = (s, b) => (b?.platform === 'windows' && !s.nvidia_rtx && !(s.temporal_upscalers || []).includes('dlss') ? [['dlss', TEMPORAL_LABELS.dlss, 'Needs an NVIDIA RTX card']] : []);
// (what `omsi_cfg::upscaler_files::frame_generation_choices` tells: AMD FSR 3 and NVIDIA DLSS on
// Windows, on DirectX 12 with the vendor's DLLs beside the game, NVIDIA's only with DLSS upscaling;
// Apple MetalFX on a Mac, with MetalFX upscaling)
const generationChoices = (s) => s.frame_generation_choices || [];
const generationOptions = (s, b) => [
  ['off', 'Off'],
  ...(generationChoices(s).includes('fsr') ? [['fsr', fsrName(s, 'frames'), fsrOff(s, b, 'frames')]] : []),
  ...(s.upscaler === 'dlss' ? [['dlss2x', 'NVIDIA DLSS 2x'], ['dlss3x', 'NVIDIA DLSS 3x (RTX 50)'], ['dlss4x', 'NVIDIA DLSS 4x (RTX 50)']].filter((o) => generationChoices(s).includes(o[0])) : []),
  ...(generationChoices(s).includes('metalfx') && s.upscaler === 'metalfx' ? [['metalfx', TEMPORAL_LABELS.metalfx]] : []),
];
const generationOffered = (s, p) => temporalOn(s, p) && generationOptions(s).length > 1;
export const modernOffered = (s, p) => p !== 'macos' && !['gl', 'angle'].includes(s.graphics_api);
const mirrorsStreet = (s, p) => s.graphics === 'modern' && modernOffered(s, p);
const leaveModern = (v, s) => (s.graphics === 'modern' && ['gl', 'angle'].includes(v) ? { graphics: 'classic_plus' } : {});
const generationNeedsDx12 = (s, p) => windows(s, p) && ['vulkan', 'gl', 'angle'].includes(s.graphics_api) && 'Works with DirectX 12 only: choose it in Graphics API';

/** The window sizes the settings offer (`resolution`). */
export const RESOLUTIONS = [
  ['auto', 'Automatic'], ['1280x720', '1280 x 720'], ['1280x800', '1280 x 800 (Steam Deck)'], ['1366x768', '1366 x 768'],
  ['1600x900', '1600 x 900'], ['1920x1080', '1920 x 1080'], ['1920x1200', '1920 x 1200'], ['2560x1440', '2560 x 1440'],
  ['3440x1440', '3440 x 1440 (21:9)'], ['3840x2160', '3840 x 2160'], ['5120x1440', '5120 x 1440 (32:9)'],
];

/** The video memory's choices: all the game holds on the graphics card (textures, meshes,
 * render targets). "Automatic" is nine tenths of the card's own memory and the driver's
 * budget, which the launcher does not know. */
const videoMemory = [
  ['0', 'Automatic'],
  ['1000', '1 GB'], ['1500', '1.5 GB'], ['2000', '2 GB'], ['3000', '3 GB'], ['4000', '4 GB'], ['6000', '6 GB'], ['8000', '8 GB'], ['12000', '12 GB'], ['16000', '16 GB'],
];

/** The pedals' response: softer below 1, stronger above. */
const pedal = (v) => (Math.abs(v - 1) < 0.01 ? t('Normal') : v < 1 ? `${t('Softer')} x${v.toFixed(2)}` : `${t('Stronger')} x${v.toFixed(2)}`);
const vibration = (v) => (v < 0.01 ? t('Off') : Math.abs(v - 1) < 0.01 ? t('Normal') : pct(v));

const headTrackingKeys = ['head_tracking_yaw_sens', 'head_tracking_pitch_sens', 'head_tracking_roll_sens', 'head_tracking_x_sens', 'head_tracking_y_sens', 'head_tracking_z_sens'];
const headTrackingInverts = ['head_tracking_invert_yaw', 'head_tracking_invert_pitch', 'head_tracking_invert_roll', 'head_tracking_invert_x', 'head_tracking_invert_y', 'head_tracking_invert_z'];
/** OMSI's counts of the traffic, 0 to 1000; the far end is no limit (kept as 0), the near one none (-1). */
const most = (key, label, none) => ({ type: 'slider', key, label, min: none ? 0 : 1, max: 1000, step: 1, def: 500, show: (v) => (v === 0 ? 1000 : Math.max(0, v)), store: (v) => (v >= 1000 ? 0 : v < 1 ? -1 : Math.round(v)), format: (v) => String(Math.round(Math.min(v, 1000))) });
const PRIORITY = { 1: '1 (main lines only)', 4: '4 (all lines)' };

const trackSlider = (key, label) => ({ type: 'slider', key, label, min: 0, max: 100, step: 1, def: 100, format: offPct100, store: (v) => Math.min(100, Math.max(0, Math.round(v))) });

// --- the tabs ---------------------------------------------------------------------------

const graphics = {
  id: 'graphics',
  label: 'Graphics',
  cols: [
    {
      title: 'Graphics',
      rows: [
        // the mode first, then the quality presets for it: they set most of what follows
        { type: 'select', key: 'graphics', label: 'Graphics', help: 'Takes effect when the game starts the next time', options: (s, b) => [['classic', 'Classic (as OMSI 2)'], ['classic_plus', 'Classic Plus'], ...(modernOffered(s, b?.platform) ? [['modern', 'Modern']] : [])] },
        { type: 'custom', id: 'preset' },
        { type: 'custom', id: 'questions' },
        { type: 'custom', id: 'optimise' },
        { type: 'select', key: 'msaa', label: 'Anti-aliasing', options: [['1', 'Off'], ['2', '2x MSAA'], ['4', '4x MSAA'], ['8', '8x MSAA']], heavy: (v) => v === '8', when: (s, p) => !temporalOn(s, p) },
        { type: 'select', key: 'upscaler', label: 'Upscaling', unknown: 'default', options: (s, b) => [['default', 'Off'], ['fsr1', 'AMD FSR 1'], ...(s.temporal_upscalers || []).filter((u) => TEMPORAL_LABELS[u]).map((u) => (u === 'fsr' ? [u, fsrName(s, 'upscaling'), fsrOff(s, b, 'upscaling')] : [u, TEMPORAL_LABELS[u]])), ...dlssUnavailable(s, b)], help: (s) => (!(s.temporal_upscalers || []).length ? 'Off: the picture is only enlarged when Render scale is below 100%. Off and AMD FSR 1 change at once.' : (s.temporal_upscalers || []).includes('metalfx') ? 'Off: the picture is only enlarged when Render scale is below 100%. Off and AMD FSR 1 change at once; Apple MetalFX takes the place of the anti-aliasing and the render scale, from the next start' : 'Off: the picture is only enlarged when Render scale is below 100%. Off and AMD FSR 1 change at once; NVIDIA DLSS or AMD FSR take the place of the anti-aliasing and the render scale, on DirectX 12 or Vulkan, from the next start') },
        { type: 'custom', id: 'nvidia_dlss_install', when: (s, p) => windows(s, p) && !!s.nvidia_rtx },
        { type: 'select', key: 'upscale_quality', label: 'Upscaling quality', options: [['native', 'Native'], ['quality', 'Quality'], ['balanced', 'Balanced'], ['performance', 'Performance'], ['ultra_performance', 'Ultra performance']], help: "Native keeps the window's resolution and only smooths the edges; the lower the quality, the smaller the picture is drawn and the higher the frame rate", when: (s, p) => temporalOn(s, p) },
        { type: 'select', key: 'frame_generation', label: 'Frame generation', unknown: 'off', options: generationOptions, help: (s) => (generationChoices(s).includes('metalfx') ? "Shows a generated frame between every two drawn ones: smoother motion for a little more input lag. Needs Apple MetalFX upscaling and works best from 30 drawn frames a second; with V-sync the game draws half the display's rate" : "AMD FSR (any card) or NVIDIA DLSS (with DLSS upscaling; 3x and 4x on an RTX 50) adds generated frames between the drawn ones: smoother motion, slightly more input lag; DirectX 12 only"), off: generationNeedsDx12, when: generationOffered },
        { type: 'select', key: 'fsr_quality', label: 'FSR quality', options: [['ultra', 'Ultra Quality (77%)'], ['quality', 'Quality (67%)'], ['balanced', 'Balanced (59%)'], ['performance', 'Performance (50%)'], ['auto', 'Automatic (keeps the frame rate)'], ['custom', 'Use render scale']], when: (s) => s.upscaler === 'fsr1' },
        { type: 'slider', key: 'fsr_sharpness', label: 'FSR sharpness', help: 'RCAS sharpening strength', min: 0, max: 1, step: 0.05, def: 0.8, store: snap(0.05), format: pct, when: (s) => s.upscaler === 'fsr1' },
        { type: 'slider', key: 'dlss_sharpness', label: 'DLSS sharpness', help: 'How much the picture is sharpened after DLSS; 25 % as before', min: 0, max: 1, step: 0.05, def: 0.25, store: snap(0.05), format: pct, when: (s) => s.upscaler === 'dlss' },
        { type: 'select', key: 'render_scale', label: 'Render scale', help: 'The size the 3D picture is drawn at before it fills the window. Automatic draws it smaller, and so blurrier, while the graphics card cannot hold 40 frames a second; with a frame limit under 50 it stays at full size. 100% is always sharp.', options: [['auto', 'Automatic (lower when slow)'], ['1', '100%'], ['0.85', '85%'], ['0.75', '75%'], ['0.67', '67%'], ['0.5', '50%']], when: (s, p) => !temporalOn(s, p) },
        { type: 'select', key: 'anisotropy', label: 'Anisotropic', options: [['1', 'Off'], ['2', '2x'], ['4', '4x'], ['8', '8x'], ['16', '16x']] },
        // Classic starts as OMSI 2 draws it: sun shadows, ambient occlusion and detail grain off
        { type: 'select', key: 'shadow_size', label: 'Shadow map', options: [['256', '256'], ['512', '512'], ['1024', '1024'], ['2048', '2048'], ['4096', '4096']], when: (s) => !!s.shadows },
        { type: 'toggle', key: 'ssao', label: 'Ambient occlusion', when: (s) => !classic(s) },
        { type: 'toggle', key: 'shadows', label: 'Sun shadows', help: "All graphics modes: the sun's shadows; independent of the quality preset" },
        { type: 'select', key: 'shadow_casters', label: 'Shadows cast by', help: 'Everything solid gives the fullest shadows. Only what casts one in OMSI 2 leaves the shadows to the parts the maker of a bus or an object chose for them.', options: [['all', 'Everything solid'], ['omsi', 'Only what casts one in OMSI 2']], when: (s) => !!s.shadows },
        { type: 'select', key: 'shadow_distance', label: 'Shadow distance', help: 'How far cars, trees and smaller things cast shadows: Normal 140 m, Far and Farthest up to 700 m (coarser there, and a little slower)', options: [['normal', 'Normal'], ['far', 'Far'], ['farthest', 'Farthest']], def: 'normal', when: (s) => !!s.shadows },
        { type: 'toggle', key: 'detail_textures', label: 'Detail texturing up close', when: (s) => !classic(s) },
        { type: 'slider', key: 'brightness', label: 'Brightness', help: 'All graphics modes: how bright the world\'s light is, whatever the map and the weather; 100 % keeps the original look', min: 0, max: 2, step: 0.05, def: 1, format: pct, store: snap(0.05) },
        // (the `[isshadow]` blob under a vehicle is drawn in every mode, Classic included)
        { type: 'toggle', key: 'shadow_blobs', label: "OMSI's shadow meshes (under vehicles)" },
        { type: 'slider', key: 'reflections', label: 'Reflective objects reflect', min: 0, max: 1, step: 0.05, def: 1, format: (v) => (v < 0.005 ? t('Off') : pct(v)), store: snap(0.05), when: (s, p) => !mirrorsStreet(s, p) },
        { type: 'slider', key: 'traffic_headlights', label: 'Traffic headlight brightness', help: 'All graphics modes: other vehicles\' white headlamp glow and beam illumination on the road; does not change the player bus or street lamps.', min: 0, max: 2, step: 0.05, def: 1, format: pct, store: snap(0.05) },
        { type: 'toggle', key: 'traffic_beams', label: 'Other vehicles light the road', help: 'Classic Plus and Modern: the headlamps of the vehicles around you light the road. Off, they only glow, as in Classic, and streets with long queues run faster at night.', def: false, when: mirrorsStreet },
        { type: 'toggle', key: 'traffic_beams_plus', label: 'Other vehicles light the road', help: 'Classic Plus and Modern: the headlamps of the vehicles around you light the road. Off, they only glow, as in Classic, and streets with long queues run faster at night.', def: false, when: (s, p) => !classic(s) && !mirrorsStreet(s, p) },
        { type: 'toggle', key: 'own_beams', label: 'Stronger headlights on your bus', help: 'Classic Plus and Modern: each headlamp of your bus lights the road brighter and further than in OMSI 2. Off, your bus has the headlights of OMSI 2.', def: false, when: (s) => !classic(s) },
        { type: 'select', key: 'rain_quality', label: 'Rain quality', options: [['high', 'High'], ['medium', 'Medium'], ['low', 'Low (as OMSI 2)']] },
        { type: 'select', key: 'vehicle_smoke', label: 'Vehicle smoke', options: [['all', 'All vehicles'], ['player', 'Player only'], ['off', 'Off']], help: 'Controls the vehicles\' smoke particles, not scenery effects or glowing particles.' },
        // (the wet roads' reflections need these on, but in Modern)
        { type: 'select', key: 'puddles', label: 'Puddles', options: [['high', 'High'], ['low', 'Low'], ['off', 'Off']], when: (s, p) => mirrorsStreet(s, p) || Number(s.reflections ?? 1) > 0.005 },
        { type: 'select', key: 'window_reflections', label: 'Dynamic reflections', options: [['high', 'High'], ['medium', 'Medium'], ['low', 'Low']], heavy: (v) => v === 'high', help: 'Modern graphics: the windows of the nearest bus mirror the street, the vehicles and the people. Higher levels are sharper and cost more.', when: mirrorsStreet },
        { type: 'toggle', key: 'interior_reflections', label: 'Interior reflections', help: 'Modern graphics: the windows of your bus softly mirror its inside, most of all at night with the lights on: the seats, the poles and you.', when: mirrorsStreet },
        { type: 'toggle', key: 'hide_driver_reflection', label: 'Hide the driver in the reflections', help: 'Modern graphics: leaves your driver out of what the windows of your bus mirror of its inside. The driver is still seen everywhere else.', def: false, when: (s, p) => mirrorsStreet(s, p) && s.interior_reflections !== false },
        { type: 'toggle', key: 'windy_trees', label: 'Windy trees' },
      ],
    },
    {
      title: 'Display',
      rows: [
        { type: 'toggle', key: 'fullscreen', label: 'Fullscreen' },
        { type: 'select', key: 'fullscreen_resolution', label: 'Fullscreen resolution', options: RESOLUTIONS, help: 'Draws the 3D view at this size and scales it to the screen without changing the display resolution; applies at once', when: (s, p) => p === 'macos' },
        { type: 'select', key: 'resolution', label: 'Window size', options: RESOLUTIONS },
        { type: 'toggle', key: 'hud_safe_area', label: '16:9 HUD safe area', help: 'Centre the interface in a 16:9 area in very wide windows; off: OMSI 2\'s interface, anchored to the window edges' },
        { type: 'toggle', key: 'vsync', label: 'V-sync' },
        { type: 'toggle', key: 'sim_thread', label: 'Simulation on its own thread' },
        { type: 'select', key: 'max_fps', label: 'Frame limit', help: 'Screen refresh rate draws as many frames as your screen can show, 144 on a 144 Hz screen; more would only heat the graphics card. Unlimited is for measuring.', options: [['0', 'Screen refresh rate'], ['30', '30 fps'], ['45', '45 fps'], ['60', '60 fps'], ['120', '120 fps'], ['144', '144 fps'], ['165', '165 fps'], ['180', '180 fps'], ['240', '240 fps'], ['360', '360 fps'], ['1000', 'Unlimited']] },
        // (a Mac has Metal only; ANGLE is Windows' path for a chip with none of the others)
        { type: 'select', key: 'graphics_api', label: 'Graphics API', options: [['auto', 'Automatic'], ['vulkan', 'Vulkan'], ['dx12', 'DirectX 12'], ['gl', 'OpenGL'], ['angle', 'DirectX 11 (older graphics cards)']], with: leaveModern, when: windows },
        { type: 'select', key: 'graphics_api', label: 'Graphics API', options: [['auto', 'Automatic'], ['vulkan', 'Vulkan'], ['gl', 'OpenGL']], with: leaveModern, when: (s, p) => p !== 'windows' && p !== 'macos' },
        { type: 'section', title: 'World & memory' },
        { type: 'select', key: 'neighbour_tiles', label: 'Neighbour tiles', options: Array.from({ length: 20 }, (_, i) => [String(i + 1), String(i + 1)]), heavy: (v) => Number(v) >= 4 },
        { type: 'select', key: 'max_obj_dist', label: 'Object distance', options: [['300', '300 m'], ['500', '500 m'], ['750', '750 m'], ['900', '900 m'], ['1500', '1500 m'], ['3000', '3000 m']], heavy: (v) => Number(v) >= 1500 },
        { type: 'select', key: 'min_obj_size', label: 'Small objects', options: [['0.005', 'All'], ['0.013', 'Normal'], ['0.02', 'Fewer (faster)'], ['0.03', 'Few (fastest)']] },
        { type: 'select', key: 'mirror_size', label: 'Mirrors', options: [['0', 'Off'], ['128', 'Low (128)'], ['256', 'Normal (256)'], ['512', 'High (512)'], ['1024', 'Very high (1024)']] },
        { type: 'select', key: 'mirror_refresh', label: 'Bus mirror refresh', options: [['off', 'None (frozen picture)'], ['eco', 'Economical'], ['full', 'Full'], ['every', 'Every frame (smoothest)']], heavy: (v, s) => v === 'every' && String(s.mirror_size) !== '0' },
        { type: 'toggle', key: 'mirror_hud_every_frame', label: 'Mirror panels every frame' },
        { type: 'toggle', key: 'mirror_hud_blinkers', label: 'Mirror panels with the indicators', help: 'The mirror panels in the cab (Ctrl+M) appear only while an indicator flashes: the left one shows the left mirror, the right one the right mirror, the hazard lights all of them' },
        { type: 'toggle', key: 'mirror_shadows', label: 'Shadows in the mirrors' },
        { type: 'toggle', key: 'mirror_particles', label: 'Smoke and spray in the mirrors' },
        { type: 'select', key: 'video_memory', label: 'Video memory', options: videoMemory, help: 'Everything the game keeps on the graphics card: textures, models and the picture itself. Automatic is nine tenths of the card.' },
        { type: 'toggle', key: 'texture_vram_saver', label: 'Lower texture quality to save video memory', help: 'On: when the graphics card runs short of memory, textures are made blurrier to make room. Turning it on can avoid running out of video memory on small graphics cards, at the cost of blurry textures. Off: textures always keep their full quality.' },
        { type: 'toggle', key: 'texture_compression', label: 'Compress textures on loading', help: 'Textures an add-on brings uncompressed are compressed while loading, where the picture stays close to the original. They take less video memory. Best left on.' },
        // (off: block formats decoded on loading, for a driver that mishandles them)
        { type: 'toggle', key: 'gpu_texture_compression', label: 'Keep already compressed textures compressed', help: 'Most textures of OMSI 2 come compressed (DXT) and the graphics card reads them as they are. Turn it off only if textures look broken: they then take 4 to 8 times the video memory.' },
        { type: 'section', title: 'Profiles' },
        { type: 'custom', id: 'profiles' },
      ],
    },
  ],
};

const driving = {
  id: 'driving',
  label: 'Driving',
  cols: [
    {
      title: 'Keyboard & mouse',
      rows: [
        { type: 'select', key: 'drive_keys', label: 'Driving keys', options: [['omsi', "OMSI 2's keys"], ['simple', 'W A S D + arrows'], ['wasd', 'W A S D only'], ['arrows', 'Arrow keys only']] },
        { type: 'toggle', key: 'steering_linear', label: "Steering linearity (keys at OMSI's steady pace)" },
        { type: 'toggle', key: 'old_steering', label: 'Old Steering (the wheel stays, turn it back yourself)' },
        { type: 'toggle', key: 'red_steer_spd', label: "Dynamic steering (slower keys at speed, OMSI's redSteerSpd)" },
        { type: 'slider', key: 'mouse_sens', label: 'Mouse steering sensitivity (O)', min: 0.1, max: 3, step: 0.05, def: 1, format: omsiPct, store: r2 },
        { type: 'slider', key: 'mouse_pedal_strength', label: 'Mouse pedal strength', min: 0.5, max: 2, step: 0.05, def: 1, format: omsiPct, store: r2 },
        { type: 'toggle', key: 'mouse_smooth', label: 'Smooth mouse steering (off: the wheel follows the cursor at once, as in OMSI)' },
        { type: 'toggle', key: 'mouse_pedals', label: 'The mouse works the pedals', help: 'Up the throttle, down the brake, as in OMSI; off: the mouse only steers, the pedals stay on the keys' },
        { type: 'toggle', key: 'mouse_hold', label: "Hold the cursor while the mouse steers (off: the system's crosshair, kept inside the window whose edges are the lock; Windows, Linux)" },
        { type: 'toggle', key: 'mouse_right_off', label: 'A right click ends the mouse steering (as in OMSI)' },
        { type: 'toggle', key: 'blinker_cancel', label: "Indicators cancel themselves (as the bus's script does)" },
        { type: 'toggle', key: 'brake_hold', label: 'The keyboard brake stays on until the throttle (as in OMSI)' },
        { type: 'slider', key: 'key_pedal_speed', label: 'Pedal keys speed (100 % = OMSI)', min: 0.25, max: 2, step: 0.05, def: 1, format: omsiPct, store: r2 },
        { type: 'toggle', key: 'auto_clutch', label: 'Automatic clutch (manual gearboxes)' },
        { type: 'toggle', key: 'auto_shift', label: 'Automated manual gearbox (shifts a manual gearbox for you by the engine speed)' },
        { type: 'button', label: 'Change the keys', icon: 'keyboard', controls: 0 },
      ],
    },
    {
      title: 'Game controllers',
      rows: [
        { type: 'button', label: 'Set up a wheel or pedals', icon: 'gamepad', controls: 1 },
        { type: 'section', title: 'Wheel and pedals' },
        // the wheel's own rotation, and how much of it is the bus's full lock (a real bus:
        // about two and a half turns)
        { type: 'slider', key: 'wheel_range', label: 'Wheel rotation', min: 180, max: 2880, step: 10, def: 900, format: deg, store: round },
        { type: 'slider', key: 'wheel_lock', label: 'Full lock at', min: 0, max: 2880, step: 10, def: 0, format: (v) => (v < 45 ? t('OMSI') : deg(v)), store: (v) => (v < 45 ? 0 : Math.round(v)) },
        { type: 'toggle', key: 'cab_wheel_sync', label: '1:1 steering wheel', help: "The steering wheel in the cab turns degree for degree with your own wheel, in every bus. Set the wheel rotation above to what yours really turns." },
        { type: 'slider', key: 'pedal_throttle', label: 'Throttle pedal strength', min: 0.5, max: 2, step: 0.05, def: 1, format: pedal, store: r2 },
        { type: 'slider', key: 'pedal_brake', label: 'Brake pedal strength', min: 0.5, max: 2, step: 0.05, def: 1, format: pedal, store: r2 },
        { type: 'toggle', key: 'momentary_gears', label: 'H-pattern shifter: return to neutral when the gear is released' },
        { type: 'toggle', key: 'arrows_switch_cams', label: 'Arrow keys switch the cameras with a wheel too (no glance)' },
        { type: 'toggle', key: 'arrow_look_stays', label: 'The arrows\' view stays', help: 'With a wheel and the arrows turning the head (Arrows switch the cameras off): the view stays where they leave it, as with the mouse, instead of coming back to the road', when: (s) => !s.arrows_switch_cams },
        { type: 'toggle', key: 'ctrl_background', label: 'Keep driving in the background' },
        { type: 'section', title: 'Gamepad' },
        { type: 'select', key: 'pad_type', label: 'Gamepad type', options: [['auto', 'Automatic'], ['xbox', 'Xbox'], ['ps4', 'PlayStation 4'], ['ps5', 'PlayStation 5']] },
        { type: 'toggle', key: 'pad_buttons', label: 'Default gamepad buttons (indicators, doors, views, gears, menu, pause)' },
        { type: 'slider', key: 'pad_steer_speed', label: 'Stick steering speed', min: 0.8, max: 5, step: 0.1, def: 2, format: (v) => `${v.toFixed(1)} s`, store: r1 },
        { type: 'slider', key: 'pad_steer_smooth', label: 'Stick steering smoothing', min: 0, max: 300, step: 10, def: 120, format: offMs, store: round },
        { type: 'slider', key: 'pad_deadzone', label: 'Stick dead zone', min: 0, max: 0.4, step: 0.01, def: 0.08, format: (v) => `${(v * 100).toFixed(0)} %`, store: r2 },
        { type: 'toggle', key: 'pad_steer_linear', label: 'Stick steers like a wheel (a wheel seen as a gamepad)' },
        { type: 'section', title: 'Force feedback' },
        { type: 'toggle', key: 'ff_enabled', label: 'Force feedback and vibration', help: "Off: the game sends the wheel no forces; any resistance left comes from the wheel's own driver software (for example the centre spring in Logitech G HUB)" },
        { type: 'toggle', key: 'ff_invert', label: 'Invert force feedback by default' },
        { type: 'note', text: 'Wheels with a saved direction use their own setting under Controls → Game controllers.' },
        // what the wheel feels all the time: the road's grain, the engine's buzz, and how
        // long a jolt eases away
        { type: 'slider', key: 'ff_road_vib', label: 'Road texture vibration', min: 0, max: 4, step: 0.05, def: 1, format: vibration, store: (v) => Math.round(v * 20) / 20 },
        { type: 'slider', key: 'ff_impact_vib', label: 'Impact vibration', help: 'Strength of jolts from potholes and kerbs, independent of road texture', min: 0, max: 4, step: 0.05, def: 1, format: vibration, store: (v) => Math.round(v * 20) / 20 },
        { type: 'slider', key: 'ff_engine_vib', label: 'Engine vibration', help: 'The running engine buzzes in the wheel, felt even at a standstill', min: 0, max: 4, step: 0.05, def: 1, format: vibration, store: (v) => Math.round(v * 20) / 20 },
        { type: 'slider', key: 'ff_fade', label: 'Vibration fade-out', min: 0, max: 1.5, step: 0.05, def: 0.28, format: (v) => (v < 0.01 ? t('Off') : `${Math.round(v * 1000)} ms`), store: r2 },
        { type: 'button', label: 'Reset wheel settings', icon: 'refresh', patch: () => ({ wheel_range: 900, wheel_lock: 0, cab_wheel_sync: false, ff_invert: false, ff_enabled: true, ff_road_vib: 1, ff_impact_vib: 1, ff_engine_vib: 1, ff_fade: 0.28 }) },
      ],
    },
  ],
};

const camera = {
  id: 'camera',
  label: 'Camera',
  cols: [
    {
      title: "Driver's view",
      rows: [
        // the driver's eye, moved from the bus's own camera
        { type: 'section', title: 'Seat position' },
        { type: 'slider', key: 'seat_y', label: 'Seat forward / back', min: -0.6, max: 0.6, step: 0.01, def: 0, format: (v) => signed(v * 100, ' cm'), store: r2 },
        { type: 'slider', key: 'seat_z', label: 'Seat up / down', min: -0.6, max: 0.6, step: 0.01, def: 0, format: (v) => signed(v * 100, ' cm'), store: r2 },
        { type: 'slider', key: 'seat_x', label: 'Seat right / left', min: -0.6, max: 0.6, step: 0.01, def: 0, format: (v) => signed(v * 100, ' cm'), store: r2 },
        { type: 'slider', key: 'seat_pitch_deg', label: 'Head pitch', min: -45, max: 45, step: 1, def: 0, format: (v) => signed(v, '°'), store: round },
        { type: 'button', label: 'Reset the seat position', icon: 'refresh', patch: () => ({ seat_x: 0, seat_y: 0, seat_z: 0, seat_pitch_deg: 0 }) },
        // (three screens have a field of view of their own, unless the headset draws)
        { type: 'slider', key: (s) => (s.triple_screen && !s.vr ? 'triple_fov_deg' : 'fov'), label: 'Field of view', min: 0, max: 120, step: 1, def: 0, format: (v) => (v < 20 ? t('Default') : deg(v)), store: (v) => (v < 20 ? 0 : Math.round(v)) },
        { type: 'slider', key: 'look_sens', label: 'Mouse look sensitivity', min: 0.1, max: 2, step: 0.05, def: 1, format: omsiPct, store: r2 },
        { type: 'toggle', key: 'right_stick_look', label: 'Right stick turns the view' },
        { type: 'slider', key: 'look_smoothing_ms', label: 'Smooth the mouse look', min: 0, max: 200, step: 10, def: 0, format: offMs, store: round },
        { type: 'section', title: 'Head movement' },
        { type: 'toggle', key: 'steer_look', label: "Driver's view turns with the steering" },
        { type: 'slider', key: 'steer_look_angle', label: 'Steering view angle', min: 0, max: 60, step: 1, def: 30, format: deg },
        { type: 'slider', key: 'steer_look_response', label: 'Steering view response', min: 0.05, max: 1, step: 0.05, def: 0.25, format: (v) => `${(v * 1000).toFixed(0)} ms` },
        { type: 'toggle', key: 'head_movement', label: 'Head moves with the bus' },
        { type: 'toggle', key: 'driverview_smooth', label: 'Camera glides between viewpoints' },
        { type: 'toggle', key: 'alt_view', label: 'Right mouse button turns the view, Shift+right zooms (off: right zooms as in OMSI, the wheel button turns)' },
        { type: 'select', key: 'mirror_hud', label: 'Mirror panels on the screen', options: [['0', 'Off'], ['2', 'Left mirror'], ['1', 'Right mirror'], ['3', 'Left and right'], ['7', 'Left, right and front']] },
        { type: 'toggle', key: 'precision_zoom', label: 'Precision mouse zoom (FOV curve instead of the linear way)' },
        { type: 'slider', key: 'zoom_hold_amount', label: 'Zoom on a key', help: 'How far the view zooms while the zoom key is held (Controls: Zoom while held)', min: 0.2, max: 0.8, step: 0.05, def: 0.5, format: (v) => `${+(1 / v).toFixed(2)}x` },
        { type: 'toggle', key: 'zoom_hold_latch', label: 'Zoom key stays', help: 'One press zooms in, the next zooms out; off: only while the key is held' },
        { type: 'toggle', key: 'others_detail', label: "Draw other players' buses in less detail when far away", help: "Multiplayer: beyond 120 m, and whenever the frame rate is under 20, other players' buses keep their body but lose the driver figures and destination displays nobody reads from there; they come back in full over 26 fps" },
        { type: 'toggle', key: 'flashlight_cursor', label: 'Flashlight follows the cursor', help: 'With the cursor free (on foot, or in the cab while the mouse does not steer) the flashlight lights where it points; otherwise straight ahead' },
      ],
    },
    {
      title: 'Outside views',
      rows: [
        { type: 'toggle', key: 'driver', label: 'Driver at the wheel (outside views)' },
        { type: 'section', title: 'Head tracking' },
        { type: 'toggle', key: 'head_tracking', label: 'Head tracking (native TrackIR / OpenTrack)' },
        // (a Tobii eye tracker read natively, Windows only; "Automatic" takes opentrack while it sends)
        { type: 'select', key: 'head_tracking_source', label: 'Head tracking with', options: [['auto', 'Automatic'], ['tobii', 'Tobii eye tracker'], ['opentrack', 'opentrack (UDP 4242)']], when: (s) => s.head_tracking },
        { type: 'toggle', key: 'tobii_edges', label: "Look further at the screen's edges (Tobii)", when: (s) => s.head_tracking && s.head_tracking_source !== 'opentrack' },
        // (percent per axis: 0 switches an axis off, 100 is 1:1)
        { type: 'section', title: 'Rotation' },
        trackSlider('head_tracking_yaw_sens', 'Yaw sensitivity (left / right)'),
        trackSlider('head_tracking_pitch_sens', 'Pitch sensitivity (up / down)'),
        trackSlider('head_tracking_roll_sens', 'Roll sensitivity'),
        { type: 'toggle', key: 'head_tracking_invert_yaw', label: 'Invert yaw' },
        { type: 'toggle', key: 'head_tracking_invert_pitch', label: 'Invert pitch' },
        { type: 'toggle', key: 'head_tracking_invert_roll', label: 'Invert roll' },
        { type: 'section', title: 'Position' },
        trackSlider('head_tracking_x_sens', 'X sensitivity (left / right)'),
        trackSlider('head_tracking_y_sens', 'Y sensitivity (up / down)'),
        trackSlider('head_tracking_z_sens', 'Z sensitivity (forward / back)'),
        { type: 'toggle', key: 'head_tracking_invert_x', label: 'Invert X' },
        { type: 'toggle', key: 'head_tracking_invert_y', label: 'Invert Y' },
        { type: 'toggle', key: 'head_tracking_invert_z', label: 'Invert Z' },
        // (15 %, not the 100 % a new file starts with: as the old page reset them)
        { type: 'button', label: 'Reset head-tracking axes', icon: 'refresh', patch: () => Object.fromEntries([...headTrackingKeys.map((k) => [k, 15]), ...headTrackingInverts.map((k) => [k, false])]) },
        { type: 'section', title: 'Triple screen' },
        { type: 'toggle', key: 'triple_screen', label: 'Three screen projections' },
        { type: 'toggle', key: 'triple_span', label: 'Span three monitors at startup' },
        { type: 'toggle', key: 'triple_hud_center', label: 'HUD on centre screen' },
        { type: 'note', text: 'Three equal screens in a horizontal row. OpenXR takes priority.', when: tripleOn },
        { type: 'slider', key: 'triple_width_mm', label: 'Visible width of one panel', min: 200, max: 2000, step: 10, def: 600, format: mm, when: tripleOn },
        // (a new distance gives the field of view back to the geometry)
        { type: 'slider', key: 'triple_distance_mm', label: 'Eye to centre screen', min: 200, max: 3000, step: 10, def: 650, format: mm, also: { triple_fov_deg: 0 }, when: tripleOn },
        { type: 'slider', key: 'triple_bezel_mm', label: 'Both frames at each join', min: 0, max: 100, step: 1, def: 0, format: mm, when: tripleOn },
        { type: 'slider', key: 'triple_left_angle_deg', label: 'Left screen inward angle', min: 0, max: 90, step: 1, def: 45, format: deg, when: tripleOn },
        { type: 'slider', key: 'triple_right_angle_deg', label: 'Right screen inward angle', min: 0, max: 90, step: 1, def: 45, format: deg, when: tripleOn },
        { type: 'slider', key: 'triple_eye_height_mm', label: 'Eye above screen centre', min: -500, max: 500, step: 1, def: 0, format: mm, when: tripleOn },
        // (OpenXR is built into the Windows game only)
        { type: 'section', title: 'Virtual reality', when: windows },
        { type: 'toggle', key: 'vr', label: 'Use OpenXR headset', when: windows },
        { type: 'select', key: 'vr_scale', label: 'Eye resolution', options: [['0.5', '50%'], ['0.65', '65%'], ['0.8', '80%'], ['1', '100%']], when: vrOn },
        { type: 'select', key: 'vr_head_smoothing_ms', label: 'Head tracking smoothing', options: [['0', 'Off'], ['5', '5 ms'], ['10', '10 ms'], ['20', '20 ms'], ['30', '30 ms']], when: vrOn },
        { type: 'select', key: 'vr_mirror_rate', label: 'Bus mirror refresh', options: [['0', 'Off'], ['8', '8/s'], ['16', '16/s'], ['24', '24/s'], ['32', '32/s'], ['48', '48/s'], ['60', '60/s'], ['90', '90/s'], ['120', '120/s'], ['180', '180/s'], ['240', '240/s'], ['360', '360/s'], ['-1', 'Every frame']], when: vrOn },
        { type: 'note', text: 'The rate is shared by all bus mirrors. Higher rates can reduce game FPS.', when: vrOn },
        { type: 'toggle', key: 'vr_desktop_mirror', label: 'Show headset picture on monitor', when: vrOn },
        // (the VR keys head the Controls page's game list)
        { type: 'button', label: 'Change the VR keys', icon: 'keyboard', controls: 0, when: vrOn },
      ],
    },
  ],
};

const vol = (key, label, def, when, max = 1) => ({ type: 'slider', key, label, min: 0, max, step: 0.01, def, format: pct, store: r2, ...(when ? { when } : {}) });

const sound = {
  id: 'sound',
  label: 'Sound',
  cols: [
    {
      title: 'Volume',
      rows: [
        vol('volume', 'Volume', 0.6),
        vol('vol_announce', 'Announcements', 1),
        vol('vol_own_bus', 'Own bus', 1),
        vol('vol_radio', 'Radio', 1),
        vol('vol_ai', 'Traffic', 1),
        vol('vol_scenery', 'Surroundings', 1),
        { type: 'slider', key: 'sound_maxcount', label: 'Sounds at once', min: 100, max: 2000, step: 25, def: 200, format: (v) => String(Math.round(v)), store: round, help: "How many sound entries play at once, counted from the nearest vehicles and objects outwards (OMSI 2's sound count). The rest stay silent. It never goes under what the vehicle you drive needs" },
        { type: 'toggle', key: 'doppler', label: 'Doppler effect' },
        { type: 'toggle', key: 'ambient', label: 'Ambience (places, weather, nature, town)' },
        vol('vol_ambient', 'Ambience volume', 0.8),
        { type: 'select', key: 'pax_voices', label: 'Passenger voices', options: [['all', 'Greetings and tickets'], ['tickets', 'Only the ticket asked for'], ['off', 'Silent']] },
        // the bus radio's own sound (all off at first)
        vol('radio_speaker', 'Radio: small speaker', 0),
        vol('radio_hiss', 'Radio: FM hiss', 0),
        vol('radio_dropouts', 'Radio: signal dropouts', 0),
        // voice chat in multiplayer (off until switched on; the microphone is used with a talk key held)
        { type: 'section', title: 'Voice chat in multiplayer' },
        { type: 'toggle', key: 'voice_enabled', label: 'Voice chat', help: 'Hold a talk key to speak: Nearby (V) is heard by players close to you, Radio (B) by everybody in the session. The keys are in Controls. The system asks for the microphone the first time. Nothing is recorded or stored; the microphone is used only while a talk key is held (or always, in the open mode).' },
        { type: 'select', key: 'voice_mode', label: 'Microphone', options: [['ptt', 'Push to talk'], ['open', 'Open microphone (nearby)']], when: (s) => !!s.voice_enabled },
        { type: 'slider', key: 'voice_mic_gain', label: 'Microphone gain', min: 0, max: 4, step: 0.1, def: 1, format: pct, store: r1, when: (s) => !!s.voice_enabled },
        { type: 'slider', key: 'voice_threshold_db', label: 'Open microphone: speech threshold', min: -80, max: -10, step: 1, def: -45, format: (v) => `${v.toFixed(0)} dB`, store: round, when: (s) => !!s.voice_enabled && s.voice_mode === 'open' },
        vol('voice_volume', 'Voices: volume', 1, (s) => !!s.voice_enabled, 2),
        vol('voice_volume_nearby', 'Voices: nearby players', 1, (s) => !!s.voice_enabled, 2),
        vol('voice_volume_radio', 'Voices: radio', 1, (s) => !!s.voice_enabled, 2),
        { type: 'slider', key: 'voice_range', label: 'Nearby voice range when you host', min: 10, max: 300, step: 5, def: 75, format: (v) => `${v.toFixed(0)} m`, store: round, when: (s) => !!s.voice_enabled },
        { type: 'toggle', key: 'voice_talker_list', label: 'Show who is talking', when: (s) => !!s.voice_enabled },
        { type: 'toggle', key: 'voice_all_off', label: "Everybody else's voice chat off", help: 'Single players are muted in the pause menu, under Players.', when: (s) => !!s.voice_enabled },
      ],
    },
    {
      title: 'Radio stations',
      rows: [
        { type: 'note', text: "A radio's station button n plays the n-th station, a cassette player the first; Shift+R steps through them. An address is an MP3, AAC or Ogg stream or an .m3u/.pls playlist." },
        { type: 'custom', id: 'radio' },
      ],
    },
  ],
};

const gameplay = {
  id: 'gameplay',
  label: 'Gameplay',
  cols: [
    {
      title: 'Passengers',
      rows: [
        { type: 'select', key: 'boarding', label: 'Boarding', options: [['auto', 'Pay and take the ticket'], ['pay', 'The driver sells the ticket'], ['walk', 'Just walk in']] },
        { type: 'toggle', key: 'rear_door_boarding', label: 'Rear door boarding', help: 'Passengers get in at the rear and middle doors too: each walks to the nearest door on their side of the bus and asks for it, instead of queueing at the front. Open that door as usual (its key, all doors, or the door release)' },
        { type: 'select', key: 'pax_entry_doors', label: 'Entry doors', options: [['as_bus', 'As the bus says'], ['first', 'Front door only'], ['first_two', 'First two doors'], ['last', 'Rear door only']] },
        { type: 'toggle', key: 'pax_board_when_stopped', label: 'Passengers wait for open doors' },
        { type: 'toggle', key: 'pax_board_at_standstill', label: 'Passengers set off once the bus stands still', help: 'With Passengers wait for open doors: they walk up as soon as the bus has stopped, while you open the doors, instead of waiting until a door is open', when: (s) => !!s.pax_board_when_stopped },
        { type: 'toggle', key: 'pax_no_ticket', label: 'Pay without a ticket' },
        { type: 'slider', key: 'pax_late_tolerance_min', label: 'Accepted lateness', min: 0, max: 30, step: 1, def: 5, format: (v) => `${v} min` },
        { type: 'select', key: 'pax_free_drive', label: 'Stops fill up in free drive', options: [['auto', 'Auto'], ['on', 'Always'], ['off', 'Only for due trips']] },
        { type: 'slider', key: 'standing_chance', label: 'Standing passengers', min: 0, max: 100, step: 1, def: 5, format: (v) => `${Math.round(v)}%`, store: round },
        { type: 'toggle', key: 'exact_fare', label: 'Passengers pay the exact fare' },
        { type: 'toggle', key: 'pax_bad_driving', label: 'Passengers react to bad driving' },
        { type: 'toggle', key: 'passenger_connections', label: 'Passenger connections between lines', help: 'Optional onward trips in single player only; disabled in multiplayer' },
        { type: 'slider', key: 'passenger_transfer_percent', label: 'Connection chance', min: 0, max: 100, step: 5, def: 20, format: (v) => `${v}%`, when: (s) => !!s.passenger_connections },
        { type: 'toggle', key: 'passenger_mass', label: 'Passengers add weight to the bus', help: "Each rider's weight, from their .hum file, is added to the bus where they sit or stand: a full bus pulls away, brakes and climbs as the heavier vehicle it is; off, the bus weighs what its file says" },
        { type: 'slider', key: 'passenger_weight_kg', label: 'Passenger weight', help: 'For passengers whose file gives no weight; default 75 kg', min: 40, max: 120, step: 5, def: 75, format: (v) => `${v} kg`, when: (s) => !!s.passenger_mass },
        { type: 'toggle', key: 'pax_short_rides_stand', label: 'Short rides stand by a door', help: 'Passengers with no set stop who ride only a few kilometres take a free standing place near an exit rather than a seat' },
        { type: 'toggle', key: 'ibis_auto_stop', label: 'IBIS stop follows the duty' },
        { type: 'toggle', key: 'auto_announce', label: 'Arrival announcements at the stop', help: 'On depot files that keep two recordings per stop (the Chinese maps), the arrival one is played as the bus reaches the stop: the IBIS\'s next stop key, pressed as the driver would' },
        { type: 'slider', key: 'pax_density', label: 'How many passengers', min: 0, max: 2, step: 0.1, def: 1, format: pct, store: r2 },
        { type: 'toggle', key: 'get_up', label: 'Ability to get up (Ctrl+Shift+G)' },
        { type: 'toggle', key: 'full_tank', label: 'Start with a full tank' },
        { type: 'toggle', key: 'refuel_anywhere', label: 'Refuel anywhere', help: 'Refuel and wash the bus away from a petrol station or depot, after a question; off, as in OMSI 2' },
        { type: 'toggle', key: 'trip_summary', label: 'Trip summary' },
        { type: 'section', title: 'Traffic' },
        { type: 'slider', key: 'ai_unsched_factor', label: 'Amount of traffic', min: 0, max: 300, step: 1, def: 100, format: (v) => `${Math.round(v)}%`, store: round },
        most('ai_max_random', 'Maximum cars', true),
        most('ai_max_scheduled', 'Timetable vehicles', false),
        { type: 'slider', key: 'ai_priority_scheduled', label: 'Schedule priority', min: 1, max: 4, step: 1, def: 4, format: (v) => (PRIORITY[v] ? t(PRIORITY[v]) : String(v)), store: round },
        { type: 'slider', key: 'ai_parked_percent', label: 'Parked cars', min: 0, max: 100, step: 1, def: 50, format: (v) => `${Math.round(v)}%`, store: round },
        // (OMSI's AIMaxHumans, #2087)
        { type: 'slider', key: 'ai_max_humans', label: 'People at once', min: 1, max: 1000, step: 1, def: 250, format: (v) => String(Math.round(v)), store: round },
        { type: 'toggle', key: 'ai_reduced_list', label: 'Reduced AI list' },
      ],
    },
    {
      // OMSI's own options (options.cfg)
      title: 'Simulation',
      rows: [
        { type: 'select', key: 'maintenance', label: 'Maintenance', options: [['0', 'Infinite (no wear)'], ['1', 'Very bad'], ['2', 'Bad'], ['3', 'Normal'], ['4', 'Good']] },
        { type: 'toggle', key: 'collision_vehicles', label: 'Collisions with vehicles' },
        { type: 'toggle', key: 'collision_objects', label: 'Collisions with objects (walls, poles)' },
        { type: 'toggle', key: 'collision_pedestrians', label: 'Collisions with people' },
        { type: 'toggle', key: 'realistic_damage', label: 'Realistic damage' },
        { type: 'toggle', key: 'use_real_time', label: 'Start at the real time' },
        { type: 'toggle', key: 'use_real_date', label: "Start on today's date" },
        { type: 'toggle', key: 'use_real_year', label: "Keep today's year, even outside the map's years", when: (s) => s.use_real_date },
        // the game's clock follows this device's (the host's in multiplayer)
        { type: 'toggle', key: 'time_sync', label: 'Sync the clock with the real time (locks the time)' },
        // the weather follows the METAR report of the airport nearest the map
        { type: 'toggle', key: 'metar_sync', label: 'Sync the weather with METAR (locks the weather)' },
        // (in multiplayer the host's or the server's speed counts)
        { type: 'select', key: 'time_speed', label: 'Time speed (not in multiplayer or with the real-time sync)', options: [['1', 'Real time'], ['2', 'x2'], ['4', 'x4'], ['8', 'x8'], ['15', 'x15'], ['30', 'x30']] },
      ],
    },
  ],
};

const general = {
  id: 'general',
  label: 'General',
  cols: [
    {
      title: 'Interface & online',
      rows: [
        { type: 'custom', id: 'theme' },
        { type: 'custom', id: 'launcher_layout' },
        { type: 'custom', id: 'launcher_size', help: 'Grows with the window; this sets how big it is' },
        { type: 'select', key: 'units', label: 'Units', options: [['metric', 'Metric (km/h, km, °C)'], ['uk', 'British (mph, miles, yards, °C)'], ['us', 'American (mph, miles, feet, °F)']] },
        { type: 'select', key: 'time_format', label: 'Time format', options: [['24h', '24-hour'], ['12h', '12-hour (AM/PM)']] },
        { type: 'select', key: 'language', label: 'Language', raw: true, options: (s, boot) => (boot?.languages || []).map((l) => [l.code, l.name]) },
        // (texts nobody has translated: translated on this machine)
        { type: 'toggle', key: 'machine_translation', label: 'Translate the remaining texts automatically (offline, downloads 620 MB once)' },
        { type: 'toggle', key: 'launcher_rest', label: 'The launcher rests while a game runs (gives the graphics card to the game)' },
        { type: 'toggle', key: 'launcher_minimise', label: 'Minimise the launcher while a game runs', help: 'The window comes back when the game ends.' },
        { type: 'toggle', key: 'discord_status', label: 'Discord Rich Presence', help: 'Shows the launcher or your map, bus, line and multiplayer status in Discord.' },
        { type: 'toggle', key: 'discord_map', label: 'Discord: the map', when: (s) => s.discord_status === true },
        { type: 'toggle', key: 'discord_bus', label: 'Discord: the bus', when: (s) => s.discord_status === true },
        { type: 'toggle', key: 'discord_line', label: 'Discord: the line and tour', when: (s) => s.discord_status === true },
        { type: 'toggle', key: 'discord_stop', label: 'Discord: the next stop and the delay', when: (s) => s.discord_status === true },
        { type: 'toggle', key: 'discord_players', label: 'Discord: multiplayer and the number of players', when: (s) => s.discord_status === true },
        { type: 'toggle', key: 'discord_buttons', label: 'Discord: buttons to the website and the community', when: (s) => s.discord_status === true },
        { type: 'toggle', key: 'disable_plugins', label: 'Disable plugins', help: 'Starts the next game without Lua or legacy OMSI plugins, including vehicle plugins. Plugin features will be unavailable. Normal bus scripts still run.' },
        // (larger for those who find the texts hard to read, smaller for more of the picture)
        { type: 'slider', key: 'ui_scale', label: 'Game interface size', min: 0.5, max: 2, step: 0.05, def: 1, format: pct, store: r2 },
        { type: 'toggle', key: 'ui_scale_window', label: 'Interface grows with the window' },
        // (the backgrounds only, the texts stay solid; 85 % as designed)
        { type: 'slider', key: 'ui_opacity', label: 'Interface opacity', min: 0.2, max: 1, step: 0.05, def: 0.85, format: pct, store: r2 },
        { type: 'toggle', key: 'tooltips', label: 'Name of the button under the mouse' },
        { type: 'toggle', key: 'show_fps', label: 'Frame rate in the corner' },
        { type: 'select', key: 'perf_overlay', label: 'Performance details', options: [['off', 'Off'], ['compact', 'Compact'], ['detailed', 'Detailed']] },
        { type: 'select', key: 'info_bar_style', label: 'Information bar style', options: [['classic', 'Classic (OMSI 2)'], ['modern', 'Modern (cards)']] },
        { type: 'toggle', key: 'notes', label: 'Notes in the top-left corner' },
        { type: 'toggle', key: 'notes_driving', label: 'Notes: why the bus does not move', when: (s) => s.notes !== false },
        { type: 'toggle', key: 'notes_script', label: "Notes: the bus's own messages", when: (s) => s.notes !== false },
        { type: 'toggle', key: 'notes_trip', label: 'Notes: the end of a trip', when: (s) => s.notes !== false },
        { type: 'toggle', key: 'notes_tickets', label: 'Notes: tickets and change', when: (s) => s.notes !== false },
        { type: 'toggle', key: 'chat', label: 'Chat in online games' },
        // (on top of the interface's size; Ctrl + the wheel over it in the game)
        { type: 'slider', key: 'chat_size', label: 'Chat size', min: 0.5, max: 3, step: 0.1, def: 1, format: pct, store: r1 },
        { type: 'toggle', key: 'name_tags', label: "Other players' names above their buses" },
        { type: 'select', key: 'photo_mode', label: 'Photo mode', options: [['simple', 'Simple'], ['advanced', 'Advanced (for photographers)']], help: 'Simple: the lens, the look and the frame. Advanced: a camera body - sensor size, P/A/S/M exposure with ISO and metering, white balance in kelvin, tilt-shift, histogram, focus peaking, bracketing and 16-bit PNG.' },
        { type: 'section', title: 'Navigator' },
        { type: 'toggle', key: 'navigator', label: 'Navigator (Shift+N: map, schedule, off)' },
        { type: 'toggle', key: 'nav_dynamic_arrows', label: 'Dynamic route arrows' },
        { type: 'toggle', key: 'nav_map_arrows', label: 'Map-placed route arrows' },
        { type: 'toggle', key: 'nav_ai', label: 'AI vehicles on the map' },
        { type: 'toggle', key: 'nav_ai_cars', label: 'Cars on the map too', when: (s) => s.nav_ai !== false },
        { type: 'toggle', key: 'nav_surface', label: 'Map surface under the roads' },
        { type: 'toggle', key: 'nav_stop_list', label: 'Stop list under the map' },
        { type: 'toggle', key: 'nav_widget', label: 'Navigator as a widget (drag it anywhere, size it at its corner)' },
        { type: 'slider', key: 'nav_size', label: 'Navigator size', min: 0.6, max: 2, step: 0.05, def: 1, format: (v) => `${Math.round(v * 100)} %` },
        { type: 'custom', id: 'corner' },
      ],
    },
    {
      // updates from the GitHub releases
      title: 'Updates',
      rows: [
        { type: 'toggle', key: 'update_check', label: 'Look for updates when the launcher starts' },
        { type: 'select', key: 'update_channel', label: 'Update channel', options: [['stable', 'Stable'], ['beta', 'Beta (for testers)']], help: 'Beta: every new version as soon as it is built, before it is tested. Back on Stable, the beta you have stays until a newer stable version comes out.', recheckUpdates: true },
        { type: 'toggle', key: 'update_auto', label: 'Install updates without asking' },
        { type: 'toggle', key: 'update_notify', label: 'Tell me about a new version during a session' },
        { type: 'toggle', key: 'hardware_id', label: 'Send servers an identifier for bans', help: "Made from this computer's ID, different for each server owner, so servers cannot match you with each other. Some servers turn away players without it." },
        { type: 'custom', id: 'version' },
        // every setting at once: at the end, not the first control one sees
        { type: 'section', title: 'Reset' },
        { type: 'custom', id: 'reset' },
        { type: 'section', title: 'Support' },
        { type: 'custom', id: 'support' },
      ],
    },
  ],
};

/** AI Lists: no settings - the page draws its own editor (ai-lists.js). */
const aiLists = { id: 'ailists', label: 'AI Lists', page: 'ailists', cols: [] };

// (the content test, once a tab here, is the model test of Help -> Troubleshooting now: troubleshoot.js;
// the Settings tab "Troubleshooting" leads there, settings.js)
export const SETTINGS_TABS = [graphics, driving, camera, sound, gameplay, general, aiLists];

/** The settings a saved graphics profile holds (`GRAPHICS_PROFILE_KEYS`). */
export const GRAPHICS_PROFILE_KEYS = [
  'graphics', 'msaa', 'render_scale', 'upscaler', 'upscale_quality', 'frame_generation', 'fsr_quality', 'fsr_sharpness', 'dlss_sharpness', 'anisotropy', 'shadow_size', 'ssao', 'shadows', 'shadow_casters', 'shadow_distance', 'detail_textures', 'brightness', 'shadow_blobs', 'reflections', 'traffic_headlights', 'traffic_beams', 'traffic_beams_plus', 'own_beams', 'clouds', 'rain_quality', 'vehicle_smoke', 'puddles', 'window_reflections', 'interior_reflections', 'hide_driver_reflection', 'windy_trees',
  'vsync', 'max_fps', 'neighbour_tiles', 'max_obj_dist', 'min_obj_size', 'mirror_size', 'mirror_refresh', 'mirror_hud_every_frame', 'mirror_hud_blinkers', 'video_memory', 'texture_compression', 'gpu_texture_compression',
];

/** The amounts of AI traffic a saved profile holds too (`TRAFFIC_PRESET_KEYS`). */
export const TRAFFIC_PRESET_KEYS = ['ai_unsched_factor', 'ai_max_random', 'ai_max_scheduled', 'ai_priority_scheduled', 'ai_reduced_list', 'ai_parked_percent', 'ai_max_humans'];
