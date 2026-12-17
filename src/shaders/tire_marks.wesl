//! Tire marks (`tire_marks::MarkLook`): the vertex colour (near black, its alpha how dark
//! the mark is where it was laid) fading out with the mark's age, soft along its edges.
//! Unlit, fogged after.
//!
//! The first UV is when that end of the mark was laid (s, bevy's time wrapped, as
//! `globals.time`) and across it (-1 at one edge, 1 at the other).

import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    mesh_view_bindings::globals,
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::main_pass_post_lighting_processing,
};

struct Marks {
    // The period bevy's time wraps at (x, s), and the age a mark starts fading at and is
    // gone at (y, z).
    ages: vec4<f32>,
}

@group(3) @binding(100) var<uniform> marks: Marks;

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    let pbr_input = pbr_input_from_standard_material(in, is_front);
    // Laid before the time wrapped: that much older (`tire_marks::age`).
    var age = globals.time - in.uv.x;
    if age < 0.0 {
        age += marks.ages.x;
    }
    let fade = 1.0 - smoothstep(marks.ages.y, marks.ages.z, age);
    let edge = 1.0 - smoothstep(0.6, 1.0, abs(in.uv.y));
    let base = pbr_input.material.base_color;
    var out: FragmentOutput;
    out.color = vec4(base.rgb, base.a * fade * edge);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
