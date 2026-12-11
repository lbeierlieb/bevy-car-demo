//! What the rigs sound like: their engines are diesels (`ExhaustSound::diesel`), clattering
//! over the exhaust's note.

use super::*;
use crate::audio::{EngineCharacter, EngineRun, ExhaustSound, render};
use crate::physics::drivetrain::fill_for;

/// An engine like `character` but petrol (no clatter).
fn petrol(character: EngineCharacter) -> EngineCharacter {
    EngineCharacter {
        exhaust: ExhaustSound {
            diesel: 0.0,
            ..character.exhaust
        },
        ..character
    }
}

/// A rig's engine at `rpm` and `load` (0..1), its turbo spun up as traffic's
/// (`Shifter::run`) roughly is, for `seconds`.
fn steady(
    character: &EngineCharacter,
    redline: f32,
    rpm: f32,
    load: f32,
    seconds: f32,
) -> Vec<EngineRun> {
    let spin = 0.75 * character.turbo_limit * (rpm / redline).min(1.0).sqrt();
    let run = EngineRun {
        running: true,
        rpm,
        fill: fill_for(load),
        turbo_speed: spin * (0.15 + 0.85 * load),
        ..EngineRun::default()
    };
    vec![run; (seconds * 60.0) as usize]
}

/// The root mean square of `frames` (both sides) after the first half second, and of
/// their second differences (a high-pass: what the clatter adds most).
fn levels(frames: &[(f32, f32)]) -> (f32, f32) {
    let frames = &frames[22_050..frames.len() - 22_050];
    let rms = |x: &mut dyn Iterator<Item = f32>| {
        let (sum, n) = x.fold((0.0, 0), |(s, n), v| (s + v * v, n + 1));
        (sum / n as f32).sqrt()
    };
    let all = rms(&mut frames.iter().flat_map(|&(l, r)| [l, r]));
    let high = rms(&mut frames.windows(3).map(|w| w[2].0 - 2.0 * w[1].0 + w[0].0));
    (all, high)
}

/// The lorry's and the tractor's diesels clatter: much more high-frequency sound than
/// the same engine as petrol, at idle and under load, but hardly louder in all, within
/// the limiter.
#[test]
fn rigs_clatter_as_diesels() {
    for (name, character, redline) in [
        ("lorry", lorry::ENGINE, 2100.0),
        ("tractor", tractor::ENGINE, 2300.0),
    ] {
        assert_eq!(character.exhaust.diesel, 1.0);
        for (rpm, load) in [(600.0, 0.0), (1300.0, 0.9), (1900.0, 0.3)] {
            let runs = steady(&character, redline, rpm, load, 2.0);
            let diesel = render(&character, &runs);
            let (all, high) = levels(&diesel);
            let (petrol_all, petrol_high) = levels(&render(&petrol(character), &runs));
            let peak = (diesel.iter()).fold(0.0f32, |p, &(l, r)| p.max(l.abs()).max(r.abs()));
            println!(
                "{name} at {rpm} rpm, load {load}: RMS {all:.4} ({petrol_all:.4} petrol), \
                 high {high:.4} ({petrol_high:.4}), peak {peak:.3}"
            );
            assert!(high > 10.0 * petrol_high, "{name}: {high} vs {petrol_high}");
            assert!(all < 1.1 * petrol_all, "{name}: {all} vs {petrol_all}");
            assert!(peak < 1.0);
        }
    }
}

/// Renders the lorry's and the tractor's engines to `<RIG_WAV>/<rig>.wav` (default
/// `rig-wav`), and the same engines as petrol (`<rig>-petrol.wav`), for listening: the
/// lorry idling, pulling away through two gears at full load, cruising at 1200 rpm, idling
/// again; the tractor idling, working a field at 1800 rpm, on the road at 2000 rpm.
#[test]
#[ignore]
fn write_rig_wavs() {
    let dir = std::env::var("RIG_WAV").unwrap_or("rig-wav".into());
    std::fs::create_dir_all(&dir).unwrap();
    let ramp =
        |character: &EngineCharacter, redline: f32, from: f32, to: f32, load: f32, seconds: f32| {
            let n = (seconds * 60.0) as usize;
            (0..n)
                .flat_map(|i| {
                    let rpm = from + (to - from) * i as f32 / n as f32;
                    steady(character, redline, rpm, load, 1.0 / 60.0)
                })
                .collect::<Vec<_>>()
        };
    let lorry = lorry::ENGINE;
    let mut lorry_runs = steady(&lorry, 2100.0, lorry::IDLE, 0.0, 3.0);
    lorry_runs.extend(ramp(&lorry, 2100.0, 700.0, 1800.0, 1.0, 4.0));
    lorry_runs.extend(ramp(&lorry, 2100.0, 1300.0, 1800.0, 1.0, 4.0));
    lorry_runs.extend(steady(&lorry, 2100.0, 1200.0, 0.35, 4.0));
    lorry_runs.extend(ramp(&lorry, 2100.0, 1200.0, lorry::IDLE, 0.0, 2.0));
    lorry_runs.extend(steady(&lorry, 2100.0, lorry::IDLE, 0.0, 2.0));
    let tractor = tractor::ENGINE;
    let mut tractor_runs = steady(&tractor, 2300.0, tractor::IDLE, 0.0, 3.0);
    tractor_runs.extend(ramp(&tractor, 2300.0, tractor::IDLE, 1800.0, 0.8, 2.0));
    tractor_runs.extend(steady(&tractor, 2300.0, 1800.0, 0.7, 4.0));
    tractor_runs.extend(steady(&tractor, 2300.0, 2000.0, 0.4, 4.0));
    tractor_runs.extend(steady(&tractor, 2300.0, tractor::IDLE, 0.0, 2.0));
    for (name, character, runs) in [
        ("lorry", lorry, lorry_runs),
        ("tractor", tractor, tractor_runs),
    ] {
        for (suffix, character) in [("", character), ("-petrol", petrol(character))] {
            let path = std::path::Path::new(&dir).join(format!("{name}{suffix}.wav"));
            crate::audio::write_heard(&path, &character, &runs);
            println!("{}", path.display());
        }
    }
}
