// Screen-space ambient occlusion, second step: a 5x5 box blur of the term, skipping the neighbours whose view depth
// differs too much from the centre's, since those then sit on different objects. Not part of the original client.
struct NearFar {
    // x: near plane, y: far plane.
    range: vec4<f32>,
};

// A neighbour closer to or farther from the camera than the centre pixel by more than this many units stops being
// mixed in; the occlusion radius is of the same order.
const BLUR_DEPTH: f32 = 40.0;

const BLUR: i32 = 2;

@group(0) @binding(0) var depth: texture_depth_2d;
@group(0) @binding(1) var term: texture_2d<f32>;
@group(0) @binding(2) var<uniform> bounds: NearFar;

struct Vertex { @builtin(position) position: vec4<f32>, @location(0) uv: vec2<f32> }

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> Vertex {
    let uv = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    return Vertex(vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0), uv);
}

/// The view-space distance of a texel of the depth copy, from its standard 0..1 depth; sky sits at the far plane.
fn view_z(texel: vec2<i32>, size: vec2<i32>) -> f32 {
    let clamped = clamp(texel, vec2<i32>(0), size - vec2<i32>(1));
    let loaded = textureLoad(depth, clamped, 0);
    if (loaded >= 1.0) {
        return bounds.range.y;
    }
    let near = bounds.range.x;
    let far = bounds.range.y;
    return near * far / (far - loaded * (far - near));
}

@fragment
fn fs_main(input: Vertex) -> @location(0) f32 {
    let size = vec2<i32>(textureDimensions(depth));
    let texel = clamp(vec2<i32>(input.uv * vec2<f32>(size)), vec2<i32>(0), size - vec2<i32>(1));
    let center = view_z(texel, size);
    var sum = 0.0;
    var taken = 0.0;
    for (var y = -BLUR; y <= BLUR; y++) {
        for (var x = -BLUR; x <= BLUR; x++) {
            let neighbour = clamp(texel + vec2<i32>(x, y), vec2<i32>(0), size - vec2<i32>(1));
            if (abs(view_z(neighbour, size) - center) <= BLUR_DEPTH) {
                sum += textureLoad(term, neighbour, 0).x;
                taken += 1.0;
            }
        }
    }
    return sum / taken;
}
