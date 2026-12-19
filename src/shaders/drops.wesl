//! Raindrops on the windscreen, seen from the driver's seat (`weather::screen`): a strip
//! just inside the glass (the first UV: across it and up along it, m), blended, unlit;
//! the dash, the pillars and the roof's lining, nearer, hide it where the glass isn't.
//! Drops come in cells of the glass, each at its own pace (from bevy's `globals.time`),
//! landing at once and drying away, as many as the rain's amount (eased as told,
//! `wind::Eased`) shows; each a lens: dim through its body, darker at its lower edge, a glint up one side.

import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::main_pass_post_lighting_processing,
    mesh_view_bindings::globals,
};

struct Drops {
    // The amount (0..1): from, to, between the times start and end (s).
    amount: vec4<f32>,
    // The drops' colour (rgb, linear) and opacity (a).
    color: vec4<f32>,
}

@group(3) @binding(100) var<uniform> drops: Drops;

// A cell of the glass (m).
const CELL: f32 = 0.03;

fn hash(q: vec2<i32>, salt: u32) -> f32 {
    var h = (bitcast<u32>(q.x) * 0x8da6b343u) ^ (bitcast<u32>(q.y) * 0xd8163841u) ^ (salt * 0x2c1b3c6du);
    h = (h ^ (h >> 15u)) * 0x2c1b3c6du;
    h = (h ^ (h >> 12u)) * 0x297a2d39u;
    h = h ^ (h >> 15u);
    return f32(h >> 8u) / 16777216.0;
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    let pbr_input = pbr_input_from_standard_material(in, is_front);
    let t = globals.time;
    let k = clamp((t - drops.amount.z) / max(drops.amount.w - drops.amount.z, 1e-3), 0.0, 1.0);
    let amount = mix(drops.amount.x, drops.amount.y, k);
    var p = vec2(0.0);
@if(VERTEX_UVS_A)
    p = in.uv;
    let id = vec2<i32>(floor(p / CELL));
    // Each cell's drop: whether it's there at this rain, its pace, place and size.
    let there = step(hash(id, 1u), 0.75 * amount);
    let pace = 2.0 + 4.0 * hash(id, 2u);
    let age = fract(t / pace + hash(id, 3u));
    let centre = (vec2<f32>(id) + 0.25 + 0.5 * vec2(hash(id, 4u), hash(id, 5u))) * CELL;
    let radius = CELL * (0.12 + 0.22 * hash(id, 6u)) * (1.0 - 0.4 * age);
    let off = (p - centre) / radius;
    let d = length(off);
    let lens = 1.0 - smoothstep(0.8, 1.0, d);
    // A lens: dim through its body, a darker lower edge, a small glint up one side.
    let edge = smoothstep(0.55, 0.95, d) * smoothstep(-0.2, 0.6, -off.y);
    let glint = 1.0 - smoothstep(0.0, 0.35, length(off - vec2(-0.3, 0.4)));
    let alpha = there * lens * (0.3 + 0.35 * edge + 0.5 * glint) * (1.0 - age) * drops.color.a;
    var out: FragmentOutput;
    out.color = vec4(drops.color.rgb * (0.55 - 0.3 * edge + 0.9 * glint), alpha);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
