// Brings a scene rendered at another resolution to the output size: a box of bilinear taps over the footprint of each
// output pixel when shrinking, a single bilinear tap when enlarging.
struct Params {
    // x: taps per axis, yz: the size of one output pixel in uv.
    footprint: vec4<f32>,
}

@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var source_sampler: sampler;
@group(0) @binding(2) var<uniform> params: Params;

struct Vertex { @builtin(position) position: vec4<f32>, @location(0) uv: vec2<f32> }

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> Vertex {
    let uv = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    return Vertex(vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0), uv);
}

@fragment
fn fs_main(input: Vertex) -> @location(0) vec4<f32> {
    let taps = i32(params.footprint.x);
    var sum = vec4<f32>(0.0);
    for (var y = 0; y < taps; y++) {
        for (var x = 0; x < taps; x++) {
            let offset = (vec2<f32>(f32(x), f32(y)) + 0.5) / f32(taps) - 0.5;
            sum += textureSampleLevel(source, source_sampler, input.uv + offset * params.footprint.yz, 0.0);
        }
    }
    return sum / f32(taps * taps);
}
