// FXAA 3.11 (quality path) over the finished, tone-mapped scene. Not part of the original client.
@group(0) @binding(0) var frame: texture_2d<f32>;
@group(0) @binding(1) var frame_sampler: sampler;

struct Vertex { @builtin(position) position: vec4<f32>, @location(0) uv: vec2<f32> }

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> Vertex {
    let uv = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    return Vertex(vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0), uv);
}

const EDGE_THRESHOLD_MIN: f32 = 0.0312;
const EDGE_THRESHOLD_MAX: f32 = 0.125;
const SUBPIXEL_QUALITY: f32 = 0.75;
const SEARCH_STEPS: i32 = 12;

fn luma(rgb: vec3<f32>) -> f32 {
    return dot(rgb, vec3<f32>(0.299, 0.587, 0.114));
}

fn tap(uv: vec2<f32>) -> f32 {
    return luma(textureSampleLevel(frame, frame_sampler, uv, 0.0).rgb);
}

fn search_step(index: i32) -> f32 {
    if (index < 5) {
        return 1.0;
    }
    if (index == 5) {
        return 1.5;
    }
    if (index < 10) {
        return 2.0;
    }
    if (index == 10) {
        return 4.0;
    }
    return 8.0;
}

@fragment
fn fs_main(input: Vertex) -> @location(0) vec4<f32> {
    let texel = 1.0 / vec2<f32>(textureDimensions(frame));
    let uv = input.uv;
    let center = textureSampleLevel(frame, frame_sampler, uv, 0.0);
    let m = luma(center.rgb);
    let ny = tap(uv + vec2<f32>(0.0, -1.0) * texel);
    let py = tap(uv + vec2<f32>(0.0, 1.0) * texel);
    let nx = tap(uv + vec2<f32>(-1.0, 0.0) * texel);
    let px = tap(uv + vec2<f32>(1.0, 0.0) * texel);
    let lowest = min(m, min(min(ny, py), min(nx, px)));
    let highest = max(m, max(max(ny, py), max(nx, px)));
    let range = highest - lowest;
    if (range < max(EDGE_THRESHOLD_MIN, highest * EDGE_THRESHOLD_MAX)) {
        return center;
    }
    let nx_ny = tap(uv + vec2<f32>(-1.0, -1.0) * texel);
    let px_ny = tap(uv + vec2<f32>(1.0, -1.0) * texel);
    let nx_py = tap(uv + vec2<f32>(-1.0, 1.0) * texel);
    let px_py = tap(uv + vec2<f32>(1.0, 1.0) * texel);

    // Second derivatives along each axis tell whether the edge runs horizontally or vertically.
    let along_y = abs(nx_ny + nx_py - 2.0 * nx) + 2.0 * abs(ny + py - 2.0 * m) + abs(px_ny + px_py - 2.0 * px);
    let along_x = abs(nx_ny + px_ny - 2.0 * ny) + 2.0 * abs(nx + px - 2.0 * m) + abs(nx_py + px_py - 2.0 * py);
    let horizontal = along_y >= along_x;

    let negative = select(nx, ny, horizontal);
    let positive = select(px, py, horizontal);
    let negative_gradient = negative - m;
    let positive_gradient = positive - m;
    let toward_negative = abs(negative_gradient) >= abs(positive_gradient);
    let gradient = 0.25 * max(abs(negative_gradient), abs(positive_gradient));
    var step_length = select(texel.x, texel.y, horizontal);
    var local_average = 0.5 * (positive + m);
    if (toward_negative) {
        step_length = -step_length;
        local_average = 0.5 * (negative + m);
    }

    // Walk along the edge in both directions until its luma leaves the edge's average.
    var edge_uv = uv;
    if (horizontal) {
        edge_uv.y += step_length * 0.5;
    } else {
        edge_uv.x += step_length * 0.5;
    }
    let along = select(vec2<f32>(0.0, texel.y), vec2<f32>(texel.x, 0.0), horizontal);
    var back_uv = edge_uv - along;
    var front_uv = edge_uv + along;
    var back_end = tap(back_uv) - local_average;
    var front_end = tap(front_uv) - local_average;
    var back_reached = abs(back_end) >= gradient;
    var front_reached = abs(front_end) >= gradient;
    for (var index = 1; index < SEARCH_STEPS; index++) {
        if (back_reached && front_reached) {
            break;
        }
        if (!back_reached) {
            back_uv -= along * search_step(index);
            back_end = tap(back_uv) - local_average;
            back_reached = abs(back_end) >= gradient;
        }
        if (!front_reached) {
            front_uv += along * search_step(index);
            front_end = tap(front_uv) - local_average;
            front_reached = abs(front_end) >= gradient;
        }
    }

    let back_distance = select(uv.y - back_uv.y, uv.x - back_uv.x, horizontal);
    let front_distance = select(front_uv.y - uv.y, front_uv.x - uv.x, horizontal);
    let nearest = min(back_distance, front_distance);
    let center_below_average = m < local_average;
    let back_correct = (back_end < 0.0) != center_below_average;
    let front_correct = (front_end < 0.0) != center_below_average;
    let correct = select(front_correct, back_correct, back_distance < front_distance);
    let edge_offset = select(0.0, 0.5 - nearest / (back_distance + front_distance), correct);

    // Single-pixel detail (thin lines, sparkles) is softened by its contrast against the 3x3 neighbourhood.
    let average = (2.0 * (ny + py + nx + px) + nx_ny + px_ny + nx_py + px_py) / 12.0;
    let subpixel = clamp(abs(average - m) / range, 0.0, 1.0);
    let smooth_subpixel = (3.0 - 2.0 * subpixel) * subpixel * subpixel;
    let offset = max(edge_offset, smooth_subpixel * smooth_subpixel * SUBPIXEL_QUALITY);

    var final_uv = uv;
    if (horizontal) {
        final_uv.y += offset * step_length;
    } else {
        final_uv.x += offset * step_length;
    }
    return vec4<f32>(textureSampleLevel(frame, frame_sampler, final_uv, 0.0).rgb, center.a);
}
