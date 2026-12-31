//! After somebody (`Driver::is_after`): over open ground where that's shorter (`links`), and back
//! along a one-way road.

use super::*;

/// How long `trim` takes from standing so far (m) before a link to so far behind it, `after` somebody
/// or not (s; none: not in time), and what was wrong; and whether it went over open ground.
fn by_link(trim: &str, take: u32, after: bool) -> (Option<f32>, Option<String>, bool) {
    const BEFORE: f32 = 60.0;
    let (terrain, net) = gerach();
    let taken = net.takes[take as usize];
    let along = |(leg, s): (Leg, f32), by: f32| {
        let length = net.graph.stretches[leg.stretch as usize].length();
        OnRoad {
            stretch: leg.stretch,
            s: (s + if leg.forward { by } else { -by }).clamp(0.0, length),
        }
    };
    let begin = along(taken.from, -BEFORE);
    let there = net.point(along(taken.to, BEFORE));
    let at = standing_at(&net, begin, !taken.from.0.forward);
    let mut all = [Roamer::new(&terrain, &net, &Desk::here(), trim, at)];
    all[0].driver.is_after(after);
    let want = Want::To {
        at: there,
        stop: false,
    };
    all[0].driver.want(Some(want));
    let mut over = false;
    let mut cost = Cost::default();
    let took = drive(&terrain, &mut all, 120.0, &mut cost, |_, all| {
        if let Doing::Drive(brain, trail) = &all[0].driver.doing {
            over |= trail.over(brain.along().unwrap_or(0.0)).is_some();
        }
        all[0].driver.arrived()
    });
    let arrived = all[0].driver.arrived();
    (arrived.then_some(took), all[0].trouble(15.0), over)
}

/// So many links' ways taken, spread over the map, that a car can take.
fn some_links(net: &Net, trim: &str, count: usize) -> Vec<u32> {
    let pace = Pace::new(net, &CarSetup::named(trim), 0.96, 0.0);
    let can: Vec<u32> = (0..net.takes.len() as u32)
        .filter(|&k| pace.takes_link(k).is_finite())
        .collect();
    let count = count.min(can.len());
    (0..count).map(|i| can[i * can.len() / count]).collect()
}

/// After somebody, a car goes over open ground where that's much shorter, and doesn't otherwise. (Each
/// between two roads: from about here to about there.)
#[test]
fn it_goes_over_open_ground_after_somebody() {
    let (_, net) = gerach();
    let pace = Pace::new(&net, &CarSetup::named("vireo.1-6"), 0.96, 0.0);
    let ways = [
        (Vec2::new(3692.0, -806.0), Vec2::new(3653.0, -805.0)),
        (Vec2::new(2444.0, -4130.0), Vec2::new(2440.0, -4090.0)),
        (Vec2::new(4577.0, 86.0), Vec2::new(4551.0, 73.0)),
    ];
    let takes: Vec<u32> = (ways.iter())
        .map(|&(from, to)| {
            (0..net.takes.len() as u32)
                .filter(|&k| pace.takes_link(k).is_finite())
                .find(|&k| {
                    let [p, q] = net.over(k);
                    p.distance(from) < 8.0 && q.distance(to) < 8.0
                })
                .unwrap_or_else(|| panic!("no way over from {from} to {to}"))
        })
        .collect();
    in_parallel(&takes, |&k| {
        let (took, trouble, over) = by_link("vireo.1-6", k, true);
        let (round, _, went) = by_link("vireo.1-6", k, false);
        let at = net.over(k)[0];
        println!("{at:.0}: {took:.1?} s over it, {round:.1?} s round, {trouble:?}");
        assert!(over && !went, "over {over}, without {went} at {at}");
        let took = took.unwrap_or_else(|| panic!("not there from {at}: {trouble:?}"));
        assert!(took + 3.0 < round.unwrap_or(120.0), "{took} s at {at}");
    });
}

/// A van gets over where a low roadster would hang on its belly.
#[test]
fn a_low_car_takes_fewer_ways_over_open_ground() {
    let (_, net) = gerach();
    let takes = |trim: &str| {
        let pace = Pace::new(&net, &CarSetup::named(trim), 0.96, 0.0);
        (0..net.takes.len() as u32)
            .filter(|&k| pace.takes_link(k).is_finite())
            .count()
    };
    let (low, high) = (takes("shrike.3-7-tt"), takes("bothy.2-4-awd"));
    println!("{low} and {high} of {}", net.takes.len());
    assert!(low > 0 && low * 5 < high * 4, "{low} and {high}");
}

/// What it's after suddenly behind it on the Autobahn: it turns round and comes back against the
/// traffic, rather than going on to the next exit.
#[test]
fn it_turns_back_on_the_autobahn() {
    let jobs = [("vireo.1-6", 2), ("merrow.r80", 7), ("bothy.2-4-awd", 9)];
    in_parallel(&jobs, |&(trim, seed)| {
        let (took, trouble) = back_on_the_autobahn(trim, seed, 80.0, true);
        println!("{trim}: back after {took:.1?} s, {trouble:?}");
        assert!(took.is_some_and(|t| t < 50.0), "{trim}: {took:?}");
    });
}

/// Measuring: the links there are, and driving some of them (`LINKS`, `ROAM_CARS`), with and without.
#[test]
#[ignore = "measures: minutes"]
fn measure_links() {
    let var = |name: &str, or: &str| std::env::var(name).unwrap_or_else(|_| or.to_string());
    let (_, net) = gerach();
    let started = Instant::now();
    let mut why: std::collections::BTreeMap<&str, u32> = default();
    let found = super::super::super::links::looked(&net, |not| *why.entry(not).or_default() += 1);
    println!(
        "{} links in {:.1?}, {} ways of taking them; {:.0} m long on average, {:.0} m of it off the road, a hump of {:.2} m",
        found.len(),
        started.elapsed(),
        net.takes.len(),
        found.iter().map(|l| l.length).sum::<f32>() / found.len() as f32,
        found.iter().map(|l| l.off).sum::<f32>() / found.len() as f32,
        found.iter().map(|l| l.hump).sum::<f32>() / found.len() as f32,
    );
    println!("not linked: {why:?}");
    let count: usize = var("LINKS", "42").parse().unwrap();
    for trim in var("ROAM_CARS", &CARS.join(",")).split(',') {
        let pace = Pace::new(&net, &CarSetup::named(trim), 0.96, 0.0);
        let some = match std::env::var("LINK") {
            Ok(one) => vec![one.parse().unwrap()],
            Err(_) => some_links(&net, trim, count),
        };
        let went = in_parallel(&some, |&k| {
            (by_link(trim, k, true), by_link(trim, k, false))
        });
        for (k, ((took, trouble, over), (without, bad, _))) in some.iter().zip(&went) {
            let [p, q] = net.over(*k);
            println!(
                "  {trim} link {k} {p:.0} to {q:.0} ({:.1} s): {took:.1?} s{}, else {without:.1?}; {trouble:?} else {bad:?}",
                pace.takes_link(*k),
                if *over { " over it" } else { "" },
            );
        }
        let time = |t: &Option<f32>| t.unwrap_or(120.0);
        println!(
            "== {trim}: {:.1} s with, {:.1} s without; not there {} and {}, trouble {} and {}; {} of {} went over",
            went.iter().map(|w| time(&w.0.0)).sum::<f32>() / went.len() as f32,
            went.iter().map(|w| time(&w.1.0)).sum::<f32>() / went.len() as f32,
            went.iter().filter(|w| w.0.0.is_none()).count(),
            went.iter().filter(|w| w.1.0.is_none()).count(),
            went.iter().filter(|w| w.0.1.is_some()).count(),
            went.iter().filter(|w| w.1.1.is_some()).count(),
            went.iter().filter(|w| w.0.2).count(),
            went.len(),
        );
    }
}

/// At speed on a one-way road (the Autobahn) when what it's after is suddenly so far (m) behind it: how
/// long until it's there (s; none: not in two minutes), and what was wrong.
fn back_on_the_autobahn(
    trim: &str,
    seed: u64,
    behind: f32,
    after: bool,
) -> (Option<f32>, Option<String>) {
    let (terrain, net) = gerach();
    let mut dice = Dice(900 + seed);
    let begin = place(&net, &mut dice, |on, road| {
        road.oneway != 0
            && road.width > 6.0
            && net.graph.stretches[on.stretch as usize].length() > 700.0
            && {
                let length = net.graph.stretches[on.stretch as usize].length();
                (300.0..length - 300.0).contains(&on.s)
            }
    });
    let leg = [true, false]
        .map(|forward| Leg {
            stretch: begin.stretch,
            forward,
        })
        .into_iter()
        .find(|&leg| !net.wrong_way(leg))
        .unwrap();
    let on = |by: f32| {
        let s = begin.s + if leg.forward { by } else { -by };
        OnRoad { s, ..begin }
    };
    let at = standing_at(&net, on(-250.0), !leg.forward);
    let mut all = [Roamer::new(&terrain, &net, &Desk::here(), trim, at)];
    all[0].driver.is_after(after);
    let want = |at: Vec2| Some(Want::To { at, stop: false });
    all[0].driver.want(want(net.point(on(300.0))));
    let cost = &mut Cost::default();
    let there = net.point(begin);
    let mut time = drive(&terrain, &mut all, 40.0, cost, |_, all| {
        (all[0].at() - there).dot(net.way(leg, begin.s)) > behind
    });
    let turned = time;
    all[0].driver.want(want(there));
    while time < turned + 120.0 {
        step(&terrain, &mut all, time, cost);
        time += STEP;
        if all[0].at().distance(there) < 12.0 {
            return (Some(time - turned), all[0].trouble(20.0));
        }
    }
    (None, all[0].trouble(20.0))
}

/// Measuring: `back_on_the_autobahn` over many places, after somebody and not. `ROAM_CARS`,
/// `ROAM_SEEDS`.
#[test]
#[ignore = "measures: minutes"]
fn measure_back_on_the_autobahn() {
    let var = |name: &str, or: &str| std::env::var(name).unwrap_or_else(|_| or.to_string());
    let seeds: u64 = var("ROAM_SEEDS", "14").parse().unwrap();
    for trim in var("ROAM_CARS", &CARS.join(",")).split(',') {
        for after in [false, true] {
            let jobs: Vec<u64> = (0..seeds).collect();
            let went = in_parallel(&jobs, |&seed| back_on_the_autobahn(trim, seed, 80.0, after));
            for (seed, (took, trouble)) in went.iter().enumerate() {
                println!("  {trim} {seed} after {after}: {took:.1?} {trouble:?}");
            }
            println!(
                "== {trim}, after {after}: {:.1} s on average, {} of {} not back",
                went.iter().map(|w| w.0.unwrap_or(120.0)).sum::<f32>() / went.len() as f32,
                went.iter().filter(|w| w.0.is_none()).count(),
                went.len(),
            );
        }
    }
}
