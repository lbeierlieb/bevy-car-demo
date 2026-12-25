//! The houses' walls and roofs (`buildings::surface::HouseLook`): the standard material's
//! lighting on the vertex colour, with a surface drawn by calculation: a base strip, a hint
//! of plaster, darker at the foot and under the eaves; roofs in rows of tiles, boards,
//! bricks. The vertex colour's alpha says what it is (`surface::Skin`), the two UVs where
//! on the wall or roof the point is (`surface::place_wall`, `place_roof`; m over `REACH`).
//!
//! No flicker: every line is its share of the pixel, worked out from the pixel's size on
//! the surface (`lines`), so far off it's the pattern's mean, the same colour the simple
//! houses have there; what's only a tone (each tile's, the plaster's grain) fades out
//! before it's finer than a pixel (`shown`).

import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
};

// As `surface::Skin`.
const PAINTED: u32 = 1u;
const RENDERED: u32 = 2u;
const STONE: u32 = 3u;
const BOARDS: u32 = 4u;
const BRICK: u32 = 5u;
const PANTILES: u32 = 6u;
const PLAIN_TILES: u32 = 7u;
const SHEET: u32 = 8u;
const FLAT: u32 = 9u;
const ASHLAR: u32 = 10u;
const SIDING: u32 = 11u;
const SMOOTH: u32 = 12u;

// As `surface::REACH` (m).
const REACH: f32 = 128.0;

// How high the base strip is over the ground at most (m), where the floor is high over it.
const STRIP: f32 = 1.0;
// And a new house's.
const LOW_STRIP: f32 = 0.3;

// How dark the wall is at its foot and under the eaves, and how far that reaches (m).
const FOOT: vec2<f32> = vec2(0.32, 0.7);
const EAVES: vec2<f32> = vec2(0.30, 0.6);

// A hash of a lattice point to [0, 1).
fn hash(q: vec2<i32>) -> f32 {
    var h = (bitcast<u32>(q.x) * 0x8da6b343u) ^ (bitcast<u32>(q.y) * 0xd8163841u);
    h = (h ^ (h >> 15u)) * 0x2c1b3c6du;
    h = (h ^ (h >> 12u)) * 0x297a2d39u;
    h = h ^ (h >> 15u);
    return f32(h >> 8u) / 16777216.0;
}

// Smooth value noise in [-1, 1], a lattice point a unit.
fn noise(x: vec2<f32>) -> f32 {
    let i = vec2<i32>(floor(x));
    let t = fract(x);
    let s = t * t * (3.0 - 2.0 * t);
    let a = mix(hash(i), hash(i + vec2(1, 0)), s.x);
    let b = mix(hash(i + vec2(0, 1)), hash(i + vec2(1, 1)), s.x);
    return mix(a, b, s.y) * 2.0 - 1.0;
}

// How much of a tone shows whose pieces a pixel covers `foot` of (1: a whole one).
fn shown(foot: f32) -> f32 {
    return 1.0 - smoothstep(0.25, 0.7, foot);
}

// The share of the pixel (`foot` wide) at `x` covered by lines `w` wide, one at the start
// of each whole number: exact, so never finer than the pixel; its mean `w`.
fn lines(x: f32, w: f32, foot: f32) -> f32 {
    let f = max(foot, 1e-4);
    let a = x - 0.5 * f;
    let b = x + 0.5 * f;
    let c = (floor(b) - floor(a)) * w + min(fract(b), w) - min(fract(a), w);
    return mix(c / f, w, smoothstep(0.5, 1.0, foot));
}

// Stones (or bricks, planks) of `size` m in a running bond at `p` (m): their joints
// (`joint` m wide) and each one's tone; 1 in the mean.
fn stones(p: vec2<f32>, foot: vec2<f32>, size: vec2<f32>, joint: f32, dark: f32, tone: f32) -> f32 {
    let q = p / size;
    let f = foot / size;
    let row = floor(q.y);
    let x = q.x + 0.5 * f32(i32(row) & 1);
    let w = joint / size;
    let gap = max(lines(x, w.x, f.x), lines(q.y, w.y, f.y));
    let each = hash(vec2(i32(floor(x)), i32(row))) - 0.5;
    return 1.0 - dark * (gap - max(w.x, w.y)) + tone * each * shown(max(f.x, f.y));
}

// A roof's tiles at `p` (m along the eave, m up from it), `below` its top (m).
fn tiles(p: vec2<f32>, foot: vec2<f32>, below: f32, skin: u32) -> f32 {
    let plain = skin == PLAIN_TILES;
    let size = select(vec2(0.30, 0.34), vec2(0.18, 0.16), plain);
    let q = p / size;
    let f = foot / size;
    let row = floor(q.y);
    // Plain tiles lie in a bond, pantiles one over the other.
    let x = q.x + select(0.0, 0.5 * f32(i32(row) & 1), plain);
    let each = hash(vec2(i32(floor(x)), i32(row))) - 0.5;
    // Each row's lower edge stands over the row below: its shadow there (at the top of
    // the row's visible part, so just under the next row's edge).
    let lip = lines(-q.y, 0.2, f.y) - 0.2;
    // Between two tiles of a row: a pantile's wave, a plain tile's joint.
    let wave = -cos(6.2831853 * x) * shown(f.x) * 0.11;
    let joint = -0.35 * (lines(x, 0.08, f.x) - 0.08);
    let across = select(wave, joint, plain);
    let tone = each * 0.17 * shown(max(f.x, f.y));
    // The ridge's own tiles, over the last row.
    let e = max(foot.y, 0.01);
    let ridge = smoothstep(0.16 - e, 0.16 + e, below) * (1.0 - smoothstep(0.22, 0.22 + e, below));
    let old = 0.06 * noise(p * vec2(0.7, 0.35)) * shown(0.7 * max(foot.x, foot.y));
    return 1.0 - 0.42 * lip + across + tone + old - 0.25 * ridge;
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    let a = in.uv * REACH;
    let b = in.uv_b * REACH;
    // Along a wall: the map's place along its plane (whole metres off do no harm).
    let n = in.world_normal;
    let along = dot(in.world_position.xz, normalize(vec2(-n.z, n.x) + vec2(1e-6, 0.0)));
    // The pixel's size on the surface (m), here in uniform control flow: on a roof along
    // and up it, on a wall along it and up.
    let wa = fwidth(a);
    let wall_foot = vec2(fwidth(along), wa.x);
    var color = in.color.rgb;
    let skin = u32(round(in.color.a * 255.0));
    if (skin >= PAINTED && skin <= BRICK) || skin == ASHLAR || skin == SIDING
        || skin == SMOOTH {
        let p = vec2(along, a.x);
        let foot = max(wall_foot.x, wall_foot.y);
        var k = 1.0;
        if skin == BOARDS {
            // Upright planks, each a little lighter or darker.
            let x = along / 0.2;
            let f = wall_foot.x / 0.2;
            k = 1.0 - 0.55 * (lines(x, 0.09, f) - 0.09)
                + 0.26 * (hash(vec2(i32(floor(x)), 7)) - 0.5) * shown(f);
        } else if skin == BRICK {
            k = stones(p, wall_foot, vec2(0.25, 0.08), 0.012, 0.35, 0.22);
        } else if skin == ASHLAR {
            k = stones(p, wall_foot, vec2(0.62, 0.3), 0.02, 0.4, 0.26);
        } else if skin == SIDING {
            // Ribs of sheet metal.
            k = 1.0 - 0.3 * (lines(along / 0.25, 0.22, wall_foot.x / 0.25) - 0.22);
        } else if skin == SMOOTH {
            k = 1.0 + 0.02 * noise(p * 0.8) * shown(0.8 * foot);
        } else {
            k = 1.0 + 0.035 * noise(p * 0.8) * shown(0.8 * foot)
                + 0.05 * noise(p * 28.0) * shown(28.0 * foot);
        }
        color *= k;
        // The base strip: darker than its wall and greyer, plain render or sandstone.
        let e = max(wall_foot.y, 0.004);
        let over = max(a.x, a.y - select(STRIP, LOW_STRIP, skin == SMOOTH));
        let base = 1.0 - smoothstep(-0.5 * e, 0.5 * e, over);
        if base > 0.0 && skin != BRICK && skin != ASHLAR {
            let grey = dot(in.color.rgb, vec3(0.3, 0.55, 0.15));
            var strip = mix(in.color.rgb, vec3(grey), 0.35) * 0.55;
            if skin == RENDERED || skin == SIDING {
                strip = vec3(0.30, 0.29, 0.275);
            }
            if skin == STONE || skin == BOARDS {
                strip = vec3(0.42, 0.33, 0.235)
                    * stones(p, wall_foot, vec2(0.62, 0.3), 0.02, 0.4, 0.26);
            }
            if skin == SMOOTH {
                strip = vec3(0.16, 0.162, 0.165);
            }
            // Its edge catches the light a little.
            strip *= 1.0 + 0.25 * smoothstep(-0.05, -0.02, over) * shown(8.0 * wall_foot.y);
            color = mix(color, strip, base);
        }
        let low = 1.0 - smoothstep(0.0, FOOT.y, a.y);
        let high = 1.0 - smoothstep(0.0, EAVES.y, max(min(b.x, b.y), 0.0));
        color *= (1.0 - FOOT.x * low * low) * (1.0 - EAVES.x * high);
    } else if skin == PANTILES || skin == PLAIN_TILES {
        color *= tiles(a, wa, b.x, skin);
    } else if skin == SHEET {
        // Standing seams up the slope.
        color *= 1.0 - 0.3 * (lines(a.x / 0.5, 0.08, wa.x / 0.5) - 0.08);
        color *= 1.0 + 0.05 * noise(a * 0.5) * shown(0.5 * max(wa.x, wa.y));
    } else if skin == FLAT {
        color *= 1.0 + (0.08 * noise(a * 0.6) + 0.03) * shown(0.6 * max(wa.x, wa.y));
    }
    pbr_input.material.base_color = vec4(color, 1.0);
    var out: FragmentOutput;
    out.color = apply_pbr_lighting(pbr_input);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
