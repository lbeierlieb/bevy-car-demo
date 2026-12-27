//! The instrument cluster's pieces (`cockpit::cluster`), unlit: every corner carries its
//! colours (lit and dark, by day and by night) and when it's lit, the mesh's tag what the
//! piece reads (`cluster::reading`), so driving changes no mesh or material.
//!
//! What lies on the slot's face in one plane is drawn in its layers' order by depth: each
//! layer's corners are drawn in along their own ray to the eye, which moves nothing on the
//! picture. The corners are worked out from the eye, not in the world, whose f32 places are
//! a millimetre apart far out on the map.

import bevy_pbr::render::{
    forward_io::Vertex,
    mesh_functions::{get_tag, get_world_from_local},
    mesh_view_bindings::view,
    pbr_functions::main_pass_post_lighting_processing,
    pbr_types::pbr_input_new,
};

struct Corner {
    @builtin(position) position: vec4<f32>,
    // Lit and dark (linear); a: whether it's seen at all.
    @location(0) lit: vec4<f32>,
    @location(1) dark: vec4<f32>,
    // The reading, and from and to where it lights this (`When::Within`).
    @location(2) reading: vec3<f32>,
}

// The tag's bits (`cluster::reading`).
const NIGHT: u32 = 0x80000000u;
const SHARE: u32 = 0xffffu;
const COUNT: u32 = 16u;

// How a corner's lit (`cockpit::cluster`): always, within a stretch of the scale, by a digit
// (that many of them more: `When::Shows`' count).
const ALWAYS: u32 = 0u;
const WITHIN: u32 = 1u;
const SHOWS: u32 = 2u;
// Or how a needle moves with the reading, always lit: turned about a point by an angle
// clockwise from the first to the second, or slid from a point to another.
const TURNS: u32 = 16u;
const SLIDES: u32 = 17u;

// How much of its way to the eye a layer is nearer than the last, and the first than
// where it lies (so clear of the dashboard behind it).
const LAYER: f32 = 1e-4;
const FIRST: f32 = 0.01;

// A colour packed as 0xrrggbb in a float (less than 0: none), linear.
fn unpacked(packed: f32) -> vec4<f32> {
    if packed < 0.0 {
        return vec4(0.0);
    }
    let bits = u32(packed);
    let srgb = vec3<f32>(vec3(bits >> 16u, (bits >> 8u) & 255u, bits & 255u)) / 255.0;
    let low = srgb / 12.92;
    let high = pow((srgb + 0.055) / 1.055, vec3(2.4));
    return vec4(select(high, low, srgb <= vec3(0.04045)), 1.0);
}

@vertex
fn vertex(vertex: Vertex) -> Corner {
    var out: Corner;
    let world_from_local = get_world_from_local(vertex.instance_index);
    let tag = get_tag(vertex.instance_index);
    let mode = u32(vertex.uv_b.x);
    let share = f32(tag & SHARE) / 65535.0;
    var at = vertex.position;
    if mode == TURNS {
        let angle = mix(vertex.uv.x, vertex.uv.y, share);
        let s = sin(angle);
        let c = cos(angle);
        at = vec3(vertex.color.zw + vec2(c * at.x + s * at.y, c * at.y - s * at.x), at.z);
    } else if mode == SLIDES {
        at += vec3(mix(vertex.uv, vertex.color.zw, share), 0.0);
    }
    let turned = (world_from_local * vec4(at, 0.0)).xyz;
    let from_eye = turned + (world_from_local[3].xyz - view.world_position);
    let seen = (view.view_from_world * vec4(from_eye, 0.0)).xyz;
    let nearer = 1.0 - FIRST - LAYER * vertex.uv_b.y;
    out.position = view.clip_from_view * vec4(seen * nearer, 1.0);

    let night = (tag & NIGHT) != 0u;
    out.lit = unpacked(select(vertex.color.x, vertex.color.y, night));
    out.dark = unpacked(select(select(vertex.color.z, vertex.color.w, night), -1.0, mode >= TURNS));
    if mode == ALWAYS || mode >= TURNS {
        out.reading = vec3(1.0, 0.0, 2.0);
    } else if mode == WITHIN {
        out.reading = vec3(share, vertex.uv);
    } else {
        let count = mode - SHOWS;
        let shown = (tag >> (4u * u32(vertex.uv.x))) & 15u;
        let on = (u32(vertex.uv.y) & (1u << shown)) != 0u
            && (count == 0u || count == ((tag >> COUNT) & 7u));
        out.reading = vec3(select(0.0, 1.0, on), 0.5, 2.0);
        // (Not seen, it isn't drawn: all characters lie one over the other.)
        if !on && out.dark.a == 0.0 {
            out.position = vec4(0.0, 0.0, 0.0, 1.0);
        }
    }
    return out;
}

@fragment
fn fragment(in: Corner) -> @location(0) vec4<f32> {
    // Lit from where the reading reaches, a fill's edge a pixel wide.
    let edge = max(fwidth(in.reading.y), 1e-6);
    let lit = clamp((in.reading.x - in.reading.y) / edge, 0.0, 1.0)
        * step(in.reading.x, in.reading.z);
    let color = mix(in.dark, in.lit, lit);
    if color.a < 0.5 {
        discard;
    }
    // (In the sum a colour that isn't there counts nothing.)
    var pbr_input = pbr_input_new();
    pbr_input.frag_coord = in.position;
    return main_pass_post_lighting_processing(pbr_input, vec4(color.rgb / color.a, 1.0));
}
