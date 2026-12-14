//! Power lines' supports (the bake's `power.rs` places them): steel lattice towers of
//! high-voltage lines (Donau, one-level and barrel designs), minor lines' poles of wood,
//! concrete or steel (a crossarm or a triangle head; strong ones at angles and ends, a
//! wooden one an A-frame) and a line's portal (a substation's gantry). Each stands across
//! its line: its axis along its crossarms. Where it holds its wires is
//! `format::power::head`, which the bake reads too for the clearance; the wires are
//! `wires.rs`'.
//!
//! A support on the map is a thing as any (drawn in its chunk, solid by its box; a tower
//! from `tall::FAR` up also as a far copy); one beyond the map's chunks is only in
//! `Terrain::power` (drawn by `tall::TallPlugin` as a far copy seen near too, not solid).

use bevy::prelude::*;

use super::wayside::Frame;
use super::{Thing, beam, ring};
use crate::terrain::FlatMesh;
use crate::terrain::Terrain;
use crate::terrain::format::{power, thing};

/// A support of a line: its thing (on the map, the same as in `Terrain::things`), the
/// ground under it (m, as the map's heights: used beyond the map's chunks, where there is
/// none, and on a streamed map for every one) and whether it's on the map (solid, drawn
/// with its chunk).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Support {
    pub thing: Thing,
    pub ground: f32,
    pub placed: bool,
}

/// A span between two supports (their places in `Lines::supports`): its conductors and
/// whether it's high voltage (earth wires over them).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Span {
    pub a: usize,
    pub b: usize,
    pub wires: u8,
    pub hv: bool,
}

/// The map's power lines.
#[derive(Default, Debug)]
pub struct Lines {
    pub supports: Vec<Support>,
    pub spans: Vec<Span>,
}

/// Whether a kind is a line's own support (a portal is a `GANTRY`, drawn as the yards').
pub fn is_power(kind: u8) -> bool {
    matches!(kind, thing::PYLON | thing::POLE | thing::POLE_FRAME)
}

/// The ground under a support: the map's where it's on it (on a streamed map the
/// layer's, the whole map's ground there: the wires are drawn anywhere).
pub fn ground(terrain: &Terrain, s: &Support) -> f32 {
    if s.placed && !terrain.is_streamed() {
        terrain.sample(s.thing.at.x, s.thing.at.y).0
    } else {
        s.ground
    }
}

/// A support's frame on its ground.
pub(super) fn frame(terrain: &Terrain, s: &Support) -> Frame {
    let axis = Vec2::from_angle(s.thing.angle);
    let at = s.thing.at;
    Frame {
        base: Vec3::new(at.x, ground(terrain, s), at.y),
        axis,
        side: axis.perp(),
    }
}

/// What a support holds its wires by.
pub fn head(t: &Thing) -> Option<power::Head> {
    power::head(t.kind, t.variant, f64::from(t.height))
}

const STEEL: [f32; 4] = [0.50, 0.54, 0.52, 1.0];
const WOOD: [f32; 4] = [0.34, 0.25, 0.17, 1.0];
const CONCRETE: [f32; 4] = [0.66, 0.66, 0.63, 1.0];
const POLE_STEEL: [f32; 4] = [0.56, 0.58, 0.58, 1.0];
const FOOTING: [f32; 4] = [0.62, 0.62, 0.60, 1.0];
const ARM: [f32; 4] = [0.45, 0.47, 0.47, 1.0];
/// Porcelain and composite insulators, the towers' glass ones.
const PORCELAIN: [f32; 4] = [0.84, 0.83, 0.78, 1.0];
const GLASS: [f32; 4] = [0.42, 0.55, 0.50, 1.0];
const SIGN: [f32; 4] = [0.92, 0.80, 0.15, 1.0];

/// A tower's half width at `y` (m): wide at its feet, narrowing to its waist under the
/// lowest arm, then slowly to the top.
fn tower_half(t: &Thing, y: f32) -> f32 {
    let arms = power::arms(t.variant, f64::from(t.height));
    let waist = arms[0].0 as f32 - 1.5;
    let (foot, neck, top) = (2.5, 0.9, 0.55);
    if y < waist {
        foot + (neck - foot) * (y / waist).clamp(0.0, 1.0).powf(0.8)
    } else {
        neck + (top - neck) * ((y - waist) / (t.height - waist).max(1.0)).clamp(0.0, 1.0)
    }
}

/// Draws a support (`f` its frame).
pub(super) fn draw(f: &Frame, t: &Thing, mesh: &mut FlatMesh, detailed: bool) {
    match t.kind {
        thing::PYLON => tower(f, t, mesh, detailed),
        thing::POLE | thing::POLE_FRAME => pole(f, t, mesh, detailed),
        _ => {}
    }
}

/// A lattice tower: four legs on footings narrowing up, braced in panels; its crossarms,
/// insulators and the earth wires' peaks.
fn tower(f: &Frame, t: &Thing, mesh: &mut FlatMesh, detailed: bool) {
    let h = t.height;
    let arms: Vec<(f32, f32)> = (power::arms(t.variant, f64::from(h)).iter())
        .map(|&(y, r)| (y as f32, r as f32))
        .collect();
    let design = t.variant % 3;
    let anchor = (t.variant / 3) % 2 == 1;
    // The shaft's top: above the top arm (Donau, barrel: a peak on it) or just over the
    // one arm (one level: the peaks stand on the arm).
    let top_arm = arms.last().unwrap().0;
    let shaft = if design == 1 {
        top_arm + 1.0
    } else {
        top_arm + 0.8
    };
    let c = [(1.0, 1.0), (1.0, -1.0), (-1.0, -1.0), (-1.0, 1.0)];
    let corner = |k: usize, y: f32| {
        let s = tower_half(t, y);
        f.at(c[k % 4].0 * s, c[k % 4].1 * s, y)
    };
    let leg = if anchor { 0.11 } else { 0.09 };
    for k in 0..4 {
        beam(mesh, corner(k, -0.3), corner(k, shaft), leg, STEEL);
        let p = corner(k, 0.0);
        super::cuboid(mesh, p, f.axis, Vec2::splat(0.45), -0.3, 0.35, FOOTING);
    }
    // Panels about as tall as the shaft is wide: zigzags, crossed on the detailed level,
    // with struts.
    let mut y = 0.0;
    let mut n = 0;
    while y < shaft - 0.3 {
        let next = (y + (2.0 * tower_half(t, y)).max(1.4)).min(shaft);
        for k in 0..4 {
            let (a0, b0, a1, b1) = (
                corner(k, y),
                corner(k + 1, y),
                corner(k, next),
                corner(k + 1, next),
            );
            if n % 2 == 0 {
                beam(mesh, a0, b1, 0.04, STEEL);
            } else {
                beam(mesh, b0, a1, 0.04, STEEL);
            }
            if detailed {
                if n % 2 == 0 {
                    beam(mesh, b0, a1, 0.035, STEEL);
                } else {
                    beam(mesh, a0, b1, 0.035, STEEL);
                }
                beam(mesh, a1, b1, 0.03, STEEL);
            }
        }
        y = next;
        n += 1;
    }
    // The crossarms: a top chord and two bottom ones from the shaft to the tip each way.
    for &(y, r) in &arms {
        let s = tower_half(t, y);
        let depth = 1.2_f32.min(r * 0.3);
        for side in [-1.0f32, 1.0] {
            let tip = f.at(side * r, 0.0, y);
            for w in [-1.0f32, 1.0] {
                beam(mesh, f.at(side * s, w * s, y), tip, 0.05, STEEL);
                beam(mesh, f.at(side * s, w * s, y - depth), tip, 0.05, STEEL);
            }
            if detailed {
                // The arm's web: verticals and diagonals along it.
                let steps = (r / 1.5).ceil().max(2.0) as usize;
                for i in 1..steps {
                    let l = s + (r - s) * i as f32 / steps as f32;
                    let d = depth * (1.0 - i as f32 / steps as f32);
                    let half = s * (1.0 - i as f32 / steps as f32);
                    beam(
                        mesh,
                        f.at(side * l, 0.0, y),
                        f.at(side * l, half, y - d),
                        0.025,
                        STEEL,
                    );
                    beam(
                        mesh,
                        f.at(side * l, 0.0, y),
                        f.at(side * l, -half, y - d),
                        0.025,
                        STEEL,
                    );
                }
            }
        }
    }
    // The peaks for the earth wires.
    let head = head(t).unwrap();
    let ts = tower_half(t, shaft);
    for &(across, up) in &head.earth {
        let (l, up) = (across as f32, up as f32);
        if l == 0.0 {
            for k in 0..4 {
                beam(mesh, corner(k, shaft), f.at(0.0, 0.0, up), 0.05, STEEL);
            }
        } else {
            let foot = top_arm;
            for (dl, dw) in [(-0.9, 0.0), (0.9, 0.0)] {
                for w in [-ts, ts] {
                    beam(
                        mesh,
                        f.at(l + dl, w * 0.6 + dw, foot),
                        f.at(l, 0.0, up),
                        0.045,
                        STEEL,
                    );
                }
            }
        }
    }
    // The insulators: hanging strings, or an anchor's strings along the line both ways.
    let insulator = if t.variant >= 6 { GLASS } else { PORCELAIN };
    for &(across, up) in head.all() {
        let (l, up) = (across as f32, up as f32);
        let arm = arms
            .iter()
            .min_by(|a, b| (a.0 - up).abs().total_cmp(&(b.0 - up).abs()))
            .unwrap()
            .0;
        if anchor {
            for w in [-1.0, 1.0] {
                beam(
                    mesh,
                    f.at(l, 0.0, arm - 0.15),
                    f.at(l, w * 2.0, up),
                    0.08,
                    insulator,
                );
            }
            if detailed {
                // The jumper under the arm.
                beam(mesh, f.at(l, -2.0, up), f.at(l, 0.0, up - 1.0), 0.02, STEEL);
                beam(mesh, f.at(l, 0.0, up - 1.0), f.at(l, 2.0, up), 0.02, STEEL);
            }
        } else {
            beam(
                mesh,
                f.at(l, 0.0, arm - 0.05),
                f.at(l, 0.0, up),
                0.09,
                insulator,
            );
        }
    }
    if detailed {
        // The danger sign and the number plate on a leg.
        f.plate(mesh, 0.0, tower_half(t, 3.0) + 0.05, 3.0, 0.25, 0.2, SIGN);
        f.plate(
            mesh,
            0.0,
            -tower_half(t, 3.0) - 0.05,
            3.0,
            0.2,
            0.12,
            CONCRETE,
        );
    }
}

/// A pole (or an A-frame), its crossarm and insulators.
fn pole(f: &Frame, t: &Thing, mesh: &mut FlatMesh, detailed: bool) {
    let h = t.height;
    let (material, head_kind, strong, frame) = if t.kind == thing::POLE_FRAME {
        (0, t.variant % 2, true, Some(t.variant / 2 == 1))
    } else {
        (t.variant % 3, (t.variant / 3) % 2, t.variant >= 6, None)
    };
    let (color, r0, r1, sides) = match material {
        0 => (WOOD, 0.14, 0.11, 7),
        1 => (CONCRETE, 0.19, 0.12, 8),
        _ => (POLE_STEEL, 0.20, 0.10, 8),
    };
    let thick = if strong && frame.is_none() { 1.35 } else { 1.0 };
    let o = f.at(0.0, 0.0, 0.0);
    match frame {
        None => {
            taper(mesh, o, r0 * thick, r1 * thick, -0.2, h, sides, color);
        }
        Some(end) => {
            // Two legs leaning together: along the axis at an angle, along the line at an
            // end; a bolt across near the foot.
            let spread = 0.75;
            let foot = |s: f32| {
                if end {
                    f.at(0.0, s * spread, -0.2)
                } else {
                    f.at(s * spread, 0.0, -0.2)
                }
            };
            let top = |s: f32| {
                if end {
                    f.at(0.0, s * 0.08, h)
                } else {
                    f.at(s * 0.08, 0.0, h)
                }
            };
            for s in [-1.0, 1.0] {
                beam(mesh, foot(s), top(s), 0.12, color);
            }
            let bolt = |s: f32| foot(s).lerp(top(s), 0.3);
            beam(mesh, bolt(-1.0), bolt(1.0), 0.06, color);
        }
    }
    // The crossarm and its braces.
    let arm = h - power::pole_arm(head_kind) as f32;
    let reach = 1.25;
    f.cuboid(mesh, 0.0, 0.0, reach, 0.05, arm - 0.1, arm, ARM);
    for s in [-1.0, 1.0] {
        beam(
            mesh,
            f.at(0.0, 0.0, arm - 0.7),
            f.at(s * 0.7, 0.0, arm - 0.1),
            0.025,
            ARM,
        );
    }
    let head = head(t).unwrap();
    for &(across, up) in head.all() {
        let (l, up) = (across as f32, up as f32);
        if up > h {
            // A triangle's top: a pin on the pole's top.
            beam(
                mesh,
                f.at(0.0, 0.0, h - 0.1),
                f.at(0.0, 0.0, up - 0.12),
                0.03,
                ARM,
            );
        }
        if strong {
            for w in [-1.0, 1.0] {
                beam(
                    mesh,
                    f.at(l, 0.0, up),
                    f.at(l, w * 0.55, up),
                    0.045,
                    PORCELAIN,
                );
            }
        } else if detailed {
            ring(mesh, f.at(l, 0.0, 0.0), 0.065, up - 0.22, up, 6, PORCELAIN);
        } else {
            beam(
                mesh,
                f.at(l, 0.0, up - 0.22),
                f.at(l, 0.0, up),
                0.06,
                PORCELAIN,
            );
        }
    }
    if detailed {
        // The danger sign.
        f.plate(mesh, 0.0, r0 + 0.02, 2.6, 0.12, 0.1, SIGN);
    }
}

/// A tube narrowing from `r0` to `r1` round `base`, from `y0` to `y1` above it.
#[allow(clippy::too_many_arguments)]
fn taper(
    mesh: &mut FlatMesh,
    base: Vec3,
    r0: f32,
    r1: f32,
    y0: f32,
    y1: f32,
    sides: usize,
    color: [f32; 4],
) {
    let at = |k: usize, r: f32, y: f32| {
        let a = Vec2::from_angle(k as f32 * std::f32::consts::TAU / sides as f32) * r;
        base + Vec3::new(a.x, y, a.y)
    };
    for k in 0..sides {
        let out = (at(k, r0, 0.0) + at(k + 1, r0, 0.0)) / 2.0 - base;
        mesh.facing(
            [at(k, r0, y0), at(k + 1, r0, y0), at(k, r1, y1)],
            color,
            out,
        );
        mesh.facing(
            [at(k + 1, r0, y0), at(k + 1, r1, y1), at(k, r1, y1)],
            color,
            out,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::things::wires::wires;

    /// Gerach's lines: their supports and spans counted, the supports on the map among the
    /// things (solid, as every thing) and off the roads, each beyond the chunks one span
    /// or more from the map; and every wire's lowest point keeping its clearance over the
    /// map's ground (high voltage `HV_CLEARANCE`, minor lines `MINOR_CLEARANCE`).
    #[test]
    fn gerachs_lines_stand_clear_and_their_wires_high_enough() {
        const HV_CLEARANCE: f32 = 8.0;
        const MINOR_CLEARANCE: f32 = 5.0;
        let terrain = Terrain::baked();
        let lines = &terrain.power;
        let count = |kind: u8, placed: bool| {
            (lines.supports.iter())
                .filter(|s| s.thing.kind == kind && s.placed == placed)
                .count()
        };
        let hv = lines.spans.iter().filter(|s| s.hv).count();
        println!(
            "{} supports: towers {} on the map, {} beyond; poles {} and {}, A-frames {} and \
             {}, portals {}; {} spans, {hv} high voltage",
            lines.supports.len(),
            count(thing::PYLON, true),
            count(thing::PYLON, false),
            count(thing::POLE, true),
            count(thing::POLE, false),
            count(thing::POLE_FRAME, true),
            count(thing::POLE_FRAME, false),
            count(thing::GANTRY, true) + count(thing::GANTRY, false),
            lines.spans.len()
        );
        assert!(count(thing::PYLON, true) >= 40, "too few towers");
        assert!(count(thing::POLE, true) + count(thing::POLE_FRAME, true) >= 200);
        assert!(lines.spans.len() >= 300 && hv >= 50);
        for s in &lines.supports {
            if s.placed {
                assert!(terrain.has(s.thing.at.x, s.thing.at.y), "{s:?}");
                assert!(terrain.things.contains(&s.thing), "{s:?} not a thing");
                assert!(
                    terrain.road_clearance(s.thing.at, 1.0) > 0.5,
                    "{s:?} on a road"
                );
            }
        }
        // Every span's wires over the map's ground.
        let mut worst = (f32::INFINITY, 0);
        let mut low = Vec::new();
        for (i, span) in lines.spans.iter().enumerate() {
            let least = if span.hv {
                HV_CLEARANCE
            } else {
                MINOR_CLEARANCE
            };
            let ws = wires(&terrain, span);
            assert!(
                ws.len() >= usize::from(span.wires.min(3)),
                "{span:?}: {ws:?}"
            );
            for w in ws {
                let pieces = (w.a.xz().distance(w.b.xz()) / 2.0).ceil() as usize;
                for k in 0..=pieces {
                    let p = w.at(k as f32 / pieces as f32);
                    if !terrain.has(p.x, p.z) {
                        continue;
                    }
                    let above = p.y - terrain.sample(p.x, p.z).0;
                    if above - least < worst.0 {
                        worst = (above - least, i);
                    }
                    if above < least {
                        low.push((i, p, above));
                        break;
                    }
                }
            }
        }
        // Where two like spans meet, both hold their wires at the same insulators (a
        // circuit stays on its side of the line).
        // Per support, per span: its conductors, voltage and the points held (cm).
        type Held = (u8, bool, Vec<[i32; 3]>);
        let mut held: Vec<Vec<Held>> = vec![Vec::new(); lines.supports.len()];
        for span in &lines.spans {
            let ws = wires(&terrain, span);
            for (end, i) in [(0, span.a), (1, span.b)] {
                let mut points: Vec<[i32; 3]> = (ws.iter())
                    .map(|w| if end == 0 { w.a } else { w.b })
                    .map(|p| (p * 100.0).round().as_ivec3().to_array())
                    .collect();
                points.sort();
                points.dedup();
                held[i].push((span.wires, span.hv, points));
            }
        }
        for (i, spans) in held.iter().enumerate() {
            if let [a, b] = spans.as_slice()
                && a.0 == b.0
                && a.1 == b.1
            {
                assert_eq!(a.2, b.2, "{:?}", lines.supports[i]);
            }
        }
        let s = &lines.spans[worst.1];
        println!(
            "the least clearance's margin {:.1} m: span {:?} from {} to {}",
            worst.0, s, lines.supports[s.a].thing.at, lines.supports[s.b].thing.at
        );
        assert!(low.is_empty(), "wires too low: {low:?}");
    }
}
