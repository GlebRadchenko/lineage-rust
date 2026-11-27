// Screen-space ambient occlusion, first step: the term is estimated in view space from the depth the renderer
// copied for the effect and the inverse projection (view space keeps the numbers small; see `ambient_occlusion.rs`), from 16 hemisphere samples around a normal estimated from
// neighbouring reconstructed positions; occlusion counts against the view distance, which the projection's w column
// carries. Samples read the depth with `textureLoad` only, so the shader passes strict uniformity analysis. Not part
// of the original client.
struct Params {
    // The camera's projection (view space to clip space) and its inverse at the output size, and the eye in view
    // space, which is the origin.
    proj: mat4x4<f32>,
    inv_proj: mat4x4<f32>,
    eye: vec4<f32>,
    // x: near plane, y: far plane, z: occlusion search radius, w: strength.
    range: vec4<f32>,
    // The scene's fog in view depth, x: where it starts, y: where it is complete; no fog when y is not past x.
    fog: vec4<f32>,
};

// A surface reaching further than this in front of the tangent plane through the pixel occludes it, in world units.
// A flat plane, however slanted, never does, and the sub-pixel reading error of a steeply slanted one stays under it,
// while a proper crease reaches far more.
const BIAS: f32 = 2.0;

// How much of the surface's per-pixel depth slope joins the threshold. The depth the occlusion reads from carries a
// sub-pixel offset: the pixel it names is half a texel wide, the multisampled copy takes the first sample away from
// the pixel's centre, and a copied-over depth mixes neighbouring texels, all of which shift the reading of a slanted
// plane by part of its slope per pixel; the height the kernel samples keep above the surface carries the rest.
const SLOPE_BIAS: f32 = 1.5;

// The effect starts to fade at the start distance and is fully gone at the end one, so fogged scenery is not
// darkened. A character is roughly 45-55 units tall.
const FADE: vec2<f32> = vec2<f32>(4000.0, 6000.0);

const SAMPLES: u32 = 16u;

@group(0) @binding(0) var depth: texture_depth_2d;
@group(0) @binding(1) var<uniform> params: Params;

struct Vertex { @builtin(position) position: vec4<f32>, @location(0) uv: vec2<f32> }

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> Vertex {
    let uv = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    return Vertex(vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0), uv);
}

/// The view-space position of a texel of the depth copy, with the view distance in the w. For the sky (depth 1.0)
/// this is the position at the far plane along the pixel's ray.
fn position_at(texel: vec2<i32>, size: vec2<i32>) -> vec4<f32> {
    let clamped = clamp(texel, vec2<i32>(0), size - vec2<i32>(1));
    let loaded = textureLoad(depth, clamped, 0);
    let uv = (vec2<f32>(clamped) + 0.5) / vec2<f32>(size);
    let ndc = vec3<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, loaded);
    let unprojected = params.inv_proj * vec4<f32>(ndc, 1.0);
    let distance = 1.0 / unprojected.w;
    return vec4<f32>(unprojected.xyz / unprojected.w, distance);
}

fn noise(texel: vec2<f32>) -> f32 {
    return fract(52.9829189 * fract(dot(texel, vec2<f32>(0.06711056, 0.00583715))));
}

/// The AO term itself: 1.0 means nothing occludes the pixel. The sky keeps it at 1.0.
@fragment
fn fs_main(input: Vertex) -> @location(0) f32 {
    let size = vec2<i32>(textureDimensions(depth));
    let texel = clamp(vec2<i32>(input.uv * vec2<f32>(size)), vec2<i32>(0), size - vec2<i32>(1));
    if (textureLoad(depth, texel, 0) >= 1.0) {
        return 1.0;
    }
    let center = position_at(texel, size);
    let left = center.xyz - position_at(texel - vec2<i32>(1, 0), size).xyz;
    let right = position_at(texel + vec2<i32>(1, 0), size).xyz - center.xyz;
    let down = center.xyz - position_at(texel - vec2<i32>(0, 1), size).xyz;
    let up = position_at(texel + vec2<i32>(0, 1), size).xyz - center.xyz;
    let across = select(right, left, dot(left, left) < dot(right, right));
    let along = select(up, down, dot(down, down) < dot(up, up));
    // Where the differences along both axes degenerate (a single texel of a thin sliver) the surface cannot be
    // reconstructed, so the pixel stays unshaded.
    if (dot(across, across) + dot(along, along) < 1e-12) {
        return 1.0;
    }
    // At the screen border one of the two steps clamps to the pixel itself; use the other side.
    var across_n = across;
    var along_n = along;
    if (texel.x == 0) { across_n = right; }
    if (texel.x == size.x - 1) { across_n = left; }
    if (texel.y == 0) { along_n = up; }
    if (texel.y == size.y - 1) { along_n = down; }
    var normal = normalize(cross(across_n, along_n));
    if (dot(normal, center.xyz - params.eye.xyz) > 0.0) {
        normal = -normal;
    }
    let rotation = noise(vec2<f32>(texel) + 0.5);
    var helper = vec3<f32>(0.0, 1.0, 0.0);
    if (abs(normal.y) > 0.9) {
        helper = vec3<f32>(1.0, 0.0, 0.0);
    }
    let tangent = normalize(cross(normal, helper));
    let bitangent = cross(normal, tangent);
    // How far the surface moves along the view ray per pixel: the depth threshold widens with it (see `SLOPE_BIAS`).
    let ray = normalize(center.xyz - params.eye.xyz);
    let slope = max(abs(dot(across_n, ray)), abs(dot(along_n, ray)));
    var occlusion = 0.0;
    for (var sample = 0u; sample < SAMPLES; sample++) {
        let angle = f32(sample) * 2.39996323 + rotation * 6.2831853;
        // The spiral spreads the elevations over the hemisphere and the reach over the radius, and both wander off
        // their exact grids with the per-pixel rotation.
        let elevated = mix(0.15, 0.99, fract((f32(sample) + 0.5) * 0.61803399));
        let reach = params.range.z * mix(0.25, 1.0, fract((f32(sample) + 0.5) * 0.75487766));
        let direction = normal * elevated + (tangent * cos(angle) + bitangent * sin(angle)) * sqrt(1.0 - elevated * elevated);
        let point = center.xyz + direction * reach;
        let clip = params.proj * vec4<f32>(point, 1.0);
        if (clip.w <= 0.0) {
            continue;
        }
        let ndc = clip.xyz / clip.w;
        // The texel a sample lands in is floored, the same convention `position_at` reads back with, so a sample
        // never reads half a texel to the side (a plain truncation rounds the negative axes the wrong way).
        let projected = vec2<i32>(floor((vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5)) * vec2<f32>(size)));
        let surface = position_at(clamp(projected, vec2<i32>(0), size - vec2<i32>(1)), size);
        // Occluded when the surface read under the sample both sticks out in front of the tangent plane through this
        // pixel (a flat plane, however slanted, never does) and is closer to the camera than the sample is, which a
        // crease's far side is not; occlusion against surfaces at another depth entirely fades through the weight.
        let hidden = dot(surface.xyz - center.xyz, normal) > BIAS && surface.w < clip.w - (BIAS + SLOPE_BIAS * slope);
        let weight = smoothstep(0.0, 1.0, params.range.z / abs(clip.w - surface.w));
        occlusion += select(0.0, weight, hidden);
    }
    let shaded = clamp(1.0 - params.range.w * occlusion / f32(SAMPLES), 0.0, 1.0);
    // Scenery inside the fog shows the fog's colour, which nothing occludes: the shading leaves at the rate the fog
    // comes, or a tree in a marsh keeps dark rims around every leaf of its washed-out crown.
    var kept = 1.0 - smoothstep(FADE.x, FADE.y, center.w);
    if (params.fog.y > params.fog.x) {
        kept *= 1.0 - clamp((center.w - params.fog.x) / (params.fog.y - params.fog.x), 0.0, 1.0);
    }
    return mix(1.0, shaded, kept);
}
