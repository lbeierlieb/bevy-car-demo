//! The spray's particles (`spray::PuffLook`): the standard material's colour (the
//! texture's puff or blob times the vertex colour), unlit, each puff standing for as many
//! layers of itself as the second UV's x says (`spray::draw` thins the puffs and draws
//! those kept denser: one of `n` layers of opacity `a` covers as `1 - (1 - a)^n`, texel by
//! texel). Fogged after.

import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::main_pass_post_lighting_processing,
};

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    let pbr_input = pbr_input_from_standard_material(in, is_front);
    let base = pbr_input.material.base_color;
    var layers = 1.0;
    @if(VERTEX_UVS_B) {
        layers = in.uv_b.x;
    }
    var out: FragmentOutput;
    out.color = vec4(base.rgb, 1.0 - pow(1.0 - min(base.a, 0.999), layers));
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
