use super::*;

const HOUR: f64 = 3600.0;
const SEEDS: [u64; 4] = [1, 0x1234_5678_9abc_def0, 42, u64::MAX];

/// The kinds every `step` game seconds over `days` from day 0.
fn kinds(timeline: &Timeline, days: f64, step: f64) -> Vec<Kind> {
    let n = (days * DAY / step) as usize;
    (0..n)
        .map(|i| timeline.at(i as f64 * step).kind())
        .collect()
}

#[test]
#[ignore = "prints the moisture's and the fog level's spread, for setting the bands"]
fn moisture_spread() {
    let mut m = Vec::new();
    let mut f = Vec::new();
    for seed in SEEDS {
        let t = Timeline::world(seed);
        for i in 0..200_000 {
            let game = i as f64 * 300.0;
            m.push(t.moisture(game));
            f.push(t.fog_level(game));
        }
    }
    m.sort_by(f64::total_cmp);
    f.sort_by(f64::total_cmp);
    for q in [
        0.05, 0.1, 0.25, 0.4, 0.5, 0.6, 0.75, 0.8, 0.85, 0.9, 0.95, 0.97, 0.99,
    ] {
        let at = (q * m.len() as f64) as usize;
        println!("{q:.2}: moisture {:.3} fog {:.3}", m[at], f[at]);
    }
}

#[test]
fn rain_is_about_a_tenth_of_the_time_and_every_kind_comes() {
    for seed in SEEDS {
        let all = kinds(&Timeline::world(seed), 400.0, 120.0);
        let share = |f: &dyn Fn(Kind) -> bool| {
            all.iter().filter(|&&k| f(k)).count() as f64 / all.len() as f64
        };
        let rain = share(&|k| k.rains());
        assert!((0.07..0.13).contains(&rain), "seed {seed}: rain {rain:.3}");
        for kind in Kind::ALL {
            let s = share(&|k| k == kind);
            println!("seed {seed}: {:>10} {:.3}", kind.name(), s);
            assert!(s > 0.005, "seed {seed}: {} only {s:.4}", kind.name());
        }
        let fog = share(&|k| k == Kind::Fog);
        assert!((0.02..0.09).contains(&fog), "seed {seed}: fog {fog:.3}");
    }
}

#[test]
fn states_last_tens_of_minutes_and_rain_comes_out_of_overcast() {
    for seed in SEEDS {
        let all = kinds(&Timeline::world(seed), 200.0, 60.0);
        let mut runs = 0;
        for (i, pair) in all.windows(2).enumerate() {
            if pair[0] != pair[1] {
                runs += 1;
                // Rain begins only out of overcast (or the rain's own kinds), and steps
                // between the kinds of rain one at a time.
                if pair[1].rains() && !pair[0].rains() {
                    assert_eq!(pair[0], Kind::Overcast, "seed {seed} at minute {i}");
                }
                if pair[0].rains() && !pair[1].rains() {
                    assert_eq!(pair[1], Kind::Overcast, "seed {seed} at minute {i}");
                }
                assert!(
                    !(pair[0] == Kind::Drizzle && pair[1] == Kind::HeavyRain)
                        && !(pair[0] == Kind::HeavyRain && pair[1] == Kind::Drizzle),
                    "seed {seed} at minute {i}"
                );
            }
        }
        let mean = all.len() as f64 / (runs + 1) as f64;
        println!("seed {seed}: {runs} changes, a state lasts {mean:.0} game minutes on average");
        assert!(mean > 30.0, "seed {seed}: states last {mean:.0} min");
    }
}

#[test]
fn the_weather_changes_smoothly() {
    for seed in SEEDS {
        let t = Timeline::world(seed);
        let mut was = t.at(0.0);
        for i in 1..(100 * 24 * 60) {
            let now = t.at(i as f64 * 60.0);
            // At most this much in a game minute.
            assert!(
                (now.cover - was.cover).abs() < 0.05,
                "seed {seed} minute {i}: {was:?} {now:?}"
            );
            assert!(
                (now.rain - was.rain).abs() < 0.1,
                "seed {seed} minute {i}: {was:?} {now:?}"
            );
            assert!(
                (now.fog - was.fog).abs() < 0.15,
                "seed {seed} minute {i}: {was:?} {now:?}"
            );
            assert!(
                (now.temperature - was.temperature).abs() < 0.5,
                "seed {seed} minute {i}: {was:?} {now:?}"
            );
            if now.rain > 0.0 {
                assert!(now.cover > 0.99, "{now:?}");
            }
            was = now;
        }
    }
}

#[test]
fn the_temperature_follows_the_day_and_the_clouds() {
    for seed in SEEDS {
        let t = Timeline::world(seed);
        let days = 300;
        // The day's mean by hour, and the swing on clear and on overcast days.
        let mut by_hour = [0.0f64; 24];
        let (mut lowest, mut highest) = (f32::MAX, f32::MIN);
        for day in 0..days {
            for (h, mean) in by_hour.iter_mut().enumerate() {
                let c = t.at(day as f64 * DAY + h as f64 * HOUR);
                *mean += f64::from(c.temperature) / days as f64;
                lowest = lowest.min(c.temperature);
                highest = highest.max(c.temperature);
            }
        }
        let coolest = (0..24)
            .min_by(|&a, &b| by_hour[a].total_cmp(&by_hour[b]))
            .unwrap();
        let warmest = (0..24)
            .max_by(|&a, &b| by_hour[a].total_cmp(&by_hour[b]))
            .unwrap();
        println!("seed {seed}: coolest {coolest} h, warmest {warmest} h, {lowest}..{highest} °C");
        assert!(
            (4..=7).contains(&coolest),
            "seed {seed}: coolest at {coolest}"
        );
        assert!(
            (13..=16).contains(&warmest),
            "seed {seed}: warmest at {warmest}"
        );
        assert!(by_hour[warmest] - by_hour[coolest] > 6.0, "{by_hour:?}");
        assert!(lowest >= 8.0 && highest <= 28.0 && highest - lowest > 14.0);
    }
    // Clouds narrow the swing; rain and fog cool.
    let swing = |kind| {
        let t = Timeline {
            seed: 7,
            source: Source::Fixed(kind),
        };
        let (dawn, afternoon) = (t.at(5.5 * HOUR), t.at(15.0 * HOUR));
        (
            afternoon.temperature - dawn.temperature,
            afternoon.temperature,
        )
    };
    let (clear, clear_warmest) = swing(Kind::Clear);
    let (overcast, _) = swing(Kind::Overcast);
    let (_, rain_warmest) = swing(Kind::Rain);
    let (_, fog_warmest) = swing(Kind::Fog);
    assert!(
        clear > 1.8 * overcast && overcast > 3.0,
        "{clear} {overcast}"
    );
    assert!(
        rain_warmest < clear_warmest - 4.0,
        "{rain_warmest} {clear_warmest}"
    );
    assert!(
        fog_warmest < clear_warmest - 2.0,
        "{fog_warmest} {clear_warmest}"
    );
}

#[test]
fn a_fixed_source_holds_its_kind() {
    for kind in Kind::ALL {
        let t = Timeline {
            seed: 3,
            source: Source::Fixed(kind),
        };
        for h in 0..48 {
            assert_eq!(t.at(h as f64 * 1234.5).kind(), kind);
        }
        for hour in t.forecast(10.0 * HOUR) {
            assert_eq!(hour.kind, kind);
            assert_eq!(hour.rain_chance, if kind.rains() { 1.0 } else { 0.0 });
        }
    }
    assert!(Kind::Fog.held().2 > 0.0 && Kind::Rain.held().1 > 0.0);
    assert!(
        Timeline {
            seed: 0,
            source: Source::Fixed(Kind::Fog)
        }
        .at(0.0)
        .visibility()
            < 400.0
    );
}

#[test]
fn sources_and_kinds_parse() {
    assert_eq!(Source::parse("cycle"), Ok(Source::World));
    assert_eq!(
        Source::parse("Heavy-rain"),
        Ok(Source::Fixed(Kind::HeavyRain))
    );
    assert_eq!(
        Source::parse("heavy rain"),
        Ok(Source::Fixed(Kind::HeavyRain))
    );
    assert_eq!(Source::parse("fog"), Ok(Source::Fixed(Kind::Fog)));
    assert!(Source::parse("snow").is_err());
    for kind in Kind::ALL {
        assert_eq!(Kind::parse(kind.name()), Some(kind));
    }
}

#[test]
fn the_forecast_is_close_near_and_looser_further_ahead() {
    // How often the forecast's kind is the hour's true middle kind (or, for a rainy
    // forecast, rain somewhere in it), and its temperature's mean error, by lead.
    let mut right = [0usize; forecast::HOURS];
    let mut off = [0.0f64; forecast::HOURS];
    let mut rain_said = [(0usize, 0usize); 11];
    let mut n = 0;
    for seed in SEEDS {
        let t = Timeline::world(seed);
        for i in 0..4000 {
            let now = i as f64 * 1789.0;
            let hours = t.forecast(now);
            // The same forecast asked again.
            assert_eq!(hours, t.forecast(now));
            for (lead, hour) in hours.iter().enumerate() {
                assert!(hour.start > now && hour.start <= now + (lead + 1) as f64 * HOUR);
                let samples: Vec<_> = (0..4)
                    .map(|s| t.at(hour.start + HOUR * (s as f64 + 0.5) / 4.0))
                    .collect();
                let rained = samples.iter().any(|c| c.rain > 0.0);
                let truth = t.at(hour.start + 1800.0);
                if hour.kind == truth.kind() || (hour.kind.rains() && rained) {
                    right[lead] += 1;
                }
                off[lead] += f64::from((hour.temperature - truth.temperature).abs());
                let said = (hour.rain_chance * 10.0).round() as usize;
                rain_said[said].0 += 1;
                rain_said[said].1 += usize::from(rained);
            }
            n += 1;
        }
    }
    for lead in 0..forecast::HOURS {
        let share = right[lead] as f64 / n as f64;
        let error = off[lead] / n as f64;
        println!("{} h ahead: {share:.3} right, {error:.2} °C off", lead + 1);
    }
    assert!(right[0] as f64 / n as f64 > 0.9, "{right:?}");
    assert!(off[0] / (n as f64) < 0.3, "{off:?}");
    assert!(right[5] < right[0] && off[5] > off[0]);
    assert!(right[5] as f64 / n as f64 > 0.6, "{right:?}");
    // The chance of rain means something: never said, it rarely rains; said for sure,
    // it nearly always does.
    for (tenths, (said, rained)) in rain_said.iter().enumerate() {
        if *said > 0 {
            println!("{}0 %: said {said}, rained {rained}", tenths);
        }
    }
    let rate = |(said, rained): (usize, usize)| rained as f64 / said.max(1) as f64;
    assert!(rate(rain_said[0]) < 0.05, "{rain_said:?}");
    assert!(rate(rain_said[10]) > 0.85, "{rain_said:?}");
}

#[test]
fn told_the_weather_a_game_sees_the_servers() {
    let clock = GameClock::new(90.0, 17.0);
    let timeline = Timeline::world(99);
    // The server's time 5000 s, taken up at 12 s of ours.
    let told = Told::of(timeline, timeline, &clock, 5000.0);
    let known = Known::told(told, 12.0);
    assert_eq!((known.here, known.apart()), (timeline, None));
    for later in [0.0, 1.0, 300.0, 4000.0, 100_000.0] {
        let game = clock.game_seconds(5000.0 + later);
        assert!((known.game_seconds(12.0 + later) - game).abs() < 1e-6);
        assert!((known.server_clock.game_seconds(5000.0 + later) - game).abs() < 1e-6);
    }
    // Days on, it's still the same day count (not wrapped at midnight).
    assert!(known.game_seconds(12.0) > DAY);
    // On the wire and back.
    let bytes = crate::net::wire::encode(&told);
    assert_eq!(crate::net::wire::decode::<Told>(&bytes), Some(told));
    // In an event's round held in the rain: the world's timeline still, and the round's.
    let rain = Timeline {
        source: Source::Fixed(Kind::Rain),
        ..timeline
    };
    let known = Known::told(Told::of(timeline, rain, &clock, 5000.0), 12.0);
    assert_eq!((known.timeline, known.here), (timeline, rain));
    assert_eq!(known.apart(), Some(Kind::Rain));
}

/// A realm with a weather of its own reads that state, every other the world's very
/// timeline (an event's round on "current weather" too).
#[test]
fn a_realm_has_its_own_weather_or_the_worlds() {
    use crate::traffic::Realm;
    let world = Timeline::world(5);
    let mut realms = Realms::default();
    realms.set(Realm(3), Source::Fixed(Kind::HeavyRain));
    realms.set(Realm(4), Source::World);
    assert_eq!(realms.in_realm(Realm::NORMAL, world), world);
    assert_eq!(realms.in_realm(Realm(4), world), world);
    let rain = realms.in_realm(Realm(3), world);
    assert_eq!(rain.source, Source::Fixed(Kind::HeavyRain));
    // Soaked from the start.
    let afternoon = 15.0 * 3600.0;
    assert!(rain.wetness(afternoon) > 0.99);
    realms.set(Realm(3), Source::World);
    assert_eq!(realms.in_realm(Realm(3), world), world);
    assert!(realms.0.is_empty());
}

/// The hash of a long sweep of the weather and its forecasts, the same on every
/// platform: take the new one from the native run when the timeline changes.
const SWEEP: u64 = 0xe83b_43b9_e1c3_24bc;

fn sweep() -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut eat = |bits: u32| {
        for byte in bits.to_le_bytes() {
            hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
        }
    };
    for seed in SEEDS {
        let t = Timeline::world(seed);
        for i in 0..20_000 {
            let game = i as f64 * 913.7 + 0.25;
            let c = t.at(game);
            for v in [c.cover, c.rain, c.fog, c.temperature, c.visibility()] {
                eat(v.to_bits());
            }
            if i % 50 == 0 {
                for hour in t.forecast(game) {
                    eat(hour.temperature.to_bits());
                    eat(hour.rain_chance.to_bits());
                    eat(hour.kind as u32);
                }
            }
        }
    }
    hash
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn the_weather_has_the_same_bits_everywhere() {
    let hash = sweep();
    println!("weather: hash {hash:#018x}");
    assert_eq!(hash, SWEEP, "the weather differs: {hash:#018x}");
}

#[test]
fn roads_get_wet_in_the_rain_and_dry_after() {
    let mut rains = 0;
    for seed in SEEDS {
        let t = Timeline::world(seed);
        let minutes = (60.0 * DAY / 60.0) as usize;
        let (mut raining, mut dry_for) = (0, 0);
        let mut last = t.wetness(0.0);
        for i in 0..minutes {
            let game = i as f64 * 60.0;
            let (c, wet) = (t.at(game), t.wetness(game));
            assert!(
                (0.0..=1.0).contains(&wet),
                "seed {seed} at minute {i}: {wet}"
            );
            // No jumps: heavy rain soaks a road within minutes, but no quicker.
            assert!(
                (wet - last).abs() < 0.4,
                "seed {seed} at minute {i}: {last} to {wet}"
            );
            last = wet;
            raining = if c.rain >= RAIN { raining + 1 } else { 0 };
            dry_for = if c.rain > 0.0 { 0 } else { dry_for + 1 };
            // Half an hour of real rain soaks the road; three dry hours dry it.
            if raining == 30 {
                rains += 1;
                assert!(wet > 0.8, "seed {seed} at minute {i}: {wet}");
            }
            if dry_for >= 180 {
                assert!(wet < 0.05, "seed {seed} at minute {i}: {wet}");
            }
        }
    }
    assert!(rains > 10, "{rains} spells of rain");
}

#[test]
fn a_fixed_rain_soaks_the_road_and_a_dry_state_leaves_it_dry() {
    for (kind, wet) in [
        (Kind::Clear, 0.0..=0.0),
        (Kind::Fog, 0.0..=0.0),
        (Kind::Drizzle, 0.6..=0.8),
        (Kind::Rain, 0.95..=1.0),
        (Kind::HeavyRain, 0.99..=1.0),
    ] {
        let t = Timeline {
            seed: 3,
            source: Source::Fixed(kind),
        };
        for hour in [0.0, 5.0, 13.5, 100.0] {
            let w = t.wetness(hour * HOUR);
            assert!(wet.contains(&w), "{}: {w}", kind.name());
        }
    }
}

#[test]
fn a_climate_runs_on_with_its_steps_and_strays_from_the_servers() {
    let clock = GameClock::new(30.0, 8.0);
    let timeline = Timeline::world(9);
    let mut climate = Climate::of(timeline, &clock, 100.0);
    for _ in 0..120 {
        climate.run(1.0 / 120.0);
    }
    let server = Climate::of(timeline, &clock, 101.0);
    assert!((climate.game - server.game).abs() < 1e-3);
    assert!(!climate.strays(&server));
    assert!(climate.strays(&Climate::of(timeline, &clock, 104.0)));
    let other = Timeline {
        source: Source::Fixed(Kind::Rain),
        ..timeline
    };
    assert!(climate.strays(&Climate::of(other, &clock, 101.0)));
    let mut state = Vec::new();
    crate::snapshot::Snapshot::save(&climate, &mut state);
    let mut loaded = Climate::default();
    assert!(crate::snapshot::load(&mut loaded, &state));
    assert_eq!(loaded, climate);
}

/// The hash of a long sweep of the roads' wetness, the same on every platform: take the
/// new one from the native run when the wetness changes.
const WET_SWEEP: u64 = 0xe6c9_8cb6_625b_fe3e;

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn the_roads_wetness_has_the_same_bits_everywhere() {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for seed in SEEDS {
        let t = Timeline::world(seed);
        for i in 0..4_000 {
            let w = t.wetness(i as f64 * 1_733.3 + 0.5);
            for byte in w.to_bits().to_le_bytes() {
                hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
            }
        }
    }
    println!("wetness: hash {hash:#018x}");
    assert_eq!(hash, WET_SWEEP, "the wetness differs: {hash:#018x}");
}

#[test]
fn the_wetness_runs_on_across_its_cells() {
    let t = Timeline {
        seed: 5,
        source: Source::Fixed(Kind::Drizzle),
    };
    // The wetness at a cell's end is the next one's start.
    for seed in SEEDS {
        let t2 = Timeline::world(seed);
        for cell in 0..2_000 {
            let edge = cell as f64 * WET_CELL;
            let (a, b) = (t2.wetness(edge - 0.01), t2.wetness(edge + 0.01));
            // (Within what dried off from the cell dropped at the look-back's far end.)
            assert!((a - b).abs() < 5e-3, "seed {seed} cell {cell}: {a} {b}");
        }
    }
    assert!((t.wetness(0.0) - t.wetness(WET_CELL)).abs() < 1e-3);
}

#[test]
fn a_climate_carries_the_wetness_as_the_closed_form_has_it() {
    for seed in SEEDS {
        let t = Timeline::world(seed);
        // Two game days at a step of a game minute, as a car's steps would run it.
        let mut climate = Climate::at(t, 60.0, 0.0);
        let mut worst: f32 = 0.0;
        for _ in 0..2 * 24 * 60 {
            let wet = climate.now().1;
            worst = worst.max((wet - t.wetness(climate.game)).abs());
            climate.run(1.0);
        }
        // (Apart only by what the closed form's look-back drops.)
        assert!(worst < 5e-3, "seed {seed}: {worst}");
    }
}
