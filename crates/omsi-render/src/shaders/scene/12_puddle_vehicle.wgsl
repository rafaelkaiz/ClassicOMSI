
// Shade the complete local vehicle from the reflected eye. Main-camera ambient
// occlusion is not applicable to this view beneath the road.
@fragment
fn fs_puddle_vehicle_vanilla(packed: SceneInput) -> @location(0) vec4<f32> {
    let input = unpack_scene_varyings(packed);
    // One reflected camera for the complete vehicle, including its transparent panes.
    let plane = vehicle_reflection.plane;
    let height = dot(plane.xyz, input.world) - plane.w;
    if (height < 0.0 || material.emissive.w > 1.5) { discard; }
    let eye = camera.cam_pos.xyz - 2.0 * plane.xyz * (dot(plane.xyz, camera.cam_pos.xyz) - plane.w);
    var unused_vanilla = 0.0;
    return shade_vanilla(input, &unused_vanilla, eye);
}

@fragment
fn fs_puddle_chassis() -> @location(0) vec4<f32> {
    return vec4<f32>(camera.ambient.rgb * 0.025, 1.0);
}
