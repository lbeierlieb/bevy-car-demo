//! The water's surface (`water::WaterLook`): ripples from layers of moving noise, the
//! sky reflected by Fresnel, the sun's glint, a bright line at the waterline and a wet
//! band on the bank above it, foam where it falls steeply. Lakes are tinted from the bed
//! in the shallows to dark blue-green away from the shore; waterways are clear, the bed
//! seen through blue-green water by its depth (the two blend where a waterway runs into
//! a lake). Lit by the standard material's lighting (shadows, the sun, the ambient
//! light), fogged after.
//!
//! The vertex colour carries the flow (rg, m/s along x and z; faster than `FLOW` where
//! it foams), the distance from the waterline (b, m: negative on the bank) and the depth
//! (a, m: negative where the surface is draped over a bank). The first UV is the nearest
//! waterway's reach (m, from its centre line to the waterline) and its bed's depth (m;
//! both 0 on lakes), the second a lake's distance from its shore (m) and how much it's a
//! waterway rather than a lake (1: all waterway).

import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
    mesh_view_bindings::{globals, view},
};

struct Uniforms {
    // The sky straight up and at the horizon (rgb, as the dome draws them).
    zenith: vec4<f32>,
    haze: vec4<f32>,
    // Towards the sun (xyz) and the glint's strength (w, 0: none).
    sun: vec4<f32>,
    // The sun's colour (rgb) and how many ripple layers (w).
    light: vec4<f32>,
    // Towards the sun in the sky (xyz) and its glow over the sky (rgb, as the dome's).
    glow_from: vec4<f32>,
    glow: vec4<f32>,
}

@group(3) @binding(100) var<uniform> water: Uniforms;

// A lake's bank rises this much per metre (as the bake's `BANK`): its depth over this is
// about how far from the waterline a point is.
const BANK: f32 = 0.12;
// How fast waterways flow (m/s, as `terrain::water::FLOW`); faster, they foam (fully at
// `FOAM_FULL` faster).
const FLOW: f32 = 0.35;
const FOAM_FULL: f32 = 1.2;
// The directions ripples stream in (a turn's shares) and the steps between their sizes:
// a waterway's are blended from the nearest ones (see `ripples`).
const DIRECTIONS: f32 = 16.0;
const SIZES: f32 = 1.7320508;
// How fast foam's streaks stream (m/s).
const FOAM_DRIFT: f32 = 1.0;

fn hash(p: vec2<f32>) -> f32 {
    let q = fract(p * vec2(0.1031, 0.1030));
    let r = q + dot(q, q.yx + 33.33);
    return fract((r.x + r.y) * r.x);
}

// Value noise with its gradient (xy: d/dx, d/dz), in -1..1, at `base + offset`: `base` may
// be far out (thousands of cells, where a float is only good to a hundredth of one),
// `offset` is small and exact. Only `base`'s cell and where in it it is count, so its
// error moves the whole pattern (the same for every pixel) instead of roughening it.
fn noise(base: vec2<f32>, offset: vec2<f32>) -> vec3<f32> {
    let cell = floor(base);
    let p = (base - cell) + offset;
    let i = cell + floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let du = 6.0 * f * (1.0 - f);
    let a = hash(i);
    let b = hash(i + vec2(1.0, 0.0));
    let c = hash(i + vec2(0.0, 1.0));
    let d = hash(i + vec2(1.0, 1.0));
    let value = a + (b - a) * u.x + (c - a) * u.y + (a - b - c + d) * u.x * u.y;
    let gradient = du * vec2(b - a + (a - b - c + d) * u.y, c - a + (a - b - c + d) * u.x);
    return vec3(2.0 * value - 1.0, 2.0 * gradient);
}

// One pattern of ripples' slope at `eye + offset` (d height / d x, d z): layers of noise,
// each smaller, faster and turned from the one before, all `size` times smaller. Still
// water's (`frame` the identity) drift with a breeze; a waterway's are drawn out along
// `frame`'s first row and stream that way, turning little from layer to layer.
// The noise's coordinates are the same linear map of the map's everywhere, moved on as a
// whole with the time: whatever changes from pixel to pixel (a turn, a speed, a scale)
// would wind the pattern up around the map's origin, thousands of metres away, into
// hair-fine lines wherever it isn't exactly constant.
fn pattern(
    eye: vec2<f32>,
    offset: vec2<f32>,
    frame: mat2x2<f32>,
    still: bool,
    size: f32,
    layers: f32,
    fade: f32,
) -> vec2<f32> {
    let t = globals.time;
    var stretch = vec2(0.45, 1.4);
    var step = mat2x2<f32>(0.98, 0.2, -0.2, 0.98);
    if still {
        stretch = vec2(1.0);
        step = mat2x2<f32>(0.8, 0.6, -0.6, 0.8);
    }
    var slope = vec2(0.0);
    var scale = 0.55 * size;
    var height = 0.035;
    var turn = mat2x2<f32>(1.0, 0.0, 0.0, 1.0);
    for (var k = 0; k < 4; k++) {
        if f32(k) >= layers {
            break;
        }
        var drift = vec2(FLOW * (1.0 + 0.4 * f32(k)), 0.0);
        if still {
            drift = turn * vec2(0.25, 0.12) * (1.0 + 0.5 * f32(k));
        }
        // The noise's coordinates as a matrix of the world's: d q / d p.
        let m = turn * mat2x2<f32>(stretch.x, 0.0, 0.0, stretch.y) * frame * scale;
        let n = noise(m * (eye - transpose(frame) * drift * t) + f32(k) * 17.3, m * offset);
        // Far off, the fine layers fade (they'd only shimmer).
        let keep = clamp(1.0 - fade * scale * 0.5, 0.0, 1.0);
        slope += (transpose(m) * n.yz) * height * keep;
        scale *= 2.1;
        height *= 0.62;
        turn = turn * step;
    }
    return slope;
}

// Into the frame of the `nth` of the `DIRECTIONS` ripples stream in: x along, y across.
fn towards(nth: f32) -> mat2x2<f32> {
    let angle = nth * 6.2831853 / DIRECTIONS;
    let along = vec2(cos(angle), sin(angle));
    return mat2x2<f32>(along.x, -along.y, along.y, along.x);
}

// Foam's streaks at `eye + offset`, in 0..1: drawn out along `frame`'s first row and
// streaming that way, and finer blobs.
fn streaked(eye: vec2<f32>, offset: vec2<f32>, frame: mat2x2<f32>) -> f32 {
    let q = frame * eye;
    let o = frame * offset;
    let t = globals.time * FOAM_DRIFT;
    return 0.5 + 0.3 * noise(vec2(q.x * 0.9 - t * 0.8, q.y * 3.5), o * vec2(0.9, 3.5)).x
        + 0.2 * noise(vec2(q.x * 3.1 - t * 1.6, q.y * 5.0) + 31.0, o * vec2(3.1, 5.0)).x;
}

// The ripples' slope at `eye + offset` (see `fragment`): still water's pattern where it
// doesn't flow, else those of the two of `DIRECTIONS` the flow is between, each at the
// two of `SIZES` that `fine` (how many times finer: 1 to 3) is between; blended by how
// near each is, and made up for what blending patterns that have nothing to do with
// each other flattens. A pattern that counts for nothing isn't worked out: a lake is
// one, a straight waterway mostly two.
fn ripples(
    eye: vec2<f32>,
    offset: vec2<f32>,
    flow: vec2<f32>,
    layers: f32,
    fade: f32,
    fine: f32,
) -> vec2<f32> {
    let moving = smoothstep(0.01, 0.1, length(flow));
    // x: still, y and z: the direction before and the one after.
    var shares = vec3(1.0, 0.0, 0.0);
    var before = 0.0;
    if moving > 0.0 {
        let sector = atan2(flow.y, flow.x) * DIRECTIONS / 6.2831853;
        before = floor(sector);
        let after = sector - before;
        shares = vec3(1.0 - moving, moving * (1.0 - after), moving * after);
    }
    // The sizes are `SIZES` apart: 1, √3, 3.
    let level = clamp(log(fine) / log(SIZES), 0.0, 2.0);
    let smaller = min(floor(level), 1.0);
    let sizes = vec2(1.0 - (level - smaller), level - smaller);
    var slope = vec2(0.0);
    for (var j = 0; j < 2; j++) {
        if sizes[j] <= 0.0 {
            continue;
        }
        let size = pow(SIZES, smaller + f32(j));
        var sum = vec2(0.0);
        if shares.x > 0.0 {
            let frame = mat2x2<f32>(1.0, 0.0, 0.0, 1.0);
            sum += shares.x * pattern(eye, offset, frame, true, size, layers, fade);
        }
        if shares.y > 0.0 {
            sum += shares.y * pattern(eye, offset, towards(before), false, size, layers, fade);
        }
        if shares.z > 0.0 {
            sum += shares.z
                * pattern(eye, offset, towards(before + 1.0), false, size, layers, fade);
        }
        slope += sizes[j] * sum;
    }
    return slope / (length(shares) * length(sizes));
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    let flow = in.color.rg;
    // How far from the waterline (m): into the water positive, onto the bank negative.
    let edge = in.color.b;
    let depth = in.color.a;
    let reach = max(in.uv.x, 0.5);
    var lake = vec2(0.0);
    @if(VERTEX_UVS_B) {
        lake = in.uv_b;
    }
    let shore = lake.x;
    // How much a waterway (clear, flowing) rather than a lake.
    let stream = clamp(lake.y, 0.0, 1.0);
    let speed = length(flow);
    let foam = smoothstep(0.0, FOAM_FULL, speed - FLOW - 0.05);

    let to_eye = pbr_input.V;
    let away_m = length(view.world_position - in.world_position.xyz);
    // Where on the map this pixel is, for the noise: the eye's place plus the way from it
    // to the pixel, found again from the pixel's place on screen and its depth. The
    // interpolated world position is only good to millimetres this far from the map's
    // middle (thousands of metres in a float, less after interpolating), a good part of
    // the finest ripples' cells: close up, where a pixel is smaller than that, the
    // ripples' slopes came out rough from pixel to pixel, as fine lines and grain.
    let eye = view.world_position.xz;
    let screen = (in.position.xy - view.viewport.xy) / view.viewport.zw;
    let seen = view.view_from_clip
        * vec4(screen.x * 2.0 - 1.0, 1.0 - screen.y * 2.0, in.position.z, 1.0);
    let offset = (view.world_from_view * vec4(seen.xyz / seen.w, 0.0)).xz;
    // Narrow water ripples finer.
    let fine = mix(1.0, clamp(7.0 / reach, 1.0, 3.0), stream);
    var slope = ripples(eye, offset, flow, water.light.w, away_m / 40.0, fine);
    // Foaming water is rougher.
    slope *= 1.0 + 1.5 * foam;
    // On the bank it's ground, only wet.
    let bank = edge < 0.0;
    if bank {
        slope = vec2(0.0);
    }
    let n = normalize(vec3(-slope.x, 1.0, -slope.y));
    pbr_input.N = n;
    let cosine = clamp(dot(n, to_eye), 0.0, 1.0);

    // A waterway's clear water: the bed seen through it, the more blue-green the longer
    // the way through the water (down and back up to the eye). The depth is the bed's
    // shape (its bank rising at `BANK` to the waterline), smoother than the ground's
    // triangles; a little tint even at the edge, the bed's own colour only in the last
    // few centimetres.
    let bed = vec3(0.32, 0.27, 0.17);
    let shaped = min(in.uv.y, max(edge, 0.0) * BANK) + 0.06 * smoothstep(0.0, 0.25, edge);
    let path = shaped * (1.0 + 1.0 / max(cosine, 0.25));
    let through = exp(-vec3(2.0, 0.55, 0.45) * path);
    let clear = bed * through + vec3(0.02, 0.075, 0.08) * (1.0 - through.g);
    // A lake: the bed showing through where it's shallow, dark blue-green away from the
    // shore, a lighter band right at it.
    let shallow = vec3(0.16, 0.15, 0.085);
    let deep = vec3(0.018, 0.05, 0.055);
    let away = smoothstep(0.0, 1.0, depth / 0.5) * 0.4 + smoothstep(0.0, 15.0, shore) * 0.6;
    let still = mix(shallow, deep, away) + vec3(0.03, 0.032, 0.025) * (1.0 - smoothstep(0.0, 1.5, shore));
    var body = mix(still, clear, stream);
    var alpha = mix(0.85 + 0.15 * away, 0.92, stream);
    // Foam: white, broken up by noise streaming with the flow.
    if foam > 0.0 {
        // As the ripples, from the two directions the flow is between.
        let sector = atan2(flow.y, flow.x) * DIRECTIONS / 6.2831853;
        let before = floor(sector);
        let streaks = mix(
            streaked(eye, offset, towards(before)),
            streaked(eye, offset, towards(before + 1.0)),
            sector - before,
        );
        let white = smoothstep(0.45, 0.95, foam * (0.35 + streaks));
        body = mix(body, vec3(0.85, 0.88, 0.86), white);
        alpha = max(alpha, 0.9 * white);
    }
    // The bright line where the water meets the bank (a few pixels at least, far off).
    let thin = max(0.12, away_m * 0.004);
    let line = smoothstep(0.0, 0.3 * thin, edge) * (1.0 - smoothstep(thin, 2.0 * thin, edge));
    body = mix(body, vec3(0.7, 0.72, 0.7), line * 0.8);
    pbr_input.material.base_color = vec4(body, 1.0);

    var out: FragmentOutput;
    let lit = apply_pbr_lighting(pbr_input).rgb;

    // The sky by Fresnel (Schlick), from the dome's colours by how high the reflected ray
    // goes. A little more than flat water's 2 % (ripples face the sky at every angle);
    // much more on waterways, so a narrow strip reads as water from above.
    let least = mix(0.06, 0.2, stream);
    var fresnel = least + (1.0 - least) * pow(1.0 - cosine, 5.0);
    let r = reflect(-to_eye, n);
    let sky = mix(water.haze.rgb, water.zenith.rgb, smoothstep(0.0, 0.6, r.y))
        + water.glow.rgb * pow(max(dot(r, water.glow_from.xyz), 0.0), 6.0);
    var color = mix(lit, sky, fresnel);
    // The sun's glint (detailed only), sparkling: tiny facets flicking in and out.
    let sparkle = noise(eye * 9.0 + vec2(globals.time * 3.0, 0.0), offset * 9.0).x;
    let glint = pow(clamp(dot(r, water.sun.xyz), 0.0, 1.0), 600.0) * water.sun.w
        * (4.0 + 10.0 * max(sparkle, 0.0));
    color += water.light.rgb * glint;

    // Fading out over the last few centimetres where it meets the bank; more opaque the
    // more of the sky it reflects.
    // (A lake's beach fades out softly, over 0.08 m of depth.)
    let fade = mix(smoothstep(0.0, 0.08 / BANK, edge), smoothstep(0.0, 0.25 * thin, edge), stream);
    alpha = clamp(alpha + fresnel, 0.0, 1.0) * fade;
    alpha = max(alpha, line * 0.8);
    if bank {
        // The wet band: the ground above the waterline darkened, fading out up the bank.
        color = vec3(0.012, 0.011, 0.008);
        alpha = 0.35 * smoothstep(-0.35, -0.05, edge);
    }
    out.color = vec4(color, alpha);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
