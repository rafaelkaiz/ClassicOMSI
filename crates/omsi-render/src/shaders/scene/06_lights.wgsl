// The fragment is the player's own vehicle, which its [spotlight] does not light.
var<private> own_body: bool = false;

// Sum of the point lights registered in the grid cell of `p`. A light is registered in
// every cell its range touches, so the point's own cell holds every light that reaches it;
// looking into the neighbouring cells as well counted a light up to four times, and how
// often depended on where the cell edges fell - lamp pools brightened and dimmed as the
// camera moved.
// `map_k`: how much of the map's lamps a surface takes (0 on a light-mapped road,
// an object or a vehicle, which the light map lights); a vehicle's own lights (dir.x 1, see
// lib.rs `gpu_light`) always shine - the headlights lit no road at all in vanilla.
fn point_lights(p: vec3<f32>, n: vec3<f32>, map_k: f32) -> vec3<f32> {
    var sum = vec3<f32>(0.0);
    var beams = vec3<f32>(0.0);
    let cell = camera.light_grid.z;
    let side = u32(camera.light_grid.w);
    if (cell <= 0.0 || side == 0u) {
        return sum;
    }
    let f = (p.xy - camera.light_grid.xy) / cell;
    let x = i32(floor(f.x));
    let y = i32(floor(f.y));
    if (x >= 0 && y >= 0 && x < i32(side) && y < i32(side)) {
        let base = (u32(y) * side + u32(x)) * CELL_CAP;
        for (var j = 0u; j < CELL_CAP; j = j + 1u) {
            let li = grid[base + j];
            if (li == 0xffffffffu) {
                break;
            }
            let l = lights[li];
            // A light-mapped road or a `[nomaplighting]` surface takes none of the map's lamps.
            // The grid lists every spot and classic headlight stand-in ahead of them
            // (lights.rs `classic_road_light`), so the first lamp that does take `map_k` ends
            // the walk. Without this, every pixel of a city's roads worked through eight night
            // lamps it could not use (#3723).
            if (map_k <= 0.0 && !(l.dir.w >= -1.5 || (l.dir.x > 0.5 && l.dir.w < -1.5))) {
                break;
            }
            let d = l.pos.xyz - p;
            let dist = length(d);
            if (dist >= l.pos.w) {
                continue;
            }
            if (!(l.dir.w < -1.5 && l.dir.z < -0.5) && own_vehicle_blocks(p, l.pos.xyz)) {
                continue;
            }
            if (l.dir.w >= -1.5 && l.extra.z != 0.0) {
                // a Direct3D spot of the classic picture (lights.rs `push_classic_spot`): a
                // vehicle's [spotlight] (its range negative) is the player's alone, lit by
                // `classic_spot` at the vertices; another - a [spotlight_2], a cookie's
                // cone - is lit so here, its ambient light with the diffuse. `extra.y`: a
                // headlamp's beam of Classic Plus and Modern, the player's too
                if (l.extra.z < 0.0 && (own_body || l.extra.y < 0.5)) {
                    continue;
                }
                if (l.extra.y > 0.5 && headlight(l.color.rgb)) {
                    let ends = 1.0 - smoothstep(0.7 * l.pos.w, l.pos.w, dist);
                    let limit = beam_limit(-d / max(dist, 0.01), l.dir.xy, l.extra.y);
                    beams = beams + ends * limit * beam(p, n, l.pos.xyz, l.dir, l.extra.x, beam_range(l.extra), l.color.rgb * l.color.w);
                    continue;
                }
                let s = d3d_spot(p, n, l.pos.xyz, l.dir, l.extra.x, abs(l.extra.z), l.color.rgb * l.color.w);
                sum = sum + s[0] + s[1];
                continue;
            }
            // full intensity within 1/8 of the range, then inverse-square, cut off at the range;
            // the strength was set by eye while a street lamp was still counted about three
            // times (see above), so it is three times what it was, to keep the lamp pools
            let r0 = l.pos.w * 0.125;
            let att = min(1.0, (r0 * r0) / max(dist * dist, 0.01)) * clamp(1.0 - dist / l.pos.w, 0.0, 1.0) * 3.75;
            let ndl = max(dot(n, d / max(dist, 0.01)), 0.15);
            var k = select(map_k, 1.0, l.dir.x > 0.5 && l.dir.w < -1.5);
            if (l.dir.w >= -1.5) {
                // a spot (a vehicle's [spotlight], as Direct3D lights with it): full inside
                // the inner cone, fading to nothing at the outer one; nothing behind it
                let c = dot(-d / max(dist, 0.01), l.dir.xyz);
                k = smoothstep(l.dir.w, max(l.extra.x, l.dir.w + 1e-3), c);
            }
            sum = sum + l.color.rgb * l.color.w * att * ndl * k;
        }
    }
    // (bent, so that a bus with many lamps does not burn the road out)
    return sum + beams / (vec3<f32>(1.0) + beams * 0.6);
}

// [interiorlight]: the light of a vehicle's saloon lamps on a mesh that names them in its
// [illumination_interior], 1 = a lamp's full light on a seat under it. `code` is the
// instance's lamp code (lib.rs `Instance::interior_lamps`): the first of its lamp slots in
// `lights` times 64 plus how many; below 1 it is a plain brightness (a passenger standing in
// a lit bus). Each lamp is OMSI's Direct3D point light: attenuation
// 1 / (d² / core²) with `core` the lamp's [interiorlight] range, no cut-off short of 100 m,
// times N·L; the sum saturates, as Direct3D's vertex colour does. Worked out at the vertices, as
// Direct3D does: per pixel a ceiling showed a ring where the sum reached its limit.
fn interior_lamps(p: vec3<f32>, n: vec3<f32>, code: f32) -> vec3<f32> {
    if (code < 1.0) {
        return vec3<f32>(1.0, 0.96, 0.84) * clamp(code, 0.0, 1.0);
    }
    let c = u32(code + 0.5);
    // (LAMP_CODE_STRIDE: 64 - up to 63 lamps a mesh)
    let first = c >> 6u;
    let count = c & 63u;
    var sum = vec3<f32>(0.0);
    for (var i = 0u; i < count; i = i + 1u) {
        let l = lights[first + i];
        let r = l.extra.w;
        let d = l.pos.xyz - p;
        let dist2 = max(dot(d, d), 1e-4);
        if (l.color.w <= 0.0 || dist2 >= r * r) {
            continue;
        }
        let core = max(l.extra.y, 0.01);
        let att = core * core / dist2;
        let ndl = max(dot(n, d * inverseSqrt(dist2)), 0.0);
        sum = sum + l.color.rgb * l.color.w * att * ndl;
    }
    return min(sum, vec3<f32>(1.0));
}

// The light the tile's light map throws on a vehicle, one colour for all of it, from the
// instance's visibility (placed_light.rs): Omsi.exe adds it to the ambient light (0x5a9220).
fn placed_map_light(code: f32) -> vec3<f32> {
    if (code < 1.5) {
        return vec3<f32>(0.0);
    }
    let c = u32(code + 0.5) - 2u;
    return vec3<f32>(f32(c >> 14u), f32((c >> 7u) & 127u), f32(c & 127u)) / 127.0 * camera.sun_color.w;
}

// The light map's light made stronger than in OMSI 2 (`more` 0: as it is), bent so that the pool
// under a lamp does not go flat white.
fn more_map_light(l: vec3<f32>, more: f32) -> vec3<f32> {
    return l * (1.0 + more) / (vec3<f32>(1.0) + more * l);
}

// Classic Plus and Modern: a vehicle takes the light map along its length and width instead of
// at one point, so the side towards a lamp is lighter, and what faces up, as the dashboard, more
// than the ceiling.
fn vehicle_map_light(l: vec3<f32>, p: vec3<f32>, n: vec3<f32>, more: f32) -> vec3<f32> {
    let here = srgb_encode(light_map_at(p)) * camera.sun_color.w;
    return more_map_light(mix(l, here, 0.75), more) * (1.0 + 0.3 * n.z);
}

fn in_section(p: vec3<f32>, a: vec4<f32>, b: vec4<f32>, c: vec4<f32>) -> bool {
    if (c.w < 0.5) {
        return false;
    }
    let d = p - a.xyz;
    let q = vec3<f32>(d.x * b.x - d.y * a.w, d.x * a.w + d.y * b.x, d.z) - c.xyz;
    let h = b.yzw - vec3<f32>(0.03);
    return abs(q.x) < h.x && abs(q.y) < h.y + 0.5 && q.z > -h.z - 0.6 && q.z < h.z;
}

// Modern: what the ceiling and the walls of the saloon the eye is in throw back of its lamps'
// light (cabin_light.rs), softly and from above, on every mesh in it.
fn cabin_light(p: vec3<f32>, n: vec3<f32>) -> vec3<f32> {
    let c = u32(camera.flags.y + 0.5);
    let count = c & 63u;
    if (count == 0u) {
        return vec3<f32>(0.0);
    }
    if (!(in_section(p, camera.inside_a, camera.inside_b, camera.inside_c)
        || in_section(p, camera.inside2_a, camera.inside2_b, camera.inside2_c)
        || in_section(p, camera.inside3_a, camera.inside3_b, camera.inside3_c))) {
        return vec3<f32>(0.0);
    }
    let first = c >> 6u;
    var sum = vec3<f32>(0.0);
    for (var i = 0u; i < count; i = i + 1u) {
        let l = lights[first + i];
        let d = l.pos.xyz - p;
        sum = sum + l.color.rgb * (l.color.w * l.extra.y * l.extra.y / (dot(d, d) + 1.5));
    }
    return min(sum * (0.65 + 0.35 * n.z), vec3<f32>(0.4));
}

// A Direct3D spot light of the classic picture at `p` (normal `n`), as Omsi.exe sets its
// up for a vehicle's [spotlight] (0x708acc, see lights.rs `push_classic_spot`): `source`
// is the spotlight's own world position; attenuation 1 / (0.2 + d / R + 40 d² / R²)
// (R the declared range), the cone (`dir`: direction and the cosine of half the outer cone;
// `inner` the inner one's) with a falloff of 2, 0.3 x `color` as diffuse light (times N.L)
// and 0.1 x as ambient light, which lights the material's ambient colour whichever way the
// surface faces. [0] the diffuse light, [1] the ambient light.
fn d3d_spot(p: vec3<f32>, n: vec3<f32>, source: vec3<f32>, dir: vec4<f32>, inner: f32, range: f32, color: vec3<f32>) -> array<vec3<f32>, 2> {
    let to_light = source - p;
    let dl = max(length(to_light), 0.01);
    let att = 1.0 / (0.2 + dl / range + 40.0 * dl * dl / (range * range));
    let rho = dot(-to_light / dl, dir.xyz);
    let cone = pow(clamp((rho - dir.w) / (max(inner, dir.w + 1e-4) - dir.w), 0.0, 1.0), 2.0);
    let lit = color * att * cone;
    return array<vec3<f32>, 2>(lit * 0.3 * max(dot(n, to_light / dl), 0.0), lit * 0.1);
}

// Classic Plus and Modern: a vehicle's lamp lit per pixel, reaching further than Omsi.exe's
// spot, and lighting a road it shines along as rough asphalt sends the light back.
fn headlight(c: vec3<f32>) -> bool {
    return min(c.g, c.b) > 0.4 * c.r;
}

// A headlamp's beam ends at a height (`Beam::code`): the dipped one just below the lamp's own, with
// a little stray light over it, the high one fades out well above the road.
fn beam_limit(ray: vec3<f32>, ahead: vec2<f32>, code: f32) -> f32 {
    if (code < 2.0) {
        return 1.0;
    }
    let dipped = code > 6.0;
    let slope = code - select(4.0, 8.0, dipped);
    let up = ray.z - slope * dot(ray.xy, ahead) / max(length(ahead), 1e-3);
    return select(1.0 - 0.6 * smoothstep(0.04, 0.22, up), 1.0 - 0.94 * smoothstep(-0.04, 0.005, up), dipped);
}

fn beam_range(extra: vec4<f32>) -> f32 {
    return select(abs(extra.z), min(abs(extra.z), 120.0), extra.y > 6.0);
}

fn beam_falloff(dl: f32, rho: f32, outer: f32, inner: f32, range: f32) -> f32 {
    let far = sqrt(clamp(range, 60.0, 500.0) / 100.0);
    let reach = 28.0 * far;
    let cone = pow(clamp((rho - outer) / (max(inner, outer + 1e-4) - outer), 0.0, 1.0), 2.0);
    return cone * mix(1.0, far, 0.5) / (0.6 + dl * dl / (reach * reach));
}

fn beam(p: vec3<f32>, n: vec3<f32>, source: vec3<f32>, dir: vec4<f32>, inner: f32, range: f32, color: vec3<f32>) -> vec3<f32> {
    // (a [tree]'s crown, its normals straight up, takes what falls on its foot, less with height)
    let tree = material.params.y > 0.1 && material.params.y < 0.2;
    let above = max(p.z - source.z, 0.0);
    let to_light = source - select(p, vec3<f32>(p.xy, min(p.z, source.z)), tree);
    let dl = max(length(to_light), 0.01);
    let ndl = dot(n, to_light / dl);
    let facing = select(0.4 * smoothstep(-0.05, 0.05, ndl) + 0.6 * max(ndl, 0.0), 0.5 / (1.0 + above * 0.15), tree);
    return color * beam_falloff(dl, dot(-to_light / dl, dir.xyz), dir.w, inner, range) * 1.6 * facing;
}

// The classic picture's headlight at a vertex: Omsi.exe's one Direct3D spot light, the
// player's [spotlight] (`camera.spot`, see setup.rs `classic_spot`), lit at the vertices as
// its fixed function lights them. Across a road, whose vertices lie at its edges, the pool
// is spread as OMSI 2 spreads it: lit per pixel it was brightest on the crown of the road
// in front of the bus and gone far sooner. `vs_main` excludes the player's own vehicle.
// [0] is the vehicle-face origin for occlusion; [3] is the declared source for lighting.
// Nothing beyond 4 x its range, as Direct3D cuts it off.
fn classic_spot(p: vec3<f32>, n: vec3<f32>) -> array<vec3<f32>, 2> {
    let s = camera.spot;
    let none = array<vec3<f32>, 2>(vec3<f32>(0.0), vec3<f32>(0.0));
    if (s[0].w <= 0.0 || distance(s[3].xyz, p) >= 4.0 * s[0].w || own_vehicle_blocks(p, s[0].xyz)) {
        return none;
    }
    return d3d_spot(p, n, s[3].xyz, s[1], s[2].w, s[0].w, s[2].rgb);
}
