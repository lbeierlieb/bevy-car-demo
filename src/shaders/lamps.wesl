//! Every car's lamp lenses, one mesh (`night::LampMaterial`): the standard material with
//! each lens's colour and glow picked from the shared looks (`night::LampLook`) by the lens
//! (the vertex colour's red: `night::Lens`) and what the car's lamps show (the mesh's tag:
//! `night::lamp_tag`), so lighting a lamp changes no mesh or material.

import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{alpha_discard, apply_pbr_lighting, main_pass_post_lighting_processing},
    mesh_functions::get_tag,
};

struct Looks {
    // Each look's base colour (linear) and glow (emissive): head, tail, brake, reverse,
    // indicator.
    colors: array<vec4<f32>, 5>,
    glows: array<vec4<f32>, 5>,
}

@group(3) @binding(100) var<uniform> looks: Looks;

const HEAD: u32 = 0u;
const TAIL: u32 = 1u;
const BRAKE: u32 = 2u;
const REVERSE: u32 = 3u;
const INDICATOR: u32 = 4u;

// The tag's bits (`night::lamp_tag`).
const PARKED: u32 = 1u;
const BRAKING: u32 = 2u;
const REVERSING: u32 = 4u;
const LEFT_LIT: u32 = 8u;

// A tail lamp's part: white reversing (the inner part), bright red braking, else the
// tail's glow.
fn rear(tag: u32, inner: bool) -> u32 {
    if inner && (tag & REVERSING) != 0u {
        return REVERSE;
    }
    if (tag & BRAKING) != 0u {
        return BRAKE;
    }
    return TAIL;
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    let tag = get_tag(in.instance_index);
    // The lens: 0 the head lamps, 1 the tail lamps' middles, 2 their inner parts, 3 to 6
    // the indicators front left, front right, rear left, rear right.
    let lens = u32(round(in.color.r));
    let front = lens == 0u || lens == 3u || lens == 4u;
    var look = HEAD;
    var glow = true;
    if (tag & PARKED) != 0u {
        look = select(TAIL, HEAD, front);
        glow = false;
    } else if lens == 1u || lens == 2u {
        look = rear(tag, lens == 2u);
    } else if lens >= 3u {
        let corner = lens - 3u;
        if (tag & (LEFT_LIT << (corner % 2u))) != 0u {
            look = INDICATOR;
        } else if !front {
            look = rear(tag, false);
        }
    }
    pbr_input.material.base_color = alpha_discard(
        pbr_input.material.flags,
        pbr_input.material.alpha_cutoff,
        looks.colors[look],
    );
    let emissive = select(vec3(0.0), looks.glows[look].rgb, glow);
    pbr_input.material.emissive = vec4(emissive, pbr_input.material.emissive.a);
    var out: FragmentOutput;
    out.color = apply_pbr_lighting(pbr_input);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
