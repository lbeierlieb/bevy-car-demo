//! The map's ground (`scenery::ground::GroundLook`): the standard material's lighting on
//! the ground's vertex colours, and near the eye the villages' ground at half a metre
//! (`format::village`) drawn from a chunk's layer in the shared array (`layers`, the slot
//! in the mesh's tag): each class a flat colour with a subtle pattern (pavers' joints,
//! gravel's grain, mottled lawn and soil), the borders soft between the nearest cells, or
//! along the lines the map has for them where the parcel map is traced.
//! The detail fades out with the distance and as a pixel covers more ground than a cell
//! (no shimmer), into the 2 m cells' colours: the vertex colour's alpha says a cell's
//! most common class of the layer where that's paved, gravel or soil (`Chunk::cell_color`),
//! its rgb is the cell's land use colour (what the layer's `NONE` shows).
//! With the graphics setting "Ground detail" the land itself is drawn in detail by its use
//! (`land_look`), on meshes made for it.

import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
    mesh_functions::get_tag,
    mesh_view_bindings::{view, globals, lights},
};

struct Ground {
    // The chunks' grid: its corner (xy, m), a chunk's side (z, m), the layer's cells a
    // metre (w).
    grid: vec4<f32>,
    // The grid's chunks a row (x), the layer's cells a chunk's side (y), where the detail
    // starts to fade and where it's gone (zw, m from the eye).
    more: vec4<f32>,
    // The roads' wetness (`weather::wet`): from, to, between the times start and end (s).
    wet: vec4<f32>,
    // The sky's haze as the dome draws it (rgb, linear), for the paved ground's sheen.
    sky: vec4<f32>,
}

@group(3) @binding(100) var<uniform> ground: Ground;
// A chunk's layer a slot, a cell a texel (`Terrain::village_texels`).
@group(3) @binding(101) var layers: texture_2d_array<u32>;

// The classes (`format::village`).
const NONE: u32 = 0u;
const ASPHALT: u32 = 1u;
const PAVERS: u32 = 2u;
const GRAVEL: u32 = 3u;
const LAWN: u32 = 4u;
const SOIL: u32 = 5u;
const COUNT: u32 = 6u;

// A pixel covering this much ground (m) shows the cells in full; this much, not at all.
const FOOT_FULL: f32 = 0.45;
const FOOT_GONE: f32 = 0.9;
// Half the width of the soft border between two cells (in cells; 0.5: all of a cell).
const SOFT: f32 = 0.35;
// Half the width of the soft border along a line (m), and the ground a pixel may cover (m)
// for the lines to be drawn.
const EDGE: f32 = 0.04;
const LINES: f32 = 0.4;

// Each class's colour (linear), flat as the land use classes'.
fn palette(kind: u32) -> vec3<f32> {
    switch kind {
        case ASPHALT: { return vec3(0.15, 0.15, 0.155); }
        case PAVERS: { return vec3(0.205, 0.191, 0.178); }
        case GRAVEL: { return vec3(0.25, 0.237, 0.214); }
        case LAWN: { return vec3(0.33, 0.52, 0.24); }
        case SOIL: { return vec3(0.23, 0.187, 0.145); }
        default: { return vec3(0.0); }
    }
}

// A hash of a lattice point to [0, 1).
fn hash(q: vec2<i32>) -> f32 {
    var h = (bitcast<u32>(q.x) * 0x8da6b343u) ^ (bitcast<u32>(q.y) * 0xd8163841u);
    h = (h ^ (h >> 15u)) * 0x2c1b3c6du;
    h = (h ^ (h >> 12u)) * 0x297a2d39u;
    h = h ^ (h >> 15u);
    return f32(h >> 8u) / 16777216.0;
}

// Smooth value noise in [-1, 1] at `f` lattice points a metre: `local` (m) from the
// chunk's corner, `origin` the corner's lattice point (whole: seamless across chunks).
fn noise(local: vec2<f32>, origin: vec2<i32>, f: f32) -> f32 {
    let x = local * f;
    let i = vec2<i32>(floor(x)) + origin * i32(round(ground.grid.z * f));
    let t = fract(x);
    let s = t * t * (3.0 - 2.0 * t);
    let a = mix(hash(i), hash(i + vec2(1, 0)), s.x);
    let b = mix(hash(i + vec2(0, 1)), hash(i + vec2(1, 1)), s.x);
    return mix(a, b, s.y) * 2.0 - 1.0;
}

// How much of a pattern `size` m fine shows where a pixel covers `foot` m (none once it
// can't be drawn without shimmer).
fn fine(foot: f32, size: f32) -> f32 {
    return 1.0 - smoothstep(0.25 * size, 0.7 * size, foot);
}

// Pavers: 20 by 10 cm in a running bond, each a little lighter or darker, dark joints.
fn pavers(local: vec2<f32>, origin: vec2<i32>, foot: f32) -> f32 {
    let size = vec2(0.2, 0.1);
    let q = local / size;
    let rows = origin * vec2<i32>(round(ground.grid.z / size));
    let row = i32(floor(q.y)) + rows.y;
    let x = q.x + 0.5 * f32(row & 1);
    let stone = vec2(i32(floor(x)) + rows.x, row);
    let e = vec2(fract(x), fract(q.y)) * size;
    let edge = min(min(e.x, size.x - e.x), min(e.y, size.y - e.y));
    let joint = 1.0 - smoothstep(0.004, 0.004 + foot, edge);
    let k = fine(foot, 0.1);
    return 1.0 + k * (0.10 * (hash(stone) - 0.5) - 0.28 * joint + 0.03);
}

// A class's colour at `local` (m from the chunk's corner); `NONE` is the land's.
fn class_color(kind: u32, local: vec2<f32>, origin: vec2<i32>, foot: f32, land: vec3<f32>)
    -> vec3<f32> {
    let base = palette(kind);
    switch kind {
        case ASPHALT: {
            let grain = noise(local, origin, 25.0) * fine(foot, 0.04);
            return base * (1.0 + 0.06 * grain + 0.04 * noise(local, origin, 1.0));
        }
        case PAVERS: {
            return base * (pavers(local, origin, foot) + 0.03 * noise(local, origin, 1.0));
        }
        case GRAVEL: {
            let grain = noise(local, origin, 30.0) * fine(foot, 0.033);
            let pebbles = noise(local, origin, 8.0) * fine(foot, 0.125);
            return base * (1.0 + 0.16 * grain + 0.08 * pebbles + 0.05 * noise(local, origin, 2.0));
        }
        case LAWN: {
            let blades = noise(local, origin, 12.0) * fine(foot, 0.08);
            var lawn = base * (1.0 + 0.07 * blades + 0.08 * noise(local, origin, 1.25));
            @if(VERTEX_UVS_A) {
                lawn *= lawn_tone;
            }
            return lawn;
        }
        case SOIL: {
            let crumbs = noise(local, origin, 20.0) * fine(foot, 0.05);
            return base * (1.0 + 0.10 * crumbs + 0.10 * noise(local, origin, 1.5));
        }
        default: {
            return land;
        }
    }
}

// The layer's cell `c` in slot `slot` (clamped into the chunk).
fn cell_at(c: vec2<i32>, slot: i32) -> u32 {
    return textureLoad(layers, clamp(c, vec2(0), vec2(i32(ground.more.y) - 1)), slot, 0).r;
}

fn class_at(c: vec2<i32>, slot: i32) -> u32 {
    return min(cell_at(c, slot) & 15u, COUNT - 1u);
}

// A point of a cell's rim (`format::village::RIM`), in cells from its corner.
fn on_rim(at: u32) -> vec2<f32> {
    let t = f32(at & 63u) / 64.0;
    switch at >> 6u {
        case 0u: { return vec2(t, 0.0); }
        case 1u: { return vec2(1.0, t); }
        case 2u: { return vec2(1.0 - t, 1.0); }
        default: { return vec2(0.0, 1.0 - t); }
    }
}

// The layer drawn at `p`: where its borders have lines, a cell's class either side of the
// line through it; else the four nearest cells' classes, soft at their borders.
fn near(p: vec2<f32>, tag: u32, foot: f32, land: vec3<f32>) -> vec3<f32> {
    let index = (tag >> 8u) & 0x7fffffu;
    let row = u32(ground.more.x);
    let origin = vec2(i32(index % row), i32(index / row));
    let local = p - ground.grid.xy - vec2<f32>(origin) * ground.grid.z;
    let slot = i32(tag & 255u) - 1;
    if (tag >> 31u) != 0u && foot < LINES {
        let q = local * ground.grid.w;
        let cell = cell_at(vec2<i32>(floor(q)), slot);
        if (cell & 128u) == 0u {
            let mine = class_color(min(cell & 15u, COUNT - 1u), local, origin, foot, land);
            let start = on_rim((cell >> 8u) & 255u);
            let along = on_rim((cell >> 16u) & 255u) - start;
            @if(VERTEX_UVS_A) {
                relief = relief_of(cell & 15u);
            }
            if dot(along, along) == 0.0 {
                return mine;
            }
            let to = q - floor(q) - start;
            let off = (along.x * to.y - along.y * to.x) / length(along) / ground.grid.w;
            let beyond = class_color((cell >> 4u) & 7u, local, origin, foot, land);
            let soft = max(EDGE, 0.7 * foot);
            let share = smoothstep(-soft, soft, off);
            @if(VERTEX_UVS_A) {
                relief = mix(relief_of((cell >> 4u) & 7u), relief, share);
            }
            return mix(beyond, mine, share);
        }
    }
    let f = local * ground.grid.w - 0.5;
    let i = vec2<i32>(floor(f));
    let t = f - floor(f);
    // Softer as a pixel covers more of a cell.
    let soft = clamp(SOFT + 0.5 * foot * ground.grid.w, SOFT, 0.5);
    let w = smoothstep(vec2(0.5 - soft), vec2(0.5 + soft), t);
    var weights = array<f32, 6>(0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    weights[class_at(i, slot)] += (1.0 - w.x) * (1.0 - w.y);
    weights[class_at(i + vec2(1, 0), slot)] += w.x * (1.0 - w.y);
    weights[class_at(i + vec2(0, 1), slot)] += (1.0 - w.x) * w.y;
    weights[class_at(i + vec2(1, 1), slot)] += w.x * w.y;
    var color = vec3(0.0);
    @if(VERTEX_UVS_A) {
        relief = 0.0;
    }
    for (var c = 0u; c < COUNT; c++) {
        if weights[c] > 0.0 {
            @if(VERTEX_UVS_A) {
                relief += weights[c] * relief_of(c);
            }
            color += weights[c] * class_color(c, local, origin, foot, land);
        }
    }
    return color;
}

// The land in detail (the graphics setting "Ground detail"): on the meshes made for it, which
// have a UV (`terrain::detail` says what's in the vertices); without one none of this is
// compiled. Each use of the land has a look of its own (`use_look`) made of the same few
// noises: at most four shared by all uses (`Pixel`) and one more for each look mixed at a
// pixel (one; at a border two, at most four), and every pattern is gone before it's finer than
// a pixel or two (`fine`), its noise not looked up any more: some 60 m ahead of a driver two
// are left, far off one, then none.

const PI: f32 = 3.14159265;
// How many ways land is worked over half a turn (`terrain::ways::WAYS`).
const WAYS: f32 = 64.0;
// The verge's reach (m), and what the tint's greenness is multiplied by in the colour
// (`terrain::detail`'s).
const VERGE: f32 = 4.0;
const GREEN_TIMES: f32 = 5.0;
// A water's bed (`terrain::water::BED`).
const BED: vec3<f32> = vec3(0.30, 0.28, 0.19);
// Bare earth, as steep slopes show it.
const EARTH: vec3<f32> = vec3(0.47, 0.40, 0.33);

// The noises' sizes (m a lattice point).
const LARGE: f32 = 27.0;
const PATCHES: f32 = 6.3;
const TUSSOCKS: f32 = 1.25;
const GRAIN: f32 = 0.17;

// What the villages' lawns take of the land's detail.
var<private> lawn_tone: vec3<f32> = vec3(1.0);
// How much of the land's relief the villages' layer leaves where it's drawn (`near`).
var<private> relief: f32 = 1.0;

// How much of the land's relief a class of the villages' layer has.
fn relief_of(kind: u32) -> f32 {
    switch kind {
        case NONE: { return 1.0; }
        case ASPHALT, PAVERS: { return 0.15; }
        default: { return 0.6; }
    }
}

// Value noise in [-1, 1] (x) and its slope (yz), a lattice point a unit.
fn sloped(x: vec2<f32>, seed: i32) -> vec3<f32> {
    let i = vec2<i32>(floor(x)) + vec2(seed * 7919, seed * 104729);
    let t = fract(x);
    let s = t * t * (3.0 - 2.0 * t);
    let d = 6.0 * t * (1.0 - t);
    let a = hash(i);
    let b = hash(i + vec2(1, 0));
    let c = hash(i + vec2(0, 1));
    let k = a - b - c + hash(i + vec2(1, 1));
    return vec3(
        a + (b - a) * s.x + (c - a) * s.y + k * s.x * s.y,
        d.x * (b - a + k * s.y),
        d.y * (c - a + k * s.x),
    ) * 2.0 - vec3(1.0, 0.0, 0.0);
}

// `sloped` at `p` (m) on a lattice turned by the unit vector `r`, `size` m a point (so no two
// noises' lattices line up); its slope along the map's x and z. Faded out as it gets too fine,
// and not looked up then.
fn turned(p: vec2<f32>, r: vec2<f32>, size: f32, seed: i32, foot: f32) -> vec3<f32> {
    let shows = fine(foot, size);
    if shows <= 0.0 {
        return vec3(0.0);
    }
    let n = sloped(vec2(dot(p, r), dot(p, vec2(-r.y, r.x))) / size, seed);
    return shows * vec3(n.x, n.y * r + n.z * vec2(-r.y, r.x));
}

// How the land looks somewhere: its colour, its relief's slope (along x and z), how much the
// wet darkens it.
struct Land {
    color: vec3<f32>,
    slope: vec2<f32>,
    soaks: f32,
}

// What every look at a pixel is made of.
struct Pixel {
    p: vec2<f32>,
    // The ground it covers (m), and its two sides on it (for `foot_across`).
    foot: f32,
    px: vec2<f32>,
    py: vec2<f32>,
    large: vec3<f32>,
    patches: vec3<f32>,
    tussocks: vec3<f32>,
    grain: vec3<f32>,
    // The mown stripes here (-1 to 1, 0 where there are none).
    mown: f32,
}

// How much ground a pixel covers across lines running at right angles to `across` (m): lines
// seen along them show much farther than ones seen from the side.
fn foot_across(n: Pixel, across: vec2<f32>) -> f32 {
    return abs(dot(n.px, across)) + abs(dot(n.py, across));
}

fn along_way(way: u32) -> vec2<f32> {
    let a = f32(way) * PI / WAYS;
    return vec2(cos(a), sin(a));
}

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

// Mown stripes across `along`, 1.2 m a pair.
fn mown(n: Pixel, along: vec2<f32>) -> f32 {
    let across = vec2(-along.y, along.x);
    let v = sin(dot(n.p, across) * 2.0 * PI / 1.2);
    return clamp(2.5 * v, -1.0, 1.0) * fine(foot_across(n, across), 1.0);
}

fn grass(kind: u32, n: Pixel) -> Land {
    var color = land_base(kind);
    // Lawns, graveyards and gardens are kept; meadows, scrub and the rest grow wild.
    let kept = kind == 11u || kind == 13u || kind == 1u;
    // Drier and lusher patches.
    let m = 0.55 * n.large.x + 0.45 * n.patches.x + 0.18 * n.tussocks.x;
    let much = select(1.0, 0.55, kept);
    color *= mix(vec3(1.0), vec3(1.42, 1.12, 0.92), much * smoothstep(0.05, 0.55, m));
    color *= mix(vec3(1.0), vec3(0.62, 0.80, 0.70), much * smoothstep(0.05, 0.55, -m));
    if kept {
        color *= 1.0 + 0.13 * select(n.mown, 0.0, kind == 1u);
    } else if fine(n.foot, 0.45) > 0.0 {
        // Streaks where the wind combs it.
        let r = vec2(0.83, 0.56);
        let q = vec2(dot(n.p, r) / 2.6, dot(n.p, vec2(-r.y, r.x)) / 0.45);
        color *= 1.0 + 0.13 * sloped(q + 0.4 * n.tussocks.x, 5).x * fine(n.foot, 0.45);
    }
    color *= 1.0 + 0.10 * n.tussocks.x + 0.16 * n.grain.x;
    // A few flowers, in patches of one tint each.
    if kind == 6u && n.foot < 0.112 {
        let c = floor(n.p / 0.3);
        let h = hash(vec2<i32>(c));
        let grow = 0.10 * smoothstep(0.1, 0.6, n.patches.x - 0.3 * n.large.x);
        if h < grow {
            let at = 0.3 * vec2(fract(h * 913.0), fract(h * 3571.0)) * 0.6 + 0.06;
            let size = 0.02 + 0.015 * fract(h * 7177.0);
            let away = distance(n.p - c * 0.3, at);
            let tint = select(
                select(vec3(0.85, 0.83, 0.72), vec3(0.85, 0.68, 0.12), n.large.x > 0.0),
                vec3(0.52, 0.36, 0.62),
                fract(h * 389.0) > 0.85,
            );
            let there = (1.0 - smoothstep(size, size + n.foot, away)) * fine(n.foot, 0.16);
            color = mix(color, tint, there);
        }
    }
    let rough = select(1.0, 0.45, kept);
    return Land(color, rough * (0.10 * n.tussocks.yz + 0.13 * n.grain.yz), 0.25);
}

// A wood's floor: litter with moss on it, single leaves near the eye.
fn forest(n: Pixel) -> Land {
    let m = 0.5 * n.patches.x + 0.35 * n.large.x + 0.35 * n.tussocks.x;
    var litter = mix(
        vec3(0.245, 0.175, 0.105),
        vec3(0.185, 0.125, 0.08),
        smoothstep(-0.3, 0.5, n.large.x),
    );
    let shows = fine(n.foot, 0.2);
    if shows > 0.0 {
        // One in each square of a crooked grid, turned as it fell.
        let q = vec2(0.8 * n.p.x + 0.6 * n.p.y, 0.8 * n.p.y - 0.6 * n.p.x) / 0.15
            + 0.225 * n.grain.yz + 0.8 * n.tussocks.xy;
        let leaf = hash(vec2<i32>(floor(q)) + vec2(0, 77777));
        let a = 2.0 * PI * fract(leaf * 57.0);
        let to = fract(q) - 0.5
            - 0.22 * vec2(fract(leaf * 131.0) - 0.5, fract(leaf * 377.0) - 0.5);
        let lies = vec2(cos(a) * to.x + sin(a) * to.y, 1.9 * (cos(a) * to.y - sin(a) * to.x));
        let edge = n.foot / 0.15;
        let there = (1.0 - smoothstep(0.38 - edge, 0.38 + edge, length(lies))) * shows;
        let tone = mix(vec3(0.70, 0.62, 0.60), vec3(1.65, 1.35, 1.0), fract(leaf * 911.0));
        litter *= mix(vec3(1.0), tone, 0.75 * there);
    }
    let moss = vec3(0.19, 0.31, 0.10) * (1.0 + 0.25 * n.grain.x);
    var color = mix(litter, moss, smoothstep(0.12, 0.42, m));
    color *= 1.0 + 0.12 * n.tussocks.x + 0.14 * n.grain.x;
    return Land(color, 0.13 * n.tussocks.yz + 0.16 * n.grain.yz, 0.3);
}

// A field worked `along`: furrows or rows, clods or straw along them, the machine's passes
// (6 m each) and, but on ploughed land, its wheels' tracks every third.
fn field(kind: u32, along: vec2<f32>, n: Pixel) -> Land {
    let across = vec2(-along.y, along.x);
    let v = dot(n.p, across) + 0.05 * n.tussocks.x + 0.10 * n.patches.x;
    let wide = foot_across(n, across);
    let ploughed = kind == 4u;
    let row = select(0.5, 0.8, ploughed);
    let phase = v * 2.0 * PI / row;
    let k = fine(wide, row);
    var bits = 0.0;
    if fine(n.foot, 0.3) > 0.0 {
        bits = sloped(vec2(dot(n.p, along) / 0.9, v / 0.22), 9).x * fine(n.foot, 0.3);
    }
    let strip = v / 6.0;
    let i = i32(floor(strip));
    let next = smoothstep(0.5 - max(0.02, wide / 6.0), 0.5, fract(strip) - 0.5);
    let band = mix(hash(vec2(i, 4242)), hash(vec2(i + 1, 4242)), next) - 0.5;
    let off = abs(abs(fract(v / 18.0) - 0.5) * 18.0 - 0.9);
    let track = (1.0 - smoothstep(0.16, 0.28 + wide, off)) * fine(wide, 0.9);
    var color = land_base(kind) * (1.0 + select(0.16, 0.24, ploughed) * sin(phase) * k
        + 0.14 * bits + 0.14 * band * fine(wide, 6.0)
        + 0.10 * n.patches.x + 0.10 * n.large.x + 0.10 * n.grain.x);
    if !ploughed {
        color *= 1.0 - 0.22 * track;
    }
    let ridge = cos(phase) * k * select(0.14, 0.27, ploughed);
    return Land(color, ridge * across + 0.06 * n.tussocks.yz + 0.12 * n.grain.yz, 0.35);
}

fn use_look(kind: u32, along: vec2<f32>, n: Pixel) -> Land {
    switch kind {
        case 2u, 3u, 4u, 5u: { return field(kind, along, n); }
        case 8u: { return forest(n); }
        case 10u: { return Land(land_base(kind) * (1.0 + 0.05 * n.patches.x), vec2(0.0), 0.45); }
        case 12u: {
            let color = land_base(kind) * (1.0 + 0.2 * n.grain.x + 0.08 * n.patches.x);
            return Land(color, 0.10 * n.grain.yz, 0.35);
        }
        default: { return grass(kind, n); }
    }
}

// The land at `p`: `uv`, `tint` and `byte` as `terrain::detail` packs them, `up` how much it
// faces up, `px` and `py` the pixel's sides on the ground.
fn land_look(
    p: vec2<f32>,
    uv: vec2<f32>,
    tint: vec3<f32>,
    byte: u32,
    up: f32,
    foot: f32,
    px: vec2<f32>,
    py: vec2<f32>,
) -> Land {
    let packed = vec2<u32>(round(uv * 32767.0) + 32767.0);
    let size = 4.0 / ground.grid.w * f32(1u << (packed.y & 3u));
    let q = (p - ground.grid.xy) / size;
    // Its cell, though the pixel's middle may lie just beyond the triangle.
    var cell = floor(q);
    let odd = vec2((packed.y >> 2u) & 1u, (packed.y >> 3u) & 1u);
    let wrong = (vec2<u32>(vec2<i32>(cell)) & vec2(1u)) != odd;
    cell += select(vec2(0.0), select(vec2(-1.0), vec2(1.0), q - cell > vec2(0.5)), wrong);
    let t = clamp(q - cell, vec2(0.0), vec2(1.0));

    var n: Pixel;
    n.p = p;
    n.foot = foot;
    n.px = px;
    n.py = py;
    n.large = turned(p, vec2(0.956, 0.292), LARGE, 1, foot);
    n.patches = turned(p, vec2(0.755, 0.656), PATCHES, 2, foot);
    n.tussocks = turned(p, vec2(0.342, 0.940), TUSSOCKS, 3, foot);
    n.grain = turned(p, vec2(0.602, 0.799), GRAIN, 4, foot);

    // The corners' shares, their borders crooked and a little soft.
    let shares = vec4((1.0 - t.x) * (1.0 - t.y), t.x * (1.0 - t.y), (1.0 - t.x) * t.y, t.x * t.y);
    let kinds = (vec4(packed.x) >> vec4(0u, 4u, 8u, 12u)) & vec4(15u);
    let seconds = (vec4(byte) >> vec4(3u, 4u, 5u, 6u)) & vec4(1u);
    let first_way = along_way((packed.y >> 4u) & 63u);
    let second_way = along_way((packed.y >> 10u) & 63u);
    // The stripes of the two ways, one going over into the other; none on steep ground.
    let flat = smoothstep(0.84, 0.92, up);
    if flat > 0.0 {
        let second = dot(shares, vec4<f32>(seconds)) + 0.1 * n.tussocks.x;
        n.mown = flat * mix(mown(n, first_way), mown(n, second_way), smoothstep(0.35, 0.65, second));
    }
    // A field's look goes by its way too.
    let is_field = (kinds >= vec4(2u)) & (kinds <= vec4(5u));
    let looks = kinds + select(vec4(0u), 16u * seconds, is_field);
    var sum = Land(vec3(0.0), vec2(0.0), 0.0);
    var total = 0.0;
    for (var k = 0u; k < 4u; k++) {
        let look = looks[k];
        // Each look once.
        let same = looks == vec4(look);
        let share = dot(shares, select(vec4(0.0), vec4(1.0), same));
        let before = (k > 0u && same.x) || (k > 1u && same.y) || (k > 2u && same.z);
        if before || share <= 0.0 {
            continue;
        }
        let turn = 2.4 * f32(look);
        let crooked = 1.0 + 0.6 * (cos(turn) * n.tussocks.x + sin(turn) * n.patches.x);
        let w = pow(share * crooked, 5.0);
        if w > 0.004 || share > 0.99 {
            let land = use_look(look & 15u, select(first_way, second_way, look > 15u), n);
            sum.color += w * land.color;
            sum.slope += w * land.slope;
            sum.soaks += w * land.soaks;
            total += w;
        }
    }
    if total <= 0.0 {
        sum.color = land_base(kinds.x);
        total = 1.0;
    }
    var out = Land(sum.color / total, sum.slope / total, sum.soaks / total);
    // The aerial photo's tint, as `mesh::tinted`.
    let green = (tint.y - 0.5) / GREEN_TIMES * dot(out.color, vec3(0.5));
    out.color = max(out.color * exp2(tint.x - 0.5) + vec3(-green, green, 0.0), vec3(0.0));
    if kinds.x < 8u || kinds.x == 11u || kinds.x == 13u {
        let earth = EARTH * (1.0 + 0.16 * n.tussocks.x + 0.12 * n.patches.x + 0.2 * n.grain.x);
        // The verge: mown beside the road, worn at its edge.
        let away = VERGE * (1.0 - max(2.0 * tint.z - 1.0, 0.0));
        let mow = 1.0 - smoothstep(1.7, 2.1, away + 0.35 * n.tussocks.x);
        out.color *= mix(vec3(1.0), vec3(1.20, 1.10, 0.95), mow);
        let worn = 1.0 - smoothstep(0.15, 0.75, away + 0.3 * n.tussocks.x + 0.25 * n.grain.x);
        out.color = mix(out.color, 0.85 * earth, 0.85 * worn);
        // Bare earth where it's steep, but not on a water's banks.
        if (byte >> 7u) == 0u {
            let steep = up + 0.035 * n.tussocks.x + 0.02 * n.patches.x;
            let bare = 1.0 - smoothstep(0.82, 0.88, steep);
            out.color = mix(out.color, earth, bare);
            out.soaks = mix(out.soaks, 0.4, bare);
        }
    }
    // A water's bed under it.
    let bed = max(1.0 - 2.0 * tint.z, 0.0);
    out.color = mix(out.color, BED, bed);
    out.slope *= 1.0 - bed;
    let m = 0.5 * n.large.x + 0.5 * n.patches.x;
    lawn_tone = mix(vec3(1.0), vec3(1.25, 1.06, 0.95), 0.7 * smoothstep(0.0, 0.6, m))
        * mix(vec3(1.0), vec3(0.74, 0.87, 0.78), 0.7 * smoothstep(0.0, 0.6, -m))
        * (1.0 + 0.13 * n.mown);
    return out;
}

// The relief's slope as the sun lights it: however low it stands, a furrow's far side keeps a
// good part of the light the flat land has (a slope past the sun's own would be black, and
// the noise in it would show as blotches).
fn lit(slope: vec2<f32>, normal: vec3<f32>) -> vec2<f32> {
    if lights.n_directional_lights == 0u {
        return slope;
    }
    let sun = lights.directional_lights[0].direction_to_light;
    let least = max(dot(normal, sun), 0.03);
    let r = dot(slope, sun.xz) / (0.6 * least);
    return slope / sqrt(sqrt(1.0 + r * r * r * r));
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    let p = in.world_position.xyz;
    // How much ground a pixel covers (m), worked out here in uniform control flow.
    let foot = max(length(dpdx(p)), length(dpdy(p)));
    var land = in.color.rgb;
    var code = u32(round(in.color.a * 255.0));
    // How much the wet darkens it, how much of the sky it shows then.
    var soaks = 0.15;
    var shines = 0.0;
    // The land's relief, how much of it there is.
    var slope = vec2(0.0);
    var rough = 1.0;
    @if(VERTEX_UVS_A) {
        let px = dpdx(p).xz;
        let py = dpdy(p).xz;
        // (`terrain::detail::PLAIN` is 1.)
        if in.uv.x < 0.99995 {
            let up = normalize(in.world_normal).y;
            let look = land_look(p.xz, in.uv, land, code, up, foot, px, py);
            code &= 7u;
            land = look.color;
            soaks = look.soaks;
            shines = 0.45;
            slope = look.slope;
            // (By the 2 m cell's class; nearer by the layer's.)
            rough = relief_of(code);
        }
    }
    // The 2 m cell's colour: its land use's, or its layer's most common class's.
    var color = land;
    if code > NONE && code < COUNT {
        let cell = vec2<i32>(floor((p.xz - ground.grid.xy) * ground.grid.w / 4.0));
        color = palette(code) + (hash(cell) - 0.5) * 0.025;
    }
    let tag = get_tag(in.instance_index);
    if (tag & 255u) != 0u {
        let fade = 1.0 - smoothstep(ground.more.z, ground.more.w, distance(view.world_position, p));
        let detail = fade * (1.0 - smoothstep(FOOT_FULL, FOOT_GONE, foot));
        if detail > 0.0 {
            color = mix(color, near(p.xz, tag, foot, land), detail);
            @if(VERTEX_UVS_A) {
                rough = mix(rough, relief, detail);
            }
        }
    }
    @if(VERTEX_UVS_A) {
        if in.uv.x < 0.99995 {
            let normal = normalize(in.world_normal);
            let turn = rough * lit(slope, normal);
            pbr_input.N = normalize(normal - vec3(turn.x, 0.0, turn.y));
        }
    }
    // Wet: all of it darker and glossier, paved ground (the 2 m cell's class) more so,
    // with the sky's haze in its sheen.
    let wk = clamp((globals.time - ground.wet.z) / max(ground.wet.w - ground.wet.z, 1e-3), 0.0, 1.0);
    let w = mix(ground.wet.x, ground.wet.y, wk);
    var sheen = 0.0;
    if w > 0.0 {
        let paved = select(0.0, 1.0, code == ASPHALT || code == PAVERS);
        color *= 1.0 - w * mix(soaks, 0.45, paved);
        pbr_input.material.perceptual_roughness = mix(
            pbr_input.material.perceptual_roughness,
            mix(0.6 - 0.22 * shines, 0.45, paved),
            w,
        );
        let to_eye = normalize(view.world_position - p);
        let facing = max(dot(normalize(in.world_normal), to_eye), 0.0);
        sheen = (0.02 + 0.98 * pow(1.0 - facing, 5.0)) * 0.4 * w * max(paved, shines);
    }
    pbr_input.material.base_color = vec4(color, 1.0);
    var out: FragmentOutput;
    out.color = apply_pbr_lighting(pbr_input);
    out.color = vec4(mix(out.color.rgb, ground.sky.rgb, sheen), out.color.a);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
