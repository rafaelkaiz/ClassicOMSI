// Sky dome: the envir.cfg gradient textures (day / twilight / night), u = azimuth relative
// to the sun, v = elevation (0 zenith … 1 horizon), blended by the sun altitude.
struct Camera {
    view_proj: mat4x4<f32>,
    cam_pos: vec4<f32>,
    // Kept in lockstep with `CameraUniform` in lib.rs.  The sky does not use the
    // floating-origin reconstruction itself, but omitting this member shifts every
    // following field one vec4 earlier: vanilla then reads the light-grid as `sky`
    // weights (usually all zero) and clears/draws a black sky.
    world_origin: vec4<f32>,
    sun_dir: vec4<f32>,
    ambient: vec4<f32>,
    fog: vec4<f32>,
    sun_color: vec4<f32>,
    sky_color: vec4<f32>,
    light_grid: vec4<f32>,
    sky: vec4<f32>,          // x sun azimuth (rad), y day weight, z twilight weight, w night weight
    cam_right: vec4<f32>,
    cam_up: vec4<f32>,
    clouds: vec4<f32>,       // x density 0..1, yz texture offset (wind drift)
    light_view_proj: mat4x4<f32>,
    light_view_proj_far: mat4x4<f32>,
    shadow: vec4<f32>,
    post: vec4<f32>,         // y time
    inside_a: vec4<f32>,
    inside_b: vec4<f32>,
    inside_c: vec4<f32>,
    flags: vec4<f32>,
    light_view_proj_close: mat4x4<f32>,
    wind: vec4<f32>,
    tree_wind: vec4<f32>,
    inside2_a: vec4<f32>,
    inside2_b: vec4<f32>,
    inside2_c: vec4<f32>,
    inside3_a: vec4<f32>,
    inside3_b: vec4<f32>,
    inside3_c: vec4<f32>,
    // x: the textures' mip bias (FSR 1: negative, see `CameraUniform::lod`)
    lod: vec4<f32>,
    // (the classic picture's headlight, `CameraUniform::spot`: unread here)
    spot: array<vec4<f32>, 4>,
};

@group(0) @binding(0) var<uniform> camera: Camera;
@group(1) @binding(0) var t_day: texture_2d<f32>;
@group(1) @binding(1) var t_twilight: texture_2d<f32>;
@group(1) @binding(2) var t_night: texture_2d<f32>;
@group(1) @binding(3) var s_sky: sampler;
@group(1) @binding(5) var s_repeat: sampler;

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) dir: vec3<f32>,
};

@vertex
fn vs_main(@location(0) pos: vec3<f32>) -> VsOut {
    var out: VsOut;
    // the dome rides with the camera; pushed onto the far plane (0 with reversed Z), the
    // depth the pass starts from: its depth test (equal or nearer than that) keeps it to the
    // pixels nothing was drawn into, when it is drawn after the scenery's depth was laid
    // (main_pass.rs `encode_sky`)
    let wp = camera.cam_pos.xyz + pos * 4000.0;
    var clip = camera.view_proj * vec4<f32>(wp, 1.0);
    clip.z = 0.0;
    out.clip = clip;
    out.dir = pos;
    return out;
}

// The classic sky's weather (lib.rs `VanillaSky`): the cloud type's own texture and
// cloud: x height H (m over the map's zero), y the type's size (m a tile; 0: no clouds),
// zw the wind's drift (m); haze: x the weather's fog range (m), y the visibility (m),
// z 1 for an overcast type, w the render origin's height; and the moon.
struct VanillaSkyUniform {
    cloud: vec4<f32>,
    haze: vec4<f32>,
    // xyz towards the moon, w its angular radius
    moon: vec4<f32>,
    star_x: vec4<f32>,
    star_y: vec4<f32>,
    star_z: vec4<f32>,
};
@group(1) @binding(9) var t_vclouds: texture_2d<f32>;
@group(1) @binding(10) var<uniform> vsky: VanillaSkyUniform;
@group(1) @binding(11) var t_sun: texture_2d<f32>;
// The moon's near side as seen from the Earth, north up (grey, `moon_map`; made from
// NASA's Scientific Visualization Studio's CGI Moon Kit, LRO's LROC colour map).
@group(1) @binding(13) var t_moon: texture_2d<f32>;
@group(1) @binding(14) var t_stars: texture_2d<f32>;

fn vanilla_stars(d: vec3<f32>, pix: f32) -> vec3<f32> {
    let k = vsky.star_x.w;
    if (k <= 0.0 || d.z < -0.05) {
        return vec3<f32>(0.0);
    }
    let c = vec3<f32>(dot(d, vsky.star_x.xyz), dot(d, vsky.star_y.xyz), dot(d, vsky.star_z.xyz));
    let south = c.y < 0.0;
    let n = f32(textureDimensions(t_stars).y);
    let f = sqrt(2.0 / (1.0 + abs(c.y)));
    let at = (vec2<f32>(0.5) + c.xz * f / 3.0) * n - vec2<f32>(0.5);
    let base = vec2<i32>(floor(at));
    let side = i32(n);
    var best = vec3<f32>(0.0);
    for (var j = 0; j < 2; j++) {
        for (var i = 0; i < 2; i++) {
            let cell = clamp(base + vec2<i32>(i, j), vec2<i32>(0), vec2<i32>(side - 1));
            let t = textureLoad(t_stars, cell + vec2<i32>(select(0, side, south), 0), 0);
            let a = u32(round(t.a * 255.0));
            let off = vec2<f32>(f32(a & 7u), f32((a >> 3u) & 7u));
            let p = ((vec2<f32>(cell) + (off + vec2<f32>(0.5)) / 8.0) / n - vec2<f32>(0.5)) * 3.0;
            let r2 = dot(p, p);
            let s = sqrt(max(1.0 - r2 / 4.0, 0.0));
            let y = 1.0 - r2 / 2.0;
            let star = vec3<f32>(p.x * s, select(y, -y, south), p.y * s);
            let size = 1.0 + f32(a >> 6u) / 3.0;
            let w = clamp(size * 0.5 + 0.5 - length(star - c) / max(pix, 1e-6), 0.0, 1.0);
            best = max(best, t.rgb * w);
        }
    }
    return best * k;
}

// The moon of both skies towards d: a sphere of angular radius r towards m with the real
// face on it, lit from the sun's side - its phase is what the sun's direction makes of it.
// x how bright the pixel's point of it is (about 1 on the full moon's highlands), y how
// much of the pixel (`pix` across, rad) the disc covers.
fn moon_face(d: vec3<f32>, m: vec3<f32>, r: f32, sun: vec3<f32>, pix: f32) -> vec2<f32> {
    if (r <= 0.0 || dot(d, m) <= cos(r * 1.5)) {
        return vec2<f32>(0.0);
    }
    // the point on the moon's sphere seen in direction d
    let right = normalize(cross(m, vec3<f32>(0.0, 0.0, 1.0)) + vec3<f32>(1e-5, 0.0, 0.0));
    let up = cross(right, m);
    let q = vec2<f32>(dot(d, right), dot(d, up)) / r;
    let q2 = dot(q, q);
    // a pixel in disc radii: the limb's edge and the map's level
    let px = max(pix * 0.6 / r, 1e-4);
    let covered = 1.0 - smoothstep(1.0 - px, 1.0 + px, sqrt(q2));
    let nz = sqrt(max(1.0 - q2, 0.0));
    let n = normalize(right * q.x + up * q.y - m * nz);
    // the dust's reflection (Lommel-Seeliger): a full moon is as bright at the limb as in
    // the middle, and the light fades out towards the terminator
    let mu0 = dot(n, sun);
    let lit = 2.0 * max(mu0, 0.0) / (max(mu0, 0.0) + max(nz, 0.05)) * smoothstep(-0.02, 0.1, mu0);
    let level = log2(max(px * f32(textureDimensions(t_moon).x) * 0.5, 1.0));
    let map = textureSampleLevel(t_moon, s_sky, vec2<f32>(0.5 + 0.5 * q.x, 0.5 - 0.5 * q.y), level).r;
    // (about 1 on the highlands, a third of it in the darkest seas)
    let albedo = pow(map * 1.75, 1.35);
    // (the dark part keeps a trace of earthshine, more of it by a thin crescent)
    let dark = 0.5 - 0.5 * dot(-m, sun);
    return vec2<f32>((lit + 0.004 + 0.02 * dark * dark) * albedo, covered);
}

// The moon on the classic sky (`base` in sRGB terms), laid over it as light is: bright at
// night, pale on a day's blue sky; the haze and the clouds cover it as the sky. A low moon
// is warmer.
fn vanilla_moon(base: vec3<f32>, d: vec3<f32>, pix: f32) -> vec3<f32> {
    let m = vsky.moon.xyz;
    let f = moon_face(d, m, vsky.moon.w, normalize(camera.sun_dir.xyz), pix);
    let shown = f.y * smoothstep(-0.01, 0.02, d.z);
    let tint = mix(vec3<f32>(1.0, 0.82, 0.62), vec3<f32>(1.0, 0.98, 0.95), smoothstep(0.0, 0.3, m.z));
    // (against a day's sky it is pale, and its earthshine not seen at all)
    let day = smoothstep(-0.12, 0.1, camera.sun_dir.z);
    let light = max(f.x * 0.5 - 0.012 * day, 0.0) * mix(1.0, 0.5, day);
    let face = srgb_encode(clamp(tint * light, vec3<f32>(0.0), vec3<f32>(1.0)));
    return base + face * (vec3<f32>(1.0) - base) * shown;
}

fn vanilla_sun(d: vec3<f32>) -> vec3<f32> {
    let s = normalize(camera.sun_dir.xyz);
    let c = dot(d, s);
    let right = normalize(select(vec3<f32>(s.y, -s.x, 0.0), vec3<f32>(1.0, 0.0, 0.0), length(s.xy) < 1e-4));
    let up = cross(right, s);
    let p = d * (3.0 / max(c, 1e-4));
    let uv = vec2<f32>((dot(p, right) + 0.0803) / 0.1606, (0.0821 - dot(p, up)) / 0.1606);
    let t = srgb_encode(textureSampleLevel(t_sun, s_sky, clamp(uv, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).rgb);
    let inside = c > 0.0 && all(uv >= vec2<f32>(0.0)) && all(uv <= vec2<f32>(1.0));
    return select(vec3<f32>(0.0), t * vec3<f32>(1.0, 1.0, 0.0), inside);
}

// The v of the sky textures towards elevation `e` (rad), as Omsi.exe's dome
// (helper\skybox.x) has it: rings at the horizon, at 45 degrees and at the zenith with v
// 0.9833, 0.4868 and 0.0236, flat bands between them along which v runs linearly - along
// the chord, not with the angle - and the horizon's v all the way down below it.
fn dome_v(e: f32) -> f32 {
    if (e <= 0.0) {
        return 0.9833;
    }
    let upper = e > 0.7853982;
    let e0 = select(0.0, 0.7853982, upper);
    let e1 = select(0.7853982, 1.5707963, upper);
    let v0 = select(0.9833, 0.4868, upper);
    let v1 = select(0.4868, 0.0236, upper);
    // (where the ray at e meets the chord from the ring at e0 to the one at e1)
    let t = sin(e - e0) / ((sin(e1) - sin(e0)) * cos(e) - (cos(e1) - cos(e0)) * sin(e));
    return mix(v0, v1, clamp(t, 0.0, 1.0));
}

// The haze Omsi.exe lays over its sky (0x5d8e98): the dome again with Texture\nebel.tga,
// white with an alpha running linearly over its 32 rows from 0 at the zenith to 1 at the
// horizon, in the fog colour, its alpha moved by the fog range f and the cloud height H:
// down by 1 - 4 asin(H/f)/pi where f > H sqrt 2 (no haze at all under a clear sky, H 0),
// up by 1 - 4 acos(H/f)/pi below that, and the whole sky fog where f <= H.
fn vanilla_haze(v: f32) -> f32 {
    let f = vsky.haze.x;
    let h = vsky.cloud.x;
    if (f <= 0.0) {
        return 0.0;
    }
    if (f <= h) {
        return 1.0;
    }
    let tex_a = clamp((v * 32.0 - 0.5) / 31.0, 0.0, 1.0);
    let q = h / f;
    if (q < 0.70710678) {
        return clamp(tex_a - (1.0 - 4.0 * asin(q) / 3.14159265), 0.0, 1.0);
    }
    return clamp(tex_a + (1.0 - 4.0 * acos(q) / 3.14159265), 0.0, 1.0);
}

// How far (over the ground plan) the ray d meets the cloud cone, and whether it does.
fn vanilla_cloud_reach(d: vec3<f32>) -> vec2<f32> {
    let h = vsky.cloud.x;
    let h0 = camera.cam_pos.z + vsky.haze.w;
    let hl = max(length(d.xy), 1e-4);
    let rim = 9.363 * h;
    let den = d.z / hl + 1.0 / 9.363;
    if (vsky.cloud.y <= 0.0 || h <= h0 || h <= 0.0) {
        return vec2<f32>(rim, 0.0);
    }
    // Below the rim the cone's skirt (helper\clouds.o3d goes on down and in under the
    // horizon) lies so far away that the fog takes it whole: nothing of the clouds shows
    // there. Every ray below the rim drawn at the rim instead smeared the texture's one row
    // into upright streaks above the horizon, wherever the ground did not reach that far.
    if (den <= 0.0) {
        return vec2<f32>(rim, 0.0);
    }
    let r = (h - h0) / den;
    if (r > rim) {
        return vec2<f32>(rim, 0.0);
    }
    return vec2<f32>(r, 1.0);
}

// The classic layer with a body (Classic and Classic Plus). Omsi.exe's cone is a flat sheet: the
// texture slides over it as one evenly lit picture, it does not curve down to the horizon,
// and the sun has no part in it. Here the same picture lies on a shell of the earth's
// (exaggerated) curvature - from the ground it reaches about as far as the cone's rim, and
// the far clouds crowd down to the horizon as a real layer does - and is lit as a body: the
// picture's alpha is taken for how thick the cloud is there, so a heap's thick middle is
// dark underneath and its thin edges let the light through; the sun is followed a little
// way through the picture towards it (a cloud with more cloud on its sunward side lies in
// that one's shade); and near the sun the thin edges glow (the droplets' forward
// scattering). Its colours stay the weather's - the picture times the fog colour, as
// Omsi.exe's, only shaded - and its cover is the picture's own.
const VCLOUD_EARTH: f32 = 60000.0;

// The distance along d from the ground under the camera to the shell h over it (-1: none).
fn vcloud_shell(d: vec3<f32>, h: f32) -> f32 {
    let oz = VCLOUD_EARTH;
    let b = d.z * oz;
    let c = oz * oz - (VCLOUD_EARTH + h) * (VCLOUD_EARTH + h);
    let disc = b * b - c;
    if (disc < 0.0) {
        return -1.0;
    }
    return -b + sqrt(disc);
}

fn vcloud_hg(c: f32, g: f32) -> f32 {
    let k = 1.0 + g * g - 2.0 * g * c;
    return (1.0 - g * g) / (12.566371 * k * sqrt(k));
}

// rgb (the sky's own terms) and cover of the classic layer towards d, or none (a 0).
fn vanilla_clouds_3d(d: vec3<f32>, fog: vec3<f32>, uv: vec2<f32>, t: f32, gx: vec2<f32>, gy: vec2<f32>) -> vec4<f32> {
    let h_abs = vsky.cloud.x;
    let size = max(vsky.cloud.y, 1.0);
    let h0 = camera.cam_pos.z + vsky.haze.w;
    if (vsky.cloud.y <= 0.0 || h_abs <= h0 || h_abs <= 0.0) {
        return vec4<f32>(0.0);
    }
    let ovc = vsky.haze.z > 0.5;
    if (t <= 0.0) {
        return vec4<f32>(0.0);
    }
    let rim = 9.363 * h_abs;
    let sun = normalize(camera.sun_dir.xyz);
    let sun_h = normalize(vec2<f32>(sun.x, sun.y) + vec2<f32>(1e-5, 0.0));
    let day = smoothstep(-0.08, 0.12, sun.z);
    let sc = camera.sun_color.rgb;
    let sun_tint = sc / max(max(sc.r, max(sc.g, sc.b)), 1e-4);
    let tex = textureSampleGrad(t_vclouds, s_repeat, uv, gx, gy);
    var a = tex.a;
    var thick = a;
    if (ovc) {
        // (an overcast deck's picture is all alpha: its brightness says where it is thicker)
        a = 1.0;
        thick = mix(1.0, 0.55, dot(tex.rgb, vec3<f32>(0.3, 0.5, 0.2)));
    }
    if (a <= 0.002) {
        return vec4<f32>(0.0);
    }
    // the sun through the cloud towards it: the picture a few hundred metres over towards it
    let reach = clamp(h_abs * 0.25, 120.0, 700.0) / size;
    let a1 = textureSampleGrad(t_vclouds, s_repeat, uv + sun_h * reach, gx, gy).a;
    let a2 = textureSampleGrad(t_vclouds, s_repeat, uv + sun_h * reach * 2.2, gx, gy).a;
    let toward = select(a1 * 0.6 + a2 * 0.4, thick, ovc);
    let shade = exp(-1.8 * toward - 0.9 * thick);
    // seen from under it, a thick cloud is dark in the middle, a thin one lit through
    let belly = mix(1.05, 0.62, smoothstep(0.25, 1.0, thick));
    let phase = vcloud_hg(dot(d, sun), 0.6) * 5.0 * (1.0 - thick) * (1.0 - thick);
    let rgb0 = srgb_encode(tex.rgb) * fog;
    var rgb = rgb0 * (belly * mix(1.0, 0.85, day) + day * (0.32 * shade + phase) * sun_tint);
    // the fog takes the far layer into its colour by its depth in the view over the
    // visibility (Omsi.exe's fixed-function fog), and it thins out towards the horizon
    let fwd = normalize(cross(camera.cam_up.xyz, camera.cam_right.xyz));
    let depth = t * max(dot(d, fwd), 0.0);
    let vis = max(vsky.haze.y, 1.0);
    let k = clamp(1.0 - depth / vis, 0.0, 1.0);
    rgb = mix(fog, rgb, k);
    if (camera.sky_color.w > 0.5) {
        let across = normalize(d.xy + vec2<f32>(1e-5, 0.0));
        let f_top = clamp(max(h_abs - h0, 1.0) * fwd.z / vis, 0.0, 1.0);
        let f_rim = clamp((rim * dot(across, fwd.xy) - h0 * fwd.z) / vis, 0.0, 1.0);
        let along = 1.0 / (9.363 * max(d.z, 0.0) / max(length(d.xy), 1e-4) + 1.0);
        rgb = mix(rgb0, fog, mix(f_top, f_rim, along));
    }
    let horizon = 1.0 - smoothstep(rim * 0.8, rim * 1.3, t);
    return vec4<f32>(rgb, a * select(horizon, 1.0, ovc));
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let d = normalize(in.dir);
    // the dome turned so that the texture's column 0.5036 faces the sun, u growing
    // anticlockwise (from above) away from it (0x5d92a0: the dome rotated by the sun's
    // azimuth)
    let az = atan2(d.x, d.y);
    let u = 0.503645 + (camera.sky.x - az) / 6.2831853;
    let elev = asin(clamp(d.z, -1.0, 1.0));
    let v = dome_v(elev);
    let uv = vec2<f32>(u, v);
    // (Omsi.exe blends two of its pictures by the sun's height, see `Daylight::sky_weights`;
    // the sky textures have no mip levels, so the seam of u behind the sun is not seen)
    let sky = textureSample(t_day, s_sky, uv).rgb * camera.sky.y + textureSample(t_twilight, s_sky, uv).rgb * camera.sky.z + textureSample(t_night, s_sky, uv).rgb * camera.sky.w;
    // the cloud texture on the ground plan where the ray meets the cone, sampled outside
    // any branch (its mip levels by the screen's derivatives)
    let reach = vanilla_cloud_reach(d);
    let hl = max(length(d.xy), 1e-4);
    let ground = camera.cam_pos.xy + camera.world_origin.zw + d.xy / hl * reach.x;
    let size = max(vsky.cloud.y, 1.0);
    let cuv = (ground + vsky.cloud.zw) / size + vec2<f32>(0.5, -0.5) * (vsky.cloud.x / size);
    // (blended in the 8-bit sRGB terms of Omsi.exe's fixed-function stages)
    let fog = camera.fog.xyz;
    let pix = length(fwidth(d));
    let sunlit = min(sky + vanilla_stars(d, pix) + vanilla_sun(d), vec3<f32>(1.0));
    var col = vanilla_moon(sunlit, d, pix);
    col = mix(col, fog, vanilla_haze(v));
    // (where the ray meets the layer's shell and the texture's footprint there, taken here in
    // uniform control flow; the footprint held to a sane size where the shell runs off
    // towards the horizon)
    let h0s = camera.cam_pos.z + vsky.haze.w;
    let t_shell = vcloud_shell(d, max(vsky.cloud.x - h0s, 1.0));
    let suv = (camera.cam_pos.xy + camera.world_origin.zw + d.xy * max(t_shell, 0.0) + vsky.cloud.zw) / size + vec2<f32>(0.5, -0.5) * (vsky.cloud.x / size);
    let gx = clamp(dpdx(suv), vec2<f32>(-0.25), vec2<f32>(0.25));
    let gy = clamp(dpdy(suv), vec2<f32>(-0.25), vec2<f32>(0.25));
    let c = vanilla_clouds_3d(d, fog, suv, t_shell, gx, gy);
    col = mix(col, c.rgb, c.a);
    return vec4<f32>(picture_colour(srgb_decode(col)), 1.0);
}
