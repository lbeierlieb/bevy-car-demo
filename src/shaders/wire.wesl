//! Power lines' wires (`things::wires`): each vertex lies on a wire's centre line, its
//! normal the wire's direction, its first UV the side (-1 or 1) and the wire's radius (m).
//! The ribbon is turned to face the eye and is at least `least.x` pixels wide; where the
//! wire is thinner than that its alpha is the share it covers, so far wires fade instead
//! of breaking up between pixels. The normal faces the eye (lit as a round wire's middle).
//! Main pass only: blended, the wires are in no prepass and cast no shadows.

import bevy_pbr::render::forward_io::{Vertex, VertexOutput, decompress_vertex};

import bevy_pbr::render::{
    mesh_functions,
    view_transformations::position_world_to_clip,
    mesh_view_bindings::view,
};

struct Wire {
    // The least width (x, pixels).
    least: vec4<f32>,
}

@group(3) @binding(100) var<uniform> wire: Wire;

@vertex
fn vertex(vertex_in: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let vertex = decompress_vertex(vertex_in, vertex_in.instance_index);
    let world_from_local = mesh_functions::get_world_from_local(vertex_in.instance_index);
    let centre = mesh_functions::mesh_position_local_to_world(
        world_from_local,
        vec4<f32>(vertex.position, 1.0),
    ).xyz;
    var along = vec3(1.0, 0.0, 0.0);
    var side = 0.0;
    var radius = 0.01;
@if(VERTEX_NORMALS)
    along = normalize((world_from_local * vec4(vertex.normal, 0.0)).xyz);
@if(VERTEX_UVS_A) {
    side = vertex.uv.x;
    radius = vertex.uv.y;
}
    let to_eye = view.world_position - centre;
    let distance = max(length(to_eye), 0.01);
    var across = cross(along, to_eye);
    if length(across) < 1e-4 * distance {
        across = cross(along, vec3(0.0, 1.0, 0.0));
    }
    across = normalize(across);
    // A pixel's size at that distance: the projection's y scale over the viewport's height.
    let pixel = 2.0 * distance / (view.clip_from_view[1][1] * view.viewport.w);
    let half = max(radius, 0.5 * wire.least.x * pixel);
    let world = centre + across * side * half;
    out.world_position = vec4(world, 1.0);
    out.position = position_world_to_clip(world);
@if(VERTEX_NORMALS)
    out.world_normal = normalize(select(-1.0, 1.0, dot(cross(across, along), to_eye) >= 0.0) * cross(across, along));
@if(VERTEX_UVS_A)
    out.uv = vertex.uv;
@if(VERTEX_UVS_B)
    out.uv_b = vertex.uv_b;
@if(VERTEX_COLORS)
    out.color = vec4(vertex.color.rgb, vertex.color.a * radius / half);
@if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = vertex_in.instance_index;
@if(VISIBILITY_RANGE_DITHER)
    out.visibility_range_dither = mesh_functions::get_visibility_range_dither_level(
        vertex_in.instance_index,
        world_from_local[3],
    );
    return out;
}
