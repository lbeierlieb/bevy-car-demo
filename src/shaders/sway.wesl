//! The trees' vertex shader (`wind::Sway`), the main pass's and the prepass's (shadows):
//! every vertex moved downwind by its height on its tree squared, so trunk feet stay put
//! and crowns bend. The first UV is the height on the tree (0..1) and the tree's phase
//! (0..1), the second how far its top sways in a full gust (m) and how quickly (Hz).
//! Only what depends on those moves a vertex, so the triangles of a tree (each with its
//! own vertices: flat shading) stay joined. The normals stay as they are.

@if(PREPASS_PIPELINE)
import bevy_pbr::prepass::io::{Vertex, VertexOutput, decompress_vertex};
@else
import bevy_pbr::render::forward_io::{Vertex, VertexOutput, decompress_vertex};

import bevy_pbr::render::{mesh_functions, view_transformations::position_world_to_clip};

struct Sway {
    // Which way it blows (x, y: the map's x and z), the lean and the swing (z, w: shares
    // of a tree's reach).
    wind: vec4<f32>,
    // The time (x, s), the shake (y, share of the reach).
    time: vec4<f32>,
}

@group(3) @binding(100) var<uniform> sway: Sway;

const TAU: f32 = 6.2831853;

/// How far a vertex moves (m, in the world).
fn bend(on_tree: vec2<f32>, reach: vec2<f32>) -> vec3<f32> {
    let height = clamp(on_tree.x, 0.0, 1.0);
    let phase = on_tree.y * TAU;
    let t = sway.time.x;
    let pace = reach.y * TAU;
    // To and fro downwind at the tree's pace, a little across at another.
    let swing = sin(t * pace + phase);
    let across = sin(t * pace * 0.73 + phase * 1.7 + 1.3);
    // The crown shakes, quicker, higher up a little out of step.
    let shake = sin(t * 2.7 * TAU + phase * 3.0 + height * 4.0);
    let shake_across = sin(t * 3.4 * TAU + phase * 5.0 + height * 3.0);
    let along = sway.wind.z + sway.wind.w * swing + sway.time.y * shake;
    let side = 0.35 * sway.wind.w * across + sway.time.y * shake_across;
    let to = sway.wind.xy;
    let flat = (to * along + vec2(-to.y, to.x) * side) * reach.x * height * height;
    return vec3(flat.x, 0.0, flat.y);
}

@vertex
fn vertex(vertex_in: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let vertex = decompress_vertex(vertex_in, vertex_in.instance_index);
    let world_from_local = mesh_functions::get_world_from_local(vertex_in.instance_index);
    var world = mesh_functions::mesh_position_local_to_world(
        world_from_local,
        vec4<f32>(vertex.position, 1.0),
    );
@if(VERTEX_UVS_A && VERTEX_UVS_B)
    world = vec4(world.xyz + bend(vertex.uv, vertex.uv_b), 1.0);
    out.world_position = world;
    out.position = position_world_to_clip(world.xyz);

@if(PREPASS_PIPELINE && UNCLIPPED_DEPTH_ORTHO_EMULATION) {
    out.unclipped_depth = out.position.z;
    out.position.z = min(out.position.z, 1.0);
}

@if((!PREPASS_PIPELINE && VERTEX_NORMALS) || (PREPASS_PIPELINE && NORMAL_PREPASS_OR_DEFERRED_PREPASS && VERTEX_NORMALS))
    out.world_normal = mesh_functions::mesh_normal_local_to_world(
        vertex.normal,
        vertex_in.instance_index,
    );

@if(VERTEX_UVS_A)
    out.uv = vertex.uv;
@if(VERTEX_UVS_B)
    out.uv_b = vertex.uv_b;
@if(VERTEX_COLORS)
    out.color = vertex.color;

@if(PREPASS_PIPELINE && MOTION_VECTOR_PREPASS)
    out.previous_world_position = world;

@if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = vertex_in.instance_index;

@if(VISIBILITY_RANGE_DITHER)
    out.visibility_range_dither = mesh_functions::get_visibility_range_dither_level(
        vertex_in.instance_index,
        world_from_local[3],
    );

    return out;
}
