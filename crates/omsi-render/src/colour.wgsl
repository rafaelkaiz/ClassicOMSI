// The picture keeps sRGB-encoded numbers, so a blend mixes them as Direct3D 9 does. Off on
// OpenGL, whose sRGB target encodes by itself and blends linear light.
const ENCODED_PICTURE: bool = true;

fn picture_colour(c: vec3<f32>) -> vec3<f32> {
    if (ENCODED_PICTURE) {
        return srgb_encode(c);
    }
    return c;
}

// The alpha that lays `c` over `behind` in the encoded picture as `a` does in linear light,
// for the effects OMSI 2 has not: falling rain, drops and mirrored streets are light.
fn picture_alpha(c: vec3<f32>, a: f32, behind: vec3<f32>) -> f32 {
    let weights = vec3<f32>(0.2126, 0.7152, 0.0722);
    let over = dot(max(c, vec3<f32>(0.0)), weights);
    let under = dot(max(behind, vec3<f32>(0.0)), weights);
    let coded = srgb_encode(vec3<f32>(over, under, mix(under, over, a)));
    if (!ENCODED_PICTURE || abs(coded.x - coded.y) < 0.004) {
        return a;
    }
    return clamp((coded.z - coded.y) / (coded.x - coded.y), 0.0, 1.0);
}

fn srgb_encode(c: vec3<f32>) -> vec3<f32> {
    let x = max(c, vec3<f32>(0.0));
    return select(1.055 * pow(x, vec3<f32>(1.0 / 2.4)) - 0.055, x * 12.92, x <= vec3<f32>(0.0031308));
}
fn srgb_decode(c: vec3<f32>) -> vec3<f32> {
    let x = max(c, vec3<f32>(0.0));
    return select(pow((x + 0.055) / 1.055, vec3<f32>(2.4)), x / 12.92, x <= vec3<f32>(0.04045));
}
