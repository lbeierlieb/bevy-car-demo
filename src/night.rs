//! Lamps and lights: at night (as dark as the time of day makes it, `grade::Darkness`)
//! every car's head and tail lamps glow, some of the houses' windows are lit, the
//! delineator posts' reflectors shine (`delineators`), and our own car's head lamps light
//! the road; day or night every car's brake lamps light while it brakes and its reverse
//! lamps (the inner part of each tail lamp, `body::model::Lamps`) while it's in reverse
//! (`looks::Lamps`), and its indicators (the outer edge of each head and tail lamp) blink
//! amber while they're on; at night our car reversing lights the ground behind it. Bloom (on the camera with post-processing, `grade`) makes them shine.
//! Purely local and cosmetic: braking, reversing and the indicators come with each car's
//! `Motion`; the blinking is each game's own.

use bevy::light::NotShadowCaster;
use bevy::prelude::*;

use crate::grade::Darkness;
use crate::looks::{Ghost, Looks, Motion};
use crate::scenery::{ReflectorGlow, WindowGlow};
use crate::traffic::parked::Parked;

/// How the lamps and windows glow at full dark (emissive, linear).
const HEAD_GLOW: LinearRgba = LinearRgba::rgb(16.0, 15.0, 12.0);
const TAIL_GLOW: LinearRgba = LinearRgba::rgb(3.0, 0.06, 0.03);
const WINDOW_GLOW: LinearRgba = LinearRgba::rgb(2.2, 1.1, 0.35);
/// The delineator posts' reflectors: no light finds them in the dark but ours, so they
/// glow a little on their own, as if caught by the head lamps.
const REFLECTOR_GLOW: LinearRgba = LinearRgba::rgb(3.2, 3.2, 2.9);
/// How the brake and reverse lamps glow by day and at full dark (emissive, linear): by
/// day bright enough to be seen in the sun, at night brighter than the tail lamps.
const BRAKE_GLOW: (LinearRgba, LinearRgba) = (
    LinearRgba::rgb(4.0, 0.03, 0.015),
    LinearRgba::rgb(12.0, 0.1, 0.05),
);
const REVERSE_GLOW: (LinearRgba, LinearRgba) = (
    LinearRgba::rgb(16.0, 16.0, 15.0),
    LinearRgba::rgb(10.0, 10.0, 9.0),
);
const INDICATOR_GLOW: (LinearRgba, LinearRgba) = (
    LinearRgba::rgb(3.5, 1.1, 0.0),
    LinearRgba::rgb(4.0, 1.25, 0.0),
);
/// An indicator's blink (s): lit, then dark, about 1.4 times a second.
const BLINK_ON: f32 = 0.4;
const BLINK_OFF: f32 = 0.3;
/// Our head lamps' light at full dark (lumens each), its reach (m), the beam's half
/// angles (rad) and how far it's aimed down.
const HEADLIGHT: f32 = 4_000_000.0;
const HEADLIGHT_RANGE: f32 = 90.0;
const BEAM: (f32, f32) = (0.22, 0.45);
const AIM_DOWN: f32 = 0.05;
/// Our reverse lamps' light at full dark (each), reach, half angles and aim: weak and
/// wide, the ground just behind the car.
const REVERSE_LIGHT: f32 = 120_000.0;
const REVERSE_RANGE: f32 = 25.0;
const REVERSE_BEAM: (f32, f32) = (0.5, 1.1);
const REVERSE_AIM_DOWN: f32 = 0.35;

pub struct NightPlugin;

impl Plugin for NightPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, setup).add_systems(
            PostUpdate,
            (
                glow,
                light_rear_lamps,
                light_indicators,
                hide_a_ghosts_head_lamps,
                lights,
            ),
        );
    }
}

/// The lamps' lit materials, shared by every car (`visuals` puts them on; each rear lamp
/// and indicator takes the one it needs, `RearLamp`, `Indicator`).
#[derive(Resource)]
pub struct Glow {
    pub head: Handle<StandardMaterial>,
    pub tail: Handle<StandardMaterial>,
    pub brake: Handle<StandardMaterial>,
    pub reverse: Handle<StandardMaterial>,
    pub indicator: Handle<StandardMaterial>,
    /// A parked car's head and tail lamps (`traffic::parked::Parked`), never lit.
    pub dark_head: Handle<StandardMaterial>,
    pub dark_tail: Handle<StandardMaterial>,
}

/// A part of a car's tail lamps (the inner one is the reverse lamp), lit by what `car`'s
/// `Motion` says.
#[derive(Component)]
pub struct RearLamp {
    pub car: Entity,
    pub inner: bool,
}

/// A car's head lamps' lenses.
#[derive(Component)]
pub struct HeadLamp {
    pub car: Entity,
}

/// One of a car's indicators (the outer edge of a head or tail lamp), lit by what `car`'s
/// `Motion` says: `corner` front left, front right, rear left, rear right.
#[derive(Component)]
pub struct Indicator {
    pub car: Entity,
    pub corner: usize,
}

/// Whether a car's lamp lenses are drawn: not a ghost's (solid on a see-through car).
pub fn lamp_shown(ghost: bool) -> Visibility {
    if ghost {
        Visibility::Hidden
    } else {
        Visibility::Inherited
    }
}

/// One of our car's lights: a head lamp's or a reverse lamp's.
#[derive(Component, Clone, Copy, PartialEq)]
enum Light {
    Head,
    Reverse,
}

fn setup(mut commands: Commands, mut materials: ResMut<Assets<StandardMaterial>>) {
    let mut lens = |color: Color| {
        materials.add(StandardMaterial {
            base_color: color,
            perceptual_roughness: 0.2,
            ..default()
        })
    };
    commands.insert_resource(Glow {
        head: lens(Color::srgb(0.95, 0.93, 0.8)),
        tail: lens(Color::srgb(0.75, 0.04, 0.03)),
        brake: lens(Color::srgb(0.9, 0.05, 0.03)),
        reverse: lens(Color::srgb(0.95, 0.95, 0.92)),
        indicator: lens(Color::srgb(1.0, 0.55, 0.05)),
        dark_head: lens(Color::srgb(0.95, 0.93, 0.8)),
        dark_tail: lens(Color::srgb(0.75, 0.04, 0.03)),
    });
}

/// The lamps', windows' and reflectors' glow, when the darkness changes.
fn glow(
    darkness: Res<Darkness>,
    glow: Option<Res<Glow>>,
    windows: Option<Res<WindowGlow>>,
    reflectors: Option<Res<ReflectorGlow>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut last: Local<Option<f32>>,
) {
    let dark = darkness.0;
    if last.is_some_and(|last| (last - dark).abs() < 0.005) {
        return;
    }
    *last = Some(dark);
    let mut set = |handle: &Handle<StandardMaterial>, emissive: LinearRgba| {
        if let Some(mut material) = materials.get_mut(handle) {
            material.emissive = emissive;
        }
    };
    let between = |(day, night): (LinearRgba, LinearRgba)| day * (1.0 - dark) + night * dark;
    if let Some(glow) = glow {
        set(&glow.head, HEAD_GLOW * dark);
        set(&glow.tail, TAIL_GLOW * dark);
        set(&glow.brake, between(BRAKE_GLOW));
        set(&glow.reverse, between(REVERSE_GLOW));
        set(&glow.indicator, between(INDICATOR_GLOW));
    }
    if let Some(windows) = windows {
        set(&windows.0, WINDOW_GLOW * dark);
    }
    if let Some(reflectors) = reflectors {
        set(&reflectors.0, REFLECTOR_GLOW * dark);
    }
}

/// Which material a rear lamp's part takes: white reversing (the inner part), bright red
/// braking, else the tail lamps' glow.
fn rear_material(
    glow: &Glow,
    lamps: crate::looks::Lamps,
    inner: bool,
) -> &Handle<StandardMaterial> {
    if inner && lamps.reversing {
        &glow.reverse
    } else if lamps.braking {
        &glow.brake
    } else {
        &glow.tail
    }
}

/// Every car's rear lamps take the material for how it's driven (one of the shared
/// handles, so many cars still batch), a parked car's stay dark; a ghost's are hidden
/// (solid on a see-through car).
pub(crate) fn light_rear_lamps(
    glow: Option<Res<Glow>>,
    cars: Query<(&Motion, Has<Ghost>, Has<Parked>)>,
    mut lamps: Query<(
        &RearLamp,
        &mut MeshMaterial3d<StandardMaterial>,
        &mut Visibility,
    )>,
) {
    let Some(glow) = glow else { return };
    for (lamp, mut material, mut visibility) in &mut lamps {
        let Ok((motion, ghost, parked)) = cars.get(lamp.car) else {
            continue;
        };
        let want = if parked {
            &glow.dark_tail
        } else {
            rear_material(&glow, motion.lamps, lamp.inner)
        };
        if material.0 != *want {
            material.0 = want.clone();
        }
        visibility.set_if_neq(lamp_shown(ghost));
    }
}

/// Whether an indicator that's on is lit `time` (s) into the game, for the car `car`:
/// each car blinks at its own phase, so a queue doesn't blink in step.
pub(crate) fn blink_lit(time: f32, car: Entity) -> bool {
    let period = BLINK_ON + BLINK_OFF;
    let hash = car.to_bits().wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 40;
    let phase = hash as f32 / (1u64 << 24) as f32 * period;
    (time + phase).rem_euclid(period) < BLINK_ON
}

/// Which material an indicator takes: amber while it's on and lit, else that of the lamp
/// it's part of (the head lamps' glow, or the tail lamps' outer parts').
fn indicator_material(
    glow: &Glow,
    lamps: crate::looks::Lamps,
    corner: usize,
    lit: bool,
) -> &Handle<StandardMaterial> {
    if lit && lamps.indicators[corner % 2] {
        &glow.indicator
    } else if corner < 2 {
        &glow.head
    } else {
        rear_material(glow, lamps, false)
    }
}

/// Every car's indicators blink while they're on, else glow as the lamp they're part of
/// (one of the shared handles, swapped only when it changes); a parked car's stay dark;
/// a ghost's are hidden.
pub(crate) fn light_indicators(
    time: Res<Time>,
    glow: Option<Res<Glow>>,
    cars: Query<(&Motion, Has<Ghost>, Has<Parked>)>,
    mut lamps: Query<(
        &Indicator,
        &mut MeshMaterial3d<StandardMaterial>,
        &mut Visibility,
    )>,
) {
    let Some(glow) = glow else { return };
    let now = time.elapsed_secs_wrapped();
    for (lamp, mut material, mut visibility) in &mut lamps {
        let Ok((motion, ghost, parked)) = cars.get(lamp.car) else {
            continue;
        };
        let lit = blink_lit(now, lamp.car);
        let want = match (parked, lamp.corner < 2) {
            (true, true) => &glow.dark_head,
            (true, false) => &glow.dark_tail,
            (false, _) => indicator_material(&glow, motion.lamps, lamp.corner, lit),
        };
        if material.0 != *want {
            material.0 = want.clone();
        }
        visibility.set_if_neq(lamp_shown(ghost));
    }
}

/// A ghost's head lamps are hidden too, and a parked car's stay dark.
pub(crate) fn hide_a_ghosts_head_lamps(
    glow: Option<Res<Glow>>,
    cars: Query<(Has<Ghost>, Has<Parked>), With<Motion>>,
    mut lamps: Query<(
        &HeadLamp,
        &mut Visibility,
        &mut MeshMaterial3d<StandardMaterial>,
    )>,
) {
    for (lamp, mut visibility, mut material) in &mut lamps {
        if let Ok((ghost, parked)) = cars.get(lamp.car) {
            visibility.set_if_neq(lamp_shown(ghost));
            if let Some(glow) = &glow
                && parked
                && material.0 != glow.dark_head
            {
                material.0 = glow.dark_head.clone();
            }
        }
    }
}

/// Spot lights at our car's head lamps and reverse lamps (made afresh when its looks
/// change), as bright as it's dark, and hidden by day (the reverse ones also out of
/// reverse).
#[allow(clippy::type_complexity)]
fn lights(
    mut commands: Commands,
    darkness: Res<Darkness>,
    cars: Query<(Entity, Ref<Looks>, &Motion, Option<&Children>), With<crate::car::Car>>,
    mut lights: Query<(&Light, &ChildOf, &mut SpotLight, &mut Visibility)>,
) {
    let dark = darkness.0;
    for (car, looks, _, children) in &cars {
        if !looks.is_changed() {
            continue;
        }
        for &child in children.into_iter().flatten() {
            if lights.contains(child) {
                commands.entity(child).despawn();
            }
        }
        // None until the body's model comes (its looks change then).
        let Some(lamps) = looks.build.chassis().body.lamps() else {
            continue;
        };
        commands.entity(car).with_children(|parent| {
            let mut spawn = |light: Light, at: Vec3, spot: SpotLight, rotation: Quat| {
                parent.spawn((
                    light,
                    spot,
                    Transform::from_translation(looks.body_offset + at).with_rotation(rotation),
                    Visibility::Hidden,
                    NotShadowCaster,
                ));
            };
            for &centre in lamps.heads.iter().take(2) {
                let spot = SpotLight {
                    intensity: 0.0,
                    range: HEADLIGHT_RANGE,
                    inner_angle: BEAM.0,
                    outer_angle: BEAM.1,
                    shadow_maps_enabled: false,
                    color: Color::srgb(1.0, 0.95, 0.85),
                    ..default()
                };
                spawn(Light::Head, centre, spot, Quat::from_rotation_x(-AIM_DOWN));
            }
            for &centre in lamps.reversing.iter().take(2) {
                let spot = SpotLight {
                    intensity: 0.0,
                    range: REVERSE_RANGE,
                    inner_angle: REVERSE_BEAM.0,
                    outer_angle: REVERSE_BEAM.1,
                    shadow_maps_enabled: false,
                    color: Color::srgb(1.0, 1.0, 0.95),
                    ..default()
                };
                // A spot light shines along -z: turned round, backwards and down.
                let back = Quat::from_rotation_y(std::f32::consts::PI)
                    * Quat::from_rotation_x(-REVERSE_AIM_DOWN);
                spawn(Light::Reverse, centre, spot, back);
            }
        });
    }
    for (light, child_of, mut spot, mut visibility) in &mut lights {
        let reversing = (cars.get(child_of.parent())).is_ok_and(|car| car.2.lamps.reversing);
        let (on, full) = match light {
            Light::Head => (true, HEADLIGHT),
            Light::Reverse => (reversing, REVERSE_LIGHT),
        };
        let intensity = full * dark;
        if spot.intensity != intensity {
            spot.intensity = intensity;
        }
        visibility.set_if_neq(if on && dark > 0.02 {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rear_lamps_take_the_material_for_how_the_car_is_driven() {
        let mut materials = Assets::<StandardMaterial>::default();
        let mut add = || materials.add(StandardMaterial::default());
        let glow = Glow {
            head: add(),
            tail: add(),
            brake: add(),
            reverse: add(),
            indicator: add(),
            dark_head: add(),
            dark_tail: add(),
        };
        let lamps = |braking, reversing| crate::looks::Lamps {
            braking,
            reversing,
            indicators: [false; 2],
            horn: false,
        };
        let of = |l, inner| rear_material(&glow, l, inner).clone();
        assert_eq!(of(lamps(false, false), true), glow.tail);
        assert_eq!(of(lamps(true, false), false), glow.brake);
        assert_eq!(of(lamps(true, false), true), glow.brake);
        assert_eq!(of(lamps(false, true), true), glow.reverse);
        assert_eq!(of(lamps(true, true), true), glow.reverse);
        assert_eq!(of(lamps(true, true), false), glow.brake);
        assert_eq!(of(lamps(false, true), false), glow.tail);
    }

    /// An indicator that's on blinks amber; off, or dark in its blink, it's the lamp it's
    /// part of: the head lamp's glow in front, the tail's or the brake's behind.
    #[test]
    fn indicators_blink_amber_and_otherwise_glow_as_their_lamp() {
        let mut materials = Assets::<StandardMaterial>::default();
        let mut add = || materials.add(StandardMaterial::default());
        let glow = Glow {
            head: add(),
            tail: add(),
            brake: add(),
            reverse: add(),
            indicator: add(),
            dark_head: add(),
            dark_tail: add(),
        };
        let lamps = |braking, indicators| crate::looks::Lamps {
            braking,
            reversing: true,
            indicators,
            horn: false,
        };
        let of = |l, corner, lit| indicator_material(&glow, l, corner, lit).clone();
        let left = [true, false];
        // The left one blinks, front and rear; the right ones don't.
        for corner in [0, 2] {
            assert_eq!(of(lamps(false, left), corner, true), glow.indicator);
        }
        assert_eq!(of(lamps(false, left), 1, true), glow.head);
        assert_eq!(of(lamps(false, left), 3, true), glow.tail);
        assert_eq!(of(lamps(true, left), 3, true), glow.brake);
        // Dark in its blink.
        assert_eq!(of(lamps(false, left), 0, false), glow.head);
        assert_eq!(of(lamps(true, left), 2, false), glow.brake);
        // Hazards: all four.
        for corner in 0..4 {
            let hazards = crate::looks::Lamps::HAZARDS;
            assert_eq!(of(lamps(true, hazards), corner, true), glow.indicator);
        }
        // About 1.4 times a second, lit 0.4 s of each blink, every car at its own phase.
        let car = Entity::from_raw_u32(7).unwrap();
        let lit = (0..7000)
            .filter(|&k| blink_lit(k as f32 * 1e-3, car))
            .count();
        assert!((3900..=4100).contains(&lit), "{lit} ms lit in 7 s");
        let phases: std::collections::HashSet<u32> = (1..40)
            .map(|i| {
                let car = Entity::from_raw_u32(i).unwrap();
                (0..70)
                    .find(|&k| {
                        blink_lit(k as f32 * 0.01, car) && !blink_lit(k as f32 * 0.01 - 0.01, car)
                    })
                    .unwrap_or(0)
            })
            .collect();
        assert!(phases.len() > 10, "{phases:?}");
    }
}
