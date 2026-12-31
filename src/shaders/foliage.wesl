//! Low plants on the ground round the eye (`scenery::foliage`): grass tufts, flowers, weeds,
//! ferns, brush and reeds, all of the same leaf (`LEAF` corners: two at its foot, two halfway,
//! its tip). No vertex comes from a mesh: the index says which corner of which leaf of which
//! tuft of which level. A level is a square of cells round the eye, each with a tuft that has
//! its place, its kind and its size from the cell's place on the map alone, so it stands still
//! as the eye moves. The farther levels have fewer and larger tufts and reach farther; a tuft
//! shrinks to nothing before its level's end, each at a distance of its own.
//!
//! What grows where, the ground's height and slope come from the chunks' points
//! (`Terrain::growth`); the colour is the ground's there, worked out as `ground.wesl` does.
//! The sway is `sway.wesl`'s, rolling downwind.

import bevy_pbr::render::{
    mesh_bindings::mesh,
    mesh_view_bindings::{view, globals},
    view_transformations::position_world_to_clip,
    pbr_functions::{apply_pbr_lighting, calculate_view, main_pass_post_lighting_processing},
    pbr_types::{pbr_input_new, STANDARD_MATERIAL_FLAGS_FOG_ENABLED_BIT},
};

struct Look {
    // The chunks' grid: its corner (xy, m), a chunk's side (z, m), the points a metre (w).
    grid: vec4<f32>,
    // The grid's chunks along x and z, a chunk's points along a side; whether the ground is
    // drawn in detail.
    more: vec4<u32>,
    // The roads' wetness and the sky's haze (`weather::wet::Surface`).
    wet: vec4<f32>,
    sky: vec4<f32>,
}

@group(3) @binding(0) var<uniform> look: Look;
// The wind (`WIND`), our car (`CAR`), then where each chunk's points start (`TABLE`, 0: not
// here), then those.
@group(3) @binding(1) var<storage, read> words: array<u32>;

const TAU: f32 = 6.2831853;

// `scenery::foliage`'s.
const WIND: u32 = 0u;
const CAR: u32 = 16u;
const TABLE: u32 = 32u;
const LEAF: u32 = 5u;
// `terrain::growth`'s.
const HEAD: u32 = 2u;
const VILLAGE_LAWN: u32 = 14u;
const REEDS: u32 = 15u;
const NO_GROUND: u32 = 10u;
const APART: f32 = 0.25;
const VERGE: f32 = 4.0;
const LIGHT: f32 = 0.3;
const GREEN: f32 = 0.05;

// The levels: how many cells along a side, how far apart (m), how far they reach (m), how many
// leaves a tuft has (`foliage::LEVELS`).
struct Level {
    side: u32,
    apart: f32,
    reach: f32,
    leaves: u32,
}

const LEVELS: u32 = 3u;

fn level(k: u32) -> Level {
    switch k {
        case 0u: { return Level(90u, 0.3, 13.0, 8u); }
        case 1u: { return Level(128u, 0.48, 30.0, 7u); }
        default: { return Level(128u, 1.0, 62.0, 6u); }
    }
}

struct Corner {
    @builtin(position) position: vec4<f32>,
    @location(0) world_position: vec4<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) colour: vec3<f32>,
    @location(3) @interpolate(flat) flags: u32,
}

// (As `ground.wesl`'s, from here on to `land_base`.)

// A hash of a lattice point to [0, 1).
fn hash(q: vec2<i32>) -> f32 {
    var h = (bitcast<u32>(q.x) * 0x8da6b343u) ^ (bitcast<u32>(q.y) * 0xd8163841u);
    h = (h ^ (h >> 15u)) * 0x2c1b3c6du;
    h = (h ^ (h >> 12u)) * 0x297a2d39u;
    h = h ^ (h >> 15u);
    return f32(h >> 8u) / 16777216.0;
}

const LARGE: f32 = 27.0;
const PATCHES: f32 = 6.3;
const TUSSOCKS: f32 = 1.25;

// Each land use's colour (`mesh::ground_color`).
fn land_base(kind: u32) -> vec3<f32> {
    switch kind {
        case 1u: { return vec3(0.42, 0.56, 0.33); }
        case 2u: { return vec3(0.78, 0.68, 0.42); }
        case 3u: { return vec3(0.70, 0.62, 0.42); }
        case 4u: { return vec3(0.52, 0.41, 0.30); }
        case 5u: { return vec3(0.46, 0.60, 0.26); }
        case 6u: { return vec3(0.36, 0.58, 0.28); }
        case 7u: { return vec3(0.32, 0.44, 0.24); }
        case 8u: { return vec3(0.17, 0.32, 0.15); }
        case 10u: { return vec3(0.15, 0.15, 0.155); }
        case 11u: { return vec3(0.30, 0.56, 0.22); }
        case 12u: { return vec3(0.25, 0.237, 0.214); }
        case 13u: { return vec3(0.37, 0.50, 0.29); }
        default: { return vec3(0.34, 0.53, 0.27); }
    }
}

// The villages' lawn (`palette`).
const LAWN: vec3<f32> = vec3(0.33, 0.52, 0.24);

// The noise `turned` has there (its value alone).
fn turned(p: vec2<f32>, r: vec2<f32>, size: f32, seed: i32) -> f32 {
    let x = vec2(dot(p, r), dot(p, vec2(-r.y, r.x))) / size;
    let i = vec2<i32>(floor(x)) + vec2(seed * 7919, seed * 104729);
    let t = fract(x);
    let s = t * t * (3.0 - 2.0 * t);
    return mix(
        mix(hash(i), hash(i + vec2(1, 0)), s.x),
        mix(hash(i + vec2(0, 1)), hash(i + vec2(1, 1)), s.x),
        s.y,
    ) * 2.0 - 1.0;
}

struct Noises {
    large: f32,
    patches: f32,
    tussocks: f32,
}

// The ground's colour where `kind` is, as `grass` and `forest` (its moss) mix it.
fn ground_colour(kind: u32, n: Noises) -> vec3<f32> {
    if look.more.w == 0u {
        return select(land_base(kind), LAWN, kind == VILLAGE_LAWN);
    }
    if kind == VILLAGE_LAWN {
        let m = 0.5 * n.large + 0.5 * n.patches;
        return LAWN * mix(vec3(1.0), vec3(1.25, 1.06, 0.95), 0.7 * smoothstep(0.0, 0.6, m))
            * mix(vec3(1.0), vec3(0.74, 0.87, 0.78), 0.7 * smoothstep(0.0, 0.6, -m));
    }
    if kind == 8u {
        return vec3(0.19, 0.31, 0.10);
    }
    let kept = kind == 11u || kind == 13u || kind == 1u;
    var colour = land_base(kind);
    let m = 0.55 * n.large + 0.45 * n.patches + 0.18 * n.tussocks;
    let much = select(1.0, 0.55, kept);
    colour *= mix(vec3(1.0), vec3(1.42, 1.12, 0.92), much * smoothstep(0.05, 0.55, m));
    colour *= mix(vec3(1.0), vec3(0.62, 0.80, 0.70), much * smoothstep(0.05, 0.55, -m));
    return colour * (1.0 + 0.10 * n.tussocks);
}

// The dice of a cell: another roll for each `salt`.
fn dice(cell: vec2<i32>, salt: i32) -> f32 {
    return hash(cell + vec2(salt * 7919, salt * 104729));
}

// What the ground is like at a tuft's place; nothing grows there unless `grows`.
struct Spot {
    grows: bool,
    height: f32,
    normal: vec3<f32>,
    kind: u32,
    // How far what's bare is (m), and a road (at most `VERGE`).
    room: f32,
    verge: f32,
    // The photo's tint (stops, greenness).
    light: f32,
    green: f32,
}

// How much the heights rise a point along `way` at point `m` (which has ground), from the
// points to both sides of it that have.
fn slope(points: u32, m: vec2<i32>, way: vec2<i32>, side: i32) -> f32 {
    var ends = array(0.0, 0.0);
    var apart = 0.0;
    let own = f32(words[points + u32(m.y * side + m.x)] & 0xffffu);
    for (var k = 0; k < 2; k++) {
        ends[k] = own;
        let at = clamp(m + way * (6 * k - 3), vec2(0), vec2(side - 1));
        let w = words[points + u32(at.y * side + at.x)];
        if ((w >> 16u) & 15u) != NO_GROUND {
            ends[k] = f32(w & 0xffffu);
            apart += f32(abs(dot(at - m, way)));
        }
    }
    return (ends[1] - ends[0]) / max(apart, 1.0);
}

fn spot(p: vec2<f32>, roll: vec2<f32>) -> Spot {
    var out: Spot;
    out.grows = false;
    let at = (p - look.grid.xy) / look.grid.z;
    let chunk = vec2<i32>(floor(at));
    if any(chunk < vec2(0)) || any(chunk >= vec2<i32>(look.more.xy)) {
        return out;
    }
    let start = words[TABLE + u32(chunk.y) * look.more.x + u32(chunk.x)];
    if start == 0u {
        return out;
    }
    let side = i32(look.more.z);
    let q = (p - look.grid.xy - vec2<f32>(chunk) * look.grid.z) * look.grid.w;
    let i = clamp(vec2<i32>(floor(q)), vec2(0), vec2(side - 2));
    let t = clamp(q - vec2<f32>(i), vec2(0.0), vec2(1.0));
    let points = start + HEAD;
    let first = points + u32(i.y * side + i.x);
    let w = vec4(
        words[first],
        words[first + 1u],
        words[first + u32(side)],
        words[first + u32(side) + 1u],
    );
    let growth = (w >> vec4(20u)) & vec4(7u);
    if any(growth == vec4(0u)) {
        return out;
    }
    out.grows = true;
    let shares = vec4((1.0 - t.x) * (1.0 - t.y), t.x * (1.0 - t.y), (1.0 - t.x) * t.y, t.x * t.y);
    let scale = bitcast<f32>(words[start + 1u]);
    out.height = bitcast<f32>(words[start]) + scale * dot(shares, vec4<f32>(w & vec4(0xffffu)));
    out.room = APART * dot(shares, vec4<f32>(growth));
    out.verge = VERGE / 7.0 * dot(shares, vec4<f32>((w >> vec4(23u)) & vec4(7u)));
    out.light = LIGHT * (dot(shares, vec4<f32>((w >> vec4(26u)) & vec4(7u))) / 3.0 - 1.0);
    out.green = GREEN * (dot(shares, vec4<f32>(w >> vec4(29u))) / 3.0 - 1.0);
    // One of the four's, so that borders are ragged.
    let one = select(vec2(0u), vec2(1u), t > roll);
    out.kind = (w[one.y * 2u + one.x] >> 16u) & 15u;
    // The slope over a cell of the ground's, smooth as `terrain::detail`'s.
    let m = clamp(vec2<i32>(round(q)), vec2(0), vec2(side - 1));
    let rise = scale * look.grid.w * vec2(
        slope(points, m, vec2(1, 0), side),
        slope(points, m, vec2(0, 1), side),
    );
    out.normal = normalize(vec3(-rise.x, 1.0, -rise.y));
    return out;
}

// The wind's vectors: wind, reach and gust as `sway.wesl`'s; our car's rows after them.
fn told(at: u32) -> vec4<f32> {
    return bitcast<vec4<f32>>(vec4(words[at], words[at + 1u], words[at + 2u], words[at + 3u]));
}

// How far (share of its length) a leaf's tip moves; `p` its tuft's place.
fn sway(p: vec2<f32>, roll: f32) -> vec2<f32> {
    let wind = told(WIND);
    let reaches = told(WIND + 4u);
    let gust = told(WIND + 8u);
    let t = globals.time;
    let k = clamp((t - gust.z) / max(gust.w - gust.z, 0.001), 0.0, 1.0);
    let g = mix(gust.x, gust.y, k);
    let lean = mix(reaches.x, reaches.y, g);
    let swing_by = mix(reaches.z, reaches.w, g);
    let to = wind.xy;
    // Waves rolling downwind, each tuft a little out of step.
    let phase = 0.25 * TAU * roll - dot(p, to) * (TAU / 9.0);
    let swing = sin(t * 0.55 * TAU + phase);
    let across = sin(t * 0.41 * TAU + phase * 1.7 + 1.3);
    let shake = wind.z * g * sin(t * 2.1 * TAU + roll * 40.0);
    return 0.6 * (to * (lean + swing_by * swing + shake)
        + vec2(-to.y, to.x) * (0.35 * swing_by * across + shake));
}

// How high (m) something at `foot` may stand under our car: its floor there, any height away
// from it.
fn under_car(foot: vec3<f32>) -> f32 {
    let half = told(CAR + 12u);
    if half.w == 0.0 {
        return 100.0;
    }
    let at = vec4(foot, 1.0);
    let here = vec3(dot(told(CAR), at), dot(told(CAR + 4u), at), dot(told(CAR + 8u), at));
    let out = max(abs(here.x) - half.x, abs(here.z) - half.z);
    let room = max(-half.y - here.y - 0.03, 0.0);
    // (Another car's height above, as on a bridge: none of its business.)
    return room + 3.0 * smoothstep(0.05, 0.9, out) + select(0.0, 100.0, abs(here.y) > 4.0);
}

// How a tuft's leaves are.
struct Plant {
    // The leaves' length (m) and half their width at the foot and halfway.
    long: f32,
    foot: f32,
    wide: f32,
    // How far out they lean (share of the length), how much they droop.
    lean: f32,
    droop: f32,
    // How far from the tuft's middle they stand (m).
    apart: f32,
    colour: vec3<f32>,
    // How much darker their feet and lighter their tips are.
    shade: f32,
    // A flower on it: its colour's (none: negative).
    flower: vec3<f32>,
}

const NO_FLOWER: vec3<f32> = vec3(-1.0);

fn grass_plant(long: f32, colour: vec3<f32>) -> Plant {
    return Plant(long, 0.013, 0.012, 0.42, 0.12, 0.15, colour, 1.0, NO_FLOWER);
}

// Mown grass: brighter than the ground (its own shade in the contact
// shading darkens it again), or it would be dark specks.
fn mown_plant(long: f32, ground: vec3<f32>) -> Plant {
    return Plant(long, 0.013, 0.011, 0.55, 0.12, 0.12, 1.2 * ground, 0.35, NO_FLOWER);
}

// What grows in `cell` of level `k` (of no length: nothing).
fn plant(k: u32, cell: vec2<i32>, s: Spot, n: Noises, ground: vec3<f32>) -> Plant {
    var none = grass_plant(0.0, ground);
    let roll = dice(cell, 11);
    let which = dice(cell, 12);
    let size = 0.75 + 0.5 * dice(cell, 13);
    if s.kind == 11u || s.kind == VILLAGE_LAWN || s.kind == 1u || s.kind == 13u {
        // Mown: a few short tufts near the eye.
        if k > 1u || roll > select(0.30, 0.42, k == 0u) {
            return none;
        }
        return mown_plant(0.08 * size, ground);
    }
    if s.kind == 8u {
        // A wood's floor: ferns in patches, low brush in others, a little grass on the moss.
        if k == 0u {
            return grass_plant(select(0.0, 0.16 * size, roll < 0.16 + 0.25 * n.tussocks), ground);
        }
        if roll < 0.55 * smoothstep(-0.05, 0.45, n.patches - 0.2 * n.large) {
            let green = vec3(0.14, 0.29, 0.08) * (0.85 + 0.3 * which);
            return Plant(0.66 * size, 0.008, 0.052, 0.95, 0.62, 0.03, green, 0.9, NO_FLOWER);
        }
        if roll < 0.5 * smoothstep(0.1, 0.55, n.large - 0.5 * n.patches) {
            let green = vec3(0.12, 0.22, 0.07) * (0.85 + 0.3 * which);
            return Plant(0.36 * size, 0.02, 0.055, 0.75, 0.3, 0.16, green, 0.9, NO_FLOWER);
        }
        return none;
    }
    if s.kind == REEDS {
        if roll > 0.6 {
            return grass_plant(0.4 * size, ground);
        }
        let straw = mix(ground, vec3(0.42, 0.45, 0.20), 0.45);
        return Plant(1.0 * size, 0.012, 0.012, 0.20, 0.05, 0.12, straw, 1.0, NO_FLOWER);
    }
    // Wild: meadows, scrub, the land between.
    let scrub = s.kind == 7u;
    let tall = select(select(0.34, 0.30, s.kind == 6u), 0.44, scrub);
    // Mown along the roads, higher from there on.
    let mown = 1.0 - smoothstep(1.7, 2.9, s.verge + 0.35 * n.tussocks);
    let lush = 1.0 - 0.28 * n.patches - 0.12 * n.large + 0.15 * n.tussocks;
    var long = mix(tall * lush, 0.13, mown) * size;
    if roll > mix(0.94, 0.7, mown) {
        return none;
    }
    var out = grass_plant(long, ground);
    if mown > 0.5 {
        return mown_plant(long, ground);
    }
    if k < 2u && which > select(0.955, 0.86, scrub) {
        // A weed: broad dark leaves.
        let green = ground * vec3(0.80, 0.92, 0.76);
        return Plant(0.9 * long, 0.012, 0.045, 0.6, 0.3, 0.05, green, 0.8, NO_FLOWER);
    }
    // Flowers in patches of one tint each, as the ground has them, others here and there.
    let grow = select(0.03, 0.05, s.kind == 0u) + 0.16 * smoothstep(0.1, 0.6, n.patches - 0.3 * n.large);
    if k < 2u && which < grow {
        out.flower = select(
            select(vec3(0.85, 0.83, 0.72), vec3(0.85, 0.68, 0.12), n.large > 0.0),
            vec3(0.52, 0.36, 0.62),
            fract(which * 389.0) > 0.85,
        );
    }
    return out;
}

@vertex
fn vertex(
    @builtin(vertex_index) vertex_index: u32,
    @builtin(instance_index) instance: u32,
) -> Corner {
    var out: Corner;
    // (Nothing drawn: all of a leaf's corners in one place.)
    out.position = vec4(0.0, 0.0, 0.0, 1.0);
    let index = vertex_index - mesh[instance].first_vertex_index;
    let corner = index % LEAF;
    var leaf = index / LEAF;
    var k = 0u;
    var l = level(0u);
    while k + 1u < LEVELS && leaf >= l.side * l.side * l.leaves {
        leaf -= l.side * l.side * l.leaves;
        k += 1u;
        l = level(k);
    }
    let tuft = leaf / l.leaves;
    leaf %= l.leaves;

    // Its cell: the square moves with the eye, a cell's tuft doesn't.
    let eye = view.world_position;
    let cell = vec2<i32>(floor(eye.xz / l.apart)) - i32(l.side / 2u)
        + vec2<i32>(vec2(tuft % l.side, tuft / l.side));
    // (Each level's tufts rolled anew.)
    let own = cell + vec2(i32(k) * 50021, i32(k) * 90001);
    let p = (vec2<f32>(cell) + 0.05 + 0.9 * vec2(dice(own, 1), dice(own, 2))) * l.apart;
    if distance(p, eye.xz) >= l.reach {
        return out;
    }
    let s = spot(p, vec2(dice(own, 3), dice(own, 4)));
    if !s.grows {
        return out;
    }
    let foot = vec3(p.x, s.height, p.y);
    // Out of the picture.
    let seen = view.clip_from_world * vec4(foot, 1.0);
    let lens = vec2(view.clip_from_view[0].x, view.clip_from_view[1].y);
    if any(abs(seen.xy) > vec2(max(seen.w, 0.0)) + 1.6 * (1.0 + lens)) || seen.w < -1.6 {
        return out;
    }
    // Shrinking towards the level's end, each from somewhere else on; none in the eye.
    let far = distance(foot, eye);
    let start = l.reach * (0.40 + 0.40 * dice(own, 5));
    let share = (1.0 - smoothstep(start, start + 0.2 * l.reach, far)) * smoothstep(0.3, 0.9, far);
    if share <= 0.01 {
        return out;
    }

    let n = Noises(
        turned(p, vec2(0.956, 0.292), LARGE, 1),
        turned(p, vec2(0.755, 0.656), PATCHES, 2),
        turned(p, vec2(0.342, 0.940), TUSSOCKS, 3),
    );
    var ground = ground_colour(s.kind, n);
    if s.kind != VILLAGE_LAWN {
        // The photo's tint, and the mown verge's.
        let green = s.green * dot(ground, vec3(0.5));
        ground = max(ground * exp2(s.light) + vec3(-green, green, 0.0), vec3(0.0));
        if look.more.w != 0u && s.kind != 8u {
            let mow = 1.0 - smoothstep(1.7, 2.1, s.verge + 0.35 * n.tussocks);
            ground *= mix(vec3(1.0), vec3(1.20, 1.10, 0.95), mow);
        }
    }
    var what = plant(k, own, s, n, ground);
    // Lower beside what's bare, none on the worn edge of a road.
    let edge = min(s.room / 1.4, smoothstep(0.35, 1.0, s.verge));
    what.long *= share * clamp(edge, 0.0, 1.0);
    what.long = min(what.long, under_car(foot));
    if what.long < 0.02 {
        return out;
    }

    // The leaf: which way it leans, how it bends.
    let mine = own + vec2(i32(leaf) * 1571, i32(leaf) * 3323);
    let around = TAU * (f32(leaf) * 0.381966 + dice(own, 6) + 0.12 * dice(mine, 7));
    let way = vec2(cos(around), sin(around));
    var long = what.long * (0.65 + 0.5 * dice(mine, 8));
    var lean = what.lean * (0.45 + 0.9 * dice(mine, 9));
    var half = vec2(what.foot, what.wide);
    let row = corner / 2u;
    var u = select(select(0.0, 0.5, row == 1u), 1.0, row == 2u);
    var tone = select(select(0.76, 1.08, row == 1u), 1.30, row == 2u);
    // Farther tufts stand for more: wider, and calmer.
    half *= 1.0 + 0.55 * f32(k);
    var colour = what.colour;
    let flower = what.flower.x >= 0.0 && leaf < 2u;
    if flower {
        // The first leaf is the flower on top of the second, its stalk.
        long = 1.12 * what.long;
        lean = 0.15;
        half = vec2(0.004);
        if leaf == 0u {
            u = 1.0;
        }
    }
    let up = normalize(vec3(0.0, 1.0, 0.0) + 0.5 * s.normal);
    let root = foot + vec3(way.x, 0.0, way.y) * what.apart * share * dice(mine, 10)
        - s.normal * 0.02;
    let blown = sway(p, dice(own, 14)) * long * u * u;
    var world = root + up * long * (u - what.droop * u * u)
        + vec3(way.x, 0.0, way.y) * lean * long * u * u + vec3(blown.x, 0.0, blown.y);
    // On a slope a leaf leaning uphill follows it.
    world.y -= dot(s.normal.xz, world.xz - foot.xz) / s.normal.y * (1.0 - 0.5 * u);
    // Its face half turned to the eye, never thinner than about a pixel.
    let to_eye = normalize(eye - foot);
    let facing = normalize(vec2(-to_eye.z, to_eye.x) + vec2(1e-4, 0.0));
    let across = vec2(-way.y, way.x);
    let side = normalize(facing + 0.8 * across * sign(dot(across, facing) + 1e-4));
    let pixel = 2.0 * far / (lens.y * view.viewport.w);
    let right = select(-1.0, 1.0, (corner & 1u) == 1u);
    if flower && leaf == 0u {
        // Five corners round its middle, lying half open to the sky.
        let size = max(0.021 + 0.012 * dice(own, 15), 0.8 * pixel);
        let star = array(vec2(-0.6, -0.8), vec2(0.6, -0.8), vec2(-0.95, 0.3), vec2(0.95, 0.3), vec2(0.0, 1.0));
        let at = star[corner] * size;
        world += vec3(side.x, 0.0, side.y) * at.x + normalize(view.world_from_view[1].xyz + vec3(way.x, 0.4, way.y)) * at.y;
        colour = what.flower;
        tone = 1.0;
    } else if row < 2u {
        let wide = max(select(half.x, half.y, row == 1u) * min(share * 2.0, 1.0), 0.55 * pixel);
        world += vec3(side.x, 0.0, side.y) * right * wide;
    }
    let calm = what.shade * (1.0 - 0.6 * smoothstep(8.0, 60.0, far));
    let roll = 0.86 + 0.28 * dice(mine, 16);
    out.colour = colour * mix(1.0, tone * roll, calm);
    out.position = position_world_to_clip(world);
    out.world_position = vec4(world, 1.0);
    // Lit as the ground is, a little as it leans.
    out.normal = normalize(s.normal + 0.18 * u * vec3(way.x, 0.3, way.y));
    out.flags = mesh[instance].flags;
    return out;
}

@fragment
fn fragment(in: Corner) -> @location(0) vec4<f32> {
    let n = normalize(in.normal);
    var colour = in.colour;
    var pbr = pbr_input_new();
    pbr.flags = in.flags;
    pbr.is_orthographic = false;
    pbr.V = calculate_view(in.world_position, false);
    pbr.frag_coord = in.position;
    pbr.world_position = in.world_position;
    pbr.world_normal = n;
    pbr.N = n;
    pbr.material.perceptual_roughness = 0.95;
    // Wet as the land is (`ground.wesl`).
    let k = clamp((globals.time - look.wet.z) / max(look.wet.w - look.wet.z, 1e-3), 0.0, 1.0);
    let w = mix(look.wet.x, look.wet.y, k);
    var sheen = 0.0;
    if w > 0.0 {
        colour *= 1.0 - 0.25 * w;
        pbr.material.perceptual_roughness = mix(0.95, 0.5, w);
        sheen = (0.02 + 0.98 * pow(1.0 - max(dot(n, pbr.V), 0.0), 5.0)) * 0.18 * w;
    }
    pbr.material.base_color = vec4(colour, 1.0);
    pbr.material.flags = STANDARD_MATERIAL_FLAGS_FOG_ENABLED_BIT;
    var out = apply_pbr_lighting(pbr);
    out = vec4(mix(out.rgb, look.sky.rgb, sheen), 1.0);
    return main_pass_post_lighting_processing(pbr, out);
}
