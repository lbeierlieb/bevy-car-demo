//! The track drawn on the railway's beds (`Road::rail`): sleepers and two rails, laid
//! along each bed's centreline on the ground as drawn (on a bridge its deck), into the
//! scenery's objects mesh by chunk. Where a road for cars covers the bed (a level
//! crossing) the rails lie flush in it and no sleepers show.

use bevy::prelude::*;

use crate::terrain::{FlatMesh, Terrain};

/// The rails' top above the bed (m): what the train runs on.
pub const RAIL_TOP: f32 = 0.14;
/// The rails' middles are this far apart (m; standard gauge and the head's width).
pub const GAUGE: f32 = 1.5;
/// A rail's head is this wide (m).
const RAIL_WIDTH: f32 = 0.07;
/// The sleepers: this far apart, long across the track, wide along it, their top above
/// the bed (m).
const SLEEPER_GAP: f32 = 0.65;
const SLEEPER_LENGTH: f32 = 2.6;
const SLEEPER_WIDTH: f32 = 0.26;
const SLEEPER_TOP: f32 = 0.05;
/// Flush in a road: the rails' top this far above its surface (m; over the ribbons' lift).
const FLUSH: f32 = 0.016;
/// The rails are drawn in pieces about this long (m).
const PIECE: f32 = 2.0;

const RAIL: [f32; 4] = [0.33, 0.30, 0.28, 1.0];
const SLEEPER: [f32; 4] = [0.46, 0.45, 0.43, 1.0];

/// A stretch of track: from a to b on the bed's centreline (with its ground's height).
#[derive(Clone, Copy)]
struct Piece {
    a: Vec3,
    b: Vec3,
    /// Whether each end is in a road for cars.
    flush: [bool; 2],
}

/// The track's pieces by the chunk each piece's middle is in.
pub struct Track {
    by_chunk: Vec<Vec<Piece>>,
    /// The chunks with a piece whose ground isn't here (a streamed map's), each once.
    unsure: Vec<usize>,
}

impl Track {
    pub fn new(terrain: &Terrain) -> Self {
        let mut by_chunk = vec![Vec::new(); terrain.chunk_count()];
        let mut unsure = Vec::new();
        for road in terrain.roads.iter().filter(|r| r.rail()) {
            let total = road.along[road.along.len() - 1];
            let count = (total / PIECE).ceil().max(1.0) as usize;
            let point = |s: f32| {
                let i =
                    (road.along.partition_point(|&a| a <= s)).clamp(1, road.points.len() - 1) - 1;
                let length = (road.along[i + 1] - road.along[i]).max(1e-6);
                let t = ((s - road.along[i]) / length).clamp(0.0, 1.0);
                let p = road.points[i].lerp(road.points[i + 1], t);
                let h = road.heights[i] + (road.heights[i + 1] - road.heights[i]) * t;
                // The surface drawn there: the bed, a bridge's deck, a road over it.
                let ground = terrain.ground(p.x, p.y, h + 0.5).height;
                (p.extend(ground).xzy(), terrain.on_road_for_cars(p))
            };
            let watched = |s: f32| crate::terrain::watch_missing(|| point(s));
            let mut last = watched(0.0);
            for k in 1..=count {
                let next = watched(total * k as f32 / count as f32);
                let middle = (last.0.0 + next.0.0) / 2.0;
                let chunk = terrain.chunk_at(middle.xz());
                if last.1 || next.1 {
                    unsure.push(chunk);
                }
                let (last_, next_) = (last.0, next.0);
                by_chunk[chunk].push(Piece {
                    a: last_.0,
                    b: next_.0,
                    flush: [last_.1, next_.1],
                });
                last = next;
            }
        }
        unsure.sort_unstable();
        unsure.dedup();
        Self { by_chunk, unsure }
    }

    /// The chunks whose track isn't known (a streamed map's, where ground is missing).
    pub fn unsure(&self) -> &[usize] {
        &self.unsure
    }

    /// The track of one chunk.
    pub fn mesh(&self, index: usize, mesh: &mut FlatMesh) {
        for piece in &self.by_chunk[index] {
            draw(mesh, piece);
        }
    }
}

fn draw(mesh: &mut FlatMesh, piece: &Piece) {
    let along = (piece.b - piece.a).xz();
    let length = along.length();
    if length < 1e-3 {
        return;
    }
    let way = along / length;
    let across = Vec3::new(-way.y, 0.0, way.x);
    let top = |flush: bool| if flush { FLUSH } else { RAIL_TOP };
    let (ta, tb) = (top(piece.flush[0]), top(piece.flush[1]));
    // The rails: a head and two sides each, down to the sleepers.
    for side in [-1.0, 1.0] {
        let mid = across * side * GAUGE / 2.0;
        let half = across * RAIL_WIDTH / 2.0;
        let (a, b) = (piece.a + mid, piece.b + mid);
        let (a_top, b_top) = (a + Vec3::Y * ta, b + Vec3::Y * tb);
        let (a_foot, b_foot) = (
            a + Vec3::Y * SLEEPER_TOP.min(ta),
            b + Vec3::Y * SLEEPER_TOP.min(tb),
        );
        let quad = |mesh: &mut FlatMesh, p: [Vec3; 4], out: Vec3| {
            mesh.facing([p[0], p[1], p[2]], RAIL, out);
            mesh.facing([p[0], p[2], p[3]], RAIL, out);
        };
        quad(
            mesh,
            [a_top - half, b_top - half, b_top + half, a_top + half],
            Vec3::Y,
        );
        for s in [-1.0, 1.0] {
            let h = half * s;
            quad(
                mesh,
                [a_foot + h, b_foot + h, b_top + h, a_top + h],
                across * s,
            );
        }
    }
    // The sleepers: their top and long sides, none in a road.
    if piece.flush[0] || piece.flush[1] {
        return;
    }
    let count = (length / SLEEPER_GAP).round().max(1.0) as usize;
    let half_across = across * SLEEPER_LENGTH / 2.0;
    let half_along = way.extend(0.0).xzy() * SLEEPER_WIDTH / 2.0;
    for k in 0..count {
        let c = piece.a.lerp(piece.b, (k as f32 + 0.5) / count as f32);
        let (top, foot) = (c + Vec3::Y * SLEEPER_TOP, c - Vec3::Y * 0.05);
        let corners = [
            top - half_across - half_along,
            top + half_across - half_along,
            top + half_across + half_along,
            top - half_across + half_along,
        ];
        mesh.facing([corners[0], corners[1], corners[2]], SLEEPER, Vec3::Y);
        mesh.facing([corners[0], corners[2], corners[3]], SLEEPER, Vec3::Y);
        for s in [-1.0, 1.0] {
            let e = half_along * s;
            let drop = top - foot;
            let p = [
                top - half_across + e,
                top + half_across + e,
                top + half_across + e - drop,
                top - half_across + e - drop,
            ];
            mesh.facing([p[0], p[1], p[2]], SLEEPER, e);
            mesh.facing([p[0], p[2], p[3]], SLEEPER, e);
        }
    }
}
