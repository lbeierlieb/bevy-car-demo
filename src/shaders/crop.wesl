//! The crops' vertex shader (`crops::CropLook`), the main pass's and the prepass's: gust
//! waves rolling downwind over the fields bend the crop's tops (by the first UV's bend
//! share squared: 0 at the edge's foot and a stem's root, 1 on the canopy, more up a tuft), the normal tips
//! downwind with them and bent crop shows lighter. A tuft's tip folds down into the
//! canopy (by the second UV's x, m) towards the edge of the ring round the camera.
//! The wave field is smooth and its phases come from the CPU, so the world position is
//! fine to feed it (a 12 m wave at a few km is good to a fraction of a millimetre).

@if(PREPASS_PIPELINE)
import bevy_pbr::prepass::io::{Vertex, VertexOutput, decompress_vertex};
@else
import bevy_pbr::render::forward_io::{Vertex, VertexOutput, decompress_vertex};

import bevy_pbr::render::{mesh_functions, view_transformations::position_world_to_clip};

struct Crops {
    // Which way it blows (x, y: the map's x and z), the steady lean and the waves' depth
    // (z, w: m at the top).
    wind: vec4<f32>,
    // The wave trains' phases (x, y: cycles), the sheen (z).
    waves: vec4<f32>,
    // The camera (x, y: the map's x and z), where tufts start folding and where they're
    // gone (z, w: m).
    eye: vec4<f32>,
}

@group(3) @binding(100) var<uniform> crops: Crops;

const TAU: f32 = 6.2831853;
// As `crops::WAVELENGTHS`.
const LONG: f32 = 12.0;
const LONGER: f32 = 19.0;

/// How bent the crop is at `p` (0..1): two wave trains rolling downwind, the first's
/// fronts wavering across the wind.
fn wave(p: vec2<f32>) -> f32 {
    let to = crops.wind.xy;
    let along = dot(p, to);
    let across = dot(p, vec2(-to.y, to.x));
    let a = sin(TAU * (along / LONG - crops.waves.x) + 1.3 * sin(across / 17.0));
    let b = sin(TAU * ((along * 0.94 + across * 0.34) / LONGER - crops.waves.y));
    let w = clamp(0.5 + 0.32 * a + 0.22 * b, 0.0, 1.0);
    return w * w;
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
    var bent = 0.0;
    var share = 0.0;
@if(VERTEX_UVS_A && VERTEX_UVS_B) {
    let w = wave(world.xz);
    share = vertex.uv.x;
    // How far the top bends here (m), how far this vertex moves.
    let bend = crops.wind.z + crops.wind.w * w;
    let moved = bend * share * share;
    let to = crops.wind.xy;
    // A tuft's tip folds into the canopy towards the ring's edge.
    let from_eye = distance(world.xz, crops.eye.xy);
    let gone = smoothstep(crops.eye.z, crops.eye.w, from_eye);
    world = vec4(
        world.x + to.x * moved,
        world.y - 0.3 * moved - vertex.uv_b.x * gone,
        world.z + to.y * moved,
        1.0,
    );
    bent = w;
}
    out.world_position = world;
    out.position = position_world_to_clip(world.xyz);

@if(PREPASS_PIPELINE && UNCLIPPED_DEPTH_ORTHO_EMULATION) {
    out.unclipped_depth = out.position.z;
    out.position.z = min(out.position.z, 1.0);
}

@if((!PREPASS_PIPELINE && VERTEX_NORMALS) || (PREPASS_PIPELINE && NORMAL_PREPASS_OR_DEFERRED_PREPASS && VERTEX_NORMALS)) {
    let normal = mesh_functions::mesh_normal_local_to_world(
        vertex.normal,
        vertex_in.instance_index,
    );
    // Bent crop leans its face downwind.
    let lean = (crops.wind.z + crops.wind.w * bent) * min(share, 1.0) * 1.6;
    out.world_normal = normalize(normal + vec3(crops.wind.x, 0.0, crops.wind.y) * lean);
}

@if(VERTEX_UVS_A)
    out.uv = vertex.uv;
@if(VERTEX_UVS_B)
    out.uv_b = vertex.uv_b;
@if(VERTEX_COLORS) {
    // Bent crop shows lighter (the stalks' sheen), standing crop between the waves a
    // little darker.
    let sheen = crops.waves.z * min(share, 1.0);
    let shade = 1.0 + sheen * (bent - 0.4) * 1.5;
    out.color = vec4(vertex.color.rgb * shade + vec3(0.06 * sheen * bent), vertex.color.a);
}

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
