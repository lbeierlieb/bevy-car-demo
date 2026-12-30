//! The ready-made trees where the chunks have them (`trees::placed`), the main pass's
//! shader and the shadows' (the prepass). No vertex comes from a mesh: the index says
//! which corner of which face of which run of the chunk's part (the mesh's tag says where
//! that starts), the run which tree and which ready-made one (`Placed::words`,
//! `Made::words`). A tree out of its level's range, or a run past the part's last, has no
//! size.
//!
//! The levels cross over by the tree's distance to the main view's eye (the shadows' and
//! the main pass's `lod_view_world_position`), each pixel of one tree at one level alone.
//! Leaves are cut out of cards by calculation; everything painted on a crown is by where it
//! is on its tree, so it doesn't swim in the wind. The sway is `sway.wesl`'s.

import bevy_pbr::render::{
    mesh_bindings::mesh,
    mesh_functions::get_world_from_local,
    mesh_view_bindings::view,
    view_transformations::position_world_to_clip,
};
@if(!PREPASS_PIPELINE)
import bevy_pbr::render::{
    mesh_view_bindings::globals,
    pbr_functions::{alpha_discard, apply_pbr_lighting, calculate_view, main_pass_post_lighting_processing},
    pbr_types::{
        pbr_input_new,
        STANDARD_MATERIAL_FLAGS_ALPHA_MODE_ALPHA_TO_COVERAGE,
        STANDARD_MATERIAL_FLAGS_FOG_ENABLED_BIT,
    },
};
@if(PREPASS_PIPELINE)
import bevy_render::globals::Globals;
@if(PREPASS_PIPELINE && MOTION_VECTOR_PREPASS)
import bevy_pbr::prepass::bindings::previous_view_uniforms;

@if(PREPASS_PIPELINE)
@group(0) @binding(1) var<uniform> globals: Globals;

struct Look {
    // From where to where the near trees go over into the middle ones, and those into the
    // far ones (m).
    fades: vec4<f32>,
    // How many faces a run has at each level.
    runs: vec4<u32>,
    // Nearer trees than this are in the shadow map by their stand-ins, the others by their
    // far form (m).
    casts: vec4<f32>,
}

@group(3) @binding(0) var<uniform> look: Look;
@group(3) @binding(1) var<storage, read> made: array<vec4<u32>>;
@group(3) @binding(2) var<storage, read> placed: array<u32>;

const TAU: f32 = 6.2831853;

// `made::Level`.
const NEAR: u32 = 0u;
const MIDDLE: u32 = 1u;
const FAR: u32 = 2u;
const CASTER: u32 = 3u;

// What a surface is (`made`).
const BIRCH: u32 = 2u;
const DABS: u32 = 3u;
const LEAVES: u32 = 5u;
const NEEDLES: u32 = 6u;
const TIP: u32 = 7u;
const TUFT: u32 = 8u;

// `placed::TREE`, `HEAD`, `made::UNIT`.
const TREE: u32 = 8u;
const HEAD: u32 = 2u;
const UNIT: u32 = 8u;

struct Corner {
    @builtin(position) position: vec4<f32>,
    @location(0) world_position: vec4<f32>,
    @location(1) world_normal: vec3<f32>,
    @location(2) colour: vec3<f32>,
    // Where on its card (-1..1 each way).
    @location(3) card: vec2<f32>,
    // Where on its tree (m), still.
    @location(4) on_tree: vec3<f32>,
    // The surface, its card's seed, the mesh's flags.
    @location(5) @interpolate(flat) what: vec3<u32>,
    // The pixels it has, by `threshold`: from, to.
    @location(6) @interpolate(flat) share: vec2<f32>,
    @if(PREPASS_PIPELINE && UNCLIPPED_DEPTH_ORTHO_EMULATION)
    @location(7) unclipped_depth: f32,
}

fn snorm16(bits: u32) -> f32 {
    return max(f32(bitcast<i32>(bits << 16u) >> 16u) / 32767.0, -1.0);
}

fn unorm16(bits: u32) -> f32 {
    return f32(bits & 0xffffu) / 65535.0;
}

// Whether this draws the sun's shadow map (the prepass also draws the main view, where
// something asks for it: the motion blur).
fn shadow_map() -> bool {
@if(PREPASS_PIPELINE)
    return view.clip_from_view[3].w == 1.0;
@else
    return false;
}

// The share of its pixels a tree has at `level`, this far from the eye.
fn share(level: u32, far: f32) -> vec2<f32> {
    if shadow_map() {
        // The stand-in or the far form.
        let stand_in = far < look.casts.x;
        return vec2(0.0, select(0.0, 1.0, stand_in == (level == CASTER)));
    }
    // A mirror (`mirrors::MirrorProjection`: lopsided, the main view's isn't) shows only
    // the far trees, near ones too.
    if view.clip_from_view[2].x != 0.0 || view.clip_from_view[2].y != 0.0 {
        return vec2(0.0, 1.0);
    }
    let near = 1.0 - smoothstep(look.fades.x, look.fades.y, far);
    let middle = max(near, 1.0 - smoothstep(look.fades.z, look.fades.w, far));
    if level == NEAR {
        return vec2(0.0, near);
    }
    if level == MIDDLE {
        return vec2(near, middle);
    }
    return vec2(middle, 1.0);
}

// The wind's vectors (`placed::GUST`): wind, reach and gust as `sway.wesl`'s.
fn blown(k: u32) -> vec4<f32> {
    return bitcast<vec4<f32>>(vec4(
        placed[4u * k],
        placed[4u * k + 1u],
        placed[4u * k + 2u],
        placed[4u * k + 3u],
    ));
}

// As `sway.wesl`'s: how far (m) what's at `height_on` (0..1) of a tree moves.
fn bend(height_on: f32, phase_on: f32, reach: f32, quick: f32) -> vec3<f32> {
    let height = clamp(height_on, 0.0, 1.0);
    let phase = phase_on * TAU;
    let t = globals.time;
    let wind = blown(0u);
    let reaches = blown(1u);
    let gust = blown(2u);
    let k = clamp((t - gust.z) / max(gust.w - gust.z, 0.001), 0.0, 1.0);
    let g = mix(gust.x, gust.y, k);
    let lean = mix(reaches.x, reaches.y, g);
    let swing_by = mix(reaches.z, reaches.w, g);
    let shake_by = wind.z * g;
    let pace = quick * TAU;
    let swing = sin(t * pace + phase);
    let across = sin(t * pace * 0.73 + phase * 1.7 + 1.3);
    let shake = sin(t * 2.7 * TAU + phase * 3.0 + height * 4.0);
    let shake_across = sin(t * 3.4 * TAU + phase * 5.0 + height * 3.0);
    let along = lean + swing_by * swing + shake_by * shake;
    let side = 0.35 * swing_by * across + shake_by * shake_across;
    let to = wind.xy;
    let flat = (to * along + vec2(-to.y, to.x) * side) * reach * height * height;
    return vec3(flat.x, 0.0, flat.y);
}

@vertex
fn vertex(
    @builtin(vertex_index) vertex_index: u32,
    @builtin(instance_index) instance: u32,
) -> Corner {
    var out: Corner;
    // (Nothing drawn: all of a face's corners in one place.)
    out.position = vec4(0.0, 0.0, 0.0, 1.0);
    let index = vertex_index - mesh[instance].first_vertex_index;
    let tag = mesh[instance].tag;
    let level = tag >> 29u;
    let start = tag & 0x1fffffffu;
    let face = index / 4u;
    let size = look.runs[level];
    let run = face / size;
    if run >= placed[start + 1u] {
        return out;
    }
    let entry = placed[start + HEAD + run];
    let at = start - placed[start] + TREE * (entry & 0xffffu);
    let world_from_local = get_world_from_local(instance);
    let foot = world_from_local[3].xyz + vec3(
        bitcast<f32>(placed[at]),
        bitcast<f32>(placed[at + 1u]),
        bitcast<f32>(placed[at + 2u]),
    );
    let part = share(level, distance(foot, view.lod_view_world_position));
    if part.x >= part.y {
        return out;
    }
    let corner = made[((entry >> 16u) * UNIT + face % size) * 4u + index % 4u];
    let code = (corner.y >> 16u) & 0xfu;
    // Its place in shares of the tree's height and its crown's radius.
    let p = 2.0 * vec3(snorm16(corner.x), snorm16(corner.x >> 16u), snorm16(corner.y));
    var n = unpack4x8snorm(corner.z).xyz;
    let turned = placed[at + 3u];
    let tall = placed[at + 4u];
    let deep = placed[at + 5u];
    let leaves = placed[at + 6u];
    let sway = placed[at + 7u];
    let height = 64.0 * unorm16(tall);
    var local = p * vec3(64.0 * unorm16(tall >> 16u), height, 64.0 * unorm16(deep));
    // Mirrored, then turned about its foot.
    let flip = select(1.0, -1.0, (leaves >> 31u) != 0u);
    local.x *= flip;
    n.x *= flip;
    local.y += local.x * 4.0 * snorm16(deep >> 16u);
    let turn = TAU * unorm16(turned);
    let c = cos(turn);
    let s = sin(turn);
    let place = vec3(c * local.x + s * local.z, local.y, c * local.z - s * local.x);
    // Its lean, more so higher up.
    let lean = vec2(
        f32(bitcast<i32>(sway << 22u) >> 22u),
        f32(bitcast<i32>(sway << 12u) >> 22u),
    ) * (4.0 / 511.0);
    let up = max(p.y, 0.0);
    let leant = lean * up * (0.5 + 0.5 * up);
    let world = foot + place + vec3(leant.x, 0.0, leant.y) + bend(
        p.y,
        unorm16(turned >> 16u),
        f32(sway >> 20u) / 4095.0,
        f32((leaves >> 24u) & 0x7fu) / 63.5,
    );
    let own = unpack4x8unorm(corner.w).xyz;
    out.colour = select(own, 2.0 * own * unpack4x8unorm(leaves).xyz, code > BIRCH);
    out.position = position_world_to_clip(world);
    out.world_position = vec4(world, 1.0);
    out.world_normal = vec3(c * n.x + s * n.z, n.y, c * n.z - s * n.x);
    out.card = vec2(f32((corner.y >> 20u) & 3u), f32((corner.y >> 22u) & 3u)) - 1.0;
    out.on_tree = local;
    out.what = vec3(code, corner.y >> 24u, mesh[instance].flags);
    out.share = part;
@if(PREPASS_PIPELINE && UNCLIPPED_DEPTH_ORTHO_EMULATION) {
    out.unclipped_depth = out.position.z;
    out.position.z = min(out.position.z, 1.0);
}
    return out;
}

fn hash(n: u32) -> f32 {
    var h = (n * 0x27d4eb2du) ^ 0x165667b1u;
    h = (h ^ (h >> 15u)) * 0x85ebca6bu;
    h = h ^ (h >> 13u);
    return f32(h & 0xffffffu) / 16777216.0;
}

// A leaf at `p` of a twig up the card's middle, its leaves `apart` and about `long`:
// how far inside the nearest one it is (below 0: outside), and which.
fn twig(p: vec2<f32>, seed: u32, apart: f32, long: f32) -> vec2<f32> {
    let right = select(0u, 1u, p.x > 0.0);
    let out = abs(p.x);
    // They slant upwards: the same slant for all, so each has a band of its own.
    let along = (p.y + 0.9 - 0.62 * out) / apart + 0.5 * f32(right);
    let k = floor(along);
    let who = seed * 64u + u32(k + 8.0) * 2u + right;
    let roll = hash(who);
    // Shorter towards the twig's end, and none past it.
    let up = k * apart - 0.9;
    let reach = long * (0.72 + 0.5 * roll) * (1.0 - 0.45 * smoothstep(0.1, 0.8, up))
        * step(up, 0.66) * step(-1.0, up);
    let x = out / max(reach, 0.01);
    // Widest a third along, pointed.
    let half = 0.5 * apart * 0.96 * 3.1 * x * (1.0 - x) * (1.2 - 0.6 * x);
    let off = abs(along - k - 0.5) * apart;
    return vec2(select(half - off, -1.0, x >= 1.0), f32(who & 0xffffu));
}

// The leaves on a card at `p`: how far inside one (as `twig`), and which. `large`: fewer
// and larger ones.
fn leaves(p: vec2<f32>, seed: u32, large: bool) -> vec2<f32> {
    let apart = select(0.27, 0.42, large);
    // Two twigs crossing, the second turned.
    let a = twig(p, seed, apart, 0.62);
    let turn = 1.15 + 0.7 * hash(seed + 7000u);
    let c = cos(turn);
    let s = sin(turn);
    let q = vec2(c * p.x - s * p.y, s * p.x + c * p.y);
    let b = twig(q, seed + 256u, apart, 0.62);
    return select(b, a, a.x > b.x);
}

// The end of a bough of needles at `p` (x along it, from -1): how far inside its ragged
// edge it is.
fn tip(p: vec2<f32>, seed: u32) -> f32 {
    let x = 0.5 * (p.x + 1.0);
    let side = select(0u, 32u, p.y > 0.0);
    // Teeth slanting forward, each as long as it likes.
    let at = (x - 0.35 * abs(p.y)) * 6.0;
    let k = floor(at);
    let long = 0.62 + 0.38 * hash(seed * 64u + u32(k + 8.0) + side);
    let tooth = 1.0 - 0.42 * (at - k);
    let half = (1.0 - x * x) * long * tooth;
    return half - abs(p.y);
}

// How much of the pixel is covered (0..1), `foot` the size of a pixel on the card.
fn cover(what: u32, card: vec2<f32>, seed: u32, foot: f32) -> f32 {
    // (Grown a little with the distance, so that thin leaves don't thin out.)
    if what == LEAVES || what == TUFT {
        let inside = leaves(card, seed, what == TUFT).x;
        return clamp((inside + 0.35 * min(foot, 0.3)) / max(foot, 0.001) + 0.5, 0.0, 1.0);
    }
    if what == TIP {
        return clamp(tip(card, seed) / max(foot, 0.001) + 0.5, 0.0, 1.0);
    }
    return 1.0;
}

// The pixels' order in a cross-over (interleaved gradient noise, 0..1).
fn threshold(pixel: vec2<f32>) -> f32 {
    return fract(52.9829189 * fract(dot(floor(pixel), vec2(0.06711056, 0.00583715))));
}

// Whether the prepass leaves a pixel out: past the leaves' edges; in the main view what the
// main pass doesn't cover whole, too.
fn left_out(in: Corner) -> bool {
    let covered = cover(in.what.x, in.card, in.what.y, length(fwidth(in.card)));
    if shadow_map() {
        return covered < 0.5;
    }
    let order = threshold(in.position.xy);
    return covered < 0.999 || order < in.share.x || order >= in.share.y;
}

@if(PREPASS_PIPELINE && PREPASS_FRAGMENT)
struct Prepass {
    @if(NORMAL_PREPASS)
    @location(0) normal: vec4<f32>,
    @if(MOTION_VECTOR_PREPASS)
    @location(1) motion_vector: vec2<f32>,
    @if(UNCLIPPED_DEPTH_ORTHO_EMULATION)
    @builtin(frag_depth) frag_depth: f32,
}

@if(PREPASS_PIPELINE && PREPASS_FRAGMENT)
@fragment
fn fragment(in: Corner) -> Prepass {
    if left_out(in) {
        discard;
    }
    var out: Prepass;
@if(NORMAL_PREPASS)
    out.normal = vec4(normalize(in.world_normal) * 0.5 + 0.5, 1.0);
@if(MOTION_VECTOR_PREPASS) {
    // (The camera's motion alone, as the other trees'.)
    let now = view.unjittered_clip_from_world * in.world_position;
    let before = previous_view_uniforms.unjittered_clip_from_world * in.world_position;
    out.motion_vector = (now.xy / now.w - before.xy / before.w) * vec2(0.5, -0.5);
}
@if(UNCLIPPED_DEPTH_ORTHO_EMULATION)
    out.frag_depth = in.unclipped_depth;
    return out;
}

@if(PREPASS_PIPELINE && !PREPASS_FRAGMENT)
@fragment
fn fragment(in: Corner) {
    if left_out(in) {
        discard;
    }
}

@if(!PREPASS_PIPELINE)
@fragment
fn fragment(in: Corner) -> @location(0) vec4<f32> {
    let foot = length(fwidth(in.card));
    let grain = length(fwidth(in.on_tree));
    let order = threshold(in.position.xy);
    if order < in.share.x || order >= in.share.y {
        discard;
    }
    let what = in.what.x;
    let covered = cover(what, in.card, in.what.y, foot);
    if covered <= 0.0 {
        discard;
    }
    var n = normalize(in.world_normal);
    var colour = in.colour;
    var through = 0.0;
    if what == LEAVES || what == TUFT {
        let which = u32(leaves(in.card, in.what.y, what == TUFT).y);
        let roll = hash(which + 90000u);
        // Each leaf its tone and tilt, as far as one can be told.
        let show = 1.0 - smoothstep(0.12, 0.5, foot);
        colour *= 1.0 + show * 0.44 * (roll - 0.5);
        n = normalize(n + show * 0.4 * vec3(roll - 0.5, 0.25, fract(roll * 7.0) - 0.5));
        through = 0.30;
    } else if what == TIP {
        colour *= 1.0 - 0.16 * smoothstep(0.25, 0.0, abs(in.card.y)) * (1.0 - smoothstep(0.1, 0.5, foot));
        through = 0.08;
    } else if what == DABS || what == NEEDLES {
        // Dabs of a tone and a tilt each, in cells bent out of square.
        let size = select(vec3(0.42, 0.36, 0.42), vec3(0.30, 0.62, 0.30), what == NEEDLES);
        let q = in.on_tree / size;
        let bent = q + 0.45 * sin(q.yzx * 1.9 + vec3(0.0, 1.7, 3.1)) + 0.3 * sin(q.zxy * 3.7);
        let cell = vec3<i32>(floor(bent));
        let who = (bitcast<u32>(cell.x) * 0x8da6b343u) ^ (bitcast<u32>(cell.y) * 0xd8163841u)
            ^ (bitcast<u32>(cell.z) * 0xcb1ab31fu);
        let roll = hash(who);
        let show = 1.0 - smoothstep(0.25, 0.9, grain / size.x);
        colour *= 1.0 + show * 0.36 * (roll - 0.5);
        n = normalize(n + show * 0.6 * (vec3(roll, fract(roll * 13.0), fract(roll * 57.0)) - 0.5));
        through = 0.06;
    } else if what == BIRCH {
        // Dark marks across the white bark.
        let row = floor(in.on_tree.y / 0.22);
        let r = hash(u32(row + 20000.0));
        let around = atan2(in.on_tree.z, in.on_tree.x) / TAU;
        let long = (0.4 + 1.1 * hash(u32(row + 30000.0))) / TAU;
        let high = abs(fract(in.on_tree.y / 0.22) - 0.5);
        if abs(fract(around + r) - 0.5) < long && high < 0.17 {
            colour *= mix(0.22, 0.75, smoothstep(0.05, 0.2, grain));
        }
    }
    var pbr = pbr_input_new();
    pbr.flags = in.what.z;
    pbr.is_orthographic = view.clip_from_view[3].w == 1.0;
    pbr.V = calculate_view(in.world_position, pbr.is_orthographic);
    pbr.frag_coord = in.position;
    pbr.world_position = in.world_position;
    pbr.world_normal = n;
    pbr.N = n;
    pbr.material.base_color = vec4(colour, 1.0);
    pbr.material.perceptual_roughness = 0.9;
    // (No shine: crowns lit from behind would go pale.)
    pbr.material.reflectance = vec3(0.0);
    pbr.material.diffuse_transmission = through;
    pbr.material.flags = STANDARD_MATERIAL_FLAGS_ALPHA_MODE_ALPHA_TO_COVERAGE
        | STANDARD_MATERIAL_FLAGS_FOG_ENABLED_BIT;
    var out = main_pass_post_lighting_processing(pbr, apply_pbr_lighting(pbr));
    out = alpha_discard(pbr.material.flags, 0.5, vec4(out.rgb, covered));
    return out;
}
