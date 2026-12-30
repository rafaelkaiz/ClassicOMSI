//WR struct WindowReflections {
//WR     info: vec4<f32>,
//WR     shares: array<vec4<f32>, 4>,
//WR     buses: array<vec4<f32>, 4>,
//WR     planes: array<vec4<f32>, 4>,
//WR     view_proj: array<mat4x4<f32>, 4>,
//WR     bodies: array<vec4<f32>, 16>,
//WR     glass: array<vec4<f32>, 4>,
//WR };
//WR @group(0) @binding(20) var t_window_refl: texture_2d_array<f32>;
//WR @group(0) @binding(21) var<uniform> window_refl: WindowReflections;
//WR
//WR // How much of OMSI's fixed picture (`[matl_envmap]`) a surface shows: none on the buses that
//WR // mirror the street instead.
//WR fn fixed_picture(world: vec3<f32>) -> f32 {
//WR     var share = 1.0;
//WR     for (var k = 0; k < i32(window_refl.info.y); k = k + 1) {
//WR         let middle = window_refl.bodies[2 * k];
//WR         let half = window_refl.bodies[2 * k + 1];
//WR         let d = world - middle.xyz;
//WR         let c = cos(middle.w);
//WR         let s = sin(middle.w);
//WR         let at = abs(vec3<f32>(d.x * c - d.y * s, d.x * s + d.y * c, d.z));
//WR         if (all(at < half.xyz)) {
//WR             share = min(share, 1.0 - half.w);
//WR         }
//WR     }
//WR     return share;
//WR }
//WR
//WR // One picture of the street where `uv` lies, blurred by `blur`.
//WR fn window_picture(k: i32, uv: vec2<f32>, blur: f32) -> vec3<f32> {
//WR     let size = vec2<f32>(textureDimensions(t_window_refl));
//WR     let taps = select(1, 16, blur > 0.0);
//WR     var c = vec3<f32>(0.0);
//WR     for (var i = 0; i < taps; i = i + 1) {
//WR         let turn = f32(i) * 2.39996;
//WR         let off = vec2<f32>(cos(turn) * size.y / size.x, sin(turn)) * blur * sqrt(f32(i) / 16.0);
//WR         c = c + textureSampleLevel(t_window_refl, s_ao, clamp(uv + off, vec2<f32>(0.0), vec2<f32>(1.0)), k, 0.0).rgb;
//WR     }
//WR     return c / f32(taps);
//WR }
//WR
//WR // The street a side of the bus mirrors (`window_reflections.rs`): rgb blurred by `blur`
//WR // (a share of the picture's height), and how much of it shows on a surface that mirrors
//WR // `base` of the light seen straight on and `rim` more along it. A pane bent round a corner
//WR // takes over the picture of the side it turns to; a pane that hardly bends mirrors almost as
//WR // a flat one, or the few triangles it is made of would show as kinks.
//WR fn window_reflection(world: vec3<f32>, n_in: vec3<f32>, eye: vec3<f32>, base: f32, rim: f32, blur: f32) -> vec4<f32> {
//WR     let v = normalize(world - eye);
//WR     let n = n_in * select(1.0, -1.0, dot(n_in, v) > 0.0);
//WR     let upright = 1.0 - smoothstep(0.5, 0.8, abs(n.z));
//WR     var own = vec4<f32>(0.0, 0.0, -1.0, 0.0);
//WR     var fit = -1e9;
//WR     var bent = vec4<f32>(0.0, 0.0, -1.0, 0.0);
//WR     for (var k = 0; k < i32(window_refl.info.x); k = k + 1) {
//WR         let plane = window_refl.planes[k];
//WR         let along = dot(plane.xyz, n);
//WR         let r = reflect(v, normalize(mix(n, plane.xyz, mix(0.7, 0.8, smoothstep(0.75, 0.95, along)))));
//WR         let down = max(world.z - window_refl.shares[k].w, 0.0) / max(-r.z, 1e-3);
//WR         let far = world + r * min(down, window_refl.glass[k].x);
//WR         let q = window_refl.view_proj[k] * vec4<f32>(far, 1.0);
//WR         if (along < -0.2 || q.w <= 0.0 || distance(world, window_refl.buses[k].xyz) > window_refl.buses[k].w) {
//WR             continue;
//WR         }
//WR         let ndc = q.xy / q.w;
//WR         let edge = 1.0 - smoothstep(0.9, 1.0, max(abs(ndc.x), abs(ndc.y)));
//WR         let uv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
//WR         let off = abs(dot(plane.xyz, world) + plane.w);
//WR         let near = step(off, window_refl.shares[k].y);
//WR         let w = edge * near * smoothstep(0.75, 0.95, along) * window_refl.shares[k].z;
//WR         let fits = w - off - 20.0 * (1.0 - along);
//WR         if (w > 0.0 && fits > fit) {
//WR             fit = fits;
//WR             own = vec4<f32>(uv, f32(k), w);
//WR         }
//WR         let loose = edge * smoothstep(-0.2, 0.0, along) * upright * window_refl.shares[k].z;
//WR         if (loose > bent.w) {
//WR             bent = vec4<f32>(uv, f32(k), loose);
//WR         }
//WR     }
//WR     bent.w = bent.w * (1.0 - own.w);
//WR     let whole = own.w + bent.w;
//WR     if (whole <= 0.0) {
//WR         return vec4<f32>(0.0);
//WR     }
//WR     var c = vec3<f32>(0.0);
//WR     if (own.w > 0.0) {
//WR         c = c + window_picture(i32(own.z), own.xy, blur) * own.w;
//WR     }
//WR     if (bent.w > 0.0) {
//WR         c = c + window_picture(i32(bent.z), bent.xy, blur) * bent.w;
//WR     }
//WR     let share = max(window_refl.shares[max(i32(own.z), 0)].x * own.w, window_refl.shares[max(i32(bent.z), 0)].x * bent.w) / max(max(own.w, bent.w), 1e-4);
//WR     let facing = clamp(-dot(v, n), 0.0, 1.0);
//WR     let glass = window_refl.glass[select(i32(bent.z), i32(own.z), own.w > 0.0)];
//WR     let seen = c / whole;
//WR     let lit = mix(1.0, smoothstep(0.0, 0.12, max(seen.r, max(seen.g, seen.b))), glass.w);
//WR     return vec4<f32>(seen, lit * share * whole * (base * glass.y + rim * glass.z * pow(1.0 - facing, 5.0)));
//WR }
