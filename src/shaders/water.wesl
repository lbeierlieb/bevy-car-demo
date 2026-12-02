//! The water's surface (`water::WaterLook`): ripples from layers of moving noise, the
//! sky reflected by Fresnel, the sun's glint, the colour from the bed in the shallows to
//! dark blue-green away from the shore, fading out at the bank. Lit by the standard
//! material's lighting (shadows, the sun, the ambient light), fogged after.
//!
//! The vertex colour carries the flow (rg, m/s along x and z), the distance from the
//! shore (b, m) and the depth (a, m).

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
// breeze where it's still), each smaller, faster and turned from the one before.
fn ripples(p: vec2<f32>, flow: vec2<f32>, layers: f32, fade: f32) -> vec2<f32> {
    let t = globals.time;
    let still = length(flow) < 0.01;
    var slope = vec2(0.0);
    var scale = 0.55;
    var height = 0.035;
    var turn = mat2x2<f32>(1.0, 0.0, 0.0, 1.0);
    let step = mat2x2<f32>(0.8, 0.6, -0.6, 0.8);
    for (var k = 0; k < 4; k++) {
        if f32(k) >= layers {
            break;
        }
        var drift = flow * (1.0 + 0.4 * f32(k));
        if still {
            drift = turn * vec2(0.25, 0.12) * (1.0 + 0.5 * f32(k));
        }
        let q = turn * (p - drift * t) * scale;
        let n = noise(q + f32(k) * 17.3);
        // Far off, the fine layers fade (they'd only shimmer).
        let keep = clamp(1.0 - fade * scale * 0.5, 0.0, 1.0);
        slope += (transpose(turn) * n.yz) * scale * height * keep;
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
    let shore = in.color.b;
    let depth = in.color.a;

    let to_eye = pbr_input.V;
    let away_m = length(view.world_position - in.world_position.xyz);
    let slope = ripples(in.world_position.xz, flow, water.light.w, away_m / 40.0);
    let n = normalize(vec3(-slope.x, 1.0, -slope.y));
    pbr_input.N = n;

    // The bed showing through where it's shallow, dark blue-green away from the shore,
    // a lighter band right at it.
    let shallow = vec3(0.16, 0.15, 0.085);
    let deep = vec3(0.018, 0.05, 0.055);
    let away = smoothstep(0.0, 1.0, depth / 0.5) * 0.4 + smoothstep(0.0, 15.0, shore) * 0.6;
    var body = mix(shallow, deep, away);
    body += vec3(0.03, 0.032, 0.025) * (1.0 - smoothstep(0.0, 1.5, shore));
    pbr_input.material.base_color = vec4(body, 1.0);

    var out: FragmentOutput;
    let lit = apply_pbr_lighting(pbr_input).rgb;

    // The sky by Fresnel (Schlick, water's 2 %), from the dome's colours by how high the
    // reflected ray goes.
    let cosine = clamp(dot(n, to_eye), 0.0, 1.0);
    // (A little more than flat water's 2 %: ripples face the sky at every angle.)
    let fresnel = 0.06 + 0.94 * pow(1.0 - cosine, 5.0);
    let r = reflect(-to_eye, n);
    let sky = mix(water.haze.rgb, water.zenith.rgb, smoothstep(0.0, 0.6, r.y));
    var color = mix(lit, sky, fresnel);
    // The sun's glint (detailed only).
    let glint = pow(clamp(dot(r, water.sun.xyz), 0.0, 1.0), 600.0) * water.sun.w * 6.0;
    color += water.light.rgb * glint;

    // Fading out where it meets the bank; more opaque the more of the sky it reflects.
    let alpha = clamp(0.85 + 0.15 * away + fresnel, 0.0, 1.0) * smoothstep(0.0, 0.08, depth);
    out.color = vec4(color, alpha);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
