//! The water's sound where cars wade (from `wading::Wade`), ours and the cars around:
//! part of the effects' synth (`effects`), heard through the cabin from the driver's seat
//! as the car's other sounds.
//!
//! - **Splash**: a wheel going into the water. A burst of noise through a band that falls
//!   from bright to dull as the water sheet collapses (the "sploosh"), a low plunge under
//!   it, then bubbles ringing (each a short sine rising in pitch as it nears the surface,
//!   the way air bubbles sound) and drops falling back. Harder and longer with the speed
//!   and depth (`wading::splash`).
//! - **Rush**: while wading, water pushed aside and churned: two bands of noise (a low
//!   swash and a brighter hiss that rises with the speed), surging with the waves, and
//!   bubbles gurgling, as loud as the wake is strong (`wading::wake`).
//!
//! Other cars' are placed as their engines (`placed`): panned from the camera, quieter
//! with distance. The game publishes targets (`Cues`); the synth glides to them.

use std::f32::consts::{PI, TAU};
use std::sync::atomic::{AtomicU32, Ordering};

use bevy::prelude::*;

use super::placing::Reach;
use super::{Resonator, SAMPLE_RATE, read, store};
use crate::wading::{Wade, wake};

/// The rush of this many wading cars at once (the nearest), and splashes sounding at once.
pub(super) const SLOTS: usize = 3;
const SPLASHES: usize = 6;
/// Wading cars farther than this (m) aren't heard.
const HEARD: f32 = 80.0;
/// As loud as our own car within this (m), falling with the distance beyond.
const NEAR: f32 = 6.0;
const REACH: Reach = Reach {
    near: NEAR,
    range: HEARD,
};
/// Fewer and quieter: no splash under this strength (after the distance).
const LEAST_SPLASH: f32 = 0.02;

/// The splash's levels: the noise burst, the plunge, the bubbles and drops.
const SPLASH: f32 = 0.11;
const PLUNGE: f32 = 0.2;
const BUBBLE: f32 = 0.09;
/// The splash's band falls from the first (Hz) to the second over `FALL` (s); its Q.
const SPLASH_BAND: (f32, f32) = (2400.0, 450.0);
const FALL: f32 = 0.22;
const SPLASH_Q: f32 = 0.9;
/// How long the burst dies over (s): the first for a light one, plus the second for a
/// full one.
const SPLASH_DIE: (f32, f32) = (0.05, 0.2);
/// The plunge: a sine gliding down from the first to the second (Hz), dying over the third
/// (s).
const PLUNGE_PITCH: (f32, f32, f32) = (150.0, 55.0, 0.08);
/// Bubbles after a splash: up to this many, within this long (s) of it.
const BUBBLES: usize = 12;
const BUBBLING: f32 = 0.6;
/// A bubble's pitch (Hz: from the first to the second, lower for big splashes), how
/// much it rises over its life (of its pitch), how long it rings (s).
const BUBBLE_PITCH: (f32, f32) = (500.0, 2600.0);
const BUBBLE_RISE: f32 = 0.5;
const BUBBLE_RING: (f32, f32) = (0.012, 0.045);

/// The rush's level at a full wake, and its bands (Hz, Q): the swash, and the hiss from
/// the first pitch standing to the second at `HISS_SPEED` m/s.
const RUSH: f32 = 0.08;
const SWASH: (f32, f32) = (380.0, 0.8);
const HISS: (f32, f32, f32) = (1400.0, 3200.0, 0.7);
const HISS_SPEED: f32 = 12.0;
/// Surging: a random walk this fast (Hz) moving the level this much (share).
const SURGE: (f32, f32) = (2.5, 0.55);
/// Gurgling bubbles a second at a full wake.
const GURGLE: f32 = 25.0;
/// How quickly the rush follows (s).
const RUSH_GLIDE: f32 = 0.12;

/// Targets the game sets and the voice reads (f32 bits in atomics; see `mixer`).
#[derive(Default)]
pub(super) struct Cues {
    /// Per slot: the rush's level (0..1.5), the speed (m/s), pan and volume.
    rush: [[AtomicU32; 4]; SLOTS],
    /// Splashes asked for, round the slots: a counter (above the lowest 16 bits), the
    /// strength (8 bits) and the pan (8 bits).
    splash: [AtomicU32; SPLASHES],
    next: AtomicU32,
}

super::mixer::words!(Cues: rush, splash, next);

impl Cues {
    fn set_rush(&self, slot: usize, level: f32, speed: f32, pan: f32, volume: f32) {
        for (atomic, value) in self.rush[slot].iter().zip([level, speed, pan, volume]) {
            store(atomic, value);
        }
    }

    /// A splash of `strength` (0..1, the distance's volume in it) from `pan` (-1..1).
    fn splash(&self, strength: f32, pan: f32) {
        let slot = self.next.fetch_add(1, Ordering::Relaxed) as usize % SPLASHES;
        let atomic = &self.splash[slot];
        let strength = (strength.clamp(0.0, 1.0) * 255.0).round() as u32;
        let pan = ((pan.clamp(-1.0, 1.0) + 1.0) * 127.5).round() as u32;
        let count = (atomic.load(Ordering::Relaxed) >> 16).wrapping_add(1);
        atomic.store(count << 16 | strength << 8 | pan, Ordering::Relaxed);
    }

    fn silence(&self) {
        for slot in 0..SLOTS {
            self.set_rush(slot, 0.0, 0.0, 0.0, 0.0);
        }
    }
}

/// How loud the water around a wading car is (0..1.33): its wheels' wakes, the
/// slow end a little louder than they are.
fn rush(wade: &Wade) -> f32 {
    let speed = wade.speed();
    let wheels: f32 = wade.wheels.iter().map(|w| wake(speed, w.depth)).sum();
    (wheels / 4.0).min(1.5).powf(0.7)
}

/// How loud a sound is from `distance` (m) away.
fn volume(distance: f32) -> f32 {
    REACH.volume(distance)
}

/// The wading cars heard from the camera: their splashes and the nearest few's rush.
pub(super) fn cue(
    effects: Res<super::effects::Effects>,
    cameras: Query<&GlobalTransform, crate::mirrors::MainView>,
    cars: Query<(&Wade, &GlobalTransform)>,
) {
    let cues = effects.water();
    let Ok(camera) = cameras.single() else {
        cues.silence();
        return;
    };
    let (ear, right) = (camera.translation(), camera.right());
    let mut heard: Vec<(f32, f32, f32, f32)> = Vec::new();
    for (wade, transform) in &cars {
        let at = transform.translation();
        let distance = at.distance(ear);
        if distance > HEARD || !wade.wading() {
            continue;
        }
        let volume = volume(distance);
        for wheel in &wade.wheels {
            let strength = wheel.splash * volume;
            if strength > LEAST_SPLASH {
                cues.splash(strength, 0.6 * super::pan(wheel.at - ear, right));
            }
        }
        let level = rush(wade);
        if level > 0.0 {
            heard.push((
                distance,
                level,
                wade.speed(),
                0.6 * super::pan(at - ear, right),
            ));
        }
    }
    heard.sort_by(|a, b| a.0.total_cmp(&b.0));
    for slot in 0..SLOTS {
        match heard.get(slot) {
            Some(&(distance, level, speed, pan)) => {
                cues.set_rush(slot, level, speed, pan, volume(distance));
            }
            None => cues.set_rush(slot, 0.0, 0.0, 0.0, 0.0),
        }
    }
}

/// A bubble ringing: a sine rising in pitch, dying away.
#[derive(Clone, Copy, Default)]
struct Bubble {
    /// Seconds until it starts (counting down), then its age.
    wait: f32,
    age: f32,
    pitch: f32,
    ring: f32,
    level: f32,
    phase: f32,
    playing: bool,
}

impl Bubble {
    fn next(&mut self, dt: f32) -> f32 {
        if !self.playing {
            return 0.0;
        }
        if self.wait > 0.0 {
            self.wait -= dt;
            return 0.0;
        }
        self.age += dt;
        let pitch = self.pitch * (1.0 + BUBBLE_RISE * self.age / self.ring);
        self.phase = (self.phase + pitch * dt).fract();
        let envelope = (self.age / 0.002).min(1.0) * (-self.age / self.ring).exp();
        if self.age > 6.0 * self.ring {
            self.playing = false;
        }
        self.level * envelope * (TAU * self.phase).sin()
    }
}

/// One splash sounding.
#[derive(Clone, Copy, Default)]
struct Splash {
    playing: bool,
    age: f32,
    strength: f32,
    pan: f32,
    band: Resonator,
    /// The band's gain back to an RMS of 1, retuned every few samples.
    gain: f32,
    plunge: f32,
    bubbles: [Bubble; BUBBLES],
}

/// One wading car's rush.
#[derive(Clone, Copy, Default)]
struct Rush {
    level: f32,
    speed: f32,
    pan: f32,
    swash: Resonator,
    hiss: Resonator,
    /// The hiss's tuning (Hz) and gains back to an RMS of 1.
    tuned: f32,
    gains: [f32; 2],
    surge: f32,
    bubbles: [Bubble; 4],
}

/// A band-pass's gain that brings white noise (-1..1) through it back to an RMS of 1 (as
/// the squeal's).
fn band_gain(frequency: f32, q: f32) -> f32 {
    3f32.sqrt() / (PI * frequency / (q * SAMPLE_RATE as f32)).sqrt()
}

/// The water's synth: the splashes and the rushes, in stereo.
pub(super) struct WaterVoice {
    splashes: [Splash; SPLASHES],
    rushes: [Rush; SLOTS],
    /// The last splash counters seen.
    seen: [u32; SPLASHES],
    seed: u32,
    /// Samples since the splashes' bands were last retuned.
    tick: u32,
}

impl WaterVoice {
    pub(super) fn new(cues: &Cues) -> Self {
        let mut rushes = [Rush::default(); SLOTS];
        for rush in &mut rushes {
            rush.swash.tune(SWASH.0, SWASH.1);
            rush.gains[0] = band_gain(SWASH.0, SWASH.1);
        }
        Self {
            splashes: [Splash::default(); SPLASHES],
            rushes,
            seen: cues.splash.each_ref().map(|a| a.load(Ordering::Relaxed)),
            seed: 0x2545_f491,
            tick: 0,
        }
    }

    /// Uniform noise from -1 to 1 (xorshift).
    fn noise(&mut self) -> f32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        self.seed as f32 / u32::MAX as f32 * 2.0 - 1.0
    }

    fn uniform(&mut self) -> f32 {
        0.5 + 0.5 * self.noise()
    }

    /// Starts a splash (in the quietest slot if all are sounding).
    fn start(&mut self, strength: f32, pan: f32) {
        let slot = (0..SPLASHES)
            .find(|&i| !self.splashes[i].playing)
            .unwrap_or_else(|| {
                (0..SPLASHES)
                    .min_by(|&a, &b| {
                        let left = |s: &Splash| s.strength * (-s.age / 0.2).exp();
                        left(&self.splashes[a]).total_cmp(&left(&self.splashes[b]))
                    })
                    .unwrap_or(0)
            });
        let mut bubbles = [Bubble::default(); BUBBLES];
        let count = (3.0 + (BUBBLES - 3) as f32 * strength).round() as usize;
        for bubble in bubbles.iter_mut().take(count) {
            // Big splashes make bigger (lower) bubbles; the drops falling back are higher
            // and shorter.
            let drop = self.uniform() < 0.3;
            let low = BUBBLE_PITCH.0 * (1.0 - 0.3 * strength);
            let pitch = low + (BUBBLE_PITCH.1 - low) * self.uniform();
            *bubble = Bubble {
                wait: 0.02 + BUBBLING * (0.3 + 0.7 * strength) * self.uniform().powf(1.5),
                age: 0.0,
                pitch: if drop { 1.8 * pitch } else { pitch },
                ring: BUBBLE_RING.0
                    + (BUBBLE_RING.1 - BUBBLE_RING.0)
                        * self.uniform()
                        * if drop { 0.3 } else { 1.0 },
                level: BUBBLE * (0.4 + 0.6 * self.uniform()),
                phase: 0.0,
                playing: true,
            };
        }
        let mut band = Resonator::default();
        band.tune(SPLASH_BAND.0, SPLASH_Q);
        self.splashes[slot] = Splash {
            playing: true,
            age: 0.0,
            strength,
            pan,
            band,
            gain: band_gain(SPLASH_BAND.0, SPLASH_Q),
            plunge: 0.0,
            bubbles,
        };
    }

    /// Advances by one sample, returning the left and right outputs.
    pub(super) fn frame(&mut self, cues: &Cues) -> (f32, f32) {
        let rate = SAMPLE_RATE as f32;
        let dt = 1.0 / rate;
        for slot in 0..SPLASHES {
            let value = cues.splash[slot].load(Ordering::Relaxed);
            if value != self.seen[slot] {
                self.seen[slot] = value;
                let strength = ((value >> 8) & 0xff) as f32 / 255.0;
                let pan = (value & 0xff) as f32 / 127.5 - 1.0;
                self.start(strength, pan);
            }
        }
        self.tick = (self.tick + 1) % 32;
        let retune = self.tick == 0;
        let (mut left, mut right) = (0.0, 0.0);
        let mut place = |out: f32, pan: f32| {
            let angle = (pan.clamp(-1.0, 1.0) + 1.0) * PI / 4.0;
            left += out * angle.cos() * 2f32.sqrt();
            right += out * angle.sin() * 2f32.sqrt();
        };

        for i in 0..SPLASHES {
            if !self.splashes[i].playing {
                continue;
            }
            let noise = self.noise();
            let splash = &mut self.splashes[i];
            splash.age += dt;
            let s = splash.strength;
            let t = splash.age;
            if retune {
                let fall = (t / FALL).min(1.0);
                let frequency = SPLASH_BAND.0 * (SPLASH_BAND.1 / SPLASH_BAND.0).powf(fall);
                splash.band.tune(frequency, SPLASH_Q);
                splash.gain = band_gain(frequency, SPLASH_Q);
            }
            let die = SPLASH_DIE.0 + SPLASH_DIE.1 * s;
            let burst = (t / 0.004).min(1.0) * (-t / die).exp();
            let sheet = SPLASH * burst * splash.gain * splash.band.process(noise);
            let plunge_pitch =
                PLUNGE_PITCH.1 + (PLUNGE_PITCH.0 - PLUNGE_PITCH.1) * (-t / 0.05).exp();
            splash.plunge = (splash.plunge + plunge_pitch * dt).fract();
            let plunge = PLUNGE
                * s
                * (t / 0.003).min(1.0)
                * (-t / PLUNGE_PITCH.2).exp()
                * (TAU * splash.plunge).sin();
            let mut bubbles = 0.0;
            for bubble in &mut splash.bubbles {
                bubbles += bubble.next(dt);
            }
            let out = s.sqrt() * (sheet + plunge + bubbles);
            let pan = splash.pan;
            if t > 0.3 + BUBBLING && splash.bubbles.iter().all(|b| !b.playing) {
                splash.playing = false;
            }
            place(out, pan);
        }

        for slot in 0..SLOTS {
            let [level, speed, pan, volume] = cues.rush[slot].each_ref().map(read);
            let target = level.clamp(0.0, 1.5) * volume.clamp(0.0, 1.0);
            let walk = self.noise();
            let excitation = self.noise();
            let gurgle = self.uniform();
            let pitch = self.uniform();
            let rush = &mut self.rushes[slot];
            if rush.level < 1e-4 {
                rush.pan = pan;
                rush.speed = speed;
            }
            let share = (dt / RUSH_GLIDE).min(1.0);
            rush.level += (target - rush.level) * share;
            rush.pan += (pan.clamp(-1.0, 1.0) - rush.pan) * share;
            rush.speed += (speed.max(0.0) - rush.speed) * share;
            let bright = (rush.speed / HISS_SPEED).clamp(0.0, 1.0);
            if rush.level < 1e-4 && target < 1e-4 {
                rush.level = 0.0;
                continue;
            }
            let hiss_pitch = HISS.0 + (HISS.1 - HISS.0) * bright;
            if (hiss_pitch / rush.tuned.max(1.0) - 1.0).abs() > 0.02 {
                rush.hiss.tune(hiss_pitch, HISS.2);
                rush.gains[1] = band_gain(hiss_pitch, HISS.2);
                rush.tuned = hiss_pitch;
            }
            rush.surge += (walk * 3.0 - rush.surge) * TAU * SURGE.0 / rate;
            let surge = (1.0 + SURGE.1 * rush.surge.clamp(-1.0, 1.0)).max(0.0);
            let swash = rush.gains[0] * rush.swash.process(excitation);
            let hiss = rush.gains[1] * rush.hiss.process(excitation);
            // Gurgling: now and then a bubble, more the stronger it rushes.
            if gurgle < GURGLE * rush.level * dt
                && let Some(bubble) = rush.bubbles.iter_mut().find(|b| !b.playing)
            {
                let low = BUBBLE_PITCH.0;
                *bubble = Bubble {
                    wait: 0.0,
                    age: 0.0,
                    pitch: low + (BUBBLE_PITCH.1 - low) * pitch,
                    ring: BUBBLE_RING.0 + (BUBBLE_RING.1 - BUBBLE_RING.0) * pitch,
                    level: 0.6 * BUBBLE,
                    phase: 0.0,
                    playing: true,
                };
            }
            let mut bubbles = 0.0;
            for bubble in &mut rush.bubbles {
                bubbles += bubble.next(dt);
            }
            let water = (1.0 - 0.5 * bright) * swash + (0.3 + 0.7 * bright) * hiss;
            let out = RUSH * rush.level * (surge * water + bubbles);
            let pan = rush.pan;
            place(out, pan);
        }
        (left, right)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wading(speed: f32, depth: f32) -> Wade {
        Wade::wading_at(speed, depth)
    }

    fn run(voice: &mut WaterVoice, cues: &Cues, seconds: f32) -> (f32, f32) {
        let samples = (seconds * SAMPLE_RATE as f32) as usize;
        let (mut sum, mut peak) = (0.0, 0.0f32);
        for _ in 0..samples {
            let (left, right) = voice.frame(cues);
            assert!(left.is_finite() && right.is_finite());
            sum += left * left + right * right;
            peak = peak.max(left.abs()).max(right.abs());
        }
        ((sum / (2 * samples) as f32).sqrt(), peak)
    }

    #[test]
    fn a_splash_sounds_once_harder_the_stronger_and_dies() {
        let cues = Cues::default();
        let mut voice = WaterVoice::new(&cues);
        assert_eq!(run(&mut voice, &cues, 0.3).1, 0.0);
        cues.splash(0.2, 0.0);
        let (light, _) = run(&mut voice, &cues, 0.5);
        assert!(light > 0.005, "{light}");
        run(&mut voice, &cues, 1.5);
        assert!(voice.splashes.iter().all(|s| !s.playing));
        assert!(run(&mut voice, &cues, 0.2).1 < 1e-3);
        cues.splash(1.0, 0.0);
        let (hard, peak) = run(&mut voice, &cues, 0.5);
        assert!(hard > 2.0 * light && peak < 1.2, "{light} {hard} {peak}");
        // From the side it's on.
        run(&mut voice, &cues, 2.0);
        cues.splash(1.0, 1.0);
        let (mut l, mut r) = (0.0f32, 0.0f32);
        for _ in 0..SAMPLE_RATE / 2 {
            let (a, b) = voice.frame(&cues);
            l = l.max(a.abs());
            r = r.max(b.abs());
        }
        assert!(l < 0.01 * r, "{l} {r}");
        // More at once than it plays is fine.
        for i in 0..20 {
            cues.splash(i as f32 / 20.0, 0.0);
            run(&mut voice, &cues, 0.005);
        }
        run(&mut voice, &cues, 2.0);
        assert!(run(&mut voice, &cues, 0.2).1 < 1e-3);
    }

    #[test]
    fn the_water_rushes_louder_the_faster_and_deeper() {
        let cues = Cues::default();
        let mut voice = WaterVoice::new(&cues);
        let level = |voice: &mut WaterVoice, speed: f32, depth: f32| {
            cues.set_rush(0, rush(&wading(speed, depth)), speed, 0.0, 1.0);
            run(voice, &cues, 0.5);
            run(voice, &cues, 1.0).0
        };
        let slow = level(&mut voice, 2.0, 0.2);
        let fast = level(&mut voice, 8.0, 0.2);
        let deep = level(&mut voice, 8.0, 0.45);
        assert!(
            slow > 0.002 && fast > 1.5 * slow && deep > 1.2 * fast,
            "{slow} {fast} {deep}"
        );
        assert!(level(&mut voice, 8.0, 0.0) < 0.02 * deep);
        // Further away, quieter.
        assert!(volume(30.0) < 0.25 && volume(3.0) == 1.0 && volume(HEARD) == 0.0);
    }

    /// Writes the water's sounds to `WATER_WAV` (a 16-bit stereo WAV), for listening:
    /// splashes from a slow roll-in to a fast plunge, then wading slowly, at speed and
    /// deep, as heard from the chase camera.
    #[test]
    #[ignore]
    fn write_water_wav() {
        let path = std::env::var("WATER_WAV").unwrap_or("water.wav".into());
        let cues = Cues::default();
        let mut voice = WaterVoice::new(&cues);
        let mut frames = Vec::new();
        let mut play = |voice: &mut WaterVoice, seconds: f32| {
            frames.extend((0..(seconds * SAMPLE_RATE as f32) as usize).map(|_| voice.frame(&cues)));
        };
        play(&mut voice, 0.3);
        for (speed, depth) in [(2.0, 0.1), (6.0, 0.2), (12.0, 0.3), (16.0, 0.5)] {
            let strength = crate::wading::splash(speed, depth);
            // The front wheels, then the rear ones a moment later.
            cues.splash(strength, -0.3);
            cues.splash(strength, 0.3);
            play(&mut voice, 2.5 / speed);
            cues.splash(0.8 * strength, -0.3);
            cues.splash(0.8 * strength, 0.3);
            play(&mut voice, 1.6);
        }
        for (speed, depth) in [(2.0, 0.15), (6.0, 0.2), (12.0, 0.3), (8.0, 0.5)] {
            cues.set_rush(0, rush(&wading(speed, depth)), speed, 0.0, 1.0);
            play(&mut voice, 2.5);
        }
        cues.set_rush(0, 0.0, 0.0, 0.0, 1.0);
        play(&mut voice, 0.8);
        // Through a stream at speed: in with a splash, the rush, out.
        cues.splash(crate::wading::splash(10.0, 0.3), 0.0);
        cues.set_rush(0, rush(&wading(10.0, 0.3)), 10.0, 0.0, 1.0);
        play(&mut voice, 1.5);
        cues.set_rush(0, 0.0, 0.0, 0.0, 1.0);
        play(&mut voice, 1.0);
        crate::audio::write_wav(path, &frames);
    }
}
