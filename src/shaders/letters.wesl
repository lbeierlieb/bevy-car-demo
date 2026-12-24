//! The place-name signs' letters (`things::signs`): the vertex colour's alpha is a letter's
//! strokes' width (in quarters of a metre). Where that's thinner than a pixel the letter's
//! colour fades into the board's by the share of a pixel it covers, so far writing turns
//! into an even haze and then nothing, in place of strokes breaking up between pixels.
//! Main pass only (the letters cast no shadows; in a prepass their place is the same).

import bevy_pbr::render::forward_io::{Vertex, VertexOutput, decompress_vertex};

import bevy_pbr::render::{
    mesh_functions,
    view_transformations::position_world_to_clip,
    mesh_view_bindings::view,
};

struct Letters {
    board: vec4<f32>,
}

@group(3) @binding(100) var<uniform> letters: Letters;

@vertex
fn vertex(vertex_in: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let vertex = decompress_vertex(vertex_in, vertex_in.instance_index);
    let world_from_local = mesh_functions::get_world_from_local(vertex_in.instance_index);
    let world = mesh_functions::mesh_position_local_to_world(
        world_from_local,
        vec4<f32>(vertex.position, 1.0),
    );
    out.world_position = world;
    out.position = position_world_to_clip(world.xyz);
@if(VERTEX_NORMALS)
    out.world_normal = mesh_functions::mesh_normal_local_to_world(
        vertex.normal,
        vertex_in.instance_index,
    );
@if(VERTEX_UVS_A)
    out.uv = vertex.uv;
@if(VERTEX_UVS_B)
    out.uv_b = vertex.uv_b;
@if(VERTEX_COLORS) {
    // A pixel's size at that distance: the projection's y scale over the viewport's height.
    let distance = length(view.world_position - world.xyz);
    let pixel = 2.0 * distance / (view.clip_from_view[1][1] * view.viewport.w);
    // (Whole from a pixel and a half on, gone at a quarter.)
    let share = clamp((vertex.color.a * 0.25 / max(pixel, 1e-5) - 0.25) / 1.25, 0.0, 1.0);
    out.color = vec4(mix(letters.board.rgb, vertex.color.rgb, share), 1.0);
}
@if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = vertex_in.instance_index;
@if(VISIBILITY_RANGE_DITHER)
    out.visibility_range_dither = mesh_functions::get_visibility_range_dither_level(
        vertex_in.instance_index,
        world_from_local[3],
    );
    return out;
}
