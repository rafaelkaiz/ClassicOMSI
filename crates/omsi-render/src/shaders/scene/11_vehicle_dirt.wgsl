// The road dirt on the vehicles and the glass their wipers have swept (vehicle_dirt.rs).
struct VehicleDirt {
    // `pack_all`: x how many, then eight rows each
    dirt_n: vec4<f32>,
    dirt: array<vec4<f32>, 512>,
    // the glass the vehicles' wipers have swept (`WiperField::pack`): twenty-two rows each, a
    // vehicle's dirt's kind row zw says which
    wipe: array<vec4<f32>, 176>,
    // which bodies' boxes reach each cell of a grid over them (`DirtGrid`): xy its corner, z
    // the cell's side, w the cells a side; two 32-bit masks a cell
    dirt_grid: vec4<f32>,
    dirt_cells: array<vec4<u32>, 128>,
};
@group(0) @binding(11) var<uniform> veh: VehicleDirt;

// The road dirt on a vehicle's outside (ClassicOMSI #1386, vehicle_dirt.rs): rgb its colour,
// a how much of the surface it covers (0..1), for a point `world` of a vehicle's part with
// the normal `n` (`pane`: a window, dirty on both faces). Every picture lays it (Classic and
// Classic Plus in scene/09_vanilla.wgsl `shade_vanilla`). The vehicle is the
// one of the frame's dirty ones whose box holds the point. Only its outside takes dirt:
// surfaces near the box's sides or ends that face out of it, and the roof's dust - the
// saloon's walls face in, its seats and floor lie far inside. Where it lands: the spray off
// each wheel behind and above it, thinning with height; the road film all round low down and
// higher up the back, which the wake behind the vehicle coats; dust all over, the roof too.
// Broken up in splashes, run down in streaks where it is wet.
// What it looks like follows what it is made of and the weather it is in now (`veh.dirt_n`
// yzw: the rain, the snowfall and the frost): ordinary grime grey-brown; dust pale and even,
// spotted where a shower has fallen on it; mud dark and glossy wet, a pale cracked crust
// dry; slush grey, thick in clumps behind the wheels, frozen white in a frost, and the salt
// it leaves as white tide marks round the splashes once it dries; while it rains, the water
// running down the sides washes channels through the film; while it snows in a frost, the
// flakes stick to the spray.
// (and how wet the dirt that `road_dirt` found is, 0..1, and how rough: `dirt_rough`)
var<private> dirt_wet: f32;
var<private> dirt_rough: f32;

// Whether the point `p` (a vehicle's model frame) lies on the triangle a b c: within a few
// centimetres of its plane (the glass under a blade's straight rubber curves a little) and
// inside its edges.
fn on_swept(p: vec3<f32>, a: vec3<f32>, b: vec3<f32>, c: vec3<f32>) -> bool {
    let n = cross(b - a, c - a);
    let nn = dot(n, n);
    if (nn < 1e-8) {
        return false;
    }
    if (abs(dot(p - a, n)) > 0.06 * sqrt(nn)) {
        return false;
    }
    let u = dot(cross(c - b, p - b), n) / nn;
    let v = dot(cross(a - c, p - c), n) / nn;
    return min(u, min(v, 1.0 - u - v)) > -0.003;
}

// How much of the road dirt at `p` (a vehicle's model frame) its wipers have wiped off
// (0..1): `n` fields from the `first` (`veh.wipe`, vehicle_dirt.rs `WiperField`), each the
// blade at places along its travel, the glass between two of them swept.
fn wiped_off(first: i32, n: i32, p: vec3<f32>) -> f32 {
    var off = 0.0;
    for (var k = 0; k < min(n, 3); k = k + 1) {
        let b = (first + k) * 22;
        if (b < 0 || b + 22 > 176) {
            break;
        }
        let s = veh.wipe[b];
        if (distance(p, s.xyz) > s.w) {
            continue;
        }
        let h = veh.wipe[b + 1];
        let places = min(i32(h.x + 0.5), 10);
        for (var j = 0; j + 1 < places; j = j + 1) {
            let a0 = veh.wipe[b + 2 + 2 * j].xyz;
            let b0 = veh.wipe[b + 3 + 2 * j].xyz;
            let a1 = veh.wipe[b + 4 + 2 * j].xyz;
            let b1 = veh.wipe[b + 5 + 2 * j].xyz;
            if (on_swept(p, a0, b0, b1) || on_swept(p, a0, b1, a1)) {
                off = max(off, clamp(h.y, 0.0, 1.0));
                break;
            }
        }
    }
    return off;
}

// How far a vehicle's surface `depth` metres in from a side or an end of its box faces out of
// it (`out`: its normal's share along the way out there), 0..1. Soft at the skin: an inset
// door or a rounded edge facing a little away takes nearly as much, without a seam where one
// mesh meets the next. Deeper in only what faces out takes it: the saloon's floor, its seats
// and the pillars beside the wall stand across the side and took the dirt too (#4536).
fn facing_out(out: f32, depth: f32) -> f32 {
    return mix(smoothstep(-0.3, 0.2, out), smoothstep(0.25, 0.6, out), smoothstep(0.02, 0.1, depth));
}

// The index of the lowest bit set in `m` (not 0): its power of two is exact in an f32.
fn lowest_bit(m: u32) -> i32 {
    return i32(floor(log2(f32(m & (~m + 1u))) + 0.5));
}

// The classic pictures look through the nearest `DIRT_CLASSIC` bodies alone (vehicle_dirt.rs
// `DIRT_VEHICLES_CLASSIC`, the first rows of the list, which is nearest first): their shader
// runs on every vehicle fragment, and 64 bodies tested for each was a cost seen in the frame.
const DIRT_CLASSIC: i32 = 8;

// `road_dirt` with the first `most` bodies of the frame's list looked through.
fn road_dirt_of(world: vec3<f32>, n: vec3<f32>, pane: bool, most: i32) -> vec4<f32> {
    let count = min(i32(veh.dirt_n.x + 0.5), most);
    let rain_now = clamp(veh.dirt_n.y, 0.0, 1.0);
    let snow_now = clamp(veh.dirt_n.z, 0.0, 1.0);
    let frost = clamp(veh.dirt_n.w, 0.0, 1.0);
    // (only the bodies whose box reaches the point's cell of the frame's grid, in the order
    // of the list: vehicle_dirt.rs `DirtGrid`)
    let g = veh.dirt_grid;
    let cells = i32(g.w + 0.5);
    let cell = vec2<i32>(floor((world.xy - g.xy) / max(g.z, 1e-3)));
    if (cells < 1 || any(cell < vec2<i32>(0)) || any(cell >= vec2<i32>(cells))) {
        return vec4<f32>(0.0);
    }
    let at = cell.y * cells + cell.x;
    let words = veh.dirt_cells[at / 2];
    var mask = select(words.xy, words.zw, (at & 1) == 1);
    loop {
        // (the lowest bit set, by the exponent of its power of two: countTrailingZeros is
        // GLSL's findLSB, which ANGLE's GLSL ES 3.0 lacks - the pipelines failed there)
        var i = 0;
        if (mask.x != 0u) {
            i = lowest_bit(mask.x);
            mask.x = mask.x & (mask.x - 1u);
        } else if (mask.y != 0u) {
            i = 32 + lowest_bit(mask.y);
            mask.y = mask.y & (mask.y - 1u);
        } else {
            break;
        }
        if (i >= count) {
            continue;
        }
        let b = i * 8;
        let o = veh.dirt[b];
        let r = veh.dirt[b + 1];
        let f = veh.dirt[b + 2];
        let lo = veh.dirt[b + 3].xyz;
        let hi = veh.dirt[b + 4].xyz;
        let u = normalize(cross(r.xyz, f.xyz));
        let d = world - o.xyz;
        let p = vec3<f32>(dot(d, r.xyz), dot(d, f.xyz), dot(d, u));
        if (any(p < lo - vec3<f32>(0.15)) || any(p > hi + vec3<f32>(0.15))) {
            continue;
        }
        let ln = vec3<f32>(dot(n, r.xyz), dot(n, f.xyz), dot(n, u));
        let mid = 0.5 * (lo + hi);
        // facing out of the side or the end it is near (a pane: either face)
        var side_out = select(-ln.x, ln.x, p.x > mid.x);
        var end_out = select(-ln.y, ln.y, p.y > mid.y);
        if (pane) {
            side_out = abs(ln.x);
            end_out = abs(ln.y);
        }
        let to_side = min(p.x - lo.x, hi.x - p.x);
        let to_end = min(p.y - lo.y, hi.y - p.y);
        let on_side = smoothstep(0.65, 0.2, to_side) * facing_out(side_out, to_side);
        let on_end = smoothstep(0.7, 0.25, to_end) * facing_out(end_out, to_end);
        let on_roof = smoothstep(0.35, 0.1, hi.z - p.z) * smoothstep(0.6, 0.9, ln.z);
        let outside = max(on_side, on_end);
        // (not this one's outside: the next box may hold the point too - an articulated
        // bus's sections overlap at the joint, two vehicles parked nose to tail)
        if (outside + on_roof <= 0.0) {
            continue;
        }
        let am = veh.dirt[b + 6];
        let kind = veh.dirt[b + 7];
        let h = max(p.z - lo.z, 0.0);
        let radius = r.w;
        // the spray off the wheels: round the arch and behind it, low down
        var spray = 0.0;
        var arch_k = 0.0;
        let axles = i32(o.w + 0.5);
        for (var k = 0; k < axles; k = k + 1) {
            let ay = veh.dirt[b + 5][k];
            let behind = ay - p.y;
            // (round the arch the tyre throws it up and back: little ahead of the wheel)
            let arch = smoothstep(radius * 2.0, radius * 1.05, length(vec2<f32>(behind, h - radius))) * smoothstep(-radius * 0.6, radius * 0.4, behind) * 0.7;
            let trail = smoothstep(-0.3, 0.5, behind) * exp(-max(behind, 0.0) / 2.2) * exp(-h / (radius * 2.4));
            spray = max(spray, max(arch, trail));
            arch_k = max(arch_k, arch);
        }
        // the back: what the last wheels throw and the wake lay on it, reaching high
        let back = on_end * select(0.0, 1.0, p.y < mid.y);
        let film = exp(-h / 0.9) * outside + back * exp(-h / 1.8) * 0.75;
        spray = spray * on_side + back * exp(-h / 1.0) * 0.45;
        arch_k = arch_k * on_side;
        let dust = outside * (0.4 + 0.6 * exp(-h / 1.3)) + on_roof * 0.7;
        let w_spray = am.x * spray * 1.2;
        let w_film = am.y * film;
        let w_dust = am.z * dust * 0.6;
        var c = clamp(w_spray + w_film + w_dust, 0.0, 1.0);
        // (how much of what lies here is dust, 0 all road grime .. 1 all dust)
        let dusty = w_dust / max(w_spray + w_film + w_dust, 1e-3);
        let slush = clamp(kind.x, 0.0, 1.0);
        let mud = clamp(kind.y, 0.0, 1.0);
        let wet = clamp(am.w, 0.0, 1.0);
        let dry = 1.0 - wet;
        // the rain on it now (a vehicle out in it is wet through within the minute)
        let raining = rain_now * smoothstep(0.15, 0.5, wet);
        // (the fine patterns fade out with the distance, before they shimmer)
        let near = smoothstep(30.0, 8.0, distance(world, camera.cam_pos.xyz));
        // splashes and, where it is wet, streaks running down
        // (on the sides and the ends along the body and up it; on the roof, which faces up, in plan)
        let q = select(vec2<f32>(p.y + p.x * 0.7, p.z), vec2<f32>(p.y, p.x + 31.0), ln.z > 0.7);
        let splash = vnoise_f(q, 6.0, vec2<f32>(3.7, 1.3)) * 0.45 + vnoise_f(q, 19.0, vec2<f32>(9.1, 4.4)) * 0.3 + mix(0.5, vnoise_f(q, 57.0, vec2<f32>(2.2, 7.9)), near) * 0.25;
        let streak = vnoise_f(vec2<f32>(q.x * 9.0, q.y * 0.6), 1.0, vec2<f32>(5.3, 2.9));
        let grain = mix(splash, streak, wet * 0.6);
        // a thin film where any lies, and crisp-edged splashes over it where it is thick:
        // dust lies as a soft, even veil, mud in thick sharp-edged blobs
        let t = grain * 0.85;
        let edge = mix(0.03, 0.09, dusty) * mix(1.0, 0.5, mud);
        let spots = smoothstep(t - edge, t + edge, c) * (0.5 + 0.35 * c + 0.15 * mud);
        var cover = max(c * mix(0.5, 0.65, dusty), spots);
        // the slush the tyres pack into the arches and behind them: thick, lumpy
        let lumps = smoothstep(0.35, 0.65, vnoise_f(q, 4.5, vec2<f32>(6.1, 0.7)) * 0.6 + vnoise_f(q, 13.0, vec2<f32>(1.4, 8.2)) * 0.4);
        let clump = slush * arch_k * am.x * lumps;
        cover = max(cover, clamp(clump * 1.6, 0.0, 0.95));
        // the rain running down the sides from the windows: channels washed through the
        // film, wavering as they go
        let run = vnoise_f(vec2<f32>(q.x * 7.0 + 0.35 * sin(q.y * 3.1), q.y * 0.4), 1.0, vec2<f32>(7.7, 3.1));
        let channel = smoothstep(0.6, 0.74, run) * raining * max(on_side, back) * smoothstep(0.15, 0.7, h);
        cover = cover * (1.0 - 0.8 * channel);
        // a shower on dust: the drops leave round clean marks with the dust pushed into a
        // rim round each, which stay when it dries
        let drop_cell = vnoise_f(q, 24.0, vec2<f32>(4.6, 9.9));
        let drop_k = dusty * clamp(smoothstep(0.03, 0.2, wet) + rain_now, 0.0, 1.0) * (1.0 - mud) * near;
        let drop_in = smoothstep(0.69, 0.73, drop_cell);
        let drop_rim = smoothstep(0.62, 0.68, drop_cell) - drop_in;
        cover = mix(cover, cover * (1.0 - 0.65 * drop_in) + 0.25 * drop_rim * c, drop_k);
        // the colours: road grime grey-brown, dust a pale earth, a shade paler up high
        let tone = 0.9 + 0.2 * vnoise_f(q, 2.3, vec2<f32>(0.9, 5.5));
        let grime = vec3<f32>(0.20, 0.17, 0.13);
        let dust_c = mix(vec3<f32>(0.29, 0.25, 0.19), vec3<f32>(0.36, 0.32, 0.26), smoothstep(0.3, 1.8, h));
        var col = mix(grime, dust_c, dusty);
        // slush and salt pale grey; once dry, the salt leaves white tide marks where each
        // splash ended and a faint white bloom over the rest
        col = mix(col, vec3<f32>(0.32, 0.31, 0.29), slush);
        let salt = slush * smoothstep(0.65, 0.15, wet) * (1.0 - mud);
        let tide = clamp(smoothstep(t - 3.0 * edge, t - edge, c) - smoothstep(t - edge, t + edge, c), 0.0, 1.0);
        col = mix(col, vec3<f32>(0.62, 0.62, 0.60), salt * clamp(0.08 + 0.9 * tide * near, 0.0, 1.0));
        cover = max(cover, salt * tide * 0.45 * near * step(0.05, c));
        // mud: dark brown wet, drying to a pale crust that cracks
        let mud_c = mix(vec3<f32>(0.12, 0.085, 0.05), vec3<f32>(0.32, 0.26, 0.19), dry);
        col = mix(col, mud_c, mud);
        let crack = 1.0 - smoothstep(0.0, 0.045, abs(vnoise_f(q, 11.0, vec2<f32>(3.3, 6.6)) - 0.5));
        col = col * (1.0 - 0.5 * crack * mud * near * smoothstep(0.4, 0.05, wet) * smoothstep(0.3, 0.6, cover));
        col = col * tone;
        // wet, the water fills its pores: darker (dust most of all - it goes to mud)
        col = col * mix(1.0, mix(0.6, 0.5, dusty), wet);
        // in a frost the slush in the arches freezes white-grey, and while it snows the
        // flakes stick to the wet spray low down, in clumps
        let frozen = frost * clump;
        let flakes = smoothstep(0.7, 0.8, vnoise_f(q, 9.0, vec2<f32>(8.8, 2.4)) * 0.7 + vnoise_f(q, 23.0, vec2<f32>(2.1, 6.3)) * 0.3) * snow_now * frost * clamp(spray * 1.5 - 0.2, 0.0, 1.0);
        let white = clamp(frozen * 0.6 + flakes * 0.8, 0.0, 1.0);
        col = mix(col, vec3<f32>(0.78, 0.80, 0.84), white);
        cover = max(cover, flakes * 0.8);
        // a pane takes it as a haze, thin and even (the wipers and the rain keep the
        // splashes off the glass, and through it they showed as a mottle over the seats)
        if (pane) {
            cover = min(c * 0.55 + clump * 0.4, 0.7) * (1.0 - 0.6 * channel);
            col = mix(col, vec3<f32>(0.30, 0.28, 0.25), 0.3 * (1.0 - wet));
        }
        // the glass the wipers have swept: wiped off there, as much as they cleared
        if (kind.w > 0.5) {
            cover = cover * (1.0 - wiped_off(i32(kind.z + 0.5), i32(kind.w + 0.5), p));
        }
        // wet dirt glossy, dry dust and salt chalk-matt, frozen slush a little icy
        dirt_rough = mix(mix(0.85, 0.97, max(dusty, salt)), 0.32, wet) - 0.2 * frozen;
        dirt_wet = wet;
        return vec4<f32>(col, clamp(cover, 0.0, 1.0));
    }
    return vec4<f32>(0.0);
}

