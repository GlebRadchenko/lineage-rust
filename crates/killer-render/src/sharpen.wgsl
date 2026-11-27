// Contrast-adaptive sharpening (AMD FidelityFX CAS, five-tap form) over the finished, tone-mapped scene. Exact texel
// loads because the pass runs 1:1 over its input. Not part of the original client.
@group(0) @binding(0) var frame: texture_2d<f32>;
@group(0) @binding(1) var frame_sampler: sampler;
@group(0) @binding(2) var<uniform> strength: f32;

struct Vertex { @builtin(position) position: vec4<f32>, @location(0) uv: vec2<f32> }

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> Vertex {
    let uv = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    return Vertex(vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0), uv);
}

fn load(center: vec2<i32>, offset: vec2<i32>, size: vec2<i32>) -> vec3<f32> {
    let at = clamp(center + offset, vec2<i32>(0), size - vec2<i32>(1));
    return textureLoad(frame, at, 0).rgb;
}

@fragment
fn fs_main(input: Vertex) -> @location(0) vec4<f32> {
    let size = vec2<i32>(textureDimensions(frame));
    let center = min(vec2<i32>(floor(input.uv * vec2<f32>(size))), size - vec2<i32>(1));
    let sampled = textureLoad(frame, center, 0);
    let c = sampled.rgb;
    let alpha = sampled.a;
    // Up, left, right and down neighbours, clamped to the texture bounds.
    let a = load(center, vec2<i32>(0, -1), size);
    let b = load(center, vec2<i32>(-1, 0), size);
    let d = load(center, vec2<i32>(1, 0), size);
    let e = load(center, vec2<i32>(0, 1), size);
    let mn = min(a, min(b, min(c, min(d, e))));
    let mx = max(a, max(b, max(c, max(d, e))));
    var rgb = c;
    // Equal minimum and maximum mean equal texels: keep the result bit-identical instead of rebuilding the centre
    // through the weights.
    if (!all(mn == mx)) {
        let amp = sqrt(clamp(min(mn, vec3<f32>(1.0) - mx) / max(mx, vec3<f32>(1e-5)), vec3<f32>(0.0), vec3<f32>(1.0)));
        let w = amp * (-1.0 / mix(8.0, 5.0, strength));
        rgb = clamp(((c + (a + b + d + e) * w) / (1.0 + 4.0 * w)), vec3<f32>(0.0), vec3<f32>(1.0));
    }
    return vec4<f32>(rgb, alpha);
}
