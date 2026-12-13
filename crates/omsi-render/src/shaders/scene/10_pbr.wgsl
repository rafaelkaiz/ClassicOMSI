// The light of a PBR material: the usual metal/roughness model, GGX (Trowbridge-Reitz)
// microfacets with height-correlated Smith visibility and Schlick's Fresnel, their multiple
// scattering given back (Fdez-Aguera); its normal map and its height map.

const PI: f32 = 3.14159265;

fn d_ggx(nh: f32, a: f32) -> f32 {
    let a2 = a * a;
    let d = nh * nh * (a2 - 1.0) + 1.0;
    return a2 / (PI * d * d);
}

fn v_smith(nv: f32, nl: f32, a: f32) -> f32 {
    let a2 = a * a;
    let gv = nl * sqrt(nv * nv * (1.0 - a2) + a2);
    let gl = nv * sqrt(nl * nl * (1.0 - a2) + a2);
    return 0.5 / max(gv + gl, 1e-5);
}

fn f_schlick(f0: vec3<f32>, c: f32) -> vec3<f32> {
    let f = pow(1.0 - clamp(c, 0.0, 1.0), 5.0);
    return f0 + (vec3<f32>(1.0) - f0) * f;
}

// The split-sum's integral of the GGX lobe over the hemisphere for a white and a black F0
// (Karis' analytic fit of the DFG table): the reflectance is f0 * x + y.
fn dfg_ab(rough: f32, nv: f32) -> vec2<f32> {
    let c0 = vec4<f32>(-1.0, -0.0275, -0.572, 0.022);
    let c1 = vec4<f32>(1.0, 0.0425, 1.04, -0.04);
    let r = c0 * rough + c1;
    let a004 = min(r.x * r.x, pow(2.0, -9.28 * nv)) * r.x + r.y;
    return vec2<f32>(-1.04, 1.04) * a004 + r.zw;
}

// What a surface reflects specularly towards the eye of light from every direction, with the
// light its microfacets pass on to each other before it leaves (Fdez-Aguera 2019, after
// Kulla and Conty): rgb that reflectance (the probe's weight; one minus it is what is left
// for the diffuse part, so the two never add up to more than came in), w the factor by which
// the single-scattering lobe of a direct light falls short of it. Without the multiple
// scattering a rough metal lost up to half its light and went dark grey.
fn spec_ms(f0: vec3<f32>, rough: f32, nv: f32) -> vec4<f32> {
    let ab = dfg_ab(rough, nv);
    let ess = clamp(ab.x + ab.y, 0.05, 1.0);
    let fss = f0 * ab.x + vec3<f32>(ab.y);
    let ems = 1.0 - ess;
    let favg = f0 + (vec3<f32>(1.0) - f0) / 21.0;
    let fms = fss * favg / (vec3<f32>(1.0) - ems * favg);
    let comp = 1.0 + dot(f0, vec3<f32>(0.2126, 0.7152, 0.0722)) * (1.0 / ess - 1.0);
    return vec4<f32>(min(fss + fms * ems, vec3<f32>(1.0)), comp);
}

// Specular antialiasing (Tokuyoshi and Kaplanyan 2019): the spread of the normal across the
// pixel widens the lobe, so that a mirror-smooth finish on a curved, faceted or normal-mapped
// surface does not sparkle and crawl where it is smaller than a pixel. Returns the
// perceptual roughness.
fn rough_aa(rough: f32, n: vec3<f32>) -> f32 {
    let dx = dpdx(n);
    let dy = dpdy(n);
    let variance = 0.25 * (dot(dx, dx) + dot(dy, dy));
    let kernel = min(2.0 * variance, 0.18);
    let a = rough * rough;
    return sqrt(sqrt(clamp(a * a + kernel, 0.0, 1.0)));
}

// Horizon occlusion (Jimenez et al. 2016): a normal map can turn a reflection below the
// surface the geometry really has; that part of the lobe sees the surface itself, not the sky.
fn horizon_occlusion(r: vec3<f32>, geo_n: vec3<f32>) -> f32 {
    let h = clamp(1.0 + 1.3 * dot(r, geo_n), 0.0, 1.0);
    return h * h;
}

// A tangent-space normal `tn` (a PBR normal map's) turned into the world about the
// surface normal `n`, with the tangent frame taken from how the position and the uv change
// across the pixel (no tangents in OMSI's meshes). `tn.y` down the texture, as Direct3D's
// normal maps have it.
fn perturb_normal(n: vec3<f32>, p: vec3<f32>, uv: vec2<f32>, tn: vec3<f32>) -> vec3<f32> {
    let dp1 = dpdx(p);
    let dp2 = dpdy(p);
    let duv1 = dpdx(uv);
    let duv2 = dpdy(uv);
    let dp2perp = cross(dp2, n);
    let dp1perp = cross(n, dp1);
    // (the frame's handedness from the screen's: these are the uv's gradients times the
    // determinant of the screen-to-surface map, whose sign is the screen's y axis - down in
    // Direct3D, Metal and Vulkan. Normalised without it, both tangents came out reversed and
    // every normal map lit its bumps from the wrong side)
    let det = dot(dp1, dp2perp);
    let sgn = select(-1.0, 1.0, det >= 0.0);
    let t = (dp2perp * duv1.x + dp1perp * duv2.x) * sgn;
    let b = (dp2perp * duv1.y + dp1perp * duv2.y) * sgn;
    let m = max(dot(t, t), dot(b, b));
    if (m < 1e-20) {
        return n;
    }
    let k = inverseSqrt(m);
    return safe_normal(t * k * tn.x + b * k * tn.y + n * max(tn.z, 0.05));
}

// Parallax occlusion mapping (a PBR set's height map, `foo_height`: in the ORM map's alpha,
// white high): the uv the view ray meets the relief at, marched down into it from the
// surface. The tangent frame and the texture's scale in the world come from the pixel's
// derivatives (OMSI's meshes have no tangents); the relief is `POM_DEPTH` metres deep, so a
// cobble or a brick joint is as deep on a coarse texture as on a fine one.
const POM_DEPTH: f32 = 0.025;
fn parallax_uv(uv: vec2<f32>, p: vec3<f32>, n: vec3<f32>, v: vec3<f32>) -> vec2<f32> {
    let dp1 = dpdx(p);
    let dp2 = dpdy(p);
    let duv1 = dpdx(uv);
    let duv2 = dpdy(uv);
    let dp2perp = cross(dp2, n);
    let dp1perp = cross(n, dp1);
    let det = dot(dp1, dp2perp);
    if (abs(det) < 1e-12) {
        return uv;
    }
    // the uv's gradient in the world (how far u and v move per metre along the surface)
    let gu = (dp2perp * duv1.x + dp1perp * duv2.x) / det;
    let gv = (dp2perp * duv1.y + dp1perp * duv2.y) / det;
    let vn = dot(v, n);
    if (vn <= 0.05) {
        return uv;
    }
    // (per metre down into the relief, the ray moves this far over the uv; grazing views
    // are held so that the march does not smear the texture along the surface)
    let slide = -(v - n * vn) / max(vn, 0.25);
    let per_m = vec2<f32>(dot(slide, gu), dot(slide, gv));
    let steps = mix(24.0, 8.0, vn);
    let dz = POM_DEPTH / steps;
    var depth = 0.0;
    var q = uv;
    var prev_gap = 0.0;
    var prev_q = uv;
    for (var i = 0; i < 24; i = i + 1) {
        if (f32(i) >= steps) {
            break;
        }
        let h = textureSampleGrad(t_pbr_orm, s_diffuse, q, duv1, duv2).a;
        let gap = (1.0 - h) * POM_DEPTH - depth;
        if (gap <= 0.0) {
            // between the last step above the relief and this one under it
            let t = prev_gap / max(prev_gap - gap, 1e-6);
            return mix(prev_q, q, t);
        }
        prev_gap = gap;
        prev_q = q;
        depth = depth + dz;
        q = uv + per_m * depth;
    }
    return q;
}

// The PBR set's normal map flag without the height map's mark (see omsi_texture::pbr).
fn pbr_normal_flag() -> f32 {
    return select(0.0, select(material.pbr.x, material.pbr.x - 4.0, material.pbr.x > 3.5), RICH);
}

// The colour (linear rgb, luminance 1) of a black body at `kelvin`: its chromaticity on the
// Planckian locus (Kim et al.'s cubic fit, 1667..25000 K, held at the ends), as
// `omsi_model::blackbody_rgb` computes it.
fn blackbody(kelvin: f32) -> vec3<f32> {
    let t = clamp(kelvin, 1667.0, 25000.0);
    let t2 = t * t;
    let t3 = t2 * t;
    var x = -3.0258469e9 / t3 + 2.1070379e6 / t2 + 0.2226347e3 / t + 0.240390;
    if (t <= 4000.0) {
        x = -0.2661239e9 / t3 - 0.2343589e6 / t2 + 0.8776956e3 / t + 0.179910;
    }
    let x2 = x * x;
    let x3 = x2 * x;
    var y = 3.0817580 * x3 - 5.8733867 * x2 + 3.75112997 * x - 0.37001483;
    if (t <= 2222.0) {
        y = -1.1063814 * x3 - 1.3481102 * x2 + 2.18555832 * x - 0.20219683;
    } else if (t <= 4000.0) {
        y = -0.9549476 * x3 - 1.37418593 * x2 + 2.09137015 * x - 0.16748867;
    }
    let xyz = vec3<f32>(x / y, 1.0, (1.0 - x - y) / y);
    let rgb = max(vec3<f32>(
        dot(xyz, vec3<f32>(3.2406, -1.5372, -0.4986)),
        dot(xyz, vec3<f32>(-0.9689, 1.8758, 0.0415)),
        dot(xyz, vec3<f32>(0.0557, -0.2040, 1.0570)),
    ), vec3<f32>(0.0));
    return rgb / max(dot(rgb, vec3<f32>(0.2126, 0.7152, 0.0722)), 1e-6);
}
