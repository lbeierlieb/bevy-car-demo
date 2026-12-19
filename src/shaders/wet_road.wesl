//! The roads' and their markings' material (`scenery::RoadMaterial`): the standard
//! material, darker and glossier the wetter the roads (`weather::wet`), with puddles where
//! a slow noise of the place is high (more of them the wetter), and the sky's haze
//! reflected by Fresnel (a sheen towards the horizon; the puddles mirror it). Dry
//! (wetness 0) it's the standard material as it is. The wetness is eased from what it
//! showed by bevy's `globals.time` (`wind::Eased`), so the material is told only now and
//! then.

import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
    mesh_view_bindings::{view, globals},
};

struct Surface {
    // The wetness (0..1): from, to, between the times start and end (s).
    wet: vec4<f32>,
    // The sky's haze as the dome draws it (rgb, linear).
    sky: vec4<f32>,
}

// The wetness at `t` (s, bevy's time wrapped).
fn wetness(s: Surface, t: f32) -> f32 {
    let k = clamp((t - s.wet.z) / max(s.wet.w - s.wet.z, 1e-3), 0.0, 1.0);
    return mix(s.wet.x, s.wet.y, k);
}

// A hash of a lattice point to [0, 1).
fn wet_hash(q: vec2<i32>) -> f32 {
    var h = (bitcast<u32>(q.x) * 0x8da6b343u) ^ (bitcast<u32>(q.y) * 0xd8163841u);
    h = (h ^ (h >> 15u)) * 0x2c1b3c6du;
    h = (h ^ (h >> 12u)) * 0x297a2d39u;
    h = h ^ (h >> 15u);
    return f32(h >> 8u) / 16777216.0;
}

// Smooth value noise in [0, 1] at `p` (m) with `f` lattice points a metre.
fn wet_noise(p: vec2<f32>, f: f32) -> f32 {
    let x = p * f;
    let i = vec2<i32>(floor(x));
    let t = fract(x);
    let s = t * t * (3.0 - 2.0 * t);
    let a = mix(wet_hash(i), wet_hash(i + vec2(1, 0)), s.x);
    let b = mix(wet_hash(i + vec2(0, 1)), wet_hash(i + vec2(1, 1)), s.x);
    return mix(a, b, s.y);
}

// How much of a puddle there is at `p` (m, the map's x and z) on a road this wet (0..1):
// none on a damp road, a few patches on a soaked one.
fn puddles(p: vec2<f32>, w: f32) -> f32 {
    let n = 0.65 * wet_noise(p, 0.3) + 0.35 * wet_noise(p, 1.1);
    let lo = 0.84 - 0.14 * w;
    return smoothstep(lo, lo + 0.06, n) * smoothstep(0.4, 0.9, w);
}

@group(3) @binding(100) var<uniform> surface: Surface;

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    let w = wetness(surface, globals.time);
    var sheen = 0.0;
    if w > 0.0 {
        let puddle = puddles(in.world_position.xz, w);
        let base = pbr_input.material.base_color;
        let dark = 0.5 * w + 0.1 * puddle;
        pbr_input.material.base_color = vec4(base.rgb * (1.0 - dark), base.a);
        let rough = mix(pbr_input.material.perceptual_roughness, 0.45, w);
        pbr_input.material.perceptual_roughness = mix(rough, 0.1, puddle);
        let to_eye = normalize(view.world_position - in.world_position.xyz);
        let facing = max(dot(normalize(in.world_normal), to_eye), 0.0);
        let fresnel = 0.02 + 0.98 * pow(1.0 - facing, 5.0);
        sheen = fresnel * (0.4 * w + 0.3 * puddle);
    }
    var out: FragmentOutput;
    out.color = apply_pbr_lighting(pbr_input);
    out.color = vec4(mix(out.color.rgb, surface.sky.rgb, sheen), out.color.a);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
