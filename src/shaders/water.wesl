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
}

@group(3) @binding(100) var<uniform> water: Uniforms;

// A lake's bank rises this much per metre (as the bake's `BANK`): its depth over this is
// about how far from the waterline a point is.
const BANK: f32 = 0.12;
// How fast waterways flow (m/s, as `terrain::water::FLOW`); faster, they foam (fully at
// `FOAM_FULL` faster).
const FLOW: f32 = 0.35;
const FOAM_FULL: f32 = 1.2;

fn hash(p: vec2<f32>) -> f32 {
    let q = fract(p * vec2(0.1031, 0.1030));
    let r = q + dot(q, q.yx + 33.33);
    return fract((r.x + r.y) * r.x);
}

// Value noise with its gradient (xy: d/dx, d/dz), in -1..1.
fn noise(p: vec2<f32>) -> vec3<f32> {
    let i = floor(p);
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

// The ripples' slope at a point (d height / d x, d z): layers moving with the flow (a
// breeze where it's still), each smaller, faster and turned from the one before. On a
// waterway they're `fine` times smaller and drawn out along the flow, turning little.
fn ripples(p: vec2<f32>, flow: vec2<f32>, layers: f32, fade: f32, fine: f32) -> vec2<f32> {
    let t = globals.time;
    let speed = length(flow);
    let still = speed < 0.01;
    // Into the flow's frame (x along it, y across), stretched along it.
    var frame = mat2x2<f32>(1.0, 0.0, 0.0, 1.0);
    var stretch = vec2(1.0);
    if !still {
        let along = flow / speed;
        frame = mat2x2<f32>(along.x, -along.y, along.y, along.x);
        stretch = vec2(0.45, 1.4);
    }
    var slope = vec2(0.0);
    var scale = 0.55 * fine;
    var height = 0.035;
    var turn = mat2x2<f32>(1.0, 0.0, 0.0, 1.0);
    var step = mat2x2<f32>(0.8, 0.6, -0.6, 0.8);
    if !still {
        step = mat2x2<f32>(0.98, 0.2, -0.2, 0.98);
    }
    for (var k = 0; k < 4; k++) {
        if f32(k) >= layers {
            break;
        }
        var drift = vec2(speed * (1.0 + 0.4 * f32(k)), 0.0);
        if still {
            drift = turn * vec2(0.25, 0.12) * (1.0 + 0.5 * f32(k));
        }
        // The noise's coordinates as a matrix of the world's: d q / d p.
        let m = turn * mat2x2<f32>(stretch.x, 0.0, 0.0, stretch.y) * frame * scale;
        let q = m * (p - transpose(frame) * drift * t);
        let n = noise(q + f32(k) * 17.3);
        // Far off, the fine layers fade (they'd only shimmer).
        let keep = clamp(1.0 - fade * scale * 0.5, 0.0, 1.0);
        slope += (transpose(m) * n.yz) * height * keep;
        scale *= 2.1;
        height *= 0.62;
        turn = turn * step;
    }
    return slope;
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
    // Narrow water ripples finer.
    let fine = mix(1.0, clamp(7.0 / reach, 1.0, 3.0), stream);
    var slope = ripples(in.world_position.xz, flow, water.light.w, away_m / 40.0, fine);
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
        let along = flow / max(speed, 1e-3);
        let p = in.world_position.xz;
        let q = vec2(dot(p, along), dot(p, vec2(-along.y, along.x)));
        let t = globals.time * speed;
        // In 0..1: streaks drawn out along the flow, and finer blobs.
        let streaks = 0.5 + 0.3 * noise(vec2(q.x * 0.9 - t * 0.8, q.y * 3.5)).x
            + 0.2 * noise(vec2(q.x * 3.1 - t * 1.6, q.y * 5.0) + 31.0).x;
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
    let sky = mix(water.haze.rgb, water.zenith.rgb, smoothstep(0.0, 0.6, r.y));
    var color = mix(lit, sky, fresnel);
    // The sun's glint (detailed only), sparkling: tiny facets flicking in and out.
    let sparkle = noise(in.world_position.xz * 9.0 + vec2(globals.time * 3.0, 0.0)).x;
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
