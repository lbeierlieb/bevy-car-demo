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

import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
    mesh_functions::get_tag,
    mesh_view_bindings::{view, globals},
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
            return base * (1.0 + 0.07 * blades + 0.08 * noise(local, origin, 1.25));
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
            if dot(along, along) == 0.0 {
                return mine;
            }
            let to = q - floor(q) - start;
            let off = (along.x * to.y - along.y * to.x) / length(along) / ground.grid.w;
            let beyond = class_color((cell >> 4u) & 7u, local, origin, foot, land);
            let soft = max(EDGE, 0.7 * foot);
            return mix(beyond, mine, smoothstep(-soft, soft, off));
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
    for (var c = 0u; c < COUNT; c++) {
        if weights[c] > 0.0 {
            color += weights[c] * class_color(c, local, origin, foot, land);
        }
    }
    return color;
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    let p = in.world_position.xyz;
    // How much ground a pixel covers (m), worked out here in uniform control flow.
    let foot = max(length(dpdx(p)), length(dpdy(p)));
    let land = in.color.rgb;
    // The 2 m cell's colour: its land use's, or its layer's most common class's.
    var color = land;
    let code = u32(round(in.color.a * 255.0));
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
        }
    }
    // Wet: all of it darker and glossier, paved ground (the 2 m cell's class) more so,
    // with the sky's haze in its sheen.
    let wk = clamp((globals.time - ground.wet.z) / max(ground.wet.w - ground.wet.z, 1e-3), 0.0, 1.0);
    let w = mix(ground.wet.x, ground.wet.y, wk);
    var sheen = 0.0;
    if w > 0.0 {
        let paved = select(0.0, 1.0, code == ASPHALT || code == PAVERS);
        color *= 1.0 - w * (0.15 + 0.3 * paved);
        pbr_input.material.perceptual_roughness = mix(
            pbr_input.material.perceptual_roughness,
            mix(0.6, 0.45, paved),
            w,
        );
        let to_eye = normalize(view.world_position - p);
        let facing = max(dot(normalize(in.world_normal), to_eye), 0.0);
        sheen = (0.02 + 0.98 * pow(1.0 - facing, 5.0)) * 0.4 * w * paved;
    }
    pbr_input.material.base_color = vec4(color, 1.0);
    var out: FragmentOutput;
    out.color = apply_pbr_lighting(pbr_input);
    out.color = vec4(mix(out.color.rgb, ground.sky.rgb, sheen), out.color.a);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
