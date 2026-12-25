// Depth-only rasterization for the sun's shadow map (`Enhancements::sun_shadows`): the casters' depth from the
// light's point of view, with the same skinning `shadow.wgsl` (the pawn shadows) uses. The pipelines are created
// without a fragment stage (`sun_static` and `sun_skinned` in `pipeline.rs`), so no colour target is bound.

struct Camera {
    view_proj: mat4x4<f32>,
    view: mat4x4<f32>,
    eye: vec4<f32>,
    soft: vec4<f32>,
    relative_view_proj: mat4x4<f32>,
};

@group(0) @binding(0) var<uniform> camera: Camera;

// Static meshes, BSP and terrain: the shadow of the vertex alone; every other vertex attribute is in the buffer
// layout but not needed here. The turn is the one of `shader.wgsl`'s `turned_input`: a door stands where its pose is,
// not where its vertices were built.
struct StaticInput {
    @location(0) position: vec3<f32>,
    @location(12) pivot: vec4<f32>,
    @location(13) row_x: vec4<f32>,
    @location(14) row_y: vec4<f32>,
    @location(15) row_z: vec4<f32>,
};

@vertex
fn vs_static(input: StaticInput) -> @builtin(position) vec4<f32> {
    let offset = vec4<f32>(input.position - input.pivot.xyz, 1.0);
    let position = vec3<f32>(dot(input.row_x, offset), dot(input.row_y, offset), dot(input.row_z, offset));
    return camera.view_proj * vec4<f32>(position, 1.0);
}

struct Object {
    world: mat4x4<f32>,
    normal0: vec4<f32>,
    normal1: vec4<f32>,
    normal2: vec4<f32>,
    palette_offset: u32,
    bone_count: u32,
    zone: u32,
    sun_affect: u32,
    light_count: u32,
    sun_visible: u32,
    pad1: u32,
    pad2: u32,
    light_position: array<vec4<f32>, 8>,
    light_color: array<vec4<f32>, 8>,
    light_direction: array<vec4<f32>, 8>,
    light_attenuation: array<vec4<f32>, 8>,
    ambient: vec4<f32>,
    overlay: vec4<f32>,
};

@group(1) @binding(0) var<storage, read> objects: array<Object>;
@group(1) @binding(1) var<storage, read> palette: array<mat4x4<f32>>;

struct SkinnedInput {
    @location(0) position: vec3<f32>,
    @location(3) bones: vec4<u32>,
    @location(4) weights: vec4<f32>,
};

@vertex
fn vs_skinned(input: SkinnedInput, @builtin(instance_index) instance: u32) -> @builtin(position) vec4<f32> {
    let p = vec4<f32>(input.position, 1.0);
    let w = input.weights;
    let m0 = palette[objects[instance].palette_offset + min(input.bones.x, objects[instance].bone_count - 1u)];
    let m1 = palette[objects[instance].palette_offset + min(input.bones.y, objects[instance].bone_count - 1u)];
    let m2 = palette[objects[instance].palette_offset + min(input.bones.z, objects[instance].bone_count - 1u)];
    let m3 = palette[objects[instance].palette_offset + min(input.bones.w, objects[instance].bone_count - 1u)];
    let skinned = w.x * (m0 * p) + w.y * (m1 * p) + w.z * (m2 * p) + w.w * (m3 * p);
    return camera.view_proj * objects[instance].world * skinned;
}
