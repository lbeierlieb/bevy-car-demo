//! Leaving the parking lot: how long each hunter takes from being let go till it's on its way, and what that time goes on.

use super::super::super::STEP;
use super::super::super::hunted::tests::from_lot;
use super::super::super::roam::tests::in_parallel;
use super::super::Plan;
use super::*;

/// On its way: off the lot, on a line, so fast (m/s).
const ON_ITS_WAY: f32 = 8.0;
/// It's looked at for so long after they're let go (s).
const LASTS: f32 = 45.0;
/// What the time goes on.
const WHAT: [&str; 7] = ["queues", "thinks", "stands", "on", "back", "line", "off it"];

/// A hunter's leaving.
#[derive(Clone, Debug, Default)]
struct Left {
    /// When it was on its way (s).
    out: Option<f32>,
    /// How long it did each (s; `WHAT`).
    did: [f32; 7],
    /// How many moves it made, how often its plan of moves was begun anew, how often it touched something.
    runs: u32,
    plans: u32,
    touches: u32,
    cuts: u32,
}

/// How the hunters leave `lot` in the round `seed`.
fn leave(lot: Vec2, count: usize, seed: u64) -> (Vec<Left>, u32) {
    let mut trims = vec!["vireo.2-0"];
    trims.resize(1 + count, "vireo.2-0");
    let head_start = 10.0;
    let mut hunt = from_lot(&trims, lot, true, head_start, seed);
    let mut left = vec![Left::default(); count];
    let mut did = vec![String::new(); count];
    let mut met = 0;
    let trace: Option<u64> = (std::env::var("LOT_TRACE").ok()).map(|v| v.parse().unwrap());
    while hunt.field.time < head_start + LASTS && left.iter().any(|left| left.out.is_none()) {
        let touched = hunt.field.step();
        let on = hunt.field.time - head_start;
        if touched.iter().any(|&(i, _)| i == 0) {
            // (Over: those still there were on their way.)
            left.iter_mut().for_each(|left| {
                left.out.get_or_insert(on);
            });
            break;
        }
        met += u32::from(!touched.is_empty());
        if let Some(every) = trace
            && hunt.field.steps.is_multiple_of(every)
            && on > -1.0
        {
            for (i, one) in hunt.field.all.iter().enumerate() {
                println!(
                    "  {on:.1} #{i} at {:.1} yaw {:.2} v {:.1} in {} {}{} {}",
                    one.car.body.position.xz(),
                    one.car.body.rotation.to_euler(EulerRot::YXZ).0,
                    one.car.forward_speed(),
                    one.car.drivetrain.selected_gear(),
                    match one.player.plan() {
                        Some(Plan::Stand(_)) => "WAITS ".into(),
                        Some(Plan::Chase { by, .. }) => format!("to {by:.0} "),
                        _ => String::new(),
                    },
                    one.player.roam.does(),
                    if left[i.max(1) - 1].out.is_some() {
                        "OUT"
                    } else {
                        ""
                    },
                );
            }
        }
        if on <= 0.0 {
            continue;
        }
        for (k, left) in left.iter_mut().enumerate() {
            let one = &hunt.field.all[k + 1];
            if left.out.is_some() {
                continue;
            }
            let speed = one.car.forward_speed().abs();
            let on_lot = (hunt.field.terrain)
                .lot_at(one.car.body.position.xz())
                .is_some();
            let does = one.player.roam.does();
            let word: String = does.chars().take_while(|c| *c != '(').collect();
            let what = match () {
                _ if matches!(one.player.plan(), Some(Plan::Stand(_))) => 0,
                _ if does.starts_with("stands") => 1,
                _ if does.starts_with("moves") && speed < 0.3 => 2,
                _ if does.starts_with("moves") => 3 + usize::from(does.contains("(back")),
                _ if on_lot => 5,
                _ => 6,
            };
            left.did[what] += STEP;
            if does.starts_with("moves") && word != did[k] {
                left.runs += 1;
                left.plans += u32::from(!did[k].starts_with("moves"));
            }
            did[k] = word;
            (left.touches, left.cuts) = (one.touches, one.cuts);
            if !on_lot && does.starts_with("drives") && speed > ON_ITS_WAY {
                left.out = Some(on);
            }
        }
    }
    (left, met)
}

/// How long hunters take to be off the lot, one, three and seven of them, from many lots. (`LOT_LOTS=n`,
/// `LOT_SEEDS=n` rounds from each, `LOT_LOT=k`, `LOT_SEED=k` and `HUNT_CARS=n` narrow it, `LOT_LINES=1` a line for
/// each, `LOT_TRACE=steps` what each does so often.)
#[test]
#[ignore = "measures: minutes"]
fn measure_leaving() {
    let var = |name: &str| {
        std::env::var(name)
            .ok()
            .map(|v| v.parse::<usize>().unwrap())
    };
    let lots = lots(var("LOT_LOTS").unwrap_or(8));
    let seeds = var("LOT_SEEDS").unwrap_or(4);
    let is = |name: &str, what: usize| var(name).is_none_or(|v| v == what);
    let jobs: Vec<(usize, usize, usize)> = [1, 3, 7]
        .into_iter()
        .filter(|&count| is("HUNT_CARS", count))
        .flat_map(|count| {
            (0..lots.len()).flat_map(move |lot| (0..seeds).map(move |seed| (count, lot, seed)))
        })
        .filter(|&(_, lot, seed)| is("LOT_LOT", lot) && is("LOT_SEED", seed))
        .collect();
    let done = in_parallel(&jobs, |&(count, lot, seed)| {
        leave(lots[lot], count, (lot * 31 + seed) as u64)
    });
    if var("LOT_LINES").is_some() {
        for ((count, lot, seed), (left, met)) in jobs.iter().zip(&done) {
            let mut out: Vec<f32> = left.iter().map(|l| l.out.unwrap_or(LASTS)).collect();
            out.sort_by(f32::total_cmp);
            println!(
                "  {count} from lot {lot} at {:.0}, seed {seed}: out {out:.0?}, met {met}; {}",
                lots[*lot],
                left.iter()
                    .map(|l| format!("{:.0?}/{}r{}p{}t", l.did, l.runs, l.plans, l.touches))
                    .collect::<Vec<_>>()
                    .join(" ")
            );
        }
    }
    for count in [1, 3, 7] {
        let these: Vec<&(Vec<Left>, u32)> = (jobs.iter().zip(&done))
            .filter(|(job, _)| job.0 == count)
            .map(|(_, done)| done)
            .collect();
        if these.is_empty() {
            continue;
        }
        let mean = |of: &dyn Fn(&[Left]) -> f32| {
            these.iter().map(|(left, _)| of(left)).sum::<f32>() / these.len() as f32
        };
        let out = |left: &Left| left.out.unwrap_or(LASTS);
        let place = |k: usize| {
            mean(&|left| {
                let mut all: Vec<f32> = left.iter().map(out).collect();
                all.sort_by(f32::total_cmp);
                all[k]
            })
        };
        let places: Vec<f32> = (0..count).map(place).collect();
        let each = |of: &dyn Fn(&Left) -> f32| {
            mean(&|left| left.iter().map(of).sum::<f32>() / count as f32)
        };
        let did: Vec<String> = (WHAT.iter().enumerate())
            .map(|(k, what)| format!("{what} {:.1}", each(&|left| left.did[k])))
            .collect();
        println!(
            "== {count}: out after {places:.1?} s (the first to the last, {} rounds), never {}; each: {}; moves {:.1} in \
             {:.1} plans; touches {}, cuts {}, steps touching each other {}",
            these.len(),
            these
                .iter()
                .flat_map(|(left, _)| left)
                .filter(|l| l.out.is_none())
                .count(),
            did.join(", "),
            each(&|left| left.runs as f32),
            each(&|left| left.plans as f32),
            these
                .iter()
                .flat_map(|(left, _)| left)
                .map(|l| l.touches)
                .sum::<u32>(),
            these
                .iter()
                .flat_map(|(left, _)| left)
                .map(|l| l.cuts)
                .sum::<u32>(),
            these.iter().map(|(_, met)| met).sum::<u32>(),
        );
    }
}
