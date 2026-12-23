//! Finding a way for a pipe made of tube (`making::PipePlan`): from what's before its place to what's
//! after it, clear of what's in and under the car, as short and with as gentle bends as that lets it.
//! It takes a second or so, so the server does it on a thread of its own (`net::laying`).

use bevy::prelude::*;

use super::Solid;
use super::carried;
use super::making::{HeaderPlan, Joins, PipePlan, Plan, Tube, Wanted, ends, engine_pose, led};
use crate::car::CarSetup;
use crate::catalogue::Shared;
use crate::geometry::Pieces;
use crate::geometry::fit::low_down;
use crate::items::{Item, Kind};
use crate::physics::exhaust::{End, Opening, Stage, WALL};
use crate::physics::tubes::Metal;

/// How far up in the car the way is looked for (m).
const UP_TO: f32 = 1.1;
/// How near the road anything may be (mm).
const LOW: f32 = 60.0;
/// How far from everything it's to be, past what that needs (m).
const CLEAR: f32 = 0.008;
/// How many ways are tried from each start, and from the best of them on.
const FIRST: usize = 5_000;
const THEN: usize = 14_000;
/// How far to the side the starts are (mm).
const STARTS: [f32; 3] = [0.0, -220.0, 220.0];

/// What a pipe has to be clear of, and what holds it up.
pub(in crate::geometry) struct Around {
    pub solids: Vec<(Pieces, f32)>,
    pub hangers: Vec<Vec3>,
    /// It has to hang on one: it's long, and the engine doesn't hold it.
    pub hangs: bool,
    /// It's an intake's, over and round the engine; else it's kept low.
    pub air: bool,
}

/// One tube being laid.
pub(in crate::geometry) struct Search<'a> {
    pub around: &'a Around,
    pub from: Opening,
    pub to: Opening,
    /// (m)
    pub radius: f32,
}

impl Search<'_> {
    pub fn path(&self, bends: &[Vec3]) -> Vec<Vec3> {
        let mut path = vec![Vec3::from(self.from.at), led(&self.from)];
        path.extend(bends);
        path.extend([led(&self.to), Vec3::from(self.to.at)]);
        path
    }

    /// How far (mm, all together) `path` is into what it should be clear of.
    pub fn in_the_way(&self, path: &[Vec3]) -> f32 {
        let mut cost = 0.0;
        for ends in path.windows(2) {
            let tube = Solid::Tube {
                path: ends.iter().map(|p| *p / 1000.0).collect(),
                radius: self.radius,
            };
            let pieces = Pieces::of(&tube);
            for (other, margin) in &self.around.solids {
                let room = margin + CLEAR;
                if let Some(apart) = pieces.apart_within(other, room) {
                    let into = ((room - apart) * 1000.0).max(0.0);
                    cost += into + 0.025 * into * into;
                }
            }
            cost += (LOW - pieces.bounds[0].y * 1000.0).max(0.0);
        }
        cost
    }

    pub fn cost(&self, bends: &[Vec3]) -> f32 {
        let path = self.path(bends);
        let mut cost = 40.0 * self.in_the_way(&path);
        for p in path.windows(2) {
            cost += (40.0 - p[0].distance(p[1])).max(0.0) * 60.0;
            cost += 0.15 * p[0].distance(p[1]);
        }
        for p in path.windows(3) {
            let (a, b) = (
                (p[1] - p[0]).normalize_or_zero(),
                (p[2] - p[1]).normalize_or_zero(),
            );
            let bend = a.dot(b);
            cost += 60.0 * (1.0 - bend) + (0.05 - bend).max(0.0) * 4000.0;
        }
        if self.around.hangs {
            let near = (self.around.hangers.iter())
                .flat_map(|hanger| {
                    (path.windows(2)).map(|p| {
                        let along = (p[1] - p[0]).normalize_or_zero();
                        let share = (*hanger - p[0]).dot(along);
                        let on = p[0] + along * share.clamp(0.0, p[0].distance(p[1]));
                        on.distance(*hanger) - self.radius * 1000.0
                    })
                })
                .reduce(f32::min);
            cost += 20.0 * (near.unwrap_or(0.0) - 100.0).max(0.0);
        }
        cost
    }

    /// The bends of the best way found.
    pub fn found(&self) -> Vec<Vec3> {
        let ends = self.path(&[]);
        let (from, to) = (ends[1], ends[2]);
        let more = usize::from(self.around.air);
        let count = (1 + more + (from.distance(to) / 550.0) as usize).min(6);
        let starts = STARTS.map(|aside| {
            let mut bends: Vec<Vec3> = (1..=count)
                .map(|n| from.lerp(to, n as f32 / (count + 1) as f32))
                .collect();
            for bend in &mut bends {
                if self.around.air {
                    bend.y += 0.7 * aside;
                    continue;
                }
                bend.x += aside;
                bend.y = bend.y.min(from.y.min(to.y)).max(LOW + 60.0);
            }
            self.settled(bends, FIRST, 260.0)
        });
        let best = (starts.into_iter()).min_by(|a, b| a.1.total_cmp(&b.1));
        let (best, _) = best.expect("some starts");
        let (mut best, _) = self.settled(best, THEN, 90.0);
        // (Those that hardly bend it left out.)
        let mut n = 0;
        while n < best.len() {
            let mut without = best.clone();
            without.remove(n);
            if best.len() > 1 && self.cost(&without) <= self.cost(&best) + 4.0 {
                best = without;
            } else {
                n += 1;
            }
        }
        best.into_iter().map(Vec3::round).collect()
    }

    fn settled(&self, mut best: Vec<Vec3>, steps: usize, reach: f32) -> (Vec<Vec3>, f32) {
        let mut dice = Dice(7);
        let mut cost = self.cost(&best);
        for step in 0..steps {
            let reach = reach * (1.0 - step as f32 / steps as f32) + 3.0;
            let n = step % (best.len() + 1);
            let mut tried = best.clone();
            for (k, bend) in tried.iter_mut().enumerate() {
                let by = Vec3::new(dice.roll(), dice.roll(), dice.roll()) * reach;
                if k == n || n == best.len() && dice.roll() > 0.0 {
                    *bend += by;
                }
            }
            let now = self.cost(&tried);
            if now < cost {
                (best, cost) = (tried, now);
            }
        }
        (best, cost)
    }
}

/// How far the proposed header may be shortened to go in, against the length asked for, and how many
/// ways are tried at each.
const SHORTEST: f32 = 0.5;
const WAYS: usize = 1500;

/// `plan`'s header (for the engine of `car`) with its primaries laid clear of what's by it: as long as
/// it says if there's a way, else as long as goes in; its collectors moved only if nothing goes in
/// where they are.
pub fn header(catalogue: &Shared, car: &Item, plan: &HeaderPlan) -> Result<HeaderPlan, String> {
    let setup = CarSetup::looked_at(catalogue, car, &[]).ok_or("That isn't a whole car")?;
    let placed = engine_pose(catalogue, setup.build.chassis(), car);
    let placed = placed.ok_or("There's no engine for it")?;
    let solids: Vec<(Pieces, f32)> = (low_down(catalogue, car, f32::MAX).into_iter())
        // (It's bolted to the head.)
        .filter(|(name, ..)| !name.contains("cylinder head"))
        .map(|(_, solid, margin)| (Pieces::of(&solid), margin))
        .collect();
    let into = |plan: &HeaderPlan| -> f32 {
        let part = carried(&plan.shape(), &placed);
        let mut all = 0.0;
        for pipe in &part.pipes {
            let pieces = Pieces::of(&super::solid(pipe));
            for (other, margin) in &solids {
                // (An engine rocks with its header: what's bolted to it needs less, but no matter.)
                let room = margin + 0.003;
                if let Some(apart) = pieces.apart_within(other, room) {
                    all += (room - apart).max(0.0) * 1000.0;
                }
            }
        }
        all
    };
    let mut dice = Dice(5);
    let mut least = (into(plan), plan.clone());
    for moves in [false, true] {
        let mut share = 1.0;
        while share >= SHORTEST {
            for n in 0..WAYS {
                if least.0 <= 0.0 {
                    return Ok(least.1);
                }
                let mut tried = plan.clone();
                tried.length = (plan.length * share).round();
                if n > 0 {
                    tried.down = 1.5 + 2.0 * dice.even();
                    tried.along = 2.0 * dice.even();
                    tried.turn = (0.5 + 0.5 * dice.even()).clamp(0.0, 1.0);
                }
                if moves {
                    tried.moved = [150.0, 120.0, 120.0].map(|by| (by * dice.even()).round());
                }
                let now = into(&tried);
                if now < least.0 {
                    least = (now, tried);
                }
            }
            share -= 0.1;
        }
    }
    Ok(least.1)
}

/// Numbers at random, the same every time.
pub(in crate::geometry) struct Dice(pub(in crate::geometry) u64);

impl Dice {
    /// -1 to 1, more often small.
    pub(in crate::geometry) fn roll(&mut self) -> f32 {
        let x = self.even();
        x * x * x
    }

    /// -1 to 1.
    pub(in crate::geometry) fn even(&mut self) -> f32 {
        self.0 = (self.0.wrapping_mul(6_364_136_223_846_793_005))
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 40) as f32 / (1u64 << 23) as f32 - 1.0
    }
}

/// What's `wanted` for `car`, laid as it stands, or why there's none.
pub fn plan(catalogue: &Shared, car: &Item, wanted: &Wanted) -> Result<Plan, String> {
    if let Some(slot) = wanted.place {
        let plan = laid(catalogue, car, slot.into(), wanted.bore)?;
        return Ok(Plan::Pipe(plan));
    }
    let setup = CarSetup::looked_at(catalogue, car, &[]).ok_or("That isn't a whole car")?;
    let hardware = setup.engine.parts.hardware();
    let plan = HeaderPlan::proposed(catalogue, setup.build.chassis(), car, &hardware);
    let mut plan = plan.ok_or("There's no engine for it")?;
    if wanted.bore > 0.0 {
        plan.bore = wanted.bore.clamp(24.0, 60.0);
    }
    if wanted.length > 0.0 {
        plan.length = wanted.length.clamp(200.0, 1200.0);
    }
    header(catalogue, car, &plan).map(Plan::Header)
}

/// A plan for a pipe `bore` (mm; 0: as wide as what's before it) wide in the slot at `slot` of `car`'s own, or why there's none.
pub fn laid(catalogue: &Shared, car: &Item, slot: usize, bore: f32) -> Result<PipePlan, String> {
    if bore != 0.0 && !(20.0..=120.0).contains(&bore) {
        return Err("Nobody bends a tube that wide or that narrow".into());
    }
    let place = car.def(catalogue).slots.get(slot).map(|slot| slot.kind);
    let Some(Kind::Piping(stage)) = place else {
        return Err("That's no place for a pipe".into());
    };
    let setup = CarSetup::looked_at(catalogue, car, &[]).ok_or("That isn't a whole car")?;
    let chassis = setup.build.chassis();
    let hardware = setup.engine.parts.hardware();
    let (mut from, mut to) = ends(catalogue, chassis, car, &hardware, stage)?;
    let bore = match bore {
        0.0 => from[0].bore.clamp(30.0, 110.0).round(),
        bore => bore,
    };
    let points = crate::geometry::fit::hangers(catalogue, car);
    if to.is_empty() {
        // Into the open: out of the bumper's openings, as many as there are pipes for.
        let mut openings: Vec<Vec3> = (points.iter())
            .filter_map(|(at, opening)| opening.then_some(*at))
            .collect();
        openings.sort_by(|a, b| a.x.total_cmp(&b.x));
        // (One pipe takes the one nearest its side.)
        if from.len() == 1 {
            let x = from[0].at[0] / 1000.0;
            openings.sort_by(|a, b| (a.x - x).abs().total_cmp(&(b.x - x).abs()));
            openings.truncate(1);
        }
        to = (openings.into_iter())
            .map(|at| Opening {
                at: (at * 1000.0).to_array(),
                to: [0.0, 0.0, -1.0],
                bore,
                end: End::Tip,
            })
            .collect();
        // (A body without one: out where the part there now ends, else straight back.)
        if to.is_empty() {
            let there = car.slots.get(slot).and_then(Option::as_ref);
            let there = there.and_then(|item| item.piping(catalogue));
            let tips = (there.iter().flat_map(|part| &part.pipes)).map(|pipe| pipe.end(1));
            to = tips.filter(|end| end.end == End::Tip).collect();
        }
        if to.is_empty() {
            to = (from.iter())
                .map(|end| Opening {
                    at: (Vec3::from(end.at) + Vec3::Z * 500.0).to_array(),
                    to: [0.0, 0.0, -1.0],
                    bore,
                    end: End::Tip,
                })
                .collect();
        }
        for end in &mut to {
            end.to = if end.end == End::Tip && end.to[2] > 0.0 {
                end.to.map(|x| -x)
            } else {
                end.to
            };
        }
    }
    // (Side by side they stay so.)
    let across = |a: &Opening, b: &Opening| a.at[0].total_cmp(&b.at[0]);
    from.sort_by(across);
    to.sort_by(across);
    let mut solids: Vec<(Pieces, f32)> = (low_down(catalogue, car, UP_TO).into_iter())
        .filter_map(|(name, solid, margin)| {
            let solid = match stage.takes_air() {
                true => crate::geometry::intake::round(&name, solid)?,
                false => solid,
            };
            Some((Pieces::of(&solid), margin))
        })
        .collect();
    solids.extend(crate::geometry::intake::beside(
        catalogue, chassis, car, &hardware, stage,
    ));
    let around = Around {
        solids,
        hangers: points.iter().map(|(at, _)| *at * 1000.0).collect(),
        hangs: stage != Stage::Front && !stage.takes_air(),
        air: stage.takes_air(),
    };
    let radius = (bore / 2.0 + WALL) / 1000.0;
    let tube = |from: Opening, to: Opening| {
        let search = Search {
            around: &around,
            from,
            to,
            radius,
        };
        let bends = search.found();
        Tube {
            from,
            to,
            bends: bends.into_iter().map(|bend| bend.to_array()).collect(),
        }
    };
    let (tubes, joins) = match (&from[..], &to[..]) {
        (&[from], &[to]) => (vec![tube(from, to)], None),
        (&[a, b], &[c, d]) => (vec![tube(a, c), tube(b, d)], None),
        (&[a, b], &[to]) => {
            let main = tube(a, to);
            let bend = main.bends.len() - 1;
            let mut other = tube(b, towards(&main, bend, false, bore));
            other.bends.push(at_lead(&other.to));
            let bend = bend as u8;
            (vec![main, other], Some(Joins { bend, parts: false }))
        }
        (&[from], &[a, b]) => {
            let main = tube(from, a);
            let mut other = tube(towards(&main, 0, true, bore), b);
            other.bends.insert(0, at_lead(&other.from));
            let joins = Joins {
                bend: 0,
                parts: true,
            };
            (vec![main, other], Some(joins))
        }
        _ => return Err("There are too many pipes there to join in one part".into()),
    };
    let first = from.iter().all(|end| {
        // (The lambda sensor's own is in the header or the manifold's pipe: a front pipe has one.)
        end.end != End::Port
    }) && stage == Stage::Front;
    Ok(PipePlan {
        tubes,
        joins,
        bore,
        lambda: first,
        egt: false,
        valve: stage == Stage::Cold && hardware.turbo.is_some(),
        metal: Metal::Stainless,
    })
}

fn at_lead(end: &Opening) -> [f32; 3] {
    led(end).round().to_array()
}

/// The bend `bend` of `main` as an end for another tube to go onto: halfway between its two ways, so
/// that the gas goes on in both (`parts`: out of it, else into it).
fn towards(main: &Tube, bend: usize, parts: bool, bore: f32) -> Opening {
    let path: Vec<Vec3> = main.path().into_iter().map(Vec3::from).collect();
    let there = path[bend + 2];
    let to = match parts {
        true => path[bend + 3] - there,
        false => path[bend + 1] - there,
    };
    Opening {
        at: there.to_array(),
        to: to.normalize_or(Vec3::Y).to_array(),
        bore,
        end: End::Weld,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalogue::builtin;
    use crate::geometry::fit::check;

    /// A header is found a way for beside every factory engine, clear of everything.
    #[test]
    fn a_header_is_laid_beside_every_factory_engine() {
        let catalogue = builtin();
        let mut slowest = 0.0_f32;
        let mut wrong = Vec::new();
        for trim in &catalogue.trims {
            let setup = CarSetup::looked_at(&catalogue, &trim.car, &[]).unwrap();
            let hardware = setup.engine.parts.hardware();
            let chassis = setup.build.chassis();
            let plan = HeaderPlan::proposed(&catalogue, chassis, &trim.car, &hardware).unwrap();
            let began = std::time::Instant::now();
            let laid = header(&catalogue, &trim.car, &plan).unwrap();
            slowest = slowest.max(began.elapsed().as_secs_f32());
            let car = super::super::making::tests::with_header(&catalogue, &trim.car, laid.shape());
            let hits = check(&catalogue, &car);
            println!(
                "{}: {:.0} of {:.0} mm, moved {:?}, down {:.1} along {:.1}, {:.1} s {:?}",
                trim.id,
                laid.shape().gathers().length * 1000.0,
                plan.length,
                laid.moved,
                laid.down,
                laid.along,
                began.elapsed().as_secs_f32(),
                hits.iter().map(|hit| hit.says()).collect::<Vec<_>>()
            );
            wrong.extend(
                hits.iter()
                    .map(|hit| format!("{}: {}", trim.id, hit.says())),
            );
        }
        println!("the slowest took {slowest:.1} s");
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    /// In every factory car a pipe for each place of its intake (but the filter's), that meets both its
    /// ends and hits nothing; on most of them, as wide as the car's own is.
    #[test]
    fn a_pipe_is_laid_into_every_factory_intake() {
        let catalogue = builtin();
        let mut wrong = Vec::new();
        for trim in &catalogue.trims {
            for (slot, place) in trim.car.def(&catalogue).slots.iter().enumerate() {
                let Kind::Piping(stage) = place.kind else {
                    continue;
                };
                let Some(there) = &trim.car.slots[slot] else {
                    continue;
                };
                if !stage.takes_air() || stage == Stage::Filter {
                    continue;
                }
                let began = std::time::Instant::now();
                let bores = there
                    .piping(&catalogue)
                    .unwrap()
                    .pipes
                    .iter()
                    .flat_map(|p| p.bore);
                let own = bores.fold(f32::INFINITY, f32::min);
                let plan = match laid(&catalogue, &trim.car, slot, own) {
                    Ok(plan) => plan,
                    Err(why) => {
                        wrong.push(format!("{} {}: {why}", trim.id, place.name));
                        continue;
                    }
                };
                let took = began.elapsed().as_secs_f32();
                let shape = plan.shape();
                assert!(shape.is_pipe(), "{} {}: {shape:?}", trim.id, place.name);
                let def = (catalogue.defs.iter())
                    .position(|def| def.made() && def.kind == place.kind)
                    .unwrap();
                let mut car = trim.car.clone();
                car.slots[slot] = Some(Item::made(&catalogue, def, shape));
                let setup = CarSetup::looked_at(&catalogue, &car, &[]).unwrap();
                let breath = setup.engine.parts.intake.as_ref().unwrap();
                println!("{} {}: {own} mm, {took:.1} s", trim.id, place.name);
                if !breath.gaps.is_empty() || breath.charge.as_ref().is_some_and(|c| !c.whole) {
                    wrong.push(format!("{} {}: {breath:?}", trim.id, place.name));
                }
                for hit in check(&catalogue, &car) {
                    wrong.push(format!("{} {}: {}", trim.id, place.name, hit.says()));
                }
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    /// In every factory car, a pipe for each place of its exhaust that goes there, meets both its ends
    /// and hits nothing.
    #[test]
    fn a_pipe_is_laid_into_every_factory_exhaust() {
        let catalogue = builtin();
        let mut slowest = 0.0_f32;
        let mut wrong = Vec::new();
        for trim in catalogue.trims.iter().filter(|trim| trim.base) {
            for (slot, place) in trim.car.def(&catalogue).slots.iter().enumerate() {
                let Kind::Piping(stage) = place.kind else {
                    continue;
                };
                // (An intake's: `a_pipe_is_laid_into_every_factory_intake`.)
                if trim.car.slots[slot].is_none() || stage == Stage::Middle || stage.takes_air() {
                    continue;
                }
                let began = std::time::Instant::now();
                let plan = laid(&catalogue, &trim.car, slot, 57.0).unwrap();
                slowest = slowest.max(began.elapsed().as_secs_f32());
                let shape = plan.shape();
                assert!(shape.is_pipe(), "{} {}: {shape:?}", trim.id, place.name);
                let def = (catalogue.defs.iter())
                    .position(|def| def.made() && def.kind == place.kind)
                    .unwrap();
                let mut car = trim.car.clone();
                car.slots[slot] = Some(Item::made(&catalogue, def, shape));
                let setup = CarSetup::looked_at(&catalogue, &car, &[]).unwrap();
                let line = setup.engine.parts.exhaust.as_ref().unwrap();
                if line.open > 0.0 {
                    wrong.push(format!("{} {}: {:?}", trim.id, place.name, line.gaps));
                }
                for hit in check(&catalogue, &car) {
                    wrong.push(format!("{} {}: {}", trim.id, place.name, hit.says()));
                }
            }
        }
        println!("the slowest took {slowest:.1} s");
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    /// A K20 swapped into the Vireo runs open where its own front pipe isn't; a front pipe made for it
    /// closes the exhaust again, and a header made for it with a pipe from there on does too.
    #[test]
    fn a_swapped_engine_gets_an_exhaust_of_tube() {
        let catalogue = crate::catalogue::with_every_variant();
        let saved = include_str!("../../catalogue/testdata/saved/vireo.1-6.k20.car");
        let car = crate::saved::read(&catalogue, saved).unwrap().0.car;
        let open = |car: &Item| {
            let setup = CarSetup::looked_at(&catalogue, car, &[]).unwrap();
            setup.engine.parts.exhaust.unwrap().open
        };
        let said = |car: &Item| -> Vec<String> {
            check(&catalogue, car)
                .iter()
                .map(|hit| hit.says())
                .collect()
        };
        let front = Kind::Piping(Stage::Front);
        let slot = (car.def(&catalogue).slots.iter())
            .position(|slot| slot.kind == front)
            .unwrap();
        let with_pipe = |mut car: Item, bore: f32| {
            let wanted = Wanted {
                place: Some(slot as u8),
                bore,
                length: 0.0,
            };
            let plan = plan(&catalogue, &car, &wanted).unwrap();
            let def = (catalogue.defs.iter())
                .position(|def| def.made() && def.kind == front)
                .unwrap();
            car.slots[slot] = Some(Item::made(&catalogue, def, plan.shape()));
            car
        };
        assert!(open(&car) > 0.0);
        let before = said(&car);
        println!("as it's swapped in: {before:?}");
        let piped = with_pipe(car.clone(), 0.0);
        // (Pushed up it's in the body's way, and it's said.)
        let mut pushed = piped.clone();
        let made = pushed.slots[slot]
            .as_mut()
            .and_then(|item| item.shape.as_mut());
        for pipe in &mut made.unwrap().part.pipes {
            for at in pipe.path.iter_mut().filter(|at| at[1] < 200.0) {
                at[1] += 290.0;
            }
        }
        let now = said(&pushed);
        assert!(now.iter().any(|hit| hit.contains("firewall")), "{now:?}");
        assert_eq!(open(&piped), 0.0);
        let now = said(&piped);
        assert!(now.iter().all(|hit| before.contains(hit)), "{now:?}");

        let wanted = Wanted {
            place: None,
            bore: 45.0,
            length: 600.0,
        };
        let plan = plan(&catalogue, &car, &wanted).unwrap();
        let header = super::super::making::tests::with_header(&catalogue, &car, plan.shape());
        let whole = with_pipe(header, 57.0);
        assert_eq!(open(&whole), 0.0);
        let now = said(&whole);
        assert!(now.iter().all(|hit| before.contains(hit)), "{now:?}");
        let setup = CarSetup::looked_at(&catalogue, &whole, &[]).unwrap();
        let made = setup.engine.parts.hardware().exhaust.manifold;
        assert!((made.primary_bore - 45.0).abs() < 1e-3);
        assert!(made.primary_length > 0.3, "{}", made.primary_length);
    }
}
