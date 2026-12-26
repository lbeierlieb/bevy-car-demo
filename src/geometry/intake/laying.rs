//! How the factory's intakes were laid, and how to lay them again (an engine, a cooler or a panel
//! changed): for each engine in each car its filter's box goes where there's room near what draws its
//! air and near outside air, the pipes find their own way (`exhaust::routing`), and what's left to the
//! filter's element and to the ducts' volume is worked out so that the engine breathes to the bit as on
//! its bench. It writes their files (`catalogue/<car>/intake/`): `cargo test --profile release-dev
//! lay_the_factory_intakes -- --ignored --nocapture` (`LAY=harlow` one car's).

use std::fmt::Write;

use super::*;
use crate::car::CarSetup;
use crate::catalogue::{Shared, builtin};
use crate::geometry::exhaust::routing::{Around, Dice, Search};
use crate::geometry::exhaust::{self, solid};
use crate::geometry::{
    Pieces,
    fit::{low_down, manifold},
};
use crate::physics::exhaust::{Boss, WALL};
use crate::physics::intake::Charge;

/// Each engine in each car, by a trim that has it.
const LAYOUTS: [(&str, &str, &str); 19] = [
    ("vireo", "b16", "vireo.1-6"),
    ("vireo", "b16r", "vireo.1-6r"),
    ("vireo", "b20", "vireo.2-0"),
    ("vireo", "b16t", "vireo.1-6-tx"),
    ("merrow", "r80", "merrow.r80"),
    ("tessel", "k20", "tessel.2-0"),
    ("tessel", "k20r", "tessel.2-0r"),
    ("aldine", "k20", "aldine.2-0"),
    ("aldine", "k24", "aldine.2-4"),
    ("bothy", "k24", "bothy.2-4"),
    ("harlow", "d23t", "harlow.2-3t"),
    ("harlow", "h50", "harlow.5-0"),
    ("corwin", "f47", "corwin.4-7"),
    ("skerry", "k20r", "skerry.2-0"),
    ("skerry", "k20s", "skerry.2-0s"),
    ("linnet", "n16", "linnet.1-6"),
    ("pipit", "t15", "pipit.1-5"),
    ("pipit", "t16t", "pipit.1-6-r4"),
    ("shrike", "s36", "shrike.3-6"),
];
const MORE: [(&str, &str, &str); 2] = [
    ("shrike", "s37t", "shrike.3-7-tt"),
    ("shrike", "s40", "shrike.4-0-r"),
];

/// A filter's boxes (mm): long as the air goes through them, wide, high; the ones liked more first.
const BOXES: [[f32; 3]; 7] = [
    [280.0, 240.0, 170.0],
    [240.0, 280.0, 150.0],
    [220.0, 200.0, 160.0],
    [240.0, 170.0, 130.0],
    [180.0, 200.0, 120.0],
    [160.0, 150.0, 110.0],
    [130.0, 130.0, 100.0],
];

type Solids = Vec<(String, Pieces, f32)>;

/// What `pipes` are in, and how far (mm).
fn wrong(pipes: &[Pipe], solids: &Solids) -> Vec<String> {
    let mut all = Vec::new();
    for (n, pipe) in pipes.iter().enumerate() {
        let pieces = Pieces::of(&solid(pipe));
        for (name, other, margin) in solids {
            if let Some(apart) = pieces.apart_within(other, *margin)
                && margin - apart > 0.0005
            {
                all.push(format!("{n} {name} {:.0} mm", (margin - apart) * 1000.0));
            }
        }
    }
    all
}

fn v(mm: [f32; 3]) -> Vec3 {
    Vec3::from(mm)
}

/// How far (mm) `solid` is into `solids` with room to spare.
fn into(solid: &Solid, solids: &Solids) -> f32 {
    let pieces = Pieces::of(solid);
    let mut all = 0.0;
    for (_, other, margin) in solids {
        let room = margin + 0.006;
        if let Some(apart) = pieces.apart_within(other, room) {
            all += (room - apart).max(0.0) * 1000.0;
        }
    }
    all + (60.0 - pieces.bounds[0].y * 1000.0).max(0.0)
}

fn opening(at: Vec3, to: Vec3, bore: f32, end: End) -> Opening {
    Opening {
        at: at.to_array(),
        to: to.to_array(),
        bore,
        end,
    }
}

fn pipe(path: &[Vec3], bore: [f32; 2], ends: [End; 2]) -> Pipe {
    Pipe {
        path: path.iter().map(|at| at.to_array()).collect(),
        bore,
        ends,
        shell: None,
        bosses: Vec::new(),
    }
}

/// A tube along `path` from `from` to `to`, `bore` wide: with a reducer at an end of another bore.
fn tube(path: &[Vec3], bore: f32, from: &Opening, to: &Opening) -> Vec<Pipe> {
    let (mut a, mut b) = (0, path.len() - 1);
    let mut ends = [from.end, to.end];
    let mut out = Vec::new();
    let mut last = None;
    if from.bore != bore && path.len() > 2 {
        out.push(pipe(&path[..2], [from.bore, bore], [from.end, End::Weld]));
        (a, ends[0]) = (1, End::Weld);
    }
    if to.bore != bore && path.len() > 3 {
        last = Some(pipe(&path[b - 1..], [bore, to.bore], [End::Weld, to.end]));
        (b, ends[1]) = (b - 1, End::Weld);
    }
    out.push(pipe(&path[a..=b], [bore; 2], ends));
    out.extend(last);
    out
}

/// A way from one end to another, and how far it's into anything.
fn way(solids: &Solids, from: Opening, to: Opening, bore: f32, luck: u64) -> (Vec<Vec3>, f32) {
    let around = Around {
        solids: (solids.iter())
            .map(|(_, pieces, margin)| (pieces.clone(), *margin))
            .collect(),
        hangers: Vec::new(),
        hangs: false,
        air: true,
    };
    let search = Search {
        around: &around,
        from,
        to,
        radius: (bore / 2.0 + WALL) / 1000.0,
    };
    // (Straight on, where the one points at the other.)
    let (a, b) = (v(from.at), v(to.at));
    let across = |of: &Opening| (b - a).reject_from_normalized(v(of.to)).length();
    if v(from.to).dot(v(to.to)) < -0.999 && across(&from).max(across(&to)) < 2.0 {
        let third = (b - a) / 3.0;
        let path = vec![a, a + third, b - third, b];
        let bad = search.in_the_way(&path);
        if bad <= 0.0 && (b - a).dot(v(from.to)) > 0.0 {
            return (path, bad);
        }
    }
    // (Longer than a player's, and again by other dice, where it's tight.)
    let mut found = search.found();
    if luck > 0 {
        let mut dice = Dice(luck);
        for bend in &mut found {
            *bend += Vec3::new(dice.even(), dice.even(), dice.even()) * 120.0;
        }
    }
    let mut best: Option<(f32, Vec<Vec3>)> = None;
    for seed in [29, 31, 37, 41, 43, 47] {
        let (path, bad) = settled(&search, found.clone(), Dice(seed + 100 * luck));
        if best.as_ref().is_none_or(|(least, _)| bad < *least) {
            best = Some((bad, path));
        }
        if bad <= 0.0 {
            break;
        }
    }
    let (bad, path) = best.unwrap();
    (path, bad)
}

/// The way over `bends`, bettered by `dice`, and how far it's into anything.
fn settled(search: &Search, mut bends: Vec<Vec3>, mut dice: Dice) -> (Vec<Vec3>, f32) {
    let mut cost = search.cost(&bends);
    for step in 0..24_000 {
        if step % 400 == 0 && search.in_the_way(&search.path(&bends)) <= 0.0 {
            break;
        }
        let reach = [6.0, 25.0, 100.0, 300.0][step % 4];
        let mut tried = bends.clone();
        let one = step / 4 % (tried.len() + 1);
        for (n, bend) in tried.iter_mut().enumerate() {
            if n == one || one == bends.len() {
                *bend += Vec3::new(dice.roll(), dice.roll(), dice.roll()) * reach;
            }
        }
        let now = search.cost(&tried);
        if now < cost {
            (bends, cost) = (tried, now);
        }
    }
    let bends: Vec<Vec3> = bends.into_iter().map(Vec3::round).collect();
    let path: Vec<Vec3> = search.path(&bends).into_iter().collect();
    (path.clone(), search.in_the_way(&path))
}

fn length(path: &[Vec3]) -> f32 {
    path.windows(2).map(|p| p[0].distance(p[1])).sum()
}

fn add(solids: &mut Solids, pipes: &[Pipe]) {
    solids.extend(
        pipes
            .iter()
            .map(|pipe| ("another pipe".into(), Pieces::of(&solid(pipe)), 0.004)),
    );
}

/// What a car has round its intake.
struct Bay {
    solids: Solids,
    mouths: Mouths,
    cores: Vec<Pipe>,
}

fn bay(catalogue: &Shared, car: &Item) -> Bay {
    let setup = CarSetup::looked_at(catalogue, car, &[]).unwrap();
    let chassis = setup.build.chassis();
    let hardware = setup.engine.parts.hardware();
    let mouths = mouths(catalogue, chassis, car, &hardware);
    let mut solids: Solids = Vec::new();
    for (name, solid, margin) in low_down(catalogue, car, f32::MAX) {
        let Some(solid) = round(&name, solid) else {
            continue;
        };
        // (Another engine lets the car stand otherwise.)
        let margin = margin + if name.contains("spring") { 0.003 } else { 0.0 };
        solids.push((name, Pieces::of(&solid), margin));
    }
    for (_, _, _, part) in exhaust::parts(catalogue, car) {
        for pipe in &part.pipes {
            solids.push(("exhaust".into(), Pieces::of(&solid(pipe)), 0.01));
        }
    }
    for (_, name, solid) in exhaust::collectors(catalogue, chassis, car, &hardware) {
        solids.push((name.into(), Pieces::of(&solid), 0.01));
    }
    for (solid, margin) in manifold(catalogue, car) {
        solids.push(("exhaust manifold".into(), Pieces::of(&solid), margin));
    }
    for (_, name, housing) in housings(catalogue, chassis, car, &hardware) {
        if let Some(housing) = round(name, housing) {
            solids.push((name.into(), Pieces::of(&housing), 0.0));
        }
    }
    // Beside a formula car's engine cover, over its pods, it's outside.
    if chassis.body.open_wheels {
        for (low, high) in [
            ([0.335, 0.36, -0.4], [1.0, 1.2, 1.2]),
            ([0.28, 0.63, -0.4], [1.0, 1.2, 1.2]),
            ([0.2, 0.72, -0.4], [1.0, 1.2, 1.2]),
        ] {
            let (low, high) = (v(low), v(high));
            for side in [-1.0, 1.0] {
                let middle = (low + high) / 2.0 * Vec3::new(side, 1.0, 1.0);
                let air = Solid::cuboid(middle, high - low);
                solids.push(("open air".into(), Pieces::of(&air), 0.0));
            }
        }
    }
    // The battery, in the bay's front left corner (`mechanicals`).
    let body = &chassis.body;
    if !body.open_wheels {
        let along = body.bumpers[0] + 0.23;
        let y = (body.floor + 0.42).min(body.deck_height(along) - 0.14);
        let z = along - body.front_overhang - chassis.wheelbase / 2.0;
        let battery = Solid::cuboid(
            Vec3::new(-0.36 * body.width, y, z),
            Vec3::new(0.18, 0.2, 0.14),
        );
        solids.push(("battery".into(), Pieces::of(&battery), 0.0));
    }
    Bay {
        solids,
        mouths,
        cores: cores(catalogue, chassis, car),
    }
}

/// A filter's box with its mouth, and the pipe from it.
struct Drawn {
    filter: Vec<Pipe>,
    inlet: Vec<Pipe>,
    wrong: f32,
    cost: f32,
}

/// The box and the pipe for what draws at `inlet`, `bore` wide.
fn draws(solids: &Solids, chassis: &Chassis, inlet: &Opening, bore: f32, most: f32) -> Drawn {
    let open = chassis.body.open_wheels;
    let rear = chassis.bay.engine_at > chassis.wheelbase / 2.0;
    let there = v(inlet.at) + v(inlet.to) * 100.0;
    let spots: Vec<(Vec3, f32)> = (chassis.fresh.iter())
        .map(|spot| (v(spot.at) * 1000.0, spot.reach * 1000.0))
        .collect();
    let out_of = |at: Vec3| {
        (spots.iter())
            .map(|(spot, reach)| (at.distance(*spot) - reach).max(0.0))
            .fold(f32::INFINITY, f32::min)
    };
    let mut dice = Dice(17);
    // Boxes by dice: where there's room, near both.
    struct Boxed {
        cost: f32,
        size: [f32; 3],
        way: Vec3,
        middle: Vec3,
    }
    let ways = [
        Vec3::X,
        Vec3::NEG_X,
        Vec3::Z,
        Vec3::NEG_Z,
        // (Out of a scoop over it.)
        Vec3::NEG_Y,
    ];
    let judge = |size: [f32; 3], way: Vec3, middle: Vec3| {
        let [long, wide, high] = size;
        if (bore + 8.0) > wide.min(high) {
            return f32::INFINITY;
        }
        let (from, to) = (middle - way * long / 2.0, middle + way * long / 2.0);
        let boxed = solid(&Pipe {
            shell: Some(Shell {
                is: Inside::Filter,
                size: [wide, high],
                flow: 1.0,
                holds: None,
            }),
            ..pipe(&[from, to], [bore; 2], [End::Weld; 2])
        });
        let turned = way.dot((there - to).normalize_or_zero());
        let near = out_of(from - way * 40.0);
        40.0 * into(&boxed, solids)
            + to.distance(there)
            // (Room for a pipe between the two.)
            + 8.0 * (90.0 - to.distance(v(inlet.at))).max(0.0)
            + 1.2 * near
            + 120.0 * (1.0 - turned)
            + 0.25 * (1_200_000.0 - (long * wide * high / 10.0).min(1_200_000.0)) / 1000.0
    };
    let mut boxes: Vec<Boxed> = Vec::new();
    for n in 0..40_000 {
        let size = BOXES[n % BOXES.len()];
        let way = ways[(n / BOXES.len()) % if open { 5 } else { 4 }];
        // (A formula car's also under its scoop, before the engine.)
        let middle = if open && n % 3 > 0 {
            spots[0].0
                + Vec3::new(
                    150.0 * dice.even(),
                    150.0 * dice.even() - 120.0,
                    150.0 * dice.even() - 40.0,
                )
        } else {
            there
                + Vec3::new(
                    700.0 * dice.even(),
                    350.0 * dice.even(),
                    800.0 * dice.even(),
                )
        };
        let cost = judge(size, way, middle);
        boxes.push(Boxed {
            cost,
            size,
            way,
            middle,
        });
    }
    boxes.sort_by(|a, b| a.cost.total_cmp(&b.cost));
    // (The best of each size and way, settled.)
    let mut tried: Vec<([f32; 3], Vec3)> = Vec::new();
    let mut few: Vec<Boxed> = Vec::new();
    for boxed in boxes {
        if tried.contains(&(boxed.size, boxed.way)) || few.len() >= 30 {
            continue;
        }
        tried.push((boxed.size, boxed.way));
        let mut best = boxed;
        for step in 0..3000 {
            let reach = 120.0 * (1.0 - step as f32 / 3000.0) + 3.0;
            let by = Vec3::new(dice.roll(), dice.roll(), dice.roll()) * reach;
            let cost = judge(best.size, best.way, best.middle + by);
            if cost < best.cost {
                best.cost = cost;
                best.middle += by;
            }
        }
        best.middle = best.middle.round();
        few.push(best);
    }
    few.sort_by(|a, b| a.cost.total_cmp(&b.cost));
    few.truncate(if open { 24 } else { 12 });
    let mut best: Option<Drawn> = None;
    for boxed in few {
        let [long, wide, high] = boxed.size;
        let (from, to) = (
            boxed.middle - boxed.way * long / 2.0,
            boxed.middle + boxed.way * long / 2.0,
        );
        let mut filter = vec![Pipe {
            shell: Some(Shell {
                is: Inside::Filter,
                size: [wide, high],
                flow: 1.0,
                holds: Some(1.0),
            }),
            ..pipe(&[from, to], [bore; 2], [End::Weld, End::Coupler])
        }];
        let mut wrong = into(&solid(&filter[0]), solids);
        let mut others = solids.clone();
        add(&mut others, &filter);
        // The pipe, back from the engine.
        let end = opening(to, boxed.way, bore, End::Coupler);
        let mut round = others.clone();
        // (It starts at the box.)
        round.remove(solids.len());
        let mut thin = filter[0].clone();
        let less = boxed.way * (bore / 2.0 + 14.0);
        thin.path = [from + less, to - less].map(|at| at.to_array()).to_vec();
        round.push(("airbox".into(), Pieces::of(&solid(&thin)), 0.0));
        let (path, bad) = way(&round, *inlet, end, bore, 0);
        wrong += bad;
        let mut path: Vec<Vec3> = path;
        path.reverse();
        let inlet_pipe = tube(&path, bore, &end, inlet);
        add(&mut others, &inlet_pipe);
        // The snorkel: a stub where the box is in fresh air already, else to the best place there is.
        let out = -boxed.way;
        let stub = from + out * 40.0;
        let mut snorkel = vec![stub, from];
        if out_of(stub) > 0.0 {
            let mut dice = Dice(5);
            let face = if rear { Vec3::Y } else { Vec3::NEG_Z };
            let mut mouths: Vec<(f32, Vec3)> = Vec::new();
            for _ in 0..3000 {
                let (spot, reach) = spots[((dice.even() + 1.0) * 50.0) as usize % spots.len()];
                let by = Vec3::new(dice.even(), dice.even(), dice.even()) * reach * 0.95;
                if by.length() > 0.95 * reach {
                    continue;
                }
                let at = (spot + by).round();
                let stub = solid(&pipe(&[at, at - face * 60.0], [bore; 2], [End::Mouth; 2]));
                mouths.push((60.0 * into(&stub, &others) + at.distance(from), at));
            }
            mouths.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut found: Option<(f32, Vec<Vec3>, f32)> = None;
            for (_, at) in mouths.iter().take(200).step_by(40) {
                let start = opening(from, out, bore, End::Coupler);
                let (path, bad) = way(
                    &round,
                    start,
                    opening(*at, -face, bore, End::Mouth),
                    bore,
                    0,
                );
                let cost = 40.0 * bad + length(&path);
                if found.as_ref().is_none_or(|(least, ..)| cost < *least) {
                    found = Some((cost, path, bad));
                }
            }
            if let Some((_, mut path, bad)) = found {
                path.reverse();
                snorkel = path;
                wrong += bad;
            }
        } else {
            wrong += into(
                &solid(&pipe(&snorkel, [bore; 2], [End::Mouth, End::Weld])),
                solids,
            );
        }
        let long = length(&snorkel) + length(&path);
        // (What the pipe holds over the duct's.)
        let over = inlet_pipe.iter().map(Pipe::volume).sum::<f32>() - most;
        filter.insert(0, pipe(&snorkel, [bore; 2], [End::Mouth, End::Weld]));
        let cost = 40.0 * wrong + long + 0.2 * boxed.cost + 4000.0 * over.max(0.0);
        if best.as_ref().is_none_or(|best| cost < best.cost) {
            best = Some(Drawn {
                filter,
                inlet: inlet_pipe,
                wrong,
                cost,
            });
        }
    }
    best.unwrap()
}

fn area_of(bore: f32) -> f64 {
    f64::from(bore) * f64::from(bore) * std::f64::consts::PI / 4.0
}

/// `side`'s pipes with a resonator that holds `more` (l) than its stretch of pipe does on one of them:
/// over `share` of it to either side, where it goes in, else where there's most room; and how badly it does.
fn with_body(mut side: Vec<Pipe>, more: f32, share: f32, solids: &Solids) -> (f32, Vec<Pipe>) {
    let mut best: Option<(f32, usize, usize)> = None;
    for (at, pipe) in side.iter().enumerate() {
        for leg in 0..pipe.path.len() - 1 {
            let [a, b] = [0, 1].map(|n| v(pipe.path[leg + n]));
            let long = a.distance(b);
            if long < 60.0 {
                continue;
            }
            let half = (share * long).min(80.0);
            let along = (b - a).normalize() * half;
            let middle = (a + b) / 2.0;
            let holds = f64::from(more) * 1e6 + area_of(pipe.bore[0]) * f64::from(2.0 * half);
            let wide = (holds * 2.0 / std::f64::consts::PI / f64::from(half)).sqrt() as f32;
            let body = Solid::Cylinder {
                from: (middle - along) / 1000.0,
                to: (middle + along) / 1000.0,
                radius: wide / 2000.0,
            };
            let bad = into(&body, solids) + (wide - 110.0).max(0.0) - 0.01 * long;
            if best.is_none_or(|(least, ..)| bad < least) {
                best = Some((bad, at, leg));
            }
        }
    }
    let (bad, at, leg) = best.unwrap();
    let old = side[at].clone();
    let (a, b) = (v(old.path[leg]), v(old.path[leg + 1]));
    let (middle, along) = ((a + b) / 2.0, (b - a).normalize());
    let half = (share * a.distance(b)).min(80.0);
    let ends = [middle - along * half, middle + along * half].map(Vec3::round);
    let split = |path: Vec<[f32; 3]>, ends: [End; 2], bore: [f32; 2], bosses| Pipe {
        path,
        ends,
        bore,
        bosses,
        ..old.clone()
    };
    let mut before: Vec<[f32; 3]> = old.path[..=leg].to_vec();
    before.push(ends[0].to_array());
    let mut after = vec![ends[1].to_array()];
    after.extend(&old.path[leg + 1..]);
    let bore = old.bore[0].max(old.bore[1]);
    let body = Pipe {
        shell: Some(Shell {
            is: Inside::Resonator,
            size: [bore + 24.0; 2],
            flow: (area_of(bore) * 10.0).round() / 10.0,
            holds: Some(0.1),
        }),
        ..pipe(&ends, [bore; 2], [End::Weld; 2])
    };
    side.splice(
        at..=at,
        [
            split(
                before,
                [old.ends[0], End::Weld],
                [old.bore[0], bore],
                old.bosses.clone(),
            ),
            body,
            split(
                after,
                [End::Weld, old.ends[1]],
                [bore, old.bore[1]],
                Vec::new(),
            ),
        ],
    );
    (bad, side)
}

/// The parts of the intake of `trim`'s car, and what's wrong with them.
/// An intake's parts, what there is to say about it, how much its charge pipes are in (mm).
type Made = (Vec<(Stage, Piping)>, String, usize);

/// (In a formula car's pod it's tight: by one luck after another until all of it fits.)
fn laid(catalogue: &Shared, trim: &str) -> (Vec<(Stage, Piping)>, String) {
    let mut best: Option<Made> = None;
    for luck in 0..60 {
        let (all, says, mut wrong) = laid_by(catalogue, trim, luck);
        if all.iter().any(|(_, part)| !part.fine()) {
            wrong += 1000;
        }
        if best.as_ref().is_none_or(|(.., least)| wrong < *least) {
            best = Some((all, says, wrong));
        }
        if wrong == 0 || !trim.starts_with("skerry") {
            break;
        }
    }
    let (all, says, _) = best.unwrap();
    (all, says)
}

/// The intake of `trim`, by `luck`.
fn laid_by(catalogue: &Shared, trim: &str, luck: u64) -> Made {
    let car = &crate::catalogue::trim(catalogue, trim).car;
    let setup = CarSetup::looked_at(catalogue, car, &[]).unwrap();
    let chassis = setup.build.chassis();
    let parts = &setup.engine.parts;
    let own = &catalogue.families[parts.family].versions[parts.version].block;
    let bay = bay(catalogue, car);
    let throttle = bay.mouths.throttle.unwrap();
    let mut solids = bay.solids.clone();
    let mut says = String::new();
    let mut in_the_way = 0;
    let (mut hot, mut cold) = (Vec::new(), Vec::new());
    let mm2 = 1e6 * f64::from(own.intake.filter_area);
    let litres = 1e3 * own.intake.tract_volume;
    let sides = bay.mouths.compressors.len().max(1);
    let whole = if own_piping(parts) > 0.0 {
        litres * own_piping(parts)
    } else {
        litres
    };
    let inlets: Vec<Opening> = match bay.mouths.compressors.is_empty() {
        true => vec![throttle],
        false => bay
            .mouths
            .compressors
            .iter()
            .map(|made| made.inlet)
            .collect(),
    };
    let each = mm2 / inlets.len() as f64;
    let mut bore = ((each * 1.3 * 4.0 / std::f64::consts::PI).sqrt()).round() as f32;
    bore = bore.max(inlets[0].bore);
    let (mut filter, mut inlet) = (Vec::new(), Vec::new());
    let mut boxes = |solids: &mut Solids, says: &mut String| {
        for at in &inlets {
            let most = match bay.mouths.compressors.is_empty() {
                true => litres - 0.25,
                false => 2.5,
            };
            // (Narrower where the pipe would hold more than all the duct, or doesn't go in.)
            let (drawn, all, bad) = loop {
                let mut drawn = draws(solids, chassis, at, bore, most);
                // (The other side's like the first, if that goes.)
                if !filter.is_empty() {
                    let mirrored = |pipes: &[Pipe]| -> Vec<Pipe> {
                        let mut pipes = pipes.to_vec();
                        for at in pipes.iter_mut().flat_map(|pipe| &mut pipe.path) {
                            at[0] = -at[0];
                        }
                        pipes
                    };
                    let (a, b): (Vec<Pipe>, Vec<Pipe>) = (mirrored(&filter), mirrored(&inlet));
                    if wrong(&[a.clone(), b.clone()].concat(), solids).is_empty() {
                        (drawn.filter, drawn.inlet) = (a, b);
                    }
                }
                let all: Vec<Pipe> = drawn.filter.iter().chain(&drawn.inlet).cloned().collect();
                let bad = wrong(&all, solids);
                let holds: f32 = drawn.inlet.iter().map(Pipe::volume).sum();
                if holds <= most && bad.is_empty() || bore <= at.bore {
                    break (drawn, all, bad);
                }
                bore -= 2.0;
            };
            write!(
                says,
                " box {:?} into {:.0}, cost {:.0} {bad:?}",
                drawn.filter.last().map(|pipe| pipe.path.clone()),
                drawn.wrong,
                drawn.cost,
            )
            .unwrap();
            add(solids, &all);
            filter.extend(drawn.filter);
            inlet.extend(drawn.inlet);
        }
        (filter.clone(), inlet.clone(), bore)
    };
    let mut air = None;
    if !bay.mouths.compressors.is_empty() {
        // (There's hardly room in a formula car.)
        let wider = if chassis.body.open_wheels {
            [-10.0, 0.0]
        } else {
            [8.0, 2.0]
        };
        let mut bores = [
            bay.mouths.compressors[0].outlet.bore + wider[0],
            (throttle.bore + wider[1]) / if sides > 1 { 1.25 } else { 1.0 },
        ]
        .map(f32::round);
        // Two pipes go together a little ahead of the throttle.
        let joint = v(throttle.at) + v(throttle.to) * 150.0;
        type Laid = (Vec<Vec3>, Opening, Opening);
        let (mut hots, mut colds): (Vec<Laid>, Vec<Laid>) = (Vec::new(), Vec::new());
        for (compressor, core) in bay.mouths.compressors.iter().zip(&bay.cores) {
            // (The side of the core that's nearer the compressor, the other to the throttle.)
            let ends = [0, 1].map(|n| core.end(n));
            let far = |a: &Opening, b: &Opening| v(a.at).distance(v(b.at));
            let straight = far(&ends[0], &compressor.outlet) + far(&ends[1], &throttle);
            let crossed = far(&ends[1], &compressor.outlet) + far(&ends[0], &throttle);
            let [near, other] = if straight <= crossed {
                ends
            } else {
                [ends[1], ends[0]]
            };
            // (In a formula car there's room for a cone, no more: behind the head, over its gearbox.)
            if chassis.body.open_wheels {
                let inlet = &inlets[0];
                let bore = inlet.bore;
                let [on, tip] = [v([-120.0, 505.0, 860.0]), v([-120.0, 505.0, 960.0])];
                let cone = Pipe {
                    shell: Some(Shell {
                        is: Inside::Filter,
                        size: [120.0; 2],
                        flow: 1.0,
                        holds: Some(1.0),
                    }),
                    ..pipe(&[tip, on], [bore; 2], [End::Mouth, End::Coupler])
                };
                let to = opening(on, Vec3::NEG_Z, bore, End::Coupler);
                let (mut path, bad) = way(&solids, *inlet, to, bore, 0);
                path.reverse();
                let bent = tube(&path, bore, &to, inlet);
                let all = [vec![cone.clone()], bent.clone()].concat();
                write!(
                    says,
                    " inlet into {bad:.0}, cone {:?}",
                    wrong(&all, &solids)
                )
                .unwrap();
                add(&mut solids, &all);
                air = Some((vec![cone], bent, bore));
            }
            let (path, bad) = way(&solids, compressor.outlet, near, bores[0], luck);
            write!(says, " hot {:.0} mm into {bad:.0}", length(&path)).unwrap();
            add(
                &mut solids,
                &tube(&path, bores[0], &compressor.outlet, &near),
            );
            hots.push((path, compressor.outlet, near));
            let to = if sides > 1 {
                let side = Vec3::X * other.at[0].signum();
                opening(joint, side, bores[1], End::Weld)
            } else {
                throttle
            };
            // (With room for its resonator where it's tight.)
            let room = if chassis.body.open_wheels {
                [14.0, 8.0, 20.0][luck as usize % 3]
            } else {
                0.0
            };
            let (path, bad) = way(&solids, other, to, bores[1] + room, luck);
            write!(says, " cold {:.0} mm into {bad:.0}", length(&path)).unwrap();
            // (Two of them meet.)
            if sides == 1 {
                add(&mut solids, &tube(&path, bores[1], &other, &to));
            }
            colds.push((path, other, to));
        }
        // As wide as leaves something for a resonator.
        let build = |bores: [f32; 2]| {
            fn all(laid: &[Laid], bore: f32) -> Vec<Pipe> {
                (laid.iter())
                    .flat_map(|(path, from, to)| tube(path, bore, from, to))
                    .collect()
            }
            (all(&hots, bores[0]), all(&colds, bores[1]))
        };
        let more = bay.cores.iter().map(Pipe::volume).sum::<f32>()
            + if sides > 1 {
                (area_of(throttle.bore) * 150.0 / 1e6) as f32
            } else {
                0.0
            };
        loop {
            (hot, cold) = build(bores);
            let holds: f32 = hot.iter().chain(&cold).map(Pipe::volume).sum();
            if holds + more < whole - 0.15 * sides as f32 || bores[0] < 36.0 {
                break;
            }
            bores = [bores[0] - 1.0, (bores[1] - 1.0).max(bores[0])];
        }
        if sides > 1 {
            let path = [joint, v(throttle.at)];
            add(&mut solids, &cold);
            add(
                &mut solids,
                &[pipe(&path, [throttle.bore; 2], [End::Weld; 2])],
            );
            cold.push(pipe(&path, [throttle.bore; 2], [End::Weld, End::Coupler]));
        }
        write!(says, " bores {bores:?}").unwrap();
        // The bosses, on each part's longest pipe.
        fn longest(pipes: &mut [Pipe]) -> Option<&mut Vec<(Boss, f32)>> {
            (pipes.iter_mut())
                .max_by(|a, b| a.length().total_cmp(&b.length()))
                .map(|pipe| &mut pipe.bosses)
        }
        if let Some(bosses) = longest(&mut hot) {
            bosses.push((Boss::Boost, 0.15));
        }
        if let Some(bosses) = longest(&mut cold) {
            bosses.extend([(Boss::Valve, 0.6), (Boss::AirTemperature, 0.8)]);
        }
        // The resonators: on each hot pipe's longest straight, as wide as holds what's still to hold.
        let cores: f32 = bay.cores.iter().map(Pipe::volume).sum();
        let per = hot.len() / sides;
        let rest: f32 = hot.iter().chain(&cold).map(Pipe::volume).sum();
        // (Short pipes in a pod: one on each, shared as there's room.)
        let both = chassis.body.open_wheels;
        let (bodies, share) = if both { (2, 0.47) } else { (sides, 0.4) };
        let more = (whole - rest - cores) / bodies as f32;
        let split = |on_hot: f32| {
            let hots = with_body(hot.clone(), 2.0 * on_hot * more, share, &bay.solids);
            let colds = with_body(
                cold.clone(),
                2.0 * (1.0 - on_hot) * more,
                share,
                &bay.solids,
            );
            crate::maths::powi(hots.0.max(0.0), 2) + crate::maths::powi(colds.0.max(0.0), 2)
        };
        let on_hot_one = (1..=9)
            .map(|tenths| tenths as f32 / 10.0)
            .min_by(|a, b| split(*a).total_cmp(&split(*b)))
            .unwrap();
        // (One pipe's may be on the cold one.)
        let on_cold = with_body(cold.clone(), more, share, &bay.solids);
        let on_hot: Vec<(f32, Vec<Pipe>)> = (hot.chunks(per))
            .map(|side| with_body(side.to_vec(), more, share, &bay.solids))
            .collect();
        if both {
            hot = with_body(hot, 2.0 * on_hot_one * more, share, &bay.solids).1;
            cold = with_body(cold, 2.0 * (1.0 - on_hot_one) * more, share, &bay.solids).1;
        } else if sides == 1 && on_cold.0 < on_hot[0].0 {
            cold = on_cold.1;
        } else {
            hot = on_hot.into_iter().flat_map(|(_, side)| side).collect();
        }
        let rest: f32 = (hot.iter().chain(&cold))
            .filter(|pipe| pipe.shell.is_none())
            .map(Pipe::volume)
            .sum();
        // (To the bit: the last by trying.)
        let each = ((whole - rest - cores) / bodies as f32 * 1e4).round() / 1e4;
        let hots = hot.len();
        for (n, pipe) in hot.iter_mut().chain(&mut cold).enumerate() {
            if let Some(shell) = &mut pipe.shell {
                let each = match both {
                    true if n < hots => 2.0 * on_hot_one * each,
                    true => 2.0 * (1.0 - on_hot_one) * each,
                    false => each,
                };
                shell.holds = Some(each);
                // (A body round the pipe that holds that much more.)
                let long = v(pipe.path[0]).distance(v(pipe.path[1]));
                let wide = (f64::from(each) * 1e6 * 4.0 / std::f64::consts::PI / f64::from(long))
                    .sqrt() as f32;
                shell.size = [wide.max(pipe.bore[0] + 8.0).round(); 2];
            }
        }
        let outlets: Vec<Opening> = bay.mouths.compressors.iter().map(|c| c.outlet).collect();
        let bodied = |pipe: &Pipe| pipe.shell.is_some();
        let (on_hot, last) = match hot.iter().rposition(bodied) {
            Some(last) => (true, last),
            None => (false, cold.iter().rposition(bodied).unwrap()),
        };
        let wanted = own.intake.tract_volume * own_piping(parts);
        let last_of = if on_hot { &hot } else { &cold };
        let each = last_of[last].shell.unwrap().holds.unwrap();
        let mut came = Charge::NONE;
        for n in 0..4000 {
            let by = if n % 2 == 0 { n / 2 } else { -(n / 2) - 1 };
            (if on_hot { &mut hot } else { &mut cold })[last]
                .shell
                .as_mut()
                .unwrap()
                .holds = Some(f32::from_bits((each.to_bits() as i32 + by) as u32));
            let made = [
                (Stage::Hot, Piping { pipes: hot.clone() }),
                (
                    Stage::Cold,
                    Piping {
                        pipes: cold.clone(),
                    },
                ),
            ];
            let laid: Vec<(Stage, &Piping)> = made.iter().map(|(s, p)| (*s, p)).collect();
            came = charged(&outlets, &laid, &bay.cores, &throttle);
            if came.volume == wanted {
                break;
            }
        }
        write!(
            says,
            " charge {} l for {} ({}), whole {}, resonator {each} l, holds {:?} bar, valve {}\n     \
             charge: {:?} mm2",
            came.volume * 1e3,
            wanted * 1e3,
            if came.volume == wanted { "to the bit" } else { "NOT" },
            came.whole,
            came.holds.map(|pa| pa / 1e5),
            came.valve,
            f64::from(came.pipes) * 1e6,
        )
        .unwrap();
        let [hots, colds] = [&hot, &cold].map(|pipes| wrong(pipes, &bay.solids));
        write!(says, " hot {hots:?} cold {colds:?}").unwrap();
        for what in hots.iter().chain(&colds) {
            let into = what.split(' ').rev().nth(1).unwrap();
            in_the_way += into.parse::<usize>().unwrap().max(1);
        }
    }
    let (filter, inlet, bore) = match air {
        Some(air) => air,
        None => boxes(&mut solids, &mut says),
    };
    // What the elements hold (of an engine without a compressor what's left of its duct) and flow.
    let pipes: f32 = inlet.iter().map(Pipe::volume).sum();
    let holds = if bay.mouths.compressors.is_empty() {
        litres - pipes
    } else {
        2.0
    };
    if holds < 0.2 {
        write!(says, " DUCT too big by {}", 0.2 - holds).unwrap();
    }
    let holds = (holds.max(0.2) * 1e4).round() / 1e4;
    let breath = |flow: f64, holds: f32| {
        let mut filter = filter.clone();
        for pipe in &mut filter {
            if let Some(shell) = &mut pipe.shell {
                (shell.flow, shell.holds) = (flow, Some(holds));
            }
        }
        let made = Piping { pipes: filter };
        let pipe = Piping {
            pipes: inlet.clone(),
        };
        let parts = [(Stage::Filter, &made), (Stage::Inlet, &pipe)];
        let came = drawn(&inlets, &parts, &chassis.fresh).unwrap();
        (made, came)
    };
    let (mut under, mut over) = (100.0_f64, 100_000.0_f64);
    let own_area = own.intake.filter_area;
    for _ in 0..200 {
        let middle = (under + over) / 2.0;
        match breath(middle, holds).1.area < own_area {
            true => under = middle,
            false => over = middle,
        }
    }
    let flow = (0..10)
        .map(|n| {
            let by = f64::from(10u32.pow(n));
            (over * by).ceil() / by
        })
        .find(|flow| breath(*flow, holds).1.area == own_area)
        .unwrap_or(over);
    let mut hold = holds;
    if bay.mouths.compressors.is_empty() {
        for n in 0..4000 {
            let by = if n % 2 == 0 { n / 2 } else { -(n / 2) - 1 };
            hold = f32::from_bits((holds.to_bits() as i32 + by) as u32);
            if breath(flow, hold).1.duct == own.intake.tract_volume {
                break;
            }
        }
    }
    let (made, came) = breath(flow, hold);
    write!(
        says,
        "\n     bore {bore}, filter {flow} mm² of {:.0} in all ({}), holds {hold} l, duct {:.4} l ({}), \
         bay {}, unfiltered {}, gaps {:?}",
        came.area * 1e6,
        if came.area == own_area { "to the bit" } else { "NOT" },
        came.duct * 1e3,
        if came.duct == own.intake.tract_volume { "to the bit" } else { "other" },
        came.bay,
        came.unfiltered,
        came.gaps,
    )
    .unwrap();
    let mut all = vec![
        (Stage::Filter, made),
        (Stage::Inlet, Piping { pipes: inlet }),
    ];
    if !hot.is_empty() {
        all.push((Stage::Hot, Piping { pipes: hot }));
        all.push((Stage::Cold, Piping { pipes: cold }));
    }
    (all, says, in_the_way)
}

/// How many times the duct's volume the bench reckons an engine's charge pipes hold, if it has any.
fn own_piping(parts: &crate::physics::engine::parts::Parts) -> f32 {
    let mut bench = parts.clone();
    bench.intake = None;
    let hardware = bench.hardware();
    match hardware.has_charge_pipes() {
        true => {
            hardware.intake.tract_volume
                / parts.catalogue.families[parts.family].versions[parts.version]
                    .block
                    .intake
                    .tract_volume
        }
        false => 0.0,
    }
}

const NAMES: [(Stage, &str, &str, f32); 4] = [
    (Stage::Filter, "air-filter", "air filter", 1.8),
    (Stage::Inlet, "inlet-pipe", "inlet pipe", 0.6),
    (Stage::Hot, "hot-pipe", "hot charge pipe", 0.8),
    (Stage::Cold, "cold-pipe", "cold charge pipe", 0.8),
];

#[test]
#[ignore]
fn lay_the_factory_intakes() {
    let catalogue = builtin();
    let only = std::env::var("LAY").unwrap_or_default();
    let layouts: Vec<_> = (LAYOUTS.iter().chain(&MORE))
        .filter(|(.., trim)| trim.starts_with(&only))
        .collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..12 {
            scope.spawn(|| {
                while let Some((car, code, trim)) =
                    layouts.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
                {
                    let (made, says) = laid(&catalogue, trim);
                    println!("{trim}:{says}");
                    let folder = format!("catalogue/{car}/intake/{code}");
                    std::fs::create_dir_all(&folder).unwrap();
                    let shell = &crate::catalogue::trim(&catalogue, trim).car;
                    let setup = CarSetup::looked_at(&catalogue, shell, &[]).unwrap();
                    for (stage, part) in &made {
                        if !part.fine() {
                            println!("{trim}: the {} isn't fit to be one", stage.name());
                            continue;
                        }
                        let (_, file, called, mass) =
                            NAMES.iter().find(|name| name.0 == *stage).unwrap();
                        let sided = |n: usize| if n > 1 { "s, a pair" } else { "" };
                        let n = part
                            .pipes
                            .iter()
                            .filter(|p| p.ends[0] == End::Mouth)
                            .count();
                        let title = format!(
                            "{} {} {called}{}",
                            setup.build.chassis().name,
                            code.to_uppercase(),
                            sided(n)
                        );
                        let text = exhaust::laying::file(
                            ("Intake", "intake", "lay_the_factory_intakes"),
                            car,
                            &title,
                            *stage,
                            *mass,
                            "",
                            part,
                        );
                        std::fs::write(format!("{folder}/{file}.ron"), text).unwrap();
                    }
                }
            });
        }
    });
}
