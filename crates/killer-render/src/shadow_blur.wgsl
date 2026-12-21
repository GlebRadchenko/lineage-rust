struct Tap {
    origin: vec2<f32>,
    extent: vec2<f32>,
    size: f32,
    weight: f32,
    pad: vec2<f32>,
};

@group(0) @binding(0) var<uniform> taps: array<Tap, 9>;
@group(0) @binding(1) var source: texture_2d<f32>;
@group(0) @binding(2) var tile_sampler: sampler;

struct Output {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> Output {
    let corner = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    var out: Output;
    out.position = vec4<f32>(corner.x * 2.0 - 1.0, 1.0 - corner.y * 2.0, 0.0, 1.0);
    out.uv = corner;
    return out;
}

// The nine taps in one draw, over every tile of the shadow atlas. The original adds nine quads with SrcAlpha/One
// blending onto a cleared tile, which gives rgb = sum(c * a * w) and alpha = sum((a * w)^2); every term is >= 0,
// so saturating the sum once equals saturating after each quad. Each tile clamps its taps to its own edges, like
// the ClampToEdge sampler on a texture of its own.
@fragment
fn fs_main(input: Output) -> @location(0) vec4<f32> {
    let size = taps[0].size;
    let atlas = vec2<f32>(textureDimensions(source));
    let tile = floor(input.position.xy / size);
    let uv = (input.position.xy - tile * size) / size;
    var sum = vec4<f32>(0.0);
    for (var i = 0u; i < 9u; i = i + 1u) {
        let tap = taps[i];
        let texel = clamp(tap.origin + uv * tap.extent, vec2<f32>(0.5), vec2<f32>(size - 0.5));
        let color = textureSampleLevel(source, tile_sampler, (tile * size + texel) / atlas, 0.0);
        let alpha = color.a * tap.weight;
        sum += vec4<f32>(color.rgb * alpha, alpha * alpha);
    }
    return clamp(sum, vec4<f32>(0.0), vec4<f32>(1.0));
}
