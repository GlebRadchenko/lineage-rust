// Screen-space ambient occlusion, third step: the composite only writes the term, and its blending scales the
// destination colour already in the target by it, leaving the alpha of the target untouched (see
// `ambient_occlusion.rs`). Not part of the original client.
@group(0) @binding(0) var blurred: texture_2d<f32>;

struct Vertex { @builtin(position) position: vec4<f32>, @location(0) uv: vec2<f32> }

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> Vertex {
    let uv = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    return Vertex(vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0), uv);
}

@fragment
fn fs_main(input: Vertex) -> @location(0) vec4<f32> {
    let size = vec2<i32>(textureDimensions(blurred));
    let texel = clamp(vec2<i32>(input.uv * vec2<f32>(size)), vec2<i32>(0), size - vec2<i32>(1));
    let ao = textureLoad(blurred, texel, 0).x;
    return vec4<f32>(ao, ao, ao, 1.0);
}
