//! Engine sound for the active car and the cars around it, synthesised sample by sample from its exhaust pulses.
//! Each firing sends a pulse down its bank's exhaust; the engine's layout says how many
//! there are in a cycle and which bank each goes down. A cross-plane V8 fires each bank at
//! uneven intervals (the burble), a flat four's unequal headers bunch its pulses up in
//! pairs (the boxer rumble), an odd-fire V10 fires 54° and 90° apart in turn (each bank
//! evenly, the two out of step), and the others fire evenly, the more cylinders the smoother.
//! The pulses run through the header, the front pipe and the tailpipe, each a delay line
//! ringing a series of resonances (a wave to the far end and back, partly reflected), which
//! the engine's orders sweep through as it revs, so its harmonics swell and fade; then
//! they ring a few broad resonances of the exhaust, with a little combustion noise on top. Two banks with an
//! exhaust each are panned apart.
//!
//! The exhaust hardware colours it: the silencer and the catalyst take out level and the
//! higher resonances (a straight pipe is loud and rasping), a bigger bore rings a little
//! deeper and louder, the header primaries add a resonance of their own (short ones ring
//! higher), and a turbine in the way smears the pulses and quietens them. A turbo whistles
//! with its shaft speed, louder as it spools under load. When the throttle shuts on boost
//! its diverter valve lets the boost out: a recirculating one (every factory turbo's) with
//! a quiet, dull whoosh heard mostly from inside, a vented blow-off valve with a loud hiss,
//! both as loud as the air they let out; without one the compressor surges, fluttering.
//! A dead cylinder misses its firings; a dog box's ignition cut cracks in the exhaust, and
//! a carburettor pops there on the overrun. A diesel (traffic's rigs) knocks at each
//! firing, a clatter from the block over the exhaust's note.
//!
//! The cars around (other players' and traffic) are heard too, the nearest few within
//! 150 m, each its own sound: one source panned to where it is from the camera, quieter
//! and duller further away, shifted by the Doppler effect as it closes in or pulls away.
//! What their engines do comes with their latest state (on a server, a network delay
//! late, as real sound is late by its travel), never predicted.
//!
//! The game only publishes targets (engine speed, load, volume, the exhaust, turbo speed);
//! the synth glides towards them every sample, so nothing steps audibly.

use std::f32::consts::{PI, TAU};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use bevy::prelude::*;

use crate::camera::ChaseCamera;
use crate::car::Car;
use crate::looks::{Looks, Motion, Rig};
use crate::physics::drivetrain::{Drivetrain, EngineSetup, firing_load};
use crate::physics::engine::families::{Layout, relative_size};
use crate::physics::engine::hardware::EngineHardware;

pub(crate) mod ambience;
mod approx;
pub mod effects;
mod flats;
mod heli;
mod hiss;
mod horns;
mod mixer;
mod output;
mod paths;
mod placing;
mod rocket;
mod rush;
pub(crate) mod sting;
mod water;
#[cfg(target_arch = "wasm32")]
pub mod web;

use placing::Reach;

const SAMPLE_RATE: u32 = 44_100;
/// Samples between the engines' and the effects' reads of what changes slowly (the
/// listener's cabin, the exhaust's parts), and the coefficients worked out from them, held
/// through the block.
const BLOCK: u32 = 32;
/// A cross-plane V8's firing order 1-8-4-3-6-5-7-2, 90° of crank apart, with the odd
/// cylinders on the left bank (0): each bank fires at 90°, 180°, 270° and 180° intervals.
const CROSS_PLANE: [u8; 8] = [0, 1, 1, 0, 1, 0, 0, 1];
/// Banks firing in turn, as in every other engine with two.
const ALTERNATING: [u8; 12] = [0, 1, 0, 1, 0, 1, 0, 1, 0, 1, 0, 1];
/// A flat four fires both cylinders of a bank one after the other.
const BOXER: [u8; 4] = [0, 0, 1, 1];
const ONE_BANK: [u8; 6] = [0; 6];
/// How late each firing comes after its even place, in firing intervals: an odd-fire
/// V10's right bank fires 90° of crank after the left and the left 54° after the right
/// (1.25 and 0.75 of the even 72°).
const ODD_FIRE_V10: [f32; 10] = [0.0, 0.25, 0.0, 0.25, 0.0, 0.25, 0.0, 0.25, 0.0, 0.25];
const EVEN: [f32; 12] = [0.0; 12];

/// How a layout sounds.
struct Sound {
    /// The bank each firing of a cycle (two revolutions) goes down, evenly spaced but for
    /// `late`.
    banks: &'static [u8],
    /// How late each firing comes after its even place, in firing intervals (0 to 1).
    late: &'static [f32],
    /// The banks have an exhaust each (panned apart), rather than joining into one.
    dual: bool,
    /// Any firing goes down the second bank (else it's silent, and not run).
    two: bool,
    /// The exhaust's resonances relative to the big V8's: smaller, shorter pipes ring
    /// higher.
    pipes: f32,
    /// How much later the second bank's pulses arrive (seconds), through longer pipes.
    delay: f32,
}

fn sound(layout: Layout) -> Sound {
    let (banks, dual, pipes, delay): (&[u8], _, _, _) = match layout {
        Layout::Inline3 => (&ONE_BANK[..3], false, 1.3, 0.0),
        Layout::Inline4 => (&ONE_BANK[..4], false, 1.2, 0.0),
        // Unequal headers into one exhaust.
        Layout::Flat4 => (&BOXER, false, 1.0, 0.004),
        Layout::Inline6 => (&ONE_BANK, false, 1.25, 0.0),
        Layout::Flat6 => (&ALTERNATING[..6], true, 1.3, RIGHT_DELAY),
        Layout::V6 => (&ALTERNATING[..6], true, 1.15, RIGHT_DELAY),
        Layout::V8 => (&CROSS_PLANE, true, 1.0, RIGHT_DELAY),
        Layout::FlatPlaneV8 => (&ALTERNATING[..8], true, 1.4, RIGHT_DELAY),
        Layout::V10 => (&ALTERNATING[..10], true, 1.5, RIGHT_DELAY),
        Layout::V12 => (&ALTERNATING, true, 1.55, RIGHT_DELAY),
        Layout::OddFireV10 => (&ALTERNATING[..10], true, 1.3, RIGHT_DELAY),
    };
    let late: &[f32] = match layout {
        Layout::OddFireV10 => &ODD_FIRE_V10,
        _ => &EVEN[..banks.len()],
    };
    Sound {
        banks,
        late,
        dual,
        two: banks.contains(&1),
        pipes,
        delay,
    }
}
/// Time constants of the glide towards new targets.
const GLIDE: f32 = 0.05;
const LOAD_GLIDE: f32 = 0.02;
/// An exhaust pulse in crank degrees: the blowdown rises quickly as the valve opens, then
/// falls more slowly. So it's long at idle (full, round) and short near the redline. The
/// rise is a sharp front at full throttle, the flow through the opening valve choked by
/// the cylinder's pressure, and that front is what carries the upper harmonics.
const PULSE_RISE: f32 = 20.0;
const PULSE_SHARP: f32 = 4.0;
const PULSE_FALL: f32 = 70.0;
/// Shortest the rise may get (seconds), a few samples.
const PULSE_SHORTEST: f32 = 0.00012;
/// How fast the combustion noise after a pulse dies (seconds).
const NOISE_DECAY: f32 = 0.004;
/// Random variation of each firing's strength, from cycle to cycle: most at idle, where
/// combustion is least steady, least at full throttle.
const JITTER_IDLE: f32 = 0.15;
const JITTER_LOAD: f32 = 0.05;
/// Each cylinder's own character, the same every cycle (filling, runner and header
/// lengths differ a little): its pulse's strength, and how late it arrives, in firing
/// intervals. Repeating once a cycle, it's what gives the half orders (the lope).
const CYLINDER_STRENGTH: f32 = 0.12;
const CYLINDER_LATE: f32 = 0.04;
/// Per cylinder in firing order, -1 to 1 (made up, fixed, so every engine of a layout
/// sounds the same).
const CYLINDERS: [(f32, f32); 12] = [
    (0.6, -0.3),
    (-0.9, 0.5),
    (0.2, 0.9),
    (-0.3, -0.8),
    (1.0, 0.1),
    (-0.5, -0.4),
    (0.4, 0.7),
    (-0.1, -1.0),
    (0.8, 0.3),
    (-0.7, -0.1),
    (0.1, 0.6),
    (-0.2, -0.6),
];
/// Exhaust resonances: frequency (Hz), Q, gain off throttle and at full throttle. Load
/// brings out the higher ones (a harder, rasping note).
const RESONANCES: [(f32, f32, f32, f32); 4] = [
    (95.0, 1.0, 1.0, 1.3),
    (240.0, 2.0, 0.35, 0.8),
    (620.0, 2.5, 0.1, 0.45),
    (1800.0, 1.5, 0.02, 0.15),
];
/// The right bank's pipes are a little shorter, so its resonances sit higher, and its
/// pulses arrive later (seconds; a longer way round to the tail pipe). With two identical
/// banks their sum (what a mono speaker plays) would be an even pulse train, without the
/// burble.
const RIGHT_PIPES: f32 = 1.15;
const RIGHT_DELAY: f32 = 0.001;
/// Share of each bank that reaches the other ear.
const CROSSFEED: f32 = 0.5;
/// A cylinder of this size (m³; the 2-litre four's) at full load without boost fires at
/// strength 1. Big engines are louder by the gas they push out: this leaves them room
/// under the limiter.
const CYLINDER: f32 = 0.0005;
/// Strength of a firing off throttle, relative to full throttle.
const IDLE_STRENGTH: f32 = 0.45;
/// A missed firing's pulse (a dead cylinder's, or one with the ignition cut), relative to
/// a fired one's: the air it pushes out unburnt.
const MISSED: f32 = 0.12;
/// A bang in the exhaust (unburnt mixture going off in the hot pipe): a burst of noise
/// on a jump, falling over this long (s of the engine's time), with this much of a
/// steady push (the rest the noise's).
const BANG_DECAY: f32 = 0.004;
const BANG_BODY: f32 = 0.5;
/// A dog box's ignition cut: the first missed firing cracks this hard (relative to a
/// firing at full load), each after it crackles by this chance at up to `CRACKLE` of
/// that, and the first firing with the spark back cracks again at `CRACK_BACK` of it.
const CRACK: f32 = 2.5;
const CRACKLE_CHANCE: f32 = 0.15;
const CRACKLE: f32 = 0.5;
const CRACK_BACK: f32 = 0.7;
/// A carburettor on the overrun (no fuel cut: its lean mixture burns late, into the
/// pipe): each firing pops by this chance at its most, as hard as up to `POP`, the most
/// with the cylinders filling under the first `POP_FILL` and none over the second, and
/// from none at the first `POP_REVS` (rpm) to the most at the second.
const POP_CHANCE: f32 = 0.08;
const POP: f32 = 1.5;
const POP_FILL: (f32, f32) = (0.15, 0.3);
const POP_REVS: (f32, f32) = (2500.0, 5000.0);
/// A direct-injection diesel's clatter (`ExhaustSound::diesel`): each firing knocks as its
/// fuel lights all at once, a sharp tick from the block (not down the pipes: the silencer
/// doesn't take it), a burst of noise dying over `KNOCK_DECAY` (s), partly as it is
/// (`KNOCK_CLICK`), the rest ringing the block's tones (`KNOCK_TONES`: Hz, Q, share). As
/// hard as `KNOCK` times the root of the cylinder's size (in `CYLINDER`s); the most at
/// idle revs, `KNOCK_HIGH` of that from the second `KNOCK_REVS` (rpm) on; `KNOCK_IDLE` of
/// it at idle load, all at full load; none on the overrun's fuel cut (the cylinders
/// filling under the first `KNOCK_CUT`, all over the second).
const KNOCK: f32 = 0.2;
const KNOCK_DECAY: f32 = 0.0012;
const KNOCK_CLICK: f32 = 0.35;
const KNOCK_TONES: [(f32, f32, f32); 2] = [(1800.0, 5.0, 0.6), (3700.0, 4.0, 0.4)];
const KNOCK_HIGH: f32 = 0.45;
const KNOCK_REVS: (f32, f32) = (700.0, 2200.0);
const KNOCK_IDLE: f32 = 0.6;
const KNOCK_CUT: (f32, f32) = (0.1, 0.18);
/// Overall level before the soft limiter.
const GAIN: f32 = 1.5;

/// How much a stock silencer and a stock catalyst muffle (0..1); less restrictive ones
/// muffle less, with the power of their relative restriction.
const SILENCER: f32 = 0.85;
const CATALYST: f32 = 0.25;
const MUFFLER_POWER: f32 = 1.5;
/// Share of each resonance (lowest first) and of the header's that full muffling takes out.
const MUFFLED: [f32; 5] = [0.1, 0.4, 0.75, 0.9, 0.5];
/// Level fully muffled and open, and the combustion noise's level open (relative to its
/// level fully muffled).
const MUFFLED_LEVEL: f32 = 0.7;
const OPEN_LEVEL: f32 = 1.3;
const OPEN_NOISE: f32 = 2.0;
/// The header primaries' quarter-wave resonance: speed of sound in the hot exhaust (m/s),
/// Q, and gain off and at full throttle.
const EXHAUST_SOUND_SPEED: f32 = 500.0;
const HEADER: (f32, f32, f32) = (3.0, 0.25, 0.5);
/// The pipes a pulse runs through, as in the big V8 (shorter in smaller engines, `pipes`):
/// from the header's collector to the silencer (or catalyst), and the tailpipe after it
/// (m), with the speed of sound in the cooler gas there (m/s). Each rings a series of
/// resonances (a wave to the far end and back, partly reflected), which the engine's
/// orders sweep through as it revs: they swell and fade.
const FRONT_PIPE: f32 = 1.8;
const TAIL_PIPE: f32 = 0.8;
const TAIL_SOUND_SPEED: f32 = 420.0;
/// What comes back from each pipe's far end (inverted: an opening): from the collector
/// to the header; from the silencer to the front pipe, little without one (straight
/// pipe) and much with a restrictive one; from the open end of the tailpipe, more without
/// a silencer to soak it up.
const HEADER_REFLECTION: f32 = 0.5;
const FRONT_REFLECTION: (f32, f32) = (0.2, 0.6);
const TAIL_REFLECTION: (f32, f32) = (0.8, 0.5);
/// The pipes' losses: what comes back loses its highs above this (Hz, × the bore: wider
/// pipes lose less), fully muffled and open (a silencer's packing soaks up the highs).
const PIPE_LOSS: (f32, f32) = (3000.0, 6000.0);
/// What leaves the tailpipe above `BRIGHT_SPLIT` (Hz) besides the broad resonances, fully
/// muffled and open, off throttle and at full throttle: the rasp the silencer takes out.
const BRIGHT_SPLIT: f32 = 1000.0;
const BRIGHT: (f32, f32) = (0.4, 1.0);
const BRIGHT_IDLE: f32 = 0.5;
/// Level after the pipes, which ring up to a few times louder at their resonances, so the
/// engine is about as loud as without them.
const PIPE_LEVEL: f32 = 0.22;
/// Longest way to a pipe's end and back (samples), at the lowest Doppler factor.
const TUBE: usize = 1024;
/// How much louder a bigger pipe is per relative diameter, and how its resonances move
/// (frequency ∝ diameter^-this).
const BORE_LEVEL: f32 = 0.3;
const BORE_PITCH: f32 = 0.25;
/// A turbine in the exhaust: the time constant its smearing of the pulses adds (seconds),
/// and the level that gets through.
const TURBINE_SMEAR: f32 = 0.0012;
const TURBINE_LEVEL: f32 = 0.75;
/// Turbo whistle, a band of noise rather than a tone: its centre per shaft revolution per
/// second, its Q (lower is airier, higher more of a pitch), and its root mean square level
/// at the shaft's speed limit (at full load; `WHISTLE_IDLE` of it off throttle).
const WHISTLE_PITCH: f32 = 1.0;
const WHISTLE_Q: f32 = 4.0;
const WHISTLE: f32 = 0.007;
const WHISTLE_IDLE: f32 = 0.3;
/// Twin turbos (or more) whistle apart: no two shafts ever turn at quite the same speed,
/// so a second band (standing for every turbo past the first) sits this much higher (a
/// share of the pitch), and they beat. Together they are as loud as one turbo; on a V
/// engine each side has its own bank's, as loud there as one.
const TWIN_DETUNE: f32 = 0.02;
/// A supercharger's whine: how loud at `WHINE_RPM` (on load; `WHINE_IDLE` of it off
/// throttle, rising with the square of the revs), its highest pitch (Hz), how much of its
/// second harmonic is in it, and a Roots blower's pockets per turn of its rotors.
const WHINE: f32 = 0.02;
const WHINE_RPM: f32 = 6000.0;
const WHINE_IDLE: f32 = 0.35;
const WHINE_MAX: f32 = 9000.0;
const WHINE_SECOND: f32 = 0.35;
const ROOTS_POCKETS: f32 = 6.0;
/// Lowest and highest centre of the whistle (Hz).
const WHISTLE_MIN: f32 = 100.0;
const WHISTLE_MAX: f32 = 6000.0;
/// The diverter valves: the air one lets out (kg/s) at its full level, about what the
/// D23T's lets out lifting off at 1 bar of boost; its level goes with the cube of the air
/// (`VALVE_POWER`: the valve wide open, the air goes with the root of the pressure it
/// drops, and a jet's noise climbs steeply with its speed), up to `VALVE_MOST`: a sharp
/// start as it dumps the boost, a small lift a faint puff. Heard as a burst: the level
/// can't stay above what the air rose by, dying over `VALVE_DECAY` (s), so the air the
/// still-spinning compressor keeps pumping round the open valve while coasting or idling
/// (little pressure behind it) is silent; only a fresh rise in the air starts a new burst.
/// The sound follows, rising over `WHOOSH_RISE` or `HISS_RISE` (s) and dying over
/// `VALVE_FALL`. Each turbo's valve is heard as one of its own (uncorrelated: two are √2
/// as loud as one).
const VALVE_FLOW: f32 = 0.2;
const VALVE_POWER: i32 = 3;
const VALVE_MOST: f32 = 1.5;
const VALVE_DECAY: f32 = 0.25;
const VALVE_FALL: f32 = 0.08;
/// A recirculating valve's whoosh: a broad band of noise low down (centre Hz, Q), its
/// root mean square level at full flow, rising over this long (s), and the share of it
/// heard outside the car (it blows back into the intake, under the bonnet).
const WHOOSH_CENTRE: f32 = 450.0;
const WHOOSH_Q: f32 = 0.6;
const WHOOSH: f32 = 0.02;
const WHOOSH_RISE: f32 = 0.03;
const WHOOSH_OUTSIDE: f32 = 0.4;
/// A vented blow-off valve's hiss: a broad band of noise high up (centre Hz, Q), its
/// root mean square level at full flow, rising over this long (s), and the sharp start:
/// this much louder at first, dying over `HISS_CRACK_TIME` (s).
const HISS_CENTRE: f32 = 4000.0;
const HISS_Q: f32 = 0.8;
const HISS: f32 = 0.06;
const HISS_RISE: f32 = 0.003;
const HISS_CRACK: f32 = 1.0;
const HISS_CRACK_TIME: f32 = 0.03;
/// A turbo without a diverter valve flutters as the throttle shuts on boost: its
/// compressor surges, the air pushed back out of it in beats. The boost it shuts on is
/// how far the cylinders filled past 1 (all of it at `FLUTTER_BOOST` past), held at its
/// most and bleeding away over `FLUTTER_DECAY` (s) (the model's shaft spins down far
/// slower than a surging one). Heard from none
/// with the cylinders filling to the first `FLUTTER_FILL` to the most at the second (the
/// throttle shut), as loud as the boost; beats at the first `FLUTTER_RATE` (Hz) at no
/// boost, the second at all of it; each beat a band of noise (`FLUTTER_CENTRE` Hz,
/// `FLUTTER_Q`) of root mean square `FLUTTER`, dying over `FLUTTER_BEAT` of the beat; the
/// level rising over `FLUTTER_RISE` (s) and falling over `FLUTTER_FALL`.
const FLUTTER_BOOST: f32 = 0.6;
const FLUTTER_DECAY: f32 = 0.5;
const FLUTTER_FILL: (f32, f32) = (0.4, 0.15);
const FLUTTER_RATE: (f32, f32) = (9.0, 18.0);
const FLUTTER_CENTRE: f32 = 1100.0;
const FLUTTER_Q: f32 = 1.2;
const FLUTTER: f32 = 0.2;
const FLUTTER_BEAT: f32 = 0.3;
const FLUTTER_RISE: f32 = 0.02;
const FLUTTER_FALL: f32 = 0.1;
/// Below this share of its full level a valve counts as shut: silent, and where a new
/// hiss starts sharp.
const VALVE_SHUT: f32 = 0.02;

/// Other cars are heard up to this far (m), fading out over the last fifth, and a car
/// starts being heard from a little nearer (so one at the edge doesn't come and go).
const HEARING: f32 = 150.0;
const HEARD_FROM: f32 = 0.9;
/// At most this many other cars at once, the nearest.
const VOICES: usize = 6;
/// Another car's engine is as loud as our own at this distance (m, about the chase
/// camera's), and falls off with the distance beyond.
const NEAR: f32 = 6.0;
/// Further away an engine sounds duller: a low-pass falling from this (Hz) at `NEAR` with
/// the square root of the distance.
const NEAR_CUTOFF: f32 = 10_000.0;
/// The most closing speed (m/s) the Doppler shift takes (positions jump).
const MAX_CLOSING: f32 = 100.0;
const REACH: Reach = Reach {
    near: NEAR,
    range: HEARING,
};
/// Time constant of the closing speed's smoothing (s): the distance changes in steps with
/// every frame.
const CLOSING_SMOOTHING: f32 = 0.1;
/// A voice no longer needed fades out over this long (s) before it stops.
const FADE: f32 = 0.2;

/// What an engine sounds like: all the synth needs that doesn't change while it runs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EngineCharacter {
    pub layout: Layout,
    pub exhaust: ExhaustSound,
    /// The turbo's shaft speed limit (rad/s), 0 without a turbo.
    pub turbo_limit: f32,
    /// Swept volume of all cylinders (m³).
    pub displacement: f32,
    /// A supercharger's whine: its pitch in orders of the crank's speed (0 without one).
    pub whine: f32,
    /// Where an exhaust with a gap in it lets the gas out, in the car's frame (m): what it's heard
    /// from. One that's whole is heard from the car's middle, as all of it is.
    pub leaves: Vec3,
}

impl EngineCharacter {
    pub fn of(setup: &EngineSetup) -> Self {
        let hardware = &setup.build.hardware;
        let open = hardware.exhaust.open > 0.0;
        Self {
            layout: setup.parts.family().layout,
            exhaust: ExhaustSound::of(hardware),
            turbo_limit: hardware.turbo.map_or(0.0, |turbo| turbo.max_speed()),
            leaves: Vec3::from(hardware.exhaust.leaves) * f32::from(u8::from(open)),
            displacement: hardware.displacement(),
            whine: hardware.supercharger.map_or(0.0, |charger| {
                // A Roots blower's lobes sweep past the outlet six times a turn of its
                // rotors; a centrifugal one's step-up gear whines at its impeller's speed.
                if charger.roots {
                    ROOTS_POCKETS * charger.ratio
                } else {
                    charger.ratio
                }
            }),
        }
    }
}

/// What an engine is doing right now, as far as it's heard.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EngineRun {
    pub running: bool,
    pub rpm: f32,
    /// How full its cylinders get (see `Drivetrain::fill`): with the displacement, how
    /// much gas each firing pushes out, which is how loud it is.
    pub fill: f32,
    /// The turbo's shaft speed (rad/s).
    pub turbo_speed: f32,
    /// Air its turbos' diverter valves let out (kg/s, all together; see
    /// `Engine::diverted`).
    pub diverted: f32,
    /// Its dead cylinders, a bit each (see `Damage::dead`): their firings are missed.
    pub dead: u16,
    /// Its ignition is cut for a dog box's upshift (`Drivetrain::spark_cut`).
    pub cut: bool,
}

impl EngineRun {
    pub fn of(drivetrain: &Drivetrain) -> Self {
        Self {
            // Cranking, its compressions are heard (slow chugs at the starter's speed).
            running: drivetrain.running || drivetrain.cranking(),
            rpm: drivetrain.rpm,
            fill: drivetrain.fill,
            turbo_speed: drivetrain.engine.turbo_speed,
            diverted: drivetrain.engine.diverted,
            dead: drivetrain.engine.damage.dead(),
            cut: drivetrain.spark_cut(),
        }
    }
}

/// What the exhaust hardware does to the sound.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ExhaustSound {
    /// How much the silencer and the catalyst take out (0 open, 1 fully muffled).
    pub muffle: f32,
    /// Pipe diameter relative to the stock one for the engine's size.
    pub bore: f32,
    /// The header primaries' quarter-wave resonance (Hz).
    pub header: f32,
    /// 1 with a turbine in the exhaust, 0 without.
    pub turbine: f32,
    /// How many turbos (0 without; each whistles, see `TWIN_DETUNE`).
    pub turbos: f32,
    /// 1 with vented blow-off valves on the turbos, 0 with recirculating ones (or none).
    pub vented: f32,
    /// 1 fed by a carburettor (it pops on the overrun), 0 injected.
    pub carburetted: f32,
    /// 1 with turbos and no diverter valve (`NO_DIVERTER`: their compressors surge,
    /// fluttering, when the throttle shuts on boost), else 0.
    pub surges: f32,
    /// 1 a direct-injection diesel (each firing clatters, `KNOCK`), 0 petrol.
    pub diesel: f32,
}

impl ExhaustSound {
    fn of(hardware: &EngineHardware) -> Self {
        // The parts are sized with the engine: compare them with the stock ones for its
        // size.
        let size = relative_size(hardware);
        let stock = EngineHardware::default().exhaust;
        let exhaust = &hardware.exhaust;
        let muffling =
            |area: Option<f32>, stock: Option<f32>, stock_muffling: f32| match (area, stock) {
                (Some(area), Some(stock)) => {
                    stock_muffling
                        * (stock * size / area)
                            .powf(MUFFLER_POWER)
                            .min(1.0 / stock_muffling)
                }
                _ => 0.0,
            };
        let silencer = muffling(exhaust.silencer_area, stock.silencer_area, SILENCER);
        let catalyst = muffling(exhaust.cat_area, stock.cat_area, CATALYST);
        Self {
            muffle: 1.0 - (1.0 - silencer) * (1.0 - catalyst),
            bore: (exhaust.pipe_area / (stock.pipe_area * size)).sqrt(),
            header: EXHAUST_SOUND_SPEED / (4.0 * exhaust.manifold.primary_length.max(0.05)),
            turbine: if hardware.turbo.is_some() { 1.0 } else { 0.0 },
            turbos: hardware.turbo_count(),
            vented: match hardware.turbo.and_then(|turbo| turbo.diverter) {
                Some(valve) if valve.vents => 1.0,
                _ => 0.0,
            },
            carburetted: if hardware.carburettor.is_some() {
                1.0
            } else {
                0.0
            },
            surges: match hardware.turbo {
                Some(turbo) if turbo.diverter.is_none() => 1.0,
                _ => 0.0,
            },
            // (The catalogue's engines are all petrol: only traffic's rigs are diesels.)
            diesel: 0.0,
        }
    }
}

impl Default for ExhaustSound {
    fn default() -> Self {
        Self::of(&EngineHardware::default())
    }
}

pub struct AudioPlugin;

/// The sound on or off and its volume, set in the central menu and kept between runs
/// (`~/.config/car-sim/settings/sound.cfg`).
#[derive(Resource, Clone, Copy, PartialEq, Debug)]
pub struct SoundSettings {
    pub on: bool,
    /// 0 to 1.
    pub volume: f32,
    /// The ambience's (wind, birds, crickets, bells) under the volume, 0 to 1.
    pub ambience: f32,
}

impl Default for SoundSettings {
    fn default() -> Self {
        Self {
            on: true,
            volume: 1.0,
            ambience: 0.6,
        }
    }
}

impl SoundSettings {
    /// What everything is played at.
    pub fn master(&self) -> f32 {
        if self.on { self.volume } else { 0.0 }
    }

    /// What the ambience is played at.
    pub fn ambience(&self) -> f32 {
        self.master() * self.ambience
    }

    fn load() -> Self {
        let mut sound = Self::default();
        for line in crate::car::SETTINGS
            .load("sound")
            .unwrap_or_default()
            .lines()
        {
            match line.split_once(' ') {
                Some(("on", on)) => sound.on = on.trim().parse().unwrap_or(sound.on),
                Some(("volume", volume)) => {
                    if let Ok(volume) = volume.trim().parse::<f32>()
                        && volume.is_finite()
                    {
                        sound.volume = volume.clamp(0.0, 1.0);
                    }
                }
                Some(("ambience", ambience)) => {
                    if let Ok(ambience) = ambience.trim().parse::<f32>()
                        && ambience.is_finite()
                    {
                        sound.ambience = ambience.clamp(0.0, 1.0);
                    }
                }
                _ => {}
            }
        }
        sound
    }
}

fn save_sound(sound: Res<SoundSettings>) {
    if sound.is_changed() && !sound.is_added() {
        let text = format!(
            "on {}\nvolume {}\nambience {}\n",
            sound.on, sound.volume, sound.ambience
        );
        if let Err(e) = crate::car::SETTINGS.save("sound", &text) {
            warn!("Couldn't save the sound settings: {e}");
        }
    }
}

impl Plugin for AudioPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Listening(Arc::new(paths::Listener::default())))
            .insert_resource(output::Output::open())
            .insert_resource(SoundSettings::load())
            .add_systems(Startup, start_engine)
            .add_systems(
                Update,
                (
                    update_engine.after(crate::looks::show_cars),
                    save_sound,
                    output::pause_when_off,
                ),
            )
            // Where everything ended up this frame, the camera included.
            .add_systems(
                PostUpdate,
                hear_others.after(bevy::transform::TransformSystems::Propagate),
            )
            // Once every cue of the frame is set.
            .add_systems(Last, output::send);
        effects::build(app);
        ambience::build(app);
    }
}

/// Targets the game sets and the engine's voice reads (f32 bits in atomics): the game's
/// copy, sent to the audio side, and the audio side's, the voice's (see `mixer`).
#[derive(Default)]
struct Targets {
    rpm: AtomicU32,
    /// How full the cylinders get, and their swept volume (m³).
    fill: AtomicU32,
    displacement: AtomicU32,
    volume: AtomicU32,
    /// The engine's layout, as its place in `Layout::ALL`.
    layout: AtomicU32,
    /// `ExhaustSound`'s fields.
    exhaust: [AtomicU32; 9],
    /// Air the diverter valves let out (kg/s, all together).
    valve: AtomicU32,
    /// Turbo shaft speed (revolutions per second), and that relative to its limit.
    turbo: [AtomicU32; 2],
    /// A supercharger's whine in orders of the crank's speed.
    whine: AtomicU32,
    /// The dead cylinders' bits (`EngineRun::dead`), and the ignition cut (1) or not (0).
    dead: AtomicU32,
    cut: AtomicU32,
    /// Where another car is heard from: the pan (-1 left to 1 right), the low-pass's
    /// cutoff (Hz; 0 for our own car: stereo, unfiltered) and the Doppler factor.
    place: [AtomicU32; 3],
    /// How much later the road's reflection arrives (s; 0 for none).
    ground: AtomicU32,
    /// Where it's all heard from (shared by every synth on the same side).
    listener: Arc<paths::Listener>,
}

mixer::words!(Targets:
    rpm, fill, displacement, volume, layout, exhaust, valve, turbo, whine, dead, cut, place,
    ground
);

fn store(atomic: &AtomicU32, value: f32) {
    atomic.store(value.to_bits(), Ordering::Relaxed);
}

fn read(atomic: &AtomicU32) -> f32 {
    f32::from_bits(atomic.load(Ordering::Relaxed))
}

impl Targets {
    fn new() -> Self {
        let targets = Self::default();
        targets.set_exhaust(ExhaustSound::default());
        store(
            &targets.displacement,
            EngineHardware::default().displacement(),
        );
        targets.set_place(0.0, 0.0, 1.0);
        targets
    }

    /// Targets heard by `listener`.
    fn heard_by(listener: Arc<paths::Listener>) -> Self {
        Self {
            listener,
            ..Self::new()
        }
    }

    fn set_ground(&self, ground: f32) {
        store(&self.ground, ground);
    }

    fn ground(&self) -> f32 {
        read(&self.ground)
    }

    fn set_place(&self, pan: f32, cutoff: f32, doppler: f32) {
        for (atomic, value) in self.place.iter().zip([pan, cutoff, doppler]) {
            store(atomic, value);
        }
    }

    fn place(&self) -> (f32, f32, f32) {
        let [pan, cutoff, doppler] = self.place.each_ref().map(read);
        (pan, cutoff, doppler)
    }

    fn set(&self, rpm: f32, fill: f32, volume: f32) {
        store(&self.rpm, rpm);
        store(&self.fill, fill);
        store(&self.volume, volume);
    }

    fn set_exhaust(&self, sound: ExhaustSound) {
        let values = [
            sound.muffle,
            sound.bore,
            sound.header,
            sound.turbine,
            sound.turbos,
            sound.vented,
            sound.carburetted,
            sound.surges,
            sound.diesel,
        ];
        for (atomic, value) in self.exhaust.iter().zip(values) {
            store(atomic, value);
        }
    }

    fn exhaust(&self) -> ExhaustSound {
        let [
            muffle,
            bore,
            header,
            turbine,
            turbos,
            vented,
            carburetted,
            surges,
            diesel,
        ] = self.exhaust.each_ref().map(read);
        ExhaustSound {
            muffle,
            bore,
            header,
            turbine,
            turbos,
            vented,
            carburetted,
            surges,
            diesel,
        }
    }

    fn set_turbo(&self, revolutions: f32, share: f32) {
        store(&self.turbo[0], revolutions);
        store(&self.turbo[1], share);
    }

    fn turbo(&self) -> (f32, f32) {
        (read(&self.turbo[0]), read(&self.turbo[1]))
    }

    fn set_valve(&self, flow: f32) {
        store(&self.valve, flow);
    }

    fn set_layout(&self, layout: Layout) {
        let index = Layout::ALL.iter().position(|&l| l == layout).unwrap_or(0);
        self.layout.store(index as u32, Ordering::Relaxed);
    }

    fn layout(&self) -> Layout {
        Layout::ALL[self.layout.load(Ordering::Relaxed) as usize % Layout::ALL.len()]
    }

    fn get(&self) -> (f32, f32, f32) {
        (read(&self.rpm), read(&self.fill), read(&self.volume))
    }
}

/// A band-pass filter (peak gain 1) for one exhaust resonance.
#[derive(Clone, Copy, Default)]
struct Resonator {
    b0: f32,
    a1: f32,
    a2: f32,
    x: [f32; 2],
    y: [f32; 2],
}

impl Resonator {
    /// Moves the resonance, keeping what's ringing.
    fn tune(&mut self, frequency: f32, q: f32) {
        let w = TAU * frequency / SAMPLE_RATE as f32;
        let alpha = w.sin() / (2.0 * q);
        let a0 = 1.0 + alpha;
        self.b0 = alpha / a0;
        self.a1 = -2.0 * w.cos() / a0;
        self.a2 = (1.0 - alpha) / a0;
    }

    fn process(&mut self, x: f32) -> f32 {
        let y = self.b0 * (x - self.x[1]) - self.a1 * self.y[0] - self.a2 * self.y[1];
        self.x = [x, self.x[0]];
        self.y = [y, self.y[0]];
        y
    }

    /// The next sample out for `x` in, for one struck now and then (a click, a kick): at
    /// rest with nothing coming in it does no work, and it rings out to rest rather than
    /// lingering in the subnormals.
    fn strike(&mut self, x: f32) -> f32 {
        if x == 0.0 && self.x == [0.0; 2] && self.y == [0.0; 2] {
            return 0.0;
        }
        let y = approx::flush(self.process(x));
        self.y[0] = y;
        y
    }
}

/// How the exhaust shapes a bank's sound in this sample.
struct Shape {
    /// Gains of the resonances, the header's last.
    gains: [f32; 5],
    /// Level of the combustion noise, relative to fully muffled.
    noise: f32,
    /// Share of the way the smeared pulse moves towards the bare one each sample (1 without
    /// a turbine).
    smoothing: f32,
    /// The engine's time passing in a sample (seconds; shifted by Doppler), and what the
    /// combustion noise and a bang die by in it.
    dt: f32,
    steps: (f32, f32),
    /// How long a pulse rises and falls (seconds of the engine's time).
    pulse: (f32, f32),
    /// What comes back from the far end of the header, the front pipe and the tailpipe
    /// (negative: inverted), and the share of the way the pipes' low-pass moves each
    /// sample.
    reflections: [f32; 3],
    loss: f32,
    /// Gain of what's above `BRIGHT_SPLIT`, and the share of the way the low-pass that
    /// splits it off moves each sample.
    bright: f32,
    split: f32,
}

/// A length of pipe: what goes in comes back from the far end after a while (a delay
/// line), partly reflected and losing its highs, so it rings at a series of frequencies.
#[derive(Clone, Copy)]
struct Tube {
    line: [f32; TUBE],
    at: usize,
    lowpass: f32,
}

impl Default for Tube {
    fn default() -> Self {
        Self {
            line: [0.0; TUBE],
            at: 0,
            lowpass: 0.0,
        }
    }
}

impl Tube {
    /// What went in `lag` samples ago (between samples).
    fn read(&self, lag: f32) -> f32 {
        let back = self.at as f32 + TUBE as f32 - lag.clamp(1.0, (TUBE - 2) as f32);
        // (Positive: the fraction without a call to `trunc`.)
        let i = back as usize;
        let share = back - i as f32;
        let (a, b) = (self.line[i % TUBE], self.line[(i + 1) % TUBE]);
        a + (b - a) * share
    }

    /// The next sample out, for `x` going in, a way to the end and back of `trip` samples.
    /// Scaled so the lowest frequencies pass at their level whatever the reflection (an
    /// inverted one would take them out).
    fn process(&mut self, x: f32, trip: f32, reflection: f32, loss: f32) -> f32 {
        self.lowpass += loss * (self.read(trip) - self.lowpass);
        let y = x + reflection * self.lowpass;
        self.line[self.at] = y;
        self.at = (self.at + 1) % TUBE;
        y * (1.0 - reflection)
    }
}

/// One bank's exhaust: the last pulse and the resonances it rings.
#[derive(Clone, Copy)]
struct Bank {
    /// Time since the bank's last pulse arrived (seconds; negative while it's on its way),
    /// and how hard that firing was.
    since: f32,
    strength: f32,
    /// How hard that firing's exhaust bangs (0 for none; see `BANG_DECAY`).
    bang: f32,
    /// Since the pulse arrived (`lit`), what's left of its combustion noise and its bang
    /// (`exp(-since / NOISE_DECAY)`, the same over `BANG_DECAY`), dying step by step.
    lit: bool,
    glow: f32,
    flash: f32,
    /// How long a pulse takes to arrive.
    delay: f32,
    /// Resonances relative to the big V8's: from the layout's pipes, and this bank's side.
    pipes: f32,
    side: f32,
    /// The pipe pitch and header resonance the resonators are tuned to.
    tuned: (f32, f32),
    /// The exhaust's resonances, then the header primaries'.
    resonators: [Resonator; 5],
    /// The header, the front pipe and the tailpipe, and the ways to their ends and back
    /// (samples).
    tubes: [Tube; 3],
    trips: [f32; 3],
    /// The pulse after the turbine.
    smeared: f32,
    /// What's below `BRIGHT_SPLIT` of the piped pulse.
    below: f32,
    /// Last input and output of the DC blocker.
    dc: (f32, f32),
}

impl Bank {
    fn new(pipes: f32, side: f32, delay: f32, exhaust: &ExhaustSound) -> Self {
        let mut bank = Self {
            since: 1.0,
            strength: 0.0,
            bang: 0.0,
            lit: false,
            glow: 0.0,
            flash: 0.0,
            delay,
            pipes,
            side,
            tuned: (0.0, 0.0),
            resonators: [Resonator::default(); 5],
            tubes: [Tube::default(); 3],
            trips: [1.0; 3],
            smeared: 0.0,
            below: 0.0,
            dc: (0.0, 0.0),
        };
        bank.tune(exhaust.bore.powf(-BORE_PITCH), exhaust.header);
        bank
    }

    /// Tunes the resonances to the pipes' pitch (relative to stock) and the header's
    /// resonance (Hz), if they moved.
    fn tune(&mut self, pitch: f32, header: f32) {
        let (tuned_pitch, tuned_header) = self.tuned;
        if (pitch - tuned_pitch).abs() < 1e-3 && (header - tuned_header).abs() < 0.5 {
            return;
        }
        self.tuned = (pitch, header);
        let scale = self.pipes * self.side * pitch;
        for (resonator, &(frequency, q, _, _)) in self.resonators.iter_mut().zip(&RESONANCES) {
            resonator.tune(frequency * scale, q);
        }
        self.resonators[4].tune(header * self.side, HEADER.0);
        // The header's quarter-wave resonance is a way there and back in half its period.
        let rate = SAMPLE_RATE as f32;
        self.trips = [
            rate / (2.0 * header * self.side),
            rate * 2.0 * FRONT_PIPE / (EXHAUST_SOUND_SPEED * scale),
            rate * 2.0 * TAIL_PIPE / (TAIL_SOUND_SPEED * scale),
        ];
    }

    fn next(&mut self, noise: f32, shape: &Shape) -> f32 {
        let dt = shape.dt;
        let excitation = if self.since < 0.0 {
            0.0
        } else {
            if !self.lit {
                self.lit = true;
                self.glow = (-self.since / NOISE_DECAY).exp();
                self.flash = (-self.since / BANG_DECAY).exp();
            }
            let (rise, fall) = shape.pulse;
            // The front starts at once (a kink, not easing in), and rounds over at the top:
            // a quarter sine up, a squared quarter cosine down.
            let pulse = if self.since < rise {
                approx::quarter_sine(self.since / rise)
            } else if self.since < rise + fall {
                let down = approx::quarter_sine(1.0 - (self.since - rise) / fall);
                down * down
            } else {
                0.0
            };
            let combustion = 0.3 * shape.noise * noise * self.glow;
            let bang = if self.bang > 0.0 {
                self.bang * (BANG_BODY + noise) * self.flash
            } else {
                0.0
            };
            // (Gone, they stay at nothing rather than crawling through the subnormals.)
            self.glow = approx::flush(self.glow * shape.steps.0);
            self.flash = approx::flush(self.flash * shape.steps.1);
            self.strength * (pulse + combustion) + bang
        };
        self.since += dt;
        self.smeared += shape.smoothing * (excitation - self.smeared);
        // Through the header, the front pipe and the tailpipe, then the exhaust's broad
        // resonances.
        let mut piped = self.smeared;
        for ((tube, &trip), reflection) in self
            .tubes
            .iter_mut()
            .zip(&self.trips)
            .zip(shape.reflections)
        {
            piped = tube.process(piped, trip, reflection, shape.loss);
        }
        let piped = PIPE_LEVEL * piped;
        self.below += shape.split * (piped - self.below);
        let mut out = shape.bright * (piped - self.below);
        for (resonator, gain) in self.resonators.iter_mut().zip(shape.gains) {
            out += gain * resonator.process(piped);
        }
        // Block any DC offset, which the pulses (all positive pressure) would leave.
        let y = out - self.dc.0 + 0.995 * self.dc.1;
        self.dc = (out, y);
        y
    }
}

/// An engine's voice: a stereo frame at a time (`frame`).
struct EngineVoice {
    targets: Arc<Targets>,
    rpm: f32,
    /// How full the cylinders get (gliding), how hard that fires them (0 to 1, for the
    /// tone), and their swept volume (m³).
    fill: f32,
    load: f32,
    displacement: f32,
    volume: f32,
    /// The layout the banks are set up for, and how it sounds.
    layout: Layout,
    sound: Sound,
    /// The exhaust, gliding towards the target (read once a `BLOCK`).
    exhaust: ExhaustSound,
    target: ExhaustSound,
    /// Where in its `BLOCK` the voice is, and what's worked out once a block: the cabin
    /// heard from, the pipes' loss (the share of the way their low-pass moves a sample) and
    /// the far car's low-pass's share.
    tick: u32,
    cabin_shape: paths::CabinShape,
    loss: f32,
    dulling: f32,
    /// The share the split below `BRIGHT_SPLIT` moves a sample.
    split: f32,
    /// Position in the four-stroke cycle, in firings.
    cycle: f32,
    banks: [Bank; 2],
    /// Turbo shaft speed (revolutions per second) and its share of the limit, and the
    /// whistles' band-pass filters (a twin turbo's second) with the first's centre (Hz).
    turbo_speed: f32,
    turbo_share: f32,
    whistle: [Resonator; 2],
    whistle_tuned: f32,
    /// The diverter valves: how loud now (gliding after the air they let out), the
    /// burst's level (rising as the air does, dying over `VALVE_DECAY`) and the air's
    /// level last sample, the sharp start of a hiss (1 at its start, dying), how far
    /// inside the car it's heard from (0..1, gliding), the whoosh's and the hiss's filters
    /// and the Doppler factor they're tuned for, and whether they were shut.
    valve: f32,
    valve_burst: f32,
    valve_air: f32,
    crack: f32,
    valve_inside: f32,
    whoosh: Resonator,
    hiss: Resonator,
    valve_tuned: f32,
    valve_shut: bool,
    /// The flutter (`FLUTTER`): the boost it flutters with (0..1), how loud now
    /// (gliding), where in its beat it is (0..1), its band and the Doppler factor that's
    /// tuned for.
    boost: f32,
    flutter: f32,
    beat: f32,
    flutter_band: Resonator,
    flutter_tuned: f32,
    /// A diesel's clatter: the last knock's burst (dying), the block's tones and the
    /// Doppler factor they're tuned for.
    knock: f32,
    knock_tones: [Resonator; 2],
    knock_tuned: f32,
    /// The supercharger's whine: where in its cycle it is (0..1).
    whine: f32,
    /// Where it's heard from (see `Targets::place`), gliding, and the low-pass's state.
    pan: f32,
    cutoff: f32,
    doppler: f32,
    lowpass: f32,
    /// State of the noise generator, and of the one the exhaust's bangs are drawn by
    /// (their own, so the rest sounds the same with or without them).
    seed: u32,
    luck: u32,
    /// The ignition was cut at the last firing.
    was_cut: bool,
    /// The road's reflection per bank, and the cabin.
    grounds: [paths::Ground; 2],
    cabin: paths::Cabin,
}

impl EngineVoice {
    fn new(targets: Arc<Targets>) -> Self {
        let layout = targets.layout();
        let sound = sound(layout);
        let exhaust = targets.exhaust();
        // Heard from where it is from the start.
        let (pan, cutoff, doppler) = targets.place();
        let displacement = read(&targets.displacement);
        Self {
            targets,
            rpm: 0.0,
            fill: 0.0,
            load: 0.0,
            displacement,
            volume: 0.0,
            layout,
            banks: banks(&sound, &exhaust),
            sound,
            exhaust,
            target: exhaust,
            tick: 0,
            cabin_shape: paths::CabinShape::DEFAULT,
            loss: 0.0,
            dulling: 0.0,
            split: 1.0 - (-TAU * BRIGHT_SPLIT / SAMPLE_RATE as f32).exp(),
            cycle: 0.0,
            turbo_speed: 0.0,
            turbo_share: 0.0,
            whistle: Default::default(),
            whistle_tuned: 0.0,
            valve: 0.0,
            valve_burst: 0.0,
            valve_air: 0.0,
            crack: 0.0,
            valve_inside: 0.0,
            whoosh: Resonator::default(),
            hiss: Resonator::default(),
            valve_tuned: 0.0,
            valve_shut: true,
            boost: 0.0,
            flutter: 0.0,
            beat: 0.0,
            flutter_band: Resonator::default(),
            flutter_tuned: 0.0,
            knock: 0.0,
            knock_tones: Default::default(),
            knock_tuned: 0.0,
            whine: 0.0,
            pan,
            cutoff,
            doppler,
            lowpass: 0.0,
            seed: 0x2545_f491,
            luck: 0x9e37_79b9,
            was_cut: false,
            grounds: [paths::Ground::new(); 2],
            cabin: paths::Cabin::new(),
        }
    }

    /// Uniform noise from -1 to 1 (xorshift).
    fn noise(&mut self) -> f32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        self.seed as f32 / u32::MAX as f32 * 2.0 - 1.0
    }

    /// A draw from 0 to 1 for the exhaust's bangs (xorshift).
    fn luck(&mut self) -> f32 {
        self.luck ^= self.luck << 13;
        self.luck ^= self.luck >> 17;
        self.luck ^= self.luck << 5;
        self.luck as f32 / u32::MAX as f32
    }

    /// How hard a firing's exhaust bangs (0 for none), and whether the firing is missed:
    /// a dog box's ignition cut (`cut`) cracks as it starts, crackles while it lasts and
    /// cracks again as the spark comes back; a carburettor pops now and then on the
    /// overrun at high revs.
    fn bang(&mut self, cut: bool) -> (f32, bool) {
        let was_cut = std::mem::replace(&mut self.was_cut, cut);
        if !cut && !was_cut && self.exhaust.carburetted > 0.5 {
            let share =
                |x: f32, (none, most): (f32, f32)| ((x - none) / (most - none)).clamp(0.0, 1.0);
            let chance =
                POP_CHANCE * share(self.fill, (POP_FILL.1, POP_FILL.0)) * share(self.rpm, POP_REVS);
            if chance > 0.0 && self.luck() < chance {
                return (POP * (0.4 + 0.6 * self.luck()), false);
            }
        }
        let bang = match (was_cut, cut) {
            (false, true) => CRACK,
            (true, true) => {
                if self.luck() < CRACKLE_CHANCE {
                    CRACK * CRACKLE * self.luck()
                } else {
                    0.0
                }
            }
            (true, false) => CRACK * CRACK_BACK,
            (false, false) => 0.0,
        };
        (bang, cut)
    }

    /// Advances by one sample, returning the left and right outputs.
    fn frame(&mut self) -> (f32, f32) {
        if self.tick == 0 {
            self.cabin_shape = self.targets.listener.shape();
        }
        let inside = self.targets.listener.inside();
        let outside = self.engine(inside);
        let (left, right) = self.cabin.process(outside, inside, &self.cabin_shape);
        self.tick = (self.tick + 1) % BLOCK;
        (paths::limit(left), paths::limit(right))
    }

    /// The diverter valves' next sample, `doppler` shifting their pitch, heard from inside
    /// our car to the share `inside` (0 or 1; it glides).
    fn valve(&mut self, doppler: f32, inside: f32) -> f32 {
        let rate = SAMPLE_RATE as f32;
        let turbos = self.exhaust.turbos;
        let vented = self.exhaust.vented > 0.5;
        // No turbo, no valve.
        let flow = if turbos > 0.0 {
            read(&self.targets.valve).max(0.0)
        } else {
            0.0
        };
        let air = (flow / turbos.max(1.0) / VALVE_FLOW)
            .powi(VALVE_POWER)
            .min(VALVE_MOST);
        let shut = air < VALVE_SHUT;
        if vented && self.valve_shut && !shut {
            self.crack = 1.0;
        }
        self.valve_shut = shut;
        // A burst: rising as the air does, dying however much still comes through.
        let rise = (air - self.valve_air).max(0.0);
        self.valve_air = air;
        self.valve_burst = self.valve_burst * (1.0 - 1.0 / (VALVE_DECAY * rate)) + rise;
        let target = if shut { 0.0 } else { air.min(self.valve_burst) };
        let time = if target < self.valve {
            VALVE_FALL
        } else if vented {
            HISS_RISE
        } else {
            WHOOSH_RISE
        };
        self.valve += (target - self.valve) / (time * rate).max(1.0);
        self.crack *= 1.0 - 1.0 / (HISS_CRACK_TIME * rate);
        self.valve_inside += (inside.clamp(0.0, 1.0) - self.valve_inside) / (0.3 * rate);
        if self.valve < 1e-5 {
            return 0.0;
        }
        if (doppler / self.valve_tuned.max(1e-3) - 1.0).abs() > 0.005 {
            self.whoosh.tune(WHOOSH_CENTRE * doppler, WHOOSH_Q);
            self.hiss.tune(HISS_CENTRE * doppler, HISS_Q);
            self.valve_tuned = doppler;
        }
        // Scaled to a root mean square of 1 (as the whistle), one valve per turbo.
        let band = |centre: f32, q: f32| (PI * centre * doppler / (q * rate)).sqrt() / 3f32.sqrt();
        let valves = turbos.max(1.0).sqrt();
        let noise = self.noise();
        let sound = if vented {
            HISS * (1.0 + HISS_CRACK * self.crack) * self.hiss.process(noise)
                / band(HISS_CENTRE, HISS_Q)
        } else {
            // Under the bonnet: mostly heard from inside (another car's from outside).
            let heard = if self.cutoff > 0.0 {
                WHOOSH_OUTSIDE
            } else {
                WHOOSH_OUTSIDE + (1.0 - WHOOSH_OUTSIDE) * self.valve_inside
            };
            heard * WHOOSH * self.whoosh.process(noise) / band(WHOOSH_CENTRE, WHOOSH_Q)
        };
        sound * self.valve * valves
    }

    /// A turbo's flutter without a diverter valve: its next sample, `doppler` shifting its
    /// pitch and pace.
    fn flutter(&mut self, doppler: f32) -> f32 {
        let rate = SAMPLE_RATE as f32;
        let share = |x: f32, (none, most): (f32, f32)| ((x - none) / (most - none)).clamp(0.0, 1.0);
        let shut = share(self.fill, FLUTTER_FILL);
        // (Held at its most: the fill glides down through less boost as the throttle
        // shuts.)
        let boost = ((self.fill - 1.0) / FLUTTER_BOOST).clamp(0.0, 1.0);
        self.boost = (self.boost * (1.0 - 1.0 / (FLUTTER_DECAY * rate))).max(boost);
        let target = if self.exhaust.surges > 0.5 && self.exhaust.turbos > 0.0 {
            self.boost * shut
        } else {
            0.0
        };
        let time = if target > self.flutter {
            FLUTTER_RISE
        } else {
            FLUTTER_FALL
        };
        self.flutter += (target - self.flutter) / (time * rate);
        if self.flutter < 1e-5 {
            self.beat = 0.0;
            return 0.0;
        }
        let pace = FLUTTER_RATE.0 + (FLUTTER_RATE.1 - FLUTTER_RATE.0) * self.boost;
        self.beat = (self.beat + doppler * pace / rate).fract();
        if (doppler / self.flutter_tuned.max(1e-3) - 1.0).abs() > 0.005 {
            self.flutter_band.tune(FLUTTER_CENTRE * doppler, FLUTTER_Q);
            self.flutter_tuned = doppler;
        }
        // Scaled to a root mean square of 1 (as the valves'), then beating.
        let band = (PI * FLUTTER_CENTRE * doppler / (FLUTTER_Q * rate)).sqrt() / 3f32.sqrt();
        let noise = self.noise();
        let beat = (-self.beat / FLUTTER_BEAT).exp();
        FLUTTER * self.flutter * beat * self.flutter_band.process(noise) / band
    }

    /// A diesel's knock for a firing of a `cylinder` (in `CYLINDER`s) firing at `load`
    /// (see `firing_load`): how hard its burst starts.
    fn knock(&self, cylinder: f32, load: f32) -> f32 {
        if self.exhaust.diesel < 0.5 {
            return 0.0;
        }
        let share = |x: f32, (none, most): (f32, f32)| ((x - none) / (most - none)).clamp(0.0, 1.0);
        let revs = 1.0 - (1.0 - KNOCK_HIGH) * share(self.rpm, KNOCK_REVS);
        let load = KNOCK_IDLE + (1.0 - KNOCK_IDLE) * load.min(1.0);
        KNOCK * cylinder.sqrt() * revs * load * share(self.fill, KNOCK_CUT)
    }

    /// A diesel's clatter: its next sample, `doppler` shifting its pitch and pace.
    fn clatter(&mut self, doppler: f32) -> f32 {
        if self.knock < 1e-6 {
            self.knock = 0.0;
            return 0.0;
        }
        let rate = SAMPLE_RATE as f32;
        if (doppler / self.knock_tuned.max(1e-3) - 1.0).abs() > 0.005 {
            for (tone, &(centre, q, _)) in self.knock_tones.iter_mut().zip(&KNOCK_TONES) {
                tone.tune(centre * doppler, q);
            }
            self.knock_tuned = doppler;
        }
        let burst = self.knock * self.noise();
        self.knock *= (-doppler / (KNOCK_DECAY * rate)).exp();
        let mut out = KNOCK_CLICK * burst;
        for (tone, &(_, q, share)) in self.knock_tones.iter_mut().zip(&KNOCK_TONES) {
            out += share * q.sqrt() * tone.process(burst);
        }
        out
    }

    /// Another engine: its exhaust rings differently. (Apart, so the sample's own work
    /// doesn't make room on the stack for new banks every time.)
    #[cold]
    #[inline(never)]
    fn relayout(&mut self, layout: Layout) {
        let was_two = self.sound.two;
        self.layout = layout;
        self.sound = sound(layout);
        self.banks = banks(&self.sound, &self.exhaust);
        self.cycle = 0.0;
        // A second bank that wasn't run takes up its road reflection as it would be after
        // silence.
        if !was_two {
            self.grounds[1] = self.grounds[0].hushed();
        }
    }

    /// The engine heard from outside (its valves' whoosh as heard from inside our car to
    /// the share `inside`).
    fn engine(&mut self, inside: f32) -> (f32, f32) {
        let rate = SAMPLE_RATE as f32;
        let glide = |value: &mut f32, target: f32, time: f32| {
            *value += (target - *value) / (time * rate);
        };
        let (rpm, fill, volume) = self.targets.get();
        glide(&mut self.rpm, rpm.max(0.0), GLIDE);
        glide(&mut self.fill, fill.clamp(0.0, 4.0), LOAD_GLIDE);
        self.load = firing_load(self.fill).min(1.0);
        let displacement = read(&self.targets.displacement).clamp(1e-5, 0.02);
        glide(&mut self.displacement, displacement, GLIDE);
        glide(&mut self.volume, volume, GLIDE);
        // The parts change seldom: read once a block.
        let block = self.tick == 0;
        if block {
            let exhaust = self.targets.exhaust();
            self.target = ExhaustSound {
                muffle: exhaust.muffle.clamp(0.0, 1.0),
                bore: exhaust.bore.clamp(0.5, 2.0),
                header: exhaust.header.clamp(50.0, 1000.0),
                turbine: exhaust.turbine.clamp(0.0, 1.0),
                // A count and kinds: taken as they are.
                turbos: exhaust.turbos.round().clamp(0.0, 12.0),
                vented: exhaust.vented.round().clamp(0.0, 1.0),
                carburetted: exhaust.carburetted.round().clamp(0.0, 1.0),
                surges: exhaust.surges.round().clamp(0.0, 1.0),
                diesel: exhaust.diesel.round().clamp(0.0, 1.0),
            };
            let ExhaustSound {
                muffle,
                bore,
                header,
                turbine,
                ..
            } = self.exhaust;
            self.exhaust = ExhaustSound {
                muffle,
                bore,
                header,
                turbine,
                ..self.target
            };
        }
        let target = self.target;
        glide(&mut self.exhaust.muffle, target.muffle, GLIDE);
        glide(&mut self.exhaust.bore, target.bore, GLIDE);
        glide(&mut self.exhaust.header, target.header, GLIDE);
        glide(&mut self.exhaust.turbine, target.turbine, GLIDE);
        let (revolutions, share) = self.targets.turbo();
        glide(&mut self.turbo_speed, revolutions.max(0.0), GLIDE);
        glide(&mut self.turbo_share, share.clamp(0.0, 1.5), GLIDE);
        let (pan, cutoff, doppler) = self.targets.place();
        glide(&mut self.pan, pan.clamp(-1.0, 1.0), GLIDE);
        glide(&mut self.doppler, doppler.clamp(0.5, 2.0), GLIDE);
        if cutoff > 0.0 {
            glide(&mut self.cutoff, cutoff.clamp(100.0, 20_000.0), GLIDE);
        }
        // Doppler: everything about the engine happens faster or slower.
        let doppler = self.doppler;

        // Another engine: its exhaust rings differently.
        let layout = if block {
            self.targets.layout()
        } else {
            self.layout
        };
        if layout != self.layout {
            self.relayout(layout);
        }

        let firings = self.sound.banks.len();
        let before = self.cycle as usize;
        // Every cylinder fires once in two revolutions (far less than a cycle a sample,
        // and never negative: the cycle wraps round by taking one off, and its firing is
        // its whole part).
        let cycles = firings as f32;
        self.cycle += doppler * self.rpm / 120.0 * cycles / rate;
        if self.cycle >= cycles {
            self.cycle -= cycles;
        }
        let at = self.cycle as usize;
        if at != before {
            let firing = at % firings;
            let (own_strength, own_late) = CYLINDERS[firing % CYLINDERS.len()];
            // A dead cylinder only puffs out the air it took in: its firing is missed, as
            // under an ignition cut.
            let dead = self.targets.dead.load(Ordering::Relaxed) & 1 << firing != 0;
            let (bang, cut) = self.bang(self.targets.cut.load(Ordering::Relaxed) != 0);
            let jitter = JITTER_IDLE + (JITTER_LOAD - JITTER_IDLE) * self.load;
            // The gas a firing pushes out: the cylinder's size, and how full it got (more
            // on boost).
            let cylinder = self.displacement / firings as f32 / CYLINDER;
            let fired = firing_load(self.fill);
            let strength = cylinder
                * (IDLE_STRENGTH + (1.0 - IDLE_STRENGTH) * fired)
                * (1.0 + CYLINDER_STRENGTH * own_strength)
                * (1.0 + jitter * self.noise())
                * if dead || cut { MISSED } else { 1.0 };
            // Seconds of the engine's time between firings.
            let interval = 120.0 / (self.rpm.max(100.0) * firings as f32);
            let late = (CYLINDER_LATE * (own_late + 1.0) + self.sound.late[firing]) * interval;
            let bank = &mut self.banks[usize::from(self.sound.banks[firing])];
            bank.since = -bank.delay - late;
            bank.lit = false;
            bank.strength = strength;
            // (A bang is as hard whatever the load: it's the mixture the cut left.)
            bank.bang = bang * cylinder;
            // A diesel knocks as its fuel lights (a missed firing has none burning).
            if !(dead || cut) {
                let knock = self.knock(cylinder, fired);
                if knock > 0.0 {
                    self.knock = knock * (1.0 + jitter * self.noise());
                }
            }
        }

        let load = self.load;
        let ExhaustSound {
            muffle,
            bore,
            header,
            turbine,
            ..
        } = self.exhaust;
        let open = 1.0 - muffle;
        if block {
            self.loss = 1.0
                - (-TAU * (PIPE_LOSS.0 + (PIPE_LOSS.1 - PIPE_LOSS.0) * open) * bore / rate).exp();
            self.dulling = 1.0 - (-TAU * self.cutoff / rate).exp();
        }
        let dt = doppler / rate;
        let shape = Shape {
            gains: std::array::from_fn(|i| {
                let (off, full) = match RESONANCES.get(i) {
                    Some(&(_, _, off, full)) => (off, full),
                    None => (HEADER.1, HEADER.2),
                };
                (off + (full - off) * load) * (1.0 - muffle * MUFFLED[i])
            }),
            noise: 1.0 + (OPEN_NOISE - 1.0) * open,
            smoothing: 1.0 / (1.0 + TURBINE_SMEAR * turbine * rate / doppler),
            dt,
            steps: (
                approx::decay_step(dt / NOISE_DECAY),
                approx::decay_step(dt / BANG_DECAY),
            ),
            pulse: {
                // Crank degrees a second.
                let degrees = 6.0 * self.rpm.max(100.0);
                let rise = PULSE_RISE + (PULSE_SHARP - PULSE_RISE) * load;
                ((rise / degrees).max(PULSE_SHORTEST), PULSE_FALL / degrees)
            },
            reflections: [
                -HEADER_REFLECTION,
                -(FRONT_REFLECTION.0 + (FRONT_REFLECTION.1 - FRONT_REFLECTION.0) * muffle),
                -(TAIL_REFLECTION.0 + (TAIL_REFLECTION.1 - TAIL_REFLECTION.0) * muffle),
            ],
            loss: self.loss,
            bright: (BRIGHT.0 + (BRIGHT.1 - BRIGHT.0) * open)
                * (BRIGHT_IDLE + (1.0 - BRIGHT_IDLE) * load),
            split: self.split,
        };
        // (`bore.powf(-BORE_PITCH)` for a quarter, by square roots.)
        const _: () = assert!(BORE_PITCH == 0.25);
        let pitch = bore.sqrt().sqrt().recip() * doppler;
        let two = self.sound.two;
        let banks = if two { 2 } else { 1 };
        for bank in &mut self.banks[..banks] {
            bank.tune(pitch, header * doppler);
        }
        let left = self.noise();
        let right = self.noise();
        let ground = self.targets.ground();
        let left = self.banks[0].next(left, &shape);
        let left = self.grounds[0].process(left, ground);
        // (A second bank nothing fires down is silent.)
        let right = if two {
            let right = self.banks[1].next(right, &shape);
            self.grounds[1].process(right, ground)
        } else {
            0.0
        };

        // The turbo whistles around its shaft speed, louder spooled up and under load: a
        // band of noise, retuned as the shaft speeds up. Twin turbos whistle a little
        // apart, together as loud as one.
        let frequency =
            (doppler * self.turbo_speed * WHISTLE_PITCH).clamp(WHISTLE_MIN, WHISTLE_MAX);
        if (frequency / self.whistle_tuned.max(1.0) - 1.0).abs() > 0.005 {
            self.whistle[0].tune(frequency, WHISTLE_Q);
            self.whistle[1].tune(frequency * (1.0 + TWIN_DETUNE), WHISTLE_Q);
            self.whistle_tuned = frequency;
        }
        let twins = self.exhaust.turbos >= 2.0;
        // Two bands at most stand for them all.
        let voices: f32 = if twins { 2.0 } else { 1.0 };
        // Uniform noise has an RMS of 1/√3, and the band-pass passes a share of it that
        // grows with its bandwidth: scale it back to an RMS of 1.
        let band = (PI * self.whistle_tuned / (WHISTLE_Q * rate)).sqrt() / 3f32.sqrt();
        let each =
            WHISTLE * self.turbo_share.powi(2) * (WHISTLE_IDLE + (1.0 - WHISTLE_IDLE) * load)
                / band
                / voices.sqrt();
        let hiss = self.noise();
        // (Without a turbo its share stays at nothing: silent.)
        let first = if self.turbo_share != 0.0 {
            each * self.whistle[0].process(hiss)
        } else {
            0.0
        };
        let second = if twins {
            let hiss = self.noise();
            each * (1.0 + TWIN_DETUNE).sqrt().recip() * self.whistle[1].process(hiss)
        } else {
            0.0
        };
        // A supercharger whines at a pitch following the crank, louder with the revs.
        let orders = read(&self.targets.whine).clamp(0.0, 100.0);
        let whine = if orders > 0.0 {
            let pitch = (doppler * orders * self.rpm / 60.0).min(WHINE_MAX);
            self.whine = (self.whine + pitch / rate).fract();
            let angle = TAU * self.whine;
            WHINE
                * (self.rpm / WHINE_RPM).powi(2).min(1.5)
                * (WHINE_IDLE + (1.0 - WHINE_IDLE) * load)
                * (angle.sin() + WHINE_SECOND * (2.0 * angle).sin())
        } else {
            0.0
        };
        // The diverter valves, heard alike on both sides.
        let valve = self.valve(doppler, inside);
        let flutter = self.flutter(doppler);
        let clatter = self.clatter(doppler);
        let whine = whine + valve + flutter + clatter;
        // Each side's (a V's twin turbos one on each bank, each as loud there as one turbo),
        // and both together.
        let sides = if twins {
            [
                first * voices.sqrt() + whine,
                second * voices.sqrt() + whine,
            ]
        } else {
            [first + whine; 2]
        };
        let whistle = first + second + whine;

        // Fewer cylinders pulse less often: level them out somewhat.
        let exhaust_level = (MUFFLED_LEVEL + (OPEN_LEVEL - MUFFLED_LEVEL) * open)
            * (1.0 + BORE_LEVEL * (bore - 1.0))
            * (1.0 - (1.0 - TURBINE_LEVEL) * turbine);
        let level = GAIN * self.volume * exhaust_level;
        let whistle = GAIN * self.volume * whistle;
        let sides = sides.map(|side| GAIN * self.volume * side);
        let mix =
            |near: f32, far: f32, side: f32| approx::tanh(level * (near + CROSSFEED * far) + side);
        if self.cutoff > 0.0 {
            // Another car: one source, duller with distance, panned (constant power).
            let both = approx::tanh(level * (1.0 + CROSSFEED) / 2.0 * (left + right) + whistle);
            self.lowpass += self.dulling * (both - self.lowpass);
            // At a quarter turn times this: the cosine is the right's sine.
            let right = 0.5 * (self.pan + 1.0);
            return (
                self.lowpass * approx::quarter_sine(1.0 - right),
                self.lowpass * approx::quarter_sine(right),
            );
        }
        if self.sound.dual {
            (mix(left, right, sides[0]), mix(right, left, sides[1]))
        } else {
            let both = approx::tanh(level * (1.0 + CROSSFEED) / 2.0 * (left + right) + whistle);
            (both, both)
        }
    }
}

/// The two banks' exhausts for a layout. Engines with a single bank only ever fire the
/// first.
fn banks(sound: &Sound, exhaust: &ExhaustSound) -> [Bank; 2] {
    [
        Bank::new(sound.pipes, 1.0, 0.0, exhaust),
        Bank::new(sound.pipes, RIGHT_PIPES, sound.delay, exhaust),
    ]
}

/// The engine sound: what the audio side is sent, and whether the
/// driven car is out of earshot (`hushed`: its driver is in the dyno's room).
#[derive(Resource)]
pub struct EngineAudio {
    targets: Arc<Targets>,
    pub hushed: bool,
}

impl Targets {
    /// Plays an engine that sounds like `voice` running as `run` says, at `volume`.
    fn hear(&self, voice: &EngineCharacter, run: &EngineRun, volume: f32) {
        let volume = if run.running { volume } else { 0.0 };
        self.set(run.rpm, run.fill, volume);
        store(&self.displacement, voice.displacement);
        store(&self.whine, voice.whine);
        self.set_layout(voice.layout);
        self.set_exhaust(voice.exhaust);
        let share = if voice.turbo_limit > 0.0 {
            run.turbo_speed / voice.turbo_limit
        } else {
            0.0
        };
        self.set_turbo(run.turbo_speed / TAU, share);
        self.set_valve(run.diverted);
        self.dead.store(u32::from(run.dead), Ordering::Relaxed);
        self.cut.store(u32::from(run.cut), Ordering::Relaxed);
    }
}

/// Another car's engine being heard: a sound of its own, on an entity of its own (a
/// voice on the audio side while the entity is there).
#[derive(Component)]
struct Voice {
    /// Its synth's id on the audio side (`output::voice_id`).
    id: u32,
    targets: Arc<Targets>,
    /// The car it's the engine of, `None` once it's fading out.
    car: Option<Entity>,
    /// The distance last frame and how fast the car closes in (m/s, smoothed).
    distance: f32,
    closing: f32,
    /// When a fading voice stops (seconds of game time).
    until: f64,
}

/// Where every synth is heard from.
#[derive(Resource)]
struct Listening(Arc<paths::Listener>);

fn start_engine(mut commands: Commands, listening: Res<Listening>) {
    let targets = Arc::new(Targets::heard_by(listening.0.clone()));
    commands.insert_resource(EngineAudio {
        targets,
        hushed: false,
    });
}

/// Whether the camera is in the driver's seat.
pub(super) fn inside(chase: &Query<&ChaseCamera>) -> bool {
    chase.iter().any(ChaseCamera::driver)
}

fn update_engine(
    sound: Res<SoundSettings>,
    cars: Query<(&Car, &Looks, &Motion, &GlobalTransform)>,
    cameras: Query<&GlobalTransform, crate::mirrors::MainView>,
    chase: Query<&ChaseCamera>,
    (engine, spectating): (Res<EngineAudio>, Option<Res<crate::car::Spectating>>),
    listening: Res<Listening>,
) {
    let Ok((_, looks, motion, transform)) = cars.single() else {
        // No car to drive (yet): silence.
        let (rpm, load, _) = engine.targets.get();
        engine.targets.set(rpm, load, 0.0);
        return;
    };
    // (While the server has our car, it's heard as the server sends it, like any other.)
    let away = engine.hushed || spectating.is_some_and(|s| s.0.is_some());
    let volume = if away { 0.0 } else { sound.master() };
    engine.targets.hear(&looks.engine, &motion.engine, volume);
    // From the driver's seat the road's reflection keeps its delay from outside (the
    // cabin fades it with the rest): dropping it at once clicked.
    let inside = inside(&chase);
    let ground = match cameras.single() {
        Ok(camera) if !inside => paths::ground_delay(transform.translation(), camera.translation()),
        _ => engine.targets.ground(),
    };
    engine.targets.set_ground(ground);
    let cabin = paths::CabinShape::of_bay(
        looks.build.chassis(),
        looks.build.bay(),
        looks.build.deadening,
    );
    listening.0.set(inside, cabin);
}

/// How loud another car's engine is at `distance`, its low-pass's cutoff, and the Doppler
/// factor for a car closing in at `closing`.
fn placed(distance: f32, closing: f32) -> (f32, f32, f32) {
    (
        REACH.volume(distance),
        REACH.cutoff(NEAR_CUTOFF, distance),
        placing::doppler(closing, MAX_CLOSING),
    )
}

/// How much of a car's engine is heard while it's shut in a quick travel's rocket.
const SHUT_IN: f32 = 0.08;

/// The engines of the cars around (other players' and traffic: any car seen but not
/// driven here), the nearest few, heard from the camera.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn hear_others(
    mut commands: Commands,
    time: Res<Time>,
    sound: Res<SoundSettings>,
    cameras: Query<&GlobalTransform, crate::mirrors::MainView>,
    listening: Res<Listening>,
    cars: Query<
        (
            Entity,
            &GlobalTransform,
            AnyOf<(&Looks, &Rig)>,
            &Motion,
            Has<crate::travel::show::ShutIn>,
        ),
        (Without<Car>, Without<crate::traffic::parked::Parked>),
    >,
    mut voices: Query<(Entity, &mut Voice)>,
    mut heard: Local<Vec<(f32, Entity)>>,
) {
    let now = time.elapsed_secs_f64();
    let dt = time.delta_secs();
    let Ok(camera) = cameras.single() else {
        return;
    };
    let ear = camera.translation();
    let right = camera.right();

    // Who's heard: the nearest within hearing, those already heard a little further
    // (kept from frame to frame: its room reused).
    heard.clear();
    for (car, transform, ..) in &cars {
        let distance = transform.translation().distance(ear);
        let voiced = voices.iter().any(|(_, voice)| voice.car == Some(car));
        let range = if voiced {
            HEARING
        } else {
            HEARING * HEARD_FROM
        };
        if distance < range {
            heard.push((distance, car));
        }
    }
    heard.sort_by(|a, b| a.0.total_cmp(&b.0));
    heard.truncate(VOICES);

    // Voices whose car isn't heard any more fade out, then stop.
    for (entity, mut voice) in &mut voices {
        if let Some(car) = voice.car
            && !heard.iter().any(|&(_, heard)| heard == car)
        {
            voice.car = None;
            voice.until = now + f64::from(FADE);
            let (rpm, load, _) = voice.targets.get();
            voice.targets.set(rpm, load, 0.0);
        }
        if voice.car.is_none() && now >= voice.until {
            commands.entity(entity).despawn();
        }
    }

    let master = sound.master();
    for &(distance, car) in heard.iter() {
        let Ok((_, transform, shown, motion, shut)) = cars.get(car) else {
            continue;
        };
        // (Shut in a quick travel's rocket, its engine dies down behind the shell.)
        let master = if shut { master * SHUT_IN } else { master };
        // (A rig, a lorry, sounds as its own says.)
        let engine = match shown {
            (Some(looks), _) => &looks.engine,
            (None, Some(rig)) => &rig.engine,
            (None, None) => continue,
        };
        let at = transform.transform_point(engine.leaves);
        let distance = match engine.leaves == Vec3::ZERO {
            true => distance,
            false => at.distance(ear),
        };
        let pan = pan(at - ear, right);
        if let Some((_, mut voice)) = voices.iter_mut().find(|(_, voice)| voice.car == Some(car)) {
            if dt > 0.0 {
                let closing = (voice.distance - distance) / dt;
                voice.closing += (closing - voice.closing) * (dt / CLOSING_SMOOTHING).min(1.0);
            }
            voice.distance = distance;
            let (volume, cutoff, doppler) = placed(distance, voice.closing);
            voice.targets.hear(engine, &motion.engine, master * volume);
            voice.targets.set_place(pan, cutoff, doppler);
            let ground = paths::ground_delay(transform.translation(), ear);
            voice.targets.set_ground(ground);
            continue;
        }
        // Newly heard: a voice of its own, set up before it starts.
        let (volume, cutoff, doppler) = placed(distance, 0.0);
        let targets = Arc::new(Targets::heard_by(listening.0.clone()));
        targets.hear(engine, &motion.engine, master * volume);
        targets.set_place(pan, cutoff, doppler);
        targets.set_ground(paths::ground_delay(transform.translation(), ear));
        commands.spawn(Voice {
            id: output::voice_id(),
            targets,
            car: Some(car),
            distance,
            closing: 0.0,
            until: 0.0,
        });
    }
}

/// Pan (-1 left to 1 right) of a sound in direction `to` for a listener whose right is
/// `right`.
fn pan(to: Vec3, right: Dir3) -> f32 {
    to.normalize_or_zero().dot(*right).clamp(-1.0, 1.0)
}

/// Writes stereo `frames` (left, right; -1 to 1, clipped) to a 16-bit WAV file at `path`,
/// for listening to the synths outside the game.
#[cfg(test)]
fn write_wav(path: impl AsRef<std::path::Path>, frames: &[(f32, f32)]) {
    let data = (frames.len() * 4) as u32;
    let mut wav = Vec::with_capacity(44 + data as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    wav.extend_from_slice(&(SAMPLE_RATE * 4).to_le_bytes());
    wav.extend_from_slice(&4u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data.to_le_bytes());
    for &(left, right) in frames {
        for sample in [left, right] {
            let sample = (sample.clamp(-1.0, 1.0) * 32767.0) as i16;
            wav.extend_from_slice(&sample.to_le_bytes());
        }
    }
    std::fs::write(path, wav).unwrap();
}

/// Renders `runs` (one each 1/60 s) of an engine sounding like `character` as heard
/// from the chase camera, outside, with half a second of silence after.
#[cfg(test)]
pub(crate) fn render(character: &EngineCharacter, runs: &[EngineRun]) -> Vec<(f32, f32)> {
    let targets = Arc::new(Targets::new());
    targets.set_ground(paths::ground_delay(Vec3::ZERO, Vec3::new(0.0, 2.5, 9.0)));
    let mut voice = EngineVoice::new(targets.clone());
    let per_tick = SAMPLE_RATE as usize / 60;
    let mut frames = Vec::new();
    for run in runs {
        targets.hear(character, run, 1.0);
        frames.extend((0..per_tick).map(|_| voice.frame()));
    }
    frames.extend((0..SAMPLE_RATE as usize / 2).map(|_| (0.0, 0.0)));
    frames
}

/// Writes `runs` rendered (`render`) to the WAV file at `path`.
#[cfg(test)]
pub(crate) fn write_heard(
    path: impl AsRef<std::path::Path>,
    character: &EngineCharacter,
    runs: &[EngineRun],
) {
    write_wav(path, &render(character, runs));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Renders every factory engine (or those in `ENGINES`, codes separated by commas) to
    /// `<ENGINE_WAV>/<code>.wav` (default `engine-wav`), through the same program, at the
    /// level the game plays it, so files can be compared with each other and with older
    /// renders: idle, three blips, a full-throttle pull from 2000 rpm to the redline,
    /// lifting off back down, a light cruise, then the same engine passing at 90 km/h,
    /// heard from 8 m beside the road.
    #[test]
    #[ignore]
    fn write_engine_wavs() {
        let catalogue = crate::catalogue::builtin();
        let dir = std::env::var("ENGINE_WAV").unwrap_or("engine-wav".into());
        let only = std::env::var("ENGINES").ok();
        std::fs::create_dir_all(&dir).unwrap();
        // Targets change at the game's frame rate; the synth glides between them.
        const TICK: f32 = 1.0 / 60.0;
        const IDLE: f32 = 850.0;
        for (f, family) in catalogue.families.iter().enumerate() {
            for (v, version) in family.versions.iter().enumerate() {
                if let Some(only) = &only
                    && !only.split(',').any(|code| code.trim() == version.code)
                {
                    continue;
                }
                let hardware =
                    crate::physics::engine::parts::Parts::of_version(&catalogue, f, v).hardware();
                let redline = hardware.safe_rpm(usize::MAX);
                let character = EngineCharacter {
                    layout: family.layout,
                    exhaust: ExhaustSound::of(&hardware),
                    turbo_limit: hardware.turbo.map_or(0.0, |turbo| turbo.max_speed()),
                    displacement: hardware.displacement(),
                    whine: 0.0,
                    leaves: Vec3::ZERO,
                };
                // A turbo spooling with engine speed and load, lagging a little.
                let mut spool = 0.0;
                let mut run = |rpm: f32, load: f32| {
                    let target = (rpm / redline) * (0.3 + 0.7 * load);
                    spool += (target - spool) * (TICK / 0.4);
                    EngineRun {
                        running: true,
                        rpm,
                        fill: crate::physics::drivetrain::fill_for(load),
                        turbo_speed: spool * character.turbo_limit,
                        diverted: 0.0,
                        dead: 0,
                        cut: false,
                    }
                };
                // Engine speed and load over time (seconds since the segment began).
                type Segment<'a> = (f32, Box<dyn Fn(f32) -> (f32, f32) + 'a>);
                let rise = 0.6 * redline;
                let program: Vec<Segment> = vec![
                    (2.0, Box::new(|_| (IDLE, 0.12))),
                    (
                        3.0,
                        Box::new(|t| {
                            // A blip a second: 0.2 s on the gas, then falling back.
                            let t = t % 1.0;
                            if t < 0.2 {
                                (IDLE + (rise - IDLE) * t / 0.2, 1.0)
                            } else {
                                let fall = ((t - 0.2) / 0.5).min(1.0);
                                (rise + (IDLE - rise) * fall, 0.0)
                            }
                        }),
                    ),
                    (1.0, Box::new(|_| (IDLE, 0.12))),
                    (
                        6.0,
                        Box::new(|t| (2000.0 + (redline - 2000.0) * t / 6.0, 1.0)),
                    ),
                    (
                        3.0,
                        Box::new(|t| (redline + (2000.0 - redline) * t / 3.0, 0.0)),
                    ),
                    (2.0, Box::new(|_| (2500.0, 0.3))),
                ];
                // From the chase camera, 9 m behind and 2.5 m up, and from the driver's
                // seat.
                let per_tick = (TICK * SAMPLE_RATE as f32) as usize;
                let chase = paths::ground_delay(Vec3::ZERO, Vec3::new(0.0, 2.5, 9.0));
                // Inside the first car the factory puts this engine in.
                let cabin = crate::catalogue::builtin()
                    .chassis
                    .iter()
                    .find(|chassis| chassis.engines.contains(&version.code))
                    .map_or(paths::CabinShape::DEFAULT, paths::CabinShape::of);
                let mut heard = [false, true].map(|inside| {
                    let targets = Arc::new(Targets::new());
                    targets.set_ground(chase);
                    targets.listener.set(inside, cabin);
                    let mut voice = EngineVoice::new(targets.clone());
                    let mut frames = Vec::new();
                    for (length, at) in &program {
                        for tick in 0..(length / TICK) as usize {
                            let (rpm, load) = at(tick as f32 * TICK);
                            targets.hear(&character, &run(rpm, load), 1.0);
                            frames.extend((0..per_tick).map(|_| voice.frame()));
                        }
                    }
                    frames.extend((0..SAMPLE_RATE as usize / 2).map(|_| (0.0, 0.0)));
                    frames
                });
                let path = std::path::Path::new(&dir);
                write_wav(path.join(format!("{}-inside.wav", version.code)), &heard[1]);
                // Switching between the views every 0.75 s, idling, then cruising: there
                // should be no clicks.
                let targets = Arc::new(Targets::new());
                let mut voice = EngineVoice::new(targets.clone());
                let mut switching = Vec::new();
                for tick in 0..(6.0 / TICK) as usize {
                    let t = tick as f32 * TICK;
                    let (rpm, load) = if t < 3.0 { (IDLE, 0.12) } else { (2500.0, 0.3) };
                    targets.hear(&character, &run(rpm, load), 1.0);
                    targets.set_ground(chase);
                    targets.listener.set((t / 0.75) as usize % 2 == 1, cabin);
                    switching.extend((0..per_tick).map(|_| voice.frame()));
                }
                write_wav(
                    path.join(format!("{}-switch.wav", version.code)),
                    &switching,
                );
                let frames = &mut heard[0];

                // The pass-by: in fourth at 4000 rpm and a little gas, along x past a
                // listener 8 m from the road, facing it (their right is +x).
                let targets = Arc::new(Targets::new());
                let (speed, side, length) = (25.0, 8.0, 6.0);
                let place = |t: f32| Vec3::new(-0.5 * speed * length + speed * t, 0.0, -side);
                let right = Dir3::X;
                let (rpm, load) = (4000.0, 0.6);
                let distance = |t: f32| place(t).length();
                let (volume, cutoff, doppler) = placed(distance(0.0), 0.0);
                targets.hear(&character, &run(rpm, load), volume);
                targets.set_place(pan(place(0.0), right), cutoff, doppler);
                let mut voice = EngineVoice::new(targets.clone());
                for tick in 0..(length / TICK) as usize {
                    let t = tick as f32 * TICK;
                    let closing = (distance(t - TICK) - distance(t)) / TICK;
                    let (volume, cutoff, doppler) = placed(distance(t), closing);
                    targets.hear(&character, &run(rpm, load), volume);
                    targets.set_place(pan(place(t), right), cutoff, doppler);
                    // Ears 1.7 m above the road.
                    targets.set_ground(paths::ground_delay(place(t), Vec3::Y * 1.2));
                    frames.extend((0..per_tick).map(|_| voice.frame()));
                }

                let path = path.join(format!("{}.wav", version.code));
                write_wav(&path, frames);
                println!(
                    "{}: {} {} ({:?}), redline {redline} rpm",
                    path.display(),
                    family.name,
                    version.name,
                    family.layout,
                );
            }
        }
    }

    /// Renders the D23T (the Harlow 2.3T's) lifting off on boost with each diverter valve
    /// to `<BLOW_OFF_WAV>/d23t-<valve>.wav` and `-inside.wav` (default `blow-off-wav`):
    /// the engine model itself driven through a program (engine speed held, throttle
    /// open or shut) and heard as the game hears it: a second idling, a pull on full
    /// throttle from 2500 to 5500 rpm and lifting off there, idling, a short stab of
    /// boost at 3500 rpm and lifting off (a smaller lift), idling again.
    #[test]
    #[ignore]
    fn write_blow_off_wavs() {
        use crate::physics::engine::{Engine, EngineBuild};
        let catalogue = crate::catalogue::with_every_variant();
        let dir = std::env::var("BLOW_OFF_WAV").unwrap_or("blow-off-wav".into());
        std::fs::create_dir_all(&dir).unwrap();
        const TICK: f32 = 1.0 / 60.0;
        const IDLE: f32 = 850.0;
        let setup = crate::car::CarSetup::of_trim(&catalogue, "harlow.2-3t").unwrap();
        let family = setup.engine.parts.family().layout;
        // Engine speed and throttle over time (seconds since the segment began).
        type Segment = (f32, fn(f32) -> (f32, f32));
        let program: [Segment; 7] = [
            (1.0, |_| (IDLE, 0.0)),
            (4.0, |t| (2500.0 + 750.0 * t, 1.0)),
            (2.0, |t| (5500.0 - 1750.0 * t, 0.0)),
            (1.5, |t| {
                (2000.0 + (IDLE - 2000.0) * (t / 0.5).min(1.0), 0.0)
            }),
            (1.5, |t| {
                (3500.0 + 300.0 * t, if t > 0.3 { 1.0 } else { 0.0 })
            }),
            (2.0, |t| {
                (3950.0 + (IDLE - 3950.0) * (t / 1.5).min(1.0), 0.0)
            }),
            (1.0, |_| (IDLE, 0.0)),
        ];
        for (valve, name) in ["recirculating", "vented"].into_iter().enumerate() {
            let mut parts = setup.engine.parts.clone();
            parts.chosen[crate::catalogue::DIVERTER] = valve;
            let build = EngineBuild::of_parts(&parts);
            let hardware = &build.hardware;
            let character = EngineCharacter {
                layout: family,
                exhaust: ExhaustSound::of(hardware),
                turbo_limit: hardware.turbo.map_or(0.0, |turbo| turbo.max_speed()),
                displacement: hardware.displacement(),
                whine: 0.0,
                leaves: Vec3::ZERO,
            };
            // The engine's run, 120 steps a second.
            let mut engine = Engine::default();
            for _ in 0..240 {
                engine.step(&build, 0.0, IDLE, true, 1.0 / 120.0);
            }
            let mut runs = Vec::new();
            let mut most = 0.0f32;
            for (length, at) in &program {
                for tick in 0..(length / TICK) as usize {
                    let (rpm, throttle) = at(tick as f32 * TICK);
                    for _ in 0..2 {
                        engine.step(&build, throttle, rpm, true, TICK / 2.0);
                    }
                    let cycle = engine.cycle(&build, rpm);
                    most = most.max(engine.diverted);
                    runs.push(EngineRun {
                        running: true,
                        rpm,
                        fill: if cycle.indicated > 0.0 {
                            cycle.load
                        } else {
                            0.0
                        },
                        turbo_speed: engine.turbo_speed,
                        diverted: engine.diverted,
                        dead: 0,
                        cut: false,
                    });
                }
            }
            let per_tick = (TICK * SAMPLE_RATE as f32) as usize;
            let chase = paths::ground_delay(Vec3::ZERO, Vec3::new(0.0, 2.5, 9.0));
            let cabin = (catalogue.chassis.iter())
                .find(|chassis| chassis.engines.iter().any(|code| code == "D23T"))
                .map_or(paths::CabinShape::DEFAULT, paths::CabinShape::of);
            for inside in [false, true] {
                let targets = Arc::new(Targets::new());
                targets.set_ground(chase);
                targets.listener.set(inside, cabin);
                let mut voice = EngineVoice::new(targets.clone());
                let mut frames = Vec::new();
                for run in &runs {
                    targets.hear(&character, run, 1.0);
                    frames.extend((0..per_tick).map(|_| voice.frame()));
                }
                frames.extend((0..SAMPLE_RATE as usize / 2).map(|_| (0.0, 0.0)));
                let end = if inside { "-inside" } else { "" };
                let path = std::path::Path::new(&dir).join(format!("d23t-{name}{end}.wav"));
                write_wav(&path, &frames);
                println!("{}: most let out {most:.3} kg/s", path.display());
            }
        }
    }

    #[test]
    fn each_bank_of_a_cross_plane_v8_fires_unevenly() {
        // Firing slots of each bank in the 8-slot cycle, and the gaps between them.
        for bank in [0, 1] {
            let slots: Vec<usize> = (0..8).filter(|&i| CROSS_PLANE[i] == bank).collect();
            assert_eq!(slots.len(), 4);
            let mut gaps: Vec<usize> = (0..4)
                .map(|i| (slots[(i + 1) % 4] + 8 - slots[i]) % 8)
                .collect();
            gaps.sort();
            // In slots of 90° crank: 90°, 180°, 180° and 270°.
            assert_eq!(gaps, [1, 2, 2, 3], "bank {bank}");
        }
    }

    #[test]
    fn an_odd_fire_v10_fires_54_and_90_degrees_apart_each_bank_evenly() {
        let sound = sound(Layout::OddFireV10);
        // Crank degrees of each firing in the 720° cycle.
        let at: Vec<f32> = (0..10).map(|i| (i as f32 + sound.late[i]) * 72.0).collect();
        for i in 0..10 {
            let gap = (at[(i + 1) % 10] - at[i]).rem_euclid(720.0);
            let want = if i % 2 == 0 { 90.0 } else { 54.0 };
            assert!((gap - want).abs() < 1e-3, "firing {i}: {gap}°");
        }
        for bank in [0, 1] {
            let own: Vec<f32> = (0..10)
                .filter(|&i| sound.banks[i] == bank)
                .map(|i| at[i])
                .collect();
            for i in 0..5 {
                let gap = (own[(i + 1) % 5] - own[i]).rem_euclid(720.0);
                assert!((gap - 144.0).abs() < 1e-3, "bank {bank}: {gap}°");
            }
        }
    }

    /// A triple fires every 240° of crank down one exhaust: one and a half pulses a
    /// revolution, the order that makes its sound.
    #[test]
    fn an_inline_three_fires_every_240_degrees() {
        let sound = sound(Layout::Inline3);
        assert_eq!(sound.banks, [0, 0, 0]);
        assert!(!sound.dual && sound.delay == 0.0);
        let interval = 720.0 / sound.banks.len() as f32;
        let at: Vec<f32> = (0..3)
            .map(|i| (i as f32 + sound.late[i]) * interval)
            .collect();
        for i in 0..3 {
            let gap = (at[(i + 1) % 3] - at[i]).rem_euclid(720.0);
            assert!((gap - 240.0).abs() < 1e-3, "firing {i}: {gap}°");
        }
    }

    #[test]
    fn every_layout_fires_each_cylinder_once_a_cycle() {
        let catalogue = crate::catalogue::builtin();
        for family in &catalogue.families {
            let sound = sound(family.layout);
            let cylinders = family.versions[0].block.cylinders as usize;
            assert_eq!(sound.banks.len(), cylinders, "{}", family.name);
            assert_eq!(sound.late.len(), cylinders, "{}", family.name);
            // Two exhausts need two banks, each with half the cylinders.
            let second = sound.banks.iter().filter(|&&bank| bank == 1).count();
            if sound.dual {
                assert_eq!(second * 2, cylinders, "{}", family.name);
            }
        }
    }

    #[test]
    fn stays_in_range_and_glides() {
        let targets = Arc::new(Targets::new());
        let mut voice = EngineVoice::new(targets.clone());
        // Every engine in turn, swapped while running, every other one with straight
        // pipes, short headers, a big bore, a turbo whistling past its limit and its
        // blow-off valves hissing.
        let wild = ExhaustSound {
            muffle: 0.0,
            bore: 1.4,
            header: 400.0,
            turbine: 1.0,
            turbos: 2.0,
            vented: 1.0,
            carburetted: 1.0,
            surges: 1.0,
            diesel: 1.0,
        };
        for (i, layout) in Layout::ALL.into_iter().enumerate() {
            targets.set_layout(layout);
            if i % 2 == 1 {
                targets.set_exhaust(wild);
                targets.set_turbo(3500.0, 1.1);
                targets.set_valve(1.0);
            } else {
                targets.set_exhaust(ExhaustSound::default());
                targets.set_turbo(0.0, 0.0);
                targets.set_valve(0.0);
            }
            // Idle, then a jump to near the redline at full throttle, then lifting off.
            for (rpm, load) in [(850.0, 0.1), (6800.0, 1.0), (6000.0, 0.0)] {
                targets.set(rpm, load, 1.0);
                let mut last = voice.rpm;
                let mut peak = 0.0f32;
                for _ in 0..SAMPLE_RATE {
                    let (left, right) = voice.frame();
                    assert!(left.is_finite() && right.is_finite());
                    peak = peak.max(left.abs()).max(right.abs());
                    // Each sample moves the engine speed only a little.
                    assert!((voice.rpm - last).abs() < 5.0);
                    last = voice.rpm;
                }
                assert!(peak <= 1.0);
                // Audible, after a second (20 time constants) at the new target.
                assert!(peak > 0.05, "{layout:?} at {rpm} rpm: peak {peak}");
                assert!((voice.rpm - rpm).abs() < 1.0);
            }
            assert_eq!(voice.layout, layout);
        }
    }

    /// The stock 2-litre four with `part` in the slot called `slot`.
    fn with(slot: &str, part: usize) -> EngineHardware {
        use crate::physics::engine::parts::Parts;
        let mut parts = Parts::stock();
        let slots = &parts.catalogue.slots;
        let slot = slots.iter().position(|s| s.name == slot).unwrap();
        parts.chosen[slot] = part;
        parts.hardware()
    }

    #[test]
    fn the_exhaust_parts_change_the_sound() {
        use crate::physics::engine::parts::Parts;
        let stock = ExhaustSound::of(&Parts::stock().hardware());
        assert!((stock.bore - 1.0).abs() < 0.01, "{stock:?}");
        assert!(stock.muffle > 0.85, "{stock:?}");
        assert_eq!(stock.turbine, 0.0);
        // Less restrictive silencers and catalysts muffle less; straight pipes don't.
        let exhaust = |pipe: f32, catalyst, silencer| {
            let mut parts = Parts::stock();
            parts.flowing(pipe, catalyst, silencer);
            ExhaustSound::of(&parts.hardware())
        };
        let [sport, straight] = [Some(1.5), None].map(|silencer| exhaust(1.0, Some(1.0), silencer));
        assert!(straight.muffle < sport.muffle && sport.muffle < stock.muffle - 0.2);
        let [high_flow, no_cat] =
            [Some(1.5), None].map(|catalyst| exhaust(1.0, catalyst, Some(1.0)));
        assert!(no_cat.muffle < high_flow.muffle && high_flow.muffle < stock.muffle);
        let big_bore = exhaust(1.37, Some(1.0), Some(1.0));
        assert!(big_bore.bore > 1.1);
        let [short, long] = ["short", "long-tube"].map(|manifold| {
            let mut parts = Parts::stock();
            parts.fit_manifold(&format!("b-series.exhaust-manifold.{manifold}"));
            ExhaustSound::of(&parts.hardware())
        });
        assert!(short.header > stock.header && stock.header > long.header);
        assert_eq!(
            ExhaustSound::of(&with(crate::catalogue::TURBO_SLOT, 2)).turbine,
            1.0
        );
        // The R80's pair of turbo manifolds carries two turbos, the 10-into-1 one.
        let r80 = crate::car::CarSetup::tunable("merrow.r80").engine.parts;
        let turbos = |id: &str| {
            let mut parts = r80.clone();
            parts.manifold = (parts.family().manifolds.iter())
                .position(|m| m.id == id)
                .unwrap();
            parts.fit_turbo(2);
            ExhaustSound::of(&parts.hardware()).turbos
        };
        assert_eq!(turbos("r-series.exhaust-manifold.turbo"), 2.0);
        assert_eq!(turbos("r-series.exhaust-manifold.turbo-crossover"), 1.0);
        assert_eq!(ExhaustSound::of(&r80.hardware()).turbos, 0.0);
        // Every factory engine has a silencer and its pipes sized for it.
        let catalogue = crate::catalogue::with_every_variant();
        for family in 0..catalogue.families.len() {
            let versions = &catalogue.families[family].versions;
            for version in 0..versions.len() {
                let mut parts = Parts::of_version(&catalogue, family, version);
                parts.chosen.fill(0);
                let hardware = parts.hardware();
                let sound = ExhaustSound::of(&hardware);
                assert!(
                    (sound.bore - 1.0).abs() < 0.05,
                    "{}: {sound:?}",
                    hardware.name
                );
                assert!(sound.muffle > 0.85, "{}: {sound:?}", hardware.name);
            }
        }
    }

    /// Root mean square of both channels over a second at `rpm` and full throttle, after
    /// a second to settle.
    fn loudness(exhaust: ExhaustSound, turbo: f32) -> f32 {
        let targets = Arc::new(Targets::new());
        targets.set_layout(Layout::Inline4);
        targets.set_exhaust(exhaust);
        targets.set_turbo(turbo * 3000.0, turbo);
        targets.set(4000.0, 1.0, 1.0);
        let mut voice = EngineVoice::new(targets);
        let mut sum = 0.0;
        for i in 0..2 * SAMPLE_RATE {
            let (left, right) = voice.frame();
            assert!(left.abs() <= 1.0 && right.abs() <= 1.0);
            if i >= SAMPLE_RATE {
                sum += left * left + right * right;
            }
        }
        (sum / (2 * SAMPLE_RATE) as f32).sqrt()
    }

    #[test]
    fn straight_pipes_are_louder_and_turbos_quieter_but_whistling() {
        let stock = ExhaustSound::default();
        let straight = ExhaustSound {
            muffle: 0.0,
            ..stock
        };
        let turbo = ExhaustSound {
            turbine: 1.0,
            turbos: 1.0,
            ..stock
        };
        let quiet = loudness(stock, 0.0);
        assert!(loudness(straight, 0.0) > 1.3 * quiet);
        let turbo_quiet = loudness(turbo, 0.0);
        assert!(turbo_quiet < quiet);
        // The whistle on its own (uncorrelated with the exhaust, so their energies add):
        // there, though quiet (here, at 4000 rpm, the pipes ring loudly).
        let whistle = (loudness(turbo, 1.0).powi(2) - turbo_quiet.powi(2)).sqrt();
        assert!(whistle > 0.01 * turbo_quiet, "whistle {whistle}");
    }

    /// A factory turbo (the D23T's, on its own manifold, in the trim's tree) is heard as
    /// one fitted by a tuner: a turbine and one whistle, up to the turbo's limit. The V8
    /// beside it in the same chassis has none.
    #[test]
    fn a_factory_turbo_whistles() {
        let catalogue = crate::catalogue::builtin();
        let heard = |trim: &str| {
            let setup = crate::car::CarSetup::of_trim(&catalogue, trim).unwrap();
            crate::looks::Looks::of(&setup).engine
        };
        let four = heard("harlow.2-3t");
        assert_eq!((four.exhaust.turbine, four.exhaust.turbos), (1.0, 1.0));
        assert!(four.turbo_limit > 0.0);
        let eight = heard("harlow.5-0");
        assert_eq!(eight.layout, Layout::V8);
        assert_eq!((eight.exhaust.turbine, eight.exhaust.turbos), (0.0, 0.0));
        assert_eq!(eight.turbo_limit, 0.0);
    }

    /// Root mean square of the left channel at the start of a burst of `exhaust`'s engine
    /// standing still with its valves starting to let out `flow` (kg/s), heard from
    /// outside our car or inside: the valves alone, from 0.05 to 0.15 s (past the hiss's
    /// sharp start) and scaled back up by the burst's dying there (to its level as it
    /// starts). Silent from the first second on, the air kept up.
    fn valve_level(exhaust: ExhaustSound, flow: f32, inside: bool) -> f32 {
        let targets = Arc::new(Targets::new());
        targets.set_exhaust(exhaust);
        targets.listener.set(inside, paths::CabinShape::DEFAULT);
        targets.set(0.0, 0.0, 1.0);
        targets.set_valve(flow);
        let mut voice = EngineVoice::new(targets);
        let (mut sum, mut later) = (0.0, 0.0f32);
        let (from, to) = (SAMPLE_RATE / 20, 3 * SAMPLE_RATE / 20);
        for i in 0..2 * SAMPLE_RATE {
            let (left, right) = voice.frame();
            assert!(left.is_finite() && left.abs() <= 1.0 && right.abs() <= 1.0);
            if (from..to).contains(&i) {
                sum += left * left;
            }
            if i >= SAMPLE_RATE {
                later = later.max(left.abs());
            }
        }
        let level = (sum / (to - from) as f32).sqrt() * (0.1 / VALVE_DECAY).exp();
        assert!(later <= 0.1 * level, "still heard: {later} after {level}");
        level
    }

    /// The diverter valve is heard only with a turbo, and only while it lets air out (the
    /// throttle shut on boost; with it open the valve is shut, see
    /// `the_diverter_lets_the_boost_out_on_lifting`): a vented blow-off valve louder than
    /// the recirculating one, and either louder the more air it lets out. The whoosh is
    /// quieter outside than inside; one valve per turbo.
    #[test]
    fn a_diverter_valve_is_heard_as_it_lets_the_boost_out() {
        let recirculating = ExhaustSound {
            turbine: 1.0,
            turbos: 1.0,
            ..ExhaustSound::default()
        };
        let vented = ExhaustSound {
            vented: 1.0,
            ..recirculating
        };
        let none = ExhaustSound {
            vented: 1.0,
            ..ExhaustSound::default()
        };
        assert_eq!(valve_level(none, 0.15, false), 0.0);
        assert_eq!(valve_level(vented, 0.0, false), 0.0);
        assert_eq!(valve_level(recirculating, 0.0, true), 0.0);
        let whoosh = valve_level(recirculating, VALVE_FLOW, false);
        let hiss = valve_level(vented, VALVE_FLOW, false);
        assert!(whoosh > 0.0 && hiss > 4.0 * whoosh, "{whoosh} {hiss}");
        for exhaust in [recirculating, vented] {
            let puff = valve_level(exhaust, 0.4 * VALVE_FLOW, false);
            let full = valve_level(exhaust, VALVE_FLOW, false);
            assert!(full > 10.0 * puff && puff > 0.0, "{puff} {full}");
        }
        // As set, near enough.
        assert!((hiss / (GAIN * HISS) - 1.0).abs() < 0.3, "{hiss}");
        let set = GAIN * WHOOSH * WHOOSH_OUTSIDE;
        assert!((whoosh / set - 1.0).abs() < 0.3, "{whoosh} for {set}");
        // Inside the whoosh comes through the cabin more than the hiss does.
        let inside = valve_level(recirculating, VALVE_FLOW, true);
        let hiss_inside = valve_level(vented, VALVE_FLOW, true);
        assert!(
            inside / whoosh > hiss_inside / hiss,
            "{inside} {hiss_inside}"
        );
        // Twin turbos letting out twice the air: two valves, √2 as loud as one.
        let twins = ExhaustSound {
            turbos: 2.0,
            ..vented
        };
        let two = valve_level(twins, 2.0 * VALVE_FLOW, false);
        assert!(
            (two / hiss / 2f32.sqrt() - 1.0).abs() < 0.15,
            "{two} {hiss}"
        );
    }

    /// The D23T's valves against its exhaust at idle and its whistle (printed for the
    /// notes): the hiss of a full lift at least as loud as the exhaust idling, the
    /// whoosh well under it.
    #[test]
    fn a_blow_off_valve_is_as_loud_as_the_idle() {
        let catalogue = crate::catalogue::builtin();
        let setup = crate::car::CarSetup::of_trim(&catalogue, "harlow.2-3t").unwrap();
        let character = crate::looks::Looks::of(&setup).engine;
        let targets = Arc::new(Targets::new());
        let run = EngineRun {
            running: true,
            rpm: 850.0,
            fill: crate::physics::drivetrain::fill_for(0.12),
            turbo_speed: 0.0,
            diverted: 0.0,
            dead: 0,
            cut: false,
        };
        targets.hear(&character, &run, 1.0);
        let mut voice = EngineVoice::new(targets);
        let mut sum = 0.0;
        for i in 0..2 * SAMPLE_RATE {
            let (left, _) = voice.frame();
            if i >= SAMPLE_RATE {
                sum += left * left;
            }
        }
        let idle = (sum / SAMPLE_RATE as f32).sqrt();
        let exhaust = character.exhaust;
        let whoosh = valve_level(exhaust, VALVE_FLOW, false);
        let whoosh_inside = valve_level(exhaust, VALVE_FLOW, true);
        let vented = ExhaustSound {
            vented: 1.0,
            ..exhaust
        };
        let hiss = valve_level(vented, VALVE_FLOW, false);
        let db = |x: f32| 20.0 * (x / idle).log10();
        println!(
            "D23T idle {idle:.4}; whoosh {:.1} dB (inside {:.1}), hiss {:.1} dB, whistle at \
             its limit {:.1} dB",
            db(whoosh),
            db(whoosh_inside),
            db(hiss),
            db(GAIN * WHISTLE),
        );
        assert!(
            hiss >= idle && whoosh < 0.5 * idle,
            "{idle} {whoosh} {hiss}"
        );
    }

    /// The D23T's engine model through a pull on boost, then 3 s with the throttle shut at
    /// 3000 rpm and 3 s idling: each diverter valve is heard as a burst as the throttle
    /// shuts, gone within a second, though the valve stays open and the still-spinning
    /// compressor keeps pumping air round it; a short blip of the throttle while
    /// coasting brings no more than a faint puff.
    #[test]
    fn a_diverter_valve_bursts_and_falls_silent_while_coasting() {
        use crate::physics::engine::{Engine, EngineBuild};
        let catalogue = crate::catalogue::with_every_variant();
        let setup = crate::car::CarSetup::of_trim(&catalogue, "harlow.2-3t").unwrap();
        const TICK: f32 = 1.0 / 60.0;
        // (Seconds, engine speed, throttle.)
        let program = [
            (2.0, 4000.0, 1.0),
            (3.0, 3000.0, 0.0),
            (3.0, 850.0, 0.0),
            (0.2, 3000.0, 0.3),
            (1.5, 3000.0, 0.0),
        ];
        for valve in [0, 1] {
            let mut parts = setup.engine.parts.clone();
            parts.chosen[crate::catalogue::DIVERTER] = valve;
            let build = EngineBuild::of_parts(&parts);
            let exhaust = ExhaustSound::of(&build.hardware);
            assert_eq!(exhaust.vented, valve as f32);
            let targets = Arc::new(Targets::new());
            targets.set_exhaust(exhaust);
            let mut voice = EngineVoice::new(targets.clone());
            let mut engine = Engine::default();
            for _ in 0..240 {
                engine.step(&build, 0.0, 850.0, true, 1.0 / 120.0);
            }
            // Each segment's root mean squares over a tenth of a second, and the air.
            let per_tick = (TICK * SAMPLE_RATE as f32) as usize;
            let mut segments = Vec::new();
            for &(length, rpm, throttle) in &program {
                let (mut levels, mut sum, mut most) = (Vec::new(), 0.0, 0.0f32);
                for tick in 0..(length / TICK).round() as usize {
                    for _ in 0..2 {
                        engine.step(&build, throttle, rpm, true, TICK / 2.0);
                    }
                    most = most.max(engine.diverted);
                    targets.set_valve(engine.diverted);
                    for _ in 0..per_tick {
                        let sample = voice.valve(1.0, 0.0);
                        sum += sample * sample;
                    }
                    if tick % 6 == 5 {
                        levels.push((sum / (6 * per_tick) as f32).sqrt());
                        sum = 0.0;
                    }
                }
                segments.push((levels, most));
            }
            let (burst, lifted) = (
                segments[1].0[..3].iter().cloned().fold(0.0, f32::max),
                segments[1].1,
            );
            // The burst as the throttle shuts; the valve still lets air out idling.
            let (_, idling) = segments[2];
            assert!(burst > 0.002, "{valve}: {burst}");
            assert!(
                idling > 0.005,
                "{valve}: the valve lets out {idling} kg/s idling"
            );
            let after =
                |levels: &[f32], from: usize| levels[from..].iter().cloned().fold(0.0, f32::max);
            let coasting = after(&segments[1].0, 10);
            let idle = after(&segments[2].0, 0);
            assert!(
                coasting < burst / 20.0 && idle < burst / 100.0,
                "{valve}: {burst} lifting ({lifted} kg/s), then {coasting} coasting, {idle} \
                 idling"
            );
            let blip = after(&segments[4].0, 0);
            assert!(blip < burst / 10.0, "{valve}: {burst}, a blip {blip}");
            println!(
                "valve {valve}: lift {lifted:.3} kg/s, burst {burst:.4}, coasting {coasting:.6}, \
                 idle {idle:.6}, blip {blip:.5} ({:.3} kg/s)",
                segments[4].1
            );
        }
    }

    #[test]
    fn the_whistle_is_as_loud_as_set_at_any_pitch() {
        // No firings (the engine at a standstill), just the whistle at the shaft's limit.
        for revolutions in [1000.0, 3000.0, 6000.0] {
            let targets = Arc::new(Targets::new());
            targets.set_turbo(revolutions, 1.0);
            targets.set(0.0, 1.0, 1.0);
            let mut voice = EngineVoice::new(targets);
            let mut sum = 0.0;
            for i in 0..2 * SAMPLE_RATE {
                let (left, _) = voice.frame();
                if i >= SAMPLE_RATE {
                    sum += left * left;
                }
            }
            let rms = (sum / SAMPLE_RATE as f32).sqrt();
            let set = GAIN * WHISTLE;
            assert!(
                (rms / set - 1.0).abs() < 0.3,
                "{revolutions}: {rms} for {set}"
            );
        }
    }

    #[test]
    fn twin_turbos_whistle_apart_one_on_each_bank() {
        // RMS of each channel and their correlation, the whistle alone at 3000 rev/s.
        let heard = |layout: Layout, turbos: f32| {
            let targets = Arc::new(Targets::new());
            targets.set_layout(layout);
            targets.set_exhaust(ExhaustSound {
                turbine: 1.0,
                turbos,
                ..ExhaustSound::default()
            });
            targets.set_turbo(3000.0, 1.0);
            targets.set(0.0, 1.0, 1.0);
            let mut voice = EngineVoice::new(targets);
            let (mut ll, mut rr, mut lr) = (0.0, 0.0, 0.0);
            for i in 0..2 * SAMPLE_RATE {
                let (left, right) = voice.frame();
                if i >= SAMPLE_RATE {
                    ll += left * left;
                    rr += right * right;
                    lr += left * right;
                }
            }
            let n = SAMPLE_RATE as f32;
            ((ll / n).sqrt(), (rr / n).sqrt(), lr / (ll * rr).sqrt())
        };
        let set = GAIN * WHISTLE;
        let (one, _, same) = heard(Layout::V8, 1.0);
        assert!((one / set - 1.0).abs() < 0.3 && same > 0.99, "{one} {same}");
        // On a V each bank's turbo on its side, as loud there as one, the two unalike.
        let (left, right, alike) = heard(Layout::V8, 2.0);
        for side in [left, right] {
            assert!((side / set - 1.0).abs() < 0.3, "{side}");
        }
        assert!(alike.abs() < 0.3, "{alike}");
        // From one pipe, the two together as loud as one.
        let (both, _, _) = heard(Layout::Inline4, 2.0);
        assert!((both / set - 1.0).abs() < 0.3, "{both}");
    }

    #[test]
    fn other_cars_are_panned_quieter_and_duller_further_away() {
        let (near, near_cutoff, _) = placed(3.0, 0.0);
        let (far, far_cutoff, _) = placed(100.0, 0.0);
        assert_eq!(near, 1.0);
        assert!(far < 0.1 * near && far_cutoff < 0.5 * near_cutoff);
        assert_eq!(placed(HEARING, 0.0).0, 0.0);
        let (_, _, coming) = placed(50.0, 30.0);
        let (_, _, going) = placed(50.0, -30.0);
        assert!(coming > 1.05 && going < 0.95);

        // All the way to the right: nothing on the left.
        let targets = Arc::new(Targets::new());
        targets.set_layout(Layout::V8);
        targets.set(3000.0, 0.5, 1.0);
        targets.set_place(1.0, 5000.0, 1.1);
        let mut voice = EngineVoice::new(targets);
        let (mut left, mut right) = (0.0f32, 0.0f32);
        for _ in 0..SAMPLE_RATE {
            let (l, r) = voice.frame();
            assert!(l.is_finite() && r.is_finite() && r.abs() <= 1.0);
            left = left.max(l.abs());
            right = right.max(r.abs());
        }
        assert!(right > 0.05 && left < 0.01 * right, "{left} {right}");
    }

    /// The engine sound of `trim`'s factory engine.
    fn character_of(trim: &str) -> EngineCharacter {
        let catalogue = crate::catalogue::builtin();
        let setup = crate::car::CarSetup::of_trim(&catalogue, trim).unwrap();
        crate::looks::Looks::of(&setup).engine
    }

    /// `seconds` of an engine running steadily at `rpm` and `fill`.
    fn steady(seconds: f32, run: EngineRun) -> Vec<EngineRun> {
        vec![run; (seconds * 60.0) as usize]
    }

    /// Renders a four (the Vireo 2.0's) and a V8 (the Harlow 5.0's) with a dead cylinder
    /// to `<MISFIRE_WAV>/misfire-<engine>.wav` (default `misfire-wav`): idling healthy,
    /// idling with the cylinder dead, then at 3000 rpm on light throttle with it dead.
    #[test]
    #[ignore]
    fn write_misfire_wavs() {
        let dir = std::env::var("MISFIRE_WAV").unwrap_or("misfire-wav".into());
        std::fs::create_dir_all(&dir).unwrap();
        for (trim, name) in [("vireo.2-0", "four"), ("harlow.5-0", "v8")] {
            let character = character_of(trim);
            let run = |rpm: f32, load: f32, dead: u16| EngineRun {
                running: true,
                rpm,
                fill: crate::physics::drivetrain::fill_for(load),
                dead,
                ..EngineRun::default()
            };
            let mut runs = steady(1.5, run(850.0, 0.12, 0));
            runs.extend(steady(2.5, run(850.0, 0.12, 0b10)));
            runs.extend(steady(2.5, run(3000.0, 0.3, 0b10)));
            let path = std::path::Path::new(&dir).join(format!("misfire-{name}.wav"));
            write_wav(&path, &render(&character, &runs));
            println!("{}", path.display());
        }
    }

    /// A firing heard: when (s), its place in the cycle, its strength, its bang and its
    /// knock (a diesel's).
    #[derive(Debug)]
    struct Firing {
        at: f32,
        cylinder: usize,
        strength: f32,
        bang: f32,
        knock: f32,
    }

    /// The firings of a four over `seconds`, running as `run` says at each time (s; the
    /// targets set 60 times a second), from the second second on.
    fn firings_of(
        exhaust: ExhaustSound,
        seconds: f32,
        run: impl Fn(f32) -> EngineRun,
    ) -> Vec<Firing> {
        let character = EngineCharacter {
            layout: Layout::Inline4,
            exhaust,
            turbo_limit: 0.0,
            displacement: EngineHardware::default().displacement(),
            whine: 0.0,
            leaves: Vec3::ZERO,
        };
        let targets = Arc::new(Targets::new());
        let mut voice = EngineVoice::new(targets.clone());
        let mut firings = Vec::new();
        let per_tick = SAMPLE_RATE / 60;
        for i in 0..(seconds * SAMPLE_RATE as f32) as u32 {
            let at = i as f32 / SAMPLE_RATE as f32;
            if i % per_tick == 0 {
                targets.hear(&character, &run(at), 1.0);
            }
            let before = voice.cycle.floor();
            voice.frame();
            if at >= 1.0 && voice.cycle.floor() != before {
                let bank = &voice.banks[0];
                firings.push(Firing {
                    at,
                    cylinder: voice.cycle.floor() as usize,
                    strength: bank.strength,
                    bang: bank.bang,
                    knock: voice.knock,
                });
            }
        }
        firings
    }

    /// A four running steadily at `rpm` and `fill`.
    fn running(rpm: f32, fill: f32) -> EngineRun {
        EngineRun {
            running: true,
            rpm,
            fill,
            ..EngineRun::default()
        }
    }

    /// The strength of each firing over a second of a four at 1500 rpm with `dead`
    /// cylinders, by its place in the cycle.
    fn firings(dead: u16) -> Vec<(usize, f32)> {
        let run = EngineRun {
            dead,
            ..running(1500.0, 0.5)
        };
        let firings = firings_of(ExhaustSound::default(), 2.0, |_| run);
        assert!(
            firings.iter().all(|firing| firing.bang == 0.0),
            "{firings:?}"
        );
        (firings.iter())
            .map(|firing| (firing.cylinder, firing.strength))
            .collect()
    }

    /// A dog box's ignition cut cracks in the exhaust as it starts and as the spark comes
    /// back, crackling a little between, its firings missed; without a cut nothing bangs.
    #[test]
    fn an_ignition_cut_cracks() {
        let cut = |at: f32| (1.5..1.75).contains(&at);
        let firings = firings_of(ExhaustSound::default(), 2.5, |at| EngineRun {
            cut: cut(at),
            ..running(7000.0, if cut(at) { 0.0 } else { 1.0 })
        });
        let full = CRACK * EngineHardware::default().displacement() / 4.0 / CYLINDER;
        // The first firing cut and the first fired again crack (the targets come at 60
        // a second, so within a tick of the cut's edges).
        let start = firings.iter().find(|firing| firing.bang > 0.0).unwrap();
        assert!((1.5..1.52).contains(&start.at), "{start:?}");
        assert!((start.bang / full - 1.0).abs() < 1e-3, "{start:?}");
        let back = (firings.iter())
            .filter(|firing| firing.at > 1.75)
            .find(|firing| firing.bang > 0.0)
            .unwrap();
        assert!(back.at < 1.77, "{back:?}");
        assert!(
            (back.bang / full / CRACK_BACK - 1.0).abs() < 1e-3,
            "{back:?}"
        );
        // Between them a few crackles, the firings missed.
        let during: Vec<&Firing> = (firings.iter())
            .filter(|firing| firing.at > start.at && firing.at < back.at)
            .collect();
        let crackles = during.iter().filter(|firing| firing.bang > 0.0).count();
        assert!(
            crackles >= 2 && crackles < during.len() / 3,
            "{crackles} of {}",
            during.len()
        );
        let fired = firings
            .iter()
            .find(|firing| firing.at > 1.2)
            .unwrap()
            .strength;
        assert!(during.iter().all(|firing| firing.strength < 0.2 * fired));
        // Nothing else bangs: before, after, or without a cut at all.
        assert_eq!(
            firings.iter().filter(|firing| firing.bang > 0.0).count(),
            crackles + 2
        );
        let uncut = firings_of(ExhaustSound::default(), 2.5, |at| {
            running(7000.0, if cut(at) { 0.0 } else { 1.0 })
        });
        assert!(uncut.iter().all(|firing| firing.bang == 0.0));
    }

    /// A diesel knocks at every firing it fires, the hardest at idle revs and under load,
    /// never on the overrun's fuel cut nor at a missed firing; petrol never knocks.
    #[test]
    fn a_diesel_clatters_at_each_firing() {
        let diesel = ExhaustSound {
            diesel: 1.0,
            ..ExhaustSound::default()
        };
        let idle = crate::physics::drivetrain::fill_for(0.0);
        let full = crate::physics::drivetrain::fill_for(1.0);
        let knocks = |exhaust: ExhaustSound, run: EngineRun| {
            let firings = firings_of(exhaust, 2.0, |_| run);
            assert!(firings.len() > 10);
            let mean =
                firings.iter().map(|firing| firing.knock).sum::<f32>() / firings.len() as f32;
            (firings, mean)
        };
        let (firings, at_idle) = knocks(diesel, running(700.0, idle));
        assert!(firings.iter().all(|firing| firing.knock > 0.0));
        let (_, revving) = knocks(diesel, running(2500.0, idle));
        assert!(
            (revving / at_idle / KNOCK_HIGH - 1.0).abs() < 0.1,
            "{revving} {at_idle}"
        );
        let (_, loaded) = knocks(diesel, running(700.0, full));
        assert!(
            (loaded / at_idle * KNOCK_IDLE - 1.0).abs() < 0.1,
            "{loaded} {at_idle}"
        );
        let (_, overrun) = knocks(diesel, running(2500.0, 0.05));
        assert_eq!(overrun, 0.0);
        let dead = EngineRun {
            dead: 0b10,
            ..running(1500.0, idle)
        };
        let (firings, _) = knocks(diesel, dead);
        for firing in &firings {
            assert_eq!(firing.knock > 0.0, firing.cylinder != 1, "{firing:?}");
        }
        for run in [running(700.0, idle), running(2500.0, full)] {
            let (_, petrol) = knocks(ExhaustSound::default(), run);
            assert_eq!(petrol, 0.0);
        }
    }

    /// A carburettor pops now and then lifting off at high revs, fading as they drop; not
    /// on the gas, not at idle, never with injection.
    #[test]
    fn a_carburettor_pops_on_the_overrun() {
        let carburetted = ExhaustSound {
            carburetted: 1.0,
            ..ExhaustSound::default()
        };
        let pops = |exhaust: ExhaustSound, rpm: f32, fill: f32| {
            let firings = firings_of(exhaust, 3.0, |_| running(rpm, fill));
            assert!(firings.len() > 40);
            let pops = firings.iter().filter(|firing| firing.bang > 0.0).count();
            pops as f32 / firings.len() as f32
        };
        let lifting = pops(carburetted, 5000.0, 0.1);
        assert!(
            (lifting / POP_CHANCE - 1.0).abs() < 0.4,
            "{lifting} of the firings"
        );
        let lower = pops(carburetted, 3500.0, 0.1);
        assert!(lower > 0.0 && lower < 0.8 * lifting, "{lower} {lifting}");
        assert_eq!(pops(carburetted, 5000.0, 0.8), 0.0);
        assert_eq!(pops(carburetted, 900.0, 0.1), 0.0);
        assert_eq!(pops(ExhaustSound::default(), 5000.0, 0.1), 0.0);
    }

    /// Renders the Corwin 4.7's carburetted V8 (the engine model itself, its throttle
    /// driven) to `<POPS_WAV>/pops.wav` (default `pops-wav`): idling, a pull from 2500 to
    /// 5500 rpm and lifting off there, coasting down to idle; then two blips to 5000 and
    /// lifting; the same with injection as `pops-injected.wav`.
    #[test]
    #[ignore]
    fn write_pops_wavs() {
        use crate::physics::engine::Engine;
        let dir = std::env::var("POPS_WAV").unwrap_or("pops-wav".into());
        std::fs::create_dir_all(&dir).unwrap();
        let catalogue = crate::catalogue::builtin();
        let setup = crate::car::CarSetup::of_trim(&catalogue, "corwin.4-7").unwrap();
        let build = &setup.engine.build;
        assert!(build.hardware.carburettor.is_some());
        const TICK: f32 = 1.0 / 60.0;
        const IDLE: f32 = 750.0;
        type Segment = (f32, fn(f32) -> (f32, f32));
        let program: [Segment; 6] = [
            (1.0, |_| (IDLE, 0.0)),
            (3.0, |t| (2500.0 + 1000.0 * t, 1.0)),
            (4.0, |t| (5500.0 - 1200.0 * t, 0.0)),
            (1.0, |_| (IDLE, 0.0)),
            (1.5, |t| {
                let t = t % 0.75;
                if t < 0.25 {
                    (IDLE + (5000.0 - IDLE) * t / 0.25, 1.0)
                } else {
                    (5000.0 + (IDLE - 5000.0) * ((t - 0.25) / 0.5), 0.0)
                }
            }),
            (1.0, |_| (IDLE, 0.0)),
        ];
        let mut engine = Engine::default();
        for _ in 0..240 {
            engine.step(build, 0.0, IDLE, true, 1.0 / 120.0);
        }
        let mut runs = Vec::new();
        for (length, at) in &program {
            for tick in 0..(length / TICK) as usize {
                let (rpm, throttle) = at(tick as f32 * TICK);
                for _ in 0..2 {
                    engine.step(build, throttle, rpm, true, TICK / 2.0);
                }
                let cycle = engine.cycle(build, rpm);
                let fill = if cycle.indicated > 0.0 {
                    cycle.load
                } else {
                    0.0
                };
                if throttle == 0.0 && tick % 30 == 0 {
                    println!("{rpm:.0} rpm off the throttle: fill {fill:.3}");
                }
                runs.push(EngineRun {
                    running: true,
                    rpm,
                    fill,
                    ..EngineRun::default()
                });
            }
        }
        let character = crate::looks::Looks::of(&setup).engine;
        let injected = EngineCharacter {
            exhaust: ExhaustSound {
                carburetted: 0.0,
                ..character.exhaust
            },
            ..character
        };
        for (character, name) in [(character, "pops"), (injected, "pops-injected")] {
            let path = std::path::Path::new(&dir).join(format!("{name}.wav"));
            write_wav(&path, &render(&character, &runs));
            println!("{}", path.display());
        }
    }

    /// Root mean square over 10 ms windows of the flutter of `exhaust`'s turbo over a
    /// second from lifting off (the cylinders filling to `lifted`), after half a second on
    /// the gas (filling to `open`); and the flutter's largest sample on the gas.
    fn flutter_beats(exhaust: ExhaustSound, open: f32, lifted: f32) -> (Vec<f32>, f32) {
        let mut voice = EngineVoice::new(Arc::new(Targets::new()));
        voice.exhaust = exhaust;
        voice.fill = open;
        let mut most = 0.0f32;
        for _ in 0..SAMPLE_RATE / 2 {
            most = most.max(voice.flutter(1.0).abs());
        }
        voice.fill = lifted;
        let window = SAMPLE_RATE as usize / 100;
        let mut windows = Vec::new();
        let mut sum = 0.0;
        for i in 0..SAMPLE_RATE as usize {
            let flutter = voice.flutter(1.0);
            assert!(flutter.is_finite() && flutter.abs() < 1.0);
            sum += flutter * flutter;
            if (i + 1) % window == 0 {
                windows.push((sum / window as f32).sqrt());
                sum = 0.0;
            }
        }
        (windows, most)
    }

    /// A turbo without a diverter valve flutters as the throttle shuts on boost: in beats,
    /// dying away with the boost, louder and quicker the more boost it shut on. None on the
    /// gas, with a valve, lifting off boost, or without a turbo.
    #[test]
    fn a_turbo_without_a_diverter_flutters_on_lifting() {
        let turbo = ExhaustSound {
            turbine: 1.0,
            turbos: 1.0,
            ..ExhaustSound::default()
        };
        let bare = ExhaustSound {
            surges: 1.0,
            ..turbo
        };
        let rms = |windows: &[f32]| {
            (windows.iter().map(|x| x * x).sum::<f32>() / windows.len() as f32).sqrt()
        };
        let (lifted, on_the_gas) = flutter_beats(bare, 1.8, 0.0);
        assert_eq!(on_the_gas, 0.0);
        let start = rms(&lifted[..25]);
        assert!(start > 0.2 * FLUTTER, "{start}");
        // Dying with the boost.
        let end = rms(&lifted[75..]);
        assert!(end < 0.3 * start, "{start} {end}");
        // In beats: loud windows and nearly silent ones, at about the fastest pace at
        // first.
        let first = &lifted[..30];
        let loud = first.iter().copied().fold(0.0, f32::max);
        let quiet = first.iter().copied().fold(f32::MAX, f32::min);
        assert!(quiet < 0.2 * loud, "{quiet} {loud}");
        let onsets = (first.windows(2))
            .filter(|pair| pair[1] > 0.5 * loud && pair[0] <= 0.5 * loud)
            .count();
        let fastest = FLUTTER_RATE.1 * 0.3;
        assert!((onsets as f32 - fastest).abs() <= 2.0, "{onsets} beats");
        // Less boost, less flutter; none lifting off boost.
        let (less, _) = flutter_beats(bare, 1.3, 0.0);
        let less = rms(&less[..25]);
        assert!(less > 0.0 && less < 0.7 * start, "{less} {start}");
        assert_eq!(rms(&flutter_beats(bare, 0.9, 0.0).0), 0.0);
        assert_eq!(rms(&flutter_beats(turbo, 1.8, 0.0).0), 0.0);
        let no_turbo = ExhaustSound {
            surges: 1.0,
            ..ExhaustSound::default()
        };
        assert_eq!(rms(&flutter_beats(no_turbo, 1.8, 0.0).0), 0.0);
    }

    /// Renders the D23T (the Harlow 2.3T's) without a diverter valve (the engine model
    /// itself, as `write_blow_off_wavs` does) to `<FLUTTER_WAV>/flutter.wav` (default
    /// `flutter-wav`): idling, a pull on full throttle from 2500 to 5500 rpm and lifting
    /// off there, idling, a stab of boost at 3500 and lifting, idling.
    #[test]
    #[ignore]
    fn write_flutter_wav() {
        use crate::physics::engine::{Engine, EngineBuild};
        let catalogue = crate::catalogue::with_every_variant();
        let dir = std::env::var("FLUTTER_WAV").unwrap_or("flutter-wav".into());
        std::fs::create_dir_all(&dir).unwrap();
        const TICK: f32 = 1.0 / 60.0;
        const IDLE: f32 = 850.0;
        let setup = crate::car::CarSetup::of_trim(&catalogue, "harlow.2-3t").unwrap();
        let mut parts = setup.engine.parts.clone();
        parts.chosen[crate::catalogue::DIVERTER] = crate::catalogue::NO_DIVERTER;
        let build = EngineBuild::of_parts(&parts);
        let hardware = &build.hardware;
        assert!(hardware.turbo.is_some_and(|turbo| turbo.diverter.is_none()));
        let character = EngineCharacter {
            layout: setup.engine.parts.family().layout,
            exhaust: ExhaustSound::of(hardware),
            turbo_limit: hardware.turbo.map_or(0.0, |turbo| turbo.max_speed()),
            displacement: hardware.displacement(),
            whine: 0.0,
            leaves: Vec3::ZERO,
        };
        type Segment = (f32, fn(f32) -> (f32, f32));
        let program: [Segment; 6] = [
            (1.0, |_| (IDLE, 0.0)),
            (4.0, |t| (2500.0 + 750.0 * t, 1.0)),
            (2.5, |t| {
                (5500.0 + (IDLE - 5500.0) * (t / 2.0).min(1.0), 0.0)
            }),
            (1.5, |t| {
                (3500.0 + 300.0 * t, if t > 0.3 { 1.0 } else { 0.0 })
            }),
            (2.0, |t| {
                (3950.0 + (IDLE - 3950.0) * (t / 1.5).min(1.0), 0.0)
            }),
            (1.0, |_| (IDLE, 0.0)),
        ];
        let mut engine = Engine::default();
        for _ in 0..240 {
            engine.step(&build, 0.0, IDLE, true, 1.0 / 120.0);
        }
        let mut runs = Vec::new();
        for (length, at) in &program {
            for tick in 0..(length / TICK) as usize {
                let (rpm, throttle) = at(tick as f32 * TICK);
                for _ in 0..2 {
                    engine.step(&build, throttle, rpm, true, TICK / 2.0);
                }
                let cycle = engine.cycle(&build, rpm);
                let fill = if cycle.indicated > 0.0 {
                    cycle.load
                } else {
                    0.0
                };
                if tick % 15 == 0 {
                    println!(
                        "{rpm:.0} rpm, throttle {throttle}: fill {fill:.2}, shaft {:.2}",
                        engine.turbo_speed / character.turbo_limit
                    );
                }
                runs.push(EngineRun {
                    running: true,
                    rpm,
                    fill,
                    turbo_speed: engine.turbo_speed,
                    ..EngineRun::default()
                });
            }
        }
        let path = std::path::Path::new(&dir).join("flutter.wav");
        write_wav(&path, &render(&character, &runs));
        println!("{}", path.display());
    }

    /// A dead cylinder's firing is missed, a puff where the others fire: the rhythm
    /// limps. With every cylinder alive all fire alike.
    #[test]
    fn a_dead_cylinder_misses_its_firings() {
        let healthy = firings(0);
        let weakest = healthy.iter().map(|f| f.1).fold(f32::MAX, f32::min);
        assert!(healthy.len() > 40, "{}", healthy.len());
        assert!(weakest > 0.5, "{healthy:?}");
        let limping = firings(0b100);
        for &(cylinder, strength) in &limping {
            if cylinder == 2 {
                assert!(strength < 0.3 * weakest, "{limping:?}");
            } else {
                assert!(strength > weakest * 0.8, "{limping:?}");
            }
        }
        assert!(limping.iter().filter(|f| f.0 == 2).count() >= 10);
    }

    /// What the sound costs in a town with traffic, per second of audio: our engine
    /// cruising from the chase camera, six other cars' (four inline fours, a V8, a diesel
    /// rig) driving around 10 to 90 m off, the effects with nothing happening and the
    /// ambience's town. Targets change at 60 Hz as in the game. Prints µs per second of
    /// audio per voice kind (`--nocapture`); run it alone, three times. On the web as
    /// `sim::same_bits` is, with `-- --include-ignored sound_cost`.
    #[cfg_attr(not(target_arch = "wasm32"), test)]
    #[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
    #[ignore]
    fn sound_cost() {
        use bevy::platform::time::Instant;
        const SECONDS: usize = 15;
        const TICK: usize = SAMPLE_RATE as usize / 60;
        let listener = Arc::new(paths::Listener::default());
        let four = EngineCharacter {
            layout: Layout::Inline4,
            exhaust: ExhaustSound::default(),
            turbo_limit: 0.0,
            displacement: 0.0016,
            whine: 0.0,
            leaves: Vec3::ZERO,
        };
        let v8 = EngineCharacter {
            layout: Layout::V8,
            displacement: 0.005,
            ..four
        };
        let rig = EngineCharacter {
            layout: Layout::Inline6,
            exhaust: ExhaustSound {
                diesel: 1.0,
                ..ExhaustSound::default()
            },
            displacement: 0.012,
            ..four
        };
        // (Character, rpm, load, distance (m), how it moves: rad/s round the camera.)
        let others = [
            (four, 1800.0, 0.3, 12.0, 0.3),
            (four, 2400.0, 0.5, 25.0, -0.2),
            (four, 900.0, 0.1, 40.0, 0.1),
            (four, 3000.0, 0.6, 70.0, 0.15),
            (v8, 2000.0, 0.4, 35.0, -0.25),
            (rig, 1300.0, 0.7, 55.0, 0.12),
        ];
        let run = |rpm: f32, load: f32| EngineRun {
            running: true,
            rpm,
            fill: crate::physics::drivetrain::fill_for(load),
            ..default()
        };
        let time = |mut frame: Box<dyn FnMut(usize) -> (f32, f32) + '_>| {
            for i in 0..SAMPLE_RATE as usize {
                frame(i);
            }
            // The median second's (the machine's hiccups aside).
            let mut costs = Vec::new();
            let mut sum = 0.0f64;
            for second in 1..=SECONDS {
                let start = Instant::now();
                for i in 0..SAMPLE_RATE as usize {
                    let (left, right) = frame(second * SAMPLE_RATE as usize + i);
                    sum += f64::from(left * left + right * right);
                }
                costs.push(start.elapsed().as_secs_f64() * 1e6);
            }
            costs.sort_by(f64::total_cmp);
            let rms = (sum / (2 * SECONDS * SAMPLE_RATE as usize) as f64).sqrt();
            (costs[SECONDS / 2], rms)
        };

        let ours = Arc::new(Targets::heard_by(listener.clone()));
        ours.set_ground(paths::ground_delay(Vec3::ZERO, Vec3::new(0.0, 2.5, 9.0)));
        let mut voice = EngineVoice::new(ours.clone());
        let (our_cost, our_rms) = time(Box::new(|i| {
            if i % TICK == 0 {
                let t = i as f32 / SAMPLE_RATE as f32;
                ours.hear(&four, &run(2500.0 + 500.0 * (0.7 * t).sin(), 0.3), 1.0);
            }
            voice.frame()
        }));

        let mut other_costs = Vec::new();
        for &(character, rpm, load, distance, turning) in &others {
            let targets = Arc::new(Targets::heard_by(listener.clone()));
            let mut last = distance;
            let place = |t: f32, last: &mut f32| {
                let distance = distance * (1.0 + 0.3 * (0.5 * t).sin());
                let closing = (*last - distance) * 60.0;
                *last = distance;
                let (volume, cutoff, doppler) = placed(distance, closing);
                targets.hear(
                    &character,
                    &run(rpm * (1.0 + 0.1 * (0.9 * t).sin()), load),
                    volume,
                );
                targets.set_place((turning * t).sin(), cutoff, doppler);
                targets.set_ground(paths::ground_delay(
                    Vec3::ZERO,
                    Vec3::new(0.0, 1.5, distance),
                ));
            };
            place(0.0, &mut last);
            let mut voice = EngineVoice::new(targets.clone());
            other_costs.push(time(Box::new(|i| {
                if i % TICK == 0 {
                    place(i as f32 / SAMPLE_RATE as f32, &mut last);
                }
                voice.frame()
            })));
        }
        let mut effects = effects::town_voice(listener.clone());
        let (effects_cost, effects_rms) = time(Box::new(|_| effects()));
        let mut ambience = ambience::town_voice();
        let (ambience_cost, ambience_rms) = time(Box::new(|_| ambience()));

        let others_cost: f64 = other_costs.iter().map(|c| c.0).sum();
        let total = our_cost + others_cost + effects_cost + ambience_cost;
        use std::fmt::Write;
        let mut out = String::from("µs per second of audio (RMS):\n");
        let _ = writeln!(out, "  our engine   {our_cost:7.0} ({our_rms:.4})");
        for ((cost, rms), (character, ..)) in other_costs.iter().zip(&others) {
            let layout = format!("{:?}", character.layout);
            let _ = writeln!(out, "  other {layout:<7}{cost:7.0} ({rms:.4})");
        }
        let _ = writeln!(out, "  others       {others_cost:7.0}");
        let _ = writeln!(out, "  effects      {effects_cost:7.0} ({effects_rms:.4})");
        let _ = writeln!(
            out,
            "  ambience     {ambience_cost:7.0} ({ambience_rms:.4})"
        );
        let _ = write!(out, "  total        {total:7.0}");
        #[cfg(not(target_arch = "wasm32"))]
        println!("{out}");
        #[cfg(target_arch = "wasm32")]
        wasm_bindgen_test::console_log!("{out}");
    }
    /// Sound switched off pauses the output once the voices have faded, and the paused
    /// mixer isn't stepped at all; switched on, it plays again and fades in without a
    /// click. Through the game's sending, the mixer and rodio's own player, as the game
    /// plays it natively.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn sound_off_stops_stepping_the_voices() {
        use bevy::time::TimeUpdateStrategy;
        use rodio::{ChannelCount, SampleRate, Source};
        use std::sync::atomic::AtomicUsize;
        use std::time::Duration;

        /// The mixer, counting the samples taken from it.
        struct Counted(output::Stream, Arc<AtomicUsize>);
        impl Iterator for Counted {
            type Item = f32;
            fn next(&mut self) -> Option<f32> {
                self.1.fetch_add(1, Ordering::Relaxed);
                self.0.next()
            }
        }
        impl Source for Counted {
            fn current_span_len(&self) -> Option<usize> {
                None
            }
            fn channels(&self) -> ChannelCount {
                self.0.channels()
            }
            fn sample_rate(&self) -> SampleRate {
                self.0.sample_rate()
            }
            fn total_duration(&self) -> Option<Duration> {
                None
            }
        }

        const FRAME: f32 = 1.0 / 60.0;
        let pulled = Arc::new(AtomicUsize::new(0));
        let (player, mut output) = rodio::Player::new();
        let backend = output::Backend::on(player, |stream| Counted(stream, pulled.clone()));
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f32(
                FRAME,
            )))
            .insert_resource(SoundSettings::default())
            .insert_resource(Listening(Arc::new(paths::Listener::default())))
            .insert_resource(output::Output::with(Some(backend)))
            .add_systems(Startup, (start_engine, effects::start, ambience::start))
            .add_systems(Update, output::pause_when_off)
            .add_systems(Last, output::send);
        app.update();
        let targets = app.world().resource::<EngineAudio>().targets.clone();
        let character = EngineCharacter {
            layout: Layout::Inline4,
            exhaust: ExhaustSound::default(),
            turbo_limit: 0.0,
            displacement: 0.0016,
            whine: 0.0,
            leaves: Vec3::ZERO,
        };
        let run = EngineRun {
            rpm: 2500.0,
            fill: 0.5,
            running: true,
            ..default()
        };
        // A frame of the game, then that frame's sound out of the player.
        let mut heard = Vec::new();
        let mut frame = |app: &mut App, heard: &mut Vec<f32>| {
            let master = app.world().resource::<SoundSettings>().master();
            targets.hear(&character, &run, master);
            app.update();
            let samples = (FRAME * SAMPLE_RATE as f32) as usize * 2;
            heard.extend(output.by_ref().take(samples));
        };
        for _ in 0..30 {
            frame(&mut app, &mut heard);
        }
        let loud = heard.iter().fold(0f32, |m, x| m.max(x.abs()));
        assert!(loud > 0.05, "playing at {loud}");
        assert!(pulled.load(Ordering::Relaxed) >= heard.len() - 2);

        app.world_mut().resource_mut::<SoundSettings>().on = false;
        let off = heard.len();
        for _ in 0..90 {
            frame(&mut app, &mut heard);
        }
        // Paused (rodio takes it up within a few ms of the sound): not stepped since.
        let pause = off
            + (output::PAUSE_AFTER / FRAME) as usize * (FRAME * SAMPLE_RATE as f32) as usize * 2;
        let at_pause = heard[pause - 2000..pause + 2000]
            .iter()
            .fold(0f32, |m, x| m.max(x.abs()));
        assert!(at_pause < 1e-3 * loud, "{at_pause} where it pauses");
        let stepped = pulled.load(Ordering::Relaxed);
        for _ in 0..60 {
            frame(&mut app, &mut heard);
        }
        assert_eq!(pulled.load(Ordering::Relaxed), stepped, "stepped while off");
        assert!(heard[heard.len() - 1000..].iter().all(|&x| x == 0.0));

        app.world_mut().resource_mut::<SoundSettings>().on = true;
        let on = heard.len();
        for _ in 0..30 {
            frame(&mut app, &mut heard);
        }
        assert!(
            pulled.load(Ordering::Relaxed) > stepped,
            "not playing again"
        );
        // Fading in: no step where it starts again, as loud as before by the end.
        let again = on + heard[on..].iter().position(|&x| x != 0.0).unwrap();
        let start = heard[again..again + 8]
            .iter()
            .fold(0f32, |m, x| m.max(x.abs()));
        assert!(
            start < 0.01 * loud,
            "{start} as it starts again (of {loud})"
        );
        let back = heard[heard.len() - 10_000..]
            .iter()
            .fold(0f32, |m, x| m.max(x.abs()));
        assert!(back > 0.5 * loud, "back at {back} of {loud}");
    }

    #[test]
    fn silent_when_off() {
        let targets = Arc::new(Targets::new());
        let mut voice = EngineVoice::new(targets.clone());
        targets.set(850.0, 0.0, 0.0);
        for _ in 0..SAMPLE_RATE / 10 {
            assert_eq!(voice.frame(), (0.0, 0.0));
        }
    }
}
