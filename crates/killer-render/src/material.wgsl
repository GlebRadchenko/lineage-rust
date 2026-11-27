const OP_SELECT_TEXTURE: u32 = 0u;
const OP_SELECT_CURRENT: u32 = 1u;
const OP_MODULATE: u32 = 2u;
const OP_MODULATE_2X: u32 = 3u;
const OP_MODULATE_4X: u32 = 4u;
const OP_ADD: u32 = 5u;
const OP_SUBTRACT: u32 = 6u;
const OP_BLEND_TEXTURE_ALPHA: u32 = 7u;
const OP_BLEND_DIFFUSE_ALPHA: u32 = 8u;
const OP_BLEND_CURRENT_ALPHA: u32 = 9u;
const OP_BLEND_FACTOR_ALPHA: u32 = 10u;
const OP_MODULATE_ALPHA_ADD_COLOR: u32 = 11u;
const OP_MULTIPLY_ADD: u32 = 12u;
const ALPHA_TEXTURE: u32 = 0u;
const ALPHA_CURRENT: u32 = 1u;
const ALPHA_DIFFUSE: u32 = 2u;
const ALPHA_TFACTOR: u32 = 3u;
const ALPHA_MODULATE: u32 = 4u;
const ALPHA_ADD: u32 = 5u;
const SOURCE_TEXTURE: u32 = 0u;
const SOURCE_CUBE: u32 = 1u;
const SOURCE_FACTOR: u32 = 2u;
const SOURCE_DIFFUSE: u32 = 3u;
const COORD_STREAM0: u32 = 0u;
const COORD_STREAM1: u32 = 1u;
const COORD_CAMERA_ENV: u32 = 2u;
const COORD_WORLD_ENV: u32 = 3u;

fn stage_uv(slot: u32, uv: vec2<f32>) -> vec2<f32> {
    let p = vec3<f32>(uv, 1.0);
    return vec2<f32>(dot(material.uv_u[slot].xyz, p), dot(material.uv_v[slot].xyz, p));
}

fn reflection(input: VertexOutput, camera_space: bool) -> vec3<f32> {
    let view_dir = normalize(input.world_pos - camera.eye.xyz);
    let r = reflect(view_dir, normalize(input.normal));
    if (camera_space) {
        return (camera.view * vec4<f32>(r, 0.0)).xyz;
    }
    return r;
}

fn sample_stage(slot: u32, input: VertexOutput, coord: u32, frame: u32) -> vec4<f32> {
    var uv = input.uv;
    if (coord == COORD_STREAM1) {
        uv = input.mask_uv;
    } else if (coord == 7u) {
        uv = input.normal.xy / input.normal.z;
    } else if (coord == 4u || coord == 5u) {
        let projected = material.projection[slot] * vec4<f32>(input.world_pos, 1.0);
        uv = projected.xy / select(1.0, projected.z, coord == 5u);
    } else if (coord == COORD_CAMERA_ENV || coord == COORD_WORLD_ENV) {
        let r = reflection(input, coord == COORD_CAMERA_ENV);
        uv = r.xy * 0.5 + 0.5;
    }
    uv = stage_uv(slot, uv);
    switch slot {
        case 0u: {
            return textureSampleBias(stage_texture0, stage_sampler0, uv, frame, DEFAULT_TEX_MIP_BIAS);
        }
        case 1u: {
            return textureSampleBias(stage_texture1, stage_sampler1, uv, frame, DEFAULT_TEX_MIP_BIAS);
        }
        case 2u: {
            return textureSampleBias(stage_texture2, stage_sampler2, uv, frame, DEFAULT_TEX_MIP_BIAS);
        }
        case 3u: {
            return textureSampleBias(stage_texture3, stage_sampler3, uv, frame, DEFAULT_TEX_MIP_BIAS);
        }
        case 4u: {
            return textureSampleBias(stage_texture4, stage_sampler4, uv, frame, DEFAULT_TEX_MIP_BIAS);
        }
        case 5u: {
            return textureSampleBias(stage_texture5, stage_sampler5, uv, frame, DEFAULT_TEX_MIP_BIAS);
        }
        case 6u: {
            return textureSampleBias(stage_texture6, stage_sampler6, uv, frame, DEFAULT_TEX_MIP_BIAS);
        }
        default: {
            return textureSampleBias(stage_texture7, stage_sampler7, uv, frame, DEFAULT_TEX_MIP_BIAS);
        }
    }
}

fn stage_source(slot: u32, input: VertexOutput, diffuse: vec4<f32>) -> vec4<f32> {
    let stage = material.stages[slot];
    let source = (stage.flags >> 1u) & 7u;
    let coord = (stage.flags >> 4u) & 7u;
    switch source {
        case SOURCE_CUBE: {
            var direction = reflection(input, coord == COORD_CAMERA_ENV);
            if (coord == COORD_CAMERA_ENV) {
                direction = (material.projection[slot] * vec4<f32>(direction, 1.0)).xyz;
            }
            return textureSample(cube_texture, cube_sampler, direction);
        }
        case SOURCE_FACTOR: {
            return material.tfactor;
        }
        case SOURCE_DIFFUSE: {
            return diffuse;
        }
        case 4u: {
            let normal = (material.projection[slot] * vec4<f32>(input.normal, 0.0)).xyz;
            return textureSample(cube_texture, cube_sampler, normal);
        }
        default: {
            return sample_stage(slot, input, coord, stage.frame);
        }
    }
}

fn combine_color(op: u32, arg1: vec4<f32>, arg2: vec4<f32>, src: vec4<f32>, current: vec4<f32>, diffuse: vec4<f32>, current_alpha: f32) -> vec3<f32> {
    switch op {
        case OP_SELECT_TEXTURE: {
            return src.rgb;
        }
        case OP_SELECT_CURRENT: {
            return current.rgb;
        }
        case OP_MODULATE: {
            return arg1.rgb * arg2.rgb;
        }
        case OP_MODULATE_2X: {
            return arg1.rgb * arg2.rgb * 2.0;
        }
        case OP_MODULATE_4X: {
            return arg1.rgb * arg2.rgb * 4.0;
        }
        case OP_ADD: {
            return arg1.rgb + arg2.rgb;
        }
        case OP_SUBTRACT: {
            return arg1.rgb - arg2.rgb;
        }
        case OP_BLEND_TEXTURE_ALPHA: {
            return mix(arg2.rgb, arg1.rgb, src.a);
        }
        case OP_BLEND_DIFFUSE_ALPHA: {
            return mix(arg2.rgb, arg1.rgb, diffuse.a);
        }
        case OP_BLEND_CURRENT_ALPHA: {
            return mix(arg2.rgb, arg1.rgb, current_alpha);
        }
        case OP_BLEND_FACTOR_ALPHA: {
            return mix(arg2.rgb, arg1.rgb, material.tfactor.a);
        }
        case OP_MODULATE_ALPHA_ADD_COLOR: {
            return arg1.rgb + arg1.a * arg2.rgb;
        }
        case OP_MULTIPLY_ADD: {
            return material.tfactor.rgb * src.rgb + current.rgb;
        }
        case 13u: {
            return mix(material.tfactor.rgb, current.rgb, src.a);
        }
        case 14u: {
            return mix(material.tfactor.rgb, src.rgb, diffuse.a);
        }
        case 15u: {
            return current.rgb * src.a;
        }
        case 16u: {
            return arg1.rgb + arg2.rgb - vec3<f32>(0.5);
        }
        case 17u: {
            return (arg1.rgb + arg2.rgb - vec3<f32>(0.5)) * 2.0;
        }
        case 18u: {
            return arg1.rgb + arg2.rgb * (vec3<f32>(1.0) - arg1.rgb);
        }
        case 19u: {
            return arg1.rgb + arg2.rgb * (1.0 - src.a);
        }
        case 20u: {
            return arg1.rgb * arg2.rgb + vec3<f32>(arg1.a);
        }
        case 21u: {
            return arg1.rgb + (1.0 - arg1.a) * arg2.rgb;
        }
        case 22u: {
            return (vec3<f32>(1.0) - arg1.rgb) * arg2.rgb + vec3<f32>(arg1.a);
        }
        case 24u: {
            return arg1.rgb;
        }
        case 25u: {
            return current.rgb + arg1.rgb * arg2.rgb;
        }
        case 26u: {
            return vec3<f32>(dot(arg1.rgb * 2.0 - vec3<f32>(1.0), arg2.rgb * 2.0 - vec3<f32>(1.0)));
        }
        default: {
            return current.rgb;
        }
    }
}

fn combine_alpha(op: u32, src: vec4<f32>, current: vec4<f32>, diffuse: vec4<f32>) -> f32 {
    switch op {
        case ALPHA_TEXTURE: {
            return src.a;
        }
        case ALPHA_DIFFUSE: {
            return diffuse.a;
        }
        case ALPHA_TFACTOR: {
            return material.tfactor.a;
        }
        case ALPHA_MODULATE: {
            return src.a * current.a;
        }
        case ALPHA_ADD: {
            return src.a + current.a;
        }
        case 6u: {
            return mix(current.a, src.a, diffuse.a);
        }
        default: {
            return current.a;
        }
    }
}

fn apply_light(current: vec4<f32>, diffuse: vec4<f32>) -> vec4<f32> {
    var lit = current;
    lit = vec4<f32>(clamp(current.rgb * MODULATE_2X * diffuse.rgb, vec3<f32>(0.0), vec3<f32>(1.0)), current.a);
    if (material.light_after == 1u && material.kind != KIND_TERRAIN) {
        lit.a = current.a * diffuse.a;
    }
    return lit;
}

fn deco_fade(dist: f32) -> f32 {
    if (dist > material.fade.y) {
        return 0.0;
    }
    if (dist <= material.fade.x) {
        return 1.0;
    }
    return 1.0 - (dist - material.fade.x) / (material.fade.y - material.fade.x);
}

const COVERAGE_MIN_WIDTH: f32 = 0.0001;

// The texture-derived relief (`Enhancements::normal_maps`). The game has no normal maps, so the luminance of what
// stage 0 samples stands in for a height and the shading normal is perturbed with the surface-gradient method
// (Morten Mikkelsen, "Bump Mapping Unparametrized Surfaces on the GPU"), which needs no tangents — only the
// screen-space derivatives of the world position and of the height.
// `BUMP_HEIGHT` is the relief depth a full 0..1 luminance step stands for, in world units (a character is about 50
// tall); `HEIGHT_MIP_BIAS` samples the height from the blurrier side of the mip ladder, so noisy textures (grass,
// gravel) do not sparkle; the `RELIEF_*` constants shape the factor the baked lightmaps of `KIND_BSP` and
// `KIND_TERRAIN` answer with, which leaves their average brightness as it was.
const BUMP_HEIGHT: f32 = 1.5;
// The steepest the relief may tilt the normal, as a slope (0.6 is about 31 degrees). Up close, or on a fine pixel
// grid, a luminance edge spans a fraction of a unit and `BUMP_HEIGHT` alone would lay the normal flat.
const BUMP_MAX_SLOPE: f32 = 0.6;
const HEIGHT_MIP_BIAS: f32 = 0.5;
const RELIEF_STRENGTH: f32 = 1.0;
const RELIEF_MIN: f32 = 0.7;
const RELIEF_MAX: f32 = 1.3;

fn bump_luminance(sample: vec4<f32>) -> f32 {
    return dot(sample.rgb, vec3<f32>(0.299, 0.587, 0.114));
}

/// Returns `(normal, relief)`: `xyz` is the shading normal the real-time sun term of `KIND_STATIC_MESH` uses, `w` the factor the baked light of `KIND_BSP` and `KIND_TERRAIN`
/// multiplies by. A uniform texture leaves both at exactly the plain values (`input.normal` and 1.0), so an even
/// surface can never change with the option on. Only a plain 2D texture stage read through one of the two UV
/// streams serves as a height — not the cube or factor/diffuse source, not a projected or environment coordinate,
/// not a stage the texture loop never combines (sprites, sky and the projector kinds are out too).
/// The early-outs sit on uniform-buffer values, so the derivative ops below them stay in uniform control flow; the
/// `dhdx`/`dhdy` branch afterwards involves fragments but no derivative op.
fn bump_shading(input: VertexOutput) -> vec4<f32> {
    let kind = material.kind;
    // Characters are left out: the shading painted into skin and cloth textures is not a height, and read as one it
    // turns faces and arms rough.
    if (environment.bump.x == 0.0 || (kind != KIND_STATIC_MESH && kind != KIND_BSP && kind != KIND_TERRAIN)) {
        return vec4<f32>(input.normal, 1.0);
    }
    if (material.stage_count == 0u) {
        return vec4<f32>(input.normal, 1.0);
    }
    let stage = material.stages[0];
    let source = (stage.flags >> 1u) & 7u;
    let coord = (stage.flags >> 4u) & 7u;
    if (source != SOURCE_TEXTURE || (coord != COORD_STREAM0 && coord != COORD_STREAM1) || stage.color_op == 23u) {
        return vec4<f32>(input.normal, 1.0);
    }
    var uv = input.uv;
    if (coord == COORD_STREAM1) {
        uv = input.mask_uv;
    }
    let height_uv = stage_uv(0u, uv);
    // One gradient from three samples of the height field at this fragment's own mip bias, rather than `dpdx` of a
    // single filtered sample: all three taps feel the same filtering, and the height stays the value this pixel
    // itself sees instead of borrowing the neighbouring invocation's.
    // Where the texture is magnified a pixel step stays inside one texel, and the slope of a bilinear height is one
    // value there and another in the next texel: the border between them shows as a square. So the taps reach at
    // least a texel away, and the difference is scaled back to the pixel step; the slope then moves over the texel's
    // width. A minified texture keeps the pixel step exactly.
    let texels = vec2<f32>(textureDimensions(stage_texture0));
    let step_x = dpdx(height_uv);
    let step_y = dpdy(height_uv);
    let reach_x = max(1.0, 1.0 / max(length(step_x * texels), 1e-6));
    let reach_y = max(1.0, 1.0 / max(length(step_y * texels), 1e-6));
    let centre = bump_luminance(textureSampleBias(stage_texture0, stage_sampler0, height_uv, stage.frame, HEIGHT_MIP_BIAS));
    let to_x = bump_luminance(textureSampleBias(stage_texture0, stage_sampler0, height_uv + step_x * reach_x, stage.frame, HEIGHT_MIP_BIAS));
    let to_y = bump_luminance(textureSampleBias(stage_texture0, stage_sampler0, height_uv + step_y * reach_y, stage.frame, HEIGHT_MIP_BIAS));
    let dhdx = (to_x - centre) / reach_x;
    let dhdy = (to_y - centre) / reach_y;
    let n = normalize(input.normal);
    let dpx = dpdx(input.world_pos);
    let dpy = dpdy(input.world_pos);
    let r1 = cross(dpy, n);
    let r2 = cross(n, dpx);
    let det = dot(dpx, r1);
    var bumped = n;
    var relief = 1.0;
    if (dhdx != 0.0 || dhdy != 0.0) {
        let scale = max(abs(det), 1e-8);
        var tilt = BUMP_HEIGHT * sign(det) * (dhdx * r1 + dhdy * r2);
        let steepness = length(tilt) / scale;
        if (steepness > BUMP_MAX_SLOPE) {
            tilt = tilt * (BUMP_MAX_SLOPE / steepness);
        }
        bumped = normalize(scale * n - tilt);
        let light_dir = normalize(-environment.sun_dir.xyz);
        relief = clamp(1.0 + RELIEF_STRENGTH * (dot(bumped, light_dir) - dot(n, light_dir)), RELIEF_MIN, RELIEF_MAX);
    }
    return vec4<f32>(bumped, relief);
}

// The colour of a pass before its fog, for every pixel of the triangle.
fn material_color(input: VertexOutput) -> vec4<f32> {
    let bump = bump_shading(input);
    let diffuse = vec4<f32>(light_factor(bump.xyz, input.color, input.mask_uv, input.world_pos, bump.w) * 0.5, input.color.a);
    var current = diffuse;
    var premodulate = false;
    var disabled = false;
    for (var slot = 0u; slot < material.stage_count; slot = slot + 1u) {
        let stage = material.stages[slot];
        if (slot == material.light_after && material.lit == 1u) {
            current = apply_light(current, diffuse);
        }
        if (stage.color_op == 23u) {
            disabled = true;
            break;
        }
        let src = stage_source(slot, input, diffuse);
        let source = (stage.flags >> 1u) & 7u;
        let current_argument = select(current, current * src, premodulate && source != SOURCE_FACTOR && source != SOURCE_DIFFUSE);
        premodulate = stage.color_op == 24u;
        let swapped = (stage.flags & 1u) == 1u;
        let arg1 = select(src, current_argument, swapped);
        let arg2 = select(current_argument, src, swapped);
        let rgb = combine_color(stage.color_op, arg1, arg2, src, current_argument, diffuse, current.a);
        let a = select(combine_alpha(stage.alpha_op, src, current_argument, diffuse), rgb.x, stage.color_op == 26u);
        current = vec4<f32>(clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0)), clamp(a, 0.0, 1.0));
    }
    if (!disabled && material.stage_count == material.light_after && material.lit == 1u) {
        current = apply_light(current, diffuse);
    }
    let overlay = object_overlay();
    if (overlay.w > 0.0) {
        current = vec4<f32>(clamp(current.rgb * overlay.rgb * overlay.w, vec3<f32>(0.0), vec3<f32>(1.0)), current.a);
    }
    if (material.has_mask == 1u) {
        current.a = textureSampleBias(mask_texture, mask_sampler, input.mask_uv, DEFAULT_TEX_MIP_BIAS).a;
    }
    if (material.fade.y > 0.0) {
        current.a = current.a * deco_fade(distance(input.world_pos, camera.eye.xyz));
    }
    if (input.actor_fade > 0.5) {
        let modifier = input.actor_fade - 1.0;
        let modifier_kind = material.padding.y & 3u;
        if (modifier_kind == 1u) {
            current = vec4<f32>(current.rgb * modifier, current.a);
        } else if (modifier_kind == 2u) {
            current.a = select(modifier, current.a * modifier, (material.padding.y & 4u) != 0u);
        }
    }
    return current;
}

// `coverage` is the alpha-to-coverage variant of a cutout pass: instead of the alpha test's hard discard, the alpha is
// sharpened around `alpha_ref` to one pixel wide, so the multisample mask takes the edge. Not original behaviour.
fn shade_material(input: VertexOutput, coverage: bool) -> vec4<f32> {
    if (material.kind == 6u && ((material.stages[0].flags >> 4u) & 7u) == 5u) {
        let projected = material.projection[0] * vec4<f32>(input.world_pos, 1.0);
        let uv = projected.xy / projected.z;
        // `w` is the depth behind a shadow's actor, and 1 where the geometry is clipped instead.
        let outside = projected.w < 0.0 || projected.w > 1.0;
        if (outside || projected.z <= 0.0 || uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0) {
            discard;
        }
    }
    var current = material_color(input);
    let visibility = object_visibility();
    if (visibility < 1.0) {
        // screen-door transparency of a stealthed character: an ordered 4x4 pattern keeps that share of the pixels
        let p = vec2<u32>(input.clip.xy) & vec2<u32>(3u);
        let x = p.x ^ p.y;
        // the 4x4 Bayer index: ((x0^y0) y0 (x1^y1) y1) from the top bit down, so half of the pixels is a checkerboard
        let rank = ((x & 1u) << 3u) | ((p.y & 1u) << 2u) | (((x >> 1u) & 1u) << 1u) | ((p.y >> 1u) & 1u);
        if ((f32(rank) + 0.5) / 16.0 >= visibility) {
            discard;
        }
    }
    if (material.alpha_test == 1u) {
        if (coverage) {
            let edge = (current.a - material.alpha_ref) / max(fwidth(current.a), COVERAGE_MIN_WIDTH) + 0.5;
            if (edge <= 0.0) {
                discard;
            }
            current.a = min(edge, 1.0);
        } else if (current.a <= material.alpha_ref) {
            // `D3DCMP_GREATER` (D3DDrv 10042c22): a texel at the reference is cut too.
            discard;
        }
    }
    return soft_shaded(input.clip, vec4<f32>(distance_fog(current.rgb, input.world_pos), current.a));
}

@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> {
    begin_fragment(input);
    return shade_material(input, false);
}

@fragment
fn fs_coverage(input: VertexOutput) -> @location(0) vec4<f32> {
    begin_fragment(input);
    return shade_material(input, true);
}

// A pass that keeps every pixel. `discard` in a shader stops the GPU from skipping the pixels behind a nearer surface.
@fragment
fn fs_whole(input: VertexOutput) -> @location(0) vec4<f32> {
    begin_fragment(input);
    let current = material_color(input);
    return soft_shaded(input.clip, vec4<f32>(distance_fog(current.rgb, input.world_pos), current.a));
}

// The shadow of a pawn on the ground: what `shade_material` gives for `shadow_material`, a black silhouette as opaque
// as the surface faces the light, in the fog of the ground, without the lighting and the stages that it does not need.
@fragment
fn fs_pawn_shadow(input: VertexOutput) -> @location(0) vec4<f32> {
    begin_fragment(input);
    let projected = material.projection[0] * vec4<f32>(input.world_pos, 1.0);
    let uv = projected.xy / projected.z;
    // `w` is the depth behind the actor, and 1 at the end of its shadow.
    if (projected.w < 0.0 || projected.w > 1.0 || projected.z <= 0.0 || any(uv < vec2<f32>(0.0)) || any(uv > vec2<f32>(1.0))) {
        discard;
    }
    let normal = (material.projection[1] * vec4<f32>(input.normal, 0.0)).xyz;
    let silhouette = sample_stage(0u, input, (material.stages[0].flags >> 4u) & 7u, 0u);
    let opacity = silhouette.a * textureSample(cube_texture, cube_sampler, normal).a;
    return vec4<f32>(distance_fog(vec3<f32>(0.0), input.world_pos), opacity);
}

// The pull toward the camera that keeps a projector off the ground it repeats is the pipeline's depth bias:
// writing frag_depth here turned off early depth testing (and Adreno's LRZ) on all that ground.
@fragment
fn fs_bsp_projector(input: VertexOutput) -> @location(0) vec4<f32> {
    begin_fragment(input);
    return shade_material(input, false);
}
