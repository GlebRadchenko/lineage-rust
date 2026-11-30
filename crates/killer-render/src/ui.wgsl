struct Screen {
    size: vec2<f32>,
    snap: vec2<f32>,
};

@group(0) @binding(0) var<uniform> screen: Screen;
@group(1) @binding(0) var ui_texture: texture_2d<f32>;
@group(1) @binding(1) var ui_sampler: sampler;

const LOD_BIAS: f32 = -0.5;

struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
    @location(3) uv_rect: vec4<f32>,
    @location(4) alpha_floor: f32,
};

struct VertexOutput {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) @interpolate(flat) uv_rect: vec4<f32>,
    @location(3) @interpolate(flat) alpha_floor: f32,
};

@vertex
fn vs_main(input: VertexInput) -> VertexOutput {
    var out: VertexOutput;
    var position = input.position.xy;
    if (screen.snap.x > 0.0 && screen.snap.x != 1.0) {
        position = floor(position * screen.snap.x + 0.5) / screen.snap.x;
    }
    let ndc = vec2<f32>(position.x / screen.size.x * 2.0 - 1.0, 1.0 - position.y / screen.size.y * 2.0);
    out.clip = vec4<f32>(ndc, input.position.z, 1.0);
    out.uv = input.uv;
    out.color = input.color;
    out.uv_rect = input.uv_rect;
    out.alpha_floor = input.alpha_floor;
    return out;
}

@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> {
    let half = 0.5 / vec2<f32>(textureDimensions(ui_texture));
    let middle = (input.uv_rect.xy + input.uv_rect.zw) * 0.5;
    let uv = clamp(input.uv, min(input.uv_rect.xy + half, middle), max(input.uv_rect.zw - half, middle));
    // A texture of the pack has twice the texels: without the bias an interface enlarged to less than that blends
    // in its half-size level, and with it the softness of the original.
    let texel = textureSampleBias(ui_texture, ui_sampler, uv, LOD_BIAS);
    return vec4<f32>(texel.rgb * input.color.rgb, max(texel.a, input.alpha_floor) * input.color.a);
}
