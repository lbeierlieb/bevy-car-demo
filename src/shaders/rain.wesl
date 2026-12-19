//! The rain (`weather::rain::RainLook`): streaks falling through a box round the eye, moved
//! wholly here. Each drop is a quad whose four vertices share its home in the box (the
//! position, 0..1 on each axis); the first UV is the corner (across -1..1, along 0..1),
//! the second the drop's rank (x, 0..1: shown while under the rain's amount) and its
//! length's share (y). A drop falls at the rain's velocity from its home by bevy's
//! `globals.time`, wrapped into the box round the eye, so the rain stays put in the world
//! as the eye moves through it. Hidden drops fold to nothing. Each streak is turned to
//! face the eye and at least `look.least` pixels wide (thinner: fainter, as the wires).
//! Unlit, blended, fogged after; main pass only.

import bevy_pbr::render::forward_io::{Vertex, VertexOutput, FragmentOutput, decompress_vertex};

import bevy_pbr::render::{
    view_transformations::position_world_to_clip,
    mesh_view_bindings::{view, globals},
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::main_pass_post_lighting_processing,
};

struct Rain {
    // The box's side (x, m) and height (y, m), how far the drops fall a second (z, m/s),
    // a streak's length (w, m).
    space: vec4<f32>,
    // The drift with the wind (xy, m/s along the map's x and z), the eye's clear room
    // (z, m: none drawn nearer), a streak's width (w, m).
    drift: vec4<f32>,
    // The amount (0..1): from, to, between the times start and end (s).
    amount: vec4<f32>,
    // The drops' colour (rgb, linear) and opacity (a).
    color: vec4<f32>,
    // The least width (x, pixels).
    least: vec4<f32>,
}

@group(3) @binding(100) var<uniform> rain: Rain;

@vertex
fn vertex(vertex_in: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let vertex = decompress_vertex(vertex_in, vertex_in.instance_index);
    var corner = vec2(0.0);
    var drop = vec2(1.0);
@if(VERTEX_UVS_A)
    corner = vertex.uv;
@if(VERTEX_UVS_B)
    drop = vertex.uv_b;
    let t = globals.time;
    let k = clamp((t - rain.amount.z) / max(rain.amount.w - rain.amount.z, 1e-3), 0.0, 1.0);
    let amount = mix(rain.amount.x, rain.amount.y, k);
    let size = vec3(rain.space.x, rain.space.y, rain.space.x);
    let velocity = vec3(rain.drift.x, -rain.space.z, rain.drift.y);
    let eye = view.world_position;
    // Its place in the box round the eye: the box's middle a little above the eye.
    let moved = vertex.position * size + velocity * t;
    let middle = eye + vec3(0.0, 0.25 * size.y, 0.0);
    let rel = fract((moved - middle) / size + 0.5) - 0.5;
    let centre = middle + rel * size;
    let to_eye = eye - centre;
    let distance = max(length(to_eye), 0.01);
    // Faded towards the box's sides (where it wraps) and out of the eye's clear room.
    let edge = 2.0 * max(max(abs(rel.x), abs(rel.z)), abs(rel.y));
    var fade = (1.0 - smoothstep(0.6, 1.0, edge))
        * smoothstep(rain.drift.z, rain.drift.z + 0.6, distance);
    if drop.x >= amount || fade <= 0.0 {
        // Folded away, outside the clip volume.
        out.position = vec4(2.0, 2.0, 2.0, 1.0);
        out.world_position = vec4(centre, 1.0);
@if(VERTEX_UVS_A)
        out.uv = corner;
@if(VERTEX_UVS_B)
        out.uv_b = vec2(0.0);
        return out;
    }
    let along = normalize(velocity);
    var across = cross(along, to_eye);
    if length(across) < 1e-4 * distance {
        across = vec3(1.0, 0.0, 0.0);
    }
    across = normalize(across);
    let pixel = 2.0 * distance / (view.clip_from_view[1][1] * view.viewport.w);
    let half = max(0.5 * rain.drift.w, 0.5 * rain.least.x * pixel);
    fade *= 0.5 * rain.drift.w / half;
    let streak = rain.space.w * (0.6 + 0.8 * drop.y);
    let world = centre + across * corner.x * half - along * corner.y * streak;
    out.world_position = vec4(world, 1.0);
    out.position = position_world_to_clip(world);
@if(VERTEX_UVS_A)
    out.uv = corner;
@if(VERTEX_UVS_B)
    out.uv_b = vec2(fade, 0.0);
@if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = vertex_in.instance_index;
    return out;
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    let pbr_input = pbr_input_from_standard_material(in, is_front);
    var fade = 1.0;
    var across = 0.0;
    var along = 0.5;
@if(VERTEX_UVS_B)
    fade = in.uv_b.x;
@if(VERTEX_UVS_A) {
    across = in.uv.x;
    along = in.uv.y;
}
    // Soft across, the head brighter than the tail.
    let shape = (1.0 - across * across) * (1.0 - along) * smoothstep(0.0, 0.15, along) * 1.6;
    var out: FragmentOutput;
    out.color = vec4(rain.color.rgb, rain.color.a * fade * shape);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
