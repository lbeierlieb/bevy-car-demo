//! The racing line of a car whose lock doesn't turn the route's own line (`Path`): where
//! that bends tighter than the car turns, a stretch either side of the bend is solved
//! anew for its lock, on the road if it has the room, else over the ground beside it too
//! (`Path::ground`'s, as the route's own cuts). A driver of such a car swings out before a
//! hairpin and turns in later and wider, where on the route's line it would run off the
//! outside of the bend at full lock.
//!
//! Worked out once per race and car, as it starts (`Path::for_car`): only the stretches
//! at those bends, so it costs little even on a long route, and nothing for a car that
//! turns every bend, or nearly.

use std::sync::Arc;

use bevy::prelude::*;

use super::{
    Going, KEEP_OFF, LINE_MARGIN, Path, VERGE_KEEP_OFF, clear, curvatures, least_curvature, levels,
    normals, road_room,
};
use crate::car::CarSetup;
use crate::maths;
use crate::physics::collision::Obstacles;
use crate::terrain::Terrain;

/// The line bends no tighter than this share of the arc the car's lock turns: the rest is
/// for steering back to it, and for the tires' slip.
const LOCK_SHARE: f32 = 0.85;
/// Bends on the route's line tighter than this share of it are solved anew. (A lock a
/// little short of a bend runs a little wide there, and is quicker so than on a line it
/// turns.)
const TIGHT: f32 = 1.3;
/// So many points either side of such a bend are solved with it.
const REACH: usize = 20;
/// The line is solved in up to this many rounds of so many sweeps: after each, the points
/// still bent too tight count for more in the next.
const ROUNDS: usize = 30;
const SWEEPS: usize = 40;
/// Passes of smoothing the route's line at most, for the line the offsets are measured from.
const SMOOTHING: usize = 400;

/// Where that leaves a bend too tight still, the line keeps only this far from the car's
/// side to what stands there (m), and nothing from the ground's edge: it's slow at such a
/// bend.
const NEARER: f32 = 0.5;

/// What a car needs of its line: the tightest it turns (1/m, its rear axle's arc at full
/// lock), and half its width (m, its box's).
#[derive(Clone, Copy, Debug)]
pub struct Turns {
    pub tightest: f32,
    pub half_width: f32,
}

impl Turns {
    pub fn of(setup: &CarSetup) -> Self {
        Self {
            tightest: maths::tan(setup.max_steer) / (setup.rear_z - setup.front_z),
            half_width: setup.hull.half.x,
        }
    }
}

/// A stretch of a path solved anew: which of its points, where they are now, and the
/// limits either side of them (as `Path` has them).
struct Stretch {
    index: Vec<usize>,
    points: Vec<Vec2>,
    clear: Vec<(f32, f32)>,
    edges: Vec<(f32, f32)>,
    ground: Vec<(f32, f32)>,
}

/// The sharpest of `points`' bends (1/m).
fn sharpest(points: &[Vec2]) -> f32 {
    (curvatures(points, false).iter()).fold(0.0, |most, k| most.max(k.abs()))
}

/// Followed by a car's lock (`Path::lock_leaves`): in steps so long (m), steering for the line
/// so far ahead (m), with this share of its lock, turned by no more than such a share of
/// it a step. This far nearer to what stands there than the line keeps, or this far off the ground it may use (m), it would hit something.
const FOLLOWED: f32 = 0.5;
const AIMS: f32 = 3.0;
const LOCK_LEFT: f32 = 0.95;
const TURNS_WHEEL: f32 = 0.2;
const TOO_NEAR: f32 = 0.6;
const OFF_GROUND: f32 = 1.2;
/// With less room than this beside the line (m) what stands there is looked at itself, in bends
/// from this share of the lock on.
const BY_WALLS: f32 = 1.0;
const BENDS_BY_WALLS: f32 = 0.3;

impl Path {
    /// Where (m along) a car that `turns` so, its middle this far ahead of its rear axle (m),
    /// leaves the room there is following the line from `from` on, at a crawl: its lock doesn't
    /// turn a bend between walls, or its box (`touches`: the rear axle's middle, the way it faces
    /// and the path's point there) hits something. None: it gets round everywhere.
    pub(super) fn lock_leaves(
        &self,
        turns: Turns,
        middle: f32,
        from: f32,
        touches: impl Fn(Vec2, Vec2, usize) -> bool,
    ) -> Option<f32> {
        let index = |s: f32| self.index(((s - self.first) / self.step).round() as isize);
        // (Between walls close by a gentler bend counts too: the car's ends stick out.)
        let by_walls = |s: f32| {
            let clear = self.clear[index(s)];
            clear.0 > -BY_WALLS || clear.1 < BY_WALLS
        };
        let bend_at = |s: f32| self.value(&self.curvature, s).abs() / turns.tightest;
        // (Right behind a bend it may not be straight yet.)
        let sharp = |s: &f32| {
            bend_at(*s) > LOCK_LEFT
                || by_walls(*s) && (0..=2).any(|k| bend_at(s - k as f32 * AIMS) > BENDS_BY_WALLS)
        };
        let count = (self.left(from) / FOLLOWED).max(0.0) as usize;
        let first = (0..count).map(|i| from + i as f32 * FOLLOWED).find(sharp)?;
        let mut s = (first - 2.0 * AIMS).max(from);
        while s > from && bend_at(s) > BENDS_BY_WALLS {
            s = (s - AIMS).max(from);
        }
        let way_at = |s: f32| (self.point(s + 1.0) - self.point(s - 1.0)).normalize_or(Vec2::NEG_Y);
        let mut forward = way_at(s);
        let mut rear = self.point(s) - forward * middle;
        let mut bend = 0.0;
        while self.left(s) > AIMS {
            let to = self.point(s + AIMS) - rear;
            let left = Vec2::new(forward.y, -forward.x);
            let most = turns.tightest * LOCK_LEFT;
            // (The wheel isn't turned at once.)
            let wanted = (2.0 * to.dot(left) / to.length_squared().max(0.25)).clamp(-most, most);
            bend += (wanted - bend).clamp(-TURNS_WHEEL * most, TURNS_WHEEL * most);
            let (sin, cos) = maths::sin_cos(-bend * FOLLOWED);
            forward = Vec2::new(
                forward.x * cos - forward.y * sin,
                forward.x * sin + forward.y * cos,
            );
            rear += forward * FOLLOWED;
            let at = rear + forward * middle;
            let (now, _) = self.nearest(at, s - 2.0, s + 4.0);
            s = now.max(s + FOLLOWED / 10.0);
            let way = way_at(s);
            let off = (at - self.point(s)).dot(Vec2::new(way.y, -way.x));
            if by_walls(s) && touches(rear, forward, index(s)) {
                return Some(s);
            }
            let i = index(s);
            let (clear, ground) = (self.clear[i], self.ground[i]);
            let least = (clear.0.min(0.0) - TOO_NEAR).max(ground.0.min(0.0) - OFF_GROUND);
            let most = (clear.1.max(0.0) + TOO_NEAR).min(ground.1.max(0.0) + OFF_GROUND);
            if off < least || off > most {
                return Some(s);
            }
        }
        None
    }

    /// The line for a car that `turns` so: this one if its lock turns every bend of it
    /// or nearly (`TIGHT`), else one eased at the bends it doesn't.
    /// (`barriers`: the race's, as the line keeps clear of them.)
    pub fn for_car(
        self: &Arc<Self>,
        turns: Turns,
        terrain: &Terrain,
        barriers: &Obstacles,
    ) -> Arc<Self> {
        self.for_car_from(0, turns, terrain, barriers)
    }

    /// `for_car`, its first `held` points staying as they are.
    pub(super) fn for_car_from(
        self: &Arc<Self>,
        held: usize,
        turns: Turns,
        terrain: &Terrain,
        barriers: &Obstacles,
    ) -> Arc<Self> {
        let n = self.points.len();
        let mut near = vec![false; n];
        let mut any = false;
        for (i, k) in self.curvature.iter().enumerate().skip(held) {
            if k.abs() <= TIGHT * turns.tightest {
                continue;
            }
            any = true;
            for j in i as isize - REACH as isize..=(i + REACH) as isize {
                if self.looped || (held as isize..n as isize).contains(&j) {
                    near[j.rem_euclid(n as isize) as usize] = true;
                }
            }
        }
        if !any {
            return self.clone();
        }
        let heights = levels(&self.points, self.looped, terrain, self.level);
        let mut path = Self::clone(self);
        // Stretch by stretch (round a loop, from a point that's none's).
        let start = near.iter().position(|near| !near).unwrap_or(0);
        let mut k = 0;
        while k < n {
            let index: Vec<usize> = (k..n)
                .map(|k| (start + k) % n)
                .take_while(|&i| near[i])
                .collect();
            k += index.len().max(1);
            if index.len() < 2 * super::CURVE_SPAN + 1 {
                continue;
            }
            let stretch = self.eased(index, &heights, turns, (terrain, barriers));
            let going = Going::of(&stretch.points, false, terrain);
            for (j, &i) in stretch.index.iter().enumerate() {
                path.points[i] = stretch.points[j];
                path.clear[i] = stretch.clear[j];
                path.edges[i] = stretch.edges[j];
                path.ground[i] = stretch.ground[j];
                path.going.hold[i] = going.hold[j];
                path.going.drag[i] = going.drag[j];
                path.going.most[i] = going.most[j];
            }
        }
        for i in (0..n).filter(|&i| near[i]) {
            let next = path.index(i as isize + 1);
            path.going.gaps[i] = path.points[i].distance(path.points[next]).max(1e-3);
        }
        path.curvature = curvatures(&path.points, path.looped);
        Arc::new(path)
    }

    /// The points `index` of the path solved anew for a car that `turns` so, on the road
    /// if that makes the bend wide enough for its lock, else on whichever of that and the
    /// ground beside it too bends less.
    fn eased(
        &self,
        index: Vec<usize>,
        heights: &[f32],
        turns: Turns,
        (terrain, barriers): (&Terrain, &Obstacles),
    ) -> Stretch {
        let pick = |values: &[Vec2]| -> Vec<Vec2> { index.iter().map(|&i| values[i]).collect() };
        let line = pick(&self.points);
        let centre = pick(&self.centre);
        let heights: Vec<f32> = index.iter().map(|&i| heights[i]).collect();
        let halves: Vec<(f32, f32)> = (index.iter())
            .map(|&i| (self.widths[i] / 2.0, self.widths[i] / 2.0))
            .collect();
        let ground: Vec<(f32, f32)> = (index.iter())
            .zip(&halves)
            .map(|(&i, half)| (half.0 + self.verges[i].0, half.1 + self.verges[i].1))
            .collect();
        let limit = LOCK_SHARE * turns.tightest;
        // The offsets are measured from the line rounded off until it's wide enough (its own
        // normals cross close by on the inside of the bend).
        let n = line.len();
        let mut reference = line.clone();
        let mut next = line.clone();
        for _ in 0..SMOOTHING {
            if sharpest(&reference) <= limit {
                break;
            }
            for i in 1..n - 1 {
                next[i] = (reference[i - 1] + reference[i] * 2.0 + reference[i + 1]) / 4.0;
            }
            std::mem::swap(&mut reference, &mut next);
        }
        let normals = normals(&reference, false);
        let solve = |sides: &[(f32, f32)], margin: f32, keep_off: f32| {
            let half = turns.half_width + margin;
            let middle: Vec<(f32, f32)> = (sides.iter())
                .map(|(right, left)| ((right - half).max(0.0), (left - half).max(0.0)))
                .collect();
            let mut room = road_room(&reference, &normals, &centre, &middle, false);
            let wide = room.clone();
            // (From the route's own line.)
            let mut offsets: Vec<f32> = (0..n)
                .map(|i| (line[i] - reference[i]).dot(normals[i]))
                .collect();
            let mut walls = vec![(f32::NEG_INFINITY, f32::INFINITY); n];
            clear(
                &mut room,
                &mut walls,
                &wide,
                &offsets,
                (&reference, &normals, &heights),
                terrain,
                (keep_off, barriers),
            );
            for (offset, room) in offsets.iter_mut().zip(&room) {
                *offset = offset.clamp(room.0, room.1.max(room.0));
            }
            // (Its ends stay on the line.)
            (offsets[0], offsets[n - 1]) = (0.0, 0.0);
            let place = |offsets: &[f32]| -> Vec<Vec2> {
                (reference.iter().zip(&normals).zip(offsets))
                    .map(|((p, normal), offset)| p + normal * offset)
                    .collect()
            };
            let mut best = (f32::INFINITY, offsets.clone());
            let mut tight = vec![1.0f32; n];
            for _ in 0..ROUNDS {
                let points = place(&offsets);
                let hold = Going::of(&points, false, terrain).hold;
                let weights: Vec<f32> = (hold.iter().zip(&tight))
                    .map(|(h, tight)| tight / (h * h).max(0.05))
                    .collect();
                least_curvature(
                    &reference,
                    &normals,
                    &room,
                    &weights,
                    false,
                    SWEEPS,
                    &mut offsets,
                );
                let points = place(&offsets);
                let sharp = sharpest(&points);
                if sharp < best.0 {
                    best = (sharp, offsets.clone());
                }
                if sharp <= limit {
                    break;
                }
                for (tight, k) in tight.iter_mut().zip(curvatures(&points, false)) {
                    *tight *= maths::powi(k.abs() / limit, 2).clamp(0.7, 2.0);
                }
            }
            (best.0, best.1, walls)
        };
        // On the road, over the ground beside it, then nearer what stands there.
        let mut solved = solve(&halves, LINE_MARGIN, KEEP_OFF);
        for (margin, keep_off) in [
            (LINE_MARGIN, KEEP_OFF + VERGE_KEEP_OFF),
            (0.0, turns.half_width + NEARER),
        ] {
            if solved.0 <= limit {
                break;
            }
            let wider = solve(&ground, margin, keep_off);
            if wider.0 < solved.0 {
                solved = wider;
            }
        }
        let (_, offsets, walls) = solved;
        let relative = |limits: &[(f32, f32)]| -> Vec<(f32, f32)> {
            (limits.iter().zip(&offsets))
                .map(|(&(least, most), offset)| (least - offset, most - offset))
                .collect()
        };
        Stretch {
            points: (reference.iter().zip(&normals).zip(&offsets))
                .map(|((p, normal), offset)| p + normal * offset)
                .collect(),
            clear: relative(&walls),
            edges: relative(&road_room(&reference, &normals, &centre, &halves, false)),
            ground: relative(&road_room(&reference, &normals, &centre, &ground, false)),
            index,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{gates_missed, ring, user_course, with_barriers, with_obstacles};
    use super::*;
    use crate::events::ai::widest;
    use crate::events::race::barrier_obstacles;

    /// A factory car whose lock is well short of a hairpin of the route's line gets one that
    /// bends no tighter than it turns, stands clear of what's by the road and goes through
    /// every gate; any other drives the route's own. (Prints what easing it took.)
    #[test]
    fn a_cars_line_is_one_its_lock_turns() {
        let terrain = with_obstacles();
        let catalogue = crate::catalogue::builtin();
        let mut eased = 0;
        for name in ["RING", "Grubenholz-Schleife", "Geracher Dorfrunde"] {
            let course = match name {
                "RING" => ring(&terrain),
                name => user_course(&terrain, name, 1),
            };
            let route = Arc::new(Path::new(&course, &terrain, widest(&catalogue)));
            let barriers = barrier_obstacles(&course.barriers, &terrain);
            let among = with_barriers(&terrain, &course);
            for trim in &catalogue.trims {
                let setup = CarSetup::looked_at(&catalogue, &trim.car, &[]).unwrap();
                let turns = Turns::of(&setup);
                let started = std::time::Instant::now();
                let path = route.for_car(turns, &terrain, &barriers);
                let took = started.elapsed().as_secs_f64() * 1e3;
                let sharp = |path: &Path| path.curvature.iter().fold(0.0f32, |m, k| m.max(k.abs()));
                if Arc::ptr_eq(&route, &path) {
                    assert!(
                        sharp(&path) <= TIGHT * turns.tightest,
                        "{name}, {}",
                        trim.name
                    );
                    continue;
                }
                eased += 1;
                println!(
                    "{name}, {}: {:.3} of {:.3} 1/m, was {:.3}, in {took:.1} ms",
                    trim.name,
                    sharp(&path),
                    turns.tightest,
                    sharp(&route)
                );
                assert!(sharp(&path) <= 0.95 * turns.tightest, "{name}");
                assert_eq!(gates_missed(&path, &course, turns.half_width), []);
                let heights = levels(&path.points, path.looped, &terrain, None);
                for (&p, height) in path.points.iter().zip(heights) {
                    let nearest = (among.obstacles.near(p, 6.0))
                        .filter(|o| o.bottom < height + 1.5 && o.top > height + 0.3)
                        .map(|o| {
                            let d = Vec2::from_angle(-o.angle).rotate(p - o.center);
                            (d.abs() - o.half).max(Vec2::ZERO).length()
                        })
                        .fold(f32::INFINITY, f32::min);
                    assert!(
                        nearest > turns.half_width + 0.25,
                        "{name}, {}: at {p}, {nearest} m from something",
                        trim.name
                    );
                }
            }
        }
        assert!(eased > 0, "no car needed it");
    }
}
