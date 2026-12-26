//! Every car's lamp lenses, one mesh (`night::LampMaterial`): the standard material with
//! each lens's colour and glow picked from the shared looks (`night::LampLook`) by the lens
//! (the vertex colour's red: `body::model::Lens`) and what the car's lamps show (the
//! mesh's tag: `night::lamp_tag`), so lighting a lamp changes no mesh or material.

import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{alpha_discard, apply_pbr_lighting, main_pass_post_lighting_processing},
    mesh_functions::get_tag,
};

struct Looks {
    // Each look's base colour (linear) and glow (emissive): head, tail, brake, reverse,
    // indicator, fog, rear fog.
    colors: array<vec4<f32>, 7>,
    glows: array<vec4<f32>, 7>,
}

@group(3) @binding(100) var<uniform> looks: Looks;

const HEAD: u32 = 0u;
const TAIL: u32 = 1u;
const BRAKE: u32 = 2u;
const REVERSE: u32 = 3u;
const INDICATOR: u32 = 4u;
const FOG: u32 = 5u;
const REAR_FOG: u32 = 6u;

// The tag's bits (`night::lamp_tag`).
const PARKED: u32 = 1u;
const BRAKING: u32 = 2u;
const REVERSING: u32 = 4u;
const LEFT_LIT: u32 = 8u;
const LEFT_ON: u32 = 32u;

// The lenses (`body::model::Lens`).
const L_HEAD: u32 = 0u;
const L_TAIL_BRAKE: u32 = 1u;
const L_TAIL: u32 = 2u;
const L_BRAKE: u32 = 3u;
const L_REVERSE: u32 = 4u;
const L_INDICATOR: u32 = 5u; // and 6: left, right
const L_TAIL_TURN: u32 = 7u; // and 8: left, right
const L_FOG: u32 = 9u;
// (10, the last: the rear fog lamps.)

// A red lamp: bright braking, else the tail's glow.
fn rear(tag: u32) -> u32 {
    return select(TAIL, BRAKE, (tag & BRAKING) != 0u);
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    let tag = get_tag(in.instance_index);
    let lens = u32(round(in.color.r));
    let braking = (tag & BRAKING) != 0u;
    // Unlit, a lens has the colour of its look without the glow.
    var look = HEAD;
    var glow = true;
    if lens == L_HEAD {
        look = HEAD;
    } else if lens == L_TAIL_BRAKE {
        look = rear(tag);
    } else if lens == L_TAIL {
        look = TAIL;
    } else if lens == L_BRAKE {
        look = rear(tag);
        glow = braking;
    } else if lens == L_REVERSE {
        look = REVERSE;
        glow = (tag & REVERSING) != 0u;
    } else if lens == L_INDICATOR || lens == L_INDICATOR + 1u {
        look = INDICATOR;
        glow = (tag & (LEFT_LIT << (lens - L_INDICATOR))) != 0u;
    } else if lens == L_TAIL_TURN || lens == L_TAIL_TURN + 1u {
        // Its side's indicator on: bright in the blink, the tail's glow between,
        // whatever the brake does; else tail and brake.
        let side = lens - L_TAIL_TURN;
        if (tag & (LEFT_ON << side)) != 0u {
            look = select(TAIL, BRAKE, (tag & (LEFT_LIT << side)) != 0u);
        } else {
            look = rear(tag);
        }
    } else if lens == L_FOG {
        look = FOG;
    } else {
        look = REAR_FOG;
    }
    if (tag & PARKED) != 0u {
        glow = false;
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
