//! The cars' material (`visuals::CarMaterial`): the standard material, darker and
//! glossier where the car is wet: in the rain all over, after wading up to the water's
//! line in the mesh's own frame (the body's: metres over the ground), with a ragged edge
//! of drops over it.
//! Dry (wetness 0) it's the standard material as it is, but for the glass: the faces
//! whose vertex colour's alpha is under 0.75 (`body::model`'s `GLASS_ALPHA`) are drawn
//! smooth as glass (a small, sharp highlight of the sun and the lamps) and mirror the
//! sky by Fresnel (the fog's colour, the haze at the horizon: faint face on, strong at a
//! grazing angle; the ground's darker below the horizon), where the paint keeps its
//! broad sheen.

import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{alpha_discard, apply_pbr_lighting, main_pass_post_lighting_processing},
    mesh_functions::get_local_from_world,
    mesh_view_bindings,
    pbr_types::PbrInput,
};

// The glass's roughness (bevy's least is 0.089): a highlight a few pixels across.
const GLASS_ROUGHNESS: f32 = 0.15;
// How much of the sky the glass mirrors at most (at a grazing angle), so it never goes
// white all over.
const GLASS_MIRROR: f32 = 0.85;
// The ground's share of the sky's colour where the glass mirrors what's below the horizon.
const GLASS_GROUND: f32 = 0.3;

struct Wet {
    // How wet (x, 0..1), up to where (y, m in the mesh's frame; very high: all of it), how
    // wet over that (z, by the rain).
    look: vec4<f32>,
}

@group(3) @binding(100) var<uniform> wet: Wet;

fn hash(p: vec2<f32>) -> f32 {
    let q = fract(p * vec2(0.1031, 0.1030));
    let r = q + dot(q, q.yx + 33.33);
    return fract((r.x + r.y) * r.x);
}

fn noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = hash(i);
    let b = hash(i + vec2(1.0, 0.0));
    let c = hash(i + vec2(0.0, 1.0));
    let d = hash(i + vec2(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    var glass = false;
    @if(VERTEX_COLORS) {
        if in.color.a < 0.75 {
            glass = true;
            // The marker's alpha out again: the material's own (a ghost's) is left.
            let base = pbr_input.material.base_color;
            pbr_input.material.base_color = vec4(base.rgb, base.a / in.color.a);
        }
    }
    pbr_input.material.base_color = alpha_discard(
        pbr_input.material.flags,
        pbr_input.material.alpha_cutoff,
        pbr_input.material.base_color,
    );
    let wetness = wet.look.x;
    if wetness > 0.0 {
        let local = (get_local_from_world(in.instance_index) * vec4(in.world_position.xyz, 1.0)).xyz;
        // The line wavers along the car, with drops splashed over it.
        let along = local.z * 6.0 + local.x * 3.0;
        let line = wet.look.y + 0.03 * (noise(vec2(along, 0.5)) - 0.5);
        let drops = step(0.78, noise(local.zy * vec2(28.0, 40.0) + local.x * 13.0))
            * (1.0 - smoothstep(line, line + 0.12, local.y));
        let below = 1.0 - smoothstep(line - 0.04, line + 0.01, local.y);
        let w = max(wetness * max(below, 0.7 * drops), wet.look.z);
        let base = pbr_input.material.base_color;
        pbr_input.material.base_color = vec4(base.rgb * (1.0 - 0.4 * w), base.a);
        pbr_input.material.perceptual_roughness = mix(
            pbr_input.material.perceptual_roughness,
            0.15,
            0.75 * w,
        );
    }
    if glass {
        pbr_input.material.perceptual_roughness = GLASS_ROUGHNESS;
    }
    var out: FragmentOutput;
    out.color = apply_pbr_lighting(pbr_input);
    if glass {
        out.color = vec4(mirrored(pbr_input, out.color.rgb), out.color.a);
    }
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}

// The glass's colour lit (`lit`) with the sky mirrored over it by Fresnel (Schlick's,
// glass's 4 % face on).
fn mirrored(pbr_input: PbrInput, lit: vec3<f32>) -> vec3<f32> {
    var sky = vec3(0.0);
    @if(DISTANCE_FOG) {
        sky = mesh_view_bindings::fog.base_color.rgb;
    }
    let n = pbr_input.N;
    let v = pbr_input.V;
    let facing = clamp(dot(n, v), 0.0, 1.0);
    let k = 1.0 - facing;
    let fresnel = 0.04 + 0.96 * k * k * k * k * k;
    let r = reflect(-v, n);
    let seen = sky * mix(GLASS_GROUND, 1.0, smoothstep(-0.15, 0.05, r.y));
    return mix(lit, seen, GLASS_MIRROR * fresnel);
}
