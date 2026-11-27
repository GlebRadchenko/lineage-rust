// Copies the scene's depth into the output-sized, single-sample depth buffer the interface pass tests against. When
// the source is at another size the four texels around the copied position are mixed in the inverse view distance,
// which is the quantity that is affine across the screen, so slanted planar surfaces stay planar through the copy; at
// the same size this degenerates to the nearest texel. The multisampled variant is this same source with the texture
// type replaced, reading the first sample of each pixel (see `resample.rs`).
@group(0) @binding(0) var source: texture_depth_2d;

struct Scales {
    // The view distances the copied depth 0.0 and 1.0 stand for: the near and the far plane of the camera.
    near_far: vec4<f32>,
};

@group(0) @binding(1) var<uniform> scales: Scales;

struct Vertex { @builtin(position) position: vec4<f32>, @location(0) uv: vec2<f32> }

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> Vertex {
    let uv = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    return Vertex(vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0), uv);
}

/// The inverse of the view distance a texel of the source stands for, from its standard 0..1 depth.
fn inverse_view(texel: vec2<i32>, size: vec2<i32>) -> f32 {
    let clamped = clamp(texel, vec2<i32>(0), size - vec2<i32>(1));
    let loaded = textureLoad(source, clamped, 0);
    let near = scales.near_far.x;
    let far = scales.near_far.y;
    return (far - loaded * (far - near)) / (near * far);
}

@fragment
fn fs_main(input: Vertex) -> @builtin(frag_depth) f32 {
    let size = vec2<i32>(textureDimensions(source));
    let at = input.uv * vec2<f32>(size) - vec2<f32>(0.5);
    let base = clamp(vec2<i32>(floor(at)), vec2<i32>(0), size - vec2<i32>(1));
    let weight = fract(at);
    let mixed = mix(
        mix(inverse_view(base, size), inverse_view(base + vec2<i32>(1, 0), size), weight.x),
        mix(inverse_view(base + vec2<i32>(0, 1), size), inverse_view(base + vec2<i32>(1, 1), size), weight.x),
        weight.y,
    );
    let near = scales.near_far.x;
    let far = scales.near_far.y;
    return clamp((far - mixed * near * far) / (far - near), 0.0, 1.0);
}
