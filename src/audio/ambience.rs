//! The world's own sound around the camera: wind over open land, leaves rustling in the
//! forest. All synthesised, like every sound in the game, and only heard here (nothing is
//! sent).
//!
//! What's around is read off the map twice a second (`around`): the shares of each land
//! use near the camera, how open the land is further out and how high the camera stands
//! over it, and the houses nearby. Each layer's level follows from those (`layers`),
//! smoothed over a few seconds so driving past a wood swells and fades.
//!
//! - **Wind**: pink noise through a broad band at a few hundred Hz, two uncorrelated
//!   noises for the two ears, in slow gusts (the game's `wind::Wind`, the one the trees
//!   sway in; a random walk of its own over several seconds where there's none) that
//!   brighten it, with a whistle coming in on the strongest. Loudest in the open and up
//!   high, little in the forest and between houses.
//! - **Leaves**: in the forest, bright noise rustling with the gusts.
//! - **Birds** (`birds`): by day, a few singing in the woods and gardens, each a song of
//!   its own, and larks high over the fields.
//! - **Crickets** (`crickets`): at night in the grass, chirping out of step.
//! - **Traffic**: near motorways and main roads, the distant hum of their traffic, low
//!   and swelling as the cars come and go. A train near rumbles the same way, louder
//!   as it goes faster (`TRAIN`), wherever it's louder than the roads.
//! - **Rain** (the shown weather's, `weather::look::Shown`): a hiss all round with drops
//!   pattering near; under a roof from the driver's seat it drums on the roof (after the
//!   cabin: louder and lower than the rain outside comes through); far thunder now and
//!   then in heavy rain. The birds and crickets fall quiet in it.
//! - **Church bells** (`bells`): the nearest church within earshot strikes the quarters
//!   and the hours by the local wall clock (user's decision: not the game's faster one),
//!   by day.
//!
//! Day and night are the time of day's (`grade::Darkness`); with it off it's always day.
//!
//! As with the other synths, the game only publishes targets (`Cues`) and the synth glides
//! towards them every sample.

use std::f32::consts::TAU;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use bevy::prelude::*;

use super::{Resonator, SAMPLE_RATE, read, store};
use crate::maths::smoothstep;
use crate::terrain::format::class::{FARMLAND, FOREST, MEADOW, RESIDENTIAL, SCRUB, WATER};
use crate::terrain::stream::{Following, List};
use crate::terrain::{RoadClass, Terrain};

mod bells;
mod birds;
mod crickets;

/// The near shares are read within this (m) on a grid this fine, how open the land is
/// within the first on a grid of the second.
const NEAR: (f32, f32) = (60.0, 10.0);
const OPEN: (f32, f32) = (200.0, 25.0);
/// Houses within this (m) make a village, this many a full one.
const VILLAGE: (f32, f32) = (80.0, 12.0);
/// How often what's around is read (s), and how slowly the layers follow it (s).
const SAMPLE_EVERY: f32 = 0.5;
const SMOOTHING: f32 = 3.0;
/// The camera this high (m) over the surroundings' mean ground hears the wind fully up.
const HIGH: f32 = 40.0;

/// The wind's level at full strength, its band's centre (Hz) in a lull and in a gust, its
/// Q. The gusts are the game's (`wind::Wind`); without one (offline renders) the synth
/// walks as the wind does (`wind::GUSTS`).
const WIND: f32 = 0.02;
const WIND_BAND: (f32, f32, f32) = (330.0, 620.0, 0.8);
const GUSTS: (f32, f32) = crate::wind::GUSTS;
/// The level in a lull, of a gust's.
const LULL: f32 = 0.3;
/// The whistle: from this gust on, its band (Hz in a lull and a full gust, Q), its level
/// relative to the wind.
const WHISTLE_FROM: f32 = 0.65;
const WHISTLE_BAND: (f32, f32, f32) = (750.0, 1300.0, 10.0);
const WHISTLE: f32 = 0.6;
/// Leaves: their level, their noise's band (high-pass and low-pass, Hz), the rustle's
/// quicker random walk (s, deviation).
const LEAVES: f32 = 0.008;
const LEAVES_BAND: (f32, f32) = (1500.0, 5000.0);
const RUSTLE: (f32, f32) = (0.5, 0.35);
/// Crops standing all round rustle as loud as this share of a wood's leaves (the same
/// rustle, swelling with the gusts).
const CROP_RUSTLE: f32 = 0.35;
/// The birds fall silent as the darkness goes from the first to the second; the crickets
/// start from the third to the fourth.
const DUSK: (f32, f32) = (0.25, 0.6);
const NIGHT: (f32, f32) = (0.4, 0.8);
/// The traffic's hum: its level at full, how loud each class of road is (motorway,
/// trunk, primary), heard as loud as that within `HUM_NEAR` (m), quieter with the
/// distance, up to `HUM_RANGE` (m, fading over its last fifth); its roads are looked at
/// every `HUM_EVERY` (m) along. Its low-pass's cutoff (Hz) far away and near; how much
/// it swells (a random walk: s, deviation) and how much quieter it is at night.
const HUM: f32 = 0.06;
const BUSY: [f32; 3] = [1.0, 0.7, 0.35];
const HUM_NEAR: f32 = 40.0;
const HUM_RANGE: f32 = 1000.0;
const HUM_EVERY: usize = 8;
const HUM_CUTOFF: (f32, f32) = (250.0, 1100.0);
const SWELL: (f32, f32) = (3.0, 0.3);
const QUIET_NIGHT: f32 = 0.5;
/// A train is heard as a road this loud (as `BUSY`) at full speed, this share of it
/// standing (its engine idling).
const TRAIN: f32 = 1.2;
const TRAIN_IDLE: f32 = 0.3;
/// The rain (the shown weather's, 0..1): its hiss on the ground all round at full rain,
/// grown by this power of the rain, between a high-pass and a low-pass (Hz); drops
/// pattering near (a second at full rain, how quickly each dies, s; level against the
/// hiss).
const RAIN: f32 = 0.05;
const RAIN_POWER: f32 = 0.7;
const RAIN_BAND: (f32, f32) = (700.0, 7000.0);
const PATTER: (f32, f32, f32) = (240.0, 0.004, 0.6);
/// Rain on the roof, heard from the driver's seat under a roof (after the cabin, so
/// louder and lower than outside): drops a second at full rain, the roof's two tones
/// (Hz, Q) and their levels.
const ROOF: f32 = 5.0;
const ROOF_DROPS: f32 = 700.0;
const ROOF_TONES: [(f32, f32, f32); 2] = [(170.0, 2.5, 1.0), (850.0, 4.0, 0.35)];
/// Thunder, far off, in rain from `THUNDER_FROM` up: a clap every `THUNDER_EVERY` (s) on
/// average in the heaviest; a rumble rising over the first (s) and dying over the second,
/// low-passed (Hz), as loud as `THUNDER` at most.
const THUNDER_FROM: f32 = 0.55;
const THUNDER_EVERY: f32 = 50.0;
const RUMBLE: (f32, f32) = (0.6, 4.5);
const RUMBLE_CUTOFF: f32 = 160.0;
const THUNDER: f32 = 0.25;
/// From the driver's seat, what goes into the cabin (it takes out more, the highs most).
const INSIDE: f32 = 0.5;
/// How quickly the synth follows its cues (s) and the volume (s).
const GLIDE: f32 = 0.5;
const VOLUME_GLIDE: f32 = 0.05;
/// The synth's slow parts (the gusts, retuning) run every this many samples.
const BLOCK: u32 = 64;

/// Targets the game sets and the voice reads (f32 bits in atomics; see `mixer`).
#[derive(Default)]
pub(super) struct Cues {
    /// What it's all played at (the master volume times the ambience's; 0 is off).
    volume: AtomicU32,
    /// The layers' levels (0..1): wind, leaves, forest birds, larks, crickets.
    wind: AtomicU32,
    leaves: AtomicU32,
    birds: AtomicU32,
    larks: AtomicU32,
    crickets: AtomicU32,
    /// The rain (0..1).
    rain: AtomicU32,
    /// The traffic's hum: level (0..1) and pan.
    hum: [AtomicU32; 2],
    /// The nearest church's bells: their level, pan and low-pass's cutoff (Hz).
    bells: [AtomicU32; 3],
    /// Strikes asked for: a counter (above the lowest bit) and the bell (1 the quarters').
    strike: AtomicU32,
    /// Where it's heard from (shared with the engines).
    listener: Arc<super::paths::Listener>,
    /// The game's gust (`wind::Wind::gust`, 0..1); NaN while there's none, and the synth
    /// walks on its own.
    gust: Gust,
}

/// A gust cue, none to start with.
struct Gust(AtomicU32);

impl Default for Gust {
    fn default() -> Self {
        Self(AtomicU32::new(f32::NAN.to_bits()))
    }
}

impl super::mixer::Words for Gust {
    fn each(&self, f: &mut impl FnMut(&AtomicU32)) {
        f(&self.0);
    }
}

super::mixer::words!(Cues:
    volume, wind, leaves, birds, larks, crickets, rain, hum, bells, strike, gust
);

impl Cues {
    /// Cues heard by `listener`.
    pub(super) fn heard_by(listener: &Arc<super::paths::Listener>) -> Self {
        Self {
            listener: listener.clone(),
            ..default()
        }
    }

    fn set(&self, volume: f32, layers: &Layers) {
        store(&self.volume, volume);
        store(&self.wind, layers.wind);
        store(&self.leaves, layers.leaves);
        store(&self.birds, layers.birds);
        store(&self.larks, layers.larks);
        store(&self.crickets, layers.crickets);
        store(&self.rain, layers.rain);
        store(&self.hum[0], layers.hum);
    }

    fn set_gust(&self, gust: Option<f32>) {
        store(&self.gust.0, gust.unwrap_or(f32::NAN));
    }

    fn set_hum_pan(&self, pan: f32) {
        store(&self.hum[1], pan);
    }

    fn set_bells(&self, gain: f32, pan: f32, cutoff: f32) {
        for (atomic, value) in self.bells.iter().zip([gain, pan, cutoff]) {
            store(atomic, value);
        }
    }

    fn strike(&self, bell: bells::Bell) {
        let count = (self.strike.load(Ordering::Relaxed) >> 1).wrapping_add(1);
        let quarter = u32::from(bell == bells::Bell::Quarter);
        self.strike.store(count << 1 | quarter, Ordering::Relaxed);
    }
}

/// What's around a place: shares of the land near it (0..1), how open the land is
/// further out (0..1), how high it is over the surroundings (m) and how much of a village
/// it's in (0..1).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Around {
    pub forest: f32,
    pub scrub: f32,
    pub field: f32,
    /// Of the fields, those with a crop standing (`crops::CROPS`): ripe grain, green crop.
    pub crop: f32,
    pub meadow: f32,
    pub water: f32,
    /// Gardens, yards, paved ground.
    pub built: f32,
    pub open: f32,
    pub rise: f32,
    pub village: f32,
    /// Towards the loudest busy road, as long as it's loud there (0..1).
    pub road: Vec2,
}

impl Around {
    /// Moves a share `t` of the way towards `to`.
    fn approach(&mut self, to: &Around, t: f32) {
        let pairs = [
            (&mut self.forest, to.forest),
            (&mut self.scrub, to.scrub),
            (&mut self.field, to.field),
            (&mut self.crop, to.crop),
            (&mut self.meadow, to.meadow),
            (&mut self.water, to.water),
            (&mut self.built, to.built),
            (&mut self.open, to.open),
            (&mut self.rise, to.rise),
            (&mut self.village, to.village),
            (&mut self.road.x, to.road.x),
            (&mut self.road.y, to.road.y),
        ];
        for (value, target) in pairs {
            *value += (target - *value) * t;
        }
    }
}

/// What the map holds that the ambience listens for: per map the churches and the busy
/// roads, and the houses here as groups come and go (a streamed map's: those here, near
/// enough for `VILLAGE`), each kept by its building's place in the whole map's list.
#[derive(Resource, Default)]
struct Places {
    /// Every building's middle (`house_ids` their places in the whole map's list,
    /// ascending), and every church's.
    houses: Vec<Vec2>,
    house_ids: Vec<u32>,
    churches: Vec<Vec2>,
    /// Points along the busy roads, and how loud each road's traffic is.
    busy: Vec<(Vec2, f32)>,
    following: Following,
}

impl Places {
    #[cfg(test)]
    fn of(terrain: &Terrain) -> Self {
        let mut places = Self::default();
        places.follow(terrain);
        places
    }

    /// Follows the map: whether it's another (then what's heard starts afresh).
    fn follow(&mut self, terrain: &Terrain) -> bool {
        let Some(followed) = self.following.follow(terrain) else {
            return false;
        };
        let middle =
            |outline: &[Vec2]| outline.iter().copied().sum::<Vec2>() / outline.len().max(1) as f32;
        if followed.new {
            self.houses.clear();
            self.house_ids.clear();
            self.churches = churches(terrain);
            self.busy = (terrain.roads.iter())
                .filter(|road| !road.path)
                .filter_map(|road| {
                    let loud = match road.class {
                        RoadClass::Motorway => BUSY[0],
                        RoadClass::Trunk => BUSY[1],
                        RoadClass::Primary => BUSY[2],
                        _ => return None,
                    };
                    Some(
                        road.points
                            .iter()
                            .step_by(HUM_EVERY)
                            .map(move |&p| (p, loud)),
                    )
                })
                .flatten()
                .collect();
        }
        // The houses here: those kept, those new made (both lists ascending by place).
        let count = terrain.buildings.len();
        let (mut houses, mut ids) = (Vec::with_capacity(count), Vec::with_capacity(count));
        let mut old = 0;
        for k in 0..count {
            let id = terrain.id(List::Buildings, k) as u32;
            while old < self.house_ids.len() && self.house_ids[old] < id {
                old += 1;
            }
            let house = match self.house_ids.get(old) {
                Some(&had) if had == id => self.houses[old],
                _ => middle(&terrain.buildings[k].outline),
            };
            houses.push(house);
            ids.push(id);
        }
        (self.houses, self.house_ids) = (houses, ids);
        followed.new
    }
}

/// Every church's middle on the map (a streamed map's too: its layer's, as the bells are
/// heard farther than its chunks here reach).
pub(crate) fn churches(terrain: &Terrain) -> Vec<Vec2> {
    if let Some(overview) = terrain.overview() {
        return overview.churches.clone();
    }
    (terrain.buildings.iter())
        .filter(|b| b.kind == crate::buildings::BuildingKind::Church)
        .map(|b| b.outline.iter().copied().sum::<Vec2>() / b.outline.len().max(1) as f32)
        .collect()
}

/// What's around `at` on the map.
fn around(terrain: &Terrain, places: &Places, at: Vec3) -> Around {
    let mut around = Around::default();
    let centre = Vec2::new(at.x, at.z);
    let steps = (NEAR.0 / NEAR.1) as i32;
    let mut count = 0.0;
    for i in -steps..=steps {
        for j in -steps..=steps {
            let offset = Vec2::new(i as f32, j as f32) * NEAR.1;
            if offset.length() > NEAR.0 {
                continue;
            }
            let p = centre + offset;
            let class = terrain.land_class(p.x, p.y);
            if crate::crops::crop_of(class).is_some() {
                around.crop += 1.0;
            }
            let share = match class {
                2..=5 => &mut around.field,
                0 | MEADOW => &mut around.meadow,
                SCRUB => &mut around.scrub,
                FOREST => &mut around.forest,
                WATER => &mut around.water,
                _ => &mut around.built,
            };
            *share += 1.0;
            count += 1.0;
        }
    }
    for share in [
        &mut around.forest,
        &mut around.scrub,
        &mut around.field,
        &mut around.crop,
        &mut around.meadow,
        &mut around.water,
        &mut around.built,
    ] {
        *share /= count;
    }
    // Open land further out: anything but woods and built-up ground; the ground's mean
    // height to tell a hilltop.
    let steps = (OPEN.0 / OPEN.1) as i32;
    let (mut open, mut heights, mut count) = (0.0, 0.0, 0.0);
    for i in -steps..=steps {
        for j in -steps..=steps {
            let offset = Vec2::new(i as f32, j as f32) * OPEN.1;
            if offset.length() > OPEN.0 {
                continue;
            }
            let p = centre + offset;
            open += match terrain.land_class(p.x, p.y) {
                FOREST => 0.0,
                SCRUB | RESIDENTIAL => 0.4,
                0 | FARMLAND..=MEADOW | WATER => 1.0,
                _ => 0.5,
            };
            heights += terrain.land(p.x, p.y).0;
            count += 1.0;
        }
    }
    around.open = open / count;
    around.rise = at.y - heights / count;
    let near = places
        .houses
        .iter()
        .filter(|h| h.distance_squared(centre) < VILLAGE.0 * VILLAGE.0)
        .count();
    around.village = (near as f32 / VILLAGE.1).min(1.0);
    // The loudest busy road.
    let mut loudest = 0.0;
    for &(p, loud) in &places.busy {
        let distance = p.distance(centre);
        if distance < HUM_RANGE {
            let fade = ((HUM_RANGE - distance) / (0.2 * HUM_RANGE)).min(1.0);
            let heard = loud * HUM_NEAR / distance.max(HUM_NEAR) * fade;
            if heard > loudest {
                loudest = heard;
                around.road = (p - centre).normalize_or(Vec2::X) * heard;
            }
        }
    }
    around
}

/// How loud each layer is (0..1).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Layers {
    pub wind: f32,
    pub leaves: f32,
    /// How many birds sing (of the most).
    pub birds: f32,
    pub larks: f32,
    pub crickets: f32,
    /// How hard it rains (the shown weather's).
    pub rain: f32,
    pub hum: f32,
}

/// The layers for what's around, as dark as it is (`grade::Darkness`: 0 day, 1 night),
/// dry.
#[cfg(test)]
fn layers(around: &Around, darkness: f32) -> Layers {
    layers_in(around, darkness, 0.0)
}

/// `layers` in a rain this hard (0..1): the birds and crickets fall quiet in it.
fn layers_in(around: &Around, darkness: f32, rain: f32) -> Layers {
    let woods = (around.forest + 0.5 * around.scrub).min(1.0);
    let high = (around.rise / HIGH).clamp(0.0, 1.0);
    let wind = (0.25 + 0.75 * around.open)
        * (1.0 - 0.8 * woods)
        * (1.0 - 0.5 * around.village)
        * (1.0 + 0.6 * high);
    // Birds in the woods and in the gardens; larks over open fields and meadows.
    // By day; crickets at night, in the grass but not in the woods nor in villages.
    let rain = rain.clamp(0.0, 1.0);
    let quiet = 1.0 - smoothstep((0.05, 0.4), rain);
    let day = (1.0 - smoothstep(DUSK, darkness)) * quiet;
    let night = smoothstep(NIGHT, darkness);
    let birds = (woods + 0.4 * around.built).min(1.0) * day;
    let open = (1.0 - woods) * (1.0 - around.village);
    let larks = (around.field + around.meadow) * open * day;
    let crickets = (around.meadow + 0.6 * around.field).min(1.0) * open * night * quiet;
    Layers {
        wind: wind.min(1.0),
        leaves: (woods + CROP_RUSTLE * around.crop * (1.0 - woods)).min(1.0),
        birds,
        larks,
        crickets,
        rain,
        hum: around.road.length().min(1.0) * (1.0 - QUIET_NIGHT * night),
    }
}

/// The ambience: what the game tells the audio side.
#[derive(Resource, Clone)]
pub(super) struct Ambience {
    pub(super) cues: Arc<Cues>,
}

pub(super) fn build(app: &mut App) {
    app.init_resource::<Places>()
        .add_systems(Startup, start)
        .add_systems(
            PostUpdate,
            cue.after(bevy::transform::TransformSystems::Propagate),
        );
}

pub(super) fn start(mut commands: Commands, listening: Res<super::Listening>) {
    commands.insert_resource(Ambience {
        cues: Arc::new(Cues::heard_by(&listening.0)),
    });
}

/// What's heard around the camera: read off the map now and then, followed smoothly.
#[allow(clippy::too_many_arguments)]
fn cue(
    time: Res<Time>,
    ambience: Res<Ambience>,
    sound: Res<super::SoundSettings>,
    engine: Res<super::EngineAudio>,
    away: Option<Res<crate::car::Away>>,
    terrain: Option<Res<Terrain>>,
    darkness: Option<Res<crate::grade::Darkness>>,
    wind: Option<Res<crate::wind::Wind>>,
    weather: Option<Res<crate::weather::look::Shown>>,
    mut places: ResMut<Places>,
    cameras: Query<&GlobalTransform, crate::mirrors::MainView>,
    trains: Query<(&GlobalTransform, &crate::rail::show::Shown)>,
    mut state: Local<(f32, Option<Around>, Around)>,
    mut struck: Local<Option<f64>>,
) {
    let (since, heard, target) = &mut *state;
    let hushed = engine.hushed || away.is_some_and(|away| away.0);
    ambience.cues.set_gust(wind.map(|wind| wind.gust));
    let volume = if hushed { 0.0 } else { sound.ambience() };
    let (Some(terrain), Ok(camera)) = (terrain, cameras.single()) else {
        ambience.cues.set(0.0, &Layers::default());
        *struck = None;
        return;
    };
    if terrain.is_added() {
        places.following.forget();
    }
    if places.follow(&terrain) {
        *heard = None;
    }
    let dt = time.delta_secs();
    *since += dt;
    if heard.is_none() || *since >= SAMPLE_EVERY {
        *since = 0.0;
        *target = around(&terrain, &places, camera.translation());
        // A train louder than the roads.
        let centre = camera.translation().xz();
        for (at, train) in &trains {
            let (p, distance) = (
                at.translation().xz(),
                at.translation().xz().distance(centre),
            );
            let share = TRAIN_IDLE + (1.0 - TRAIN_IDLE) * train.speed / crate::rail::SPEED;
            let fade = ((HUM_RANGE - distance) / (0.2 * HUM_RANGE)).clamp(0.0, 1.0);
            let heard = TRAIN * share.min(1.0) * HUM_NEAR / distance.max(HUM_NEAR) * fade;
            if heard > target.road.length() {
                target.road = (p - centre).normalize_or(Vec2::X) * heard;
            }
        }
    }
    let heard = heard.get_or_insert(*target);
    heard.approach(target, (dt / SMOOTHING).min(1.0));
    let darkness = darkness.map_or(0.0, |d| d.0);
    let rain = weather.map_or(0.0, |w| w.0.rain);
    ambience.cues.set(volume, &layers_in(heard, darkness, rain));
    let road = Vec3::new(heard.road.x, 0.0, heard.road.y);
    ambience.cues.set_hum_pan(super::pan(road, camera.right()));

    // The bells of the nearest church in earshot, striking by the local wall clock, heard
    // as late as the sound takes to come.
    let ear = camera.translation();
    let church = places
        .churches
        .iter()
        .map(|c| (c.distance(Vec2::new(ear.x, ear.z)), *c))
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .filter(|(distance, _)| *distance < bells::RANGE);
    let (gain, cutoff, late, pan) = match church {
        Some((distance, at)) => {
            let (gain, cutoff, late) = bells::heard(distance);
            let to = Vec3::new(at.x, ear.y, at.y) - ear;
            (gain, cutoff, late, super::pan(to, camera.right()))
        }
        None => (0.0, 1000.0, 0.0, 0.0),
    };
    ambience.cues.set_bells(gain, pan, cutoff);
    if let Some(now) = bells::local_time() {
        let heard = now - f64::from(late);
        if let Some(last) = *struck
            && church.is_some()
            && volume > 0.0
        {
            for bell in bells::due(last, heard, 1.0) {
                ambience.cues.strike(bell);
            }
        }
        *struck = Some(heard);
    }
}

/// Random numbers (xorshift).
#[derive(Clone, Copy)]
struct Rng(u32);

impl Rng {
    /// Uniform from -1 to 1.
    fn noise(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as f32 / u32::MAX as f32 * 2.0 - 1.0
    }

    /// Uniform from 0 to 1.
    fn uniform(&mut self) -> f32 {
        0.5 + 0.5 * self.noise()
    }

    /// Uniform from `from` to `to`.
    fn between(&mut self, from: f32, to: f32) -> f32 {
        from + (to - from) * self.uniform()
    }
}

/// Pink noise (Paul Kellet's filter on white noise), about as loud as the white noise.
#[derive(Clone, Copy, Default)]
struct Pink {
    b: [f32; 7],
}

impl Pink {
    fn next(&mut self, white: f32) -> f32 {
        let b = &mut self.b;
        b[0] = 0.99886 * b[0] + white * 0.055_517_9;
        b[1] = 0.99332 * b[1] + white * 0.075_075_9;
        b[2] = 0.96900 * b[2] + white * 0.153_852;
        b[3] = 0.86650 * b[3] + white * 0.310_485_6;
        b[4] = 0.55000 * b[4] + white * 0.532_952_2;
        b[5] = -0.7616 * b[5] - white * 0.016_898;
        let pink = b[0] + b[1] + b[2] + b[3] + b[4] + b[5] + b[6] + white * 0.5362;
        b[6] = white * 0.115_926;
        0.25 * pink
    }
}

/// Adds a mono `sample` to `out` from `pan` (-1 left to 1 right, constant power).
fn place(out: &mut [f32; 2], sample: f32, pan: f32) {
    if sample != 0.0 {
        let angle = (pan.clamp(-1.0, 1.0) + 1.0) * std::f32::consts::FRAC_PI_4;
        out[0] += sample * angle.cos() * std::f32::consts::SQRT_2;
        out[1] += sample * angle.sin() * std::f32::consts::SQRT_2;
    }
}

/// sin(2π `turns`) for `turns` from 0 to 1, within 0.1 % (a parabola, refined): the
/// birds' and crickets' tones need no better and sing many at once.
fn sine(turns: f32) -> f32 {
    let x = turns - 0.5;
    let parabola = 8.0 * x - 16.0 * x * x.abs();
    -(0.225 * (parabola * parabola.abs() - parabola) + parabola)
}

/// A one-pole low-pass.
#[derive(Clone, Copy, Default)]
struct Smooth {
    y: f32,
}

impl Smooth {
    fn process(&mut self, x: f32, share: f32) -> f32 {
        self.y += share * (x - self.y);
        self.y
    }
}

/// The share a one-pole low-pass at `cutoff` (Hz) moves each sample.
fn share(cutoff: f32) -> f32 {
    1.0 - (-TAU * cutoff / SAMPLE_RATE as f32).exp()
}

/// A random walk pulled back to its middle (an Ornstein-Uhlenbeck process): wanders over
/// `time` (s), `deviation` from 0, stepped every `step` (s).
#[derive(Clone, Copy, Default)]
struct Walk {
    value: f32,
}

impl Walk {
    fn step(&mut self, noise: f32, step: f32, (time, deviation): (f32, f32)) -> f32 {
        // Uniform noise has a deviation of 1/√3.
        let kick = deviation * (2.0 * step / time).sqrt() * 3f32.sqrt();
        self.value += -self.value * step / time + kick * noise;
        self.value
    }
}

/// One ear's wind.
#[derive(Clone, Copy, Default)]
struct Ear {
    pink: Pink,
    band: Resonator,
    whistle: Resonator,
    high: Smooth,
    low: Smooth,
}

/// One ear's rain: the hiss's filters and the drop pattering near it.
#[derive(Clone, Copy, Default)]
struct RainEar {
    high: Smooth,
    low: Smooth,
    patter: f32,
}

/// The thunder: a rumble's envelope (rising, then dying), how loud this one is, its
/// brown noise and low-passes.
#[derive(Clone, Copy, Default)]
struct Thunder {
    envelope: f32,
    rising: bool,
    level: f32,
    brown: f32,
    low: [Smooth; 2],
}

impl Thunder {
    fn idle(&self) -> bool {
        !self.rising && self.envelope < 1e-4
    }
}

/// What the synth heads for, read from the cues once a block.
#[derive(Clone, Copy)]
struct Heading {
    volume: f32,
    layers: Layers,
    hum_pan: f32,
    /// The bells' level, pan and low-pass's share.
    bell: (f32, f32, f32),
    /// From the driver's seat (0 or 1), and the car's cabin.
    inside: f32,
    shape: super::paths::CabinShape,
}

/// The ambience's synth, in stereo.
pub(super) struct AmbienceVoice {
    cues: Arc<Cues>,
    rng: Rng,
    tick: u32,
    to: Heading,
    /// The levels followed sample by sample.
    volume: f32,
    heard: Layers,
    forest_birds: [birds::Bird; birds::FOREST_BIRDS],
    sky: [birds::Bird; birds::LARKS],
    meadow: [crickets::Cricket; crickets::CRICKETS],
    /// Which birds (the forest's, then the larks) and crickets have anything to do in
    /// this block (the rest wait it out at once).
    awake: [bool; birds::FOREST_BIRDS + birds::LARKS],
    chirping: [bool; crickets::CRICKETS],
    /// The traffic's hum: pan followed, its noise and low-pass (and that's share), its
    /// swell.
    hum_pan: f32,
    hum_noise: Pink,
    hum_low: [Smooth; 2],
    hum_share: f32,
    swell: Walk,
    bells: bells::Bells,
    /// The car's body around the driver's seat, and how far in the view is (0..1, as the
    /// cabin crossfades).
    cabin: super::paths::Cabin,
    inside: f32,
    /// The last strike counter seen, the bells' level and pan followed, their low-pass,
    /// whether they ring.
    struck: u32,
    bell: (f32, f32),
    dull: [Smooth; 2],
    ringing: bool,
    ears: [Ear; 2],
    /// The gusts (0 a lull, 1 a full gust: the game's, or the walk's without one), their
    /// walk, and the rustle's.
    gust: f32,
    gusts: Walk,
    rustle: Walk,
    /// The gust and the rustle followed sample by sample (the walks step every block).
    heard_gust: f32,
    heard_rustle: f32,
    /// The gains bringing the bands back to their levels, retuned with them; the
    /// leaves' filters' shares.
    gains: [f32; 2],
    leaves_shares: (f32, f32),
    /// The rain: each ear's, the hiss's filters' shares, what a drop's patter keeps a
    /// sample, the roof's tones, the thunder.
    rain_ears: [RainEar; 2],
    rain_shares: (f32, f32),
    patter_keep: f32,
    roof: [Resonator; 2],
    thunder: Thunder,
    rumble_share: f32,
    /// The rain's level grown by `RAIN_POWER`, worked out once a block.
    rain_power: f32,
}

impl AmbienceVoice {
    pub(super) fn new(cues: Arc<Cues>) -> Self {
        let mut rng = Rng(0x1d87_2b41);
        let forest_birds = std::array::from_fn(|_| birds::Bird::new(false, &mut rng));
        let sky = std::array::from_fn(|_| birds::Bird::new(true, &mut rng));
        let meadow = std::array::from_fn(|_| crickets::Cricket::new(&mut rng));
        let struck = cues.strike.load(Ordering::Relaxed);
        let mut voice = Self {
            cues,
            rng,
            tick: 0,
            to: Heading {
                volume: 0.0,
                layers: Layers::default(),
                hum_pan: 0.0,
                bell: (0.0, 0.0, 1.0),
                inside: 0.0,
                shape: super::paths::CabinShape::DEFAULT,
            },
            volume: 0.0,
            heard: Layers::default(),
            forest_birds,
            sky,
            meadow,
            awake: [true; birds::FOREST_BIRDS + birds::LARKS],
            chirping: [true; crickets::CRICKETS],
            hum_pan: 0.0,
            hum_noise: Pink::default(),
            hum_low: [Smooth::default(); 2],
            hum_share: 1.0,
            swell: Walk::default(),
            bells: bells::Bells::new(),
            cabin: super::paths::Cabin::new(),
            inside: 0.0,
            struck,
            bell: (0.0, 0.0),
            dull: [Smooth::default(); 2],
            ringing: false,
            ears: [Ear::default(); 2],
            gust: 0.5,
            gusts: Walk::default(),
            rustle: Walk::default(),
            heard_gust: 0.5,
            heard_rustle: 0.0,
            gains: [1.0; 2],
            leaves_shares: (share(LEAVES_BAND.0), share(LEAVES_BAND.1)),
            rain_ears: [RainEar::default(); 2],
            rain_shares: (share(RAIN_BAND.0), share(RAIN_BAND.1)),
            patter_keep: (-1.0 / (PATTER.1 * SAMPLE_RATE as f32)).exp(),
            roof: ROOF_TONES.map(|(frequency, q, _)| {
                let mut tone = Resonator::default();
                tone.tune(frequency, q);
                tone
            }),
            thunder: Thunder::default(),
            rumble_share: share(RUMBLE_CUTOFF),
            rain_power: 0.0,
        };
        voice.tune();
        voice
    }

    fn noise(&mut self) -> f32 {
        self.rng.noise()
    }

    /// Tunes the wind's bands to the gust.
    fn tune(&mut self) {
        let g = self.heard_gust.clamp(0.0, 1.0);
        let band = WIND_BAND.0 + (WIND_BAND.1 - WIND_BAND.0) * g;
        let whistle = WHISTLE_BAND.0 + (WHISTLE_BAND.1 - WHISTLE_BAND.0) * g;
        for ear in &mut self.ears {
            ear.band.tune(band, WIND_BAND.2);
            ear.whistle.tune(whistle, WHISTLE_BAND.2);
        }
        // Back to an RMS of about 1 whatever the band (as the water's).
        let rate = SAMPLE_RATE as f32;
        self.gains = [
            1.0 / (std::f32::consts::PI * band / (WIND_BAND.2 * rate)).sqrt(),
            1.0 / (std::f32::consts::PI * whistle / (WHISTLE_BAND.2 * rate)).sqrt(),
        ];
    }

    /// Reads the cues: what to head for, a strike asked for.
    fn read_cues(&mut self) {
        let cues = &self.cues;
        let layer = |atomic: &AtomicU32| read(atomic).clamp(0.0, 1.0);
        let [gain, pan, cutoff] = cues.bells.each_ref().map(read);
        let (inside, shape) = cues.listener.get();
        self.to = Heading {
            volume: layer(&cues.volume),
            layers: Layers {
                wind: layer(&cues.wind),
                leaves: layer(&cues.leaves),
                birds: layer(&cues.birds),
                larks: layer(&cues.larks),
                crickets: layer(&cues.crickets),
                rain: layer(&cues.rain),
                hum: layer(&cues.hum[0]),
            },
            hum_pan: read(&cues.hum[1]).clamp(-1.0, 1.0),
            bell: (
                gain.clamp(0.0, 1.0),
                pan.clamp(-1.0, 1.0),
                share(cutoff.clamp(200.0, 16_000.0)),
            ),
            inside,
            shape,
        };
        let strike = cues.strike.load(Ordering::Relaxed);
        if strike != self.struck {
            self.struck = strike;
            // Not while off (a strike missed then stays missed).
            if self.to.volume > 0.0 {
                let bell = if strike & 1 == 1 {
                    bells::Bell::Quarter
                } else {
                    bells::Bell::Hour
                };
                self.bells.strike(bell, &mut self.rng);
            }
        }
    }

    /// The slow parts: the cues, the gusts and the bands following them.
    fn block(&mut self) {
        self.read_cues();
        let step = BLOCK as f32 / SAMPLE_RATE as f32;
        let (a, b, c) = (self.noise(), self.noise(), self.noise());
        let walked = (0.5 + self.gusts.step(a, step, GUSTS)).clamp(0.0, 1.0);
        let shared = read(&self.cues.gust.0);
        self.gust = if shared.is_nan() {
            walked
        } else {
            shared.clamp(0.0, 1.0)
        };
        self.rustle.step(b, step, RUSTLE);
        self.swell.step(c, step, SWELL);
        let cutoff = HUM_CUTOFF.0 + (HUM_CUTOFF.1 - HUM_CUTOFF.0) * self.heard.hum;
        self.hum_share = share(cutoff);
        self.ringing = self.bells.ringing();
        let birds = self.forest_birds.iter_mut().chain(self.sky.iter_mut());
        for (awake, bird) in self.awake.iter_mut().zip(birds) {
            *awake = !bird.idle(step);
        }
        for (chirping, cricket) in self.chirping.iter_mut().zip(&mut self.meadow) {
            *chirping = !cricket.idle(step);
        }
        if self.heard.wind > 1e-4 {
            self.tune();
        }
        self.rain_power = self.heard.rain.max(0.0).powf(RAIN_POWER);
        // Thunder now and then in heavy rain, the harder the more often.
        let heavy = ((self.heard.rain - THUNDER_FROM) / (1.0 - THUNDER_FROM)).clamp(0.0, 1.0);
        if heavy > 0.0 && self.thunder.idle() && self.rng.uniform() < heavy * step / THUNDER_EVERY {
            self.thunder.rising = true;
            self.thunder.level = self.rng.between(0.3, 1.0);
        }
    }

    /// Advances by one sample, returning the left and right outputs.
    pub(super) fn frame(&mut self) -> (f32, f32) {
        let rate = SAMPLE_RATE as f32;
        let dt = 1.0 / rate;
        if self.tick == 0 {
            self.block();
        }
        self.tick = (self.tick + 1) % BLOCK;
        let to = self.to;
        self.volume += (to.volume - self.volume) / (VOLUME_GLIDE * rate);
        if self.volume < 1e-3 && to.volume <= 0.0 {
            // Off: nothing to work out (it starts again where it was).
            self.volume = 0.0;
            return (0.0, 0.0);
        }
        let glide = 1.0 / (GLIDE * rate);
        let heard = &mut self.heard;
        for (value, target) in [
            (&mut heard.wind, to.layers.wind),
            (&mut heard.leaves, to.layers.leaves),
            (&mut heard.birds, to.layers.birds),
            (&mut heard.larks, to.layers.larks),
            (&mut heard.crickets, to.layers.crickets),
            (&mut heard.rain, to.layers.rain),
            (&mut heard.hum, to.layers.hum),
            (&mut self.hum_pan, to.hum_pan),
            (&mut self.bell.0, to.bell.0),
            (&mut self.bell.1, to.bell.1),
        ] {
            *value += (target - *value) * glide;
        }
        let heard = self.heard;
        // The walks step every block: followed smoothly in between.
        let follow = 1.0 / (0.2 * rate);
        self.heard_gust += (self.gust - self.heard_gust) * follow;
        self.heard_rustle += (self.rustle.value - self.heard_rustle) * follow * 4.0;

        let mut out = [0.0; 2];
        if heard.wind > 1e-4 {
            let g = self.heard_gust.clamp(0.0, 1.0);
            let gust = WIND * heard.wind * (LULL + (1.0 - LULL) * g);
            let whistle = ((g - WHISTLE_FROM) / (1.0 - WHISTLE_FROM)).max(0.0).powi(2);
            for (ear, out) in (0..2).zip(&mut out) {
                let white = self.rng.noise();
                let other = if whistle > 0.0 { self.rng.noise() } else { 0.0 };
                let ear = &mut self.ears[ear];
                let blown = self.gains[0] * ear.band.process(ear.pink.next(white));
                let whistled = self.gains[1] * ear.whistle.process(other);
                *out += gust * (blown + WHISTLE * whistle * whistled);
            }
        }
        if heard.leaves > 1e-4 {
            let g = self.heard_gust.clamp(0.0, 1.0);
            let rustle = (0.25 + 0.6 * g + self.heard_rustle).clamp(0.0, 1.5);
            let level = 3.0 * LEAVES * heard.leaves * rustle;
            let (high, low) = self.leaves_shares;
            for (ear, out) in (0..2).zip(&mut out) {
                let white = self.rng.noise();
                let ear = &mut self.ears[ear];
                let bright = white - ear.high.process(white, high);
                *out += level * ear.low.process(bright, low);
            }
        }
        // Birds: as many singing as the land around has room for.
        let singing = (heard.birds * birds::FOREST_BIRDS as f32 + 0.4) as usize;
        let soaring = (heard.larks * birds::LARKS as f32 + 0.3) as usize;
        let (forest, sky) = (&mut self.forest_birds, &mut self.sky);
        let birds = forest.iter_mut().chain(sky.iter_mut()).enumerate();
        for ((slot, bird), _) in birds.zip(self.awake).filter(|(_, awake)| *awake) {
            let sings = if slot < birds::FOREST_BIRDS {
                slot < singing
            } else {
                slot - birds::FOREST_BIRDS < soaring
            };
            let sample = bird.next(&mut self.rng, dt, sings);
            place(&mut out, sample, bird.pan());
        }
        // Crickets: more the more grass.
        let chirping = (heard.crickets * crickets::CRICKETS as f32 + 0.4) as usize;
        let crickets = self.meadow.iter_mut().enumerate().zip(self.chirping);
        for ((slot, cricket), _) in crickets.filter(|(_, chirping)| *chirping) {
            let sample = cricket.next(&mut self.rng, dt, slot < chirping);
            place(&mut out, sample, cricket.pan());
        }
        // The traffic's hum, from the busy road.
        if heard.hum > 1e-4 {
            let white = self.rng.noise();
            let swell = (1.0 + self.swell.value).max(0.0);
            let noise = self.hum_noise.next(white);
            let noise = self.hum_low[0].process(noise, self.hum_share);
            let noise = self.hum_low[1].process(noise, self.hum_share);
            place(&mut out, HUM * heard.hum * swell * noise, self.hum_pan);
        }
        // The rain all round: a hiss, drops pattering near.
        let rain = heard.rain;
        if rain > 1e-4 {
            let level = RAIN * self.rain_power;
            let chance = rain * PATTER.0 / rate;
            let (high, low) = self.rain_shares;
            for (ear, out) in (0..2).zip(&mut out) {
                let white = self.rng.noise();
                if self.rng.uniform() < chance {
                    self.rain_ears[ear].patter = self.rng.between(0.3, 1.0);
                }
                let ear = &mut self.rain_ears[ear];
                let bright = white - ear.high.process(white, high);
                let hiss = ear.low.process(bright, low);
                ear.patter *= self.patter_keep;
                let drop = ear.patter * white;
                *out += level * (3.0 * hiss + PATTER.2 * drop);
            }
        }
        // Thunder far off: a low rumble rising and dying.
        if !self.thunder.idle() {
            let thunder = &mut self.thunder;
            if thunder.rising {
                thunder.envelope += dt / RUMBLE.0;
                if thunder.envelope >= 1.0 {
                    thunder.rising = false;
                }
            } else {
                thunder.envelope *= 1.0 - dt / RUMBLE.1;
            }
            let white = self.rng.noise();
            thunder.brown = 0.995 * thunder.brown + 0.1 * white;
            let low = self.rumble_share;
            let rumble = thunder.low[0].process(thunder.brown, low);
            let rumble = thunder.low[1].process(rumble, low);
            let sample = THUNDER * thunder.level * thunder.envelope * 4.0 * rumble;
            out[0] += sample;
            out[1] += sample;
        }
        // The bells, from the church.
        if self.ringing {
            let dull = to.bell.2;
            let rung = self.bells.next(dt);
            let rung = self.dull[0].process(rung, dull);
            let rung = self.dull[1].process(rung, dull);
            place(&mut out, self.bell.0 * rung, self.bell.1);
        }
        // From the driver's seat through the car's body, as the other sounds outside,
        // and quieter.
        let step = 1.0 / (super::paths::CROSSFADE * rate);
        let target = to.inside.clamp(0.0, 1.0) * to.shape.enclosed;
        self.inside += (target - self.inside).clamp(-step, step);
        let fade = self.inside * self.inside * (3.0 - 2.0 * self.inside);
        let through = 1.0 - (1.0 - INSIDE) * fade;
        let heard = (through * out[0], through * out[1]);
        let (mut left, mut right) = self.cabin.process(heard, to.inside, &to.shape);
        // Under a roof, the rain drums on it: heard inside, after the cabin.
        let roofed = fade * to.shape.enclosed;
        if rain > 1e-4 && roofed > 1e-3 {
            let mut hit = 0.0;
            if self.rng.uniform() < rain * ROOF_DROPS / rate {
                hit = self.rng.between(0.2, 1.0);
            }
            let [low, high] = &mut self.roof;
            let drum = ROOF_TONES[0].2 * low.process(hit) + ROOF_TONES[1].2 * high.process(hit);
            let sample = ROOF * roofed * self.rain_power * drum;
            left += sample;
            right += sample;
        }
        let volume = self.volume;
        (
            super::paths::limit(volume * left),
            super::paths::limit(volume * right),
        )
    }
}

/// The ambience in town: the traffic's hum, a little wind, leaves and birds, at the
/// default volume, heard from outside (for `sound_cost`).
#[cfg(test)]
pub(super) fn town_voice() -> impl FnMut() -> (f32, f32) {
    let cues = Arc::new(Cues::default());
    cues.set(
        0.6,
        &Layers {
            wind: 0.3,
            leaves: 0.2,
            birds: 0.3,
            larks: 0.0,
            crickets: 0.0,
            rain: 0.0,
            hum: 0.8,
        },
    );
    cues.set_hum_pan(0.3);
    let mut voice = AmbienceVoice::new(cues);
    move || voice.frame()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn voice() -> (Arc<Cues>, AmbienceVoice) {
        let cues = Arc::new(Cues::default());
        let voice = AmbienceVoice::new(cues.clone());
        (cues, voice)
    }

    /// Runs `seconds` of the synth: both channels' RMS, the peak and the largest step
    /// from one sample to the next.
    fn run(voice: &mut AmbienceVoice, seconds: f32) -> (f32, f32, f32) {
        let samples = (seconds * SAMPLE_RATE as f32) as usize;
        let (mut sum, mut peak, mut jump) = (0.0, 0.0f32, 0.0f32);
        let mut last = (0.0, 0.0);
        for _ in 0..samples {
            let (left, right) = voice.frame();
            assert!(left.is_finite() && right.is_finite());
            sum += left * left + right * right;
            peak = peak.max(left.abs()).max(right.abs());
            jump = jump.max((left - last.0).abs()).max((right - last.1).abs());
            last = (left, right);
        }
        ((sum / (2 * samples) as f32).sqrt(), peak, jump)
    }

    fn open_field() -> Around {
        Around {
            field: 0.7,
            meadow: 0.3,
            open: 0.9,
            ..default()
        }
    }

    fn deep_forest() -> Around {
        Around {
            forest: 1.0,
            open: 0.1,
            ..default()
        }
    }

    /// Places in Gerach (x, z): deep in a forest, in fields (with crops in some, as the
    /// aerial photo has them), on a meadow, and the spawn in a village (two churches 200
    /// and 330 m away).
    const IN_THE_FOREST: Vec2 = Vec2::new(3750.0, -3774.0);
    const IN_THE_FIELDS: Vec2 = Vec2::new(3750.0, -2474.0);
    const ON_A_MEADOW: Vec2 = Vec2::new(3450.0, 1026.0);
    const IN_A_VILLAGE: Vec2 = Vec2::new(-2984.5, -2007.2);
    const BY_THE_MOTORWAY: Vec2 = Vec2::new(2796.9, 3727.0);

    /// The camera 2 m over the ground at `at`.
    fn camera(terrain: &Terrain, at: Vec2) -> Vec3 {
        Vec3::new(at.x, terrain.land(at.x, at.y).0 + 2.0, at.y)
    }

    #[test]
    fn the_wind_blows_in_the_open_and_the_leaves_rustle_in_the_forest() {
        let open = layers(&open_field(), 0.0);
        let forest = layers(&deep_forest(), 0.0);
        assert!(open.wind > 0.7 && open.leaves == 0.0, "{open:?}");
        assert!(
            forest.wind < 0.2 * open.wind && forest.leaves > 0.9,
            "{forest:?}"
        );
        let (cues, mut voice) = voice();
        cues.set(1.0, &open);
        run(&mut voice, 2.0);
        let (wind, peak, _) = run(&mut voice, 10.0);
        cues.set(1.0, &forest);
        run(&mut voice, 2.0);
        let (leaves, ..) = run(&mut voice, 10.0);
        println!("wind {wind} (peak {peak}), forest {leaves}");
        assert!(wind > 0.005 && wind < 0.03 && peak < 0.2, "{wind} {peak}");
        assert!(leaves > 0.002 && leaves < wind, "{leaves}");
    }

    /// Standing crops rustle (the leaves' layer) at a share of a wood's, more the more of
    /// them are around; bare fields don't. Read off the map: a field of ripe grain or
    /// green crop counts, stubble doesn't.
    #[test]
    fn crops_rustle_in_the_wind() {
        let bare = layers(&open_field(), 0.0);
        let wheat = layers(
            &Around {
                crop: 0.7,
                ..open_field()
            },
            0.0,
        );
        let forest = layers(&deep_forest(), 0.0);
        println!(
            "bare {} wheat {} forest {}",
            bare.leaves, wheat.leaves, forest.leaves
        );
        assert_eq!(bare.leaves, 0.0);
        assert!(wheat.leaves > 0.15 && wheat.leaves < 0.5 * forest.leaves);
        assert!(wheat.wind > 0.7, "the open wind stays: {wheat:?}");
        let terrain = Terrain::baked();
        let around = around(
            &terrain,
            &Places::default(),
            camera(&terrain, IN_THE_FIELDS),
        );
        println!("{around:?}");
        assert!(
            around.crop > 0.0 && around.crop <= around.field,
            "{around:?}"
        );
    }

    #[test]
    fn birds_sing_in_the_woods_and_larks_over_the_fields() {
        let (forest, fields) = (layers(&deep_forest(), 0.0), layers(&open_field(), 0.0));
        assert!(forest.birds > 0.9 && forest.larks == 0.0, "{forest:?}");
        assert!(fields.larks > 0.9 && fields.birds < 0.1, "{fields:?}");
        let (cues, mut voice) = voice();
        cues.set(
            1.0,
            &Layers {
                birds: 1.0,
                ..default()
            },
        );
        let (birds, peak, _) = run(&mut voice, 30.0);
        cues.set(
            1.0,
            &Layers {
                larks: 1.0,
                ..default()
            },
        );
        run(&mut voice, 5.0);
        let (larks, lark_peak, _) = run(&mut voice, 60.0);
        println!("birds {birds} (peak {peak}), larks {larks} (peak {lark_peak})");
        assert!(
            birds > 0.001 && birds < 0.02 && peak < 0.1,
            "{birds} {peak}"
        );
        assert!(
            larks > 0.0003 && larks < 1.5 * birds && lark_peak < 0.05,
            "{larks} {lark_peak}"
        );
    }

    #[test]
    fn at_night_the_birds_are_silent_and_crickets_chirp_in_the_meadows() {
        let meadow = Around {
            meadow: 1.0,
            open: 0.9,
            ..default()
        };
        let (day, night) = (layers(&meadow, 0.0), layers(&meadow, 1.0));
        assert!(day.larks > 0.9 && day.crickets == 0.0, "{day:?}");
        assert!(night.crickets > 0.9 && night.larks == 0.0 && night.birds == 0.0);
        let forest = layers(&deep_forest(), 1.0);
        assert!(forest.birds == 0.0 && forest.crickets == 0.0, "{forest:?}");
        let village = Around {
            meadow: 0.5,
            built: 0.5,
            village: 1.0,
            ..default()
        };
        assert_eq!(layers(&village, 1.0).crickets, 0.0);
        let (cues, mut voice) = voice();
        cues.set(
            1.0,
            &Layers {
                crickets: 1.0,
                ..default()
            },
        );
        run(&mut voice, 2.0);
        let (crickets, peak, _) = run(&mut voice, 10.0);
        println!("crickets {crickets} (peak {peak})");
        assert!(
            crickets > 0.0005 && crickets < 0.01 && peak < 0.05,
            "{crickets} {peak}"
        );
    }

    #[test]
    fn the_bells_ring_from_the_church_quieter_further_away() {
        let (cues, mut voice) = voice();
        cues.set(1.0, &Layers::default());
        let mut peal = |distance: f32| {
            let (gain, cutoff, _) = bells::heard(distance);
            cues.set_bells(gain, 0.0, cutoff);
            run(&mut voice, 1.0);
            cues.strike(bells::Bell::Hour);
            let (rms, peak, _) = run(&mut voice, 3.0);
            run(&mut voice, 40.0);
            (rms, peak)
        };
        let (near, near_peak) = peal(100.0);
        let (far, _) = peal(800.0);
        println!("bells at 100 m: {near} (peak {near_peak}), at 800 m: {far}");
        assert!(
            near > 0.005 && near_peak < 0.3 && far < 0.3 * near && far > 0.0,
            "{near} {far}"
        );
        assert_eq!(bells::heard(2000.0).0, 0.0);
    }

    #[test]
    fn from_the_drivers_seat_it_is_quieter_and_duller() {
        let (cues, mut voice) = voice();
        let level = |voice: &mut AmbienceVoice, layers: Layers, inside: bool| {
            cues.listener
                .set(inside, super::super::paths::CabinShape::DEFAULT);
            cues.set(1.0, &layers);
            run(voice, 2.0);
            run(voice, 20.0).0
        };
        let wind = Layers {
            wind: 1.0,
            ..default()
        };
        let birds = Layers {
            birds: 1.0,
            ..default()
        };
        let db = |inside: f32, outside: f32| 20.0 * (inside / outside).log10();
        let wind = db(
            level(&mut voice, wind, true),
            level(&mut voice, wind, false),
        );
        let birds = db(
            level(&mut voice, birds, true),
            level(&mut voice, birds, false),
        );
        println!("inside: wind {wind:.1} dB, birds {birds:.1} dB");
        assert!(
            (-16.0..-9.0).contains(&wind) && birds < wind,
            "{wind} {birds}"
        );
    }

    #[test]
    fn rain_hisses_outside_and_drums_on_the_roof_inside() {
        let (cues, mut voice) = voice();
        let level = |voice: &mut AmbienceVoice, rain: f32, inside: bool| {
            cues.listener
                .set(inside, super::super::paths::CabinShape::DEFAULT);
            cues.set(1.0, &Layers { rain, ..default() });
            run(voice, 2.0);
            run(voice, 10.0)
        };
        let (dry, _, _) = level(&mut voice, 0.0, false);
        let (drizzle, _, _) = level(&mut voice, 0.1, false);
        let (heavy, peak, _) = level(&mut voice, 1.0, false);
        let (roof, _, _) = level(&mut voice, 1.0, true);
        println!("rain: drizzle {drizzle:.4}, heavy {heavy:.4} (peak {peak:.3}), roof {roof:.4}");
        assert!(dry < 1e-6, "{dry}");
        assert!(drizzle > 0.002 && drizzle < heavy, "{drizzle} {heavy}");
        assert!(heavy > 0.01 && heavy < 0.1 && peak < 0.6, "{heavy} {peak}");
        // Under the roof it's louder than the rain outside comes through.
        assert!(roof > 0.5 * heavy, "{roof} {heavy}");
        // Birds fall quiet in the rain.
        assert!(layers(&open_field(), 0.0).larks > 0.0);
        assert_eq!(layers_in(&open_field(), 0.0, 1.0).larks, 0.0);
    }

    #[test]
    fn traffic_hums_near_the_motorway() {
        let (cues, mut voice) = voice();
        cues.set(
            1.0,
            &Layers {
                hum: 1.0,
                ..default()
            },
        );
        run(&mut voice, 2.0);
        let (hum, peak, _) = run(&mut voice, 10.0);
        println!("hum {hum} (peak {peak})");
        assert!(hum > 0.01 && hum < 0.05 && peak < 0.2, "{hum} {peak}");
    }

    #[test]
    fn the_quick_sine_is_close() {
        for i in 0..1000 {
            let t = i as f32 / 1000.0;
            assert!((sine(t) - (TAU * t).sin()).abs() < 2e-3, "{t}");
        }
    }

    #[test]
    fn off_it_is_silent() {
        let (cues, mut voice) = voice();
        cues.set(0.0, &layers(&open_field(), 0.0));
        assert_eq!(run(&mut voice, 1.0).1, 0.0);
        cues.set(1.0, &layers(&open_field(), 0.0));
        assert!(run(&mut voice, 1.0).0 > 0.0);
        cues.set(0.0, &layers(&open_field(), 0.0));
        run(&mut voice, 0.5);
        assert_eq!(run(&mut voice, 1.0).1, 0.0);
    }

    /// The wind blows and the leaves rustle with the game's gust (the one the trees sway
    /// in), louder in a gust than in a lull; without one the synth walks on its own.
    #[test]
    fn the_ambience_follows_the_shared_gust() {
        let mut levels = Vec::new();
        for gust in [0.0, 1.0] {
            let (cues, mut voice) = voice();
            // The wind alone (no birds).
            let wind = Layers {
                wind: 1.0,
                ..default()
            };
            cues.set(1.0, &wind);
            cues.set_gust(Some(gust));
            run(&mut voice, 2.0);
            assert_eq!(voice.gust, gust);
            assert!(
                (voice.heard_gust - gust).abs() < 0.01,
                "{}",
                voice.heard_gust
            );
            levels.push(run(&mut voice, 2.0).0);
        }
        println!(
            "wind in a lull {:.4}, in a gust {:.4}",
            levels[0], levels[1]
        );
        assert!(levels[1] > 2.0 * levels[0]);
        let (cues, mut voice) = voice();
        cues.set(1.0, &layers(&open_field(), 0.0));
        let mut seen = Vec::new();
        for _ in 0..20 {
            run(&mut voice, 1.0);
            seen.push(voice.gust);
        }
        assert!(seen.iter().any(|g| (g - seen[0]).abs() > 0.05), "{seen:?}");
    }

    #[test]
    fn sudden_changes_dont_click() {
        let places = [open_field(), deep_forest(), Around::default()];
        // The largest step each makes from one sample to the next, steady.
        let steady: Vec<f32> = places
            .iter()
            .map(|around| {
                let (cues, mut voice) = voice();
                cues.set(1.0, &layers(around, 0.0));
                run(&mut voice, 2.0);
                run(&mut voice, 3.0).2
            })
            .collect();
        let most = steady.iter().copied().fold(0.0, f32::max);
        let (cues, mut voice) = voice();
        for around in [1, 0, 2, 1, 0] {
            cues.set(1.0, &layers(&places[around], 0.0));
            let (_, _, jump) = run(&mut voice, 1.0);
            assert!(jump < 1.5 * most, "{jump} {steady:?}");
        }
        // The volume from nothing to full.
        cues.set(0.0, &layers(&open_field(), 0.0));
        run(&mut voice, 0.5);
        cues.set(1.0, &layers(&open_field(), 0.0));
        let (_, _, jump) = run(&mut voice, 0.5);
        assert!(jump < 1.5 * most, "{jump} {steady:?}");
    }

    #[test]
    fn whats_around_is_read_off_the_map() {
        let terrain = Terrain::baked();
        let places = Places::of(&terrain);
        let village = Vec2::new(IN_A_VILLAGE.x, IN_A_VILLAGE.y);
        let church = places
            .churches
            .iter()
            .map(|c| c.distance(village))
            .fold(f32::MAX, f32::min);
        assert!((150.0..250.0).contains(&church), "{church}");
        let at = |place| around(&terrain, &places, camera(&terrain, place));
        let forest = at(IN_THE_FOREST);
        assert!(forest.forest > 0.8 && forest.open < 0.3, "{forest:?}");
        let fields = at(IN_THE_FIELDS);
        assert!(fields.field > 0.8 && fields.open > 0.9, "{fields:?}");
        let meadow = at(ON_A_MEADOW);
        assert!(meadow.meadow > 0.8 && meadow.village == 0.0, "{meadow:?}");
        let village = at(IN_A_VILLAGE);
        assert!(village.village > 0.9 && village.built > 0.8, "{village:?}");
        // The motorway's hum 100 m from it, little of it far away.
        let near = at(BY_THE_MOTORWAY);
        assert!(near.road.length() > 0.3 && near.road.y < 0.0, "{near:?}");
        assert!(forest.road.length() < 0.05, "{forest:?}");
        // The wind where it's open, not in the forest nor between houses.
        let wind = |around: Around| layers(&around, 0.0).wind;
        assert!(wind(fields) > 2.0 * wind(village) && wind(village) > wind(forest));
    }

    /// A streamed map's groups coming and going in any order give the places that the
    /// groups here at the end give at once, to the bit.
    #[test]
    fn the_places_follow_the_groups_as_found_all_at_once() {
        use crate::terrain::stream::tests::{comings_and_goings, gerach, group_files, streamed};
        let (whole, split) = gerach();
        let pool = whole.groups_near(Vec2::new(IN_A_VILLAGE.x, IN_A_VILLAGE.y), 1200.0);
        let bits = |places: &Places| {
            let houses: Vec<_> = (places.houses.iter())
                .map(|h| h.to_array().map(f32::to_bits))
                .collect();
            let busy: Vec<_> = (places.busy.iter())
                .map(|(p, loud)| (p.to_array().map(f32::to_bits), loud.to_bits()))
                .collect();
            (
                houses,
                places.house_ids.clone(),
                places.churches.clone(),
                busy,
            )
        };
        for seed in 1..=3 {
            let (batches, here) = comings_and_goings(&pool, 6, seed);
            let mut terrain = Terrain::from_layer(&split.layer).unwrap();
            let mut places = Places::default();
            places.follow(&terrain);
            let mut longest: f32 = 0.0;
            for (came, went) in &batches {
                terrain.change_groups(&group_files(came), went).unwrap();
                let start = std::time::Instant::now();
                places.follow(&terrain);
                longest = longest.max(start.elapsed().as_secs_f32());
            }
            let at = streamed(|g| here.contains(&g));
            let start = std::time::Instant::now();
            let at_once = Places::of(&at);
            println!(
                "seed {seed}: {} houses; followed {:.3} ms a batch at most, at once {:.3} ms",
                places.houses.len(),
                longest * 1000.0,
                start.elapsed().as_secs_f32() * 1000.0
            );
            assert!(!places.houses.is_empty());
            assert!(bits(&places) == bits(&at_once), "seed {seed}");
        }
    }

    /// RMS and peak of stereo frames.
    fn levels(frames: &[(f32, f32)]) -> (f32, f32) {
        let sum: f32 = frames.iter().map(|(l, r)| l * l + r * r).sum();
        let peak = frames
            .iter()
            .map(|(l, r)| l.abs().max(r.abs()))
            .fold(0.0, f32::max);
        ((sum / (2 * frames.len()) as f32).sqrt(), peak)
    }

    /// Renders the ambience at places in Gerach to `<AMBIENCE_WAV>/<place>.wav` (default
    /// `ambience-wav`), 20 s each at the ambience's full volume (the default plays it at
    /// 0.6, 4.4 dB under), as the game would cue it there, and prints each one's levels:
    /// the forest and the fields by day, a meadow at night, the village at 15:00 (the
    /// church 200 m away strikes four quarters and three hours), by the motorway, and
    /// the fields from the driver's seat.
    #[test]
    #[ignore]
    fn write_ambience_wavs() {
        let dir = std::env::var("AMBIENCE_WAV").unwrap_or("ambience-wav".into());
        std::fs::create_dir_all(&dir).unwrap();
        let terrain = Terrain::baked();
        let places = Places::of(&terrain);
        let scenes = [
            ("forest-day", IN_THE_FOREST, 0.0, false, false),
            ("fields-day", IN_THE_FIELDS, 0.0, false, false),
            ("meadow-night", ON_A_MEADOW, 1.0, false, false),
            ("village-15h", IN_A_VILLAGE, 0.0, false, true),
            ("motorway", BY_THE_MOTORWAY, 0.0, false, false),
            ("fields-inside", IN_THE_FIELDS, 0.0, true, false),
        ];
        for (name, place, darkness, inside, peal) in scenes {
            let around = around(&terrain, &places, camera(&terrain, place));
            let (cues, mut voice) = voice();
            cues.listener
                .set(inside, super::super::paths::CabinShape::DEFAULT);
            cues.set(1.0, &layers(&around, darkness));
            cues.set_hum_pan(0.5);
            let church = places
                .churches
                .iter()
                .map(|c| c.distance(place))
                .fold(f32::MAX, f32::min);
            let (gain, cutoff, _) = bells::heard(church);
            cues.set_bells(gain, -0.4, cutoff);
            // Settled first, as it would be after a while there.
            run(&mut voice, 3.0);
            let strikes = if peal { bells::peal(15, 0) } else { Vec::new() };
            let mut frames = Vec::new();
            for i in 0..20 * SAMPLE_RATE as usize {
                let t = i as f32 / SAMPLE_RATE as f32;
                for &(at, bell) in &strikes {
                    if (at + 1.0 - t).abs() < 0.5 / SAMPLE_RATE as f32 {
                        cues.strike(bell);
                    }
                }
                frames.push(voice.frame());
            }
            let (rms, peak) = levels(&frames);
            println!("{name}: RMS {rms:.4}, peak {peak:.3}; {around:?}");
            crate::audio::write_wav(
                std::path::Path::new(&dir).join(format!("{name}.wav")),
                &frames,
            );
        }
    }

    /// What a second of the ambience costs to work out, all layers going (wind, leaves,
    /// six birds, larks, crickets, the hum and a peal), against the engine's synth idling
    /// and cruising, whose levels it prints beside the ambience's.
    #[test]
    #[ignore]
    fn ambience_cost() {
        use crate::audio::{EngineCharacter, EngineRun, EngineVoice, ExhaustSound, Targets};
        use std::time::Instant;
        let seconds = 20;
        let samples = seconds * SAMPLE_RATE as usize;
        let (cues, mut voice) = voice();
        let all = Layers {
            wind: 1.0,
            leaves: 1.0,
            birds: 1.0,
            larks: 1.0,
            crickets: 1.0,
            rain: 1.0,
            hum: 1.0,
        };
        cues.set(1.0, &all);
        cues.set_bells(1.0, 0.0, 5000.0);
        run(&mut voice, 1.0);
        let start = Instant::now();
        let mut frames = Vec::with_capacity(samples);
        for i in 0..samples {
            if i % (2 * SAMPLE_RATE as usize) == 0 {
                cues.strike(bells::Bell::Hour);
            }
            frames.push(voice.frame());
        }
        let ambience = start.elapsed().as_secs_f64() / seconds as f64;
        let (rms, _) = levels(&frames);
        cues.set(1.0, &Layers::default());
        cues.set_bells(0.0, 0.0, 5000.0);
        run(&mut voice, 60.0);
        let start = Instant::now();
        let quiet: Vec<_> = (0..samples).map(|_| voice.frame()).collect();
        let resting = start.elapsed().as_secs_f64() / seconds as f64;
        assert!(levels(&quiet).1 < 1e-3);
        cues.set(0.0, &all);
        run(&mut voice, 1.0);
        let start = Instant::now();
        for _ in 0..samples {
            voice.frame();
        }
        let off = start.elapsed().as_secs_f64() / seconds as f64;

        // An inline four of 1.6 L from the chase camera.
        let character = EngineCharacter {
            layout: crate::physics::engine::families::Layout::Inline4,
            exhaust: ExhaustSound::default(),
            turbo_limit: 0.0,
            displacement: 0.0016,
            whine: 0.0,
            leaves: Vec3::ZERO,
        };
        let engine = |rpm: f32, load: f32| {
            let targets = Arc::new(Targets::new());
            targets.set_ground(super::super::paths::ground_delay(
                Vec3::ZERO,
                Vec3::new(0.0, 2.5, 9.0),
            ));
            let run = EngineRun {
                running: true,
                rpm,
                fill: crate::physics::drivetrain::fill_for(load),
                turbo_speed: 0.0,
                diverted: 0.0,
                dead: 0,
                cut: false,
            };
            targets.hear(&character, &run, 1.0);
            let mut voice = EngineVoice::new(targets);
            for _ in 0..SAMPLE_RATE {
                voice.frame();
            }
            let start = Instant::now();
            let frames: Vec<_> = (0..samples).map(|_| voice.frame()).collect();
            (
                start.elapsed().as_secs_f64() / seconds as f64,
                levels(&frames).0,
            )
        };
        let (idle_cost, idle) = engine(850.0, 0.12);
        let (cruise_cost, cruise) = engine(2500.0, 0.3);
        println!(
            "per second of audio: ambience all going {:.2} ms (RMS {rms:.4}), nothing to \
             play {:.2} ms, off {:.3} ms; engine idling {:.2} ms (RMS {idle:.4}), cruising \
             {:.2} ms (RMS {cruise:.4})",
            ambience * 1e3,
            resting * 1e3,
            off * 1e3,
            idle_cost * 1e3,
            cruise_cost * 1e3,
        );
    }
}
