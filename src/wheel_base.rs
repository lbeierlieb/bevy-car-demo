//! The wheel base itself, on Linux with the hid-fanatecff driver: its rotation range is set
//! to the game's (the driven car's, `Chassis::wheel_range`) through sysfs, so the wheel's
//! axis covers exactly that range, and set back when the game exits (on the newer bases
//! it's a setting of the active tuning slot). If that isn't allowed, the base's range is
//! still read from there; otherwise (other systems, other drivers) the player gives it in
//! the settings. A base turning farther than the game's range gets a soft lock: force
//! feedback holds the wheel at either end, like in BeamNG.
//!
//! Force feedback (Linux) is one constant-force effect on the wheel's evdev device, updated
//! every chassis step with what the front wheels do to the steering (`sim::steering`), as
//! a share of what the car's tires reach near the limit, so light and heavy cars feel alike.
//! The quick part of it (bumps, tugs from the driven front wheels) can be made stronger
//! than the steady pull ("Road feel"). Damping and friction are left to the base's own
//! tuning menu, which filters at a far higher rate.

use std::path::{Path, PathBuf};

use bevy::prelude::*;

use crate::car::Car;
use crate::input::{ANY_PAD, Action, WheelConfig, WheelInput};
use crate::sim::steering;

/// Where hid-fanatecff lists its devices; each has a `range` file in degrees.
const DRIVER_DIR: &str = "/sys/module/hid_fanatec/drivers/hid:fanatec";
/// Time constant (s) of the steering's steady pull: what changes faster than that (about
/// 2 Hz up) is the road's detail, scaled by the road feel. With the road feel above 1 that
/// is a lead on the tires' torque, which keeps the wheel let go from swinging on with the
/// car (about 1.5 Hz at 100 km/h); a shorter one (the split up at 5–8 Hz) leaves it swinging
/// even with the base's damper at its most, a longer one makes holding a drift knock
/// (`sim::wheel_loop`).
const DETAIL: f32 = 0.08;
/// Seconds for the force to ramp up after the wheel connects, the window gets focus or
/// a car comes, so the wheel never jerks.
const FADE_IN: f32 = 1.0;
/// Fastest the force may change (full scale per second): kerbs, landings and crashes spike
/// the tire forces, and a direct-drive base would pass that on as a hard jolt.
const MAX_SLEW: f32 = 15.0;
/// Speed (m/s) above which the tires' torque comes through in full: at a standstill their
/// slips are just noise.
const ROLLING: f32 = 3.0;
/// Force of the panel's test push, and how long it lasts.
const TEST_LEVEL: f32 = 0.25;
const TEST_TIME: f32 = 0.5;
/// Degrees past the end of the range over which the soft lock builds up to the base's full
/// force.
const SOFT_LOCK_SPAN: f32 = 10.0;

pub struct WheelBasePlugin;

impl Plugin for WheelBasePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<WheelBase>()
            .init_resource::<ForceFeedback>()
            .add_systems(Update, apply_range)
            .add_systems(FixedUpdate, force_feedback.after(crate::sim::simulate));
    }
}

/// Rotation range (degrees) until there's a car to take it from.
const WHEEL_RANGE: f32 = 540.0;

#[derive(Resource)]
pub struct WheelBase {
    /// The game's rotation range lock to lock (degrees): the driven car's. Full lock is at
    /// either end.
    pub wheel: f32,
    /// The range files written to, with the value each had before.
    ranges: Vec<(PathBuf, String)>,
    /// The range last set on a base (degrees).
    pub applied: Option<f32>,
    /// The range a base is at after trying to set it (degrees), if one was found.
    pub actual: Option<f32>,
}

impl Default for WheelBase {
    fn default() -> Self {
        Self {
            wheel: WHEEL_RANGE,
            ranges: Vec::new(),
            applied: None,
            actual: None,
        }
    }
}

impl WheelBase {
    /// Writes `range` to every base listed in `driver_dir`, remembering their old ranges.
    fn set_range(&mut self, driver_dir: &Path, range: f32) {
        let Ok(entries) = std::fs::read_dir(driver_dir) else {
            return;
        };
        self.applied = None;
        self.actual = None;
        for entry in entries.flatten() {
            let path = entry.path().join("range");
            let Ok(old) = std::fs::read_to_string(&path) else {
                continue;
            };
            if !self.ranges.iter().any(|(p, _)| *p == path) {
                self.ranges.push((path.clone(), old.trim().to_string()));
            }
            match std::fs::write(&path, format!("{}", range.round() as u32)) {
                Ok(()) => {
                    self.applied = Some(range);
                    self.actual = Some(range);
                }
                Err(err) => {
                    self.actual = old.trim().parse().ok().or(self.actual);
                    warn!(
                        "Couldn't set the wheel range in {} ({err}), soft lock at {range:.0}° instead",
                        path.display()
                    );
                }
            }
        }
    }

    /// The rotation range the wheel's axis covers (degrees): as found on the base, or else
    /// as given in the settings.
    pub fn range(&self, config: &WheelConfig) -> f32 {
        self.actual.unwrap_or(config.base_range)
    }

    /// The rotation range a steering axis on this device covers (degrees): the base's for a
    /// wheel (`is_wheel`); none for anything else (a pad's stick, pushed all the way for full
    /// lock).
    pub fn axis_range(
        &self,
        config: &WheelConfig,
        ffb: Option<&ForceFeedback>,
        device: &str,
    ) -> Option<f32> {
        let ffb = ffb.and_then(|ffb| ffb.device.as_deref());
        is_wheel(config, ffb, device, cfg!(target_os = "linux")).then(|| self.range(config))
    }
}

/// Whether the steering axis on this device is a wheel's that covers its base's range: on
/// `linux` the one the force feedback plays on (`ffb`, which takes a constant force);
/// elsewhere, where a device's kind can't be asked for, one whose name says so, or any if the
/// profile says it's a wheel (`Profile::plain_wheel`).
fn is_wheel(config: &WheelConfig, ffb: Option<&str>, device: &str, linux: bool) -> bool {
    if device.trim() == ANY_PAD {
        // Any standard pad is a pad, never a wheel base.
        false
    } else if linux {
        ffb.is_some_and(|wheel| wheel.trim() == device.trim())
    } else {
        config.profile().plain_wheel || named_a_wheel(device)
    }
}

/// Whether a device's name says it's a wheel or a wheel base (their makers make no pads).
fn named_a_wheel(name: &str) -> bool {
    const WORDS: [&str; 6] = [
        "wheel",
        "driving force",
        "fanatec",
        "simucube",
        "simagic",
        "moza",
    ];
    let name = name.to_lowercase();
    WORDS.iter().any(|word| name.contains(word))
}

impl Drop for WheelBase {
    fn drop(&mut self) {
        for (path, old) in &self.ranges {
            let _ = std::fs::write(path, old);
        }
    }
}

/// Whether the gamepad of this name and these USB ids (vendor, product) has a gamepad's
/// standard layout (see `input::StandardPads`): on Linux by its input devices, not a wheel
/// base, pedals or a shifter; elsewhere, or where its devices can't be looked at, yes.
#[cfg(target_os = "linux")]
pub fn standard_pad(name: &str, ids: Option<(u16, u16)>) -> bool {
    linux::standard_pad(name, ids).unwrap_or(true)
}

#[cfg(not(target_os = "linux"))]
pub fn standard_pad(_name: &str, _ids: Option<(u16, u16)>) -> bool {
    true
}

/// Takes the rotation range from the driven car, and sets the base to it when it changes
/// and when a wheel connects.
fn apply_range(
    cars: Query<&Car, Without<crate::car::ServerDriven>>,
    connected: Query<(), Added<Gamepad>>,
    time: Res<Time>,
    mut base: ResMut<WheelBase>,
    mut pending: Local<Option<f32>>,
    mut wanted: Local<Option<f32>>,
) {
    if let Ok(car) = cars.single() {
        let range = car.setup.build.chassis().wheel_range;
        if base.wheel != range {
            base.wheel = range;
        }
    }
    if *wanted != Some(base.wheel) || !connected.is_empty() {
        *wanted = Some(base.wheel);
        *pending = Some(0.3);
    }
    if let Some(left) = &mut *pending {
        *left -= time.delta_secs();
        if *left <= 0.0 {
            let range = base.wheel;
            base.set_range(Path::new(DRIVER_DIR), range);
            *pending = None;
        }
    }
}

#[derive(Resource, Default)]
pub struct ForceFeedback {
    #[cfg(target_os = "linux")]
    output: Option<linux::Output>,
    /// Name of the device the force goes to, if one was found.
    pub device: Option<String>,
    /// Why there's no force feedback device, if there isn't.
    pub problem: Option<String>,
    /// Force last sent, -1 to 1 of the base's maximum (positive pushes the wheel left).
    pub level: f32,
    /// Soft lock force last added to `level`.
    pub soft_lock: f32,
    /// Time left in a test push from the panel.
    pub test: f32,
    fade: f32,
    feel: Feel,
    /// The device last looked for: the profile in use steers with it.
    wanted: Option<String>,
    /// Time until looking for a device again.
    retry: f32,
}

impl ForceFeedback {
    /// Pushes the wheel left for a moment, to check the direction.
    pub fn test_push(&mut self) {
        self.test = TEST_TIME;
    }
}

/// What the force feedback makes of the steering torque, step by step: the game's chain from
/// the rack to the level sent to the base, kept apart from the device so that tests drive a
/// virtual wheel with the same code (`sim::wheel_loop`).
#[derive(Clone, Copy, Debug, Default)]
pub struct Feel {
    /// The steady part of the steering torque (shares of full scale), see `DETAIL`.
    steady: f32,
    /// Force last sent (as `ForceFeedback::level`, without the soft lock).
    pub level: f32,
}

impl Feel {
    /// The steering torque of `car` as a share of its full scale, faded out towards a
    /// standstill.
    pub fn share(car: &Car) -> f32 {
        let rolling = (car.body.velocity.length() / ROLLING).min(1.0);
        car.rack.total() * rolling / steering::full_scale(&car.setup)
    }

    /// The force wanted for a steering torque `share` (see `share`) after a step of `dt`,
    /// faded in by `fade` (while it's 0 the steady pull starts afresh).
    pub fn target(&mut self, config: &WheelConfig, share: f32, fade: f32, dt: f32) -> f32 {
        self.steady = if fade > 0.0 {
            self.steady + (share - self.steady) * (dt / DETAIL).min(1.0)
        } else {
            share
        };
        let felt = with_road_feel(config, share, self.steady);
        level(config, felt, fade)
    }

    /// Moves the force towards `target` after a step of `dt`, as fast as it may go; the
    /// force to send.
    pub fn follow(&mut self, target: f32, dt: f32) -> f32 {
        // Rate-limited only: any smoothing here is delay in the loop wheel, car and force,
        // which makes the wheel swing hands off (`sim::wheel_loop`); the base smooths its
        // 120 Hz steps itself (its interpolation filter).
        let max_step = MAX_SLEW * dt;
        self.level += (target - self.level).clamp(-max_step, max_step);
        self.level
    }
}

/// Force for a steering torque, as a share of the car's full scale: positive (turning the
/// front wheels left) pushes the wheel left; `fade` ramps it in.
fn level(config: &WheelConfig, share: f32, fade: f32) -> f32 {
    (config.ffb_gain * share * fade).clamp(-1.0, 1.0)
}

/// A steering torque `share` with its quick part, what it is off `steady`, scaled by the
/// road feel.
fn with_road_feel(config: &WheelConfig, share: f32, steady: f32) -> f32 {
    steady + config.ffb_road * (share - steady)
}

/// Force holding the wheel within the rotation range, for a steering wheel `angle` from the
/// centre (degrees, positive left): none inside, then pushing back, up to the base's full
/// force `SOFT_LOCK_SPAN` past either end.
pub(crate) fn soft_lock(angle: f32, range: f32) -> f32 {
    let lock = range / 2.0;
    let past = angle - angle.clamp(-lock, lock);
    -(past / SOFT_LOCK_SPAN).clamp(-1.0, 1.0)
}

fn force_feedback(
    config: Res<WheelConfig>,
    wheel: Res<WheelInput>,
    base: Res<WheelBase>,
    cars: Query<&Car, Without<crate::car::ServerDriven>>,
    windows: Query<&Window>,
    time: Res<Time>,
    mut ffb: ResMut<ForceFeedback>,
) {
    let dt = time.delta_secs();
    // (Steering on any standard pad is no wheel's.)
    let device = (config.binding(Action::Steer))
        .filter(|b| !b.any_pad())
        .map(|b| b.device.clone());
    if ffb.wanted != device {
        // Looked for at once, so the wheel is the wheel the moment its profile is back.
        ffb.wanted = device.clone();
        ffb.retry = 0.0;
    }
    if ffb.device != device {
        // Another wheel, or none (another profile): the force stops on the one it's on.
        if ffb.device.take().is_some() {
            #[cfg(target_os = "linux")]
            {
                ffb.output = None;
            }
        }
        ffb.retry -= dt;
        if ffb.retry <= 0.0 {
            ffb.retry = 2.0;
            let problem = match device.as_deref() {
                None => None,
                #[cfg(target_os = "linux")]
                Some(name) => match linux::Output::open(name) {
                    Ok(output) => {
                        ffb.output = Some(output);
                        ffb.device = device;
                        None
                    }
                    Err(problem) => Some(problem),
                },
                #[cfg(not(target_os = "linux"))]
                Some(_) => Some("force feedback is only supported on Linux".into()),
            };
            if problem.is_some() && problem != ffb.problem {
                warn!(
                    "No force feedback: {}",
                    problem.as_deref().unwrap_or_default()
                );
            }
            ffb.problem = problem;
            ffb.fade = 0.0;
        }
    }
    let focused = windows.iter().any(|window| window.focused);
    let car = cars.single().ok();
    if !focused || car.is_none() {
        ffb.fade = 0.0;
    } else {
        ffb.fade = (ffb.fade + dt / FADE_IN).min(1.0);
    }
    let target = if ffb.test > 0.0 {
        ffb.test -= dt;
        TEST_LEVEL
    } else if config.ffb_enabled
        && let Some(car) = car
    {
        let fade = ffb.fade;
        ffb.feel.target(&config, Feel::share(car), fade, dt)
    } else {
        0.0
    };
    ffb.level = ffb.feel.follow(target, dt);
    // The soft lock isn't part of the feedback: it stays on with the tire forces off.
    ffb.soft_lock = wheel
        .angle
        .map_or(0.0, |angle| soft_lock(angle, base.wheel) * ffb.fade);
    #[cfg(target_os = "linux")]
    {
        let level = (ffb.level + ffb.soft_lock).clamp(-1.0, 1.0);
        let sent = if config.ffb_invert { -level } else { level };
        if let Some(output) = &mut ffb.output
            && let Err(err) = output.set(sent)
        {
            warn!("Force feedback stopped: {err}");
            ffb.output = None;
            ffb.device = None;
        }
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use std::path::Path;

    use evdev::{
        FFEffect, FFEffectCode, FFEffectData, FFEffectKind, FFEnvelope, FFReplay, FFTrigger,
    };

    pub struct Output {
        /// Kept open: the effect lives as long as the device.
        _device: evdev::Device,
        effect: FFEffect,
        sent: i16,
    }

    impl Output {
        /// The first input device with this name that can play a constant force (some wheel
        /// bases register several under one name). Otherwise, what's wrong with each.
        pub fn open(name: &str) -> Result<Self, String> {
            let mut nodes: Vec<String> = std::fs::read_dir("/sys/class/input")
                .into_iter()
                .flatten()
                .flatten()
                .filter(|entry| {
                    std::fs::read_to_string(entry.path().join("device/name"))
                        .is_ok_and(|device| device.trim() == name.trim())
                })
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .filter(|node| node.starts_with("event"))
                .collect();
            nodes.sort();
            let mut problems = Vec::new();
            for node in nodes {
                let path = Path::new("/dev/input").join(&node);
                if let Err(err) = std::fs::OpenOptions::new().write(true).open(&path) {
                    problems.push(format!("{node}: no write access ({err})"));
                    continue;
                }
                let mut device = match evdev::Device::open(&path) {
                    Ok(device) => device,
                    Err(err) => {
                        problems.push(format!("{node}: can't open ({err})"));
                        continue;
                    }
                };
                let constant = device
                    .supported_ff()
                    .is_some_and(|ff| ff.contains(FFEffectCode::FF_CONSTANT));
                if !constant {
                    problems.push(format!("{node}: no constant-force support"));
                    continue;
                }
                let started = device
                    .upload_ff_effect(effect(0))
                    .and_then(|mut effect| effect.play(1).map(|()| effect));
                match started {
                    Ok(effect) => {
                        return Ok(Self {
                            _device: device,
                            effect,
                            sent: 0,
                        });
                    }
                    Err(err) => problems.push(format!("{node}: can't start a force ({err})")),
                }
            }
            if problems.is_empty() {
                Err(format!("no input device named \"{}\"", name.trim()))
            } else {
                Err(problems.join("; "))
            }
        }

        /// Sets the force, -1 to 1.
        pub fn set(&mut self, level: f32) -> std::io::Result<()> {
            let level = (level * i16::MAX as f32) as i16;
            if level != self.sent {
                self.effect.update(effect(level))?;
                self.sent = level;
            }
            Ok(())
        }
    }

    /// A constant force that plays until it's removed (length 0).
    fn effect(level: i16) -> FFEffectData {
        FFEffectData {
            direction: 0x4000,
            trigger: FFTrigger::default(),
            replay: FFReplay {
                length: 0,
                delay: 0,
            },
            kind: FFEffectKind::Constant {
                level,
                // No attack or fade: the level applies as it is.
                envelope: FFEnvelope {
                    attack_length: 0,
                    attack_level: 0,
                    fade_length: 0,
                    fade_level: 0,
                },
            },
        }
    }

    /// Whether the input devices of this gamepad (by its name, or its USB ids where the
    /// name is a mapping's) have a gamepad's standard layout: none can play a constant
    /// force (a wheel base) and one has `BTN_SOUTH` (wheels, pedals and shifters report
    /// joystick buttons). `None` when none of them can be looked at.
    pub fn standard_pad(name: &str, ids: Option<(u16, u16)>) -> Option<bool> {
        let read = |dir: &Path, file: &str| std::fs::read_to_string(dir.join(file)).ok();
        let hex = |text: Option<String>| text.and_then(|t| u16::from_str_radix(t.trim(), 16).ok());
        let nodes = std::fs::read_dir("/sys/class/input")
            .into_iter()
            .flatten()
            .flatten()
            .filter(|entry| entry.file_name().to_string_lossy().starts_with("event"))
            .filter(|entry| {
                let device = entry.path().join("device");
                let named = read(&device, "name").is_some_and(|n| n.trim() == name.trim());
                let same_ids = ids.is_some_and(|ids| {
                    let vendor = hex(read(&device, "id/vendor"));
                    let product = hex(read(&device, "id/product"));
                    (vendor, product) == (Some(ids.0), Some(ids.1))
                });
                named || same_ids
            });
        let mut seen = None;
        for entry in nodes {
            let path = Path::new("/dev/input").join(entry.file_name());
            let Ok(device) = evdev::Device::open(&path) else {
                continue;
            };
            let constant =
                (device.supported_ff()).is_some_and(|ff| ff.contains(FFEffectCode::FF_CONSTANT));
            if constant {
                return Some(false);
            }
            let south = (device.supported_keys())
                .is_some_and(|keys| keys.contains(evdev::KeyCode::BTN_SOUTH));
            seen = Some(seen.unwrap_or(false) || south);
        }
        seen
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sets_the_range_and_restores_it() {
        let dir = std::env::temp_dir().join(format!("car-sim-wheel-{}", std::process::id()));
        let device = dir.join("0003:0EB7:0020.0001");
        std::fs::create_dir_all(&device).unwrap();
        std::fs::write(device.join("range"), "900\n").unwrap();
        let read = || std::fs::read_to_string(device.join("range")).unwrap();

        let mut base = WheelBase::default();
        base.set_range(&dir, 540.0);
        base.set_range(&dir, 720.0);
        assert_eq!(read(), "720");
        assert_eq!(base.applied, Some(720.0));
        // Dropped at exit: back to the range from before the first change.
        drop(base);
        assert_eq!(read(), "900");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn reads_the_range_it_cant_set() {
        let dir = std::env::temp_dir().join(format!("car-sim-wheel-ro-{}", std::process::id()));
        let device = dir.join("0003:0EB7:0020.0001");
        std::fs::create_dir_all(&device).unwrap();
        let file = device.join("range");
        std::fs::write(&file, "2520\n").unwrap();
        let mut permissions = std::fs::metadata(&file).unwrap().permissions();
        permissions.set_readonly(true);
        std::fs::set_permissions(&file, permissions).unwrap();
        // Root may write anyway; there's nothing to check then.
        if std::fs::OpenOptions::new().write(true).open(&file).is_err() {
            let mut base = WheelBase::default();
            base.set_range(&dir, 540.0);
            assert_eq!(base.applied, None);
            assert_eq!(base.actual, Some(2520.0));
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn force_follows_the_tires_and_fades_in() {
        let config = WheelConfig {
            ffb_gain: 0.5,
            ..default()
        };
        // Turning left, the tires pull the wheels back to the right: the wheel is pushed
        // right, and harder the more they pull, up to the base's maximum.
        assert!(level(&config, -0.2, 1.0) < 0.0);
        assert!(level(&config, -0.4, 1.0) < level(&config, -0.2, 1.0));
        assert_eq!(level(&config, -10.0, 1.0), -1.0);
        assert_eq!(level(&config, -0.2, 0.0), 0.0);
    }

    #[test]
    fn road_feel_scales_the_quick_part_only() {
        let config = WheelConfig {
            ffb_road: 3.0,
            ..default()
        };
        // Steady, it's as the tires make it; a kick off the steady pull comes through
        // three times as strong.
        assert_eq!(with_road_feel(&config, -0.3, -0.3), -0.3);
        assert!((with_road_feel(&config, -0.2, -0.3) - 0.0).abs() < 1e-6);
    }

    #[test]
    fn soft_lock_holds_the_wheel_in_the_range() {
        assert_eq!(soft_lock(269.0, 540.0), 0.0);
        assert_eq!(soft_lock(-269.0, 540.0), 0.0);
        // Past the left end it pushes right, and the other way round.
        assert!((soft_lock(275.0, 540.0) + 0.5).abs() < 1e-6);
        assert!((soft_lock(-275.0, 540.0) - 0.5).abs() < 1e-6);
        assert_eq!(soft_lock(900.0, 540.0), -1.0);
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn a_pads_stick_covers_the_games_range() {
        let config = WheelConfig::default();
        let mut base = WheelBase::default();
        base.actual = Some(2520.0);
        let ffb = ForceFeedback {
            device: Some("FANATEC Wheel".into()),
            ..default()
        };
        assert_eq!(
            base.axis_range(&config, Some(&ffb), "FANATEC Wheel "),
            Some(2520.0)
        );
        assert_eq!(
            base.axis_range(&config, Some(&ffb), "Xbox Controller"),
            None
        );
        assert_eq!(base.axis_range(&config, None, "FANATEC Wheel"), None);
    }

    #[test]
    fn falls_back_to_the_base_range_from_the_settings() {
        let mut config = WheelConfig::default();
        let mut base = WheelBase::default();
        assert_eq!(base.range(&config), 900.0);
        config.base_range = 1080.0;
        assert_eq!(base.range(&config), 1080.0);
        base.actual = Some(2520.0);
        assert_eq!(base.range(&config), 2520.0);
    }

    /// The force goes only to the wheel the profile in use steers with: another profile lets
    /// go of it at once, and its force isn't faded in again and again meanwhile.
    #[test]
    fn another_profile_lets_go_of_the_wheel() {
        use crate::input::{Binding, Input, Profile};
        use bevy::ecs::system::RunSystemOnce;
        use bevy::input::gamepad::{GamepadAxis, GamepadInput};
        let on = |device: &str| Binding {
            device: device.into(),
            input: Input::Pad(GamepadInput::Axis(GamepadAxis::LeftStickX)),
            rest: 0.0,
            full: -1.0,
        };
        let mut steered = Profile::default();
        steered.bind(Action::Steer, on("No Such Pad"));
        for profile in [Profile::keyboard(), Profile::xbox(), steered] {
            let mut world = World::new();
            let mut config = WheelConfig::default();
            *config.profile_mut() = profile;
            world.insert_resource(config);
            world.init_resource::<WheelInput>();
            world.init_resource::<WheelBase>();
            world.insert_resource(ForceFeedback {
                device: Some("FANATEC Wheel".into()),
                fade: 1.0,
                ..default()
            });
            let mut time = Time::<()>::default();
            time.advance_by(std::time::Duration::from_millis(8));
            world.insert_resource(time);
            world.run_system_once(force_feedback).unwrap();
            assert_eq!(world.resource::<ForceFeedback>().device, None);
            // Its profile back, it's looked for at once (there's none here).
            let steered = on("Gone Wheel");
            let mut config = world.resource_mut::<WheelConfig>();
            config.profile_mut().bind(Action::Steer, steered);
            world.resource_mut::<ForceFeedback>().problem = None;
            world.run_system_once(force_feedback).unwrap();
            assert!(world.resource::<ForceFeedback>().problem.is_some());
        }
    }

    /// Off Linux nothing says what a device is but its name and the profile: a pad's stick bound
    /// by hand is a stick, a wheel is one by its name or as the profile says. On Linux only the
    /// force feedback's device is.
    #[test]
    fn off_linux_a_stick_is_no_wheel_unless_the_profile_says_so() {
        let mut config = WheelConfig::default();
        for pad in ["Xbox Wireless Controller", "8BitDo Pro 2", ANY_PAD] {
            assert!(!is_wheel(&config, None, pad, false), "{pad}");
        }
        for wheel in [
            "FANATEC Wheel",
            "G29 Driving Force Racing Wheel",
            "MOZA R9 Base",
        ] {
            assert!(is_wheel(&config, None, wheel, false), "{wheel}");
            assert!(!is_wheel(&config, None, wheel, true));
        }
        config.profile_mut().plain_wheel = true;
        assert!(is_wheel(&config, None, "T300RS", false));
        assert!(!is_wheel(&config, None, ANY_PAD, false));
        assert!(!is_wheel(&config, None, "T300RS", true));
        assert!(is_wheel(
            &config,
            Some("FANATEC Wheel"),
            "FANATEC Wheel ",
            true
        ));
    }
}
